# 原生渲染器使用与迁移指南（trel-render-gpui）

> 状态：0.1.0 公共 alpha 中的实验性 T0 原生渲染后端（GPUI 0.3.0）。默认交付路径仍是
> 语义树 → HTML/CSS 预览层；本指南说明如何在宿主应用中使用 `trel-render-gpui`、如何从
> HTML 预览迁移，以及当前角色/主题边界。完整缺口清单见 [NATIVE_RENDERER_GAP.md](NATIVE_RENDERER_GAP.md)，
> 版本与兼容策略见 [VERSIONING.md](VERSIONING.md)，基准见 [BENCHMARKS.md](BENCHMARKS.md)。

## 1. 依赖与工具链

- 当前未发布到 crates.io，使用 git 依赖并锁定 `tag` 或 `rev`：

```toml
[dependencies]
trel-core = { git = "https://github.com/Yunshiro/trel.git", rev = "<commit>" }
trel-theme = { git = "https://github.com/Yunshiro/trel.git", rev = "<commit>" }
trel-render-gpui = { git = "https://github.com/Yunshiro/trel.git", rev = "<commit>" }
```

  本地工作区可直接使用路径依赖：

```toml
trel-render-gpui = { path = "../trel/crates/trel-render-gpui" }
```

- **Rust 版本**：`trel-render-gpui` 的 `rust-version = "1.89"`，依赖 GPUI 0.3.0（跟踪最新
  stable，其依赖图当前需要 Rust 1.89+）；工作区其余部分 MSRV 为 1.85。使用本 crate 的项目
  必须使用 Rust 1.89+；它不参与工作区 1.85 MSRV 检查。
- `trel-render-gpui` 是独立的 workspace 成员，不改变 `trel` 门面 crate 的依赖与 HTML
  默认行为。如果你的应用已经直接依赖 GPUI，请保持与 `gpui = "0.3.0"` 兼容。
- 可运行的最小窗口示例：`cargo run -p trel-render-gpui --example hello`（需要真实桌面窗口；
  CI/无显示器环境使用 mock-platform 测试与 `trel-bench`）。

## 2. 最小用法

```rust
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{run, ActionEvent, ColorScheme, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo").child(
        Node::new("screen", Role::Screen, "Demo")
            .child(Node::new("title", Role::Heading, "Hello from GPUI"))
            .child(Node::new("body", Role::Text, "Native Trel rendering"))
            .child(
                Node::new("save", Role::Button, "Save")
                    .description("primary")
                    .action(Action::Click),
            ),
    ),
);

let options = RenderOptions::default()
    .title("Trel Demo")
    .size(960.0, 640.0)
    .color_scheme(ColorScheme::Light)
    .on_action(|event: ActionEvent| {
        // event.node_id / event.role / event.action
        println!("{} {} {:?}", event.node_id, event.role.as_str(), event.action);
    });
run(tree, options);
```

- **嵌入已有 GPUI 应用**：`trel_render_gpui::open_window(cx, tree, options)` 返回
  `Task<gpui::Result<WindowHandle<TrelView>>>`；也可以直接实现/托管 `TrelView`。
- **语义树更新**：渲染器从不修改语义树。`on_action` 收到的 `ActionEvent { node_id, role, action }`
  应交给宿主状态机/运行时处理；宿主生成新的 `SemanticTree` 后调用 `TrelView::set_tree(tree, cx)`；
  需要替换回调时用 `TrelView::set_on_action`。
- **主题**：
  - `RenderOptions::theme(theme)` 接受任意 `trel_theme::Theme`，包括 `extends = "light"`
    部分覆盖、自定义 token 与 `[dark.*]` 暗色覆盖。
  - `RenderOptions::color_scheme(ColorScheme::Dark)` 选择暗色 token 集。
  - `RenderOptions::resolved_theme()` / `TrelView::resolved_theme()` 返回桥接后的
    `ResolvedTheme`（颜色、字体、字号比例、圆角、间距、阴影、动效）。
  - 无法解析的自定义 token 回退到内置默认值并记录在 `ResolvedTheme::warnings`。
- **字体**：`--font-display`/`--font-body`/`--font-mono` 解析为 GPUI 主字体，并自动追加
  CJK 回退（`Noto Sans SC`，Windows 追加 `Microsoft YaHei`，macOS 追加 `PingFang SC`，
  另含 `Noto Sans CJK SC`）。

### 主题桥接覆盖的 token

`ResolvedTheme` 当前映射 `trel-theme` 的全部内置 token 名称：

| 分组 | CSS 变量 / 字段 |
|---|---|
| 颜色 | `--bg-canvas`、`--bg-subtle`、`--bg-hover`、`--ink-primary`、`--ink-secondary`、`--ink-muted`、`--border-hairline`、`--border-strong`、`--btn-bg`、`--btn-ink`、`--btn-hover`、`--accent-dot`、`--accent-ink`、`--video-canvas`、`--accent-halo`、`--accent-soft`、`--focus-ring`、`--scrim`、`--inverse-muted`、`--spinner-track`、`--spinner-inverse`、`--ink-soft` |
| 字体 | `--font-display`、`--font-body`、`--font-mono` + 固定字号比例 |
| 圆角 | `--radius-sm`、`--radius-md`、`--radius-lg` |
| 间距 | `--space-xxs` … `--space-3xl` |
| 阴影 | `--shadow-whisper/dialog/toast/tooltip/float/drawer/drawer-left/sheet/knob`、`--focus-halo` |
| 动效 | `--motion-duration-fast/base`、`--motion-spring-stiffness/damping`、`--ease` |

`[css]` 自定义变量与 `[component.<key>]` 组件覆盖目前仅在 HTML 预览生效；原生端只读取上述
类型化 token，并保留自己的状态样式。

## 3. 角色支持矩阵

当前 T0 基线有 **32 个核心 Role** 专用原生渲染器（`SUPPORTED_ROLES` / `RenderKind::for_role`）；
其余 62 个 Role 映射到 `RenderKind::Fallback`，渲染保留角色名、标签/值与子节点的通用虚线容器。
这是 T0 覆盖，不是 94 个 Role 的原生对等承诺。

| 分类 | 已原生渲染的 Role |
|---|---|
| 页面骨架与布局（11） | `Window`、`Screen`、`Toolbar`、`Row`、`Stack`、`Grid`、`Wrap`、`Padding`、`Spacer`、`Scroll`、`Separator` |
| 文本与状态（3） | `Text`、`Heading`、`Status` |
| 操作与输入（只读，7） | `Button`、`IconButton`、`TextInput`、`Textarea`、`Checkbox`、`Radio`、`Switch` |
| 展示与媒体（占位，9） | `Tag`、`Avatar`、`Progress`、`Spinner`、`Skeleton`、`Card`、`Badge`、`Icon`、`Image` |
| 列表（2） | `List`、`ListItem` |

权威运行时查询接口（不要仅依赖文档表格）：

```rust
use trel_core::Role;
use trel_render_gpui::{fallback_roles, is_supported, supported_roles, RenderKind, SUPPORTED_ROLES};

let supported = supported_roles();       // Role::ALL 顺序
let fallback = fallback_roles();
assert_eq!(supported.len() + fallback.len(), Role::ALL.len());
let kind = RenderKind::for_role(Role::Button);
assert!(is_supported(Role::Button));
```

更详细的逐角色说明与已知限制见 `crates/trel-render-gpui/README.md`。Role 矩阵由
`crates/trel-contract-tests` 的共享契约测试持续校验：所有 94 个 `Role` 必须有 schema、HTML
渲染路径与 GPUI 分发（专用或 fallback），`SUPPORTED_ROLES` 与 `supported_roles()`/fallback
分区一致；新增/调整原生角色时同步更新契约测试与本节表格。

## 4. 从 HTML 预览迁移到原生

两者消费同一份 `SemanticTree`，但 T0 原生层不是 HTML 行为的一比一替代：

1. **保持语义树为唯一事实来源**。继续在宿主/运行时用 `Node`、`Role`、`NodeState`、`Action`
   构造树；不要把状态移到原生渲染器内部（它没有本地开关/输入状态）。
2. **替换渲染入口**。把 `render_document(&tree, &RenderOptions)` 的调用替换为
   `run(tree, options)`（独立窗口）或 `open_window` / `TrelView`（已有 GPUI 应用）。
   自定义主题用 `Theme::from_file`/`from_toml` 后传给 `RenderOptions::theme`；暗色用
   `ColorScheme::Dark`（当前不会自动跟随系统明暗，需要宿主自行切换并重建/更新视图）。
3. **接管交互回调**。HTML 预览里的 `trel preview --serve` 交互脚本会发送 `POST /action`
   驱动会话；原生端点击只通过 `on_action` 返回 `ActionEvent`。宿主应把事件映射到运行时/
   业务动作，更新状态后调用 `TrelView::set_tree` 重绘。声明动作但未启用（`enabled=false`）
   的节点不会触发回调。
4. **确认角色覆盖**。用 `is_supported(role)` / `fallback_roles()` 审计你的树。Table、Dialog、
   Drawer、Tabs、Combobox、Toast、Form、RichText、Map/WebView/Video 等当前走通用 fallback；
   若产品界面依赖这些角色，保留 HTML 预览（`--serve`）或等待后续里程碑，不要把 fallback
   当作原生实现。
5. **接受 T0 输入/媒体边界**。输入控件为只读展示（无原生文本编辑、光标/选区、IME、本地
   勾选/单选切换）；`Image` 只显示确定性的 alt 文本占位（不加载 URL/本地文件，`Avatar`
   同样不加载图片）；`Icon`/`IconButton` 使用单色文本字形而非 SVG 资源；`Progress` 仅线性，
   不确定态/Spinner 动画未接线；`[css]`、`[component.<key>]`、HTML 的 URL allowlist 与
   模态焦点陷阱/键盘导航/Toast 队列等交互逻辑尚未在原生层实现。
6. **验证与回归**：以 HTML 预览作为视觉参考时，运行 `cargo test -p trel-contract-tests --locked`
   校验角色/主题契约；用 `cargo test -p trel-render-gpui --locked` 验证 mock-platform 布局/绘制与
   点击分发；用 `cargo run -p trel-bench --release -- --quick` 检查启动/运行时/HTML/原生 mock
   帧基线（见 [BENCHMARKS.md](BENCHMARKS.md)）。Windows CI 的 `native-render-windows` 作业
   只运行 headless mock-platform 测试与冒烟，不产生真实 GPU/PNG 像素结果。

## 5. 已知限制与后续

- 无完整原生文本编辑内核、中文 IME、焦点系统、指针/滚轮、浮层定位、虚拟滚动、原生拖拽。
- 无异步 effect/后台任务集成；宿主负责异步状态并重建树。
- 无 GPUI/AccessKit 无障碍节点投影；HTML 预览的 ARIA 语义不会自动出现在原生层。
- 动画系统（CSS transition / `prefers-reduced-motion` 的原生等价物）尚未接线；motion token
  已解析但未驱动动画循环。
- 无 PNG 黄金截图流水线：GPUI 0.3.0 在 Windows 不提供 `PlatformHeadlessRenderer`；现有
  原生测试验证映射逻辑与 mock-platform 布局/绘制。
- 其他缺口与推进顺序见 [NATIVE_RENDERER_GAP.md](NATIVE_RENDERER_GAP.md)。
