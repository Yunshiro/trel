# 原生渲染器使用与迁移指南（trel-render-gpui）

> 状态：0.1.0 公共 alpha 中的实验性 T0/T1/T2 原生渲染后端（GPUI 0.3.0）。默认交付路径仍是
> 语义树 → HTML/CSS 预览层；本指南说明如何在宿主应用中使用 `trel-render-gpui`、如何从
> HTML 预览迁移，以及当前角色/主题/交互边界。完整缺口清单见 [NATIVE_RENDERER_GAP.md](NATIVE_RENDERER_GAP.md)，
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
  CI/无显示器环境使用 mock-platform 测试、`tests/snapshots/` 软件回退快照 golden 与
  `trel-bench`；快照可用 `cargo run -p trel-render-gpui --example snapshots --locked` 校验，
  `-- --update` 重新生成，见 `crates/trel-render-gpui/tests/snapshots/README.md`）。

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
  多窗口可用 `WindowManager` / `WindowConfig` / `open_window_with_config`（标题、尺寸、
  最小尺寸、可缩放/移动/聚焦/显示、激活与关闭）；GPUI 0.3 `WindowOptions` 不支持置顶、
  跳过任务栏或失焦隐藏，对应配置字段仅记录而不生效。
- **语义树更新**：渲染器从不修改语义树。`on_action` 收到的 `ActionEvent { node_id, role, action }`
  应交给宿主状态机/运行时处理；宿主生成新的 `SemanticTree` 后调用 `TrelView::set_tree(tree, cx)`；
  需要替换回调时用 `TrelView::set_on_action` / `set_on_text_change` / `set_on_drag_drop` /
  `set_on_value_change`。
- **宿主回调**：
  - `on_text_change(TextChangeEvent { node_id, text, composing })`：可编辑 `TextInput` /
    `Textarea` / `Search` 与 CommandPalette 搜索框草稿；`composing=true` 表示 IME 预编辑中。
  - `on_value_change(ValueChangeEvent { node_id, role, value })`：Slider/Pagination/DatePicker
    值变化；若节点声明 `SetValue`/`Click`，也同时触发对应 `on_action`。`TrelView::control_value`
    读取本地预览值。
  - `on_drag_drop(DragDropEvent { source_id, source_role, source_parent_id, source_index,
    target_id, target_role, target_parent_id, target_index, payload })`：指针拖拽完成后的
    结构化载荷；宿主负责重排/跨列移动并更新树；`trel-core` 的 `Action::Drag` 仍为单字符串。
  - `on_toast_dismiss(ToastDismissEvent { node_id })`：`timeout=N` / `auto-dismiss=N`（毫秒）
    或 `RenderOptions::toast_auto_dismiss` 触发本地隐藏；队列仍由宿主维护。
  - `on_files_dropped(FilesDroppedEvent { paths })`：外部文件拖入；`files::pick_files` 封装
    原生文件对话框（`FileDialogOptions`/`FileDialogResult`）。
- **主题**：
  - `RenderOptions::theme(theme)` 接受任意 `trel_theme::Theme`，包括 `extends = "light"`
    部分覆盖、自定义 token 与 `[dark.*]` 暗色覆盖。
  - `RenderOptions::color_scheme(ColorScheme::Dark)` 选择暗色 token 集。
  - `RenderOptions::resolved_theme()` / `TrelView::resolved_theme()` 返回桥接后的
    `ResolvedTheme`（颜色、字体、字号比例、圆角、间距、阴影、动效）。
  - 无法解析的自定义 token 回退到内置默认值并记录在 `ResolvedTheme::warnings`。
  - `RenderOptions::reduced_motion(true)` 或 GPUI `App::reduce_motion()` 跳过非必要动画。
- **字体**：`--font-display`/`--font-body`/`--font-mono` 解析为 GPUI 主字体，并自动追加
  CJK 回退（`Noto Sans SC`，Windows 追加 `Microsoft YaHei`，macOS 追加 `PingFang SC`，
  另含 `Noto Sans CJK SC`）。
- **虚拟滚动**：`RenderOptions::virtual_scroll(VirtualScrollOptions)` 配置阈值/估算行高/
  overscan/默认视口/粘底；`List`/`Table` 节点可用 `virtual`、`max-h=N`、`item-h=N`、
  `overscan=N`、`stick-bottom` 覆盖。`TrelView::virtual_stats(node_id)` 暴露最近一帧的
  可见/渲染范围，`scroll_node_to` 可编程滚动。变量行高先按估算渲染，再由 GPUI 布局探测
  回填实测高度并保持顶部锚点。
- **动画**：`animation` 模块提供纯函数缓动/弹簧/减少动态工具（`ease_cubic_bezier`、
  `transition_progress`、`spring_value`、`MotionSpec` 等）；渲染器把主题动效 token 接入
  模态/浮层/Toast 入场、按钮 `NodeState.pressed` 反馈、Spinner 与不确定/圆形 Progress。
  GPUI 0.3 也提供 `AnimationExt::with_spring` 与 `App::reduce_motion()`；没有 CSS 式通用
  hover/focus 过渡图和自定义滚动惯性。

### 主题桥接覆盖的 token

`ResolvedTheme` 当前映射 `trel-theme` 的全部内置 token 名称：

| 分组 | CSS 变量 / 字段 |
|---|---|
| 颜色 | `--bg-canvas`、`--bg-subtle`、`--bg-hover`、`--ink-primary`、`--ink-secondary`、`--ink-muted`、`--border-hairline`、`--border-strong`、`--btn-bg`、`--btn-ink`、`--btn-hover`、`--accent-dot`、`--accent-ink`、`--video-canvas`、`--accent-halo`、`--accent-soft`、`--focus-ring`、`--scrim`、`--inverse-muted`、`--spinner-track`、`--spinner-inverse`、`--ink-soft` |
| 字体 | `--font-display`、`--font-body`、`--font-mono` + 固定字号比例 |
| 圆角 | `--radius-sm`、`--radius-md`、`--radius-lg` |
| 间距 | `--space-xxs` … `--space-3xl` |
| 阴影 | `--shadow-whisper/dialog/toast/tooltip/float/drawer/drawer-left/sheet/knob`、`--focus-halo` |
| 动效 | `--motion-duration-fast/base`、`--motion-spring-stiffness/damping`、`--ease`（已接入原生动画） |

`[css]` 自定义变量与 `[component.<key>]` 组件覆盖目前仅在 HTML 预览生效；原生端只读取上述
类型化 token，并保留自己的状态样式。

## 3. 角色支持矩阵

当前有 **63 个 Role** 专用原生渲染器（`SUPPORTED_ROLES` / `RenderKind::for_role`）；
其余 31 个 Role 映射到 `RenderKind::Fallback`，渲染保留角色名、标签/值与子节点的通用虚线容器。
这不是 94 个 Role 的原生对等承诺。

| 分类 | 已原生渲染的 Role |
|---|---|
| 页面骨架与布局 | `Window`、`Screen`、`Toolbar`、`Row`、`Stack`、`Grid`、`Wrap`、`Padding`、`Spacer`、`Scroll`、`Separator` |
| 文本与状态 | `Text`、`Heading`、`Status`、`Banner`、`Empty`、`RichText`、`CodeViewer` |
| 操作与输入 | `Button`、`IconButton`、`TextInput`、`Textarea`、`Search`、`Checkbox`、`Radio`、`Switch`、`Slider` |
| 选择与导航 | `Combobox`、`MultiSelect`、`SegmentedButton`、`DatePicker`、`TimePicker`、`Pagination`、`TabList`、`Tab`、`TabPanel` |
| 展示与媒体 | `Tag`、`Avatar`、`Progress`、`Spinner`、`Skeleton`、`Card`、`Badge`、`Icon`、`Image` |
| 数据 | `List`、`ListItem`、`Table`、`ColumnHeader`、`Cell` |
| 浮层与表单 | `Dialog`、`Drawer`、`BottomSheet`、`ConfirmDialog`、`CommandPalette`、`Toast`、`Tooltip`、`PopupMenu`、`ContextMenu`、`Popover`、`HoverCard`、`Form`、`FormField` |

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

两者消费同一份 `SemanticTree`，但原生层不是 HTML 行为的一比一替代：

1. **保持语义树为唯一事实来源**。继续在宿主/运行时用 `Node`、`Role`、`NodeState`、`Action`
   构造树；渲染器只维护焦点、输入草稿、浮层本地关闭、拖拽/滚动/动画计时等瞬态 UI 状态，
   不写回语义树。宿主通过回调接收事件后更新树并 `set_tree`。
2. **替换渲染入口**。把 `render_document(&tree, &RenderOptions)` 的调用替换为
   `run(tree, options)`（独立窗口）或 `open_window` / `WindowManager` / `TrelView`（已有 GPUI
   应用）。自定义主题用 `Theme::from_file`/`from_toml` 后传给 `RenderOptions::theme`；暗色用
   `ColorScheme::Dark`（当前不会自动跟随系统明暗，需要宿主自行切换并重建/更新视图）。
3. **接管交互回调**。HTML 预览里的 `trel preview --serve` 交互脚本会发送 `POST /action`
   驱动会话；原生端通过 `on_action`、`on_text_change`、`on_value_change`、`on_drag_drop`、
   `on_toast_dismiss`、`on_files_dropped` 暴露事件，宿主映射到运行时/业务动作并更新状态。
   声明动作但未启用（`enabled=false`）的节点不会触发回调。
4. **确认角色覆盖**。用 `is_supported(role)` / `fallback_roles()` 审计你的树。Calendar、
   Map/WebView/Video、Upload、TreeView、Scrollbar 等其余 31 个角色仍走通用 fallback；
   若产品界面依赖这些角色，保留 HTML 预览（`--serve`）或等待后续里程碑，不要把 fallback
   当作原生实现。
5. **注意原生交互边界**。原生输入支持编辑/选区/IME/剪贴板/撤销重做，但使用 Unicode
   scalar 导航而非完整 UAX #29/双向文本/多光标；`Image` 默认显示确定性的 alt 文本占位，
   只有 `allow_local_images(true)` 才加载本地路径，远程 URL/data URI 永不加载；`RichText`
   消费共享 Markdown 模型且不解析 raw HTML；`CodeViewer` 仅为基础高亮；拖拽为单窗口指针
   状态机、无 OS 拖出/拖入；Checkbox/Radio/Switch 状态仍由宿主树驱动；`Progress` 圆形/
   不确定态与 Spinner 使用主题 token 动画并遵守减少动态；`[css]`、`[component.<key>]`、
   HTML 的 URL allowlist 与 AccessKit/无障碍投影不在原生层。右键 ContextMenu、HoverCard
   延迟与 Toast 可选自动消失已接入，但 HoverCard 无离开宽限期、Toast 无悬停暂停。
6. **验证与回归**：以 HTML 预览作为视觉参考时，运行 `cargo test -p trel-contract-tests --locked`
   校验角色/主题契约；用 `cargo test -p trel-render-gpui --locked` 验证 mock-platform 布局/绘制、
   交互、虚拟滚动、拖拽、动画纯函数与计时器行为（含 `interaction_driver` 交互驱动测试）；用
   `cargo test -p trel-render-gpui --test snapshots --locked` 或
   `cargo run -p trel-render-gpui --example snapshots --locked` 校验 `tests/snapshots/` 的
   确定性 CPU 软件回退快照 golden（5 张 PNG + SHA-256 `manifest.txt`；代表性子集的整数几何
   paint-list 光栅化、固定 5x7 ASCII 点阵与 7x7 CJK 占位块，**不是 GPUI 场景或 GPU 帧捕获**，
   也不使用真实字体整形/阴影/SVG/虚拟滚动/动画；有意修改后用 `UPDATE_SNAPSHOTS=1` 或
   `--example snapshots -- --update` 重生成并审阅 diff）；用
   `cargo run -p trel-bench --release -- --quick` 检查启动/运行时/HTML/原生 mock 帧基线
   （见 [BENCHMARKS.md](BENCHMARKS.md)）。Windows CI 的 `native-render-windows` 作业在
   `UPDATE_SNAPSHOTS=0` 下运行 headless mock-platform/交互驱动测试、软件快照 golden 校验、
   契约测试与冒烟，不创建 GPU/真实窗口，不产生真实 GPU 帧或真实窗口像素结果。

## 5. 已知限制与后续

- 无完整原生文本整形（UAX #29 字素/换行/双向）、多光标或富文本编辑。
- 无异步 effect/后台任务集成；宿主负责异步状态并重建树。
- 无 GPUI/AccessKit 无障碍节点投影；HTML 预览的 ARIA 语义不会自动出现在原生层。
- 变量行高虚拟列表依赖首帧估算 + 后续布局探测回填；无预测量通道、无自定义滚动惯性；
  高级 data grid（列拖拽/分组/导出）未实现。
- 拖拽与外部文件拖入为渲染器本地边界，未接入原生 OLE `IDropTarget`/OS 拖出；多窗口
  不支持置顶/跳过任务栏/失焦隐藏（GPUI 0.3 `WindowOptions` 无对应字段），无窗口状态持久化。
- 无真实 GPU/离屏帧 PNG 截图流水线：GPUI 0.3.0 在 Windows 不提供 `PlatformHeadlessRenderer`；
  现有的 `tests/snapshots/` golden 来自独立的确定性 CPU 软件回退光栅化器（代表性 Role 子集、
  固定点阵/占位块文本、无阴影/渐变/SVG/虚拟滚动/动画），只用于主题 token 与布局/绘制意图的
  软件回归，不等同于真实窗口或 GPU 像素验证；真实原生测试仍以纯逻辑与 mock-platform 布局/
  绘制/交互为主。
- 其他缺口与推进顺序见 [NATIVE_RENDERER_GAP.md](NATIVE_RENDERER_GAP.md)。
