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

- **Rust 版本**：`trel-render-gpui` 的 `rust-version = "1.100"`，依赖 GPUI 0.3.0（跟踪最新
  stable，其依赖图当前需要 Rust 1.100+）；工作区其余部分 MSRV 为 1.85。使用本 crate 的项目
  必须使用 Rust 1.100+；它不参与工作区 1.85 MSRV 检查。
- `trel-render-gpui` 是独立的 workspace 成员，不改变 `trel` 门面 crate 的依赖与 HTML
  默认行为。如果你的应用已经直接依赖 GPUI，请保持与 `gpui = "0.3.0"` 兼容。
- 可运行的最小窗口示例：`cargo run -p trel-render-gpui --example hello`（需要真实桌面窗口；
  CI/无显示器环境使用 mock-platform 测试、`tests/snapshots/` 软件回退快照 golden 与
  `trel-bench`；快照可用 `cargo run -p trel-render-gpui --example snapshots --locked` 校验，
  `-- --update` 重新生成，见 `crates/trel-render-gpui/tests/snapshots/README.md`；Linux/macOS 另有
  feature `gpu-snapshot` 的真实 GPUI 无头 GPU 快照，见下文第 6 条与 `tests/gpu_snapshots/README.md`）。
- 完整 `Session` 端到端示例：`cargo run -p trel-render-gpui --example session_counter` 把
  `RenderOptions::on_action` 收到的事件排队，由前台任务调用 `Session::act` 并把
  `Session::tree()` 回写 `TrelView::set_tree`；无头版本见
  `crates/trel-render-gpui/tests/runtime_integration.rs`（覆盖按钮、文本输入回调与 undo/redo）。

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
  最小尺寸、位置、可缩放/移动/聚焦/显示、激活与关闭）；`WindowManager::save_state(cx, path)` /
  `load_state(path)` 支持版本化 JSON 窗口状态持久化（≤64 窗口、≤256 KiB、安全路径校验
  拒绝 `..`/目录/符号链接、同目录原子写入），`SavedWindowState::to_window_config` 可恢复
  几何/标题；`WindowManager::install_close_autosave(cx, path)` 通过 GPUI
  `Window::on_window_should_close` 在受管窗口关闭前自动保存实时几何/标题（并为之后打开的窗口
  保留路径，`auto_save_path()`/`clear_close_autosave()` 可查询/关闭），不会阻止关闭。GPUI 0.3
  `WindowOptions` 仍不支持置顶、跳过任务栏或失焦隐藏；渲染器通过 `raw-window-handle`
  取得平台句柄：Windows 用 `trel-platform-windows::window_style`（`SetWindowPos`/
  `SetWindowLongPtrW`/`ShowWindow`），macOS 从 AppKit `NSView` 取其 `NSWindow` 并用
  `trel-platform-macos::window_style`（`NSWindow.setLevel:` / `orderFrontRegardless` /
  `orderOut:` / `hidesOnDeactivate`；`skip_taskbar` 在 macOS 返回 `Unsupported`，Dock 属于
  应用级策略）；并安装 GPUI 激活观察器：失焦时按 `WindowConfig::hide_on_blur` 隐藏，重新激活
  时重应用置顶/无任务栏；`TrelView` 与 `WindowManager` 提供 `set_always_on_top`/`set_skip_taskbar`/
  `set_hide_on_blur`/`set_window_visible`/`window_style`，`WindowConfig::flags()`/`WindowFlags`
  暴露标志。失焦隐藏后需宿主显式 `set_window_visible(true)` 恢复显示；其他平台返回
  `Unsupported`，GPUI mock 平台无原生句柄返回 `Unavailable`；Win32 辅助与 macOS 平台原语已有
  测试，真实 GPUI 窗口的置顶/失焦隐藏效果仍需桌面会话手工验证。窗口位置在显示器外时仍需
  宿主自行 clamp。
- **macOS 平台原语**：`trel-platform-macos` 提供与 Windows 同构的独立 crate：`window_style`
  （NSWindow 置顶/可见性/`hidesOnDeactivate`，AppKit 非主线程返回 `Unavailable`，
  `set_skip_taskbar` 为 `Unsupported`）、Dock badge/attention、`NSStatusItem` 托盘与菜单
  （`Tray`/`TrayConfig`/`TrayMenuEntry`/`TrayEvent`，有界队列/回调，主线程 AppKit）、
  `UNUserNotificationCenter` 通知校验/展示（bundle guard）与显式
  `install_notification_delegate` 点击激活桥（`NotificationActivation`）、GPUI 安全的 Dock
  reopen 观察器（`install_reopen_observer` 动态子类代理现有 `NSApplicationDelegate` 并转发
  原始实现，`ReopenEvent` 队列；`handle_application_reopen` 供自定义 delegate 调用）、
  Carbon 全局快捷键解析/注册/事件队列、`flock`+Unix socket 单实例/激活转发、钥匙串
  `SecItem*`，以及 `bundle_resources_dir`/`bundle_fonts_dir`（从
  `.app/Contents/MacOS/exe` 推导 `Contents/Resources`，可传给 `RenderOptions::font_dir`）。
  `trel-render-gpui::native` 在 macOS 从 raw AppKit `NSView` 取其 `NSWindow` 并应用上述窗口
  标志；非 macOS 目标返回 `Unsupported` 桩。完整接入示例见
  `crates/trel-render-gpui/examples/macos_host.rs`；真实通知横幅/点击投递仍需已打包签名
  的 `.app`（代码签名/公证流水线不在仓库内），托盘/通知/Carbon/窗口效果需桌面手工 QA。
- **Linux 平台原语**：`trel-platform-linux` 是零依赖独立 crate（非 Linux 目标为 `Unsupported`
  桩）：真实 `flock`+Unix socket `SingleInstance` 激活转发、EWMH 窗口标志（`wmctrl`/`xprop`
  桥接，X11/XWayland；`hides_on_deactivate` 为 `Unsupported`）、FreeDesktop 通知
  （`notify-send`）、`secret-tool` 密钥桥、XDG 路径/字体资源目录、可移植快捷键解析与托盘
  模型/事件队列。明确边界：X11 `XGrabKey`/Wayland global shortcuts 后端与
  StatusNotifierItem D-Bus 托盘后端仍未实现（返回明确 `Unsupported` 与 `backend_status()`）；
  无桌面工具/会话时返回结构化 `Unavailable`，Linux 运行时测试在 Linux CI/桌面运行。
- **语义树更新**：渲染器从不修改语义树。`on_action` 收到的 `ActionEvent { node_id, role, action, arg }`（`arg` 可用于带参数动作/AccessKit SetValue，其余为 `None`；可直接传 `Session::act(node_id, action, arg.as_deref())`）
  应交给宿主状态机/运行时处理；宿主生成新的 `SemanticTree` 后调用 `TrelView::set_tree(tree, cx)`；
  需要替换回调时用 `TrelView::set_on_action` / `set_on_text_change` / `set_on_drag_drop` /
  `set_on_value_change`。回调在 GPUI 事件分发中同步执行且不携带 `App` 上下文，因此接
  `trel-runtime` 的典型做法是把事件写入共享队列，在前台任务/下一帧调用 `Session::act`
  （文本输入用 `on_text_change` → `Action::SetText`）并发布 `Session::tree()`；
  `examples/session_counter.rs` 是完整最小实现，`tests/runtime_integration.rs` 在 mock 平台验证
  action、文本输入、undo/redo 都会反映到渲染树。
- **宿主回调**：
  - `on_text_change(TextChangeEvent { node_id, text, composing })`：可编辑 `TextInput` /
    `Textarea` / `Search` 与 CommandPalette 搜索框草稿；`composing=true` 表示 IME 预编辑中。
  - `on_value_change(ValueChangeEvent { node_id, role, value })`：Slider/Pagination/DatePicker/
    Calendar/Scrollbar/Rating/Carousel/ColorPicker/Combobox 以及 Checkbox/Radio/Switch 本地
    预览状态变化；若节点声明兼容动作，也同时触发对应 `on_action`。`TrelView::control_value`
    读取本地预览值，`control_checked` / `control_expanded` 读取勾选/展开本地预览；宿主更新
    语义树会覆盖并丢弃相应预览（渲染器从不写回树）。
  - `on_drag_drop(DragDropEvent { source_id, source_role, source_parent_id, source_index,
    target_id, target_role, target_parent_id, target_index, payload, selected_ids })`：指针拖拽
    完成后的结构化载荷（源节点处于选中态时 `selected_ids` 携带同组已选可拖拽兄弟，支持可选多选
    拖拽）；宿主负责重排/跨列移动并更新树；`trel-core` 的 `Action::Drag` 仍为单字符串。
    `DragDropEvent::to_payload()` / `to_payload_with_coordinates()` / `to_host_event(phase)` /
    `action_arg()` 可直接转换为 `trel_core::DragPayload`、`HostEvent::Drag` 与兼容动作参数；
    `RenderOptions::on_host_event`（别名 `forward_drag_drop_to_host_event`）把完成的拖放作为
    `HostEvent::Drag { phase: Drop, .. }` 转发给宿主（可直接接入 `Session::act_drag`/`host_event`）。
  - `on_host_event(trel_core::HostEvent)`：接收渲染器转发的核心结构化宿主事件（当前为完成拖放
    的 `HostEvent::Drag`，含多选 `selected_ids`）。
  - `on_toast_dismiss(ToastDismissEvent { node_id })`：`timeout=N` / `auto-dismiss=N`（毫秒）
    或 `RenderOptions::toast_auto_dismiss` 触发本地隐藏；队列仍由宿主维护。
  - `on_files_dropped(FilesDroppedEvent { paths })`：外部文件拖入；`files::pick_files` 封装
    原生文件对话框（`FileDialogOptions`/`FileDialogResult`），`pick_files_with_app` 额外把
    `&mut App` 传给回调以便更新视图。`Upload` 节点按 `accept=...` 过滤外部落入/选择文件，
    本地记录可通过 `TrelView::uploaded_files(node_id)` 读取；"Choose files…" 通过
    `pick_files_with_app` 接线，外部落入仍触发 `on_files_dropped`。
  - `ole` / `native` 模块（Windows OLE 桥）：`OleFileDropTarget::register(hwnd)` 在窗口 HWND
    上注册 `trel-platform-windows::FileDropTarget`，OLE 回调只把落下的文件路径推入线程安全的
    `OleDropQueue`；`RenderOptions::ole_drop(true)` 会在打开窗口/首帧通过
    `raw-window-handle` 的 `HasWindowHandle` 取得 GPUI 窗口 HWND 自动尝试注册（RAII 注销、
    每帧 `drain_ole_drops` → `handle_external_files`），并以 `TrelView::ole_drop_status()`
    报告状态；GPUI 0.3 真实 Windows 窗口自身已注册 `IDropTarget`，此时状态为
    `AlreadyRegistered`，文件拖入仍走 GPUI `on_drop` → `handle_external_files`。宿主也可用
    `attach_ole_drop(hwnd)`/`OleFileDropTarget` 手动注册并 `drain_paths()`；纯转换辅助
    （`event_paths`/`dropped_paths`/`event_position`）与队列测试跨平台。最小 OLE 拖出源位于
    `trel_platform_windows::begin_file_drag`/`begin_text_drag`（GPUI 窗口包装
    `native::begin_file_drag`/`begin_text_drag`）：`IDataObject` 提供 `CF_HDROP`/
    `CF_UNICODETEXT` 并调用 `DoDragDrop`，需要 STA 桌面线程与消息泵，不能在 headless 自动测试，
    渲染器也不会在指针拖拽中自动发起；GPUI 0.3 `Window` 固有 `window_handle()` 返回
    `AnyWindowHandle`，需 UFCS 调用 `HasWindowHandle::window_handle` 取得原始 `HWND`。
  - `TrelView::rich_cache_stats(node_id)`：返回 `RichText` 节点增量 Markdown 缓存统计
    （`full_parses`/`incremental_feeds`/`appended_bytes`/`last_delta`）。原生 `RichText` 以
    `StreamingMarkdownCache` 持有共享 `MarkdownStream`：`value` 仅追加时只喂增量尾部，已定稿块
    不重解析，相同值 no-op，非追加修改才整段重解析一次；最终渲染块与一次性解析一致。宿主也可
    直接使用公开的 `StreamingMarkdownCache`。
  - `RenderOptions::hover_card_leave_delay(Duration)` / 节点 `leave-delay=N`：HoverCard
    离开宽限期（默认 0 保持历史立即隐藏行为）；鼠标进入 HoverCard 本身会保持可见。
    Toast 悬停暂停自动消失倒计时。`TrelView::chat_fold_open(key)` 读取原生 `RichText`
    对话折叠块本地状态（`chat_fold_key(node_id, block_index)`）。
- **快捷键注册表**：`shortcuts` 模块提供纯函数 `Shortcut`/`ShortcutModifiers`/`ShortcutRegistry`
  （`Ctrl+Shift+P` 等解析、首个绑定生效、重复/冲突检测）。通过
  `TrelView::set_shortcuts(registry, callback, cx)` / `bind_shortcut` / `set_on_shortcut`
  安装后在文本编辑/焦点处理之前分发 `ShortcutEvent { action_id, shortcut }` 并停止传播。
- **主题**：
  - `RenderOptions::theme(theme)` 接受任意 `trel_theme::Theme`，包括 `extends = "light"`
    部分覆盖、自定义 token 与 `[dark.*]` 暗色覆盖。
  - `RenderOptions::color_scheme(ColorScheme::Dark)` 选择暗色 token 集。
  - `RenderOptions::resolved_theme()` / `TrelView::resolved_theme()` 返回桥接后的
    `ResolvedTheme`（颜色、字体、字号比例、圆角、间距、阴影、动效）。
  - 无法解析的自定义 token 回退到内置默认值并记录在 `ResolvedTheme::warnings`。
  - `RenderOptions::reduced_motion(true)` 或 GPUI `App::reduce_motion()` 跳过非必要动画。
- **字体与文本整形**：`--font-display`/`--font-body`/`--font-mono` 解析为 GPUI 主字体，并
  自动追加 CJK 回退（`Noto Sans SC`，Windows 追加 `Microsoft YaHei`，macOS 追加
  `PingFang SC`，另含 `Noto Sans CJK SC`）。渲染器不打包/不联网下载字体文件；宿主可注册
  本地 `.ttf`/`.otf`/`.ttc` 资源：
  - `RenderOptions::font_dir(path)` / `register_font_file(path)` /
    `register_font_asset(asset)` / `font_from_bytes(name, bytes, weight, style)`；
    `open_window`/`run`/`open_window_with_config` 创建窗口前自动注册到 GPUI
    `TextSystem::add_fonts`（返回报告可由 `TrelView::font_registration()` 查看，含
    `registered`/`total_bytes`/`warnings`）；手动构建 `TrelView` 时先调用
    `RenderOptions::register_fonts(cx)`，或直接使用 `fonts::register_font_file(cx, path)` /
    `register_font_dir(cx, path)` / `register_font_assets(&text_system, assets)`。
  - 路径校验：仅 `.ttf/.otf/.ttc`（大小写不敏感）、拒绝空路径/不存在/目录/符号链接/非普通
    文件、单文件 ≤32 MiB、目录非递归扫描 ≤32 文件且合计 ≤128 MiB、校验 TTF/OTF/TTC
    容器魔数；显式文件错误返回结构化 `FontError`，目录内被跳过的条目记录为
    `FontWarning`；重复字节在批次内去重并告警。
  - 显示整形/双向/换行由 GPUI 平台文本栈负责并有依赖与测试依据：Windows DirectWrite
    `IDWriteTextLayout`（OpenType 整形、bidi levels、字体回退）、Linux `cosmic-text 0.19`
    + `harfrust 0.5.2` + `unicode-bidi 0.3.18` + `unicode-linebreak 0.1.5`、macOS
    CoreText `CTLine`；GPUI 行包装用 `icu_segmenter` 计算 UAX #14 断行机会。Windows
    真实平台测试（`tests/font_shaping.rs`）覆盖混合拉丁/阿拉伯/希伯来/CJK bidi 视觉顺序、
    CJK 换行、emoji/ZWJ、normal/bold/italic face 解析与系统字体文件注册；非 Windows 或
    后端不可用时跳过。
  - 边界：Trel 不暴露显式 RTL 段落基方向/对齐；编辑器光标/选区移动删除仍是逻辑字素顺序
    （无视觉顺序 bidi 光标导航/多光标/富文本编辑）；远程下载与仓库内打包字体仍是宿主/
    平台边界（`text::font_resource_policy()`）。
- **虚拟滚动**：`RenderOptions::virtual_scroll(VirtualScrollOptions)` 配置阈值/估算行高/
  overscan/默认视口/粘底/`kinetic_scroll`；`List`/`Table` 节点可用 `virtual`、`max-h=N`、
  `item-h=N`、`overscan=N`、`stick-bottom`、`kinetic-scroll` 覆盖。
  `RenderOptions::kinetic_scroll(true)` 启用渲染器自有的可选动能惯性滚动（默认关闭，保持原有
  直接夹紧滚轮行为并交给 GPUI/平台触控板惯性）：纯模型 `KineticScroll` 实现速度/指数摩擦/
  最小速度沉降/边界吸收，虚拟列表用确定性 16ms 定时器推进直到沉降；`VirtualListState`/
  `VirtualListModel` 的锚定与粘底仍生效。`TrelView::virtual_stats(node_id)` 暴露最近一帧的
  可见/渲染范围，`scroll_node_to` 可编程滚动（会停止残余惯性）。变量行高先按估算渲染，再由
  GPUI 布局探测回填实测高度并保持顶部锚点；仍无预测量通道。
- **动画与交互过渡**：`animation` 模块提供纯函数缓动/弹簧/减少动态工具（`ease_cubic_bezier`、
  `transition_progress`、`spring_value`、`MotionSpec` 等）、可取消/可重定向的纯动画控制器
  `AnimationController`（eased/spring、`advance`/`retarget` 从当前值续接/`cancel` 冻结当前值/
  `reduced_motion` 直接跳目标）以及可复用交互过渡图
  （`InteractionState`/`InteractionTarget`/`InteractionGraph`/`InteractionKind`、
  `interaction_graph(theme, kind)`、`InteractionTransition`）：按 disabled > pressed > hover >
  focus > normal 优先级解析目标，可用主题 fast 动效插值颜色/透明度并遵守减少动态；
  `InteractionTransition` 在运行中重定向时以当前显示色作为新起点，无跳变。渲染器把主题动效
  token 接入模态/浮层/Toast 入场、按钮 `NodeState.pressed` 反馈、Spinner/RefreshIndicator 与
  不确定/圆形 Progress，并把过渡图目标色接入按钮/图标按钮/卡片/输入悬停、聚焦与按压状态。
  逐元素持久动画接线（全角色动效覆盖）仍为增量工作；宿主可用 `AnimationController`/
  `InteractionTransition` 驱动自定义可打断过渡。
- **布局约束与文本**：`Positioned` 支持对齐标志与 `left/right/top/bottom`（或 `x`/`y`）
  像素/百分比偏移；容器、卡片与 `Positioned` 支持 `w/h/min-w/min-h/max-w/max-h` 像素或
  `%` 约束（显式宽高不参与 flex 收缩）。渲染器布局与组件热路径统一从
  `node.parse_props()` 迁移到 `trel_core::CompiledProps`（typed `grid_props`/`wrap_props`/
  `padding`/`scroll_props`/`table_props`/`column_header_props`/`text_input_props`/`slider_props`
  等访问器 + 兼容 raw 访问器），行为保持不变。`layout::hairline_px(scale)` 与
  `layout::snap_device_pixel(value, scale)` 提供 HiDPI 1 物理像素发丝线与设备像素对齐，
  `Separator` 使用窗口缩放因子保持真实发丝线；`Scroll` 使用 GPUI 溢出滚动并绘制轻量滚动条
  占位（`no-scrollbar`/`hide-scrollbar` 可关闭）。`Text` 支持 `truncate`/`ellipsis`/
  `ellipsis=N`/`max-chars=N`（字素簇感知省略）以及 `link`/`href`/`url` 的强调色下划线视觉样式
  （不打开 URL）。
- **无障碍**：已接入 GPUI 0.3 内置 AccessKit（macOS/Windows/Linux 平台适配器）。`TrelView`
  在 `window.is_a11y_active()` 时通过根容器的 `a11y_synthetic_children` 发布保留语义父子
  层级的合成节点（稳定 hash `NodeId`、`map_role`、label/value/description/state、上一帧
  物理像素 bounds；`Window` 根映射到渲染容器，仅在根容器下列出顶层语义节点）。通过
  `window.on_a11y_action` 注册 Click/Focus/SetValue：Click 转发 `ActionEvent`；Focus 在转发
  回调的同时把原生 GPUI 焦点移到对应节点；SetValue/SetText 把 `ActionData::Value`/
  `NumericValue` 填入 `ActionEvent.arg`，对可编辑输入更新本地草稿并触发 `on_text_change`
  （支持的值/开关控件同步本地预览并触发 `on_value_change`），仍通知 `on_action` 供宿主
  提交会话（`tests/a11y_integration.rs` 在 mock 平台激活真实 a11y 树并验证层级与本地效果）。
  `accessibility::build_tree` / `build_tree_with_bounds` 仍提供纯 `trel-platform-windows`
  映射供非 GPUI 宿主/测试；`UiaBridge` 仅保留给不走 GPUI 适配器的 Windows 宿主。真实
  VoiceOver/Narrator/NVDA/Orca 播报与平台动作投递仍需桌面手工 QA。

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

`[css]` 自定义变量与 `[component.<key>]` 组件覆盖是 HTML 预览/宿主侧边界（原生端不解析任意
CSS，宿主可在自有 GPUI 元素中应用自定义样式）；原生端读取上述类型化 token，并使用交互过渡图
（`animation::InteractionGraph`/`interaction_graph`/`InteractionTransition`）驱动
normal/hover/focus/pressed/disabled 状态色；`Positioned` 对齐/偏移、尺寸 min/max/百分比、
HiDPI 发丝线、滚动条占位与文本省略/链接样式已接入原生布局；本地宿主字体 `.ttf/.otf/.ttc`
由 `fonts`/`RenderOptions` 经 GPUI `TextSystem::add_fonts` 注册，远程下载与仓库内打包字体仍
由宿主/平台负责，渲染器不下载字体。

## 3. 角色支持矩阵

当前 **全部 94 个 Role** 均有专用原生渲染器（`SUPPORTED_ROLES` / `RenderKind::for_role`）；
`RenderKind::Fallback` 仅作为未来未知角色的防御性通用虚线容器保留，当前 `fallback_roles()` 为空。
其中 `Map`、`WebView`、`Video`、`Canvas` 是安全占位/受限展示（不加载网络、不播放媒体），
其余角色具备原生布局/交互呈现；仍不代表 HTML/原生行为逐像素对等。

| 分类 | 已原生渲染的 Role |
|---|---|
| 页面骨架与布局 | `Window`、`Screen`、`Toolbar`、`Row`、`Stack`、`Grid`、`Wrap`、`Padding`、`Spacer`、`Scroll`、`Separator`、`Positioned`、`Scaffold` |
| 文本与状态 | `Text`、`Heading`、`Status`、`Banner`、`Empty`、`RichText`、`CodeViewer`、`Statistic`、`Timeline`、`Breadcrumb` |
| 操作与输入 | `Button`、`IconButton`、`TextInput`、`Textarea`、`Search`、`NumberInput`、`MaskedInput`、`OtpInput`、`TagInput`、`Checkbox`、`Radio`、`Switch`、`Slider`、`Rating`、`ColorPicker`、`Chip`、`Upload` |
| 选择与导航 | `Combobox`、`MultiSelect`、`SegmentedButton`、`DatePicker`、`Calendar`、`TimePicker`、`Pagination`、`Carousel`、`TabList`、`Tab`、`TabPanel`、`AppBar`、`NavigationBar`、`NavigationRail`、`NavigationDrawer`、`TreeView`、`Stepper`、`ExpansionTile` |
| 展示与媒体 | `Tag`、`Avatar`、`Progress`、`Spinner`、`Skeleton`、`Card`、`Badge`、`Icon`、`Image`、`LoadingOverlay`、`RefreshIndicator`、`Chart`、`Heatmap`、`Map`、`WebView`、`Video`、`Canvas` |
| 数据 | `List`、`ListItem`、`Table`、`ColumnHeader`、`Cell`、`Scrollbar` |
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
4. **确认角色覆盖**。用 `is_supported(role)` / `fallback_roles()` 审计你的树：全部 94 角色
   已有专用原生渲染器，`fallback_roles()` 目前为空。但 `Map`/`WebView`/`Video`/`Canvas`
   是安全占位（`WebView` 仅显示显式 http(s) URL 且不加载，`Video` 校验媒体源但不播放），
   如果你的产品需要真实地图/嵌入网页/视频播放，仍应保留 HTML 预览（`--serve`）或由宿主
   提供原生替代。
5. **注意原生交互边界**。原生输入支持编辑/选区/IME/剪贴板/撤销重做，光标/选区/删除按
   UAX #29 扩展字素簇移动（`unicode-segmentation`），但仍无完整换行/双向文本整形与多光标；
   `Image` 默认显示确定性的 alt 文本占位，只有 `allow_local_images(true)` 才加载本地路径，
   远程 URL/data URI 永不加载；`RichText` 消费共享 Markdown 模型且不解析 raw HTML，
   围栏代码与补丁块复用 `trel_render_html::highlight`，reasoning/tool_call/file_patch
   折叠块支持本地点击展开/收起；拖拽为单窗口指针状态机，Windows 提供最小 OLE 文件/文本拖出
   helper 与可选 OLE 文件拖入（`RenderOptions::ole_drop(true)` / `ole::OleFileDropTarget`），
   但交互式拖出/真实桌面 OLE 落盘仍需桌面会话；Checkbox/Radio/Switch/Combobox 与
   ExpansionTile/TreeView 有本地预览并通过回调上报，语义树始终由宿主拥有；`Progress` 圆形/
   不确定态与 Spinner/RefreshIndicator 使用主题 token 动画并遵守减少动态；`[css]`、
   `[component.<key>]` 与打包字体仍不在原生层，但 GPUI 内置 AccessKit（层级合成节点 +
   Focus/SetValue 本地效果）、纯投影辅助（`accessibility::build_tree`）与可选快捷键注册表
   （`shortcuts`）已提供；HTML 预览提供与原生一致的 `--submit-on-enter` Enter 提交语义。右键 ContextMenu、
   级联子菜单、HoverCard 延迟/可配置离开宽限期、Toast 可选自动消失/悬停暂停已接入；掉入/
   选取的 Upload 文件经 `accept` 过滤后本地记录并通过 `on_files_dropped` 上报。
6. **验证与回归**：以 HTML 预览作为视觉参考时，运行 `cargo test -p trel-contract-tests --locked`
   校验角色/主题契约；用 `cargo test -p trel-render-gpui --locked` 验证 mock-platform 布局/绘制、
   交互、虚拟滚动、拖拽、动画纯函数与计时器行为（含 `interaction_driver` 交互驱动测试、
   `runtime_integration` 的 `Session` → `TrelView` → `Session::act` 端到端测试与
   `font_shaping` 字体资源/真实平台整形双向测试，后者在非 Windows 跳过）；用
   `cargo test -p trel-render-gpui --test snapshots --locked` 或
   `cargo run -p trel-render-gpui --example snapshots --locked` 校验 `tests/snapshots/` 的
   确定性 CPU 软件回退快照 golden（5 张 PNG + SHA-256 `manifest.txt`；代表性子集的整数几何
   paint-list 光栅化、固定 5x7 ASCII 点阵与 7x7 CJK 占位块，**不是 GPUI 场景或 GPU 帧捕获**，
   也不使用真实字体整形/阴影/SVG/虚拟滚动/动画；有意修改后用 `UPDATE_SNAPSHOTS=1` 或
   `--example snapshots -- --update` 重生成并审阅 diff）。真实 GPUI 无头 GPU 快照（仅 Linux
   wgpu / macOS Metal，feature `gpu-snapshot`）用
   `cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked` 或
   `cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked` 校验
   `tests/gpu_snapshots/`；未提交 `manifest.txt` 时用 `UPDATE_GPU_SNAPSHOTS=1` / `-- --update`
   生成（update 先两次渲染确认确定性；初始目录只有 README、不伪造 golden，首次
   `native-render-linux-gpu` CI 作业在 Mesa lavapipe + DejaVu/Noto CJK 字体环境生成真实 Linux
   截图并上传 artifact 供审阅提交，之后 CI 字节校验；真实 GPU golden 与驱动/字体环境绑定，
   不跨 GPU/OS 移植）。用 `cargo run -p trel-bench --release -- --quick` 检查启动/运行时/HTML/
   原生 mock 帧基线（见 [BENCHMARKS.md](BENCHMARKS.md)）；`--quick --only chat` 运行 1000 条
   虚拟化聊天消息的流式追加基准（报告帧耗时、增量解析统计、渲染项数与进程 RSS 前后/增量
   KiB）。真实 tokio/OpenCode SSE 接入示例为 `examples/opencode_sse_host.rs`
   （共享解析/重连辅助 `examples/support/opencode_sse.rs`，集成测试
   `tests/opencode_sse_host.rs`；仅明文 `http://`，64 条批次 / 16ms tick，失败批次回滚后
   重发布 `session.tree()`）。Windows CI 的
   `native-render-windows` 作业在 `UPDATE_SNAPSHOTS=0` 下运行 headless mock-platform/交互驱动
   测试、软件快照 golden 校验、契约测试与冒烟，不创建 GPU/真实窗口，不产生真实 GPU 帧或真实
   窗口像素结果；Linux CI 的 `native-render-linux-gpu` 作业在无显示服务器的 `ubuntu-latest` 上
   运行真实 `WgpuHeadlessRenderer` 截图/校验；macOS CI 的 `native-render-macos` 作业运行
   `trel-platform-macos`、input/a11y/board/chat/opencode_sse 集成测试与 macOS Metal
   `MetalHeadlessRenderer` 快照/校验（无已提交 manifest 时 `--update` 生成 5 个 fixture 并上传
   artifact）。**本机验证**：在安装 Xcode Metal Toolchain 的 macOS 上以
   `cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked -- --update`
   实际生成了 5 张真实 Metal GPU 截图并二次校验通过（未提交环境绑定的 golden）；Linux
   `WgpuHeadlessRenderer` 路径尚未在本机或真实 GitHub Actions 上实测，仅做 Linux 目标编译检查。

## 5. 已知限制与后续

- 无完整原生文本整形（换行/双向文本）、多光标或富文本编辑；字素簇导航与删除已按
  UAX #29 实现。IMM/GPUI IME 路径可用，`trel-platform-windows::ime_caret_bounds`/
  `set_ime_caret_from_bounds` 与 `TrelView::bounds_for_range` 的 Windows 适配已把逻辑光标
  bounds 接到 IMM32 组合/候选窗定位（无 HWND/无 IME 上下文时非致命）；macOS 上 GPUI 的
  `NSTextInputClient::firstRectForCharacterRange` 使用 `TrelView::bounds_for_range` 返回的
  光标矩形，候选窗可跟随光标（需桌面输入法手工 QA）。真实 TSF/候选窗渲染与快捷键冲突仍需
  带输入法的桌面会话验证；macOS 手工 QA 清单：Cmd+←/→ 行首尾、Cmd+↑/↓ 文首尾、
  Cmd+Backspace/Delete 行删、Option+Backspace 删词、Option 死键输入（如 Option+e）、中文输入法
  组合中 Enter 不提交/不换行、流式 `set_tree` 期间草稿/焦点/候选保持。
- 无异步 effect/后台任务集成；宿主负责异步状态并重建树（真实 tokio/OpenCode SSE 接入见
  `examples/opencode_sse_host.rs` 与 `tests/opencode_sse_host.rs`，仅作为宿主集成示例）。
- 无障碍通过 GPUI 内置 AccessKit（层级合成子节点 + `on_a11y_action` 动作映射，Focus 真实
  转移焦点、SetValue 更新本地草稿/值预览并转发 `arg`）接入；
  `accessibility::build_tree`/`build_tree_with_bounds` 与 `UiaBridge` 仅作为非 GPUI 宿主的纯映射备用。
  真实屏幕阅读器交互仍需桌面端手工核对；`tests/a11y_integration.rs` 在 mock 平台激活 a11y 树并校验层级与本地效果。
- 变量行高虚拟列表依赖首帧估算 + 后续布局探测回填，仍无预测量通道；自定义动能惯性滚动为
  可选（`RenderOptions::kinetic_scroll(true)` 或节点 `kinetic-scroll`，默认关闭以保持原行为）；
  高级 data grid（列拖拽/分组/导出）未实现；`Scroll` 仅绘制轻量滚动条占位。
- 拖拽为单窗口指针状态机，支持结构化载荷转换（`DragPayload`/`HostEvent::Drag`）与可选的
  同组选中项 `selected_ids` 多选拖拽；Windows OLE 拖出源 `begin_file_drag`/`begin_text_drag`
  （`trel-platform-windows::drag_source`）提供 `CF_HDROP`/`CF_UNICODETEXT` `IDataObject` +
  `DoDragDrop`，纯编码/校验与 `IDataObject::GetData` 可测试，但交互式拖出需要桌面 STA +
  消息泵，渲染器未自动从指针拖拽发起；真实桌面拖拽 e2e 仍为手工/平台边界。外部文件拖入可
  通过 GPUI `on_files_dropped`、`RenderOptions::ole_drop(true)` 自动尝试注册或可选
  `ole::OleFileDropTarget`（宿主提供 HWND/手动 drain，队列路径交给
  `TrelView::handle_external_files`）接入；GPUI 0.3 真实 Windows 窗口已注册自身 OLE
  `IDropTarget`，自动注册会报告 `AlreadyRegistered` 并由 GPUI `on_drop` 投递；隐藏窗口上的
  注册/撤销与 mock 无 HWND 错误路径已测试，无真实桌面 OLE 落盘 e2e。
  多窗口在 Windows 上通过真实 HWND 应用置顶/跳过任务栏/失焦隐藏（`WindowConfig` +
  `trel-platform-windows::window_style` + GPUI 激活观察器），在 macOS 上通过 AppKit `NSWindow`
  应用置顶/可见性/`hidesOnDeactivate`（`trel-platform-macos::window_style`，非主线程返回
  `Unavailable`，`skip_taskbar` 为 `Unsupported`）；mock 平台无原生句柄、其他目标返回
  `Unsupported`；隐藏窗口 Win32 辅助与 macOS 平台原语有测试，真实 GPUI 窗口效果需桌面会话验证；
  `WindowManager` 支持 JSON 状态保存/加载、位置配置与 `install_close_autosave` 关闭前自动保存
  （不再保存时需宿主持久化）。
- 级联菜单最多 3 层；键盘可进入/离开子菜单并进行前缀 typeahead，但超过 3 层的级联不渲染；
  `[css]`/`[component.<key>]` 原生覆盖与远程下载/仓库内打包字体加载为 HTML/宿主边界；
  本地 `.ttf/.otf/.ttc` 文件/目录/字节由 `fonts`/`RenderOptions` 校验并注册到 GPUI。
- `Map`/`WebView`/`Video`/`Canvas` 是安全占位，不做地图、嵌入网页、媒体播放或网络访问。
- 无 Windows 真实 GPU/离屏帧 PNG 截图流水线：GPUI 0.3.0 在 Windows 不提供 `PlatformHeadlessRenderer`
  （`gpu_snapshot` 在 Windows 返回明确错误，不伪造）；Linux（`WgpuHeadlessRenderer`，真实
  `CosmicTextSystem`）与 macOS（`MetalHeadlessRenderer`，需主线程）已提供 feature `gpu-snapshot`
  的真实 GPUI 无头 GPU 快照路径（`gpu_snapshot` 模块、`examples/gpu_snapshots.rs`、
  `tests/gpu_snapshots.rs`、`tests/gpu_snapshots/`）。macOS Metal 路径已在安装 Metal Toolchain
  的本机通过 `--update` 生成并校验 5 个 fixture；Linux CI 作业 `native-render-linux-gpu` 以
  lavapipe 运行但尚未实测；`tests/gpu_snapshots/` 不提交环境绑定的真实 PNG/hash（只有 README），
  首次 Linux/macOS CI 各自生成 artifact 供审阅。
  现有 `tests/snapshots/` golden 仍来自独立的确定性 CPU 软件回退光栅化器（`snapshot` 模块 +
  `examples/snapshots.rs`，代表性 Role 子集、固定 5x7 点阵/7x7 CJK 占位块、无阴影/渐变/SVG/
  虚拟滚动/动画），只用于主题 token 与布局/绘制意图的软件回归，不等同于真实窗口或 GPU 像素验证；
  Windows 原生测试仍以纯逻辑与 mock-platform 布局/绘制/交互为主。
- 其他缺口与推进顺序见 [NATIVE_RENDERER_GAP.md](NATIVE_RENDERER_GAP.md)。
