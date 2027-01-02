<div align="center">

<img src="docs/assets/trel-logo.png" alt="Trel" width="160">

**语义驱动的 Rust UI 组件库与确定性无头运行时。**

[快速开始](#快速开始) · [指南](docs/guide/README.md) · [使用文档](docs/guide/usage.md) · [原生渲染器](crates/trel-render-wgpu/README.md) · [示例](examples/README.md)

</div>

<p align="center">
  <a href="README.md">English</a> |
  <a href="README.zh.md">简体中文</a>
</p>

> [!WARNING]
> Trel 目前处于 `0.1.0` 开发阶段，**尚未发布到 crates.io**。
> 1.0 之前 API 可能变化。当前请使用路径依赖或本地 CLI。

Trel 是一个语义驱动的 Rust UI 组件库与确定性无头运行时。同一棵
`SemanticTree` 同时驱动 HTML 预览、原生 GPU 窗口、无障碍、测试、CLI 自动化
和 Agent 交互。

- **单一语义树。** 界面、无障碍、测试、观察和交互都描述同一棵树：
  `Node { role, label, value, state, actions, style, children }`。
- **94 个组件 Role。** 覆盖按钮、输入框、布局、表单、表格、浮层、数据展示、
  富文本，以及嵌入类媒体的安全占位实现。
- **确定性运行时。** 虚拟时钟、intent、语义动作、undo/redo、checkpoint、
  事件日志、观察 diff 和虚拟时间。
- **规格驱动的代码生成。** 在 `app.toml` 中声明事实，`trel gen` 生成可读
  Rust、能力清单和测试；业务逻辑写在 `src/rules.rs` 的普通 Rust 函数里。
- **两套渲染器。** 自包含的 HTML/CSS 预览渲染器，以及原生 wgpu 渲染器
  （wgpu + Taffy + cosmic-text + winit + AccessKit），支持真实 GPU 离屏 PNG
  golden。
- **主题系统。** 默认 Trel Zinc，支持自定义 TOML 主题、暗色覆盖、
  自定义 CSS 变量和组件级覆盖。
- **为 Agent 而设计。** 对人和 Agent 都友好的 CLI、结构化 JSON 协议、可隔离
  的测试驱动（`TestApp`、`#[trel::test]`）以及仓库内置 skill。

## 演示视频

<p align="center">
  <video controls width="100%" src="https://raw.githubusercontent.com/Yunshiro/trel/main/docs/assets/trel-launch-1080p60.mp4"></video>
</p>

<p align="center">
  <a href="docs/assets/trel-launch-1080p60.mp4">▶ 下载 / 打开 <code>trel-launch-1080p60.mp4</code>（1920×1080，60 fps）</a>
</p>

由 Trel 内置录制能力离屏确定性生成的发布演示：虚拟指针平滑移动、悬停/按压反馈、
逐字输入、滚动、明暗主题切换与真实语义动作，直接从原生示例应用导出，不依赖桌面录屏。

## 截图

<table>
  <tr>
    <td width="50%">
      <a href="examples/erp/"><img src="docs/assets/screenshots/erp-overview.png" alt="Trel ERP Lite 总览"></a><br>
      <sub><b>ERP Lite</b> · 总览</sub>
    </td>
    <td width="50%">
      <a href="examples/erp/"><img src="docs/assets/screenshots/erp-purchasing.png" alt="Trel ERP Lite 采购"></a><br>
      <sub><b>ERP Lite</b> · 采购</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <a href="examples/dashboard/"><img src="docs/assets/screenshots/dashboard-overview.png" alt="Trel 原生 Dashboard 总览"></a><br>
      <sub><b>原生 Dashboard</b> · 总览</sub>
    </td>
    <td width="50%">
      <a href="examples/dashboard/"><img src="docs/assets/screenshots/dashboard-analytics.png" alt="Trel 原生 Dashboard 分析"></a><br>
      <sub><b>原生 Dashboard</b> · 分析</sub>
    </td>
  </tr>
</table>

以上截图均由示例应用通过 `--snapshot` 真实原生 wgpu 渲染生成（不是 HTML 或假 UI）。

## 快速开始

在终端中运行以下命令：

```sh
git clone https://github.com/Yunshiro/trel && cd trel
cargo build -p trel-cli --locked
export PATH="$PWD/target/debug:$PATH"

trel new hello --trel-path "$PWD/crates/trel" --dir hello && cd hello
trel test
trel run --headless --detach --seed 7
trel preview --out preview.html --open
trel stop
```

或者把这段提示词粘贴给你的编码 Agent：

```text
Set up Trel from https://github.com/Yunshiro/trel and read its skill.
```

| 平台 | 环境要求 |
|---|---|
| macOS / Linux | Rust 1.85+（`trel-render-wgpu` 需要 `1.89+`）、Cargo、POSIX shell |
| Windows | Rust 1.85+（`trel-render-wgpu` 需要 `1.89+`）、Git Bash（用于仓库脚本） |

Workspace 不需要 Node 或前端打包链。`scripts/check.sh` 运行与 CI 相同的门禁：
rustfmt、clippy、全 workspace 测试、rustdoc 与示例检查。

## 示例

### 从 `app.toml` 生成 CRUD 应用

在 `app.toml` 中声明类型、`table` 页面、`form` 对话框和 intent：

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
```

把业务规则写在 `src/rules.rs`：

```rust
use crate::generated::types::{Task, TaskDraft};
use trel::prelude::*;

pub fn seed_tasks(_cx: &mut Ctx) -> Vec<Task> {
    vec![Task {
        id: Uuid::from_u128(1),
        title: "Draft launch checklist".into(),
        done: false,
        priority: Priority::High,
        due: Date::parse("2026-12-24"),
    }]
}

pub fn clean_draft(draft: TaskDraft, _cx: &mut Ctx) -> Result<Task, UserError> {
    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        return Err(UserError::field("title", "title cannot be empty"));
    }
    Ok(Task { title, ..draft.into() })
}
```

然后生成、校验并测试：

```sh
trel gen
trel check
trel test
```

`src/generated/**` 和 `tests/generated_*.rs` 是生成文件；请修改 `app.toml`
或 `rules.rs` 后重新生成，不要手改生成代码。

### 直接在 Rust 中构建界面

需要自定义布局或嵌入已有 Rust 应用时，直接使用语义树 API：

```rust
use trel::prelude::{Action, Node, Role, SemanticTree};
use trel::render_html::{render_document, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo").child(
        Node::new("screen", Role::Screen, "Demo").child(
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

把同一棵树渲染到原生窗口：

```rust
use trel_render_wgpu::{run, RenderOptions};

run(tree, RenderOptions::default())?;
```

需要动态更新时，使用 `trel_render_wgpu::run_dynamic`，在宿主运行时中处理发出的
`ActionEvent`，再用新树替换旧树。主题、布局、builder、测试、离屏 PNG 渲染和
完整 CLI 工作流见[使用指南](docs/guide/usage.md)。

### 原生 Dashboard 示例

[`examples/dashboard`](examples/dashboard/) 提供一个完整的原生交互式 Dashboard
示例：侧栏导航、KPI 卡片、面积/环图/柱状图、热力图、可搜索与筛选的项目表格，以及
设置页。

```sh
cargo run -p dashboard-app --locked
TREL_COLOR_SCHEME=dark cargo run -p dashboard-app --locked
cargo run -p dashboard-app --locked -- --snapshot target/dashboard.png
cargo run -p dashboard-app --locked -- --section analytics --snapshot target/analytics.png
cargo run -p dashboard-app --locked -- --control --descriptor .trel/session.json
```

### Agent 控制与确定性演示录制

原生示例可开启带 token 鉴权的本地控制服务，兼容现有 `trel` CLI（`tree`、`act`、
`locate` 等），也可以通过离屏固定步长、虚拟指针与编排脚本确定性录制 60fps 演示视频：

```sh
# 终端 1：启动带控制服务的原生窗口（描述符 .trel/session.json）
cargo run -p erp-app --locked -- --control

# 终端 2：实时查询并驱动窗口
cargo run -p trel-cli --locked -- locate erp/nav/purchasing
cargo run -p trel-cli --locked -- act erp/nav/purchasing click

# 确定性离屏录制（优先 ffmpeg 输出 MP4；不可用时降级 PNG 帧序列）
cargo run -p trel-cli --locked -- demo play examples/erp/scripts/purchasing-demo.json
cargo run -p trel-cli --locked -- demo play examples/dashboard/scripts/product-tour.json
```

### 原生 ERP Lite 示例

[`examples/erp`](examples/erp/) 提供一个由确定性运行时驱动的原生 ERP 示例：采购
审批与收货、库存调整/补货、发票收款、供应商、审计日志和设置。它直接实现 `App`
trait 并通过 `Session` + `run_dynamic` 驱动 wgpu 原生窗口。

```sh
cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --section inventory
TREL_COLOR_SCHEME=dark cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --snapshot target/erp.png
cargo run -p erp-app --locked -- --section purchasing --dialog --snapshot target/erp-dialog.png
```

### 查看组件画廊

```sh
# 原生 wgpu 交互画廊（全部 94 个 Role）
cargo run -p trel-render-wgpu --example gallery --locked

# HTML 组件画廊
cargo run -p trel-render-html --example gallery --locked -- target/components.html

# 原生窗口与离屏 fixture
cargo run -p trel-render-wgpu --example showcase --locked
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-fixtures
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-roles --roles
```

## 仓库内容

| Crate | 作用 |
|---|---|
| `crates/trel` | 门面：`prelude`、`render_html`、`#[trel::test]`、运行时与存储重导出 |
| `crates/trel-core` | 语义树、`Role`、`NodeState`、`Action`、builder、props schema 与样式模型 |
| `crates/trel-theme` | TOML 主题、Trel Zinc 默认主题、Geist 兼容 token、CSS 变量 |
| `crates/trel-runtime` | `App` trait、确定性 `Session`、虚拟时钟、undo/redo、checkpoint、diff |
| `crates/trel-render-html` | 语义树 → 自包含 HTML/CSS 预览 |
| `crates/trel-render-wgpu` | 原生 GPU 渲染器（wgpu、Taffy、cosmic-text、winit、AccessKit） |
| `crates/trel-spec` / `crates/trel-codegen` | `app.toml` 校验与确定性 Rust 代码生成 |
| `crates/trel-cli` | `trel` 命令行工具 |
| `crates/trel-test` / `crates/trel-macros` | `TestApp` 测试驱动与 `#[trel::test]` |
| `crates/trel-proto` | 本机会话协议（Unix socket / Windows 回环 TCP） |
| `crates/trel-store` / `crates/trel-store-sqlite` | 存储抽象、内存存储与 SQLite 后端 |
| `crates/trel-platform-*` | macOS / Windows / Linux 平台原语 |
| `examples/dashboard` | 使用 `trel-render-wgpu` 的原生交互式 Dashboard 示例 |
| `examples/erp` | 由确定性 `Session` 运行时驱动的原生 ERP Lite 示例 |
| `examples/tasks` / `examples/tasks-sqlite` | memory / SQLite 参考应用 |

## 仓库结构

| 目录 | 内容 |
|---|---|
| [`crates/`](crates/) | 库与 CLI crate |
| [`examples/`](examples/) | 参考应用：[原生 Dashboard](examples/dashboard/)、[内存 Tasks](examples/tasks/)、[SQLite Tasks](examples/tasks-sqlite/) |
| [`docs/guide/`](docs/guide/README.md) | 用户指南与文档索引 |
| [`skills/trel/`](skills/trel/SKILL.md) | 给编码 Agent 的使用说明 |
| [`scripts/`](scripts/) | 本地检查入口 |
| [`.github/`](.github/) | CI、issue 模板与 PR 模板 |

## Agent Skill

仓库在 [`skills/trel/SKILL.md`](skills/trel/SKILL.md) 提供了可移植的 skill。
OpenCode 通过 [`.opencode/opencode.json`](.opencode/opencode.json) 发现它；
其他 Agent 可以用 [skills.sh](https://skills.sh) 安装：

```sh
npx skills use Yunshiro/trel@trel
# 或安装到当前项目
npx skills add Yunshiro/trel
```

或者把下面这句话直接复制给编码 Agent：

```text
Set up Trel from https://github.com/Yunshiro/trel and read its skill.
```

Skill 会引导 Agent 阅读本 README、使用指南、示例应用和原生渲染器文档，覆盖
脚手架、`table + form` 生成工作流、直接构造语义树、HTML/原生渲染、测试和验证命令。

## 文档

- [指南索引](docs/guide/README.md)
- [完整使用指南](docs/guide/usage.md)
- [原生 wgpu 渲染器](crates/trel-render-wgpu/README.md)
- 平台 crate：[macOS](crates/trel-platform-macos/README.md)、[Windows](crates/trel-platform-windows/README.md)、[Linux](crates/trel-platform-linux/README.md)
- [变更记录](CHANGELOG.md)
- [贡献指南](CONTRIBUTING.md)
- [安全策略](SECURITY.md)
- [仓库约定](AGENTS.md) / [评审重点](REVIEW.md)
- [English README](README.md)

本地生成 Rust API 文档：

```sh
cargo doc --workspace --no-deps --locked --open
```

## 当前限制

- 生成器目前覆盖 **一个 `table` 页面 + 最多一个 `form` 对话框**；其他布局请直接
  构造语义树。
- `Map`、`WebView`、`Video` 和 `Canvas` 是安全占位或受限实现，不是完整浏览器/
  地图/视频引擎。
- 原生 wgpu 窗口与生成应用运行时之间目前需要宿主通过 `run_dynamic` 连接
  action 流；`run(tree, options)` 适合静态树。
- 完整多光标编辑、真实屏幕阅读器/IME 候选窗自动 QA 和自动接入 OS 媒体查询
  仍在后续范围。
- 平台 crate 在非目标系统上返回结构化 `ErrorKind::Unsupported`；部分桌面交互
  需要真实桌面会话或人工 QA。
- Trel 目前是 `0.1.0`，尚未发布到 crates.io。

## 开发

```sh
sh scripts/check.sh
```

该脚本运行 rustfmt、clippy、全 workspace 测试、rustdoc 检查和示例应用门禁。
提交修改前请阅读 [AGENTS.md](AGENTS.md)、[REVIEW.md](REVIEW.md) 和
[CONTRIBUTING.md](CONTRIBUTING.md)。

## 问题反馈与许可证

欢迎在 [issues](https://github.com/Yunshiro/trel/issues) 中提交 bug 报告和想法。
安全漏洞请按 [SECURITY.md](SECURITY.md) 私下报告。

Trel 采用 [MIT 许可证](LICENSE)。
