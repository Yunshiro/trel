# 手写 Trel 应用指南（HANDWRITTEN_APP）

> 面向**不使用 `trel gen`**、直接用 Rust 手写 `impl trel_runtime::App`，并把确定性
> `Session` 接到原生 GPUI（`trel-render-gpui`）或自有宿主的开发者。
> 生成式应用（`app.toml` → `trel gen`）的约定见 [README.md](README.md) 与
> `examples/tasks/AGENTS.md`；原生渲染器迁移细节见 [NATIVE_RENDERER_GUIDE.md](NATIVE_RENDERER_GUIDE.md)；
> 测试约定见 [TESTING.md](TESTING.md)；版本策略见 [VERSIONING.md](VERSIONING.md)。
> 本指南中的运行示例与验证命令都需要 `trel-render-gpui` 的工具链要求（Rust 1.100+）。

## 目录

1. [手写 `impl App`：最小可用应用](#1-手写-impl-app最小可用应用)
2. [异步宿主：后台事件 → 前台 `Session::signal_batch`](#2-异步宿主后台事件--前台-sessionsignal_batch)
3. [渲染器事件回调与运行时映射](#3-渲染器事件回调与运行时映射)
4. [Enter 提交语义（`RenderOptions::submit_on_enter`）](#4-enter-提交语义renderoptionssubmit_on_enter)
5. [`RichText` 聊天与 Markdown 契约](#5-richtext-聊天与-markdown-契约)
6. [手写 SQLite 持久化](#6-手写-sqlite-持久化)
7. [字体注册](#7-字体注册)
8. [无障碍（AccessKit）](#8-无障碍accesskit)
9. [参考实现、运行与验证](#9-参考实现运行与验证)

---

## 1. 手写 `impl App`：最小可用应用

### 1.1 运行时组成与核心模型

典型依赖是：

```toml
[dependencies]
trel-core = { path = "../trel/crates/trel-core" }
trel-runtime = { path = "../trel/crates/trel-runtime" }
trel-render-gpui = { path = "../trel/crates/trel-render-gpui" } # 原生窗口需要
trel-store = { path = "../trel/crates/trel-store" }             # 仅使用 Store trait 时需要
trel-store-sqlite = { path = "../trel/crates/trel-store-sqlite" } # 使用 SqliteStore 时需要
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

`trel_runtime` 重导出 `trel_core::*` 与存储类型，因此通常只需：

```rust
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_runtime::*;
// 得到 App, AppInit, Session, SessionConfig, SignalEvent, Ctx, Principal,
// UserError, IntentSpec, Risk, Confirm, TransitionOutcome, Effect, NotifyLevel,
// HostEvent, SemanticTree, Node, Role, Action, TreePatch, ViewCache, ...
```

`App` 的 trait 定义是 `pub trait App: 'static`：**没有 `Send`/`Sync` 约束**，它是纯状态机
加上 `view()` 视图函数。所有“有副作用形状”的工作都以 `Effect` 值返回；所有“不确定”的
输入（随机 id、虚拟时间、actor、principal）都从 `Ctx` 获取，以保证重放确定性。

### 1.2 必需方法一览

| 方法 | 作用与契约 |
|---|---|
| `fn name(&self) -> &'static str` | 应用名；出现在 `Session::describe` 的 `app` 字段与日志诊断中。保持稳定常量。 |
| `fn view(&self) -> SemanticTree` | 从当前逻辑状态重建完整语义树；**禁止修改状态**。运行时把它当作提交后的树，渲染器只读消费。 |
| `fn describe(&self) -> Value` | 固定形状的紧凑摘要。返回对象应包含 `screen`（字符串）与 `state`（对象）；`Session::describe` 会包装成 `{app, screen, rev, intents, state}`，并在指定 token budget 时裁剪。不要直接把裸状态当顶层返回。 |
| `fn state(&self) -> Value` | 完整逻辑状态；用于 `Session::state()`、`expect state` 查询与逻辑状态哈希（`state_hash` 的输入）。必须可 JSON 序列化且确定性。 |
| `fn snapshot(&self) -> Value` | 内部快照：撤销/重做、失败回滚、信号批次/链回滚、存储保存失败回滚、检查点（`SessionCheckpoint.app`）都保存它。**必须能由 `restore` 往返还原**；不要包含临时/派生字段（或对其使用 `#[serde(skip)]`）。 |
| `fn restore(&mut self, snapshot: Value) -> Result<(), UserError>` | 用快照整体替换当前状态。必须校验快照格式；坏快照返回 `UserError`，不得 panic 或半更新。恢复失败时运行时返回错误（例如 `internal`/`checkpoint/invalid`）。 |
| `fn capabilities(&self) -> Vec<IntentSpec>` | 意图清单（等价于生成应用的 `capabilities.json`）。会话启动时缓存；`invoke` 用它做存在性、权限、确认与 schema 校验。**必须确定性**（检查点会比对 capabilities 是否一致）。 |
| `fn invoke(&mut self, intent: &str, input: Value, cx: &mut Ctx<'_>) -> Result<TransitionOutcome, UserError>` | 执行一个具名意图。运行时已先校验 capability 与 `input_schema`（并填充默认值）再调用；未知 intent 返回 `UserError::unknown_intent(intent)`。 |
| `fn act(&mut self, node: &str, action: Action, arg: Option<&str>, cx: &mut Ctx<'_>) -> Result<TransitionOutcome, UserError>` | 执行节点语义动作。运行时已校验节点存在、动作已声明、节点 `enabled`、带参动作的 `arg` 非空；应用仍需校验“这个节点+动作+参数”在业务上是否合法。 |
| `fn on_event(&mut self, event: HostEvent, cx: &mut Ctx<'_>) -> Result<TransitionOutcome, UserError>` | 处理宿主事件：`TimerFired`、`Signal`、`Drag`、`Window`、`TextComposition`。未知事件/未知信号应按约定 **no-op**（返回 `Ok(TransitionOutcome::unit())`），不要 panic 或报错。 |

### 1.3 `AppInit` 与 `Session::launch`

`AppInit` 是给“可被通用启动器/协议层创建的应用”的便利 trait：

```rust
pub trait AppInit: App + Sized {
    fn init(cx: &mut Ctx<'_>) -> Self;
    fn store_config() -> Option<trel_store::StoreConfig> { None }
}
```

- 手写应用**可以**实现 `AppInit`，然后 `Session::launch(seed, CounterApp::init)`；也可以
  完全不实现它，直接传闭包：
  ```rust
  let session = Session::launch(7, |_cx| CounterApp::new());
  ```
- `AppInit::init(cx)` 可以通过 `Ctx` 取得确定性输入：
  `cx.new_uuid()`、`cx.rand_u64()`、`cx.now_ms()`（启动时为 `0`）、`cx.actor()`、
  `cx.principal()`。初始化时消耗 RNG 是确定性状态的一部分。
- `AppInit::store_config()` 只被通用启动路径使用（例如 `trel-proto` 的会话服务在
  `A::store_config()` 非 `None` 时打开存储并调用 `Session::launch_with_store`）。直接在
  GPUI 里管理状态的手写应用通常不需要它；见第 6 节。
- 常用启动变体：
  - `Session::launch(seed, init)`：默认 `Actor::agent()`、`Principal::admin()`、默认
    `SessionConfig`。
  - `Session::launch_as(seed, actor, init)` / `launch_with_principal(seed, actor, principal, init)`：
    显式身份与权限。
  - `Session::launch_with_config(seed, config, init)`：例如
    `SessionConfig::lightweight()`（8 个树快照、256 条日志、16 帧撤销，适合长流式会话）或
    `SessionConfig::new().without_undo()` / `.without_log()` / `.without_history()`。
  - `Session::launch_with_store(seed, config, Box<dyn Store>, init) -> Result<Session<_>, UserError>`：
    见第 6 节。

`Session` 是确定性的：每次提交递增 `rev()`、保存 `tree()` 快照、把命令写入 `log()`、
按需计算 `state_hash()`。不要在 `App` 方法里读取系统时钟或 `rand`；需要时间/随机就用
`Ctx` 或返回 `Effect::Timer`。

### 1.4 `snapshot` / `restore`、`state` 与 `describe` 的精确契约

**`snapshot` 与 `restore` 必须往返一致。** 运行时在以下路径依赖它：

- 默认（`transitions_are_atomic() == false`）每次转换前调用 `snapshot()`，任何 `Err` 或
  非法 effect 都通过 `restore()` 回滚；撤销帧保存 `snapshot()`，`undo()`/`redo()` 通过
  `restore()` 恢复；`Session::signal_batch`、信号链、`Session::wait` 的回滚也调用
  `snapshot()`/`restore()`；挂载存储时保存失败也会回滚内存转换。
- 检查点（`SessionCheckpoint`）序列化 `app: snapshot()`；恢复时调用 `restore()` 并校验
  `state_hash`、`capabilities()` 与完整 `view()` 树（不使用增量 patch），还会探测
  undo/redo 帧的每个 `snapshot` 是否可恢复。因此：

```rust
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct NoteApp {
    notes: Vec<Note>,
    // 派生/缓存字段不要进入快照，例如：
    #[serde(skip)]
    view_cache: ViewCache<usize>,
}

impl App for NoteApp {
    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }
    // ...
}
```

注意：`serde_json::to_value(self).unwrap_or(Value::Null)` 在序列化失败时会静默变成
`Null`；若状态可能含不可序列化内容，宁可显式返回带诊断的错误或在状态类型上保证可序列化。
`restore` 必须先把反序列化结果完整构造出来再 `*self = ...`，避免失败时破坏 `self`。

**`state` 与 `state_hash`。** `Session::state()` 直接返回 `app.state()`；`Session::state_hash()`
是逻辑状态哈希：对 `state` 的紧凑 JSON 做 SHA-256 并取前 8 字节的 16 位小写十六进制
（`trel_runtime::diff::hash_state(&self.state())`）。哈希在每次提交后惰性计算并缓存，
用于日志、检查点与 `state_hash()` 查询。可选快速路径 `state_hash()` 必须返回与
`hash_state(&self.state())` **完全一致**的 16 位小写 hex（否则运行时忽略并回退到 `state()`）。

**`describe` 固定形状。** 例如：

```rust
fn describe(&self) -> Value {
    json!({
        "screen": "Notes",
        "state": { "count": self.notes.len(), "selected": self.selected },
    })
}
```

`Session::describe(budget)` 只读取 `desc["screen"]` 与 `desc["state"]`（缺失时分别变成
`null` 与 `{}`），再补充 `app`/`rev`/`intents`。不要把完整大列表放进 `describe`（它面向
紧凑摘要）；完整数据放 `state()`。

### 1.5 能力清单、`invoke` 与 `TransitionOutcome`

`capabilities()` 返回 `Vec<IntentSpec>`。`IntentSpec` 用构建器构造：

```rust
fn capabilities(&self) -> Vec<IntentSpec> {
    vec![
        IntentSpec::new("notes.add", "Add note", "Append a note")
            .schema(json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "minLength": 1, "maxLength": 120 }
                },
                "required": ["title"],
                "additionalProperties": false
            }))
            .risk(Risk::Write)
            .confirm(Confirm::Never)
            .undoable(true)
            .capability("notes.add"),
        IntentSpec::new("notes.purge", "Purge notes", "Delete every note")
            .schema(json!({ "type": "object", "properties": {}, "additionalProperties": false }))
            .risk(Risk::Destructive)
            .confirm(Confirm::WhenTainted)
            .undoable(true)
            .capability("notes.admin"),
    ]
}
```

- `.schema(Value)`：JSON Schema；`Session::invoke` 在调用 `App::invoke` 之前用
  `validate_with_defaults` 校验并填充默认值。`input` 为 `null` 时按 `{}` 处理。
- `.risk(Risk::Read | Write | Destructive | External)` 与 `.confirm(Confirm::Never | Always | WhenTainted)`：
  声明给调用方/协议层展示与确认策略。`confirm = "always"`，或 `when_tainted` 且会话被标记
  tainted / 本次输入 trust 为 `UserContent`/`AgentOutput` 时，`Session::invoke` 返回
  `confirm/required`，必须改用 `Session::invoke_confirmed(intent, input, true)`（或
  `invoke_with_trust`）。
- `.undoable(bool)`：**意图是否可撤销由 `IntentSpec::undoable` 决定**（运行时把它作为
  `run_transition` 的覆盖值），`App::invoke` 返回的 `outcome.undoable` 不覆盖它；保持两者
  一致以免混淆。
- `.capability(String)`：调用方 principal 必须持有的能力；省略时默认要求 intent 自身名字
  （`IntentSpec::required_capability`）。`Principal::admin()` 持有 `"*"`；用
  `Principal::new("user", ["notes.add"])` 可做最小权限测试。
- `.maps_to(String)`：可选元数据，记录意图对应的生成/领域映射。
- `invoke` 的返回值是 `Result<TransitionOutcome, UserError>`：
  ```rust
  fn invoke(
      &mut self,
      intent: &str,
      input: Value,
      _cx: &mut Ctx<'_>,
  ) -> Result<TransitionOutcome, UserError> {
      match intent {
          "notes.add" => {
              let title = input
                  .get("title")
                  .and_then(Value::as_str)
                  .ok_or_else(|| UserError::invalid_input("missing `title`").with_field("title"))?;
              let id = format!("note-{}", self.notes.len() + 1);
              self.notes.push(Note { id: id.clone(), title: title.to_string() });
              Ok(TransitionOutcome::ok(json!({ "id": id }))
                  .with_delta(json!({ "notes": self.notes.len() }))
                  .with_effect(Effect::Notify {
                      level: NotifyLevel::Success,
                      message: "Note added".into(),
                  })
                  .undoable(true))
          }
          _ => Err(UserError::unknown_intent(intent)),
      }
  }
  ```

`TransitionOutcome` 的字段与构建器：

| 构建器 | 含义 |
|---|---|
| `TransitionOutcome::ok(value)` | 返回给调用方的 `result`；`OpReport.result` 可见。 |
| `TransitionOutcome::unit()` | `ok(json!({}))` 的简写，用于忽略/无返回事件。 |
| `.with_delta(value)` | 领域增量；合并进 `observe` 的 delta（树 diff 仍由运行时计算并保护保留键）。 |
| `.with_effect(effect)` | 追加 `Effect`（`Notify`/`Timer`/`Signal`），可多次调用。 |
| `.undoable(bool)` | 对 `act` 决定是否压入撤销帧；`invoke` 以 `IntentSpec::undoable` 为准；`on_event`/信号/计时器/拖拽/窗口/IME 转换由运行时强制不可撤销。 |

`Effect` 的值语义：

- `Effect::Notify { level, message }`：记录到日志（状态 `executed`），**不会直接改变 UI**；
  宿主可从 `OpReport.effects`、`session.log()` 或自己的状态里决定如何呈现。
- `Effect::Timer { name, after_ms }`：在虚拟时钟上调度 `HostEvent::TimerFired { name }`；
  由 `Session::wait()` 推进虚拟时钟并触发（最多 1000 步，超过报 `runtime/timer-loop` 并整体
  回滚）。渲染器不会自动驱动计时器；GPUI 宿主若使用 `Effect::Timer`，需要在前台任务中按
  合适节奏调用 `Session::wait()`。
- `Effect::Signal { name, payload }`：运行时把信号名记录为 `dispatched`，并在**同一命令**
  内按序回喂给 `App::on_event(HostEvent::Signal { name, payload })`。单命令反馈链最多
  `MAX_SIGNAL_HOPS`（64）跳，超过报 `runtime/signal-loop` 并回滚整个命令/批次。信号名必须
  1..=128 个非空白、非控制字符，否则 `input/invalid`。

### 1.6 `act` 的验证期望

`Session::act(node, action, arg)` 在调用 `App::act` 前已经做了结构验证：

1. `node` 必须存在于当前已提交树：否则 `node/unknown`。
2. 节点的 `actions` 必须包含该 `action`：否则 `node/action-not-allowed`（`details.allowed`
   列出该节点允许的动作）。
3. 节点 `state.enabled` 必须为 `true`：否则 `node/disabled`。
4. `action.needs_arg()`（`SetText`/`SetValue`/`Key`/`Drag`/`Resize`/`Scroll`/`WindowEvent`/
   `ComposeText`）为真时 `arg` 必须为 `Some`：否则 `input/missing-arg`（`field = "arg"`）。

因此 `App::act` 不需要重复做存在性检查，但**必须**校验业务规则并返回结构化错误。例如
节点声明了 `Click` 但当前状态不允许该操作，返回
`UserError::action_not_allowed(node, action, &[...])`、`UserError::field(...)`、
`UserError::invalid(...)`、`UserError::missing_arg(node, action)` 等。动作枚举是封闭的
（`Action::ALL` 共 15 个），单字符串参数约定见 `crates/trel-core/src/action.rs`：
`SetText`=替换文本、`SetValue`=替换值、`Key`=键名、`Drag`=字符串载荷、`Resize`=WxH、
`Scroll`=位置 token、`WindowEvent`=事件名、`ComposeText`=IME 文本。

`arg` 即使动作不要求参数也可能传入；是否接受非空 `arg` 由应用决定。对需要参数的节点，
建议使用 `arg.ok_or_else(|| UserError::missing_arg(node, action))?` 防御性取值。

任何 `App::act` 返回 `Err` 时，运行时回滚状态（默认通过 `snapshot`/`restore`；原子应用由
自身保证未修改）并恢复 RNG，不递增 `rev`、不写日志；成功则压入 undo 帧（若
`outcome.undoable` 且 `undo_depth > 0`，同时清空 redo 栈）、递增 `rev`、重建视图与日志。

### 1.7 `on_event` 与信号处理

```rust
fn on_event(
    &mut self,
    event: HostEvent,
    _cx: &mut Ctx<'_>,
) -> Result<TransitionOutcome, UserError> {
    match event {
        HostEvent::Signal { name, payload } if name == "stream.delta" => {
            let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
            self.buffer.push_str(text);
            Ok(TransitionOutcome::ok(json!({ "len": self.buffer.len() })))
        }
        HostEvent::TimerFired { name } if name == "debounce.save" => {
            self.save();
            Ok(TransitionOutcome::unit())
        }
        // 未知信号、未知事件、以及本应用不关心的 HostEvent 变体一律 no-op。
        _ => Ok(TransitionOutcome::unit()),
    }
}
```

`HostEvent` 的 JSON 形状带 `event` 标签（`rename_all = "snake_case"`）：

```json
{ "event": "signal", "name": "stream.delta", "payload": { "text": "hello" } }
{ "event": "timer_fired", "name": "debounce.save" }
{ "event": "drag", "phase": "drop", "payload": { "source_id": "a", "target_id": "b" } }
{ "event": "window", "window": { "kind": "focus" } }
{ "event": "text_composition", "composition": { "node": "input", "phase": "update", "text": "ni" } }
```

- 外部注入信号：`Session::signal(name, payload)` 或批量 `Session::signal_batch(events)`
  （见第 2 节）。`SignalEvent` 是 `{ name: String, payload: Value }`，构造器
  `SignalEvent::new(name, payload)`（反序列化时缺省 `payload` 为 `{}`）。
- `Session::host_event(event)` 按变体分派：`Signal` → `signal`，`Drag` → `act_drag`，
  `Window` → `window_event`，`TextComposition` → `text_composition`；`TimerFired` 由
  `Session::wait()` 独占，传给 `host_event` 会得到 `input/invalid`。
- `act_drag(phase, payload)` 会校验 `DragPayload`、源节点存在且启用且声明 `Action::Drag`、
  目标节点存在；`window_event` / `text_composition` 会校验输入与目标节点。这些事件以及
  `TimerFired`、`Signal` 都是**非撤销**转换（`undoable = false`），不会清空 redo 栈。
- 在 `on_event` 里同样不要读系统时钟/外部随机；用 `cx.now_ms()`/`cx.new_uuid()`/
  `cx.rand_u64()`。需要异步结果时让宿主把结果作为新的 `SignalEvent` 注入。

### 1.8 可选方法

| 方法 | 默认 | 何时实现 / 约束 |
|---|---|---|
| `view_shared(&self) -> Option<Arc<SemanticTree>>` | `None` | 返回缓存的完整树以复用 `Arc`；返回 `Some` 时运行时直接把它当提交树，不再调用 `view()`。树必须忠实反映当前状态；运行时永不修改它。启动与检查点校验始终走完整视图路径。 |
| `view_patch(&self, previous: &SemanticTree) -> Option<TreePatch>` | `None` | 增量视图：提交时先尝试对上一棵已提交树应用 `TreePatch`（`SemanticTree::apply_patch` 有界、校验、原子）；无效/被拒绝的 patch 自动回退到 `view_shared()`/`view()`。空 ops 且根 id 不变时复用上一棵树。状态无法用 patch 表达就返回 `None`。生成应用用 `trel_runtime::view::ViewCache` 实现这两者；手写应用可先只实现 `view()`。 |
| `state_hash(&self) -> Option<String>` | `None` | 可选哈希快路径：必须精确等于 `trel_runtime::diff::hash_state(&self.state())`（16 位小写 hex）；格式不合法会被忽略并回退。 |
| `transitions_are_atomic(&self) -> bool` | `false` | 见下方详细承诺。只有在能严格保证时才返回 `true`。 |
| `load_from_store(&mut self, store: &mut dyn Store) -> Result<bool, UserError>` | `Ok(false)` | 挂载存储启动时调用；`Ok(true)` 表示已从存储加载，`Ok(false)` 表示新存储（运行时随后调用 `save_to_store` 种子化）。见第 6 节。 |
| `save_to_store(&self, store: &mut dyn Store) -> Result<(), UserError>` | `Ok(())` | 每次成功提交（含 `act`/`invoke`/信号批/`wait`/undo/redo/检查点恢复）在真正提交前调用；返回 `Err` 会回滚本次转换。见第 6 节。 |

**`transitions_are_atomic` 的承诺**（默认 `false` 最安全）：

- `invoke`/`act`/`on_event` 返回 `Err` 时，`self` 在逻辑上必须已经逐字节未变（先校验再修改，
  或内部自行恢复）；运行时可能跳过转换前的 `snapshot()`。
- 返回的每个 `Effect` 都结构合法（例如 `Effect::Signal` 的名字合法）。
- 不会在“可能没有快照的转换”中发出 `Effect::Signal`（非撤销的 `on_event`/信号，以及没有
  undo 历史/存储时只读或不可撤销的意图）；否则运行时会以 `internal` 拒绝。
- 仍然会快照的情况：`undoable` 转换且 `undo_depth > 0`（为了撤销帧），以及挂载了存储的
  会话（为了保存失败回滚）。运行时在出错时仍会恢复 RNG；自身的计时器/日志/`rev` 在提交前
  保持不变。

### 1.9 完整最小 `CounterApp` 骨架

下面的代码可直接编译运行（只需要 `serde`、`serde_json`、`trel-runtime`）：

```rust
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CounterApp {
    count: i64,
    note: String,
}

impl CounterApp {
    fn new() -> Self {
        Self { count: 0, note: String::new() }
    }
}

impl AppInit for CounterApp {
    fn init(_cx: &mut Ctx<'_>) -> Self {
        Self::new()
    }
}

impl App for CounterApp {
    fn name(&self) -> &'static str {
        "Counter"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "Counter").child(
                Node::new("counter", Role::Screen, "Counter")
                    .child(Node::new("counter/title", Role::Heading, "Counter"))
                    .child(
                        Node::new("counter/value", Role::Text, format!("Count: {}", self.count))
                            .value(self.count.to_string()),
                    )
                    .child(
                        Node::new("counter/inc", Role::Button, "Increment")
                            .description("primary")
                            .action(Action::Click),
                    )
                    .child(
                        Node::new("counter/reset", Role::Button, "Reset")
                            .action(Action::Click)
                            .enabled(self.count != 0),
                    )
                    .child(
                        Node::new("counter/note", Role::TextInput, "Note")
                            .value(self.note.clone())
                            .action(Action::SetText),
                    ),
            ),
        )
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Counter",
            "state": { "count": self.count, "note": self.note },
        })
    }

    fn state(&self) -> Value {
        json!({ "count": self.count, "note": self.note })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![IntentSpec::new(
            "counter.increment",
            "Increment counter",
            "Add `by` (default 1) to the counter.",
        )
        .schema(json!({
            "type": "object",
            "properties": {
                "by": { "type": "integer", "minimum": 1, "maximum": 1000, "default": 1 }
            },
            "additionalProperties": false
        }))
        .risk(Risk::Write)
        .confirm(Confirm::Never)
        .undoable(true)
        .capability("counter.increment")]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "counter.increment" => {
                let by = input.get("by").and_then(Value::as_i64).unwrap_or(1);
                if by <= 0 {
                    return Err(UserError::invalid_input("`by` must be positive").with_field("by"));
                }
                self.count += by;
                Ok(TransitionOutcome::ok(json!({ "count": self.count }))
                    .with_delta(json!({ "count": self.count }))
                    .undoable(true))
            }
            _ => Err(UserError::unknown_intent(intent)),
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match (node, action) {
            ("counter/inc", Action::Click) => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count }))
                    .with_delta(json!({ "count": self.count }))
                    .undoable(true))
            }
            ("counter/reset", Action::Click) => {
                self.count = 0;
                Ok(TransitionOutcome::ok(json!({ "count": self.count }))
                    .with_delta(json!({ "count": self.count }))
                    .undoable(true))
            }
            ("counter/note", Action::SetText) => {
                self.note = arg.unwrap_or_default().to_string();
                Ok(TransitionOutcome::ok(json!({ "note": self.note })).undoable(true))
            }
            _ => Err(UserError::action_not_allowed(
                node,
                action,
                &[Action::Click, Action::SetText],
            )),
        }
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::Signal { name, .. } if name == "counter.bump" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })))
            }
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}
```

启动它：`let mut session = Session::launch(7, CounterApp::init);`。

**可运行参考**：

- `crates/trel-render-gpui/examples/session_counter.rs`：最小完整 GPUI 原生窗口 + `Session`
  循环（按钮、文本输入、undo/redo 都通过 `set_tree` 发布）。
- `crates/trel-render-gpui/tests/runtime_integration.rs`：无头 mock-platform 端到端测试，
  验证 `Session::act` → `TrelView::set_tree` → 渲染树与 undo/redo 一致。
- `crates/trel-runtime/tests/` 下的 `runtime_host_event_tests.rs`、
  `runtime_store_tests.rs`、`runtime_batch_tests.rs` 覆盖信号、宿主事件、储存钩子与批处理。

### 1.10 `UserError` 约定

`UserError { code, message, field?, details? }` 是处理器、运行时与协议层共用的结构化错误。
常用构造器：`UserError::new(code, msg)`、`field(field, msg)`、`invalid(msg)`、`invalid_input(msg)`、
`not_found(msg)`、`forbidden(msg)`、`unknown_intent(intent)`、`unknown_node(node)`、
`action_not_allowed(node, action, &allowed)`、`node_disabled(node)`、`missing_arg(node, action)`、
`internal(msg)`，以及 `.with_field(...)` / `.with_details(json!(...))`。

错误码建议保持稳定、可被 CLI/日志分类（如 `validation/field`、`input/invalid`、
`node/action-not-allowed`、`store/error`）。应用返回的 `Err` 会使本次转换不可见并回滚；
在事件处理链/批处理中，链或整批都会回滚。

---

## 2. 异步宿主：后台事件 → 前台 `Session::signal_batch`

完整可运行示例：

- [`crates/trel-render-gpui/examples/async_host.rs`](../crates/trel-render-gpui/examples/async_host.rs)：用 `std::sync::mpsc` 模拟后台 producer 线程的最小版本；
- [`crates/trel-render-gpui/examples/opencode_sse_host.rs`](../crates/trel-render-gpui/examples/opencode_sse_host.rs) + [`crates/trel-render-gpui/examples/support/opencode_sse.rs`](../crates/trel-render-gpui/examples/support/opencode_sse.rs)：真实 tokio 多线程 runtime（后台线程）上的 HTTP/1.1 SSE 客户端与 OpenCode 事件映射，经有界 `tokio::sync::mpsc` 进入前台 `Session::signal_batch`（见 2.7）。

```sh
cargo run -p trel-render-gpui --example async_host
# 默认连接 http://127.0.0.1:4096/event，可用 TREL_SSE_URL 覆盖
TREL_SSE_URL=http://127.0.0.1:4096/event cargo run -p trel-render-gpui --example opencode_sse_host
```

### 2.1 线程与所有权模型

- `App: 'static` 只有 `'static` 约束，**不要求 `Send`/`Sync`**；`Session` 也按前台单线程
  所有权使用（内部保存 `App`、RNG、事件日志、撤销栈与可选 `Store`）。
- GPUI 的 `TrelView`/`Entity`/`Context` 与事件回调都在 UI 主线程上。因此把
  `Session` 放在 `Rc<RefCell<Session<A>>>` 里，留在 GPUI 前台/UI 线程；**不要**把
  `Session` 或 `App` 移入 `tokio::spawn`/工作线程。
- 后台线程只持有可跨线程的普通数据：`SignalEvent`（`String` + `serde_json::Value`）是
  `Send + 'static`，可以通过 `tokio::sync::mpsc`、`std::sync::mpsc` 或 `async_channel`
  发给前台。后台不接触语义树，也不调用 `Session`。

### 2.2 推荐管线

```text
OpenCode SSE / HTTP 流（tokio 任务）
  → 解析单条事件 JSON → 校验/清洗载荷（长度上限、字段白名单、丢弃未知/畸形事件）
  → SignalEvent::new("stream.delta", json!({ "text": ... }))
  → 有界 channel（背压/丢弃策略明确）
  → GPUI 前台任务每 ~16ms drain（或每帧）
  → 合并成 Vec<SignalEvent>（1..=256 条，通常 64 条上限）
  → Session::signal_batch(batch)
      ├─ Ok(report)：publish session.tree().clone() → TrelView::set_tree(tree, cx)
      └─ Err(error)：Session 已原子回滚；记录/上报错误 → 重新发布 session.tree() 确保一致
```

后台解析/清洗要点（应用责任）：

- 只接受预期的信号名与字段；例如 `stream.delta` 只取 `payload.text` 字符串，缺少/类型不对
  就当空串或丢弃，不要 `unwrap()`。
- 限制单条文本与批次大小（避免一条超大 payload 卡住前台或把日志撑爆）；对控制字符/NUL
  做清理或拒绝；如果需要保留 Markdown/代码内容，保留换行与制表符并只拒绝明显的控制字符。
- 事件顺序必须保持（SSE 有序，批量也按到达顺序传递）；用 epoch/session 标识丢弃旧流在
  切换会话之后才迟到的事件。
- 队列满时显式选择背压或合并策略（例如把相邻 `stream.delta` 文本拼接到一个更大的
  `stream.delta` 事件，或丢弃旧 token）；不要无限堆积内存。
- 后台线程结束时丢弃 sender，或发送一个 `stream.done` 信号；前台 `try_recv` 收到
  `Disconnected` 后停止 drain 但仍可继续检查窗口存活。

### 2.3 `HostEvent::Signal` 与 `SignalEvent`

外部信号在 `App::on_event` 中长这样：

```rust
HostEvent::Signal { name: String, payload: serde_json::Value }
```

批量注入用 `SignalEvent`：

```rust
pub struct SignalEvent {
    pub name: String,
    pub payload: Value,
}

impl SignalEvent {
    pub fn new(name: impl Into<String>, payload: Value) -> Self { /* ... */ }
}
```

命名与校验规则：

- 信号名必须 1..=`MAX_SIGNAL_NAME_LEN`（128）个字符，且不能含空白或控制字符；否则
  `input/invalid`（`field = "name"`）。使用稳定命名空间，如 `stream.delta`、`stream.done`、
  `tool.update`、`session.error`；应用对未知信号名返回 no-op。
- `payload` 是任意 JSON 值（反序列化时缺省为 `{}`）。`on_event` 必须容忍缺字段/类型不符，
  返回 `Ok(TransitionOutcome::unit())` 或结构化 `UserError`；不要在处理器里 panic。
- `Session::signal_batch(events)` 接受 1..=`MAX_SIGNAL_BATCH`（256）个事件；空批次、
  超过 256 条或任一非法名字在**不触碰任何状态**前返回 `input/invalid`。
- 批内事件按顺序作为 `HostEvent::Signal { name, payload }` 交给 `App::on_event`。与逐条调用
  `Session::signal` 不同，整批共享**一次**提交：一次 `rev` 递增、一次 `view()`/`view_patch`
  与树 diff/快照/状态哈希，日志中写一条 `CommandRecord::SignalBatch { events }`，结果为
  `{ "applied": <事件条数> }`。
- 处理器通过 `Effect::Signal` 发出的反馈信号仍按序回喂；**整批所有反馈投递合计**最多
  `MAX_SIGNAL_HOPS`（64）跳（显式事件各自的首次处理不计数），超过返回
  `runtime/signal-loop` 并回滚。
- 批处理**永远不可撤销**（`undoable = false`），并且不会清空 redo 栈。
- **原子回滚**：任一事件处理器返回 `Err`、发出非法信号名或触发反馈环时，整个批次回滚：
  `App` 状态（通过 `snapshot`/`restore`）、RNG、计时器、effect/timer 计数器、`rev`、
  语义树/快照、日志、状态哈希、undo/redo 栈都恢复到调用前。若挂载存储，`save_to_store`
  在提交前执行，失败同样回滚。
- 返回的 `OpReport.result` 是 `{ "applied": n }`；`delta` 合并所有处理器的领域 delta 与
  最终树 diff（保留的 `added`/`removed`/`changed` 键受保护）；`effects` 按执行顺序记录。

建议的批大小与节流：前台用约 **16ms**（约 60fps）定时器 drain；每批上限取 64（示例）或
最多 `MAX_SIGNAL_BATCH`（256）。把 `Session::signal_batch` 放在每个 tick 最多一次，
避免一帧里多次提交；若 `rev` 增长导致日志/快照占用过大，可：

- 把高频 token 合并成更少、更大的 `stream.delta` 事件（同一内容长度下只产生一次转换）；
- 使用 `SessionConfig::lightweight()`（8 快照 / 256 日志 / 16 undo）或
  `.without_history()` / `.without_log()` 控制内存；
- 必要时用 `Session::tree_arc()` 取得 `Arc<SemanticTree>` 复用（`set_tree` 需要拥有所有权的
  树时仍要 `clone`）。

### 2.4 前台事件循环骨架

下面是从 `examples/async_host.rs` 提炼的最小前台循环（片段省略了 `StreamApp` 与
`spawn_producer` 的定义，完整可运行代码见示例文件，含 `StreamApp`、生产者线程与停止按钮）：

```rust
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use trel_render_gpui::{open_window, ActionEvent, RenderOptions};
use trel_runtime::*;

const MAX_BATCH: usize = 64;

fn main() {
    let application = gpui_platform::application();
    application.run(|cx| {
        // Session 永远留在 GPUI 前台线程。
        let session = Rc::new(RefCell::new(Session::launch(11, StreamApp::init)));
        let (tx, rx) = mpsc::channel::<SignalEvent>();
        let rx = Rc::new(RefCell::new(rx));
        let stop = Arc::new(AtomicBool::new(false));
        spawn_producer(tx, Arc::clone(&stop)); // 后台线程只发送 SignalEvent

        let action_queue: Rc<RefCell<VecDeque<ActionEvent>>> =
            Rc::new(RefCell::new(VecDeque::new()));
        let options = {
            let action_queue = Rc::clone(&action_queue);
            let stop = Arc::clone(&stop);
            RenderOptions::default()
                .title("Trel Async Host")
                .size(620.0, 440.0)
                .on_action(move |event: ActionEvent| {
                    stop.store(true, Ordering::Relaxed);
                    action_queue.borrow_mut().push_back(event);
                })
        };

        let tree = session.borrow().tree().clone();
        let task = open_window(cx, tree, options);
        cx.spawn(async move |cx| {
            let handle = match task.await {
                Ok(handle) => handle,
                Err(error) => {
                    eprintln!("failed to open window: {error}");
                    return;
                }
            };
            let _ = handle.update(cx, |_view, window, cx| {
                cx.spawn_in(window, async move |this, cx| {
                    const FRAME: Duration = Duration::from_millis(16);
                    let mut batch: Vec<SignalEvent> = Vec::with_capacity(MAX_BATCH);
                    loop {
                        cx.background_executor().timer(FRAME).await;

                        {
                            let receiver = rx.borrow();
                            while batch.len() < MAX_BATCH {
                                match receiver.try_recv() {
                                    Ok(event) => batch.push(event),
                                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                                }
                            }
                        }

                        let mut dirty = false;
                        let actions: Vec<ActionEvent> =
                            action_queue.borrow_mut().drain(..).collect();
                        for action in actions {
                            if let Err(error) = session.borrow_mut().act(
                                &action.node_id,
                                action.action,
                                None, // ActionEvent 带 arg: Option<String>（本事件是 Click，无参数）
                            ) {
                                eprintln!("action failed: {error}");
                            }
                            dirty = true;
                        }

                        if !batch.is_empty() {
                            let events: Vec<SignalEvent> = batch.drain(..).collect();
                            match session.borrow_mut().signal_batch(events) {
                                Ok(_report) => dirty = true,
                                Err(error) => {
                                    // signal_batch 已原子回滚；重绘当前（未变的）树并上报错误。
                                    eprintln!("signal batch rejected and rolled back: {error}");
                                    dirty = true;
                                }
                            }
                        }

                        let next_tree = dirty.then(|| session.borrow().tree().clone());
                        let published = this.update(cx, |view, cx| {
                            if let Some(tree) = next_tree {
                                view.set_tree(tree, cx);
                            }
                        });
                        if published.is_err() {
                            // 窗口/视图已销毁：退出前台循环。
                            break;
                        }
                    }
                })
                .detach();
            });
        })
        .detach();
        cx.activate(true);
    });
}
```

要点：

- **错误处理**：`signal_batch` 失败时不要保留半更新状态——运行时已经保证回滚，宿主只需
  `eprintln!`/写入界面错误状态/上报遥测，并重新从 `session.tree()` 发布（避免宿主侧缓存
  与 Session 漂移）。前台循环即使本 tick 无事件也调用 `this.update`（仅在 `dirty` 时
  `set_tree`），这样关闭窗口后 `this.update` 返回 `Err`，循环及时退出。
- **成功时发布**：`let tree = session.borrow().tree().clone(); this.update(cx, |view, cx| view.set_tree(tree, cx))`。
  批量事件只在一次提交后发布一次，避免逐 token 重绘。
- **窗口关闭**：后台 producer 继续发送会因 receiver 丢弃后 `send` 失败而退出；示例的
  `Stop` 按钮还通过 `AtomicBool` 通知线程停止。

### 2.5 `TrelView::set_tree` 的保留规则（基于当前实现）

`set_tree` 本身只是替换树并 `cx.notify()`；真正的同步发生在下一帧 `render_view`：

1. **按键节点 id 保存本地 UI 状态**：`TrelView` 的 `ViewState` 存有
   `edits: HashMap<String, EditBuffer>`（本地草稿）、`focused: Option<String>`（焦点 id）、
   `EditBuffer.marked`（IME 组合区间，UTF-8 字节范围）等，全部按语义节点 id 索引。
2. **其它节点更新不会打断输入**：`render_view` 只对当前树中每个可编辑节点调用
   `EditBuffer::sync_external(node.value)`；流式更新 `RichText`、列表或其它节点时，焦点
   输入节点的 `value` 未变，`sync_external` 提前返回，草稿、光标/选区、焦点和 IME
   composition 全部保留。
3. **`EditBuffer::sync_external(value)` 精确语义**（`crates/trel-render-gpui/src/interaction.rs`）：
   - 若 `value == external_value`（上次从树同步的值）：什么都不做，即使本地草稿已经
     因用户输入而不同。即**宿主的树值没变时，不会覆盖本地草稿**。
   - 若 `value != external_value`：先把 `external_value` 更新为新值；若新值恰好等于当前
     本地草稿 `text`，返回 `false`（不改草稿/选区/组合状态）；否则用新值**替换草稿**、
     夹紧选区，并**清除 `marked`（取消 IME 组合）**。
4. **对宿主的直接要求**：
   - 不要在用户正在输入/组合输入时，把**同一个聚焦输入节点**的 `value` 改成不同文本。
     例如后台流或校验器不要把草稿输入框当作普通显示节点反复回写；否则会覆盖草稿并打断
     IME。
   - 处理 `on_text_change` 时，**跳过 `composing == true` 的事件**（不要把它作为
     `SetText` 提交到 `App`，否则 `App::state` 会变化、下一帧树值改变，从而触发
     `sync_external` 替换草稿并清掉组合标记）。只在 `composing == false`（提交完成）时
     调用 `Session::act(node, Action::SetText, Some(&text))`；这时新树值等于本地草稿，
     `sync_external` 只更新 baseline，不会重置光标/焦点。
   - 若外部确实要修改输入框（例如清空表单、切换文档），这是显式“宿主获胜”：新值会替换
     草稿并取消组合，这是预期行为；尽量在输入框未聚焦或非组合时做。
   - 若用户编辑了输入框但宿主没有提交到 `App`，Session 的树值仍是旧值：只要树值没变，
     本地草稿会一直保留；但一旦有任何其它提交导致树重建，该节点的 `value` 仍是旧值
     （等于 `external_value`），草稿仍不会被覆盖——直到宿主把草稿提交进 `App` 或显式
     改变该节点 `value`。
5. **其它瞬态状态**：被移除的节点或不再可编辑的节点其草稿会被丢弃；节点被移除时其焦点
   清除；模态打开/关闭会移动/恢复焦点；本地 `toggle_previews`/`expanded_previews` 在树
   基线值变化时丢弃（宿主更新获胜）；`value_previews`/`virtual_lists`/`rich_markdown`/
   上传文件等也按现存节点裁剪。`rich_markdown` 缓存按键节点 id 保留，节点消失后回收；
   `chat_folds` 折叠状态以 `node_id::chat::index` 为键保留。

### 2.6 回调的同步执行与队列模式

`on_action`、`on_text_change`、`on_value_change`、`on_drag_drop`、`on_host_event`、
`on_toast_dismiss`、`on_files_dropped` 的类型都是 `Rc<dyn Fn(Event)>`，在 GPUI 事件分发
（鼠标/键盘/定时器/文件系统回调）中**同步执行**，不提供 `&mut App` / `Context<TrelView>`
（因此不能在回调里直接 `set_tree`），也不应阻塞或做重 I/O。推荐模式与
`examples/session_counter.rs`、`examples/async_host.rs` 相同：

```text
GPUI 回调 → push 到 Rc<RefCell<VecDeque<RendererEvent>>>
前台任务（16ms tick 或 spawn 后下一帧）→ drain → Session::act / invoke / signal_batch
→ session.tree().clone() → TrelView::set_tree(tree, cx)
```

虽然回调运行在 UI 线程、技术上可以 `Rc<RefCell<Session>>.borrow_mut()`，但在回调里直接执行
转换会嵌套 GPUI 事件处理且拿不到 `Context<TrelView>` 发布视图，因此仍建议统一走队列。

### 2.7 真实 tokio + OpenCode SSE 示例与测试

[`examples/opencode_sse_host.rs`](../crates/trel-render-gpui/examples/opencode_sse_host.rs) 是 2.2 管线的真实网络版本，共享辅助在 [`examples/support/opencode_sse.rs`](../crates/trel-render-gpui/examples/support/opencode_sse.rs)（子目录不会被 Cargo 当作独立 example），集成测试在 [`tests/opencode_sse_host.rs`](../crates/trel-render-gpui/tests/opencode_sse_host.rs)。

- **线程 / 运行时**：`spawn_sse_host` 在独立 `std` 线程中创建 tokio 多线程 runtime（`worker_threads(2)`）并运行 `run_sse_client_loop`；GPUI 主线程继续拥有 `Session`（`Rc<RefCell<_>>`）与 `TrelView`。停止由 `AtomicBool` stop 标志、前台 receiver 被丢弃（有界 channel 关闭）触发，运行时退出时 `shutdown_timeout(200ms)`，不阻塞 UI 线程；窗口关闭（`update` 返回 `Err`）或点击 Stop 按钮都会设置 stop。
- **HTTP/SSE 客户端**：只用 `tokio::net::TcpStream` 发送 `GET ... HTTP/1.1`、`Accept: text/event-stream`、`Connection: close`，支持 `Transfer-Encoding: chunked`、`Content-Length` 与连接关闭定界，保留与响应头同包到达的 body 字节，拒绝非 200 或非 `text/event-stream` 响应。仅支持明文 `http://`（不做 TLS，不引入 reqwest/hyper 等额外依赖）。URL 由 `TREL_SSE_URL` 配置，默认 `http://127.0.0.1:4096/event`。
- **增量 SSE 解析**（`SseParser`）：按字节缓冲，支持任意 chunk 边界（含被切开的 UTF-8 码点）、`\n`/`\r\n`/`\r`、`event:`、多行 `data:` 以 `\n` 连接、`id:`、`retry:`、`:` 注释、空行派发与 `[DONE]` 哨兵；单行上限 64 KiB、单事件 `data` 上限 256 KiB，超限事件被丢弃并在下一个派发边界恢复，畸形 UTF-8 不会 panic。
- **OpenCode 映射**（`OpenCodeDecoder`）：`message.part.delta` 的 `properties.delta` 作为增量（`field` 存在时必须为 `"text"`）；`message.part.updated` 的 `properties.part.text`（`part.type == "text"`）按**累计全文**处理——按 part id 记忆已发送文本，只输出新后缀为 `stream.delta`，重复累计文本为空操作，非前缀重写发 `stream.replace`，更旧的前缀快照被忽略；同时带 `properties.delta` 时以累计 `part.text` 差分为准（避免双计），仅缺失/未变化时才补 delta；若刚由 updated 发出的后缀又作为紧邻的 `message.part.delta` 重复到达，一次性丢弃以避免双追加。`session.idle`、`message.completed`、`[DONE]` → `stream.done`；`session.error` → `stream.error`（提取 `error.data.message`/`error.message`/`error.name`/`properties.message`，截断到 512 字符）；未知事件、非 text part、错误字段类型与畸形 JSON 一律忽略。信号载荷在 `text` 之外附带可选的 `part_id`/`message_id`/`session_id`。无状态的 `opencode_event_to_signals` 把 updated 映射为 `stream.snapshot`（无历史可差分），流式宿主应使用 `OpenCodeDecoder`。
- **重连 / 退避**：`run_sse_client_loop` 在连接结束或出错后按 `ReconnectBackoff` 重连（默认 500ms 起、指数翻倍、上限 30s）；SSE `retry:` 成为新的基准延迟并夹在 10ms..=上限；收到有效事件后重置指数退避。`[DONE]` 清空 decoder 并按退避重连，避免忙循环；无效 URL 只打印一次错误并结束后台任务。
- **前台 tick、批处理与回滚**：16ms tick 从容量 256 的有界 channel 最多 `try_recv` 64 条，合并成一次 `Session::signal_batch`（运行时上限 256）。成功或失败都只重建并发布一次树；`Err` 时运行时已原子回滚整批，示例打印错误并重新发布未变的 `session.tree()`，避免宿主缓存与 Session 漂移。`TrelView::set_tree` 始终在 GPUI 主线程调用；动作回调仍走队列并在前台 tick 执行 `Session::act`。
- **测试**：`tests/opencode_sse_host.rs` 覆盖解析器（逐字节切分、拆开的 UTF-8、CRLF/LF、多行 data、注释、retry、`[DONE]`、超限恢复）、映射与累计去重、退避与 URL 校验，以及本地 `tokio::net::TcpListener` mock HTTP 服务器（chunked 与 close-delimited）：后台 tokio runtime 写入被拆成多次小写入的 SSE 事件，经 tokio channel 到测试/GPUI 主线程的真实 `Session<StreamApp>` 与 `Driver`/`TrelView`，验证流式文本恰好追加一次、`set_tree` 更新可见树、事件按 `64 + 7` 分批、失败批次回滚且重新发布后聚焦输入框的本地草稿与 IME 组合仍保留；另一个测试验证 close-delimited 断线后凭 `retry:` 重连，并在累计文本包含已发送前缀时只续传新后缀。

---

## 3. 渲染器事件回调与运行时映射

### 3.1 回调总表

| 回调（`RenderOptions` 构建器） | 载荷 | 触发 | 建议映射到运行时 | 备注 |
|---|---|---|---|---|
| `on_action` | `ActionEvent { node_id: String, role: Role, action: Action, arg: Option<String> }` | 按钮/可交互节点点击、键盘激活、声明了动作的控件激活、 Enter 提交、覆盖层关闭/cancel 动作等 | `Session::act(&event.node_id, event.action, event.arg.as_deref())` | `arg` 是 `Option<String>`；只有带参动作才是 `Some`。节点必须声明该 `action` 且启用，Session 会再次校验。 |
| `on_text_change` | `TextChangeEvent { node_id, text, composing }` | 可编辑节点（`TextInput`/`Textarea`/`Search`/`NumberInput`/`MaskedInput`/`OtpInput`/`TagInput`，以及 `CommandPalette` 搜索框）本地草稿变化；`text` 是完整草稿文本而非增量 | 仅当 `!composing` 时 `Session::act(&node_id, Action::SetText, Some(&text))` | `composing == true` 表示 IME 预编辑中，**必须跳过**，否则会触发外部值回写打断组合（见 2.5）。节点需要声明 `Action::SetText`，否则会被 `node/action-not-allowed` 拒绝，此时需改用意图或自定义映射。 |
| `on_value_change` | `ValueChangeEvent { node_id, role, value }` | Slider/Pagination/DatePicker/Calendar/Scrollbar/Rating/Carousel/ColorPicker/Combobox 及 Checkbox/Radio/Switch 的本地预览值变化 | 若节点声明 `SetValue`：`Session::act(node, Action::SetValue, Some(&value))`（或 `Click` 型节点走 `on_action`） | 渲染器在本地控件变化时**可能同时**调用 `on_value_change` 和 `on_action`（兼容动作：`SetValue`/`Click`）。二选一，避免同一次交互提交两次转换/撤销帧。`TrelView::control_value(node_id)`/`control_checked`/`control_expanded` 可读本地预览。 |
| `on_drag_drop` | `DragDropEvent { source_id, source_role, source_parent_id, source_index, target_id, target_role, target_parent_id, target_index, payload, selected_ids }` | 指针拖拽在有效目标上完成（Drop） | `Session::act_drag(DragPhase::Drop, event.to_payload())`（或 `to_payload_with_coordinates()` / `event.to_host_event(DragPhase::Drop)` 后 `host_event`） | 结构化载荷保留单选/多选（`selected_ids`）。`Action::Drag` 仍是单字符串，可用 `event.action_arg()` 兼容旧路径。只产生 Drop 回调；拖拽 Start/Over/Cancel 是渲染器本地状态。 |
| `on_host_event` | `trel_core::HostEvent` | 渲染器转发的结构化核心宿主事件（当前为完成拖放的 `HostEvent::Drag { phase: DragPhase::Drop, payload: DragPayload }`） | `Session::host_event(event)`（内部对 `Drag` 调 `act_drag`；对 `Signal` 调 `signal`；对 `Window`/`TextComposition` 走对应校验入口；`TimerFired` 拒绝） | 与 `on_drag_drop` 二选一接入 Session，**不要两个都映射**，否则一次拖放执行两次。其它 `HostEvent`（窗口/IME）可由宿主根据 GPUI/平台事件构造后调 `Session::window_event`/`text_composition`。 |
| `on_toast_dismiss` | `ToastDismissEvent { node_id }` | `Toast` 节点的 `timeout=N`/`auto-dismiss=N` 或 `RenderOptions::toast_auto_dismiss` 到期被本地自动隐藏（悬停时暂停计时） | 宿主本地处理：可 `Session::act(node_id, Action::Close, None)`（若节点声明 Close/Click 等）或通过意图/信号同步模型 | 渲染器只在本地标记 dismissed；不会自动改语义树。宿主不处理时 toast 仍会在本地隐藏，直到树重建。 |
| `on_files_dropped` | `FilesDroppedEvent { paths: Vec<PathBuf> }` | OS 文件拖入窗口；`Upload` 节点会按自身 `accept=...` 过滤并本地记录可读文件（`TrelView::uploaded_files(node_id)`）；文件选择器 `pick_files` 也会走该回调 | 宿主本地/业务映射：通过意图（如 `invoke("files.upload", ...)`）或 `Session::signal`/`Session::act`（例如 `SetValue` 传入文件名摘要）进入 `App` | `Session` 不暴露 `&mut App`，所以文件列表必须经由某个转换进入应用状态。`RenderOptions::ole_drop(true)` 在 Windows 上可自动接线外部文件落入（见 NATIVE_RENDERER_GUIDE）。 |

补充：

- `RenderOptions` 字段直接赋值或使用构建器；也可以在窗口创建后通过 `TrelView` 的
  `set_on_action` / `set_on_text_change` / `set_on_value_change` / `set_on_drag_drop` /
  `set_on_host_event` 替换回调（`on_toast_dismiss`/`on_files_dropped` 当前通过
  `RenderOptions` 配置）。
- 回调收到的事件是渲染器生成的普通数据；`ActionEvent` 的形状是
  `ActionEvent { node_id, role, action, arg }`，`arg` 为 `Option<String>`。**不要手写构造
  `ActionEvent` 字面量**（字段未来可能继续扩展），只读取回调传入的值或调用 `on_action`。
- 动作/文本/值/拖拽事件都只是“意图报告”：渲染器从不修改你的语义树；`Session` 的校验和
  `App` 的领域校验/回滚才是权威。

### 3.2 各回调的映射细节

**`on_action` → `Session::act`**：

```rust
// 前台任务中 drain 队列
for event in drained_actions {
    match session
        .borrow_mut()
        .act(&event.node_id, event.action, event.arg.as_deref())
    {
        Ok(report) => { /* 可选：读 report.result / report.delta */ }
        Err(error) => eprintln!("action rejected: {error}"),
    }
}
```

如果节点声明了动作但当前禁用（`enabled(false)`），渲染器不会发出回调；即使发出了，
`Session::act` 也会以 `node/disabled` 拒绝。若 `App::act` 返回业务错误（例如
`validation/field`），宿主可把错误显示在界面状态里（下一次 `set_tree` 渲染）。

**`on_text_change` → `Action::SetText`**：

```rust
for change in drained_text_changes {
    if change.composing {
        // IME 预编辑：只留在 EditBuffer 本地，绝不提交给 App。
        continue;
    }
    if let Err(error) = session.borrow_mut().act(
        &change.node_id,
        Action::SetText,
        Some(&change.text),
    ) {
        eprintln!("set-text rejected: {error}");
    }
}
```

注意：`TextInput`/`Textarea`/`Search` 被编辑的节点**必须声明 `Action::SetText`**，否则
`Session::act` 返回 `node/action-not-allowed`；如果节点不应暴露 SetText（例如只读或以
意图驱动），宿主应映射到自己的意图并在 `invoke` 里更新，而不是调用 `act`。

**`on_value_change` 与 `on_action` 的重复触发**：`set_control_value` 先触发
`on_value_change`，若节点启用且声明了 `SetValue` 或 `Click`，紧接着还会触发对应
`on_action`；`toggle_control` 同理触发 `on_value_change` 与 `Click`/`Select`。选定一种
入口：

- 方案 A：只用 `on_value_change` 做 `Session::act(SetValue)`，在 `on_action` 里忽略
  这些由值预览产生的兼容动作；
- 方案 B：只用 `on_action` 做 `Session::act`，`on_value_change` 仅用于宿主本地显示/日志。

**`on_drag_drop` 与 `on_host_event`**：

```rust
use trel_core::{DragPhase, HostEvent};

// 方案 A：直接用 on_host_event -> Session::host_event
fn on_host_event(event: HostEvent) -> Result<OpReport, UserError> {
    session.borrow_mut().host_event(event)
}

// 方案 B：用 on_drag_drop 的 DragDropEvent 构造结构化 payload
fn on_drag_drop(event: DragDropEvent) -> Result<OpReport, UserError> {
    session
        .borrow_mut()
        .act_drag(DragPhase::Drop, event.to_payload_with_coordinates())
}
```

`Session::act_drag` 要求源节点存在、启用且声明 `Action::Drag`，目标节点（若存在）存在；
`DragPayload` 的坐标必须有限等。应用在 `on_event(HostEvent::Drag { phase, payload })` 中
完成重排/跨列移动/更新模型。

**`on_toast_dismiss`**：渲染器本地隐藏已到期 Toast；若应用模型也维护 toast 列表，可在
前台循环处理 `ToastDismissEvent { node_id }`：

```rust
if session.borrow().tree().find(&node_id).is_some() {
    let _ = session.borrow_mut().act(&node_id, Action::Close, None);
    // 或在 App::act 中处理 Action::Close 移除 toast 节点
}
```

若节点没有声明 `Action::Close`，不要强行 `act`，改用意图（如 `toast.dismiss`）或让树在
下一次重建时去掉它。

**`on_files_dropped`**：`FilesDroppedEvent.paths` 是 `PathBuf` 列表；`Upload` 节点已按
`accept` 过滤并保存本地文件列表，可通过 `TrelView::uploaded_files(node_id)` 读取。要让
`App` 知道文件，必须发一个转换，例如：

```rust
let names: Vec<String> = paths
    .iter()
    .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
    .collect();
let _ = session
    .borrow_mut()
    .signal("upload.files", json!({ "files": names }));
```

然后在 `App::on_event` 的 `"upload.files"` 分支更新模型（或改用带 schema 的意图）。

### 3.3 快捷键：`on_shortcut`

快捷键是**宿主本地命令**（不自动进入 Session，由你在回调/队列里映射到 `Session::act`
或 `invoke`）。在窗口创建（`open_window(...).await` 得到 `WindowHandle<TrelView>`）之后
安装：

```rust
use std::rc::Rc;
use trel_render_gpui::{Shortcut, ShortcutEvent, ShortcutRegistry};

let handle = open_window(cx, tree, options).await?;
handle.update(cx, |view, _window, cx| {
    let mut registry = ShortcutRegistry::new();
    let _ = registry.bind(Shortcut::parse("cmd+shift+p").unwrap(), "palette.open");

    view.set_shortcuts(
        registry,
        Some(Rc::new(move |event: ShortcutEvent| {
            // ShortcutEvent { action_id, shortcut }
            // 推入队列，由前台任务映射：
            // "palette.open" => session.borrow_mut().invoke("ui.open_palette", json!({}))
            println!("shortcut {} -> {}", event.shortcut, event.action_id);
        })),
        cx,
    );

    // 也可以增量绑定单个快捷键，或只替换回调：
    // let _ = view.bind_shortcut(Shortcut::parse("cmd+k").unwrap(), "search.focus", cx);
    // view.set_on_shortcut(None, cx);
})?;
```

- `Shortcut::parse` 支持 `Ctrl+Shift+P`、`Cmd+K`、`F5`、`ctrl+,` 等（别名：
  `control`/`ctrl`、`alt`/`option`/`opt`、`cmd`/`command`/`super`/`meta`/`platform`/`win`；
  `return` 归一化为 `enter`，`esc` 归一化为 `escape`；不支持字面 `+` 键）。
- `ShortcutRegistry::bind(shortcut, action_id)`：同一物理组合先注册者生效，重复或空
  `action_id` 返回 `false`；`TrelView::bind_shortcut` 返回是否绑定成功。
- 注册表在渲染器内置的焦点/文本编辑按键处理**之前**分发；命中且设置了回调时会
  `cx.stop_propagation()` 阻止后续处理。避免绑定纯字符/退格等在输入框中常用的键。
- 回调同样是同步 `Rc<dyn Fn(ShortcutEvent)>`，按队列模式投递；快捷键修改的若是普通 UI
  状态，可映射到 `Session::act` / `Session::invoke` 后再 `set_tree`。

---

## 4. Enter 提交语义（`RenderOptions::submit_on_enter`）

Enter 提交由 `RenderOptions::submit_on_enter(true)` 全局开启（默认 `false` 保持旧行为），
对焦点所在的单行可编辑控件（`TextInput`、`Search`、`NumberInput`、`MaskedInput`、
`OtpInput`）和 `Textarea` 生效：

```rust
let options = RenderOptions::default()
    .submit_on_enter(true)
    .on_action(move |event: ActionEvent| {
        action_queue.borrow_mut().push_back(event);
    });

// 节点至少声明 Action::Press（或 Click）作为提交动作：
Node::new("chat/composer", Role::TextInput, "Message")
    .value(self.draft.clone())
    .action(Action::SetText)
    .action(Action::Press)
```

HTML 交互预览（`trel preview --serve` / `RenderOptions::submit_on_enter`）提供同语义的
`--submit-on-enter` 开关（单行 Enter 提交并保持焦点、Textarea Enter/Cmd+Ctrl+Enter 提交/
Shift+Enter 换行、IME 守卫；默认关闭）。也可以在窗口创建后通过 `TrelView::set_submit_on_enter(enabled, cx)` 切换，并用
`TrelView::submit_on_enter()` 查询当前值。

行为契约：

| 角色 / 场景 | `submit_on_enter(false)`（默认，原行为） | `submit_on_enter(true)` |
|---|---|---|
| 单行输入（`TextInput`/`Search`/`NumberInput`/`MaskedInput`/`OtpInput`）的 Enter/Return | `blur_focus`（失焦），不触发动作 | 触发提交动作并**保持焦点**；不插入换行（Shift/Cmd/Ctrl 修饰不改变提交结果） |
| `Textarea` 的 Enter/Return | 插入换行符 `\n`（Shift+Enter 同样插入换行） | 普通 Enter、Cmd/Ctrl+Enter 触发提交动作并保持焦点；**Shift+Enter 插入换行** |
| IME 组合输入中的 Enter/Return（`edit.marked.is_some()`） | 不提交、不失焦（吞掉该按键，由 IME/后续 unmark 流程提交组合串） | 同左：**绝不触发提交、不换行、不失焦** |
| 提交动作选择 | 无 | 节点声明 `Action::Press` 时发 `Action::Press`；否则若声明 `Action::Click` 则回退发 `Action::Click`；两者都未声明则不产生动作事件 |
| `ActionEvent` | — | `arg` 为 `None`；`node_id` 为输入节点 id，`role` 为节点角色，`action` 为 `Press`/`Click` |

补充：

- `CommandPalette` 的 Enter 仍由其自身的搜索/命令选择逻辑处理，不受 `submit_on_enter` 影响。
- 如果节点同时声明 `Press` 和 `Click`，`Press` 优先；若只需要 `Click`，不要声明 `Press`。
- 提交动作的 `arg` 为 `None`：应用从自身状态读取当前文本（`on_text_change` 已经把
  非组合草稿通过 `Action::SetText` 提交进 `App`）；校验失败时在 `App::act` 返回
  `UserError::field(...)` / `invalid(...)`，宿主显示错误并保持输入框焦点与草稿。
- 如果节点未声明 `Action::Press`/`Click`，Enter 会被消费但不会产生动作事件；记得至少声明其一。

接入 `on_action` → `Session::act`（用 `arg` 字段）：

```rust
let action_queue: Rc<RefCell<VecDeque<ActionEvent>>> = Rc::new(RefCell::new(VecDeque::new()));
let options = {
    let action_queue = Rc::clone(&action_queue);
    RenderOptions::default()
        .submit_on_enter(true)
        .on_action(move |event: ActionEvent| {
            action_queue.borrow_mut().push_back(event);
        })
};

// 前台任务中
for event in action_queue.borrow_mut().drain(..).collect::<Vec<_>>() {
    let result = session
        .borrow_mut()
        .act(&event.node_id, event.action, event.arg.as_deref());
    if let Err(error) = result {
        eprintln!("action rejected: {error}");
    }
}
let tree = session.borrow().tree().clone();
this.update(cx, |view, cx| view.set_tree(tree, cx))?;
```

对应的 `App::act`：

```rust
fn act(
    &mut self,
    node: &str,
    action: Action,
    arg: Option<&str>,
    _cx: &mut Ctx<'_>,
) -> Result<TransitionOutcome, UserError> {
    match (node, action) {
        ("chat/composer", Action::SetText) => {
            self.draft = arg.unwrap_or_default().to_string();
            Ok(TransitionOutcome::ok(json!({ "draft": self.draft })).undoable(false))
        }
        ("chat/composer", Action::Press) | ("chat/composer", Action::Click) => {
            let text = self.draft.trim();
            if text.is_empty() {
                return Err(UserError::field("draft", "message cannot be empty"));
            }
            self.messages.push(text.to_string());
            self.draft.clear();
            Ok(TransitionOutcome::ok(json!({ "sent": true })).undoable(true))
        }
        _ => Err(UserError::action_not_allowed(
            node,
            action,
            &[Action::SetText, Action::Press, Action::Click],
        )),
    }
}
```

注意：`on_text_change` 仍然用于草稿更新——`composing == true` 跳过，提交完成后的
`composing == false` 调 `Session::act(..., SetText, Some(text))`；Enter 提交动作在同一
前台队列中按顺序应用，因此提交时 `self.draft` 已是最新文本。相关测试见
`crates/trel-render-gpui/tests/input_contracts.rs`（Enter/Shift+Enter/Cmd+Enter/IME 组合守卫）。

---

## 5. `RichText` 聊天与 Markdown 契约

### 5.1 入口与解析模型

`RichText` 节点只有一个字符串源：`node.value`（缺失时回退 `node.label`）。渲染器不解析
原始 HTML（一律转义），而是复用 `trel-render-html::markdown` 的结构化模型
（`MarkdownDocument` / `Block` / `Inline`）并映射为 GPUI 元素：

```rust
Node::new("chat/message/42", Role::RichText, "")
    .value(message_markdown)
```

支持的块：ATX 标题（`#`..`######`）、段落、嵌套有序/无序列表、引用块、围栏代码块
（```` ``` ```` 或 `~~~`，可带语言 info）、管道表格及对齐、水平线、以及下文的对白/聊天
围栏。行内：`*`/`_` 强调、`**`/`__` 加粗、`~~` 删除线、行内代码、安全链接
（`[label](href)`，走 URL allowlist）、反斜杠转义、软换行。原始 HTML、setext 标题、
引用式链接/图片、自动链接不在模型中。

### 5.2 聊天围栏（reasoning / tool_call / file_patch）

聊天围栏是围栏代码块的 Markdown 扩展，渲染为可折叠卡片（原生端点击标题行本地展开/
收起；static 预览不可交互）。围栏 info 的第一个词是类型（大小写不敏感），后面是属性：

| 类型别名 | 属性 | 语义 |
|---|---|---|
| `reasoning` / `thinking` / `think` | `title=`（缺省显示 `Reasoning`）、`status=running\|done\|error`、`open`/`expanded` | 推理/思考过程折叠块；默认收起（除非 `open`/`expanded`）。 |
| `tool` / `tool_call` / `tool-call` / `toolcall` | `name=`、`id=`、`status=running\|done\|error`、`open`/`expanded` | 工具调用折叠块；标题显示 `name (id)`（缺省 `Tool call` / `Tool (...)`）；默认收起（除非 `open`/`expanded`）。 |
| `patch` / `file_patch` / `file-patch` / `filepatch` | `path=`、`status=running\|done\|error`、`open`/`expanded` | 文件补丁折叠块；标题显示 `path`（原生缺省 `File patch`；HTML 预览缺省尝试从补丁 `---`/`+++` 头推导），正文按 `diff` 高亮逐行渲染；默认收起（除非 `open`/`expanded`）。 |

属性解析规则（`parse_chat_attrs`）：

- `key=value` 形式；值可用单引号/双引号包裹（支持 `\\` 与转义引号），也可写裸值直到
  空白；键名大小写不敏感；未知键忽略。
- `status` 大小写不敏感，解析为 `running`/`done`/`error`（显示标签 `Running`/`Done`/`Error`）；
  无法识别的状态被忽略（按未设置处理）。
- `open` / `expanded` 是布尔语义：不带 `=value` 视为 `true`；带值时
  `true`/`1`/`yes`/`open`（大小写不敏感）为 `true`，其余为 `false`。三种聊天块的缺省值都是
  `open = false`（收起），需要初始展开时在围栏 info 里写 `open` 或 `open=true`。
- 原生端本地折叠状态键为 `chat_fold_key(node_id, block_index)`（`"{node_id}::chat::{index}"`，
  `index` 是该 `RichText` 顶层块从 0 开始的索引）；可用 `TrelView::chat_fold_open(key)` 读取。
  因为键基于块索引，流式插入/删除前面的顶层块会移动索引，必要时在宿主侧重置或避免依赖
  特定块的折叠状态。

Markdown 源示例（用 `~~~~` 包裹仅为了在此文档中展示三反引号围栏）：

~~~~markdown
```reasoning title="Plan" status=running open
We should inspect `src/lib.rs` first.
```

```tool_call name=read_file id=call_1 status=done
{"path":"src/lib.rs"}
```

```file_patch path=src/lib.rs status=done
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,2 +1,2 @@
-old
+new
```

```rust
fn main() {}
```
~~~~

未闭合的围栏会一直延伸到文本末尾（解析器容错），所以流式生成到一半的聊天块和代码块也能
渲染；闭合围栏到达时只重解析尾部可变块。

### 5.3 代码高亮语言

围栏代码块与 `file_patch`（固定按 `diff` 高亮）使用共享的轻量高亮器
（`trel-render-html::highlight` / 原生 `syntax::render_shared_code_lines`）。主要语言：

`rust`（别名 `rs`）、`json`、`js` / `javascript` / `ts` / `typescript` / `tsx` / `jsx`、
`python`（`py`）、`bash` / `sh`、`toml`、`html`（`xml`）、`css`、`diff`。

另外内部也识别 `go`/`golang`、`yaml` 等常见别名；未知语言或空语言按纯文本样式渲染
（仍转义，不做 HTML 注入），不会 panic。高亮是确定性的轻量词法着色（注释、字符串、数字、
关键字、diff 标记），不是完整语法解析器，不引入额外依赖或语法文件。

### 5.4 流式追加与缓存

宿主**只更新 `RichText.value`**（没有按块拆分的子节点）。原生渲染器在 `ViewState` 中为
每个 `RichText` 节点维护一个 `StreamingMarkdownCache`（按键节点 id 存储，并在渲染时
`cache.update(&source)`）：

- 源相同：完全 no-op（不解析、不 feed）。
- 首次从空变为非空：一次完整解析（`full_parses += 1`）。
- **前缀追加**（新 `source` 以旧 `source` 为前缀，流式 token 追加）：只把新增尾部
  `tail` 通过共享 `MarkdownStream::feed` 增量解析；已定稿块保留，仅重解析当前可变尾块；
  `incremental_feeds += 1`、`appended_bytes += tail.len()`，并产生 `last_delta`。
- **非追加重写**（截断、替换或修改了已有前缀，包括改写聊天围栏开头的 `status=` 属性）：
  缓存重置，整段重新解析一次（`full_parses += 1`）。
- 渲染始终消费缓存里的 `MarkdownDocument`，结果与一次性 `MarkdownDocument::parse` 字节级
  一致（测试覆盖）。`MarkdownDelta`（`blocks` diff）可通过 `MarkdownCacheStats.last_delta`
  或直接 `cache.last_delta()` 获取。

诊断接口：

```rust
// 该 RichText 至少渲染过一帧后可用
use trel_render_gpui::rich::MarkdownCacheStats;
let stats: Option<MarkdownCacheStats> = view.rich_cache_stats("chat/message/42");
// stats.full_parses / incremental_feeds / appended_bytes / last_delta
```

宿主也可以直接使用公开的 `trel_render_gpui::StreamingMarkdownCache` 在把 Markdown 放入
语义树之前/之外做增量解析测试或统计；但让渲染器通过 `RichText.value` 驱动即可自动享受
缓存。维护流式内容时：**尽量只追加字符串**；如果频繁重写历史（例如把 `status=running`
改回前面某个围栏、或回溯修改已输出文本），会退化为每次全量解析——这是缓存设计的已知
代价，可通过把状态放在流末尾的块/事件里或接受该成本。

### 5.5 粘底与虚拟聊天布局

当前 `stick-bottom` 只由虚拟化的 `List`/`Table` 节点解析（`node_virtual_config`），
**不能**直接写在 `RichText` 或 `Scroll` 上：

- 节点 `description` 识别的 token：`virtual`、`stick-bottom`、`max-h=N`（视口高度，
  clamp 32..4096）、`item-h=N`（行高估算，clamp 16..512）、`overscan=N`（0..64）、
  `kinetic-scroll`。
- 全局默认：`RenderOptions::virtual_scroll(VirtualScrollOptions)`：
  `threshold`（默认 80 行，带 `virtual` 标记时阈值变 1）、`estimated_row_height`（默认
  36）、`overscan`（默认 4）、`default_viewport_height`（默认 320）、`stick_to_bottom`
  （默认 false，可在此全局打开）、`kinetic_scroll`（默认 false；也可用
  `RenderOptions::kinetic_scroll(true)` 或节点 `kinetic-scroll` 开启）。
- `stick-bottom` 语义：列表原本位于底部时，新行/高度增长会自动跟到底部；用户向上滚动
  离开底部后不会被强行拉回。具体实现见 `VirtualListState::sync` 与
  `VirtualListModel` 的锚定逻辑。
- `Scroll` 只提供 `max-h=N` 的溢出滚动与轻量滚动条占位，没有粘底/虚拟化。

推荐聊天布局：外层一个虚拟 `List`，每条消息一个 `ListItem`，其内部放一个 `RichText`：

```rust
fn chat_tree(messages: &[ChatMessage]) -> SemanticTree {
    let items = messages.iter().map(|message| {
        Node::new(format!("chat/item/{}", message.id), Role::ListItem, "").child(
            Node::new(format!("chat/message/{}", message.id), Role::RichText, "")
                .value(message.markdown.clone()),
        )
    });
    SemanticTree::new(
        Node::new("app", Role::Window, "Chat").child(
            Node::new("chat", Role::Screen, "Chat").child(
                Node::new("chat/list", Role::List, "Messages")
                    .description("virtual max-h=480 item-h=96 stick-bottom")
                    .children(items),
            ),
        ),
    )
}
```

- 消息使用**稳定 id**（来自 SSE 事件/消息 id）作为节点 id，避免在开头插入或编辑历史消息
  时节点 id 漂移导致草稿/缓存/虚拟行状态错位。
- 虚拟列表只构建可见范围（+`overscan`）内的 `ListItem`/`RichText` 元素；未显示的长历史
  不产生 GPUI 元素。`item-h` 只是估算，实际行高会在首次渲染后通过布局探测回填并维持顶部
  锚点，所以聊天消息高度差异大时首帧可能有估计误差，随后收敛。
- `TrelView::virtual_stats(node_id)` 返回最近一帧 `VirtualRenderStats`（`total_items`、
  `visible_range`、`rendered_range`、`scroll_offset`、`max_offset` 等）；
  `TrelView::scroll_node_to(node_id, offset, cx)` 可编程滚动。
- **性能边界**：`StreamingMarkdownCache` 避免重复解析，但一个 `RichText` 节点一旦绘制，
  其**所有**顶层块都会在这一节点的元素树里重建（虚拟列表只省掉视口外消息的构建）。
  如果整个超长会话是单个巨大 `RichText`（几千个块），每帧仍会重建所有块。长对话请按消息
  拆成 `List` + `ListItem`（每个 `RichText` 只含一条消息），并对超长单条消息保持关注；
  相关基准正在补充中（见 [BENCHMARKS.md](BENCHMARKS.md) 与 `trel-bench`）。

---

## 6. 手写 SQLite 持久化

有两条路线，按需求选：

| 需求 | 推荐路线 |
|---|---|
| 领域表结构（列/类型/索引/外键/迁移）、只更新脏行、与其它 SQL 查询共存 | **宿主自有数据库**（直接使用 `rusqlite` 或 `sqlx`），应用启动时从表读出并构造 `App`，每次成功 `Session` 变更后持久化。 |
| 就是“有唯一字符串 id 的有序记录集合”，希望运行时在每次提交时自动保存且保存失败自动回滚内存状态 | **`trel-store` 的 `Store` trait + `Session::launch_with_store` + `App::load_from_store`/`save_to_store`**（生成式 sqlite 应用走这条）。 |

### 6.1 推荐：宿主自有领域库（`rusqlite` / `sqlx`）

核心原则：

- **连接/事务留在宿主前台**，不要把 `rusqlite::Connection`/`sqlx::Pool` 放进 `App`
  （`App` 的 `snapshot`/`restore` 是纯 JSON 逻辑状态；`Connection` 也不可序列化）。
- 启动时从领域表读取数据，构造 `App`，再 `Session::launch(seed, |_| App::from_rows(rows))`。
- 每次 `Session` 操作返回 `Ok` 后，把变化写入数据库（最好在一个事务里，按领域表
  `INSERT/UPDATE/DELETE`）。`session.app()` 可读取提交后的 `&App`（`App` 无需暴露额外接口）。
- 领域表需要自己维护 schema 版本/迁移；`trel-store-sqlite` 的内部表不能当作领域表使用。

`rusqlite` 最小示意（错误类型按项目统一转换；完整可编译测试见
[`crates/trel-runtime/tests/handwritten_rusqlite.rs`](../crates/trel-runtime/tests/handwritten_rusqlite.rs)）：

```rust
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    id: String,
    title: String,
    done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct NotesApp {
    notes: Vec<Note>,
}

impl NotesApp {
    fn from_rows(rows: Vec<Note>) -> Self {
        Self { notes: rows }
    }
}

fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS notes (
             id       TEXT PRIMARY KEY,
             title    TEXT NOT NULL,
             done     INTEGER NOT NULL DEFAULT 0,
             position INTEGER NOT NULL
         );",
    )
}

fn load_notes(conn: &Connection) -> rusqlite::Result<Vec<Note>> {
    let mut stmt = conn.prepare("SELECT id, title, done FROM notes ORDER BY position ASC")?;
    let rows = stmt.query_map([], |row| {
        Ok(Note {
            id: row.get(0)?,
            title: row.get(1)?,
            done: row.get::<_, i64>(2)? != 0,
        })
    })?;
    rows.collect()
}

fn save_notes(conn: &mut Connection, notes: &[Note]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM notes", [])?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO notes (id, title, done, position) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (position, note) in notes.iter().enumerate() {
            insert.execute(params![
                note.id,
                note.title,
                note.done as i64,
                position as i64
            ])?;
        }
    }
    tx.commit()
}
```

前台循环中的“先 Session 后落库”模式：

```rust
let mut conn = Connection::open("data/notes.sqlite3").expect("open sqlite");
init_schema(&conn).expect("schema");
let initial = load_notes(&conn).expect("load notes");
let mut session = Session::launch(7, |_| NotesApp::from_rows(initial));

// 任意成功转换之后：
if let Ok(report) = session.act("notes/add", Action::Click, None) {
    if let Err(error) = save_notes(&mut conn, &session.app().notes) {
        eprintln!("persist failed after rev {}: {error}", report.rev);
        // 取舍：Session 已提交，但 SQLite 写入失败。
        // 可选：重试、进入“未持久化”错误状态、或对可撤销操作调用 session.undo()
        // 并再次 save_notes 补偿（非撤销操作如 signal/on_event 不能靠 undo 回滚）。
    }
}
```

**失败处理注意**：宿主自有库的“Session 提交”和“SQLite 提交”不是同一个事务。若需要
“保存失败则回滚内存状态”的强一致语义，可在提交前显式判断/预写（例如先对即将执行的
操作做校验并在事务中保存、成功后再 `Session` 提交），或改用 6.2 的运行时存储钩子（它
在提交前调用 `save_to_store`，失败会回滚内存转换）。仅在 `Ok` 后保存的简单模式在写入
失败时需要自行补偿/上报，不能静默忽略。

**可编译参考**：[`crates/trel-runtime/tests/handwritten_rusqlite.rs`](../crates/trel-runtime/tests/handwritten_rusqlite.rs)
直接使用 `rusqlite::Connection` 建立显式领域表（`projects`/`tasks`，含列类型、外键
`tasks.project_id REFERENCES projects(id) ON DELETE CASCADE` 与 `idx_tasks_project` 索引），
启动时读行并经 `Session::launch(seed, |_| DomainApp::from_rows(...))` 构造应用；每次成功
提交后把 `session.app()` 在单个事务里写回。测试覆盖：

- 成功提交后 `session.app()` 与数据库行一致，跨重启（重新打开连接、读行、启动新
  `Session`）恢复持久化状态与 `state_hash`；
- 领域转换失败（空标题 `validation/field`、未知任务 `not-found`）后 Session（含 `rev`）
  与 SQLite 均保持不变；
- `act`/`undo`/`redo` 等成功提交都经宿主事务持久化；
- 注入“Session 已提交但宿主 SQL 写入失败”后，利用可撤销操作的 `session.undo()` 补偿
  回滚内存状态并重新持久化（非撤销的 signal/on_event 提交不能这样补偿，需要重试/上报
  或改用 6.2 的 `Store` 钩子）；
- 外键约束拒绝指向不存在项目的任务行，并清理临时数据库文件。

### 6.2 运行时托管：`Store` trait 与 `Session::launch_with_store`

`trel-store` 的模型是**集合化的有序 JSON 行**（不是领域 schema）：

```rust
pub trait Store: Send {
    /// 集合从未写入过返回 Ok(None)；已存在但为空返回 Some(vec![])。
    fn load_rows(&mut self, collection: &str) -> Result<Option<Vec<Value>>, StoreError>;
    /// 原子替换整个集合；每行必须是带唯一非空字符串 id 的 JSON 对象。
    fn save_rows(&mut self, collection: &str, rows: &[Value]) -> Result<(), StoreError>;
}
```

约束：

- 集合名 1..=128 个 ASCII 字母/数字/`_`/`-`；每行是 JSON object，带唯一非空 `id`
  字符串（≤256 字节，不含控制字符）；行顺序按保存顺序保留；`save_rows` 必须原子，
  失败时保持集合原有内容与存在性。
- `MemoryStore` 是默认内存实现；`trel-store-sqlite::SqliteStore` 把行存在内部表
  `trel_rows(collection, position, id, data)` 中，每次 `save_rows` 在单个 SQLite 事务中
  删除并重插整个集合；集合存在性记录在 `trel_collections`/`trel_meta`（schema version 1）。
- `trel_store_sqlite::open_store(&StoreConfig, project_dir)`：`StoreConfig::sqlite()` /
  `sqlite_at("data/notes.sqlite3")` / `memory()`；sqlite 路径必须是项目内相对
  `.sqlite3`/`.sqlite`/`.db` 路径（拒绝绝对路径、`..`、反斜杠、逃逸符号链接），运行时
  环境变量 `TREL_STORE_PATH` 可覆盖路径。

钩子与生命周期：

```rust
let store: Box<dyn Store> =
    trel_store_sqlite::open_store(&StoreConfig::sqlite_at("data/notes.sqlite3"), Path::new("."))
        .map_err(|error| UserError::new("store/error", error.to_string()))?;

let session = Session::launch_with_store(
    7,
    SessionConfig::default(), // 可用 SessionConfig::lightweight() 等
    store,
    NotesApp::init,
)?;
```

- 启动（`launch_with_store`）：先调用 `init` 构造 `App`，再调用
  `app.load_from_store(&mut *store)?`；返回 `Ok(true)` 表示已加载；返回 `Ok(false)` 表示
  新存储，运行时随后调用 `app.save_to_store(&mut *store)?` 写入初始种子状态。任一失败
  直接返回 `Err`，不会创建 `Session`。
- 每次**已提交的变更**（`act`/`invoke`/`on_event`/信号/`wait` 的每一步、`undo`/`redo`、
  检查点恢复等）在真正提交前调用 `save_to_store`：
  - 保存失败时回滚本次内存转换（恢复 `App` 快照与 RNG），返回该错误；不写日志、不递增
    `rev`。
  - `undo`/`redo` 保存失败会恢复撤销栈并回滚 `App`/计时器/taint，返回错误。
  - `signal_batch` 在所有事件处理完后、提交前保存；失败恢复批次前状态。
  - `restore_checkpoint` 在校验通过后、提交前保存；失败恢复调用前进度。
  - `rollback_chain`（信号环/错误回滚）也会保存以保持存储与回滚后的内存一致。
- 因为保存发生在提交前，**运行时挂钩模式提供“保存失败自动回滚”的强一致语义**，但代价
  是每次提交重写整个集合（生成器的限制），且只适合记录行集合。

最小手写 `Store` 钩子示意：

```rust
use serde_json::{json, Value};
use trel_runtime::*;

impl App for NotesApp {
    // ... 其它必需方法 ...

    fn load_from_store(&mut self, store: &mut dyn Store) -> Result<bool, UserError> {
        let Some(rows) = store
            .load_rows("notes")
            .map_err(|error| UserError::new("store/error", error.to_string()))?
        else {
            return Ok(false); // 新存储：运行时随后调用 save_to_store 写种子
        };
        self.notes = rows
            .into_iter()
            .map(|row| {
                let id = row
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| UserError::new("store/corrupt", "missing row id"))?
                    .to_string();
                let title = row
                    .get("title")
                    .and_then(Value::as_str)
                    .ok_or_else(|| UserError::new("store/corrupt", "missing title"))?
                    .to_string();
                let done = row.get("done").and_then(Value::as_bool).unwrap_or(false);
                Ok(Note { id, title, done })
            })
            .collect::<Result<Vec<_>, UserError>>()?;
        Ok(true)
    }

    fn save_to_store(&self, store: &mut dyn Store) -> Result<(), UserError> {
        let rows: Vec<Value> = self
            .notes
            .iter()
            .map(|note| json!({ "id": note.id, "title": note.title, "done": note.done }))
            .collect();
        store
            .save_rows("notes", &rows)
            .map_err(|error| UserError::new("store/error", error.to_string()))
    }
}
```

如果手写应用还希望被 `trel-proto`/CLI 的通用启动路径以存储模式启动，可同时实现
`AppInit::store_config()` 返回 `Some(StoreConfig::sqlite_at("data/notes.sqlite3"))`。

### 6.3 生成式 `trel-store-sqlite` 的定位

- 生成式 `app.store = "sqlite"` 应用会生成 `src/generated/store.rs`（集合名 = 记录集合名，
  行 = 记录的 JSON，带唯一 `id`）、`AppInit::store_config` 和
  `load_from_store`/`save_to_store` 钩子；参考 `examples/tasks-sqlite/`。
- 它是**集合行存储**：内部 `trel_rows` 只有 `collection/position/id/data` 四列，数据在
  `data` 里是整段 JSON 文本；没有领域列、索引、外键或增量更新，每次写入替换整个集合。
  不要把它当作通用领域 schema/迁移工具，也不要在同一个数据库里混用它的内部表作为业务表。
- 手写应用若只需要“一组记录”的持久化，用 `SqliteStore` + 钩子最省事；若需要领域表/
  SQL 查询/部分更新/大数据量，按 6.1 用 `rusqlite`/`sqlx` 自己建表（`SqliteStore` 也会
  拒绝 schema version 非 1 的数据库文件）。

---

## 7. 字体注册

渲染器**不打包、不下载**字体，只把宿主提供的本地 `.ttf`/`.otf`/`.ttc`（或内存字节）
注册进 GPUI 的 `TextSystem::add_fonts`；实际使用哪个 family 仍由主题的 `--font-display`/
`--font-body`/`--font-mono` 解析（`FontStack::parse` 会加平台 CJK 回退）。默认主题解析
为系统字体族。

### 7.1 API 用法

```rust
use gpui::FontStyle;
use trel_render_gpui::{font_from_bytes, FontAsset, RenderOptions};

let options = RenderOptions::default()
    .title("Fonts Demo")
    // 目录（非递归）：扫描其中允许的字体文件
    .font_dir("assets/fonts")
    // 单个字体文件
    .register_font_file("assets/fonts/Inter-Regular.ttf")
    // 内存字节：RenderOptions 构建器返回 Result<Self, FontError>
    .font_from_bytes("MyMono", std::fs::read("assets/fonts/MyMono-Regular.ttf")?, 400, FontStyle::Normal)?;

// 或者先得到 FontAsset，再 register_font_asset
let bytes = std::fs::read("assets/fonts/Display-Bold.ttf").expect("read font");
let asset: FontAsset = font_from_bytes("Display", bytes, 700, FontStyle::Normal)?;
let options = options.register_font_asset(asset);
```

- `open_window` / `run` / `open_window_with_config` 在创建窗口前自动调用
  `options.register_fonts(cx)`；失败会通过窗口打开错误返回（`FontError` 可转
  `gpui::Error`），成功时注册报告可从 `TrelView::font_registration()` 读取
  （`registered`、`total_bytes`、`warnings`）。
- 直接构造 `TrelView::new` 时先手动 `options.register_fonts(cx)?`，或使用
  `trel_render_gpui::fonts::register_font_file(cx, path)` /
  `register_font_dir(cx, dir)` / `register_font_assets(&text_system, assets)`。
- `FontError` 是结构化错误（`EmptyPath`、`UnsupportedExtension`、`NotFound`、
  `NotRegularFile`、`SymbolicLink`、`NotDirectory`、`TooLarge`、`TooManyFonts`、
  `TotalTooLarge`、`EmptyFontName`、`InvalidFontName`、`InvalidWeight`、`EmptyFontData`、
  `InvalidFontData`、`NoUsableFonts`、`Io`、`TextSystem`）。显式文件/资产错误直接返回
  `Err`；目录扫描中被跳过的条目记录为 `FontWarning`。
- 注册是“加入字体系统”，不会自动更改主题 token 的 family 名：要实际显示自定义字体，
  主题的 `--font-body` 等需指向对应字体族/回退也可以依赖 GPUI 的匹配；不确信时先用
  `options.resolved_theme().fonts` 检查解析结果。渲染器不会联网或下载字体
  （`text::font_resource_policy()`）。

### 7.2 macOS `.app` 包路径辅助函数

打包后的 `.app` 通常把字体放进 `MyApp.app/Contents/Resources/Fonts/`；`trel-platform-macos` 的
`bundle_fonts_dir()` / `bundle_resources_dir()` / `resources_dir_from_exe()` 已提供同一推导
（无 bundle 时返回 `None`），可直接用于 `RenderOptions::font_dir`。也可以手写等价逻辑：

```rust
use std::path::PathBuf;
use trel_render_gpui::RenderOptions;

/// 解析当前可执行文件所在 `.app` 包的 `Contents/Resources/Fonts`；开发环境/无该目录时返回 None。
fn macos_bundle_font_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    // .../MyApp.app/Contents/MacOS/MyApp -> .../MyApp.app/Contents
    let contents = exe.parent()?.parent()?;
    let dir = contents.join("Resources").join("Fonts");
    // 必须真实存在且是目录；不存在时跳过，避免 font_dir 报 NotFound/NoUsableFonts。
    dir.is_dir().then_some(dir)
}

let mut options = RenderOptions::default().title("My App");
if let Some(fonts) = macos_bundle_font_dir() {
    options = options.font_dir(fonts);
}
// 开发运行（target/debug/my_app）时通常没有 bundle 目录，可再附加开发环境字体路径。
```

注意：校验规则拒绝符号链接，因此 `.app` 的 `Contents/Resources/Fonts` 里必须是**真实
文件**（不能是指向别处的 symlink），`Fonts` 目录本身也不能是 symlink；打包脚本要实际
拷贝字体。目录存在但没有任何可用字体时 `font_dir` 会返回 `FontError::NoUsableFonts`；
只对非空且确实含字体的目录调用 `font_dir`，或接受错误并回退系统字体。

### 7.3 校验限制一览

| 限制 | 值 / 行为 |
|---|---|
| 扩展名 | 仅 `.ttf`、`.otf`、`.ttc`（大小写不敏感） |
| 单文件大小 | ≤ `MAX_FONT_FILE_BYTES` = 32 MiB（目录、显式文件、内存字节都适用） |
| 目录扫描 | 非递归、按文件名排序；≤ `MAX_FONT_DIR_FILES` = 32 个文件；合计 ≤ `MAX_FONT_DIR_BYTES` = 128 MiB；超过即返回错误 |
| 路径类型 | 必须是普通文件/目录；空路径、不存在、符号链接（文件或目录）、目录当文件/文件当目录都拒绝 |
| 容器魔数 | 校验 TTF（`00 01 00 00` / `true`）、OTF（`OTTO`）、TTC（`ttcf`）签名 |
| 内存资产 | `name` trim 后非空、≤128 个字符且无控制字符；`weight` 必须在 100..=900；字节非空且 ≤32 MiB；一批资产合计 ≤128 MiB |
| 去重与警告 | 同一批次中字节完全相同的重复项去重并记入 `warnings`；目录中不支持/非法文件被跳过并记入 `warnings`；没有可用字体时 `NoUsableFonts` |
| 原子性 | 一次 `register_fonts` 中校验失败不会改变 GPUI 已有的字体集合 |

---

## 8. 无障碍（AccessKit）

**更正旧文档说法**：GPUI 0.3 **内置** AccessKit 支持：

- 每个窗口都会构建 AccessKit 树并交给平台适配器；元素可以通过
  `Element::a11y_synthetic_children(&mut prepaint, &mut A11ySubtreeBuilder)` 添加合成子节点，
  使用 `A11ySubtreeBuilder::synthetic_node_id(key)` / `push_child(id, node)` /
  `parent_node()` 构建节点与属性。
- 动作通过 `StatefulInteractiveElement::on_a11y_action(action, listener)` 或
  `Window::on_a11y_action(node_id, action, listener)` 注册（监听器收到
  `Option<&accesskit::ActionData>`、`&mut Window`、`&mut App`）；GPUI 会在平台无障碍
  请求到达时按节点 id 分派。
- 平台适配器在 macOS（`gpui_platform_macos` 使用 `accesskit_macos`）、Windows
  （`accesskit_windows`）与 Linux 平台后端已接入。

此前 `crates/trel-render-gpui/src/accessibility.rs` 的模块注释与
`NATIVE_RENDERER_GUIDE.md` 中“GPUI 0.3 没有窗口无障碍挂载点、Windows UIA 必须由宿主自建
`UiaBridge`、macOS 尚未桥接”的描述是**错误**的；相关文档已修正，Trel 现已接入 GPUI 内置
AccessKit：`TrelView` 在 `window.is_a11y_active()` 时通过根容器的 `a11y_synthetic_children`
发布保留语义父子层级的合成节点（稳定 hash `NodeId`、角色/标签/值/说明/状态、上一帧物理像素
bounds；`Window` 根映射到渲染容器，仅顶层语义节点挂在根容器下）。`Window::on_a11y_action`
注册的 Click/Focus/SetValue 行为：

- Click：按节点声明的 `Click`/`Press` 转发 `ActionEvent`；
- Focus：转发 `ActionEvent` 的同时把原生 GPUI 焦点移到该节点（`focused_node_id` 与键盘焦点
  同步；禁用节点不抢焦点）；
- SetValue/SetText：从 `ActionData::Value`/`NumericValue` 填充 `ActionEvent.arg`；对可编辑
  输入更新本地草稿（清 IME 标记、光标移到末尾、按 `max-length` 截断）并触发
  `on_text_change`，对 Slider/Rating/Combobox/Checkbox 等已有本地预览的控件更新预览并触发
  `on_value_change`，同时仍通知 `on_action` 供宿主调用 `Session::act(..., arg)` 提交。

宿主可直接在 `on_action` 里把 `ActionEvent { node_id, role, action, arg }` 一对一交给
`Session::act(&node_id, action, arg.as_deref())`。`TrelView::handle_accessibility_action`
暴露同一本地效果 + 回调入口（供测试/自建宿主使用）。`crates/trel-render-gpui/tests/a11y_integration.rs`
在 mock 平台激活真实 GPUI a11y 树并校验层级、Focus 真实焦点与 SetValue 草稿/值预览/回调；
真实屏幕阅读器交互（VoiceOver/Narrator/NVDA/Orca）仍需各平台桌面手工核对。
`UiaBridge` 仅保留给不走 GPUI 适配器的非 GPUI/自建窗口宿主。

当前仍可用的纯映射辅助（跨平台、无需窗口，便于测试/自定义适配）：

```rust
use trel_render_gpui::accessibility::{build_tree, build_tree_with_bounds};
use trel_core::SemanticTree;

let tree: SemanticTree = /* ... */;
let mapped = build_tree(&tree); // 返回 AccessibilityTree（AccessKit TreeUpdate + id 映射）
// 带物理像素边界 (x0, y0, x1, y1)：
let with_bounds = build_tree_with_bounds(&tree, |node_id| {
    (node_id == "save").then_some((10.0, 20.0, 100.0, 44.0))
});
```

它们复用 `trel_platform_windows::accessibility::{map_role, map_action, AccessibilityTree}`
的纯语义树→AccessKit 映射（全部角色/状态/动作/可选边界；`Hover` 等无 AccessKit 对应
动作返回 `None`），供非 GPUI 宿主、自建窗口或测试继续使用。

---

## 9. 参考实现、运行与验证

### 9.1 仓库内参考

| 文件 | 内容 |
|---|---|
| [`crates/trel-render-gpui/examples/session_counter.rs`](../crates/trel-render-gpui/examples/session_counter.rs) | 最小 `CounterApp` + `Session::launch` + `RenderOptions::on_action`/`on_text_change` 队列 + 前台循环 + `TrelView::set_tree`。 |
| [`crates/trel-render-gpui/examples/async_host.rs`](../crates/trel-render-gpui/examples/async_host.rs) | 模拟后台 producer 线程通过 `std::sync::mpsc` 发送 `SignalEvent`，前台 16ms tick 合并成批调用 `Session::signal_batch`，失败回滚并重发 `session.tree()`；含 Stop 按钮与 `StreamApp`。 |
| [`crates/trel-render-gpui/examples/opencode_sse_host.rs`](../crates/trel-render-gpui/examples/opencode_sse_host.rs) + [`crates/trel-render-gpui/examples/support/opencode_sse.rs`](../crates/trel-render-gpui/examples/support/opencode_sse.rs) | 真实 tokio 多线程 runtime（后台线程）+ 最小 HTTP/1.1 SSE 客户端（chunked/Content-Length/close、重连退避、`retry:`、`[DONE]`）+ OpenCode 事件到 `stream.delta`/`stream.replace`/`stream.done`/`stream.error` 的映射，经有界 tokio mpsc 到前台 64 条批次 `Session::signal_batch`；`TREL_SSE_URL` 配置 URL，默认 `http://127.0.0.1:4096/event`。 |
| [`crates/trel-render-gpui/tests/opencode_sse_host.rs`](../crates/trel-render-gpui/tests/opencode_sse_host.rs) | SSE 解析/映射/退避纯测试 + 本地 `tokio::net::TcpListener` mock chunked/close-delimited SSE 端到端：真实 `Session` + `TrelView::set_tree` 流式追加、64+7 分批、失败批次回滚、聚焦输入草稿/IME 保留与 `retry:` 重连续传。 |
| [`crates/trel-render-gpui/tests/runtime_integration.rs`](../crates/trel-render-gpui/tests/runtime_integration.rs) | mock-platform 端到端：`on_action`、`on_text_change`（跳过 composing）、`set_tree`、undo/redo 与 Session 树一致。 |
| [`crates/trel-render-gpui/tests/input_contracts.rs`](../crates/trel-render-gpui/tests/input_contracts.rs) | Enter 提交/Shift+Enter/IME 组合守卫、macOS 行/文档编辑键、流式 `set_tree` 保持草稿/焦点/IME 的 mock 测试。 |
| [`crates/trel-render-gpui/tests/a11y_integration.rs`](../crates/trel-render-gpui/tests/a11y_integration.rs) | 激活 GPUI 内置 AccessKit 并校验 Trel 语义节点发布到 `debug_a11y_tree_json`。 |
| [`crates/trel-runtime/tests/handwritten_rusqlite.rs`](../crates/trel-runtime/tests/handwritten_rusqlite.rs) | 6.1 宿主自有 `rusqlite` 领域库：显式 schema/外键/索引、启动读行构造 `App`、提交后事务写回、失败转换不改变 Session/SQLite、undo/redo 持久化、宿主写失败后的补偿回滚、跨重启恢复与外键约束断言。 |
| [`crates/trel-runtime/tests/handwritten_store_guide.rs`](../crates/trel-runtime/tests/handwritten_store_guide.rs) | 手写 `DomainApp` + `SqliteStore`：`projects`/`tasks` 集合行映射、`Session::launch_with_store` 启动加载与提交后持久化、失败不落盘、undo 持久化与跨会话重启断言。 |
| [`crates/trel-render-gpui/tests/board_drag.rs`](../crates/trel-render-gpui/tests/board_drag.rs) / [`examples/board_drag.rs`](../crates/trel-render-gpui/examples/board_drag.rs) | 3 列看板拖拽（同列重排、跨列、空列）与 `on_host_event → Session::act_drag` recipe。 |
| [`crates/trel-render-gpui/tests/chat_stream.rs`](../crates/trel-render-gpui/tests/chat_stream.rs) / [`examples/chat_stream.rs`](../crates/trel-render-gpui/examples/chat_stream.rs) | 1000 条虚拟化消息 + RichText 流式追加/粘底与增量缓存统计；基准 `trel-bench -- --quick --only chat`。 |
| `crates/trel-runtime/tests/runtime_*.rs` | 运行时契约：批处理与回滚、宿主事件、存储钩子、检查点、补丁、策略等。 |
| `examples/tasks-sqlite/` | 生成式 SQLite 应用（`store = "sqlite"` 的 `src/generated/store.rs` 与跨重启测试）。 |
| [`NATIVE_RENDERER_GUIDE.md`](NATIVE_RENDERER_GUIDE.md) | 原生渲染器主题/布局/角色/限制/迁移总览（无障碍段以主分支修正为准）。 |

### 9.2 运行示例与检查

```sh
# 交互式示例（需要桌面显示环境）
cargo run -p trel-render-gpui --example session_counter
cargo run -p trel-render-gpui --example async_host
cargo run -p trel-render-gpui --example opencode_sse_host

# 编译检查示例（使用工作区已构建依赖与 Cargo.lock）
cargo check -p trel-render-gpui --example async_host --locked
cargo check -p trel-render-gpui --example opencode_sse_host --locked

# 运行时与渲染器集成测试（不需要 GPU/显示器）
cargo test -p trel-runtime --locked
cargo test -p trel-render-gpui --test runtime_integration --locked
cargo test -p trel-render-gpui --test opencode_sse_host --locked
cargo test -p trel-render-gpui --locked

# 契约一致性
cargo test -p trel-contract-tests --locked

# 仓库统一门禁（fmt + clippy + 全量测试 + rustdoc + 示例门禁）
sh scripts/check.sh
```

注意：`trel-render-gpui` 依赖 GPUI 0.3.0，其依赖图当前需要 Rust 1.100+，高于工作区其余
crate 的 MSRV 1.85；`trel-contract-tests`/`trel-bench` 依赖它所以也不参与 1.85 MSRV 检查。
长时间流式会话可关注 [BENCHMARKS.md](BENCHMARKS.md) 中的基准（`trel-bench`），并在真实
聊天负载下用 `TrelView::rich_cache_stats` / `virtual_stats` 观察缓存与虚拟化行为。
