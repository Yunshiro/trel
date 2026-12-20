# Trel — MVP：无头内核垂直切片

> 项目名 **Trel**（正式名称，沿用 [1.md](1.md) 的工作代号；方案原文未作改动）。

这是 [1.md](1.md) 方案中 **M1「无头内核」** 的可运行 MVP。它把方案里最核心、也最容易证伪的闭环先打通：

```
app.toml（只声明事实） ──► trel-spec 校验（结构化诊断） ──► trel-codegen 生成明文 Rust
        │                                                        │
   rules.rs（手写纯逻辑钩子） ──────────────────────────────────┤
                                                                 ▼
  trel CLI / JSON-RPC 会话 ──► trel-runtime（纯状态机 / 语义动作 / 虚拟时钟 / 撤销 / 日志）
                                                                 ▼
                                        语义树（稳定 ID + origin 来源标注）+ 增量观察 + 确定性重放
```

不含 GPU 渲染、文本整形、布局引擎和原生窗口；这些属于 M0/M2 及之后（见文末「MVP 边界」）。

## 外部用户：安装与使用

前提：Rust stable 1.80+。项目暂未发布到 crates.io，直接从 GitHub 使用。

### A. 当 CLI / 脚手架用（最快做一个小应用）

```bash
cargo install --git https://github.com/Yunshiro/trel.git trel-cli --bin trel --locked

trel new notes --dir notes        # 默认生成 trel = { git = "https://github.com/Yunshiro/trel.git", branch = "main" }
cd notes
trel gen                          # 生成 src/generated/* 与 tests/generated_*.rs
trel check                        # 规格校验 + 漂移检查 + cargo check
trel test                         # 生成测试 + 手写测试
trel run --headless --detach --seed 7
trel preview --serve --open --port 4173   # 打开 http://127.0.0.1:4173/，可点可输入
trel stop
```

- 在仓库内本地开发时直接 `cargo build -p trel-cli` 用 `target/debug/trel`；`trel new notes --trel-path "$PWD/crates/trel"` 可让新项目依赖本地源码而不是 GitHub。
- 想锁定到某个提交：把生成的 `Cargo.toml` 里依赖写成 `trel = { git = "https://github.com/Yunshiro/trel.git", rev = "<commit>" }`。

### B. 当 Rust 库用（语义树 → HTML 组件 / 主题 token）

```toml
[dependencies]
trel = { git = "https://github.com/Yunshiro/trel.git", branch = "main" }
```

```rust
use trel::prelude::*;
use trel::render_html::{render_document, RenderOptions};

fn main() {
    let screen = Node::new("screens.Demo", Role::Screen, "Demo")
        .child(Node::new("screens.Demo/heading", Role::Heading, "Demo"))
        .child(
            Node::new("screens.Demo/card", Role::Card, "Quick actions").children(vec![
                Node::new("screens.Demo/name", Role::TextInput, "Project name").value("trel-demo").required(true),
                Node::new("screens.Demo/notify", Role::Switch, "Email notifications").checked(true),
                Node::new("screens.Demo/row", Role::Row, "Actions").children(vec![
                    Node::new("screens.Demo/save", Role::Button, "Create project").action(Action::Click),
                    Node::new("screens.Demo/cancel", Role::Button, "Cancel").action(Action::Click),
                ]),
            ]),
        );
    let tree = SemanticTree::new(Node::new("app", Role::Window, "Demo").child(screen));
    let html = render_document(&tree, &RenderOptions::default());
    std::fs::write("demo.html", html).expect("write demo.html");
}
```

`cargo run` 后打开 `demo.html` 是一个自包含的 Geist Light 页面（组件与状态参数见组件画廊和 `trel catalog preview_roles`）。需要会话、状态机、测试宏或交互式预览时，用方式 A 生成的项目，或直接克隆仓库。

### C. 克隆仓库直接跑示例

```bash
git clone https://github.com/Yunshiro/trel.git
cd trel
cargo build -p trel-cli
cd examples/tasks && ../../target/debug/trel check && ../../target/debug/trel test
```

示例的静态预览都在 `examples/tasks/previews/`（浏览器直接打开 `components.html`、`tasks.html`、`tasks-dialog.html`、`tasks-toast.html`、`tasks-drawer.html`）。

## 快速开始

环境：Rust stable（1.80+ 即可，本机用 1.96 验证）。

```bash
cd trel   # 仓库根目录
cargo build -p trel-cli                 # 产物：target/debug/trel
alias trel="$PWD/target/debug/trel"     # 或者直接用绝对路径

cd examples/tasks
trel check                              # 规格校验 + 漂移检查 + cargo check
trel test                               # 9 个生成测试 + 13 个手写测试
trel run --headless --detach --seed 7   # 启动确定性无头会话
trel describe
trel invoke tasks_create '{"title":"Buy milk","priority":"High"}'
trel act screens.Tasks/toolbar/new click
trel act dialog.TaskForm/title set-text "Plan release"
trel act dialog.TaskForm/priority set-value High
trel act dialog.TaskForm/primary click
trel tree --role row
trel observe --since 4
trel expect state 'tasks.items | any(.title == "Buy milk")'
trel trace --last 3
trel undo
trel preview --out previews/tasks.html --open   # 把当前语义树渲染成自包含 HTML 预览（Geist Light 主题）
trel stop

# 交互式预览：浏览器里点击/输入直接驱动同一个会话（另开一个终端，会话保持运行）
trel run --headless --detach --seed 7
trel preview --serve --open --port 4173         # 打开 http://127.0.0.1:4173/ ，Ctrl+C 只停预览服务
```

仓库里已经预生成了三张可视化预览（可直接用浏览器打开，或看同名 PNG）：

- `examples/tasks/previews/tasks.png` — Tasks 主界面（工具栏按钮、筛选下拉、表格、复选框、优先级徽标）
- `examples/tasks/previews/tasks-dialog.png` — 新建对话框 + 字段校验错误态（禁用背景、输入框 invalid、下拉框、主/次按钮）
- `examples/tasks/previews/tasks-toast.png` — 选中行 + 删除后的 toast（启用后的批量按钮、选中行左侧 ink 标记）
- `examples/tasks/previews/components.png` — 组件画廊（按钮全状态、图标按钮/悬停提示、输入框/多行输入/下拉、复选/单选/开关、标签/头像、进度、加载/骨架屏、标签页、横幅、滚动条、空态）
- `examples/tasks/previews/tasks-drawer.png` — Tasks 界面右侧打开的 Drawer（筛选与视图：下拉、开关、复选、主/次按钮 + 背景遮罩）

从零新建一个项目（模板与 Tasks 同构，app 名 `notes`、记录 `Item`、屏 `Notes`）：

```bash
trel new notes --dir /tmp/notes   # 默认依赖 GitHub 上的 trel；加 --trel-path "$PWD/crates/trel" 用本地源码
cd /tmp/notes
trel gen && trel check && trel test
trel run --headless --detach --seed 3 && trel describe && trel stop
```

## 已实现的东西

### 1. Workspace

| crate | 职责 |
|---|---|
| `trel-core` | 几何无关核心类型：`Uuid`、`Date`、`Action`（封闭枚举）、`Node`/`Role`/`Origin`/`Trust`/`Source` 语义树、`IntentSpec`、`Effect`（`Notify`/`Timer`）、`HostEvent`、`TransitionOutcome`、`UserError`、类型化参数解析 helper |
| `trel-theme` | 内置设计系统 token（来自 `DESIGN.md` 的 Vercel Geist Light：6 级中性灰、发丝线、Geist/Geist Mono/Noto Sans SC 字体栈、6/8/12 圆角、轻阴影、动效参数）+ `:root` CSS 变量 |
| `trel-render-html` | 语义树 → 自包含 HTML/CSS 预览渲染器：主/次/禁用按钮、文本输入/下拉（含校验错误）、复选框、可排序表头、徽标、对话框、toast、空态、响应式与 `prefers-reduced-motion`；是视觉预览层，不是 GPU 渲染器 |
| `trel-spec` | `app.toml` 事实模型、手动校验（JSON Pointer 定位、`expected`、稳定 `TREL-SPEC-xxxx` 诊断码）、`trel explain` 规则表、规格指纹 |
| `trel-codegen` | 规格 → 明文可读 Rust：类型/枚举/草稿、屏幕 `State`/`Intent`/`apply`/`build_screen`、表单模块、`App` 组合、`capabilities.json`、默认模式测试 |
| `trel-runtime` | 对象安全的 `App` trait、确定性 `Session`：意图 schema 校验与默认值、语义动作前置校验（存在/动作允许/启用/参数）、纯转移、effect 执行、虚拟时钟定时器、undo 快照栈、事件日志、语义树 diff 观察、受限状态查询语言、预算裁剪 |
| `trel-test` | 非泛型 `TestApp`（`#[trel::test]` 直接写 `app: &mut TestApp`）：`act`/`act_with`/`invoke`/`expect_state`/`expect_node`/`wait`/`undo`/`snapshot_tree`（`TREL_BLESS=1` 或 `trel bless` 更新） |
| `trel-macros` | `#[trel::test(screen = "Tasks", seed = 7)]` 轻量属性宏，只负责构造 `TestApp::new::<TasksTestApp>(seed)` |
| `trel-proto` | 本机 Unix domain socket 上的逐行 JSON 会话协议；每会话随机 token（0600 权限描述符与 socket）；`shutdown` 优雅退出 |
| `trel-cli` | `trel` 二进制：`new/gen/check/test/bless/run/describe/tree/act/invoke/observe/expect/trace/wait/undo/stop/preview/explain/catalog/docs` |
| `trel` | 门面 crate：`trel::prelude::*`、`trel::test::TestApp`、`trel::proto`、`trel::render_html`、`trel::theme`、`#[trel::test]` |
| `examples/tasks` | 方案 6.1/6.3 的 Tasks 示例：`table` + `form` 模式、`rules::seed_tasks` / `rules::clean_draft` 钩子、语义快照、HTML 预览与测试；`previews/` 下预生成三张预览页 + PNG 截图 |

### 2. 规格与代码生成

- `app.toml` 只允许声明事实；未知 key 直接以 `TREL-SPEC-0011` 拒绝（不能写条件、表达式、样式）。
- 校验覆盖：`schema` 版本、记录字段类型语法（`Uuid`/`Bool`/`Date`/`Text(min..=max)`/枚举/`?`）、枚举引用、`id = "Uuid"` 主键、路由、表列/排序/筛选/选择/批量动作、表单字段、`open_from` 引用、intent 的 `risk`/`confirm`/`undoable` 组合、`handler`/`init` 路径、MVP 范围（单 `table` 屏 + 至多一个 `form` 对话框）。
- 生成的每个 `.rs` 文件头带 `spec-hash` 与 `do not edit by hand`；`trel check` 重新在内存中生成并比对：
  - 手改生成文件 → `TREL-GEN-0001`
  - 规格变了未重新生成 / 文件缺失 → `TREL-GEN-0002`
  - `src/generated/` 多出孤儿文件 → `TREL-GEN-0003`
- 生成代码是可读的普通 Rust：无 `dyn` 分发、无宏魔术、无运行时表解释；`capabilities.json` 同时导出为 `IntentSpec::schema(json!(...))` 供运行时校验。
- 钩子（`rules.rs`）：`clean_draft(draft, cx) -> Result<Record, UserError>`（返回 `UserError::field` 时错误挂到表单字段并保持对话框打开）、`init(cx) -> Vec<Record>`（种子数据）。不写 `handler` 时回退到生成的默认清洗器。

### 3. 运行时与确定性

- **意图是唯一入口**：`invoke`（Agent）与 `act`（语义动作）/表单提交都走同一个 `App::apply` 纯转移，返回 `TransitionOutcome { result, effects, delta, undoable }`。
- **输入校验**：`invoke` 入参先经 capability JSON Schema 校验/填默认值（`type`/`enum`/`objects`/`required`/`additionalProperties`/`items`/`minLength`/`maxLength`/`minimum`/`maximum`/`format: date|uuid`/`default`），失败时不改变状态、不增加 `rev`。
- **语义动作校验**：`act` 前运行时检查节点存在、动作在节点 `actions` 中、节点 `state.enabled == true`、带参动作有参数。模态对话框打开时背景控件 `enabled=false`。
- **副作用是值**：删除类意图返回 `Effect::Notify` + `Effect::Timer { after_ms: 5000 }`；定时器只在虚拟时钟上调度，`trel wait` 推进时间并回投 `HostEvent::TimerFired` 清除 toast。
- **撤销**：可撤销意图（manifest `undoable: true` 或 `TransitionOutcome::undoable`）在转移前做快照；`trel undo` 恢复快照与定时器堆。失败的转移会回滚状态与 RNG。
- **确定性**：种子 RNG（SplitMix64）生成 `cx.new_uuid()`；相同 seed + 相同操作序列 → 相同 `state_hash`、语义树与日志；`trel trace` 记录 `(seq, rev, ts_ms, actor, command, result, undoable, state_hash, effects)`。
- **语义树**：稳定 ID（行用记录主键 `row/<uuid>`）、封闭动作枚举、`origin { trust, source, author }`（静态 chrome 与 `app_data` 单元格区分，`user_content`/`agent_output` 构造器已备好）。
- **增量观察**：每次转移记录语义树快照；`observe --since <rev>` 返回 `added/removed/changed` 节点 ID，并与应用提供的领域 delta（`rows_added`/`rows_updated`/`rows_removed`）合并。继承性的 `enabled` 变化（例如模态打开禁用整个背景）会折叠为最上层节点，避免刷屏。
- **`describe` / `tree` 上下文经济**：`describe` 输出 `app/screen/rev/intents/state`，支持 token 预算（超预算依次裁剪 `toast/sort/selected/filters/...` 并标 `truncated`）；`tree` 前序扁平化，支持 `--role/--label/--depth/--budget/--cursor` 分页。
- **`expect`**：`expect state '<query>'` 支持 `path op literal` 与 `path | any|all(.field op literal)`（`== != < <= > >= contains`、`"str"`/数字/`true`/`false`/`null`）；`expect node <id> --role/--label/--value/--enabled/--checked/--selected/--action` 做节点字段断言。
- **会话协议**：`trel run --headless --detach` 生成随机 socket 路径与 token，后台拉起 `cargo run --bin <app.session>`，把 `{pid, socket, token, seed, bin}` 以 `0600` 写入 `.trel/session.json`；每条请求校验 token；`trel stop` 走 `shutdown` 并清理 socket 与描述符。

### 4. 示例 Tasks（`examples/tasks`）

- 记录 `Task { id, title: Text(1..=80), done: Bool, priority: Priority, due: Date? }`，枚举 `Priority = Low | Normal | High`。
- 表：`done` 复选框、`title` 可内联 `set-text`、`priority` 可内联 `set-value`、`due` 日期可内联 `set-text`（空串清空）、行 `select` 多选保持筛选状态、`edit` 按钮；工具栏新建/完成/删除按钮按选择状态启用/禁用；状态与优先级筛选；header 点击排序（同列再点切换升降序）。
- 对话框 `TaskForm`：`tasks_create`/`tasks_edit` 从工具栏与行按钮打开；提交先解析日期文本，再调用 `rules::clean_draft`，字段错误挂到 `dialog.TaskForm/title|due` 的 `state.invalid` 并保持打开；取消丢弃草稿。
- 能力清单（8 个）：`tasks_create`、`tasks_edit`、`tasks_complete`、`tasks_delete`、`tasks_toggle`、`tasks_set_filter`、`tasks_sort`、`tasks_select`，见 `examples/tasks/src/generated/capabilities.json`。
- 测试：`tests/generated_tasks.rs` 9 个（创建/撤销、空白校验、表单流程、表单校验、编辑流程、内联编辑、删除 effect+虚拟时钟+撤销、初始与操作重放确定性）；`tests/tasks.rs` 13 个（doc 风格 `#[trel::test]` + 语义快照 `tests/snapshots/tasks_after_create.json`、模态禁用、观察 delta、预算裁剪等）；`tests/preview.rs` 4 个（HTML 预览的按钮/表格/筛选/对话框错误态/选中行/toast/空态）。

### 5. 视觉预览层（`trel-theme` + `trel-render-html`）

- 设计语言按 `DESIGN.md` 的 **Vercel Geist Light** 落地：纯白画布、`#FAFAFA/#F5F5F5` 层级、`#EAEAEA/#D4D4D4` 发丝线、`#171717/#666666/#8F8F8F` 三级墨色、仅用于 live 状态点的 `#0070F3`、`Geist`/`Geist Mono`/`Noto Sans SC` 字体栈（无 Inter）、`6/8/12px` 圆角、`0 1px 2px rgba(0,0,0,.03)` 轻阴影。
- 页面骨架：1120px 双轨发丝线 + 区段交叉点 `+` 十字、顶部品牌条与 live 状态胶囊、紧字距大标题（`clamp(2.25rem,5.5vw,4rem)`、`-0.04em`、行高 `1.06`）、`stage` 区（工具栏 + 表格 + 统计条）、底部 mono 页脚。
- 组件（全部由语义树节点状态驱动，不是写死的静态 HTML）：
  - **Button**：Primary（实心 `#171717`、白字、44px 高、hover `#383838`、active 下移 1px）、Secondary（白底 + 1px 发丝线 + whisper 阴影、hover `#F5F5F5` + `#D4D4D4`）、小号行内按钮（32px）；`state.enabled=false` 渲染为禁用态（如空选择时的 Complete/Delete、模态打开时的背景按钮）；`focus-visible` 统一中性 halo。
  - **Input / Combobox**：对话框内文本框（label 在上、44px 高、6px 圆角、hover/focus 边框与 halo）、下拉触发器、必填星号、`description` 提示（如 `YYYY-MM-DD`、`OPTIONS: LOW, NORMAL, HIGH`）、`state.invalid` 时加粗边框 + 方形错误标记 + 错误文案；工具栏内联筛选下拉；表格行内 enum 徽标（High/Normal/Low 6px 圆点，保持黑白）。
  - **Checkbox / Radio / Switch**：18–20px 自绘方框（6px 圆角，checked 实心 `#171717` + 白色对勾）、圆形单选（选中 ink 圆点 + ink 环）、40×24 开关（开启 ink 轨道、白色旋钮右移，hover/focus/disabled 齐全）。
  - **IconButton**：方形纯图标按钮（`value` = 图标名：plus/x/search/more/check/chevron-down/chevron-right/pencil/trash/filter/sliders/download/refresh/external/menu/inbox，内置 24 网格 currentColor 线性 SVG）；`description` 支持 `primary` / `ghost` / `sm` / `lg` 组合；`busy` 时图标换成 spinner，`enabled=false` 禁用。子节点放一个 `tooltip` 就会把原生 title 换成自绘 hover/focus 气泡。
  - **Tooltip**：墨色小气泡 + 7px 箭头，placement 支持 `top / bottom / left / right`；既可作为 IconButton 子节点悬停/聚焦出现，也可作为静态示例独立渲染。
  - **Scrollbar**：8px 轨道 + 36% 圆角滑块，`value` 为 0–1 的位置比例（自动换算偏移与 `aria-valuenow`），`description="horizontal"` 切换横向；另外给表格/抽屉/对话框的原生滚动条也做了同款细样式。
  - **Empty state**：`empty` 角色 = 发丝线浅底面板 + 圆形 inbox 图标 + 标题 + 说明 + 可选操作按钮子节点。
  - **Drawer**：右侧滑出侧板（`description="left"` 可改左侧）：毛玻璃遮罩 + 白底发丝线面板 + `DRAWER` mono eyebrow/紧字距标题 + 可滚动内容区；作为窗口/屏幕子节点时以浮层渲染，内容由子节点自由组合（文本、分割线、下拉、开关、按钮等）。
  - **Textarea**：多行输入框，与 Input 同款边框/焦点 halo/invalid 错误态，可纵向 resize。
  - **Tag / Avatar**：胶囊标签（选中反色为 ink 底白字，`description` 可指定 ink/slate/low/live 圆点）；圆形头像（由 label 自动取首字母，sm/md/lg 三档）。
  - **Progress / Spinner / Skeleton**：6px 发丝进度条 + 百分比（无 `value` 时进入 indeterminate 滑动）；单色细环 spinner（sm/md/lg）；`#F5F5F5/#FAFAFA` 骨架屏闪烁（line/title/circle/pill/block 形状 + 自定义宽度）。
  - **Tabs**：mono 风格标签栏，选中项 ink 文字 + 2px ink 下划线，禁用项淡出。
  - **Banner**：发丝线提示条（ink 方形标记 + 标题 + 说明）；`description = "inverse"` 为黑底白字反色样式；`busy` 时标记换成 spinner。
  - **Card**：画廊/分组容器（1px 发丝线 + 12px 圆角 + whisper 阴影，`wide` 跨两列）。
  - **Table**：发丝线网格（`border-collapse` + 行列 1px 分隔）、`#FAFAFA` mono 大写表头、可排序列的上下 caret（`asc/desc` 高亮）、行 hover `#F5F5F5`、选中行 `#FAFAFA` + 左侧 2px ink 内阴影、可编辑单元格 hover 下划线提示、空态提示、底部 `N rows · M selected` 统计条。
  - **Dialog**：毛玻璃遮罩 + 白底 12px 圆角面板 + 轻投影；`TASKFORM` mono eyebrow、紧字距标题、字段区、Cancel（Secondary）+ Save（Primary）右对齐；模态打开时背景控件处于禁用态。
  - **Toast**：底部居中的白底发丝线卡片，live 蓝点 + 文案 + `CLICK TO DISMISS` mono 提示。
- 状态驱动：`enabled`（禁用）、`selected`（标签/行/Tab）、`checked`（复选/单选/开关）、`required`、`invalid`（错误文案）、`busy`（按钮/图标按钮/Banner loading）全部直接读取 `NodeState`；新增 `Role`：`icon_button`、`tooltip`、`drawer`、`scrollbar`、`empty`（连同上一批 `textarea/radio/tag/avatar/progress/spinner/skeleton/card/banner`，共 36 个 role，覆盖 `1.md` v1 核心组件清单全部 20 项：按钮、图标按钮、输入框、多行输入、下拉、复选、单选、开关、标签、卡片、分隔线、加载指示、对话框、抽屉、标签页、提示、进度、头像、滚动条、空态），`NodeState` 新增 `busy`。
- 交互微动效：hover/active/transition 只用 `opacity` / `transform` / 颜色，150ms `cubic-bezier(0.2,0.8,0.2,1)`；spinner/skeleton/indeterminate 等装饰动画在 `prefers-reduced-motion` 下关闭；内容本身不做默认隐藏的入场动画，保证静态截图确定；`<768px` 单列收缩 + 表格横向滚动。
- 使用方式：`trel preview [--out FILE] [--open]`（需要先 `trel run --headless --detach`）。它通过会话 RPC `snapshot` 取当前语义树并渲染成单个自包含 HTML 文件（默认 `.trel/preview.html`）；先在会话里打开对话框/触发校验/toast，再 `preview` 就能预览对应状态。组件画廊：`cargo run -p trel-render-html --example gallery -- examples/tasks/previews/components.html`。`TestApp` 里可用 `trel::render_html::render_document(&tree, &Default::default())` 做 HTML 断言；`trel catalog preview_roles` 列出每个角色的状态参数。
- **交互式预览**（`trel preview --serve [--port 4173] [--open]`）：CLI 在 `127.0.0.1` 起一个本地 HTTP 服务并注入一小段内联 JS（`RenderOptions { interactive: true }`）。页面与静态预览完全同源，只是多了 `trel is-live` 与事件委托脚本：
  - 点击 Button / Checkbox / Switch / Radio / Toast → `act(..., "click")`；点击行（非子控件区域）→ `act(row, "select")`；点击可排序表头 → `act(header, "click")`。
  - 点击 Combobox / 内联 enum 徽标 → 按 `data-options` 循环下一个值 → `act(..., "set-value", next)`（例如筛选 All→Open→Done、优先级 All→Low→Normal→High、对话框 Priority 循环）。
  - 点击可编辑单元格（title/due）→ 原地出现输入框，Enter/失焦提交 `set-text`，Esc 取消；对话框里的 TextInput/Textarea 在 change 或 Enter 时提交 `set-text`。
  - 所有动作经过一个串行队列 `POST /action {node, action, arg?}` → CLI 转发到会话的 `act` RPC（同样受语义树前置校验、事件日志、撤销约束）→ 取最新 `snapshot` 渲染 HTML 返回 → 页面用 `DOMParser` morph 整个 `body` 并恢复焦点（打开对话框时自动聚焦第一个输入框）；失败时页面底部弹出墨色错误条显示结构化 `error.message`。
  - 已在真实 Chrome 中端到端验证：点击 Create task 打开对话框 → 输入标题/回车、循环 Priority 到 High、回车提交 → 保存后对话框关闭、表格新增一行；随后行选中、排序表头、行内编辑、删除 toast、点击 toast 消失均通过 `POST /action` 驱动同一会话。

## CLI 一览

| 命令 | 说明 |
|---|---|
| `trel new <name> [--dir D]` | 脚手架（`Cargo.toml`、`app.toml`、`design/tokens.toml`、`rules.rs`、`main.rs`、示例测试、`AGENTS.md`、`.gitignore`） |
| `trel gen [--json]` | 生成/更新 `src/generated/*` 与 `tests/generated_<screen>.rs`，幂等、只写有变化的文件 |
| `trel check [--format json] [--no-cargo]` | 校验规格 → 漂移检查 → `cargo check`；诊断带 `code/message/location/expected/docs` |
| `trel test [args…]` / `trel bless [args…]` | 先做规格+漂移门禁，再跑 `cargo test`（`bless` 设 `TREL_BLESS=1`） |
| `trel run --headless --detach [--seed N] [--timeout S]` | 启动会话 |
| `trel describe [--budget N]` | 紧凑摘要 + 可用意图 + rev |
| `trel tree [--role R] [--label L] [--depth D] [--budget N] [--cursor C]` | 语义节点扁平列表 |
| `trel act <node> <action> [arg]` | 语义动作：`click` / `select` / `set-text` / `set-value` |
| `trel invoke <intent> '<json>'` | 调用意图 |
| `trel observe [--since REV]` | 增量变化 |
| `trel expect state '<query>'` / `trel expect node <id> …` | 断言（成功打印 `ok`，`--json` 输出 `{"ok":true}`） |
| `trel trace [--last N]` / `wait` / `undo` / `stop` | 日志 / 推进虚拟时钟 / 撤销 / 停止会话 |
| `trel preview [--out FILE] [--open] [--serve] [--port N]` | 把当前语义树渲染成自包含 HTML 预览（Geist Light 主题）；`--serve` 在 `127.0.0.1:<port>` 提供可交互页面，点击/输入通过 `POST /action` 驱动运行中的会话 |
| `trel explain <code>` | 规格、生成漂移、构建与运行时错误码解释 |
| `trel catalog [topic]` / `trel docs query <term>` | 静态能力目录与内嵌文档检索（返回带锚点的最小片段） |

全局选项：`--project <dir>`、`--pretty`、`--json`（用于默认人类可读的命令）。会话命令失败时输出 `{"ok":false,"error":{code,message,…}}` 并以非零退出。

## 测试

```bash
cargo test --workspace
```

- `trel-core` 单元测试 7 个；`trel-spec` 8 个；`trel-runtime` 10 个集成测试（验证/回滚/动作校验/观察/虚拟时钟/撤销/确定性/预算裁剪/查询语言）；`trel-codegen` 6 个（确定性、manifest schema、生成符号、无对话框规格、默认清洗器回退、complete 需要 Bool 列）；`trel-theme` 2 个（DESIGN.md 色板/CSS 变量覆盖、禁用字体检查）；`trel-render-html` 7 个（HTML 转义、按钮状态、输入/对话框错误态、表格/徽标/空态、扩展组件集、图标按钮/抽屉/提示/滚动条/空态、交互式脚本/动作钩子）；`tasks-app` 26 个（9 生成 + 13 手写 + 4 HTML 预览）。合计 66 个。

## 与 1.md 的对应（MVP 范围）

已落地：原则 1–4、7–10 的无头部分 + 一个轻量的视觉预览层（`trel-theme` + `trel-render-html`，按 `DESIGN.md` 的 Geist Light 渲染语义树）；`trel-core`/`trel-spec`/`trel-codegen`/`trel-runtime`/`trel-test`/`trel-proto`/`trel-cli`/`trel-macros`/`trel` 门面 + `table`/`form` 两个模式 + Tasks 示例 + CLI 全链路。

## MVP 缺口清单（代码自查，按优先级）

### P0 — 已经写进 manifest / 方案，但还没真正生效

- **`confirm` 策略只声明不执行**：`risk`/`confirm`/`undoable` 只进 `capabilities.json`；`invoke` 不检查 `confirm = "always"`，也没有确认对话框；`when_tainted` 无实现。`examples/tasks` 的 `rules::can_delete` 是未接线的示例（spec 还没有 `guard` 钩子位）。
- **权限主体恒为管理员**：运行时 `Ctx::principal()` 永远是 `Principal::admin()`（通配 `*`）；没有只读会话、会话 actor 区分或权限拒绝路径；`trel run` 也没有 `--actor`。
- **provenance 只到"标注"**：生成代码只产出 `Origin::chrome` 与 `Origin::app_data("store:<screen>")`；`user_content` / `agent_output` 构造器从未被使用，Agent 创建的数据仍标 `app_data/system`；没有 taint 判定与策略挂点。
- **`[app] theme` 与 `[app] store` 是摆设**：`theme` 路径存在性不校验，`tokens.toml` 从不被读取或 lint（设计约束、设计 lint 规则一条都没实现）；`store` 接受任意字符串，但运行时只有内存状态，写 `sqlite:...` 会被静默忽略。
- **审计不完整**：事件日志只记成功转移；被拒绝的 invoke/act（schema 错误、disabled、未知节点等）不入日志；undo 不恢复 RNG 状态（同一序列仍确定，但"撤销后重做"拿到的 uuid 与"从未做过"不同）；undo 栈硬上限 64，静默丢弃旧帧。

### P1 — 开发者 / Agent 闭环的硬缺口

- **诊断**：无 `fix` 补丁/diff；无行号 span（只有 JSON Pointer）；某个 record 校验失败会连带下游 `unknown record type` 级联噪声；`cargo check` 失败只包成一条 `TREL-BUILD-0001`，编译器诊断未转成统一 JSON；`--format json` 时编译器文本仍打在 stderr。
- **检查与测试效率**：`trel check` 直接跑完整 `cargo check`，没有增量 ≤ 2s 的保证或缓存；`trel test` 不产出结构化结果；无 property/fuzz、无分配计数/基准、无 CI 配置。
- **`AGENTS.md` 不自动生成、不校验过期**；`trel migrate`/codemod 不存在；`catalog` 是静态 JSON，不随项目能力清单变化；`docs query` 只是内嵌短文，不返回"最小可编译片段"。
- **节点定位**：`source.code`（生成文件行号）从不填充，只有 `spec` 指针；报错无法定位到生成代码具体行。
- **模式与逃生舱**：仅 `table` + `form`；`selectable` 只支持 `multi`，`bulk` 只支持 `complete`/`delete`，最多一个 Bool 列、一个屏、一个对话框；无 `detail/list/nav/dialog` 模式，无 `#[trel::widget]`/`PaintCtx`/`custom = true` 逃生舱；加载态/错误态/虚拟化/行内编辑冲突/表单脏检查与草稿都没有。
- **动作与状态子集**：`Action` 定义了 9 个，实际生成并支持只有 `click`/`select`/`set-text`/`set-value`；无焦点管理（`focused` 恒为 false）、无键盘导航/快捷键、无 `scroll-into-view`/`key`/`drag`/`press`；`expanded`/`read_only` 未使用。
- **效果回传**：`Effect::Notify` 只记日志（`status: executed`），没有宿主通知桥或可 mock 的执行器；只有 `Timer` 会真正回投 `HostEvent`；没有 effect 断言 API（只能读 `last_effects`/trace）。

### P2 — 会话协议、观察与平台

- **协议**：自定义逐行 JSON（不是 JSON-RPC 2.0）；仅 Unix domain socket（CLI 直接使用 `std::os::unix`，Windows 无法编译）；没有连接/读取超时（带 token 的客户端占住连接会阻塞其他客户端）；单线程串行；`run` 返回的是 `cargo run` 的 pid 而非应用进程 pid；崩溃后残留的描述符/socket 只在下一次 `run`/`stop` 时清理；无 token 轮换、无空闲自动退出；`trace` 只能看不能回放。
- **观察与内存**：每个 rev 保存整棵语义树快照（无上限、无增量 patch）；`describe` 的预算裁剪按固定顺序删字段、token 数是粗估；`tree` 每次全量 flatten；`expect state` 失败只给 query/rev，不给实际值或 diff。
- **渲染与平台（M0/M2/M4/M5）**：已有一个语义树 → HTML/CSS 的预览渲染器（`trel-render-html`，见上文；`--serve` 模式下可交互地驱动会话），但还没有 GPU 渲染器、文本整形、布局引擎（`Node` 仍无 `bounds`）、真实动效引擎、主题 TOML 解析/派生（`trel-theme` 目前是手写常量而非读取 `tokens.toml`）、AccessKit、原生窗口/IME/剪贴板，也没有 PNG `shot` 与黄金截图流水线；HTML 预览是手写 CSS 近似而非真实排版（浏览器交互依赖本地预览服务器，静态文件仍是只读快照）；无 MCP/A2UI 导出适配器；`1.md` 保持立项原文未改。

## 建议的下一步

1. 补齐 P0：`confirm = "always"` 在运行时真正拦截（含确认 UI/确认参数）、只读会话与拒绝审计、`theme`/`store` 校验（不支持的 store 显式报错而不是静默忽略）、来源标注接入 `user_content`/`agent_output` 与 taint 挂点。
2. 补齐 P1 诊断闭环：诊断 `fix` 补丁、`cargo check --message-format=json` 转统一诊断、生成代码行号映射、`AGENTS.md` 自动生成与过期校验。
3. 继续无头内核：`Effect::Store` + SQLite 往返与版本冲突、`detail` 模式、property/fuzz 与分配计数。
4. 或按 `1.md` 原计划进入 M0 渲染验证 Spike（wgpu 单管线 SDF + 10 万行基准 + Beauty Kit）——先证伪 B1/B2 赌注。
