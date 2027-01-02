# Trel wgpu 原生渲染器 94 Role Parity 计划

> 文档状态：v1.1 · 2027-01-01
> 目标：让 `crates/trel-render-wgpu` 对 `Role::ALL` 的 **94 个 Role** 全部达到 HTML 预览的对等实现（parity），或对明确列出的嵌入类 Role 提供安全且有清晰边界的占位实现。
> 前置基础（开工前基线）：已完成 M0–M3 核心切片、字体/图标/角色专用视觉/动效、真实 GPU golden、同树 HTML/wgpu 2x 对比、首轮 review 修复；当时约 20–25 个 Role 有专用实现，其余大多为通用盒模型/文本 fallback。

> **实施状态（2027-01-01 收口）**：94/94 Role 已完成**核心闭环**（不是宣称逐像素/全部行为的完全对等）：`role_matrix.rs` 49 Core / 12 Overlay / 13 Form / 16 Data / 4 Placeholder；90 个专用实现 + 4 个显式安全占位。已完成 Overlay 引擎（统一 z/后代继承/嵌套/模态输入作用域）、固定行高窗口化虚拟布局、编辑 caret/选区/IME 下划线 overlay、剪贴板、Markdown/代码/图表/热力图/日历/图片/Path/Canvas 内容、跨帧纹理缓存、Scrollbar 拖拽/轨道点击、Calendar/TreeView/Carousel/Picker 键盘交互、Upload `InputEvent::FileDropped` 动作路由（winit `DroppedFile` 已映射）、CodeViewer/RichText 内部滚动、94 Role 严格样例校验/逐角色结构标记/状态场景/交互效果断言/HTML 契约，以及 12 张角色状态矩阵 sheet（24 张 light/dark golden）。仍保留明确边界：pickers/Combobox 不在 renderer 内合成宿主弹层内容（只通过声明 actions 交互，弹层树由宿主提供）、固定行高虚拟化（无动态行高缓存）、hover tooltip 延迟计时与宿主循环驱动、Canvas 宿主绘制回调未接入、Upload 无系统/网络传输（仅 FileDropped 语义事件；winit OS DroppedFile 已映射，桌面拖放端到端 QA 待补）、真实屏幕阅读器与 IME 候选窗人工 QA、Linux/Windows 平台 golden 尚未生成/提交（CI 以真实 GPU ink 校验并对比已有平台 golden）、完整 HTML computed-box 矩阵未覆盖；不宣称完整视觉/行为逐像素对等。


---

## 1. 什么叫“94 Role parity”

对每个 Role 同时满足：

1. **语义/样式输入**：通过 `validate_tree_props` 与主题样式校验；`CompiledStyle` 的 variant/size/state/style 正确生效。
2. **视觉实现**：有明确的布局与专用绘制（或明确安全占位），不是只有“通用盒子 + 文字”。
3. **状态覆盖**：default / hover / pressed / focus / disabled / selected / checked / invalid / busy / expanded 等该 Role 适用的状态在浅色/深色下正确。
4. **交互行为**：该 Role 在 HTML 预览具备的点击、选中、编辑、展开、滚动、键盘导航、弹层、拖拽等行为在 wgpu 后端可用（或明确记录差异）。
5. **无障碍**：AccessKit 角色、状态、动作、焦点、bounds 与交互一致；动作能回传语义 `ActionEvent`。
6. **测试闭环**：每个 Role 至少有布局/场景测试 + 至少一张状态矩阵 golden（或明确占位测试）；HTML/wgpu 同树对比、契约测试、交互测试覆盖。
7. **性能预算**：正常交互 60fps、空闲不重绘、虚拟列表只布局/绘制可见窗口、无每帧无界分配。
8. **跨平台**：macOS 本地验证，Linux/Windows CI 至少编译 + 真实 GPU/软件适配器渲染验证；平台 golden 按平台维护。

明确不要求：

- 与 HTML/浏览器逐像素完全一致（字体/栅格允许平台差异）；
- 在 wgpu 里复制浏览器 CSS 级联或引入 WebView。

---

## 2. 当前基线（开工前）

### 已完成

- `trel-render-wgpu`：布局（Taffy）、文本（cosmic-text + Geist/Geist Mono）、场景、wgpu 绘制、输入/IME/滚动、AccessKit、winit 平台壳。
- 真实 GPU 离屏 PNG + 6 张 macOS golden；`examples/compare` 同树 2x HTML/wgpu 对比；`tests/html_contract.rs`。
- 角色专用视觉已覆盖约 20–25 个（见 Wave 0/4 列表）。
- 验证：`sh scripts/check.sh` 通过；123 lib tests + 3 HTML contract + 5 integration + 1 golden。

### 全局未完成的基础能力（Wave 0 必须先补齐）

- Overlay 引擎（独立 overlay 层、scrim、anchoring/避让、focus trap、Escape/outside 关闭、返回焦点）。
- 真正的窗口化虚拟布局（List/Table 只布局可见项 + 高度缓存；目前是 cull paint）。
- 文本编辑 overlay（caret 闪烁、选区高亮、IME 组合下划线）、系统剪贴板、拖放文件。
- 图片/SVG 内容管线（Image 节点加载/裁剪/fit）、自定义路径/图表绘制原语、Canvas 入口。
- RichText/Markdown 与 CodeViewer 语法/ diff 渲染基础。
- 纹理/glyph/图标 atlas 缓存与完整性能基准矩阵。
- 94 Role 自动化矩阵与 golden/契约/CI 生成器；Linux/Windows wgpu CI 作业与平台 golden。
- 真实设备 a11y（VoiceOver/Narrator/Orca）、IME/候选窗人工验证清单。

### 当前状态（2027-01-01 收口，替代开工前缺口清单）

- 上述基础能力已实现：Overlay 引擎、固定行高窗口化虚拟布局（List/Table/TreeView）、编辑 overlay/剪贴板/IME、图片/Path/Chart/Markdown/CodeViewer 内容管线、跨帧纹理缓存（文本/图片/Path，512 项 / 64 MiB LRU）、`role_matrix` 94 Role 清单与逐角色结构/状态/交互断言、12 张角色状态矩阵 sheet 与 24 张 macOS 真实 GPU golden、HTML 契约测试。
- 交互已覆盖：Scrollbar 拖拽/轨道点击（InputState 映射到祖先滚动偏移）、Calendar 方向键/PageUp/PageDown/Home/End 日期变更 action、TreeView 上下移动/左右展开折叠/Enter 激活、Carousel 方向键/Home/End 分页、DatePicker/TimePicker/ColorPicker 聚焦与声明 action 激活、Upload 点击/聚焦与 `InputEvent::FileDropped` 发出声明 `Drag`/`Click`（带路径）、Pagination/Breadcrumb/Stepper 子行声明 action 激活、CodeViewer/RichText 溢出内部滚动。
- 诚实保留的边界（不宣称完整视觉/行为/像素对等）：
  1. DatePicker/TimePicker/ColorPicker/Combobox/MultiSelect 不在 renderer 内合成日历/时间/色板/listbox 弹层内容；宿主树提供弹层，键盘激活/选项导航只发出声明的语义 action。
  2. 虚拟化仅固定行高窗口化（List/Table/TreeView），无动态行高缓存；大列表 10k/100k 完整基准矩阵未录。
  3. HoverCard/tooltip 无内置 hover 延迟计时，ContextMenu 无右键合成/指针锚定；这些由宿主循环驱动。
  4. Canvas 宿主绘制回调未从 `SceneBuilder` 调用（仅确定性占位网格/path 与 `content::path_command` / `Path` 原语）。
  5. Upload 无系统/网络上传传输；winit OS 文件拖放事件接线仍待桌面 QA，`FileDropped` 只走 InputState 语义 action。
  6. 真实设备屏幕阅读器（VoiceOver/Narrator/Orca）与各 OS IME 候选窗需人工 QA。
  7. Linux/Windows 平台 golden 未生成提交；CI `native-render-wgpu` 在 Ubuntu lavapipe/macOS Metal/Windows 以 `TREL_REQUIRE_GPU=1` 验证真实 GPU ink，并只对比已有平台 golden（macOS golden 已提交且必需）。
  8. 完整 HTML computed-box 矩阵未覆盖；仅核心几何契约 + 94 Role HTML 渲染/无 diagnostics 回退 + 同树 2x 对比导出，不宣称逐像素一致。

---

## 3. Role 分组与波次（全部 94 个）

> 分组严格覆盖 `Role::ALL` 94 项，无重复、无遗漏。`Row` 用于普通布局与表格行两种语义，Wave 0 已有布局实现，Wave 3 补表格行语义。

### Wave 0：核心基线与已有专用实现（49 个，含 Row）

目标：作为后续 Role 的基础与样式/布局范式，逐项补齐所有变体/状态/golden/无障碍/HTML 对比，不把“能画”当完成。

布局/壳/文本/基础控件（48）：

`Window`, `Screen`, `Scaffold`, `Stack`, `Positioned`, `Grid`, `Wrap`, `Padding`, `Spacer`, `Scroll`, `Separator`, `Heading`, `Text`, `Status`, `Button`, `IconButton`, `Icon`, `TextInput`, `Textarea`, `Search`, `NumberInput`, `Checkbox`, `Radio`, `Switch`, `Slider`, `Progress`, `Spinner`, `RefreshIndicator`, `Skeleton`, `Card`, `List`, `ListItem`, `TabList`, `Tab`, `TabPanel`, `Badge`, `Tag`, `Chip`, `Avatar`, `Toolbar`, `AppBar`, `NavigationBar`, `NavigationRail`, `NavigationDrawer`, `Banner`, `Empty`, `ExpansionTile`, `Combobox`

Wave 0 重点补丁：

- `ExpansionTile`：折叠/展开行为、箭头图标、键盘 Enter/Space、展开高度过渡。
- `Combobox`：点击打开 listbox overlay、搜索过滤、键盘上下/Enter/Escape、选中项回填。
- `List`/`Scroll`：真正窗口化虚拟布局、sticky/scrollbar 交互、PageUp/Down 键盘滚动。
- `TextInput`/`Textarea`/`Search`/`NumberInput`：caret/选区/IME 下划线 overlay、剪贴板、双击选词、拖选、滚动到光标。
- `Button`/`IconButton`/`Tab`/`Checkbox`/`Radio`/`Switch`/`Slider`：完整 variants/sizes/状态矩阵；键盘 Space/Enter/方向键；焦点环动画。
- `TabList`/`Tab`：左右方向键切换、选中指示器过渡、variants（default/pills/line/underline/ghost）。
- `Toolbar`/`AppBar`/`Navigation*`：响应式压缩、滚动/溢出、选中态、折叠语义。
- `Skeleton`/`Progress`/`Spinner`/`RefreshIndicator`：动画相位、indeterminate、circular 进度环。
- `Icon`：图标名全集、缺失回退策略、颜色/尺寸/旋转。
- `Card`/`Banner`/`Empty`：header/footer/actions 区域布局与 HTML 对齐。
- `Text`/`Heading`/`Status`：多行截断、CJK、bidi、markdown 基础、长文本溢出。
- 全部 48 个 Role：逐项测试 + 状态矩阵 golden + HTML 同树对比 + a11y 映射验证。

### Wave 1：Overlay 与导航/反馈（12 个）

`Tooltip`, `Dialog`, `ConfirmDialog`, `Drawer`, `BottomSheet`, `Toast`, `Popover`, `HoverCard`, `PopupMenu`, `ContextMenu`, `CommandPalette`, `LoadingOverlay`

依赖：Wave 0 Overlay 引擎（独立 overlay root、placement/flip、scrim、focus trap、Escape/outside、返回焦点、动画）。

交付：

- `Tooltip`：hover/focus 延迟出现、placement、箭头、超时消失；不参与内联布局。
- `Dialog`/`ConfirmDialog`：scrim、居中/最大宽、标题/正文/footer 区域、模态焦点陷阱、Escape/点击遮罩关闭、初始焦点恢复；`ConfirmDialog` 危险操作强调。
- `Drawer`：左右侧滑入、宽度限制、scrim、可滚动内容；`BottomSheet`：底部滑入、拖拽把手（可选）、最大高度。
- `Toast`：堆叠队列、定时消失、手动关闭、动作按钮、`aria-live`；进入/退出动画。
- `Popover`/`HoverCard`：锚定到触发节点、翻转/夹取视口、点击外部/Escape 关闭；HoverCard hover 延迟。
- `PopupMenu`/`ContextMenu`：菜单项/分组/快捷键/禁用态/子菜单；键盘导航、右键定位、滚动。
- `CommandPalette`：输入过滤、结果列表、选中导航、分组、空状态、键盘触发。
- `LoadingOverlay`：遮罩 + spinner + 阻止输入；`aria-busy`。

验收：每个 Role 有 overlay 打开/关闭/焦点/键盘/越界/嵌套测试与 golden；真实 a11y 动作（Click/Dismiss/Focus）可回传。

### Wave 2：表单与选择器（13 个）

`Form`, `FormField`, `MultiSelect`, `DatePicker`, `TimePicker`, `ColorPicker`, `TagInput`, `MaskedInput`, `OtpInput`, `Rating`, `SegmentedButton`, `Calendar`, `Upload`

依赖：Overlay 引擎（picker 弹层）、编辑 overlay、图片/拖放管线（Upload）。

交付：

- `Form`/`FormField`：label / description / error / required 标记、字段间距、验证态、布局对齐；与 HTML `.field` 一致，避免 fixture 重复 label。
- `MultiSelect`：多选列表、chips 展示、搜索、全选/清除、键盘导航、弹层定位。
- `DatePicker`/`TimePicker`：输入 + 日历/时间弹层、手动输入解析、范围/清空、禁用日期、时区/格式化约定。
- `Calendar`：月视图网格、周标题、前后月导航、今天/选中/禁用/范围；键盘方向键/PageUp/PageDown/Home/End。
- `ColorPicker`：色板、hex 输入、透明度、最近颜色、弹层。
- `TagInput`：输入 + Enter 创建 tag、删除、重复/最大数量校验、键盘导航。
- `MaskedInput`：掩码占位、插入/删除、光标移动、校验态。
- `OtpInput`：分格输入、自动前进/后退、粘贴整串、错误/完成态。
- `Rating`：星级/半星/只读、hover 预览、键盘增减、清除。
- `SegmentedButton`：分段选择（单选/多选）、选中背景、键盘方向键、宽度分配。
- `Upload`：拖入高亮、点击/拖放文件、大小/类型限制、错误/上传中/完成状态、`aria` 描述。
- 全部：严格 schema 校验、浅深色、错误/禁用/只读状态、golden、交互测试与 HTML 对照。

### Wave 3：数据展示与富内容（16 个 + Row 表格模式）

`Table`, `ColumnHeader`, `Cell`, `Row`（表格行模式）, `TreeView`, `Timeline`, `Carousel`, `Statistic`, `Heatmap`, `Chart`, `CodeViewer`, `RichText`, `Image`, `Scrollbar`, `Breadcrumb`, `Pagination`, `Stepper`

依赖：窗口化虚拟布局（Table/TreeView）、图片与自定义路径/Canvas、富文本/代码渲染基础。

交付：

- `Table`：虚拟行/列、表头 sticky、列宽/对齐、排序按钮与指示、行选中/多选/范围选、hover/斑马纹、空状态、横向滚动、键盘导航；`ColumnHeader`/`Cell` 按列对齐/类型样式；`Row` 表格行背景/选中态。
- `TreeView`：层级展开/折叠、缩进、连接线/箭头、选中/多选、键盘左右/上下/Enter、虚拟化。
- `Timeline`：时间轴线/点、左右/交替布局、状态颜色、内容溢出。
- `Carousel`：分页/滑动、上一页/下一页/indicator、键盘与触摸滚动、自动播放（可选）。
- `Statistic`：标题/数值/单位/趋势/前后缀/Icons，对齐与格式化。
- `Heatmap`：网格热力颜色映射、图例、tooltip/hover、空数据；`Chart`：折线/柱状/饼图/环形/Sankey 等基础类型，坐标轴、网格、图例、hover tooltip、空/加载态（基于自定义路径/Canvas，颜色取 chart token）。
- `CodeViewer`：语法高亮（按语言子集）、行号、diff 增删行、复制按钮、滚动、等宽字体；`RichText`：标题/段落/列表/代码块/引用/链接/表格的 Markdown 子集、链接安全、流式追加。
- `Image`：本地/允许协议图片加载、解码、纹理缓存、object-fit cover/contain、圆角裁剪、占位/替代文本、错误态；安全策略沿用资源 allowlist。
- `Scrollbar`：轨道/thumb、hover/active 颜色、拖拽、点击轨道跳转、自动隐藏、横向/纵向。
- `Breadcrumb`：分隔符、层级折叠、当前项不可点、可访问导航。
- `Pagination`：页码/省略号、上一页/下一页、每页数量、键盘/禁用、范围文本。
- `Stepper`：水平/垂直步骤、完成/当前/禁用/错误状态、点击切换、连接线。
- 全部：真实 GPU golden、键盘/交互/无障碍测试、HTML 同树对比；大列表基准（10k/100k）与虚拟布局验证。

### Wave 4：嵌入/占位类（4 个）

`Map`, `WebView`, `Video`, `Canvas`

目标：明确安全占位与可扩展边界，不伪装成完整实现；同时补齐 Canvas 自定义绘制原语。

- `Map`：静态占位卡片（标题/坐标/说明）或宿主自定义绘制入口；不默认访问网络。
- `WebView`：保持安全占位（连接之前“不引入 WebView/浏览器”约束），展示明确说明与无障碍文案；预留宿主嵌入接口文档。
- `Video`：海报/时长/播放占位 + 安全状态，不自动联网/自动播放；预留真实解码接口边界。
- `Canvas`：暴露自定义绘制回调/路径命令（矩形、圆角、路径、文本、图片），支持 `SceneCommand::Path/Custom` 与离屏快照；默认占位可画简单内容。
- 全部：占位视觉、a11y 标签、严格校验、golden；文档明确能力边界。

---

## 4. 横向工程计划（贯穿所有 Wave）

### 4.1 架构/能力补齐（Wave 0 优先）

1. **Overlay 引擎**：`OverlayKind/OverlaySpec`，独立 overlay root 与 z 层、anchor/placement/flip/shift、viewport clamp、scrim、focus trap、dismiss/Escape、focus restore；InputState 将事件路由到最高模态层。
2. **虚拟布局**：`VirtualLayout` 支持 List/Table/TreeView；只把可见范围 + overscan 交给 Taffy/场景；缓存 item 高度；滚动锚定、stick-bottom、键盘/滚动条驱动；保留 `Scene` culling。
3. **编辑 overlay**：`SceneCommand::Caret/Selection/CompositionUnderline`；光标闪烁时钟（可关闭/测试用固定相位）；鼠标双击选词/三击选行/拖选自动滚动；系统剪贴板（`arboard`）与快捷键；无障碍选区/光标位置。
4. **内容渲染**：Image 纹理缓存与解码策略；SVG 复用 `resvg`；`Path` / `Chart` 自定义命令与 GPU 路径绘制（可评估 tessellation 或 CPU 栅格化到纹理）；富文本/Markdown/代码 tokenizer。
5. **纹理/atlas 缓存**：glyph atlas、图标缓存跨帧复用、文本纹理 LRU；避免每帧每命令创建 GPU texture；scene/build 缓存与 dirty 节点增量更新。
6. **测试矩阵与工具**：
   - `role_matrix`：94 Role ↔ 状态 ↔ fixture/golden/测试映射，CI 中若新增 Role 或遗漏实现直接失败。
   - 每 Role 至少一张 light/dark 状态矩阵图（可自动拼接为 sheet）。
   - HTML/wgpu 同树对比增强：HTML 侧可选无预览壳模式/注入相同字体；处理 `.trel-stack` 等 HTML 渲染器差异（确认是 HTML 现有行为还是 bug）。
   - 交互测试驱动：统一注入 pointer/key/IME/scroll/action，覆盖键盘导航、焦点陷阱、选区。
   - 性能基准：render_init、warm frame、10k/100k List/Table 滚动、流式文本、IME 组合、resize/DPR、内存。
   - CI：Linux lavapipe、macOS Metal、Windows（软件/可用的 wgpu 适配器）三平台检查；平台 golden 生成/对比；a11y 树测试；文档和示例构建。
7. **可访问性/平台 QA**：真实屏幕阅读器与 IME 人工验证清单；平台字体 fallback 检查；多窗口/剪贴板/拖放/文件对话框接入现有 `trel-platform-*`。

### 4.2 验收门禁（每个 Role 完成定义 DoD）

- [ ] `validate_tree_props` + 主题样式校验通过（允许的合法状态/描述）。
- [ ] 布局几何在 3 种窗口尺寸（窄/标准/宽）无溢出/裁剪异常，百分比/滚动/弹层边界正确。
- [ ] 专用视觉实现（或明确占位）存在：非纯通用 fallback。
- [ ] 适用 variants/sizes/states 在 light/dark 下渲染 golden 并审阅差异。
- [ ] 交互行为测试通过（点击/键盘/滚动/弹层/编辑等该 Role 具备的交互）。
- [ ] AccessKit role/label/value/state/actions/bounds/focus 测试通过，动作能回传 `ActionEvent`。
- [ ] HTML 同树对比（或契约断言）通过，差异有记录。
- [ ] 性能无回归（该 Role 的重复渲染/滚动/输入纳入基准或分配检查）。
- [ ] 文档更新（README/计划检查清单/已知限制，若有平台边界必须写明）。

### 4.3 代码组织建议

```text
crates/trel-render-wgpu/src/
  overlay/            overlay engine + placement + focus trap
  virtualize/         virtual list/table/tree layout + height cache
  scene/
    roles/            每个 Role 的专用 scene 模块（按 Wave 分组）
  paint/              atlas、纹理缓存、path/chart/image 管线
  content/            markdown、code tokenizer、image、chart data
  edit/               caret/selection/composition + clipboard
  role_matrix.rs      94 Role ↔ 实现/测试/golden 映射
```

> 可以先将 `scene.rs` 按 Role 拆为 `scene/roles/*.rs`，但保持公共 `SceneBuilder` API 与测试兼容。

---

## 5. 里程碑与时间估算（单人全职，含测试/文档；多人并行可压缩）

| 阶段 | 内容 | 预计人日 | 退出标准 |
|---|---|---|---|
| P0 基础补齐 | Overlay 引擎、虚拟布局、编辑 overlay、图片/路径/富内容基础、纹理 atlas、role matrix、CI | 8–12 | 基础设施测试通过；示例/CI 可跑 |
| P1 Wave 1 | 12 个 Overlay/导航反馈 Role | 5–7 | 全部 golden + 交互/a11y 测试 |
| P2 Wave 2 | 13 个表单/选择器 Role | 8–10 | 全部 golden + 交互/键盘/弹层测试 |
| P3 Wave 3 | 16 个数据/内容 Role + Table Row 模式 | 10–14 | 虚拟 Table/Tree、Chart、Code/RichText、Image 等验收 |
| P4 Wave 0 收口 | 49 个核心 Role 的 variants/states/键盘/HTML 对比/golden 补齐 | 5–7 | role_matrix 全部有测试/golden |
| P5 Wave 4 | 4 个占位/嵌入 Role + Canvas 入口 | 2–3 | 安全占位与文档/测试 |
| P6 加固 | 全量交互/性能/三平台 CI、a11y/IME 清单、fresh-context review | 6–10 | 94/94 matrix 完整；全量检查/CI 通过；review findings 关闭 |

总计约 **44–63 人日**（约 9–13 人周）；单人全职约 **2–3 个月**，2–3 个子智能体并行约 **4–6 周日历时间**（含整合与 review 修复）。实际时间取决于 Chart/RichText/CodeViewer/Image/Table 虚拟化的深度。

---

## 6. 风险与决策点

| 风险 | 应对 |
|---|---|
| Overlay/焦点/键盘导航复杂度高 | 先做独立 overlay 引擎与测试驱动，所有浮层复用同一套 placement/focus 行为 |
| 虚拟 Table/Tree 高度不固定 | 先支持固定行高 + 缓存测量，再扩展动态高度；保留可测确定性 |
| Chart/RichText/Code 工作量大 | 先定义基础子集（折线/柱状/饼、Markdown 基础块、常见语言 highlight/diff），用扩展接口留余量，避免一次性做完整浏览器级引擎 |
| 图片/网络/安全 | 默认不允许远程/本地文件，沿用 allowlist 与 host 显式 opt-in；解码失败有占位/错误态 |
| 94 Role 状态爆炸 | role_matrix 强制清单 + 自动生成状态矩阵 sheet，只对每个 Role 声明适用状态，避免人工漏测 |
| HTML 与 wgpu 布局差异 | 以同一棵 fixture 树、同一字体/主题导出对比；发现 HTML 渲染器自身行为差异时记录并通过契约测试锁定 |
| 性能回退（文本/图标纹理、场景重建） | 先把 atlas/纹理缓存和 measure/raster 缓存做好，性能基准作为门禁 |
| 跨平台 golden 抖动 | 打包字体；布局/结构测试跨平台共享，像素 golden 按平台维护；CI 分离平台作业 |

---

## 7. 开始顺序（第一个迭代）

1. 建 `role_matrix.rs` 与 94 Role 清单，把当前状态标为 core/overlay/form/data/placeholder。
2. 实现 Overlay 引擎 + 先迁 5 个高频角色：Tooltip、Dialog、Popover、PopupMenu、Toast。
3. 实现窗口化虚拟 List/Table 布局骨架并接入 List 基准。
4. 加编辑 overlay（caret/selection/IME compose）+ 剪贴板。
5. 接 Image/SVG 内容纹理与 Canvas/Path 命令；
6. 然后按 Wave 1 → Wave 2 → Wave 3 → Wave 0 收口 → Wave 4 顺序逐 Wave 交付，每 Wave 结束跑 `sh scripts/check.sh`、更新 golden/对比导出并做 review。
