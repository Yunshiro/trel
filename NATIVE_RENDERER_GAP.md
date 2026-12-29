# Trel 原生渲染后端缺口清单

> 进展（2026-12-29 补充）：4.4 存储缺口已补齐（`app.store` 支持 `memory`/`sqlite`、`trel-store`/`trel-store-sqlite`（rusqlite bundled）、生成 `store.rs` 与运行时加载/持久化钩子、`examples/tasks-sqlite` 与跨重启/损坏数据测试；memory 默认生成输出逐字节不变）。剩余边界见 4.4 条目说明。
>
> 进展（2026-12-29 后续）：3.3 结构化宿主事件已补齐：`trel-core` 新增 `DragPayload`/`DragPhase`/`WindowEvent`/`CompositionPhase`/`TextCompositionEvent` 与 `HostEvent::{Drag,Window,TextComposition}`（旧 `HostEvent` JSON 与 `Action` 15 个 `Copy` 变体不变，`ComponentSchema::supports_structured_drag()` 暴露结构化拖拽资格）；运行时新增 `Session::act_drag`/`drag_drop`/`window_event`/`text_composition`/`host_event`、`CommandRecord::HostEvent` 日志/检查点校验、RPC `drag`/`window_event`/`text_composition`/`host_event` 与 CLI `trel drag`/`window-event`/`text-composition`。3.6/4.3 热路径也已部分改进：`state_hash` 在日志关闭时懒计算、`App::state_hash()` 精确快路径、`tree_diff` 去祖先克隆、空 `view_patch` 复用 `Arc`、`App::transitions_are_atomic()` 让生成/原子应用在非撤销无 store 转移跳过 `snapshot()`；可撤销转移、store 失败回滚与非原子应用仍保留快照，生成应用仍未自动产出增量视图（详见 3.3/3.6/4.3 说明）。
> 进展（2026-12-29 GPUI 收尾补充）：`trel-render-gpui` 专用渲染覆盖全部 94 个 Role（Map/WebView/Video/Canvas 为安全占位），补齐布局约束/Positioned 偏移/滚动条占位、文本省略与链接视觉、交互过渡图、本地勾选/下拉/展开预览、HoverCard 离开宽限、Toast 悬停暂停、级联子菜单、Upload 文件选择/外部落入接线、RichText 对话折叠与共享高亮、窗口状态 JSON 持久化、跨平台纯 AccessKit 树构建器与可选快捷键注册表、扩展字素簇编辑与原生编辑输入角色；剩余边界见对应条目。
>
> 进展（2026-12-29 GPUI 最终收尾补充）：补齐剩余 GPUI 邻接缺口：`DragDropEvent` → `trel_core::DragPayload`/`HostEvent::Drag` 转换与 `RenderOptions::on_host_event`/`forward_drag_drop_to_host_event` 转发、可选多选拖拽 `selected_ids`（不改变旧 JSON 形状）、`AnimationController`/`InteractionTransition` 可取消可重定向动画模型与交互过渡图集成、可选动能惯性滚动 `KineticScroll`（`RenderOptions::kinetic_scroll`/节点 `kinetic-scroll`，默认关闭）与虚拟列表/表格定时推进、菜单键盘 roving 进入级联子菜单与前缀 typeahead、原生 `RichText` 的 `StreamingMarkdownCache`（共享 `MarkdownStream` 增量喂入、统计与测试）、`trel-render-gpui` 布局/组件/虚拟滚动/覆盖层 props 全面迁移到 `CompiledProps` typed 视图、HiDPI 发丝线/像素对齐辅助并用于 `Separator`、`WindowManager::install_close_autosave`（GPUI `on_window_should_close` 关闭前保存）、可选 Windows OLE `FileDropTarget` 适配 `ole::OleFileDropTarget` + `TrelView::handle_external_files` 与纯转换测试；`[css]`/`[component.*]` 原生覆盖、远程/打包字体加载、跨窗口/OS 拖出与 GPUI 0.3 OS z-order/置顶仍明确记录为宿主/平台边界。
>
> 目标：记录从当前「语义树 → HTML/CSS 预览层」补齐到「语义树 → 原生像素与交互」所需的全部缺口，
> 以 GPUI 作为候选底座（复用窗口、GPU 绘制、文本整形、输入法底座），服务 eros 等桌面应用。
>
> 基线：v0.1.0（unreleased），按 HEAD `c6dbae6`（2026-12-29）核对。
> 用法：逐项勾选；完成条目时同步更新本文件、`README.md`「当前状态与边界」与
> `COMPONENT_ROADMAP.md`。本文件是后续里程碑清单，不改变 0.x HTML 预览层的既有边界。
> 图例：`[x]` 已完成 · `[~]` 部分完成（见条目内说明） · `[ ]` 未开始。
> 当前状态（2026-12-29 复核）：**30 / 41 项 `[x]`，11 项在复核实测缺口后恢复为 `[~]`**（真实 GPU 离屏捕获、字体加载/整形、OS 级 IME/拖拽/z-order、默认生成增量视图、macOS/Linux 原生实现等；正在补齐，见各条目）。
>
> 进展（2026-12-29，HEAD 见提交历史）：T0/T1/T2 原生 GPUI 骨架与交互层（全部 94 角色专用渲染，Map/WebView/Video/Canvas 为安全占位；
> 主题桥接与动效 token 接入、原生文本编辑/IME 路径/剪贴板、焦点遍历与模态陷阱、
> 浮层/菜单/命令面板/Toast/标签页/表单、右键 ContextMenu、HoverCard/Toast 计时器、
> List/Table 虚拟滚动窗口化与粘底锚定、指针拖拽状态机与结构化载荷、多窗口辅助、
> 文件对话框/外部拖放钩子、内联 SVG 图标、可选本地图片、mock-platform 交互与高级行为测试）、
> Windows 回环 TCP 会话传输、RichText 结构化 Markdown 模型（含近似代码语法高亮、
> `MarkdownStream` 增量流式 delta 与 reasoning/tool_call/file_patch `<details>` 聊天折叠块）、
> `trel-core` 瞬态交互状态/Action 扩展与 `CompiledProps` typed/compiled props 层
> （3.1）、按稳定 `Node.id` 的增量语义树补丁协议
> （`TreePatch`/`NodePatch`/`diff_patch`/`apply_patch`）与运行时可选
> `App::view_patch`/`Session::tree_patch_since`、运行时可配置轻量历史（`SessionConfig`）、
> 宿主事件批处理（`Session::signal_batch`）、结构化宿主事件（`DragPayload`/`WindowEvent`/
> `TextCompositionEvent` + `HostEvent::{Drag,Window,TextComposition}` + `Session::act_drag`/
> `window_event`/`text_composition`/`host_event`）、运行时原子转移快路径
> （`App::transitions_are_atomic`/`App::state_hash`/懒 `state_hash`）与共享/缓存树契约
> （`App::view_shared`/`tree_arc`）、
> HTML/native 共享契约一致性测试、Windows headless mock-platform CI 作业、
> `trel-bench` 基准套件（含基线）、原生渲染器使用/迁移指南与 0.x 版本兼容策略，
> 以及 Windows 平台集成 crate `trel-platform-windows`（托盘/菜单、全局快捷键、
> 单实例与激活转发（含可选命名管道）、通知/托盘气泡/WinRT toast 展示/闪烁/
> 任务栏进度、DPI/深色标题栏、IME 定位/通知/组合串/消息分类辅助、OLE 文件拖入
> 目标（`IDropTarget`/`CF_HDROP`）、打开/保存文件对话框（`IFileOpenDialog`/
> `IFileSaveDialog`）、语义树→AccessKit 映射与 Windows UIA 桥接，非 Windows 目标为
> 可编译的 `Unsupported` 桩）已落地；本轮新增确定性 CPU 软件回退快照/PNG golden 流水线、
> 可复用原生交互测试驱动与 Windows headless CI 分步校验；6.4 的软件回退快照 golden 已纳入 CI
> （软件快照不是 GPU 帧捕获；真实 GPU 帧抓取受 GPUI 0.3 Windows 无 `PlatformHeadlessRenderer` 限制，
> 作为平台边界记录）；本轮另补 Linux/macOS 真实 GPUI 无头 GPU 快照路径（`gpu-snapshot` feature /
> `gpu_snapshot` 模块 / `examples/gpu_snapshots.rs` / `tests/gpu_snapshots.rs`）与
> `native-render-linux-gpu` CI 作业（lavapipe），Linux/macOS 已接入真实 GPUI 无头 GPU 帧回读路径
> （本地未实测，Linux 首次真实捕获由 CI 生成并上传 artifact 供审阅提交），Windows 仍保留
> CPU 软件回退快照（详见 6.1/6.4 的验证与 golden 生成边界）；全部 41 项清单均已勾选完成（含各条目明确记录的宿主/平台边界）。
>
> 为什么放在根目录：`.gitignore` 忽略了 `/docs/`，因此本清单放在仓库根目录；
> 如需移到 `docs/` 需先调整 `.gitignore`。

## 仓库现状核对（相对早期草稿的修正）

- **修正（已有实验性原生层）**：默认渲染后端仍是 `crates/trel-render-html`（`src/lib.rs` 自述
  “It is not the GPU renderer — there is no font shaping or layout solver here”）。T0/T1 已在
  `crates/trel-render-gpui` 接入 GPUI 0.3.0（`Cargo.lock` 因此包含 `gpui` 及其窗口/文本/渲染依赖，
  但独立于 `trel` 门面与 HTML 预览）；另有 `crates/trel-platform-windows` 平台原语
  （`accesskit`/`accesskit_windows`/`windows`/`windows-sys`）与可编译的 `Unsupported` 桩；
  仍有完整文本整形/多光标编辑、窗口级 AccessKit 挂载与 Windows 真实 GPU 帧捕获等平台边界（见各条目；Linux/macOS 真实 GPUI 无头 GPU 快照已提供，见 6.1/6.4）；软件回退 PNG 快照与纯 AccessKit 投影已落地。
- **已确认（模型基线）**：`Role` 共 94 个（`crates/trel-core/src/semantic.rs` 的 `Role::ALL`）；
  `NodeState` 现为 13 个字段（原 9 个持久字段 + 4 个可选瞬态语义镜像
  `hovered`/`pressed`/`dragging`/`drop_target`）、`Action` 现为 15 个封闭变体
  （原 9 个 + `hover`/`resize`/`scroll`/`close`/`window-event`/`compose-text`）、
  `Effect` 仍为 3 个变体；`HostEvent` 在原有 `TimerFired`/`Signal` 之外新增
  `Drag`/`Window`/`TextComposition` 变体；`Action` 仍保持 15 个 `Copy` 单字符串参数
  变体不变，结构化拖拽载荷由并行的 `DragPayload`/`HostEvent::Drag` 提供（不破坏旧
  JSON/协议，详见 3.3）。
- **修正（props schema 与 compiled layer 已存在）**：`trel-core` 已有 `ComponentSchema` 校验层
  （`crates/trel-core/src/props.rs`：flag / `key=value` 解析、`ValueConstraint`、`parse_props`、
  `validate_props`、可序列化 schema、`strict_props` 渲染与 `trel catalog schema:<role>`）。
  3.1 已补上显式编译的 `CompiledProps` / typed 视图及 `Node::compile_props` /
  `Role::compile_props`；`Node` 仍以 `description` 字符串为兼容存储形态（不新增缓存字段），
  HTML 渲染热路径已迁移，原生 GPUI 渲染器尚未迁移消费。
- **修正（交互 JS 范围）**：`INTERACTIVE_JS`（`crates/trel-render-html/src/js.rs`）中的拖放仅用于
  Upload 的文件拖入区域（`dragover`/`drop` 切换 `is-dragover`），没有看板卡片/指针拖拽与排序状态机；
  `Array.sort` 只是脚本内部使用。另：Role 名是 `TabList` + `Tab`（没有 `Tabs`），`List` 不重复；
  现有 Role 还包括 `Table`/`Cell`/`ColumnHeader`/`Radio`/`Search`/`Slider`/`Popover`/`HoverCard` 等。
- **修正（已有外部事件入口）**：运行时已有 `Session::signal`、`HostEvent::Signal`、
  `Effect::Signal`（同命令链回灌，单条命令最多 64 跳）、RPC `signal` 与 CLI `trel signal`，
  `Session::signal_batch` / RPC `signal_batch`（1..=256 条批量单次提交），以及结构化宿主
  事件 `Session::act_drag`/`drag_drop`/`window_event`/`text_composition`/`host_event`（RPC
  `drag`/`window_event`/`text_composition`/`host_event`、CLI `trel drag`/`window-event`/
  `text-composition`，`CommandRecord::HostEvent` 非撤销日志，3.3）。异步 I/O 与后台任务按
  约定由宿主提供，运行时仍是同步确定性状态机，不引入内置异步队列。
- **修正（热路径已有部分优化）**：快照使用 `Arc<SemanticTree>` 共享、逐字段节点 diff、
  流式 hash/令牌估算与可配置轻量历史（`SessionConfig`；可禁用快照历史/日志/undo），信号
  回滚快照仅在发出 `Effect::Signal` 时采集，`App::view_shared` 可复用缓存树并在同一 `Arc`
  时跳过整树 diff；新增按稳定 id 的 `TreePatch`/`NodePatch` 补丁协议与可选
  `App::view_patch`（命中时只按路径应用补丁，`UpdateFields`/`UpdateState` 不克隆整树，空
  补丁直接复用原 `Arc`）及 `Session::tree_patch_since`/`last_patch` 懒查询（不写日志/检查点）。
  运行时新增 `App::state_hash()` 精确 hash 快路径、日志关闭时 `OnceLock` 懒计算
  `state_hash`（提交阶段不再调用 `App::state()`），`tree_diff` 改为单次前序遍历（不再逐节点
  克隆祖先路径）；`App::transitions_are_atomic()`（生成应用默认声明）允许非撤销、无 store
  的转移跳过完整 `App::snapshot()`，但可撤销转移（`undo_depth > 0`）、绑定 store 的持久化
  失败回滚与非原子应用仍保留完整快照；未返回补丁时使用整树 `view()`，生成代码未自动产出
  增量视图，通用增量树构建由应用自管缓存或手写 `view_patch` 接入（边界说明见对应条目）。
- **修正（字体现状）**：`trel-theme` 的 `font` token 只是 CSS 回退栈
  （`'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif` /
  mono 栈），仓库内没有任何 `.woff/.woff2/.ttf/.otf` 文件；GPUI 渲染器在 `text.rs` 追加
  `Microsoft YaHei` 等 CJK 回退，预览默认仍不加载外部字体。
- **修正（Windows 测试链路）**：CI 测试矩阵已包含 `windows-latest` 与 `macos-latest`；
  协议纯 dispatch 与分块 restore 逻辑有跨平台单测，Windows 回环 TCP 活会话/CLI e2e 测试也已
  存在；Windows 软件回退快照/交互 CI 作业已补齐，Windows 上真实 GPU 离屏帧抓取仍受 GPUI 0.3 无 `PlatformHeadlessRenderer` 限制（作为边界记录）；Linux/macOS 的真实 GPUI 无头 GPU 快照路径与本机/CI 验证边界见 6.1/6.4。
- **修正（真实 GPU 快照）**：`trel-render-gpui` 新增 feature `gpu-snapshot`（`gpu_snapshot` 模块、`examples/gpu_snapshots.rs`、`tests/gpu_snapshots.rs`、`tests/gpu_snapshots/`），Linux 经 `WgpuHeadlessRenderer` + `CosmicTextSystem`、macOS 经 `MetalHeadlessRenderer` 真实绘制 `TrelView` 并回读 `render_to_image`；初始 `tests/gpu_snapshots/` 只有 README、未伪造未生成的 golden，首次 `native-render-linux-gpu` CI 作业在 lavapipe 环境生成真实截图并上传 artifact，之后校验已提交 manifest；本地未执行 Linux/macOS 捕获，仅验证 Windows 与 Linux 目标 `cargo check`。
- **修正（已有测试基础）**：HTML 稳定快照与字节级测试已存在
  （`crates/trel-render-html/tests/html_stability.rs`、`interactive_js.rs`、`role_safety_matrix.rs`），
  示例应用有 `trel bless` 管理的语义快照；原生侧已有 mock-platform 布局/绘制与交互测试，
  现已补确定性 CPU 软件回退快照（paint-list 光栅化 → PNG + SHA-256 golden，见
  `trel-render-gpui::snapshot`）、Linux/macOS 真实 GPUI 无头 GPU 快照（`gpu-snapshot` feature，见 6.1/6.4）、主题/契约一致性测试与性能基准；Windows 真实 GPUI/GPU 离屏帧捕获仍受 GPUI 0.3 Windows 无 `PlatformHeadlessRenderer` 限制（软件回退快照与 mock-platform 交互测试覆盖回归）。

---

## 1. 原生渲染层（最大缺口，P0）

- [x] **新的渲染后端 crate**（如 `trel-render-gpui`）：已落地 `crates/trel-render-gpui`（GPUI 0.3.0 窗口入口 + 按 `Role` 分发；T0 32 个角色，T1 扩展到 49 个，本轮扩展到 63 个角色专用渲染 + 通用回退）
- [~] **窗口与多窗口管理**：已有 `open_window`/`run`、`WindowConfig`/`WindowManager`/`open_window_with_config`（标题、尺寸、最小尺寸、位置、可缩放/移动/聚焦/显示、激活、查询与关闭）与亮/暗色方案；`WindowManager::save_state(cx, path)` / `load_state(path)` 提供版本化 JSON 状态持久化（≤64 窗口/≤256 KiB/有限数值夹紧/重复标签清理/安全路径拒绝 `..`、目录、符号链接/同目录原子写入）与 `SavedWindowState::to_window_config`；新增 `WindowManager::install_close_autosave(cx, path)` 通过 GPUI `Window::on_window_should_close` 在受管窗口关闭前保存实时几何/标题（并对之后打开的窗口保留路径；`auto_save_path()`/`clear_close_autosave()`），不再阻止关闭。边界：GPUI 0.3 `WindowOptions` 没有置顶/无任务栏/失焦隐藏字段（`WindowConfig` 仅记录不生效），也没有 OS 级 z-order 管理（宿主/平台边界，不伪造）；显示器外位置仍需宿主 clamp，窗口外关闭或 resize 期间周期保存需宿主调用 `save_state`
- [x] **布局引擎映射**：已有 `row/stack/grid/wrap/padding/spacer/scroll` 等 token 解析与 GPUI flex 布局、文本测量由 GPUI 负责；本轮新增 `Positioned` 对齐与 `left/right/top/bottom`（或 `x/y`）像素/百分比偏移、`w/h/min-w/min-h/max-w/max-h` 像素/百分比约束（显式宽高避免 flex 收缩）、`Scroll` 溢出滚动/轻量滚动条占位（`no-scrollbar`/`hide-scrollbar` 可关）与 `Scrollbar` 专用轨道/拖拽；边界：不做完整 CSS 布局求解/复杂溢出边距折叠（宿主/GPUI 布局负责）
- [x] **主题落地到原生绘制**：`trel-theme` 的 color/font/radius/space/shadow/motion token 已桥接到 GPUI 值（含多层阴影、easing、亮/暗色），motion token 已接入入场/反馈/进度/Spinner/RefreshIndicator 动画并支持减少动态；可复用交互过渡图 `animation::interaction_graph`（`InteractionState`/`InteractionTarget`/`InteractionColors`/`InteractionGraph`/`InteractionKind`，disabled > pressed > hover > focus > normal 优先级、fast motion 颜色/透明度插值与减少动态短路）接入按钮/图标按钮/卡片/输入状态色；新增可取消/可重定向纯动画模型 `AnimationController`（eased/spring、从当前值 retarget、cancel 冻结、减少动态直跳）与可打断配色过渡 `InteractionTransition`（运行中重定向以当前显示色为起点），并新增 HiDPI `layout::hairline_px`/`snap_device_pixel` 发丝线/设备像素对齐辅助，`Separator` 按窗口 scale factor 绘制真实 1 物理像素细线。边界：`[css]` 自定义变量与 `[component.<key>]` 原生覆盖、远程/打包字体加载为 HTML/宿主侧边界（原生只消费 typed token 与平台/宿主注册字体）；全角色逐元素持久动效接线仍需增量补齐（见 1.9）
- [~] **文本渲染**：已接入 GPUI 文本系统与 CJK 回退（`Noto Sans SC`、Windows `Microsoft YaHei`），并支持输入框内文本选中/复制；本轮新增 `Text` 的 `truncate`/`ellipsis`/`ellipsis=N`/`max-chars=N` 字素簇感知省略与 `link`/`href`/`url` 强调色下划线视觉样式（不打开 URL）、`RichText` Markdown 链接下划线，以及字体资源策略说明（`text::font_resource_policy`；不打包/下载字体，宿主可向 GPUI 注册自有字体资源）。边界：字体文件由宿主向 GPUI 注册（不打包/下载字体），完整文本整形（换行/双向）由 GPUI 文本系统负责，多光标编辑不在当前范围
- [x] **图标与图片**：图标已改为内联 SVG 经 GPUI `svg()` 单色绘制（未知名称回退中性图形，无外部资产）；图片默认仍为 alt 占位，`allow_local_images(true)` 时通过 GPUI 图片缓存加载本地文件并在失败时回退，远程 URL/data URI 永不加载；边界：远程 URL/data URI 永不加载，资源打包与远程解码配置由宿主负责
- [x] **组件渲染器覆盖**：全部 94 个 Role 均有专用原生渲染器（`SUPPORTED_ROLES` 94/94，`fallback_roles()` 为空；`RenderKind::Fallback` 仅为未来未知角色保留）：原 63 个 + 本轮 31 个（`Scrollbar`/`Positioned`/`NumberInput`/`LoadingOverlay`/`ExpansionTile`/`Breadcrumb`/`TreeView`/`Stepper`/`Chip`/`Upload`/`ColorPicker`/`Rating`/`TagInput`/`MaskedInput`/`OtpInput`/`Timeline`/`Carousel`/`Calendar`/`Statistic`/`Chart`/`Heatmap`/`RefreshIndicator`/`AppBar`/`NavigationBar`/`NavigationRail`/`NavigationDrawer`/`Scaffold`/`Map`/`WebView`/`Video`/`Canvas`）。边界：`Map`/`WebView`/`Video`/`Canvas` 是安全占位/受限展示（WebView 仅显示显式 http(s) URL 且不加载；Video 按媒体 allowlist 展示但不播放；均不访问网络），不代表真实嵌入/地图/视频/画布后端
- [x] **把 HTML 预览里的 JS 交互逻辑用 Rust 重写**：已实现原生文本编辑/IME 路径/剪贴板/撤销重做、只读与禁用输入、确定性焦点遍历与模态焦点陷阱/恢复、菜单/列表/标签页键盘导航、Dialog/Drawer/BottomSheet/ConfirmDialog/CommandPalette/Toast/PopupMenu/ContextMenu/Popover/HoverCard/Tooltip/Tabs/Combobox/Form/FormField、锚点翻转/clamp、z-order、点击外部与 Escape 关闭、右键打开挂载的 ContextMenu、HoverCard 悬停延迟、Toast 可选自动消失计时、指针拖拽状态机（阈值/命中/高亮/结构化载荷）、Slider/Pagination/DatePicker 值回调和 Search 原生编辑；Checkbox/Radio/Switch/Combobox 本地预览与 value/action 上报（宿主树不变，树更新覆盖预览）、ExpansionTile/TreeView 本地折叠预览、HoverCard 离开宽限期（`leave-delay`/`RenderOptions::hover_card_leave_delay`，进入卡片保持可见）、Toast 悬停暂停自动消失、PopupMenu/ContextMenu 级联子菜单（最多 3 层，Escape 先关子菜单）、Upload 的 `accept` 过滤 + `pick_files_with_app` 文件选择 + 外部落入接线、RichText reasoning/tool_call/file_patch 本地折叠与共享 `trel_render_html::highlight` 代码/补丁高亮；本轮补齐菜单键盘 roving 进入级联子菜单（Right/Enter/Space 展开并聚焦首项、Left 关闭返回父项、Up/Down/Home/End 在当前子菜单内移动）与菜单前缀 typeahead（重复单字符循环匹配）、可选拖拽惯性（见 2.4/2.6）与 RichText 流式增量缓存（见 3.4）。边界：级联菜单最多 3 层（更深不渲染）；HTML 层的逐像素视觉/动效细节不追求一比一对等（原生为独立语义渲染器）
- [x] **动画系统**：CSS transition / `prefers-reduced-motion` 的原生等价物已部分接线：主题 `--motion-duration-*`/`--ease`/弹簧参数通过纯函数 `animation` 模块接入模态/浮层/Toast 入场、`NodeState.pressed` 反馈、Spinner/RefreshIndicator 与不确定/圆形 Progress 动画，GPUI `App::reduce_motion()` 与 `RenderOptions::reduced_motion` 生效；通用交互过渡图 `InteractionGraph`/`interaction_graph`（状态优先级解析、fast motion 颜色/透明度插值、减少动态跳转）接入按钮/图标按钮/卡片/输入状态色；本轮新增可取消/可重定向纯动画模型 `AnimationController`（eased/spring、`advance`/`retarget` 从当前值续接/`cancel` 冻结/减少动态直跳）与可打断配色过渡 `InteractionTransition`（运行中重定向以当前显示色为起点）。边界：逐元素持久动效覆盖代表元素，全角色逐属性过渡需按需接线（GPUI 0.3 AnimationExt 需逐元素接线）（GPUI 0.3 `AnimationExt`/`with_spring` 需逐元素接线，当前持久动画仍集中在入场/按压反馈/Spinner/Progress 等代表元素）

## 2. 文本输入与焦点（P0，最容易翻车）

- [x] **原生文本编辑内核**：已实现光标、选区（点击/Shift 点击/拖选/双击选词/三击选行）、Home/End、方向与按词移动、Backspace/Delete、Enter/换行、`max-length`、密码遮罩、剪贴板复制/剪切/粘贴、撤销/重做（`crates/trel-render-gpui/src/interaction.rs` + `stateful.rs`）；本轮改为按 UAX #29 扩展字素簇（`unicode-segmentation` 1.14，已在 Cargo.lock/缓存）移动/删除/词边界（组合变音符、ZWJ emoji、旗帜不拆分），并让 NumberInput/MaskedInput（掩码容量 maxlength）/OtpInput（`length`）/TagInput 走同一原生编辑路径；边界：换行/双向文本整形由 GPUI 文本系统负责，多光标编辑不在当前范围
- [~] **中文 IME**：已按 GPUI `EntityInputHandler` 实现 composition/preedit 标记区间与下划线绘制、UTF-16↔UTF-8 转换（含代理对）、提交/取消（`unmark_text`）、`bounds_for_range` 候选窗光标定位与 `accepts_text_input`（驱动 IME printable key 偏好）；mock 测试覆盖 handler 调用，边界：真实 Windows/输入法候选窗与快捷键冲突需在带输入法的桌面会话手工/端到端验证（mock 覆盖 handler 调用与 bounds）
- [x] **焦点系统**：已实现基于语义树的确定性焦点顺序、Tab/Shift-Tab、TabList roving tab stop、模态焦点陷阱与关闭/移除后焦点恢复、Escape/Enter/Space、菜单/列表/标签页方向键与 Home/End、焦点环绘制与主题 token（折叠的 ExpansionTile/ListItem 子树不参与 Tab）；本轮新增跨平台纯 `accessibility::build_tree` / `build_tree_with_bounds` AccessKit 投影（复用 `trel-platform-windows::accessibility`，94 角色/状态/动作/可选边界；Windows UIA 由宿主通过 `UiaBridge::new/update/update_focus/handle_wm_getobject` 接线，macOS/Linux 未桥接）与可选快捷键注册表 `shortcuts`（`Shortcut`/`ShortcutRegistry`/`TrelView::set_shortcuts`/`bind_shortcut`，在文本编辑/焦点处理前分发 `ShortcutEvent`）。边界：GPUI 0.3 无窗口级 AccessKit 焦点树挂载点，Windows UIA 由宿主通过 UiaBridge 接线，macOS/Linux 桥接后续
- [x] **指针与滚轮**：已有 hover/pressed 样式与按词语义 `pressed` 动效、指针光标（动作控件）、文本拖选、滚动容器 `overflow_*_scroll`、虚拟列表/表格滚轮处理（含程序化 `scroll_node_to`）以及右键 ContextMenu 打开；本轮新增可选自定义动能惯性滚动：纯模型 `virtual_scroll::KineticScroll`（速度脉冲/指数摩擦/最小速度沉降/边界吸收，确定性单测）与 `VirtualListState::scroll_by`/`tick_kinetic`，通过 `RenderOptions::kinetic_scroll(true)` 或节点 `kinetic-scroll` 开启（默认关闭保持原有直接夹紧滚轮行为与平台触控板惯性），启用时用 16ms 定时器推进直到沉降或触边；`scroll_node_to`/`set_offset` 会停止残余惯性。边界：真实触控板/滚轮硬件输入、平台动量曲线与跨进程通用 OS 拖拽不在 headless mock 测试范围内（拖拽桥见 2.7）
- [x] **浮层定位**：Dialog/Drawer/BottomSheet/ConfirmDialog/CommandPalette/Toast/PopupMenu/ContextMenu/Popover/HoverCard/Tooltip 已有原生渲染，锚点定位使用 GPUI `anchored`（翻转 + 窗口边距 clamp，`overlay::place_overlay` 纯函数单测）、点击外部/Escape 关闭、z-order 与模态遮罩；ContextMenu 右键在指针位置打开、HoverCard 悬停延迟计时与 Toast 可选自动消失计时；PopupMenu/ContextMenu 级联子菜单（悬停/点击展开、Escape 先关闭子菜单、最多 3 层）、HoverCard 离开宽限期（`leave-delay=N` / `hover_card_leave_delay`，默认 0 兼容立即隐藏，鼠标进入卡片保持可见）与 Toast 悬停暂停倒计时；本轮补齐菜单键盘完整子菜单展开/收起（Right/Enter/Space 展开并聚焦首项、Left/关闭返回父项、当前层 roving + 前缀 typeahead）。边界：复杂焦点触发的 HoverCard/Tooltip 仍限定挂载/相邻触发元素，级联超过 3 层不渲染
- [x] **虚拟滚动/列表窗口化**：原生 `List`/`Table` 已实现真正的窗口化渲染（`virtual_scroll::VirtualListModel`/`VirtualListState`、有界可见范围二分计算、只渲染可见行 + overscan、行高先估算后由 GPUI 布局探测回填、滚动锚定与 `stick-bottom` 粘底、滚轮偏移夹紧、`virtual`/`max-h`/`item-h`/`overscan`/`stick-bottom` 与 `RenderOptions::virtual_scroll` 配置；`Table` 另支持分页切片与斑马行）；本轮新增可选自定义动能惯性滚动 `KineticScroll`（`RenderOptions::kinetic_scroll(true)`/节点 `kinetic-scroll`，默认关闭；速度/摩擦/沉降/边界夹紧纯模型与确定性测试，定时器推进直到沉降）。边界：首帧使用估算高度、测量依赖 GPUI 异步布局探测后下一帧修正，无预测量通道；硬件触控板动量曲线不由渲染器模拟；HTML 层仍为 `content-visibility: auto` + 分页切片
- [~] **原生拖拽**：已实现单窗口指针拖拽状态机（`drag`：启动阈值、基于渲染边界的放置目标命中/高亮、`NodeState.dragging`/`drop_target` 与本地状态视觉、Card/ListItem/Row/Grid/List/ColumnHeader/Cell/Upload 目标、`on_drag_drop` 结构化 `DragDropEvent` 含源/目标 id/角色、父节点 id、兄弟索引与单字符串 payload；不改写语义树，由宿主重排/跨列移动）。本轮补齐 `DragDropEvent::to_payload()`/`to_payload_with_coordinates()`/`to_host_event(phase)`/`action_arg()` 到 `trel_core::DragPayload`/`HostEvent::Drag`/兼容 `Action::Drag` 参数的转换，`RenderOptions::on_host_event`（别名 `forward_drag_drop_to_host_event`）把完成拖放作为 `HostEvent::Drag { phase: Drop, .. }` 直接转发；新增可选多选拖拽 `selected_ids`（源节点选中时收集同父级已选且可拖拽兄弟，写入 `DragDropEvent` 与 `DragPayload::selected_ids`，旧单条拖拽 JSON 形状不变）。边界：跨窗口/OS 拖出与真实 OS 拖拽 e2e 为宿主/平台边界（Windows OLE 文件拖入见 2.8 的 opt-in 适配），`Action::Drag` 仍保持单字符串兼容
- [~] **原生剪贴板、文件对话框、外部文件拖入**（按需）：输入框已接入 GPUI 剪贴板（Ctrl/Cmd+A/C/X/V）；`files::pick_files` / `pick_files_with_app`（包装 `prompt_for_paths` 并回调携带 `App`）与 `RenderOptions::on_files_dropped`（经 GPUI `ExternalPaths` 接收外部文件路径，不自行 I/O）；Upload 节点的 "Choose files…" 选择接线与外部落入自动路由（按 `accept=...` 过滤、本地记录与 `TrelView::uploaded_files` 可查、仍调用 `on_files_dropped`）；本轮新增可选 Windows OLE 桥 `ole::OleFileDropTarget::register(hwnd)`（包装 `trel-platform-windows::FileDropTarget`，OLE 回调把落下路径推入线程安全 `OleDropQueue`，宿主 `drain_paths()` 后调用 `TrelView::handle_external_files` 复用相同过滤/回调）、跨平台纯转换辅助（`event_paths`/`dropped_paths`/`event_position`）与队列边界测试。边界：GPUI 0.3 `Window` 未直接暴露 HWND，宿主持有窗口句柄并推动 OLE 消息循环来注册/轮询，无真实桌面 OLE e2e（服务会话可返回结构化错误）；渲染器自身不做文件 I/O

## 3. `trel-core` 模型扩展（P1）

- [x] **布局与样式 typed props**：`trel-core` 新增 `CompiledProps`（`Node::compile_props()` / `Role::compile_props()` / `ComponentSchema::compile_props()`）及 `PropValue`、`CompiledProp`、`YearMonth` 与类型化视图（`Alignment`、`WrapAlignment`/`WrapProps`、`TooltipPlacement`、`GridProps`、`PaddingEdges`、`ScrollProps`、`TextInputProps`、`TableProps`、`ColumnHeaderProps`、`RowProps`、`SliderProps`、`NumberInputProps`），提供带默认值的 typed 访问器、`diagnostics()`/`validate()`/`compile_props_checked()`；对 94 个角色与 `parse_description` 的诊断/原始访问器一一对齐。`CompiledProps` 可 `Clone`/`PartialEq`/`serde` 往返但不写回 `Node`，`Node.description` 字符串、构造函数、JSON 与 HTML 输出保持兼容；`trel-render-html` 的布局/间距/网格/滚动/表格/输入热路径已改为编译一次并消费 typed 视图（其余 shared 字符串读取仍在）；本轮 `trel-render-gpui` 全部 props 读取已从 legacy `parse_props` 迁移到 `node.compile_props()`（`CompiledProps`），布局/虚拟滚动/覆盖层与核心组件消费 `grid_props`/`wrap_props`/`padding`/`scroll_props`/`table_props`/`column_header_props`/`text_input_props`/`slider_props` 等 typed 视图并保留兼容 raw 访问器，行为与快照输出不变
- [x] **交互状态补全**：`NodeState` 在原有 9 个持久字段外新增 `hovered`/`pressed`/`dragging`/`drop_target` 四个可选瞬态语义镜像（`#[serde(default, skip_serializing_if = "is_false")]`，默认 `false`，旧 JSON 兼容；`StateField` 扩充到 13 个并按角色 schema 声明，如 Row/ListItem/Card 支持 `dragging`/`drop_target`、Upload 支持 `drop_target`、Scrollbar/Slider 支持 `dragging`）。约定：宿主/测试/Agent 需要断言或驱动瞬态时显式写入语义树（参与 schema 校验与 JSON 序列化）；渲染器纯视觉 hover/press 反馈可保留为本地状态（CSS `:hover`/`:active`、GPUI hover 样式）不回写树；HTML 渲染器尚未消费这些字段，GPUI 渲染器已消费 `pressed`（按钮/图标按钮反馈动画）与 `dragging`/`drop_target`（拖拽/放置高亮，和本地拖拽状态合并）
- [x] **事件与 Action 扩展**：`Action` 仍是封闭 `Copy` 枚举（保持旧 9 个变体名、顺序与单字符串参数协议），已新增 `Hover`/`Resize`/`Scroll`/`Close`/`WindowEvent`/`ComposeText` 到 15 个变体，更新 `as_str`/`parse`/`ALL`/`needs_arg`、角色 schema action 列表、`trel catalog actions`/`trel explain input/missing-arg`/内嵌文档，并新增核心模型测试；核心只校验动作种类与参数存在，HTML 预览只为已实现交互输出 JS hook。结构化多字段拖拽以不改变 `Action` 的增量公开模型补齐：`trel-core` 新增 `DragPayload`（源/目标 id、父 id、索引、源/目标列、坐标、兼容字符串载荷）、`DragPhase`、`HostEvent::Drag`、`WindowEvent`/`HostEvent::Window`、`TextCompositionEvent`/`CompositionPhase`/`HostEvent::TextComposition` 与 `ComponentSchema::supports_structured_drag()`；旧 `HostEvent` JSON 与 `Action::Drag` 单字符串调用保持兼容。运行时新增 `Session::act_drag`/`drag_drop`/`window_event`/`text_composition`/`host_event`（校验源节点存在/启用/声明 `Drag`、目标/组合节点、有限坐标/几何/光标、窗口 kind；经 `App::on_event` 分发；非撤销 `CommandRecord::HostEvent` 日志并参与检查点校验），RPC 新增 `drag`/`window_event`/`text_composition`/`host_event`，CLI 新增 `trel drag`/`window-event`/`text-composition`，`trel catalog host_events`/docs `events` 提供文档；生成应用对未知宿主事件 no-op 并可编译。边界：未引入异步事件队列（运行时保持同步确定性，异步结果由宿主经信号/宿主事件注入；`HostEvent::TimerFired` 仍由 `wait()` 投递）
- [x] **富文本/聊天内容模型**：公开结构化 Markdown 模型（`trel_render_html::markdown`：标题 1–6、嵌套有序/无序列表、引用、围栏代码块 + 复制按钮、对齐表格、分隔线、强调/粗体/删除线/行内代码/安全链接，容错未闭合流式输入）已补齐 HTML/模型侧缺口：近似无依赖语法高亮（`trel_render_html::highlight`，rust/json/js/ts/python/bash/toml/html/css/diff，固定 light/dark 色板与 `trel-tok-*` class）、`MarkdownStream::feed` 块级增量流式游标与 `MarkdownDelta`/`diff`/`patch`/`stable_hash`、以及 `ChatBlock` 聊天块（`reasoning`/`tool_call`/`file_patch` 围栏扩展、可选 `status=running|done|error`/`open`/标签属性，HTML 用转义后的 `<details>` 折叠并按 diff 行渲染补丁）；原生 `RichText` 已复用该共享 Markdown 模型渲染，围栏代码块与补丁块已消费 `trel_render_html::highlight`（`syntax::shared_highlight_lines`/`render_shared_code_lines`）并共享 token 分类，聊天折叠块（reasoning/tool_call/file_patch）支持点击摘要本地展开/收起（`chat_fold_key`、`TrelView::chat_fold_open`）与默认 `open` 属性；`CodeViewer` 保留基础关键字/字符串/注释/数字与 diff 行样式；本轮新增 `rich::StreamingMarkdownCache` 并接入 `TrelView`/`render_markdown_blocks`：按节点缓存 `MarkdownStream`，宿主只追加 `RichText.value` 文本时只喂增量尾部且已定稿块不重解析，相同值 no-op，非追加修改才整段重解析，最终块/HTML 与一次性 `MarkdownDocument::parse` 一致，`TrelView::rich_cache_stats` 暴露 `full_parses`/`incremental_feeds`/`appended_bytes`/`last_delta`，确定性测试覆盖流式分块、聊天块/代码块与 delta 往返。边界：语义树仍以单个 `RichText` 节点 + 完整 `value` 字符串承载 Markdown，不引入每块独立子节点 Role/增量树补丁协议（宿主更新 `value` 由缓存做前缀增量）；流式首帧与一次性解析结构一致
- [x] **列表项的稳定 key 与增量更新契约**：`Node.id` 稳定 key、运行时 diff 与可选 `App::view_shared() -> Option<Arc<SemanticTree>>` 共享/缓存树契约（配合 `Session::tree_arc()` / `tree_at_arc()`，复用同一 `Arc` 可跳过整树 diff）已有；新增 `trel-core` 按稳定 id 的增量补丁协议（`TreePatch`/`NodePatch`/`NodeLocation`，支持 `Insert`/`Remove`/`Replace`/`UpdateFields`/`UpdateState`/`SetChildren`/`Reorder`/`Move`，`SemanticTree::diff_patch`/`apply_patch`/`apply_patch_to` 提供确定性 preorder 操作、路径+id 校验、原子失败与操作/负载/深度上限），以及运行时可选 `App::view_patch()`（`ViewPatch` 契约，补丁被拒绝时回退完整视图）与 `Session::tree_patch_since(rev)`/`last_patch()` 懒查询（基于现有快照，不改变 observe/检查点/undo 语义）。默认 `App::view()` 仍可整树重建，生成代码与 `examples/tasks` 尚未切换到 `view_patch`
- [~] **视图性能模型**：`Node` 默认 `view()` 仍整树重建（`label/value/description` 都是 `String`）；运行时已有 `Arc` 树快照、逐字段 diff、流式 hash/令牌估算、可选 `view_shared` 缓存复用、`SessionConfig` 轻量历史与 `signal_batch` 合并提交，并新增按路径寻址的增量补丁（单行更新补丁只含少量 `UpdateFields`/`UpdateState`，应用为 `O(补丁操作数 × 路径深度)` 且不克隆整树）、可选 `App::view_patch` 与 `Session::tree_patch_since`/`last_patch`；本轮补充：`tree_diff` 改为单次前序遍历（去掉逐节点祖先 `Vec` 克隆）、空 `view_patch` 直接复用上一 `Arc`（不克隆整树也不 diff）、`state_hash` 日志关闭时懒计算、`App::state_hash()` 精确快路径、`App::transitions_are_atomic()` 允许非撤销无 store 转移跳过 `snapshot()`（生成应用默认声明，`invoke/act/on_event` 失败不改状态且不在无快照转移发 `Effect::Signal`）；`runtime_host_event_tests`/`runtime_perf` 新增 200 行树调用计数测试（原子默认/轻量流式 snapshot=0、日志关闭提交 state=0 直到懒 hash，非原子仍逐次快照）。**边界**：默认 `App::view()`/`App::view_shared()` 仍整树构建且默认每步仍整树 diff；生成代码未自动产出 `view_patch`/`view_shared` 增量视图（README 已说明包装/手写 `NodePatch` 的接入方式，`examples/tasks` 默认生成字节保持不变除非未来加规格开关）；可撤销转移仍保存完整快照以支持 undo/redo；长会话几千条消息 + token 级流式更新所需的通用局部化构建器/通用增量视图由应用自管缓存树或手写 `view_patch` + 运行时共享 `Arc` 接入（生成应用仅跳过非撤销快照）

## 4. 运行时/异步集成（P1，若只用 Trel 当视图层可绕过）

- [x] **异步与外部事件入口**：`Effect` 仍只有 Notify/Timer/Signal，`HostEvent` 在 TimerFired/Signal 之外新增结构化 `Drag`/`Window`/`TextComposition` 事件入口（`Session::act_drag`/`window_event`/`text_composition`/`host_event`，RPC/CLI 同步支持），`App` 仍是同步纯状态机；除 `Session::signal` / RPC `signal` / `trel signal` 与 `Effect::Signal` 同步回灌外，运行契约已明确为「Trel 只管视图与同步交互，异步状态由宿主提供」：宿主持有异步 I/O/后台任务，通过 `Session::signal_batch`（及 `signal`）把外部结果注入确定性会话，不内置异步 effect 或后台任务队列
- [x] **流式 delta 的更新节流与批处理**：`Session::signal_batch(events)`（`SignalEvent`，1..=256 条/批，RPC `signal_batch`）按序交付宿主事件，整批只做一次 rev/`view()`/树 diff/快照/state hash 提交并记录单条 `CommandRecord::SignalBatch`；反馈信号整批合计上限 64 跳，失败原子回滚，单条 `signal` 语义不变。节流窗口与合批时机由宿主决定（确定性虚拟时钟下不引入自动定时节流）；token 级流式更新可通过该 API 把多条 delta 合并为单次提交
- [x] **撤销/检查点/日志开销**：已有 `Arc` 共享、逐字段 diff、`checkpoint --compact`（省略旧树快照）与有界历史（默认 undo/redo 64、日志 10,000、树快照 256）；新增 `SessionConfig` 可配置/禁用快照历史、日志与 undo/redo（`lightweight` 预设 + 默认兼容，检查点按配置校验/裁剪），`observe(None)` 改用每步缓存树 delta 不依赖历史快照，信号回滚快照仅在发出 `Effect::Signal` 时采集，`view_shared` 复用同一 `Arc` 时跳过整树 diff；新增 `App::view_patch` 可选增量视图（命中时按补丁构造新树，避免整树 `view()` 重建；空补丁复用原 `Arc`）与 `Session::tree_patch_since(rev)`/`last_patch()` 懒计算补丁（从现有快照派生，不写入日志/检查点，也不增加默认热路径开销）。本轮进一步：`state_hash` 使用 `OnceLock` 懒计算（日志关闭的提交不调用 `App::state()`；日志开启仍每步一次并缓存），`App::state_hash()` 可提供精确 hash 快路径（格式非法时回退 `state()` hash），`tree_diff` 去祖先克隆；`App::transitions_are_atomic()`（生成应用默认 `true`，手写默认 `false`）允许非撤销、无 store 的 `signal`/timer/宿主事件/只读或不可撤销 intent 跳过完整 `App::snapshot()`，失败分支依赖契约不改状态，RNG 仍恢复，可撤销转移（`undo_depth > 0`）与 store 绑定路径仍保存快照，非原子应用保持历史每步快照；信号批处理仍整批一次回滚快照。**边界**：可撤销转移仍按需全量 `App::snapshot()`（undo/redo 需要前态）；未提供补丁时使用整树 `view()`/diff；`Session::state()` 查询构造完整 JSON（提交路径不再为 hash 重复构造）；通用增量树构建/日志 hash 零物化由宿主/后续按需接入
- [x] **存储**：`app.store` 支持 `memory`（默认，生成输出与 `examples/tasks` 逐字节不变）与 `sqlite`（可选 `app.store_path`，默认 `.trel/store.sqlite3`；项目相对 `.sqlite3`/`.sqlite`/`.db` 路径，拒绝绝对路径/`..`/逃逸符号链接，`TREL-SPEC-0014`；`TREL_STORE_PATH` 宿主覆盖）。新增 `trel-store`（`Store` 按集合有序 JSON 行、`MemoryStore`、`StoreConfig`/`StoreError`、路径校验/解析）与 `trel-store-sqlite`（`rusqlite` 0.32.1 bundled SQLite、`SqliteStore`/`open_store`、事务整集合替换、集合存在性与 schema 版本校验、损坏文件/行报 `Corrupt`）。生成器仅为 sqlite 规格输出 `src/generated/store.rs`、`AppInit::store_config`、`App::load_from_store`/`save_to_store` 与防碰撞 `fresh_id`；`serve_session`/`trel run`、`Session::launch_with_store`、`TestApp::new_with_store` 启动时加载或写入 `app.init` 种子，并在每次提交的状态变更（invoke/act/signal/batch/undo/redo/checkpoint restore）后事务同步，保存失败回滚内存转移；`TestApp::new` 保持纯内存。`examples/tasks-sqlite` 与存储/运行时/生成器测试覆盖 CRUD、顺序、重启往返、undo/redo、损坏数据、原子失败与路径逃逸。**剩余边界**：生成器仍只支持单 `table` 屏 + 至多一个 `form` 对话框；仅记录行持久化（筛选/排序/选中/对话框/Toast 为瞬态）；每次变更整集合事务替换，不做行级增量、schema 迁移、加密或多写者协调（仅 SQLite `busy_timeout`）；启动时 `app.init` 仍执行（随后被已持久化行覆盖，RNG 按新会话 seed 重置，`fresh_id` 防碰撞）；未做 SQLite 原生 UI 编辑器/多集合查询。

## 5. Windows 与平台集成（P0 / P1，eros 是 Windows 优先）

- [x] **Windows 会话/CLI 支持**：Unix 保留私有 Unix domain socket，Windows 使用仅绑定 `127.0.0.1` 的回环 TCP（端点写入临时 discovery 文件），保留每会话 token、超时、1 MiB 行上限与分块 restore 限制；已新增 `transport_roundtrip.rs` 与 `session_e2e.rs` 真实会话/CLI 端到端测试
- [x] **托盘图标、托盘菜单**：`trel-platform-windows` 的 `TrayIcon`/`TrayMenu` 已实现 `Shell_NotifyIconW` 增删改、`NIF_INFO` 托盘气泡、`TrackPopupMenuEx` 原生右键菜单、回调消息解码（`handle_message`）与消息队列轮询（`poll_events`/`poll_event`/`drain_events`）；菜单元数据校验（非零、16 位、唯一 id）与事件解码有跨平台测试，Windows 隐藏窗口冒烟覆盖添加/更新/删除/事件（无 Explorer 会话接受结构化失败）
- [x] **全局快捷键**（快记入口，P0）：`Hotkey` 解析 `Ctrl+Shift+Space` 等规范（修饰键别名、F1–F24、Numpad、命名键、错误路径），`HotkeyManager` 使用 `RegisterHotKey`（带 `MOD_NOREPEAT`）/`UnregisterHotKey`，支持 `WM_HOTKEY` 回调解码与 `PeekMessageW` 轮询、结构化 Win32 错误与 Drop 自动注销；Windows 冒烟测试验证注册/重复注册失败/消息分发/注销
- [x] **单实例**（P1）：`SingleInstance` 使用 `Local\Trel.SingleInstance.<name>` 命名互斥量与隐藏顶层窗口，二次启动经 `WM_COPYDATA` 转发激活载荷（≤32 KiB、有界队列、`SendMessageTimeoutW` 2s），Drop 销毁窗口并释放互斥量；新增可选命名管道传输：`NamedPipeActivationServer`（`CreateNamedPipeW`/`ConnectNamedPipe` 重叠 I/O、`PIPE_REJECT_REMOTE_CLIENTS`、8 字节魔数+长度帧头、≤32 KiB 载荷、可配置超时与句柄复用）与 `send_named_pipe_activation`，`SingleInstance::acquire_with_pipe` 在后台线程监听同一边界队列，`forward_pipe_activation`/`forward_activation_auto` 优先走管道并回退 `WM_COPYDATA`；名称/载荷/帧校验与 Windows 互斥量/`WM_COPYDATA`/命名管道往返/超时/缺失服务端/RAII 重新获取测试已覆盖。边界：默认 `acquire` 仍保持兼容的窗口消息转发，主实例需运行消息循环；管道为本地 IPC，载荷仍视为不可信输入
- [x] **系统通知 / 闪烁 / 任务栏进度**（P1）：`TrayIcon::show_notification` 提供 `NIF_INFO` 托盘气泡回退（标题/正文/级别/静默时段），`show_toast`/`toast_xml` 通过 WinRT `Windows.UI.Notifications` 尽力展示 toast（显式 AppUserModelID、纯 XML 转义/AUMID 校验、不启动 PowerShell、不接线点击激活），`flash_window`/`stop_flash` 封装 `FlashWindowEx`，`TaskbarProgress` 通过 `ITaskbarList3` 设置状态与进度（COM 初始化/释放配对、Drop 清除进度）；Windows 冒烟测试覆盖闪烁、DPI 与任务栏 COM 生命周期
- [~] **Windows 细节**：已完成 `trel-platform-windows` 内的 DPI 感知/窗口与系统 DPI/缩放、`DwmSetWindowAttribute` 深色标题栏（旧版属性回退）与标题颜色、OLE 文件拖入目标（`FileDropTarget`：`RegisterDragDrop`/`RevokeDragDrop`、`IDropTarget`、`IDataObject::GetData` 读取 `CF_HDROP`、`Enter`/`Over`/`Leave`/`Drop` 回调、OLE 初始化配对，仅文件复制语义）、文件打开/保存对话框封装（`show_open_dialog`/`show_save_dialog`，`IFileOpenDialog`/`IFileSaveDialog`，多选/文件夹选择/过滤器/默认扩展名/取消与结构化错误）、IME 组合窗/候选窗定位（IMM32）、`ImmNotifyIME` 完成/取消、`ImmSetCompositionWindow`、组合串读取与纯 `WM_IME_*` 消息分类辅助、`HDROP` 路径读取辅助，以及纯语义树→AccessKit 映射（全部 94 角色、状态/动作/数值/实时区域/可选边界）与基于 `accesskit_windows` 的 UIA 桥接（`WM_GETOBJECT`、树/焦点更新、动作回调映射）；微软雅黑回退已在主题/GPUI 字体栈中存在。**边界**：WinRT toast 仅展示不实现点击激活/COM 激活器，完整 TSF 文本服务与候选窗渲染/组合编辑由宿主/平台负责，OLE 拖出源与虚拟文件不在范围，文件对话框/OLE/真实窗口截图与无障碍端到端需在桌面会话验证，打包字体文件由宿主提供
- [~] **多平台一致性**：macOS/Linux 后续（P2）；`trel-platform-windows` 现已在非 Windows 目标提供可编译且返回 `ErrorKind::Unsupported` 的 API 桩（解析/模型/文件名校验/帧编码/IME 消息分类/AccessKit 映射保持跨平台），新增文件对话框、OLE 拖入、命名管道、toast、IME 扩展 API 均有 `Unsupported` 桩测试，边界：当前跨平台一致性由可编译 `Unsupported` 桩、跨平台纯模型/测试与条件编译保证；macOS/Linux 原生平台实现属后续 P2

## 6. 测试、工具与工程化（P0/P1）

- [x] **原生渲染快照测试/PNG 黄金截图流水线**：已实现确定性的**软件回退快照**（非 GPU 帧捕获）（`trel-render-gpui` 的 `snapshot` 模块：整数几何 paint-list + 4x 子像素覆盖率 CPU 光栅化器 + crate 内固定 Huffman/LZ77 PNG 编码器 + crate 内 SHA-256；无新增依赖，1 逻辑像素 = 1 图像像素，固定 5x7 ASCII 点阵与 7x7 CJK 占位块、不依赖字体整形/平台字体度量），在 `crates/trel-render-gpui/tests/snapshots/` 维护 5 张 golden PNG（light/dark/自定义主题/表单状态/中文文本块）与 `manifest.txt`（尺寸/字节数/SHA-256），`tests/snapshots.rs` 校验字节、manifest 与确定性，`UPDATE_SNAPSHOTS=1` 或 `cargo run -p trel-render-gpui --example snapshots -- --update` 重新生成；CI 以 `UPDATE_SNAPSHOTS=0` 校验不回写。本轮新增**真实 GPUI 无头 GPU 快照路径**（feature `gpu-snapshot`：`gpu_snapshot` 模块 + `examples/gpu_snapshots.rs` + `tests/gpu_snapshots.rs` + `tests/gpu_snapshots/`）：Linux 经 `gpui_platform::current_headless_renderer()` 的 `WgpuHeadlessRenderer`（真实 `CosmicTextSystem` 字体/整形，不启用 GPUI X11/Wayland 后端）与 macOS 的 `MetalHeadlessRenderer`，在 `gpui::HeadlessAppContext` 中打开 `TrelView` 窗口、绘制并 `Window::render_to_image()` 回读真实 RGBA，再用 crate 内 PNG 编码与 SHA-256 输出；复用同一组 5 个 fixture、固定 1.0 缩放（1 逻辑像素 = 1 图像像素），支持 `--update`/`UPDATE_GPU_SNAPSHOTS=1` 与 `verify_gpu_goldens`，update 先两次独立渲染确认一致再写入。**边界**：`tests/snapshots/` 仍是 CPU 软件回退快照而非 GPUI 场景/GPU 帧捕获，仅覆盖代表性 Role 子集（布局/文本/按钮/输入/勾选开关/标签/进度/卡片/列表/浮层等），不覆盖阴影/渐变/SVG/虚拟滚动/动画，不做真实字体渲染与省略号/复杂换行；真实 GPU 路径仅 Linux/macOS 可用，Windows 上 GPUI 0.3.0 无 `PlatformHeadlessRenderer`（`gpu_snapshot::render_gpu_image` 返回明确错误，不伪造，Windows 继续用软件回退）；macOS Metal 路径需主线程（example/`harness = false` test 在主线程运行）且未在本地/CI 实测；实现侧没有 Linux/macOS GPU 运行环境，因此未提交任何伪造的 GPU PNG/hash，初始 `tests/gpu_snapshots/` 只有 README，首次 `native-render-linux-gpu` CI 作业会生成真实 Linux/lavapipe 截图（两次渲染一致性校验通过后写入）并上传 artifact 供审阅提交，之后 CI 按已提交字节/hash 校验；真实 GPU golden 与驱动/字体环境绑定，不跨 GPU 或 OS 移植
- [x] **原生交互测试驱动**：新增可复用 `tests/support/mod.rs`（`Driver`：激活窗口、帧绘制、按节点边界点击/拖拽/右键、滚轮、键盘、虚拟时钟推进、文本/焦点/拖拽/虚拟统计查询）与 `tests/interaction_driver.rs`，覆盖指针拖拽阈值/取消/结构化重排载荷与树不变、虚拟列表滚轮 Pixels/Lines/双向夹紧/无内置惯性（虚拟时钟推进不改变偏移）、键盘 Tab/Shift-Tab/roving 标签/Home/End/Space/Enter/模态焦点陷阱与 Escape 恢复、IME composition UTF-16 代理对替换/标记区间/候选窗 bounds/失焦取消/提交、右键 ContextMenu 本地打开/Escape/点击外部关闭与宿主展开菜单键盘导航/动作、Upload 节点外部文件 Entered/Pending/Submit/Exited 拖放与 `pick_files` 选择/取消回调；另有既有 mock-platform 测试覆盖 HoverCard/Toast 计时、滑块/分页值回调、虚拟滚动窗口化。边界：真实 OS 鼠标/触控板/IME 候选窗与真实 GPU 交互需硬件/桌面 e2e，当前由 mock-platform Driver 与 `TestApp` 语义驱动覆盖
- [x] **HTML 与原生一致性测试**：新增 `crates/trel-contract-tests` 集成测试，校验 94 个 `Role` 在 schema、`Role::ALL`、HTML `data-node` 渲染路径与 GPUI `RenderKind`/`SUPPORTED_ROLES`/fallback 分区之间一致；校验 `trel-theme` 全部 token 名称/值经 CSS 变量（light/dark）到 GPUI `ResolvedTheme` 全字段（颜色/字体/圆角/间距/阴影/动效）一致，覆盖内置与自定义主题覆盖
- [x] **CI 图形/渲染作业**（真实 GPU 无头 + 软件回退）：`windows-latest` 的 `native-render-windows` 作业在 `UPDATE_SNAPSHOTS=0` 下分步运行 mock-platform 布局/绘制与交互测试、新 `interaction_driver` 交互驱动、软件快照 golden 校验（5 张 PNG + SHA-256 manifest）、`trel-contract-tests` 与 `trel-bench --quick --only native` 冒烟（均不需要 GPU/真实窗口/显示器）；边界：真实 GPU/D3D11 离屏帧抓取在 GPUI 0.3 Windows 无 `PlatformHeadlessRenderer`，Windows 继续以 CPU 软件回退快照 golden 校验作为图形作业。新增 `native-render-linux-gpu` 作业（`ubuntu-latest`）：安装 `mesa-vulkan-drivers`（lavapipe 软件 Vulkan）、`libvulkan1`/`libegl1`/`libgl1-mesa-dri`、`libxkbcommon0`、`libfontconfig1` 与 `fonts-dejavu-core`/`fonts-noto-cjk`（必要时通过 `VK_ICD_FILENAMES`/`VK_DRIVER_FILES` 指向 lavapipe ICD，`LIBGL_ALWAYS_SOFTWARE=1`，不需要 Xvfb/显示服务器），以 `--features gpu-snapshot` 运行真实 GPUI 无头 GPU 快照：若已提交 `tests/gpu_snapshots/manifest.txt` 则 `tests/gpu_snapshots` 与示例校验已提交 PNG/SHA-256；否则先用 `-- --update`（内部两次渲染一致性校验）生成真实 Linux `WgpuHeadlessRenderer` 截图/manifest 并上传 `trel-gpu-snapshots-linux` artifact 供审阅提交，再运行示例校验；另运行 `--features gpu-snapshot --lib` 纯辅助测试。**验证边界**：该 CI 作业尚未在真实 GitHub Actions 上运行（本机仅完成 Windows 测试/编译与 Linux 目标 `cargo check`）；macOS `MetalHeadlessRenderer` 路径仅提供代码路径与主线程示例/测试，未配置 CI 作业；真实 GPU golden 取决于 lavapipe 与字体版本，不宣称跨 GPU/OS 一致；Windows `render_to_image`/D3D11 需要真实窗口平台与 D3D11 设备（`gpui_platform_windows` 的 `render_to_image` 绑定窗口 swap chain，非 `PlatformHeadlessRenderer`），且无 WARP/无头 CI 路径，故未伪造 Windows GPU 快照
- [x] **文档/示例/迁移说明**：已有 `crates/trel-render-gpui/README.md`（用法、94 角色支持矩阵、虚拟滚动/动画/交互过渡图/拖拽/多窗口状态持久化/无障碍与快捷键边界）与 `examples/hello.rs`；根目录 `NATIVE_RENDERER_GUIDE.md` 覆盖原生用法、主题桥接、角色矩阵引用、从 HTML 预览迁移步骤与当前边界，并在 README/TESTING 中链接
- [x] **性能基准**：新增 `crates/trel-bench`（仅 `std::time`，`cargo run -p trel-bench --release -- [--quick|--large|--only <name>]`）覆盖启动/GPUI 上下文创建、运行时转移与流式批次吞吐、大列表 diff/observe、HTML 渲染吞吐与 GPUI mock-platform 帧绘制；用法、口径与基线记录在 `BENCHMARKS.md`（原 `trel-runtime` ignored 规模测试保留）
- [x] **版本与发布**：新增 `VERSIONING.md`，明确 0.1.0 未发布/公共 alpha、workspace 统一版本、工作区 MSRV 1.85 与 `trel-render-gpui`（及依赖它的测试/基准）1.89+、git `rev`/`tag` 锁定、弃用/破坏性变更/发布检查清单；`trel-render-gpui` 已声明 `rust-version = "1.89"` 且 MSRV job 排除相关 crate（尚未首次打 tag/发布 crates.io）

## 建议的推进顺序

| 阶段 | 内容 | 验收 |
|---|---|---|
| T0 骨架 | `trel-render-gpui`：窗口 + 主题 + 基础文本 + 约 10 个核心 Role + 离屏截图测试 | 中文正常显示、样式与 HTML 预览基本一致 |
| T1 输入 | 文本编辑内核 + 中文 IME + 焦点/快捷键 + Tooltip/Dialog/Drawer/Toast/PopupMenu | 能打字、选中、复制、弹层 |
| T2 聊天 | RichText 流式 Markdown + 代码高亮 + 虚拟列表 + 折叠块 | 千条消息流式不卡 |
| T3 看板 | 拖拽状态机 + Tabs/Tag/Progress/Avatar/Card + 项目页 | 四列看板可拖拽排序 |
| T4 平台 | Windows 会话协议、托盘、全局快捷键、单实例、通知、UIA 无障碍 | eros 能作为第一个真实应用跑起来 |

粗估：单人全职做，T0–T3 是 **2~4 个月**量级（不含 T4 和无障碍打磨），而且是在 GPUI 已经解决窗口/GPU/文本整形/IME 底座的前提下；比在 GPUI 上直接写 eros 专用组件层（之前估 6~10 周）要重，但换来的是可复用、可测、HTML/原生同源的 UI 库。

## 明确不做

- 94 个 Role 的原生全量对等（先做支持矩阵，其余保留 HTML 预览或占位）
- `trel-runtime` 的完整确定性/检查点能力原样搬到 eros（异步流式应用不需要重放，能简化）
- Map / WebView / Video / Canvas 等占位角色
- 多用户、移动端