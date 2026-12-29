# Trel 原生渲染后端缺口清单

> 目标：记录从当前「语义树 → HTML/CSS 预览层」补齐到「语义树 → 原生像素与交互」所需的全部缺口，
> 以 GPUI 作为候选底座（复用窗口、GPU 绘制、文本整形、输入法底座），服务 eros 等桌面应用。
>
> 基线：v0.1.0（unreleased），按 HEAD `c6dbae6`（2026-12-29）核对。
> 用法：逐项勾选；完成条目时同步更新本文件、`README.md`「当前状态与边界」与
> `COMPONENT_ROADMAP.md`。本文件是后续里程碑清单，不改变 0.x HTML 预览层的既有边界。
>
> 为什么放在根目录：`.gitignore` 忽略了 `/docs/`，因此本清单放在仓库根目录；
> 如需移到 `docs/` 需先调整 `.gitignore`。

## 仓库现状核对（相对早期草稿的修正）

- **已确认（无原生层）**：当前唯一渲染后端是 `crates/trel-render-html`（`src/lib.rs` 自述
  “It is not the GPU renderer — there is no font shaping or layout solver here”）；`Cargo.lock`
  中没有 `gpui`/`winit`/`wgpu`/`accesskit`/`cosmic-text` 等窗口、GPU、文本或无障碍依赖。
- **已确认（模型基线）**：`Role` 共 94 个（`crates/trel-core/src/semantic.rs` 的 `Role::ALL`）；
  `NodeState` 9 个字段、`Action` 9 个封闭变体、`Effect` 3 个变体与草稿一致。
- **修正（props schema 已存在）**：`trel-core` 已有 `ComponentSchema` 校验层
  （`crates/trel-core/src/props.rs`：flag / `key=value` 解析、`ValueConstraint`、`parse_props`、
  `validate_props`、可序列化 schema、`strict_props` 渲染与 `trel catalog schema:<role>`）。
  缺的是结构化/编译后的 typed props，而不是完全没有 schema。
- **修正（交互 JS 范围）**：`INTERACTIVE_JS`（`crates/trel-render-html/src/js.rs`）中的拖放仅用于
  Upload 的文件拖入区域（`dragover`/`drop` 切换 `is-dragover`），没有看板卡片/指针拖拽与排序状态机；
  `Array.sort` 只是脚本内部使用。另：Role 名是 `TabList` + `Tab`（没有 `Tabs`），`List` 不重复；
  现有 Role 还包括 `Table`/`Cell`/`ColumnHeader`/`Radio`/`Search`/`Slider`/`Popover`/`HoverCard` 等。
- **修正（已有外部事件入口）**：运行时已有 `Session::signal`、`HostEvent::Signal`、
  `Effect::Signal`（同命令链回灌，单条命令最多 64 跳）、RPC `signal` 与 CLI `trel signal`。
  缺的是异步 effect、后台任务与外部事件队列，不是完全没有外部事件入口。
- **修正（热路径已有部分优化）**：快照使用 `Arc<SemanticTree>` 共享、逐字段节点 diff、
  流式 hash/令牌估算，信号回滚快照仅在发出 `Effect::Signal` 时采集；但每次 transition 仍全量
  调用 `App::snapshot/view/state`，且没有轻量模式开关。
- **修正（字体现状）**：`trel-theme` 的 `font` token 只是 CSS 回退栈
  （`'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif` /
  mono 栈），仓库内没有任何 `.woff/.woff2/.ttf/.otf` 文件，回退栈也不含微软雅黑；
  预览默认不加载外部字体。
- **修正（Windows 测试链路）**：CI 测试矩阵已包含 `windows-latest` 与 `macos-latest`；
  协议纯 dispatch 与分块 restore 逻辑有跨平台单测。缺的是 Windows 活会话/命名管道测试与
  图形渲染作业。
- **修正（已有测试基础）**：HTML 稳定快照与字节级测试已存在
  （`crates/trel-render-html/tests/html_stability.rs`、`interactive_js.rs`、`role_safety_matrix.rs`），
  示例应用有 `trel bless` 管理的语义快照。缺的是原生侧离屏/PNG/交互/一致性测试与性能基准。

---

## 1. 原生渲染层（最大缺口，P0）

- [ ] **新的渲染后端 crate**（如 `trel-render-gpui`）：目前只有 `trel-render-html`；需要定义渲染后端抽象，按 `Role` 分发到原生元素
- [ ] **窗口与多窗口管理**：主窗口、快记小窗（置顶/无任务栏/失焦隐藏）、尺寸与最小尺寸、标题、窗口状态持久化、多窗口事件路由
- [ ] **布局引擎映射**：把 `Stack/Row/List/Grid/Wrap/Padding/Spacer/Positioned/Scroll` 等翻译成原生 flex/grid 布局；文本测量、最小/最大尺寸、百分比、溢出裁剪、滚动条占位
- [ ] **主题落地到原生绘制**：`trel-theme` 的 token → 背景/边框/圆角/阴影/间距/字号/字重/动画；hover / pressed / focus-visible / disabled / selected 状态；HiDPI 下 1px 发丝线、裁剪与圆角
- [ ] **文本渲染**：Geist / Geist Mono / Noto Sans SC / 微软雅黑字体加载与回退链、CJK 断行、字重、省略号、链接样式、文本选中与复制
- [ ] **图标与图片**：现有内联 SVG 图标集（`crates/trel-render-html/src/icons.rs`）要能在原生端矢量绘制；图片解码与缓存（本地文件/内存缓存）
- [ ] **组件渲染器覆盖**：94 个 Role 不必一次全做，但要定义“原生核心层”。eros 需要的大约：
      `Window/Screen/Toolbar/Row/List/ListItem/Stack/Grid/Wrap/Padding/Spacer/Scroll/Separator/Text/Heading/Status/Button/IconButton/TextInput/Textarea/Combobox/Checkbox/Switch/Tag/Avatar/Progress/Spinner/Skeleton/Tooltip/Card/Badge/Icon/Image/Banner/Empty/Dialog/Drawer/Toast/TabList/Tab/TabPanel/RichText/CodeViewer/Form/FormField/PopupMenu/ContextMenu`
- [ ] **把 HTML 预览里的 JS 交互逻辑用 Rust 重写**：现在点击、输入、焦点陷阱、模态 inert、Toast 队列、键盘导航都在 `INTERACTIVE_JS` 里，原生端全都要有对应状态机（当前 JS 拖放仅覆盖 Upload 文件拖入）
- [ ] **动画系统**：CSS transition / `prefers-reduced-motion` 换成原生帧调度、缓动、可打断动画、减少动画设置

## 2. 文本输入与焦点（P0，最容易翻车）

- [ ] **原生文本编辑内核**：光标、选区、鼠标拖选、双击选词、三击、Home/End、按词移动、复制/剪切/粘贴、撤销/重做（当前 HTML 层由原生 `<input>/<textarea>` 与浏览器提供）
- [ ] **中文 IME**：composition/preedit 显示、候选窗定位、提交/取消、与快捷键的冲突处理——这是 eros 聊天和快记的核心
- [ ] **焦点系统**：焦点树、Tab 顺序、roving tabindex（HTML 层在路线图中也标注为后续增强）、焦点陷阱、关闭后恢复焦点、快捷键分发、焦点环绘制
- [ ] **指针与滚轮**：hover/按下状态跟踪、右键菜单、滚轮/触控板滚动、惯性滚动、光标样式
- [ ] **浮层定位**：Popover/Tooltip/ContextMenu/PopupMenu 的锚点定位、视口边界翻转、点击外部关闭、层级（z-order）与模态遮罩
- [ ] **虚拟滚动/列表窗口化**：现在 HTML 层是 CSS `content-visibility: auto` + 分页切片（Table 分页）；聊天记录这种变高列表必须做真正的窗口化，并处理滚动锚定
- [ ] **原生拖拽**：看板卡片拖拽需要指针拖拽状态机、放置目标高亮、排序/跨列重排。`Action::Drag` 目前只有一个字符串参数（`crates/trel-core/src/action.rs`），语义太薄
- [ ] **原生剪贴板、文件对话框、外部文件拖入**（按需）

## 3. `trel-core` 模型扩展（P1）

- [ ] **布局与样式 typed props**：已有 `ComponentSchema` 校验与描述 token 语法，但值仍存在 `description: Option<String>` 字符串 DSL 中、渲染时解析；原生布局和样式需要强类型字段（或编译后的 `Props` 结构），否则渲染层要反复解析字符串、表达能力也受限
- [ ] **交互状态补全**：`NodeState` 只有 `enabled/focused/selected/checked/expanded/required/read_only/busy/invalid`，缺 hover、pressed、dragging、drop-target 等瞬态（可放在渲染层，但需要约定哪些进树、哪些只做局部状态）
- [ ] **事件与 Action 扩展**：`Action` 是封闭的 9 个变体（Click/SetText/SetValue/Select/Press/Focus/ScrollIntoView/Key/Drag），缺 hover、resize、scroll、close、window event、文本组合事件、多参数拖拽载荷等
- [ ] **富文本/聊天内容模型**：`RichText` 目前只有基础 Markdown → 转义 HTML（`markdown.rs` 仅支持 `#/##/###`、`- ` 列表、`> ` 引用、行内 code、`**粗体**`、链接；无有序列表/表格/围栏代码块）；原生需要结构化块（标题、列表、表格、代码块、引用、链接）、流式增量解析、代码高亮、代码块复制按钮，以及聊天里的「推理折叠 / 工具调用折叠 / 文件补丁」这类块；可能还要新的 Role 或子节点协议
- [ ] **列表项的稳定 key 与增量更新契约**：`Node.id` 与运行时 diff 已有，但 `App::view()` 每次返回完整 `SemanticTree`；流式更新时如何按 node id 精准更新局部 entity，而不是每次整棵树重建
- [ ] **视图性能模型**：`Node` 每次 `view()` 都会整树重建（`label/value/description` 都是 `String`）；长会话几千条消息 + token 级流式更新时，需要局部化构建、`Arc` 共享、diff 或增量视图（运行时已有 `Arc` 树快照与逐字段 diff，但视图构建本身仍全量）

## 4. 运行时/异步集成（P1，若只用 Trel 当视图层可绕过）

- [ ] **异步与外部事件入口**：`Effect` 只有 Notify/Timer/Signal（`HostEvent` 只有 TimerFired/Signal），`App` 是同步纯状态机；已有 `Session::signal` / RPC `signal` / `trel signal` 与 `Effect::Signal` 同步回灌，但 eros 需要接入 OpenCode SSE 流式事件、SQLite 持久化和后台任务，需要真正的异步 effect / 外部事件队列，或明确约定「Trel 只管视图和同步交互，异步状态由宿主提供」
- [ ] **流式 delta 的更新节流与批处理**：token 级事件不能每条都跑一次完整状态转移 + 快照 + 日志
- [ ] **撤销/检查点/日志开销**：每个交互都建树快照并写日志；已有 `Arc` 共享、逐字段 diff 与 `checkpoint --compact`（省略旧树快照），但热路径仍全量 `snapshot/view/state`，对聊天界面成本可能过高，需要可配置的轻量模式
- [ ] **存储**：`app.store` 只有 memory，没有 SQLite；生成器只支持单 table 屏 + 单 form 对话框，eros 不会用生成器，但作为通用库这部分仍是缺口（可低优先级）

## 5. Windows 与平台集成（P0 / P1，eros 是 Windows 优先）

- [ ] **Windows 会话/CLI 支持**：`trel-proto` 只有 Unix domain socket（`cfg(unix)`），`run/invoke/preview --serve` 在 Windows 上直接报错；需要命名管道或本地 TCP，以及 Windows 上的活会话/协议端到端测试链路（现有跨平台单测与 `windows-latest` CI 测试矩阵已覆盖纯逻辑）
- [ ] **托盘图标、托盘菜单**（P0/P1）
- [ ] **全局快捷键**（快记入口，P0）
- [ ] **单实例**（P1）
- [ ] **系统通知 / 闪烁 / 任务栏进度**（P1）
- [ ] **Windows 细节**：微软雅黑回退（当前字体 token 栈未包含且无字体文件）、IME 候选窗位置、DPI 感知与缩放、OLE 拖放、深色标题栏、UI Automation/无障碍桥接（AccessKit 等）；当前 HTML 靠 ARIA 和浏览器拿到的无障碍能力，原生端需另接（P1/P2）
- [ ] **多平台一致性**：macOS/Linux 后续（P2）

## 6. 测试、工具与工程化（P0/P1）

- [ ] **原生渲染快照测试/PNG 黄金截图流水线**：现有测试断言 HTML 字符串与语义树；需要无头（或离屏）原生渲染 + 截图比对
- [ ] **原生交互测试驱动**：模拟鼠标/键盘/IME/拖拽事件驱动真实渲染器（现有 `TestApp` 只驱动 `Session`，不经过渲染器）
- [ ] **HTML 与原生一致性测试**：组件 token/schema 一致，主题变量在两端解析一致（现在 HTML 是视觉参考，原生是另一个实现，容易漂移）
- [ ] **Windows CI 的图形/渲染作业**（GPU 或软件回退）
- [ ] **文档/示例/迁移说明**：`trel-render-gpui` 的用法和 Role 支持矩阵
- [ ] **性能基准**：启动时间、帧时间、长会话流式、大列表（目前仓库无 `benches/`）
- [ ] **版本与发布**：目前 0.1.0 未发布到 crates.io、无稳定 API；原生后端需要版本锁定与兼容策略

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
