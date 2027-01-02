# 使用 Trel

本文是 Trel 的完整使用指南。面向第一次接触项目的用户和需要自动操作项目的 AI Agent。

## 1. 核心模型

Trel 的中心是语义树：

```text
SemanticTree
└── Node
    ├── id          稳定节点 id，例如 "dialog.TaskForm/title"
    ├── role        94 个组件角色之一：Button / TextInput / Table / Dialog ...
    ├── label       文本标签
    ├── value       当前值（输入框文本、图标名、选项值等）
    ├── state       语义状态：disabled / selected / checked / expanded / busy / invalid ...
    ├── actions     声明可以发出的动作：Click / SetText / SetValue / Select ...
    ├── style       NodeStyle 布局与外观覆盖
    └── children
```

渲染器不保存业务状态。用户操作时渲染器发出：

```rust
ActionEvent {
    node_id: String,
    role: Role,
    action: Action,
    arg: Option<String>,
}
```

宿主或运行时根据事件更新状态，然后重新生成语义树。

同一棵语义树可以交给：

- `trel-render-html`：自包含 HTML/CSS 预览，用于浏览器查看和交互预览
- `trel-render-wgpu`：原生 wgpu 窗口或离屏 PNG
- `trel-core::validate_tree_props`：组件 schema 校验
- AccessKit：无障碍树投影
- `trel-runtime` / `TestApp` / CLI：确定性状态、动作、观察和断言

## 2. 两种开发方式

### 2.1 代码生成的应用（推荐从 `table + form` 开始）

适合标准 CRUD：规格写在 `app.toml`，逻辑写在 `src/rules.rs`，其余由 `trel gen` 生成。

```sh
# 方式一：从 crates.io 安装（推荐）
cargo install trel-cli
trel new my-app --dir my-app
cd my-app

trel gen
trel check
trel test
```

本地仓库开发时，也可以传入 `--trel-path` 指向本地 facade crate：

```sh
# 方式二：在 Trel 仓库根目录使用本地构建
cargo build -p trel-cli --locked
TREL="$PWD/target/debug/trel"
"$TREL" new my-app --trel-path "$PWD/crates/trel" --dir /tmp/my-app
```

`app.toml` 只声明事实。示例：

```toml
schema = 1

[app]
name    = "Tasks"
theme   = "design/tokens.toml"
store   = "memory"
session = "tasks-app"
init    = "rules::seed_tasks"

[types.Task]
id       = "Uuid"
title    = "Text(1..=80)"
done     = "Bool"
priority = "Priority"
due      = "Date?"

[enums.Priority]
variants = ["Low", "Normal", "High"]

[screens.Tasks]
route   = "/tasks"
pattern = "table"
records = "Task"

[patterns.Tasks.table]
columns     = ["done", "title", "priority", "due"]
sortable    = ["title", "priority", "due"]
filterable  = ["done", "priority"]
selectable  = "multi"
bulk        = ["complete", "delete"]
inline_edit = true

[dialogs.TaskForm]
pattern   = "form"
records   = "Task"
fields    = ["title", "priority", "due"]
open_from = ["Tasks.create", "Tasks.edit"]

[patterns.Tasks.intents.create]
title    = "Create task"
risk     = "write"
confirm  = "never"
undoable = true
handler  = "rules::clean_draft"
```

`src/rules.rs` 放业务逻辑：

```rust
use crate::generated::types::{Task, TaskDraft};
use trel::prelude::*;

pub fn seed_tasks(_cx: &mut Ctx) -> Vec<Task> {
    vec![
        Task {
            id: Uuid::from_u128(1),
            title: "Draft launch checklist".into(),
            done: false,
            priority: Priority::High,
            due: Date::parse("2026-12-24"),
        },
    ]
}

pub fn clean_draft(draft: TaskDraft, _cx: &mut Ctx) -> Result<Task, UserError> {
    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        return Err(UserError::field("title", "title cannot be empty"));
    }
    Ok(Task {
        title,
        ..draft.into()
    })
}
```

生成产物：

- `src/generated/types.rs` — 类型
- `src/generated/<screen>.rs` — 页面状态与语义树
- `src/generated/<dialog>.rs` — 表单对话框
- `src/generated/app.rs` — 根 `App` 实现
- `tests/generated_<screen>.rs` — 生成测试
- 可能的 `src/generated/store.rs` — SQLite 存储钩子

**不要手改生成文件**。修改 `app.toml` 或 `src/rules.rs` 后运行 `trel gen`；`trel check` 会报告生成漂移。

如果不需要手写规则，可以直接跑参考示例：

```sh
cd examples/tasks
../../target/debug/trel gen
../../target/debug/trel check
../../target/debug/trel test
```

### 2.2 直接使用语义树 / Builder

适合自定义布局、复杂组件组合、嵌入已有 Rust 程序。

依赖：

```toml
[dependencies]
trel = { path = "../trel/crates/trel" }
trel-core = { path = "../trel/crates/trel-core" }
trel-theme = { path = "../trel/crates/trel-theme" }
trel-render-html = { path = "../trel/crates/trel-render-html" }
trel-render-wgpu = { path = "../trel/crates/trel-render-wgpu" } # 需要原生渲染时
```

基础用法：

```rust
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_html::{render_document, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo")
        .child(
            Node::new("screen", Role::Screen, "Demo")
                .child(
                    Node::new("card", Role::Card, "Todo")
                        .child(
                            Node::new("title", Role::TextInput, "Title")
                                .value("Buy milk")
                                .action(Action::SetText),
                        )
                        .child(
                            Node::new("save", Role::Button, "Save")
                                .variant("primary")
                                .action(Action::Click),
                        ),
                ),
        ),
);

let html = render_document(&tree, &RenderOptions::default());
std::fs::write("demo.html", html)?;
```

类型化 builder 位于 `trel_core::builders`（通过 `trel::prelude::*` 也可用）：

```rust
use trel_core::builders::{ButtonBuilder, TextInputBuilder};

let input = TextInputBuilder::new("title", "Title")
    .placeholder("Buy milk")
    .value("Buy milk")
    .on_change()
    .build();

let button = ButtonBuilder::new("save", "Save")
    .on_click()
    .build();
```

常用节点方法：

```rust
Node::new("id", Role::Checkbox, "Done")
    .checked(true)
    .disabled(false)
    .selected(false)
    .expanded(true)
    .required(false)
    .invalid(Some("错误信息"))
    .busy(false)
    .value("当前值")
    .description("补充说明")
    .variant("primary")
    .size("sm")
    .style(NodeStyle::new().gap(Dimension::Px(8.0)))
```

### 2.3 加样式与布局

```rust
use trel_core::{Dimension, Edges, NodeStyle};

Node::new("panel", Role::Stack, "Panel").style(
    NodeStyle::new()
        .width(Dimension::Px(320.0))
        .padding(Edges::all(Dimension::Px(16.0)))
        .gap(Dimension::Px(12.0)),
)
```

布局角色：`Window`、`Screen`、`Scaffold`、`AppBar`、`NavigationBar`、`NavigationRail`、`NavigationDrawer`、`Row`、`Stack`、`Grid`、`Wrap`、`Padding`、`Scroll`、`Positioned`、`Spacer`。

所有 94 个 Role 定义在 `crates/trel-core/src/semantic.rs`，角色分组与实现状态在 `crates/trel-render-wgpu/src/role_matrix.rs`。

### 2.4 主题

默认主题为 Trel Zinc。预览 CLI 可选内置主题或自定义主题文件：

```sh
trel preview --theme light
trel preview --theme dark
trel preview --theme auto
trel preview --theme geist-light
trel preview --theme-file design/tokens.toml
```

`Theme` 支持：

- 完整自定义 TOML 主题，或 `extends = "light"` 局部覆盖
- 每主题 `[dark.*]` 暗色覆盖
- `[css]` 自定义变量
- `[component.<key>]` 白名单组件样式覆盖

Rust 中：

```rust
use trel_theme::Theme;

let theme = Theme::zinc();
let custom = Theme::from_toml(&std::fs::read_to_string("design/tokens.toml")?)?;
```

## 3. 渲染

### 3.1 HTML 预览

独立渲染：

```rust
use trel_render_html::{render_document, RenderOptions};

let html = render_document(&tree, &RenderOptions::default());
```

带主题和严格校验：

```rust
use trel_render_html::RenderOptions;

let options = RenderOptions {
    theme: Some("dark".into()),
    theme_tokens: Some(theme),
    strict_props: true,
    interactive: true,
    ..RenderOptions::default()
};
let html = render_document(&tree, &options);
```

CLI 交互式预览：

```sh
trel run --headless --detach --seed 7
trel preview --serve --open --port 4173
# 浏览器中的点击/输入会发送 semantic action 到正在运行的 session
trel stop
```

### 3.2 原生 wgpu 窗口

静态树：

```rust
use trel_render_wgpu::{run, RenderOptions};

run(tree, RenderOptions::default())?;
```

可交互/动态更新：

```rust
use trel_render_wgpu::{run_dynamic, RenderOptions};

run_dynamic(tree, options, move |tree, event| {
    // event: ActionEvent { node_id, role, action, arg }
    // 将 event 交给运行时或宿主状态机，再更新 *tree
})?;
```

`RenderOptions` 重要字段：

- `title` / `size`
- `theme` / `scheme`（`ColorScheme::Light | Dark`）
- `interactive_motion` / `reduced_motion`
- `allow_local_images` / `asset_root`
- `on_action`：接收 `ActionEvent`
- `on_file_picker`：为 `Upload` 提供宿主文件选择器

### 3.3 离屏 PNG

```rust
use trel_render_wgpu::{ColorScheme, NativeRenderer, Size};
use trel_theme::Theme;

let mut renderer = NativeRenderer::new(
    tree,
    &Theme::zinc(),
    ColorScheme::Light,
    1.0,
);
let image = renderer.render_to_image(Size::new(960.0, 680.0), 1.0)?;
image.save_png("out.png")?;
```

也可以运行现有示例：

```sh
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-fixtures
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-roles --roles
cargo run -p trel-render-wgpu --example compare --locked -- target/trel-wgpu-compare

# 完整的原生交互式 Dashboard 示例（侧栏/图表/表格/设置）
cargo run -p dashboard-app --locked
cargo run -p dashboard-app --locked -- --snapshot target/dashboard.png

# 原生 ERP Lite 示例（Session 运行时 + 采购/库存/发票/供应商/审计）
cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --section inventory
cargo run -p erp-app --locked -- --snapshot target/erp.png
```

### 3.4 原生窗口控制、虚拟指针与确定性录制

原生示例（`erp-app` / `dashboard-app`）通过 `trel-render-wgpu` 的
`SessionHost` 暴露带 token 鉴权的本地控制服务（默认关闭，传 `--control` 开启，
描述符写入 `.trel/session.json`，Unix socket 权限 0600）：

```sh
# 终端 1：启动带控制服务的原生窗口
cargo run -p erp-app --locked -- --control

# 终端 2：复用现有 CLI 查询/驱动可见窗口
cargo run -p trel-cli --locked -- locate erp/nav/purchasing
cargo run -p trel-cli --locked -- act erp/nav/purchasing click
cargo run -p trel-cli --locked -- stop
```

协议在现有会话协议基础上新增 `locate`、`ui_move`、`ui_click`、`ui_type`、
`ui_scroll`、`ui_theme`、`record_start`、`record_stop`；无头会话收到这些视觉/录制
命令会返回结构化的 `protocol/unsupported`。

演示脚本使用离屏固定时间步长（默认 1920×1080 @ 60fps），由内置 `FrameRecorder`
直接输出 MP4（通过 ffmpeg stdin 管道，无 ffmpeg 时自动降级为编号 PNG 序列），
画面包含虚拟指针、平滑移动、悬停/按压/波纹和主题切换：

```sh
cargo run -p trel-cli --locked -- demo play examples/erp/scripts/purchasing-demo.json
cargo run -p trel-cli --locked -- demo play examples/dashboard/scripts/product-tour.json
# 直接调用示例二进制并强制 PNG 帧序列
cargo run -p erp-app --locked -- --demo-play examples/erp/scripts/purchasing-demo.json --out target/erp-demo --png-frames
```

## 4. 测试

参考 `examples/tasks/tests/tasks.rs`：

```rust
use trel::prelude::*;
use trel::test::TestApp;

#[trel::test(screen = "Tasks", seed = 7)]
fn creates_task(app: &mut TestApp) {
    app.act("screens.Tasks/toolbar/new", "click");
    app.act_with("dialog.TaskForm/title", "set-text", "Buy milk");
    app.act("dialog.TaskForm/primary", "click");

    app.expect_state(r#"tasks.items | any(.title == "Buy milk")"#);
    app.expect_state(r#"tasks.total == 4"#);
    app.snapshot_tree("tasks_after_create");
}
```

常用断言/驱动：

- `act` / `act_with`
- `invoke` / `invoke_confirmed`
- `expect_state` / `expect_node`
- `undo` / `redo`
- `signal`
- `snapshot_tree`；更新快照用 `trel bless`（先审阅 diff）

手工构建的 `TestApp`：

```rust
let mut app = TestApp::new::<MyApp>(7);
```

完整测试：

```sh
sh scripts/check.sh
```

## 5. CLI 速查

```sh
trel new <name>                     # 脚手架项目
trel gen                            # 从 app.toml 生成 Rust 与测试
trel check                          # 校验规格、检测生成漂移、cargo check
trel test                           # 运行生成测试与手写测试
trel bless                          # 更新语义快照
trel run --headless --detach        # 启动确定性无头会话
trel describe                       # 摘要：screen/rev/intents/state
trel tree [--role R] [--label L]    # 语义节点树
trel act <node> <action> [arg]      # 语义动作
trel invoke <intent> '<json>'       # 调用 intent
trel observe --since <rev>          # 观察变化
trel expect state '<query>'         # 状态断言
trel expect node <id> --value V     # 节点断言
trel trace --last 5                 # 事件日志
trel wait                           # 推进虚拟时钟
trel undo / redo                    # 撤销/重做
trel signal <name> '<json>'         # 注入 signal
trel checkpoint [--out FILE]        # 导出检查点
trel restore FILE                   # 恢复检查点（自动分块）
trel stop                           # 停止会话
trel preview [--serve]              # 渲染/服务 HTML 预览
trel explain <code>`                # 解释诊断错误
trel catalog                        # 查看规格/组件 schema
trel docs query <term>              # 查询内嵌文档
```

全局可用 `--project <DIR>`、`--json`、`--pretty`。

## 6. 常见约定与边界

- `app.toml` 只声明事实，不写条件、循环或副作用；业务逻辑在 `src/rules.rs`。
- 生成文件（`src/generated/**`、`tests/generated_*.rs`）不要手改。
- 事件必须通过 `Action` / intent 流入运行时，不要在 hook 里绕过 intent 直接写副作用。
- 检查点恢复保留当前会话身份，并合并 taint；不会采纳文件里的 actor/principal。
- 生成器目前仅支持单个 `table` 页面 + 至多一个 `form` 对话框。
- 原生窗口与运行时之间目前由宿主在 `run_dynamic` 中连接；没有一键生成原生应用壳。
- `Map`/`WebView`/`Video`/`Canvas` 是占位或受限实现。
- Trel `0.1.0` 已发布到 crates.io，可直接 `cargo install trel-cli` / `cargo add trel`；本地仓库开发仍可使用 `--trel-path`。
- 详细限制见 `crates/trel-render-wgpu/README.md`、`AGENTS.md` 和平台 crate README。
