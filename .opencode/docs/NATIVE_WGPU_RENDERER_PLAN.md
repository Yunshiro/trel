# Trel 自建原生渲染层计划（wgpu + Taffy + Parley/cosmic-text + AccessKit）

> 文档状态：v0.1 · 2027-01-01
> 实施状态：wgpu 渲染器已落地并成为唯一原生后端；旧 GPUI 渲染器已移除，下文关于保留/迁移 GPUI 的段落仅作历史计划背景。
> 目标：为 Trel 增加一个不依赖 GPUI 的原生渲染后端，以语义树为唯一输入，用 GPU 自绘达到可接受的视觉品质，并保留确定性测试、无障碍和原生输入体验。
> 结论前提：**可以不用 GPUI，但不能只换一个 UI 框架就自动变好看。** 这条路线是自建一个小型原生 UI 引擎，必须按阶段验证、按视觉结果验收。

---

## 1. 背景与动机

### 1.1 当前问题

现有 `trel-render-gpui` 已验证了“语义树 → 原生桌面窗口”的可行性，但仍存在：

- 依赖 GPUI 0.3 的 API、版本和生命周期，缺少逐元素 `z-index`、多 stop 渐变等能力；
- GPUI 依赖较新的 Rust 工具链，和 workspace 其他 crate 的 MSRV 策略不一致；
- 文本、输入法、复杂滚动、无障碍和视觉效果仍受 GPUI 抽象限制；
- 真实 GPU 截图没有成为主要视觉验收手段，软件占位快照无法反映字体、阴影和布局质感；
- HTML 预览和原生渲染分属两套实现，视觉一致性依赖大量逐项修补。

### 1.2 为什么自建渲染层与语义树天然匹配

Trel 已经具备：

- `trel-core`：语义树、`Role`、`NodeStyle`、`Action`、`Effect`、组件 schema 与 recipe；
- `trel-theme`：token → `CompiledStyle`，light/dark 与主题覆盖；
- `trel-runtime`：确定性状态、事件、diff、检查点与虚拟时钟；
- `trel-render-html`：现有视觉基准；
- `trel-render-gpui`：各 Role 的原生布局/绘制/交互参考实现。

自建渲染层可以直接从语义树、`CompiledStyle` 和确定性运行时派生布局、绘制、命中和无障碍树，不需要适配 GPUI 的 Entity/Element 模型，也不需要复制 CSS 级联。

### 1.3 为什么不是 WebView

WebView 能最快获得视觉一致性，但会：

- 引入浏览器内核依赖、较高内存和启动成本；
- 放弃“原生 GPU 自绘”和跨平台观感一致性；
- 继续受平台 WebView 内核差异影响；
- 与之前“不引入 WebView/浏览器”的方向冲突。

本计划保持原生自绘路线；WebView 仅作为外部备选，不在本计划范围内。

### 1.4 为什么不是简单换 Iced/Slint/egui

这些框架能缩短启动时间，但各有建模差异或成熟度问题：

- 状态模型、组件定制、虚拟列表、无障碍或渲染控制力未必满足 Trel 的语义树模型；
- 切换到它们仍要重写 94 个 Role 的渲染适配，且可能再次受框架 API 绑定；
- 换框架不会自动解决字体、视觉系统、组件默认样式和真实截图验收问题。

自建渲染层的核心收益是**长期控制权**，代价是前期投入最大。

---

## 2. 目标与非目标

### 2.1 目标

1. 新增独立 crate `crates/trel-render-wgpu`，不依赖 GPUI。
2. 以语义树 + `CompiledStyle` + `NodeState` 为唯一渲染输入，保持与 HTML 预览、GPUI 后端的语义一致。
3. 覆盖核心布局、文本、视觉效果、输入/焦点/IME/滚动/弹层/虚拟列表、无障碍。
4. 支持真实 GPU 窗口渲染与无窗口离屏渲染，产出可复现 PNG 快照。
5. 建立可重复的视觉验收：HTML 预览为 oracle，原生真实帧为 golden。
6. 保留现有 `trel-render-gpui`，通过 feature/示例开关渐进迁移，不做一次性大重写。
7. 在实现过程中沉淀跨后端共享的布局/样式规则，减少 HTML/原生漂移。

### 2.2 非目标（首版不做）

- 不实现完整 CSS / 浏览器布局语义；只实现 Trel 需要的受控子集。
- 不在第一阶段支持全部 94 个 Role；先跑通 10 个核心角色再扩展。
- 不实现文本编辑器级多光标、复杂表格公式、完整视频/WebView 嵌入。
- 不承诺不同操作系统像素完全一致；布局与结构可一致，字体栅格按平台建立 golden。
- 不先做插件化多后端抽象；先把一个后端做扎实。
- 不为了“自建”拒绝辅助库：可以直接用 Taffy、Parley/cosmic-text、AccessKit、winit、wgpu 等。

### 2.3 约束

- 所有 crate manifest 变更、公开 API 变更遵循 `REVIEW.md` 高风险路径流程。
- 新 crate 若需要比 workspace MSRV 1.85 更高的 Rust 版本，应像 GPUI 一样隔离处理，不能悄悄抬高全 workspace MSRV。
- 默认 light 为 Trel Zinc，dark 通过 `TREL_COLOR_SCHEME=dark`。
- 不引入前端打包链；不复制 CSS；不改动语义树契约去迎合渲染器。
- 新增依赖需要逐项记录理由、许可证和维护状态。

---

## 3. 技术选型

| 层 | 首选 | 备选/说明 |
|---|---|---|
| 窗口/事件循环 | `winit` | 提供窗口、DPI、输入、IME、拖放事件；经 `raw-window-handle` 接 wgpu |
| GPU 接口 | `wgpu` | surface、pipeline、纹理、离屏渲染、软件适配器 |
| 布局 | `taffy` | Flex/Grid/绝对定位/尺寸约束；文本测量回调 |
| 文本 | `parley`（spike 后定） | shaping/bidi/CJK/行布局强；也可对比 `cosmic-text`（编辑 buffer 更完整） |
| 文本/字体加载 | `fontique` / `fontdb` | 打包 Geist/Geist Mono，明确 CJK fallback |
| 无障碍 | `accesskit` + `accesskit_winit` | Role 映射、状态同步、动作回传 |
| 2D 矢量 | 自写 wgpu 批次；必要时评估 `vello` | Vello 可省路径/渐变/描边成本，但需确认版本与稳定性 |
| SVG 图标 | `usvg` + `resvg` | 转路径或预栅格化纹理 |
| 图片 | `image` | 解码后上传 GPU 纹理 |
| 剪贴板 | `arboard` | 复制/粘贴 |
| 字体栅格 | 自建 glyph atlas | 按字体/字重/字号/DPI 缩放缓存 |

### 3.1 Parley vs cosmic-text（Phase 0 决策）

两者都需要 spike 验证，评估维度：

- 中英文混排、CJK fallback、复杂脚本 shaping；
- 文本测量回填 Taffy 的稳定性；
- 行高、截断、省略号、选区/光标几何；
- 编辑、IME 组合文本、复制粘贴的可实现性；
- 字体打包、内存、缓存和许可证。

### 3.2 自写 wgpu 绘制 vs Vello（Phase 0 决策）

建议先用自写批次验证：

- 纯色/圆角矩形/边框/简单阴影/裁剪/文本；
- 纹理和 glyph atlas。

如果路径、SVG、复杂阴影、模糊、渐变在自写成本或质量上明显失控，则把 Vello 作为 `SceneRenderer` 的替代 backend，而不是让整个项目等 Vello API 稳定。

---

## 4. 总体架构

```text
trel-core / trel-theme / trel-runtime
        │  SemanticTree + CompiledStyle + NodeState + Action/Edit
        ▼
trel-render-wgpu
  ├─ TreeReconciler        语义树 diff、稳定 NodeId、脏标记
  ├─ LayoutEngine          Taffy：flex/grid/absolute/scroll
  ├─ TextEngine            Parley/cosmic-text：整形、换行、选区、IME
  ├─ SceneBuilder          Node/布局/样式 → DisplayList/Layer
  ├─ PaintBackend          wgpu：批次、shader、atlas、离屏 target
  ├─ InputArbiter          命中测试、焦点、滚动、拖拽、IME、剪贴板
  ├─ AccessibilityBridge   语义树 + 布局 → AccessKit tree
  ├─ PlatformShell         winit、DPI、窗口选项、事件循环
  └─ SnapshotHarness       离屏渲染 PNG、golden、基准
```

### 4.1 数据流

渲染：

```text
SemanticTree 变更
→ reconcile（按 Node.id 复用）
→ layout（dirty 子树）
→ text layout（缓存命中或重建）
→ scene build（paint 顺序、clip、layer）
→ wgpu submit / present
```

输入：

```text
winit 事件
→ InputArbiter 命中测试/焦点/IME 状态
→ 编辑或语义 Action
→ trel-runtime 处理（确定性）
→ 新树/新状态
→ reconcile → layout → paint
```

无障碍：

```text
语义树 + 当前布局 + 焦点/选区
→ AccessKit tree update
→ 平台无障碍适配器（accesskit_winit）
← AccessKit action（Click/Focus/SetValue…）
→ 转成 Trel Action/Edit
```

### 4.2 渲染循环原则

- 采用**按需重绘**，不空转 60fps。
- 语义树/状态变化标记 dirty 节点；结构、样式、文本、滚动偏移分别触发对应阶段。
- 滚动优先使用 transform + 虚拟化，不重建整棵树。
- 帧内尽量避免整棵树分配；缓存场景和绘制批次。
- 支持无窗口离屏渲染，用同一套 Scene/布局路径，防止测试和真实窗口走不同分支。

---

## 5. Crate 与模块规划

### 5.1 新增 crate

`crates/trel-render-wgpu`（名字待定，备选 `trel-render-native`）：

```text
src/
  lib.rs               公开入口、RenderOptions、Renderer
  renderer.rs          持有树、布局、场景、状态与窗口回调
  tree/
    mod.rs             reconcile / NodeMap / dirty 标记
  layout/
    mod.rs             Taffy 树、NodeId 映射、布局缓存
    style.rs           CompiledStyle → Taffy Style
  text/
    mod.rs             TextEngine trait、度量、选区、编辑接口
    parley.rs          首选实现（或 cosmic_text.rs）
  scene/
    mod.rs             DisplayList、Layer、Clip、Stacking
  paint/
    mod.rs             SceneRenderer trait
    wgpu_renderer.rs   pipelines、atlas、纹理、批处理
    offscreen.rs       离屏渲染与 PNG 导出
  input/
    mod.rs             命中测试、pointer、焦点、滚动
    edit.rs            文本选区/光标/IME
    clipboard.rs       剪贴板
  a11y/
    mod.rs             AccessKit 树映射与同步
  platform/
    mod.rs             winit 集成、窗口选项、DPI
  snapshot/
    mod.rs             确定性快照和 manifest
```

### 5.2 现有 crate 的复用与调整

- `trel-core`、`trel-theme`、`trel-runtime`：原则上不改公开模型，只补渲染层需要的共享查询/辅助。
- `trel-render-html`：继续作为视觉 oracle，不依赖 wgpu 后端。
- `trel-render-gpui`：保留为可选后端，作为 Role 行为参考和迁移备份；提取可复用的纯数据解析函数到共享模块/crate。
- 候选共享模块：
  - `CompiledStyle` → 布局/盒模型解析；
  - Role/description 的 padding、alignment、box spec、scroll spec 解析；
  - 语义动作/键盘映射。
- 共享抽取必须由双端测试约束，避免为了“统一”过早抽象。

### 5.3 依赖/特性

- `trel-render-wgpu` 作为独立 workspace 成员，先不接入 `trel` 门面。
- 示例可增加后端选择，例如后续支持 `--backend gpui|wgpu`；在达到 parity 前默认仍使用 GPUI/HTML。
- 不在 `trel` 公共 API 暴露 wgpu 类型，只暴露 `run`/配置/可选回调。
- 依赖版本固定到 workspace/Cargo.lock，并记录许可证与维护状态。

---

## 6. 核心模块设计

### 6.1 TreeReconciler

- 语义树是唯一真源；每个 `Node.id` 对应稳定内部 `RenderNodeId`。
- 首次渲染创建全部节点；后续 diff：
  - 增/删/移动子节点；
  - 样式字段变化；
  - 文本/状态/变体/尺寸变化；
  - 结构不变时不重建 Taffy 节点。
- 保留节点“上一帧样式/布局/文本槽”，用于脏标记和缓存命中。
- 节点顺序变化（列表排序、插入）要正确更新 Taffy children 和命中顺序。
- 提供调试统计：重建节点数、重排节点数、重绘批次、文本缓存命中率。

### 6.2 LayoutEngine

职责：把语义树和 `CompiledStyle` 稳定映射到 Taffy。

必须覆盖：

- Window / Screen / Scaffold / AppBar / NavigationDrawer / NavigationRail 等应用壳；
- Row / Stack / Grid / Wrap / Padding / Scroll / Positioned；
- Card / List / 表单 / 按钮等组件的盒模型与内边距；
- 尺寸：px、百分比、min/max、flex grow/shrink、align/justify；
- 滚动容器视口、虚拟列表高度/偏移；
- 文本固有尺寸和折行高度（由 TextEngine 提供测量）。

实现要点：

- 维护 `NodeId ↔ taffy::NodeId` 双向映射。
- 样式转换是纯函数，可单测；不直接读运行中窗口状态。
- 文本测量回调必须幂等且可缓存，键包含文本、字体样式、可用宽度约束。
- 百分比/auto/contents 等语义如果与 GPUI/HTML 不同，必须用共享测试明确约定，不能各写一套。
- 布局结果 `LayoutBox { rect, content_rect, clip, scroll_offset }` 供绘制、命中、无障碍复用。

### 6.3 TextEngine

首版必须支持：

- 字体加载与打包（Geist / Geist Mono）；
- 中英文 fallback、CJK 换行；
- 字重、字号、行高、颜色、截断/省略号；
- 文本测量、多行布局；
- 绘制字形 atlas；
- 输入框：光标、选区、鼠标命中、水平/垂直滚动；
- IME：preedit/commit/取消、候选窗定位；
- 剪贴板、退格/删除、方向键、Home/End、全选等基础编辑。

设计要点：

- 文本布局结果与绘制分开：`TextLayout` 供 Taffy 测量和命中，glyph 绘制由 Painter 消费。
- 缓存键至少包含文本内容、字体族/字号/字重/行高/letter-spacing、最大宽度、对齐/截断策略。
- 选区高亮、光标、IME underlines 作为独立绘制层，不修改文本布局。
- 字体缺失时不要静默用默认字体造成布局漂移；记录 fallback 统计。

### 6.4 SceneBuilder 与绘制模型

`DisplayList` 采用显式场景命令和图层：

- 矩形/圆角矩形/描边/阴影/渐变；
- 文本 run 与装饰层；
- 图片/SVG/自定义路径（图表、图标）；
- 裁剪矩形（后续支持圆角裁剪）；
- Layer：opacity、stacking/z-index、滚动、overlay。

绘制顺序：

1. 根据语义树与 CSS 对齐的子节点顺序生成基础 paint 顺序；
2. 应用显式 `z_index` / overlay 层；
3. 将 clip 传播到子树；
4. 合并同材质/同纹理批次。

首版视觉能力优先级：

1. 纯色背景、1px 边框、圆角、文本；
2. 阴影、裁剪、透明度、渐变；
3. SVG 图标、图片、选中/hover/focus 状态；
4. 模糊/backdrop、复杂动画、图表路径。

### 6.5 InputArbiter

- 命中测试基于最终 `LayoutBox`、裁剪区域和绘制顺序逆序。
- 指针捕获：按下后保持捕获直到释放；离开/取消正确收尾。
- 焦点：Tab 顺序、焦点环、点击聚焦、焦点转移不丢 IME 状态。
- 滚动：滚轮/触控板、滚动条拖拽、键盘 PageUp/Down、虚拟列表偏移。
- 文本编辑：选区、双击选词、拖拽选择、自动滚动、光标闪烁。
- 拖拽与 drop：先支持内部节点事件，平台文件拖放后续接。
- 所有交互只产生 `ActionEvent` / `EditEvent` 或焦点/滚动状态，不直接改业务语义树。
- 状态反馈（hover/pressed/focused/selected/invalid）由渲染层维护，交给运行时/主题样式解析。

### 6.6 AccessibilityBridge

- 每个语义节点映射为 AccessKit 节点，NodeId 稳定。
- 映射 Role、name/label、description、value、state（disabled/invalid/selected/expanded/checked）、actions。
- 布局完成后写入 bounds、隐藏状态、可聚焦、当前焦点和文本选区。
- AccessKit action 回调转成 Trel Action/Edit，走同一运行时路径。
- 用 `accesskit_winit` 适配平台；CI 至少验证树结构和动作闭环，真机验证留给三平台作业。

### 6.7 PlatformShell

- `winit` 创建普通窗口、处理 resize/scale factor/DPI、IME、键盘修饰键、光标形状、拖放。
- `raw-window-handle` 接 wgpu surface。
- 与现有 `trel-platform-*` 的关系：
  - 托盘、全局快捷键、单实例、通知、系统菜单等复用现有平台 crate；
  - 渲染层不重新实现平台原语。
- 多窗口先按单窗口闭环，后续接入平台 crate 的多窗口能力。

---

## 7. 视觉与组件推进顺序

第一阶段只做 10 个决定 80% 观感的核心角色：

1. Window / Screen / Scaffold
2. Stack / Row / Padding
3. Scroll
4. Text / Heading
5. Button / IconButton
6. TextInput
7. Card
8. List / ListItem
9. Tabs
10. Dialog / Popover / Tooltip（overlay 基础）

验收标准：

- 默认样式不写业务级样式就接近 HTML 预览；
- 浅色/深色、hover/pressed/focus/disabled/invalid/selected 状态完整；
- 字体、行高、间距、圆角、边框、阴影和 HTML 视觉基线一致或差异有记录；
- 真实 GPU 截图与离屏截图一致。

第二批再扩展：

- 表单：Checkbox / Radio / Switch / Select / Combobox / Textarea / NumberInput；
- 数据展示：Table / Badge / Avatar / Tabs / Tooltip / Toast；
- 应用壳：AppBar / NavigationDrawer / NavigationRail / Toolbar / Sidebar；
- 聊天域：composer、消息、附件、reasoning/tool call/diff；
- 复杂：Chart / Code / Canvas / Markdown 等按需建立占位或自定义绘制入口。

---

## 8. 测试与验收体系

### 8.1 单元测试

- `CompiledStyle` → Taffy style 转换；
- 盒模型/百分比/flex/scroll 计算；
- 文本测量、截断、行高、选区命中；
- 命中测试、焦点顺序、滚动偏移；
- AccessKit Role/状态/动作映射；
- 场景命令顺序和裁剪栈。

### 8.2 布局契约测试

对同一语义树同时：

- HTML 渲染并读取预期盒模型（或已有 HTML 结构断言）；
- WGPU 布局输出；
- 对比关键盒模型的尺寸/位置/可见性。

优先验证边界：窄窗口、长文本、CJK、虚拟列表、嵌套滚动、overlay、百分比 `max_height`。

### 8.3 真实渲染快照

- 离屏用 wgpu 渲染到 RGBA，再写 PNG；
- golden 按平台建立（macOS/Linux/Windows 字体栅格可能不同），结构布局测试跨平台共享；
- 固定字体与字号，不依赖系统 fallback 决定 golden；
- Linux CI 可用 lavapipe，macOS Metal，Windows 需确认可用的软件/无头适配器；
- 更新 golden 必须审阅 diff；禁止用占位块快照替代真实 GPU 帧。

### 8.4 交互驱动测试

移植现有 `tests/support` 的思路：

- 构造窗口/离屏测试上下文；
- 注入 pointer/keyboard/scroll/IME 事件；
- 断言焦点、选区、滚动、Action 派发、场景变化；
- 虚拟列表和 overlay 使用帧步进，不 sleep。

### 8.5 性能基准

建立基准并在每次里程碑记录：

- 冷启动到首帧时间；
- 空闲 CPU 与内存；
- 1440×900@2x 下帧构建时间和 GPU submit 时间；
- 1k/10k/100k 虚拟列表滚动；
- 流式文本（模拟 agent token）更新吞吐；
- 输入延迟、IME 组合更新延迟；
- resize 和 DPR 变化时的重排/重绘耗时。

目标值在 Phase 0 真实测量后确定，避免先写拍脑袋数字；原则是：

- 普通交互稳定 60fps；
- 空闲不持续重绘；
- 流式文本批量更新不阻塞输入；
- 虚拟列表只渲染可见窗口。

---

## 9. 分阶段实施计划

### M0：技术验证 Spike（1–2 周）

范围：

- `winit + wgpu + taffy + parley` 最小窗口；
- 画圆角矩形、边框、中英文文本、基础阴影；
- 离屏渲染到 PNG；
- spike 对比 `parley` 与 `cosmic-text`；
- 评估自写 2D 批次与 Vello 的成本/质量；
- 验证 macOS 本地运行和 Linux/Windows 最小构建路径。

退出标准：

- 三平台至少可编译检查；
- 本机窗口可打开并稳定渲染/退出；
- 离屏 PNG 可复现；
- 产出技术选型结论与基准数据；
- 确认不需要修改 `trel-core` 公开 API 即可接入。

### M1：静态渲染闭环（2–4 周）

范围：

- TreeReconciler、Taffy 布局、TextEngine 基础、SceneBuilder、wgpu 基础绘制、离屏快照；
- 10 个核心角色静态渲染；
- 示例树 `dashboard` / `showcase` 静态页；
- 与 HTML 预览同尺寸对比。

退出标准：

- 静态 showcase 可渲染并输出 PNG；
- 布局几何测试和文本测试通过；
- light/dark 切换正确；
- 无 GPU 环境可跑离屏测试（至少 CI/Linux lavapipe 路径可用）。

### M2：交互与滚动（3–6 周）

范围：

- 命中测试、pointer、hover/pressed/selected、focus；
- 滚动容器、虚拟列表、overlay/dialog/popover；
- 文本输入、选区、光标、剪贴板；
- IME preedit/commit 和候选窗定位；
- Action/Edit 事件接入运行时，测试驱动。

退出标准：

- 能完成聊天输入、发送、滚动、打开弹层、切换焦点等完整流程；
- 虚拟列表滚动不重建整棵树；
- 交互测试无需 sleep，结果确定性。

### M3：无障碍与平台（2–3 周）

范围：

- AccessKit 树构建、同步、action 回传；
- `accesskit_winit` 接入；
- DPI/size factor、光标、窗口基本选项；
- 既有平台 crate 接入点梳理。

退出标准：

- 核心组件可被无障碍树表达并操作；
- macOS 真机焦点/IME/滚动验证通过；
- Windows/Linux 至少完成编译与 CI 冒烟。

### M4：视觉与组件补齐（4–8 周，持续）

范围：

- 扩展 Role 覆盖，聊天聊天域 recipe 与完整示例；
- SVG 图标、图片、图表占位/路径、代码文本；
- 阴影、渐变、裁剪、透明度、overlay 层级打磨；
- 动画基础（hover/pressed 过渡、弹层出现）；
- 真实 GPU golden、性能基准进入 CI；
- 与 GPUI 后端结果对照，确定默认后端切换条件。

退出标准：

- 核心示例与 HTML 视觉基线达到可接受差距；
- Role 覆盖矩阵和契约测试通过；
- 真实 GPU 快照 CI 通过；
- 性能基准完成并有记录；
- 所有高风险改动完成 fresh-context review。

总预估：单个熟练工程师完成 M0–M3 约 **2–3 个月**，M4 达到组件库可用约 **4–8 个月以上**；多人并行主要能加速组件覆盖和平台验证，文本/输入/无障碍仍是关键路径。

---

## 10. 迁移与回退策略

1. **增量新增**：新建 crate，不删除/重构 `trel-render-gpui`。
2. **HTML 保持 oracle**：视觉和布局对比始终以 HTML 预览为基准。
3. **GPUI 保留**：在 wgpu 后端未达到 parity 前，不切换默认体验；示例和测试可显式选择后端。
4. **共享逻辑渐进抽取**：先允许少量重复，等双端测试稳定后再抽共享 crate，避免过早抽象破坏现有后端。
5. **失败可回退**：每个阶段独立提交、独立门禁；若 M0/M1 发现不可控成本，可停在 spike 分支，不影响现有 GPUI 主线。
6. **不提升全 workspace MSRV**：新 crate 如需要高版本工具链，在 CI/MSRV job 中隔离并在文档记录。

---

## 11. 风险与应对

| 风险 | 影响 | 应对 |
|---|---|---|
| 文本 shaping/编辑与 IME 比预想复杂 | 交互体验不达标、拖慢 M2 | M0 先做文本 spike；明确基础编辑范围；保留系统输入法策略评估 |
| 自写 wgpu 2D 效果成本高 | 视觉不够精致或延期 | 先自写矩形/文本，路径/复杂效果评估 Vello；按优先级砍非关键效果 |
| 跨平台字体和快照不一致 | golden 频繁抖动 | 打包字体；按平台维护 golden；布局测试与像素测试分离 |
| AccessKit 映射不完整 | 可访问性不达标 | 为 94 Role 建立映射表与测试；先核心组件再补齐 |
| 和 HTML/GPUI 布局语义漂移 | 三端不一致 | 共享转换测试、边界用例库、以 HTML 为 oracle |
| 新依赖版本/许可证问题 | 构建或发布风险 | M0 固定版本并记录许可证；隔离为独立 crate |
| 性能不如预期 | 无法支撑流式聊天/大列表 | 基线测量；脏标记/缓存/虚拟化；按需重绘 |
| 范围膨胀 | 长期做不完 | 严格按第一阶段 10 个核心角色推进，其他角色有清晰占位边界 |

---

## 12. 待决问题

- [ ] crate 名称：`trel-render-wgpu` 还是 `trel-render-native`？
- [ ] 文本引擎最终选择：Parley 还是 cosmic-text？
- [ ] 2D 渲染路径：自写 wgpu 批次优先，还是直接以 Vello 为基础？
- [ ] 新 crate 的工具链要求与 MSRV 隔离策略。
- [ ] overlay/popover 的窗口内渲染还是平台独立窗口（首版建议窗口内 layer）。
- [ ] 是否在 Phase 0 就打包 Geist 字体资产，还是先用系统字体验证架构。
- [ ] 平台无头 GPU CI 的适配器与 golden 策略（lavapipe/WARP/Metal）。
- [ ] 现有 GPUI 实现中哪些布局/样式解析抽成跨后端共享 crate，何时抽。

---

## 13. 立即可执行的第一步

1. 在独立分支建立 `crates/trel-render-wgpu` 空壳与 M0 spike 示例；
2. 跑通 `winit + wgpu` 窗口与离屏 PNG，测量启动/内存/帧时间；
3. 用 Taffy 布局三个盒子（Row/Stack/绝对定位），用 Parley/cosmic-text 各渲染一段中英文并对比；
4. 输出 M0 技术验证报告：选型结论、截图、基准、风险、是否进入 M1。
