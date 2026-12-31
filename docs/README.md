# Trel

Trel 是一个用 Rust 编写的**语义驱动 UI 组件库**：每个组件都是语义树上的一个节点，同一份定义同时驱动界面渲染、无障碍属性、测试断言和交互行为。它内置 Geist Light 黑白网格设计系统，并提供从 `app.toml` 生成确定性无头应用的 CLI 工具链。

![组件画廊](../examples/tasks/previews/components.png)

## 特性

- **语义树即组件**：每个 UI 元素是一个 `Node { id, role, label, value, description, state, actions, origin, source }`。渲染、Agent 观察、测试断言、无障碍属性共用同一份定义，不存在会漂移的“影子副本”。
- **94 个语义角色，覆盖核心组件清单 + 布局/媒体/进阶输入/确认流/数据展示/导航**：Button、IconButton、TextInput、Textarea、Combobox、Checkbox、Radio、Switch、Tag、Avatar、Progress、Spinner、Skeleton、Scrollbar、Tabs、Tooltip、Banner、Card、Empty state、Separator、Table（排序/选中/行内编辑/列宽/固定列/隐藏列/树形行/行展开/分页切片/虚拟化样式）、Dialog、Drawer、Toast、List/Row、Form/FormField、Pagination、ExpansionTile、Breadcrumb、TreeView、Stepper、Chip、Upload、ColorPicker、Rating、TagInput、MaskedInput、OtpInput、Timeline、Carousel、Calendar、Statistic、Chart、Heatmap、CodeViewer、RichText、TabPanel、Popover、HoverCard、CommandPalette、ContextMenu、RefreshIndicator、AppBar、NavigationBar/NavigationRail/NavigationDrawer、Scaffold、Map、WebView、Video、Canvas，以及此前的布局/媒体/进阶输入/浮层组件。
- **全状态驱动**：`enabled`、`focused`、`selected`、`checked`、`expanded`、`required`、`read_only`、`invalid`、`busy` 等持久 `NodeState` 直接映射到视觉与 `aria-*` 属性；`hovered`、`pressed`、`dragging`、`drop_target` 作为可选瞬态语义镜像进入同一棵树（默认 `false`、JSON 中省略，旧树仍可反序列化），纯视觉 hover/press 也可保留为渲染器本地状态；primary / hover / pressed / `focus-visible` / disabled / loading / error / selected / empty 状态开箱即用。
- **内置 Geist Light 设计系统与可解析主题**：纯白画布、6 级中性灰、1px 发丝线与区段 `+` 十字、Geist / Geist Mono / Noto Sans SC 字体栈、实心墨色主按钮、6/8/12px 圆角、轻阴影；`trel-theme` 提供 token 常量、`Theme` 模型与 `:root` CSS 变量，可从 `app.theme` 指向的 TOML 主题文件加载（`[color]`/`[font]`/`[radius]`/`[space]`/`[shadow]`/`[motion]`/`[effect]`），支持完整自定义主题或 `extends = "light"` 部分覆盖；每个主题可用 `[dark.color]` 等覆盖内置暗色 token（未覆盖项继承内置 dark），`Theme::get` / `get_dark` 查询 light/dark token；`[css]` 声明安全自定义变量（`--trel-*`），`[component.<key>]` 提供白名单组件级覆盖（`[dark.css]` / `[dark.component.<key>]` 暗色版）；未知键、非法颜色/类型、缺失 token 与不安全 CSS 值都会给出结构化校验错误。
- **自包含 HTML 预览**：语义树 → 单个 HTML 文件（内联 CSS、零前端依赖、无打包器、默认不请求 Google Fonts 等外部字体），支持响应式布局、`prefers-reduced-motion`、`aria` 语义与稳定 `data-node` 挂点；可通过 `RenderOptions` 传入自定义主题 token、附加 CSS 或显式开启远程字体；渲染器样式表全部走主题变量（含阴影/遮罩/焦点环/状态高亮），自定义主题在 light/dark 下保持一致。
- **交互式预览**：`trel preview --serve` 在本地 loopback 启动服务，浏览器里的点击、输入、排序、行内编辑、下拉切换会经 `POST /action → act RPC` 驱动同一个 Trel 会话，并实时更新页面、恢复焦点。
- **规格驱动应用生成**：`app.toml` 只声明事实（类型、枚举、表格列、表单字段、意图元信息与风险策略），`trel gen` 生成可读 Rust（类型、状态、意图枚举、纯转移、能力清单 `capabilities.json`、默认测试），`trel check` 校验规格并检测手改生成文件的漂移。
- **可选持久化存储（SQLite）**：`app.store` 支持 `memory`（默认，生成输出与 `examples/tasks` 对照一致）与 `sqlite`；`app.store_path` 接受项目内相对 `.sqlite3`/`.sqlite`/`.db` 路径（默认 `.trel/store.sqlite3`；拒绝绝对路径、盘符/协议前缀、反斜杠、`.`/`..` 组件与逃逸符号链接，`TREL-SPEC-0014`），运行时可用 `TREL_STORE_PATH` 覆盖。`trel-store` 提供 `Store` 抽象、`MemoryStore` 与安全路径解析，`trel-store-sqlite` 基于 `rusqlite`（bundled SQLite，无系统库依赖）提供事务性按集合持久化；`trel gen` 仅为 sqlite 规格生成 `src/generated/store.rs` 与 `AppInit::store_config` / `App::load_from_store` / `App::save_to_store` 钩子。会话启动（`serve_session`/`trel run`、`Session::launch_with_store`、`TestApp::new_with_store`）加载已有行且首次从 `app.init` 种子写入，每次提交的状态变更（含 undo/redo/checkpoint 恢复）后以事务整集合替换同步；保存失败会回滚内存转移。仅记录行持久化（筛选、排序、选中、对话框与 Toast 为瞬态），行按保存顺序往返、新 ID 防碰撞（`fresh_id`），生成器仍限单 `table` 屏 + 至多一个 `form` 对话框。
- **确定性运行时**：种子 RNG、虚拟时钟定时器、纯状态转移 + Effect 值、宿主信号（`Effect::Signal` ↔ `HostEvent::Signal`，有界回灌并带回滚、跨跳合并所有 domain delta）、结构化宿主事件（`DragPayload`/`DragPhase` 拖拽载荷、`WindowEvent` 窗口生命周期与 `TextCompositionEvent` IME 组合更新经 `Session::act_drag`/`window_event`/`text_composition`/`host_event` 进入 `HostEvent` 并记录为不可撤销的 `CommandRecord::HostEvent`）、undo/redo 快照、完整检查点导出/恢复（JSON/文件/大文件分块上传；恢复时保留目标会话身份并合并污点）、事件日志、增量观察与受限状态查询语言；`wait()` 失败时原子回滚时钟/定时器/状态/日志；同一 seed 与同一操作序列重放结果完全一致，从检查点恢复后继续执行与未中断会话的 hash/tree/log 完全一致。
- **增量语义树补丁**：`trel-core` 提供按稳定 `Node.id` + 路径定位的 `TreePatch` / `NodePatch` 协议（`diff_patch` / `apply_patch` / `apply_patch_to`，原子失败、确定性与规模上限）；运行时提供可选 `App::view_patch` 增量视图契约及 `Session::tree_patch_since(rev)` / `last_patch()` 懒查询（详见下文“增量语义树补丁与增量视图”）。生成应用默认使用 `trel_runtime::ViewCache` 实现 `view_shared`/`view_patch`，热路径通过定向补丁或共享 `Arc` 更新视图，不再整树重建；手写应用默认仍可整树重建。运行时还在 `App::transitions_are_atomic()` 契约下对非撤销转移跳过整份 `snapshot()`、日志关闭时懒计算状态 hash，并优化逐字段树 diff。
- **CLI 与测试宏**：`trel` 一套命令覆盖生成、检查、测试、运行、观察、断言、预览；`#[trel::test(screen = "Tasks", seed = 7)]` + `TestApp` 支持无头交互测试、语义快照与 HTML 断言。

## 预览

| 组件画廊 | Tasks + Drawer |
|---|---|
| ![组件画廊](../examples/tasks/previews/components.png) | ![Tasks 与 Drawer](../examples/tasks/previews/tasks-drawer.png) |

更多静态预览在 `examples/tasks/previews/`（浏览器直接打开即可）：

- `components.html` — 全部组件与状态（按钮、图标按钮/悬停提示、输入框/多行输入/下拉、复选/单选/开关、标签/头像、进度、加载/骨架屏、标签页、横幅、滚动条、空态）
- `tasks.html`、`tasks-dialog.html`、`tasks-toast.html`
- `tasks-drawer.html` — Tasks 界面右侧打开的 “Filters & view” 抽屉
- `tasks-sheet.html` — Tasks 界面底部打开的 BottomSheet 预览
- `tasks-confirm.html` — 专用 ConfirmDialog 确认弹窗预览

## 安装与快速开始

环境：Rust stable 1.85+。项目暂未发布到 crates.io，直接从 GitHub 使用。

### 1. 安装 CLI

```bash
cargo install --git https://github.com/Yunshiro/trel.git trel-cli --bin trel --locked
```

### 2. 创建并运行一个小应用

```bash
trel new notes --dir notes
cd notes

trel gen      # 由 app.toml 生成 src/generated/* 和 tests/generated_notes.rs
trel check    # 规格校验 + 漂移检查 + cargo check
trel test     # 生成测试 + 手写测试

trel run --headless --detach --seed 7
trel describe
trel invoke notes_create '{"title":"Buy milk"}'
# confirm = "always" 的 intent 需要显式确认：
trel invoke notes_delete '{"ids":["<uuid>"]}' --confirm
trel preview --serve --open --port 4173   # 打开 http://127.0.0.1:4173/，可直接点击/输入
trel stop
```

- `trel new` 默认生成 `trel = "0.1.0"`（与本 CLI 版本一致，发布到 crates.io 后可直接解析）；本地开发可加 `--trel-path "$PWD/crates/trel"` 依赖本地源码，或用 `trel = { git = "https://github.com/Yunshiro/trel.git", tag = "v0.1.0" }` / `rev = "<commit>"` 锁定版本。
- 改业务：修改 `app.toml`（事实）或 `src/rules.rs`（校验/种子数据钩子），然后重新 `trel gen && trel check && trel test`。

### 3. 静态与交互式预览

```bash
# 静态快照：把当前语义树渲染成自包含 HTML（默认 .trel/preview.html；默认加载 app.theme 指定的主题）
trel preview --out preview.html --open

# 可选：暗色 / 自动跟随系统明暗（静态与 --serve 均支持）、RTL、文档语言
trel preview --out preview.html --theme dark --rtl --lang zh-CN
trel preview --out preview.html --theme auto

# 临时换用自定义主题文件（优先级高于 app.theme；须为项目内相对 .toml 路径，拒绝绝对路径、.. 与反斜杠）
trel preview --out preview.html --theme-file design/tokens.toml

# 交互式预览：浏览器作为真实客户端驱动运行中的会话
trel run --headless --detach --seed 7
trel preview --serve --open --port 4173
trel preview --serve --theme auto --port 4173
```

`--theme` 支持 `light`（默认）、`dark` 与 `auto`：`dark` 在 `body.trel--dark` 上启用当前主题的暗色 token；`auto` 同时输出 light/dark 两套 token，并通过 `@media (prefers-color-scheme: dark)` 与 `<meta name="color-scheme" content="light dark">` 自动跟随系统明暗；`--serve` 同样生效。`--theme-file` 优先于 `app.toml` 的 `app.theme`，也优先于内置主题；`--theme-file` 与 `app.theme` 一样必须是项目内相对 `.toml` 路径（拒绝绝对路径、盘符/协议前缀、反斜杠、`.`/`..` 组件、非 `.toml` 文件与逃逸符号链接）。主题文件默认须声明全部必需 light token，顶部加 `extends = "light"` 后可按需覆盖任意子集（`[color]`/`[font]`/`[radius]`/`[space]`/`[shadow]`/`[motion]`/`[effect]`），可选间距步进（`space.xxs`=2、`2xl`=32、`3xl`=48）与新增的可选语义 token（`accent_ink`、`video`、额外阴影与 `[effect]`）缺省取内置值以兼容旧文件。

主题可自带暗色 token：`[dark.color]`、`[dark.font]`、`[dark.radius]`、`[dark.space]`、`[dark.shadow]`、`[dark.motion]`、`[dark.effect]` 覆盖内置 Geist Dark，未覆盖项继续继承内置 dark；`Theme::get` / `Theme::get_dark` 分别查询 light/dark token，渲染器 `body.trel--dark` 使用该主题的暗色集。扩展点：`[css] name = "value"` 输出安全的 `--trel-<name>` 自定义属性（`[dark.css]` 为暗色覆盖）；`[component.<key>] property = "value"` 对白名单组件选择器输出安全覆盖（`[dark.component.<key>]` 为暗色），键与属性见 `trel catalog theme`；所有自定义值与组件 CSS 都会拒绝 `url()`、`image-set()`、`-webkit-image-set()`、`cross-fade()`、`image()`、`src()`、`expression()`、`@import`、带 `://` 或 `//` 的远程/协议相对 URL、`javascript:`/`vbscript:`/`data:` scheme、注释、标记与声明分隔符，并在嵌入前再次经过 `sanitize_extra_css`。未知键、非法颜色/类型、缺失 token 与不可读文件都会通过 `TREL-SPEC-0013` 报错（`trel explain TREL-SPEC-0013` 可查看修复说明）；`trel catalog theme` 与 `trel docs query theme` 提供结构化的主题 schema 文档。

交互脚本默认覆盖：点击按钮 / 图标按钮 / 复选框 / 开关 / 单选 / Toast，点击行选中，点击可排序表头，点击下拉与内联徽标循环选项，点击可编辑单元格原地输入（Enter 提交、Esc 取消），对话框输入框在 change / Enter 时提交，动作失败时显示结构化错误条。

扩展交互与无障碍：Upload 通过隐藏文件输入或拖放选择文件，把文件名摘要作为 `drag`/`click` 参数提交（仅当节点声明对应 action 时输出 `data-trel-action` 与选择器），Upload 内声明的子按钮/控件（例如 `Browse files`、清除/移除按钮）会优先走通用激活逻辑，只有点击 Upload 自身或非交互区域才打开文件选择器，拖放提交保持不变；TagInput 支持 Enter/逗号添加、空输入 Backspace 删除、点击标签移除并提交 `set-text`；MaskedInput 按 `data-mask` 占位符自动格式化并限制输入（`9`/`0` 数字、`A` 字母、`X` 字母数字）；OtpInput 过滤非数字、截断长度，支持粘贴、退格与左右/Home/End 在数字位间移动；TreeView 用方向键展开/折叠/移动焦点并维护 roving tabindex；ContextMenu 支持右键、`ContextMenu` 键与 Shift+F10 定位并聚焦菜单项；Popover/HoverCard hover/focus 切换 `is-open`；CommandPalette 在本地按输入过滤，方向键移动 `aria-activedescendant`、Enter 执行当前命令，Escape 清空查询并恢复完整列表（Dialog/Drawer/Confirm 含 close/cancel 控件时 Esc 仍触发该控件）；Tabs/Segmented/Radio/Menu/MultiSelect 支持 roving tabindex 与方向键（Rating 初始化保留当前值对应的 `tabindex="0"` 星标而非第一颗星），MultiSelect 可用键盘展开/切换选项。模态打开时锁定页面滚动、让背景 `inert`/`aria-hidden` 在 morph 后保持一致，并保留原生 `<details>`/`<dialog>`/popover 的打开状态；Toast 带 `aria-live="polite"`，重复错误复用同一 `role="alert"` 区域避免重复播报。队列会合并同一节点/动作的待发送提交并把最新项移到队尾（发送顺序遵循最后编辑时间），旧响应不会覆盖更新后的本地输入（pending 条目维护 `value`/`committed`/`seq` 所有权，最新响应在无后续编辑时仍接受服务端规范化值）；CommandPalette 的本地过滤值不写入全局 pending，关闭/重新打开后不会恢复旧查询。未变化的子树直接跳过多余 morph，原生元素 key 稳定（含显式 `data-trel-key`）。所有控件只在节点启用且声明了相应 action 时才输出交互 hook、发出请求或改写本地 DOM：禁用/未声明的 Upload 不打开文件选择器或提交拖放，禁用/未声明 `set-text` 的 TagInput 不渲染可交互移除按钮且 JS 在改动标签前校验容器，列表行/表格行/单元格/芯片/Toast/评分/日期/轮播等 `data-trel-action` 同样按 enabled + 声明动作输出；小数评分（如 `2.5`）的 roving tabindex 停靠最后激活星并与 `is-active` 一致。`POST /action` 仍严格校验 preview token、`Host`、`Origin`、精确 `application/json` `Content-Type`、大小上限与转义。

### 4. 持久化存储（SQLite）

默认 `store = "memory"` 与既有行为完全一致（`examples/tasks` 的生成输出与生成器对照一致，并默认包含增量视图代码；sqlite 规格不会改变增量视图行为）。要跨重启保存记录，在 `app.toml` 中声明：

```toml
[app]
name       = "Tasks"
store      = "sqlite"
store_path = "data/tasks.sqlite3"   # 可选；默认 .trel/store.sqlite3，必须位于项目内
```

运行 `trel gen` 后会额外生成 `src/generated/store.rs`，并在生成的 app 中实现 `AppInit::store_config`、`App::load_from_store` 与 `App::save_to_store`；随后 `trel check` / `trel test` / `trel run` 即可使用。行以 JSON 对象保存（每条记录必须有唯一字符串 `id`），集合名是屏幕的 snake_case 名（如 `tasks`），按保存顺序往返；SQLite 写入在单个事务中整集合替换，首次启动时 `app.init` 种子会被写入，之后重启加载已持久化行（包括空集合，不会复活已删除的种子）并在 create/edit/complete/delete 等所有已提交变更（含 `undo`/`redo`/`checkpoint restore`）后同步。保存失败会回滚这次内存转移并返回 `store/error`，加载到损坏行/损坏数据库/schema 版本不支持时报 `store/corrupt` 或 `store/error`。`TREL_STORE_PATH` 环境变量可覆盖 `store_path`（宿主环境值可绝对或相对）；`TestApp::new` 保持纯内存以保证测试隔离，显式持久化测试用 `TestApp::new_with_store::<App>(seed, Box::new(SqliteStore::open(path)?))`（`trel::store` 重新导出 `Store`/`MemoryStore`/`SqliteStore`/`open_store`）。参考实现见 `examples/tasks-sqlite`（表单创建/编辑/删除、complete、undo/redo 与重启往返测试）。边界：只持久化记录行，筛选/排序/选中/对话框/Toast 不持久化；每次变更整集合事务替换（非行级增量或迁移）；生成器仍只支持单表屏 + 至多一个表单对话框；启动时仍会执行 `app.init` 钩子（已持久化行随后覆盖其返回值；RNG 以新会话 seed 重新开始，持久化模式的新建 ID 由 `fresh_id` 避免与已加载行碰撞）。

### 5. 在自己的 Rust 项目里当作库使用

```toml
[dependencies]
trel = "0.1.0"
# 或者锁定某个 git 提交：
# trel = { git = "https://github.com/Yunshiro/trel.git", rev = "<commit>" }
```

```rust
use trel::prelude::*;
use trel::render_html::{render_document, RenderOptions};

fn main() {
    let screen = Node::new("screens.Demo", Role::Screen, "Demo")
        .child(Node::new("screens.Demo/heading", Role::Heading, "Demo"))
        .child(
            Node::new("screens.Demo/card", Role::Card, "Quick actions").children(vec![
                Node::new("screens.Demo/name", Role::TextInput, "Project name")
                    .value("trel-demo")
                    .required(true),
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

`cargo run` 后打开 `demo.html` 就是一个自包含页面。需要会话、状态机、测试宏或交互式预览时，使用 `trel new` 生成的项目，或直接克隆仓库跑示例。

#### 结构化 Markdown（RichText）

`Role::RichText` 的 Markdown 会先解析为公开的结构化模型，再由 HTML 渲染器输出；未来原生渲染器或其他调用方可以只复用解析结果（位于 `trel::render_html::markdown`，即 `trel_render_html::markdown`）：

````rust
use trel::render_html::markdown::{Block, MarkdownDocument};

let doc = MarkdownDocument::parse("## Notes\n\n- **item**\n\n```rust\nlet x = 1;\n```");
assert!(matches!(doc.blocks[0], Block::Heading { level: 2, .. }));
let html = doc.render_html(); // 或直接调用 render_markdown_html(source)
````

支持 1–6 级标题、段落、嵌套有序/无序列表、引用、带语言标注的围栏代码块（交互式预览带复制按钮）、带对齐的管道表格、分隔线，以及行内强调/粗体/删除线/代码/安全链接（`[label](url)` 沿用链接 allowlist）。所有文本、代码、表格单元格与语言标识全程转义，不渲染原始 HTML；解析按行进行并容忍未闭合围栏与不完整行内标记，适合聊天流式内容反复重解析。暂不支持 raw HTML、setext 标题、引用式链接/图片与自动链接。

- **代码语法高亮（近似、无外部依赖）**：围栏代码块经 `trel_render_html::highlight` 的轻量转义优先分词器输出带 `trel-tok-*` class 的安全 `<span>`，覆盖 `rust`/`rs`、`json`/`jsonc`、`js`/`ts`/`jsx`/`tsx`、`python`/`py`、`bash`/`sh`/`shell`/`zsh`、`toml`、`html`/`xml`/`svg`、`css`/`scss`/`less`、`diff`；其他语言与无语言块回退为纯转义文本。它是近似词法着色而非完整解析器（不处理 heredoc、正则字面量、模板插值嵌套等细节）。配色是文档化的 light/dark 固定回退色板（`body.trel--dark` 切换），可通过 `--trel-syn-*` 自定义属性（主题 `[css]`/`[dark.css]` 或 `extra_css`）覆盖；公开 API 为 `highlight_code`/`render_highlighted_html`。
- **流式增量解析与 delta**：`MarkdownStream`（`new`/`from_source`/`feed`）按块保留已定稿内容，只重新解析仍可能被后续文本扩展的尾部块（未闭合围栏、段落、列表、表格、引用等），`feed(delta)` 返回块级 `MarkdownDelta { prefix, removed, inserted, suffix }`；`MarkdownDocument::diff`/`patch` 对完整文档做同样增量，`Block::stable_hash`/`MarkdownDocument::block_hashes` 提供确定性块身份。任意切分（逐字符/随机块）与一次性 `MarkdownDocument::parse` 的文档、HTML 与哈希一致，`clear`/`reset` 可复用游标。
- **聊天折叠块（Markdown 扩展 + 公开 `ChatBlock`）**：除普通 `Block` 变体外，`Block::Chat(ChatBlock)` 直接导出 `Reasoning`/`ToolCall`/`FilePatch` 结构化类型，也可由围栏 info 行解析：`reasoning`/`thinking`（可选 `title=...`）、`tool`/`tool_call`（可选 `name=...`/`id=...`）、`patch`/`file_patch`（可选 `path=...`），通用属性 `status=running|done|error` 与 `open`/`open=false`（或 `expanded`）。HTML 用原生 `<details class="trel-chat-block">` 折叠（交互式预览 morph 会保留展开状态），摘要/标题/状态、正文与补丁行全部转义；补丁按 `+`/`-`/`@@`/元信息行着色，路径缺省时从 `+++` 头推导。暂不支持在折叠块内嵌完整 Markdown 子文档（reasoning 正文按保留换行的转义文本渲染）。

#### 组件 schema、校验与类型化构建器

全部 94 个 `Role` 都有结构化组件描述符（`trel_core::props::schema(role)` / `Role::schema()`），声明允许的 `description` token 与取值范围、`value` 含义与格式/语义范围约束（如 Progress `0..=100`、Scrollbar `0..=1`、Pagination `1..=pages`、Grid 回退列数 `1..=12`、Padding `0..=256`、Scroll `32..=4096`、Rating `0..=max`、Slider 与 NumberInput 按 `min`/`max`、Carousel 按子节点索引）、可用 `NodeState` 字段（`enabled` 为所有角色通用的子树禁用状态）、可交互 `Action`、ARIA 角色与映射说明。`NodeState` 除持久状态外还包含 `hovered`/`pressed`/`dragging`/`drop_target` 四个可选瞬态交互状态，只有声明了对应 `StateField` 的角色才接受（例如 Button 支持 `hovered`/`pressed`，Row/ListItem/Card 支持 `dragging`/`drop_target`，Upload 支持 `drop_target`，Scrollbar/Slider 支持 `dragging`）；约定是：应用/宿主需要断言或驱动时把它们写入语义树，纯视觉 hover/pressed 可以留在渲染器本地而不必回写。`Action` 仍是封闭、`Copy`、单字符串参数的 15 个变体（在原有 9 个之后新增 `hover`、`resize`、`scroll`、`close`、`window-event`、`compose-text`），旧字符串名与 `Action::ALL` 前 9 项顺序保持不变；`Action::Drag` 继续使用单字符串载荷，多字段拖拽载荷以增量模型 `DragPayload`（源/目标节点 id、父节点 id、索引、源/目标列、坐标与兼容字符串载荷）和 `HostEvent::Drag` / `DragPhase`（`start`/`over`/`drop`/`cancel`）提供，不改变 `Action` 枚举；`ComponentSchema::supports_structured_drag()` 声明角色是否接受结构化拖拽（与声明 `Action::Drag` 一致）。宿主窗口与 IME 事件以 `HostEvent::Window(WindowEvent)`、`HostEvent::TextComposition(TextCompositionEvent)` 增量加入，旧 `timer_fired`/`signal` JSON 保持不变。核心校验只检查动作种类与是否需要参数；HTML 预览只为已实现的交互（`click`/`select`/`set-text`/`set-value`/Upload `drag` 等）输出 JS hook，未实现的动作仍是合法语义动作但不会伪造浏览器行为。`ComponentSchema`、`FlagSpec`、`PropSpec`、`ValueSpec` 等描述类型均可 `serde` 序列化，CLI 也可直接按角色查询：

```bash
trel catalog schemas            # 全部 94 个角色的完整 schema
trel catalog schema:button      # 按角色查询（避免与 table/form 等既有 topic 冲突）
trel catalog grid               # 非 topic 角色可直接用角色名
trel catalog button --json      # 全局 JSON 模式下可管道处理
```

渲染器与校验共用 `ParsedProps` / schema 解析。`Node::parse_props` 只解析并诊断 `description` 语法；`Node::validate_props` / `SemanticTree::validate_props` / `validate_tree_props`（以及 `strict_props` 严格渲染）还会校验 label、description 约束、`value` 的格式与角色语义范围、状态与动作，并返回结构化诊断：

```rust
use trel::prelude::*;

let bad = Node::new("grid", Role::Grid, "Grid").description("cols=99 bogus=1");
for diagnostic in bad.validate_props() {
    println!("{}: {}", diagnostic.code(), diagnostic.message);
}
// props/out-of-range: value `99` for `cols` on grid is out of range: expected integer in 1..=12
// props/unknown-prop: unknown description property `bogus` for grid

let bad_value = Node::new("progress", Role::Progress, "Build").value("101");
for diagnostic in bad_value.validate_props() {
    println!("{}: {}", diagnostic.code(), diagnostic.message);
}
// props/out-of-range: value `101` for `value` on progress is out of range: expected percentage 0..=100

let tree = SemanticTree::new(Node::new("app", Role::Window, "Demo"));
let issues = trel::props::validate_tree_props(&tree); // 逐节点收集 issue
let issues: Vec<PropIssue> = tree.validate_props(); // 等价的树级便捷方法
```

`RenderOptions` 默认保持兼容的宽容渲染；可通过 `strict_props = true` 或 `render_document_checked` 启用严格校验，非法 props 会返回结构化 `PropIssue` 列表或输出带 `data-trel-prop-diagnostics` / `data-code` 的 HTML 诊断页：

```rust
use trel::render_html::{render_document, render_document_checked, RenderOptions};

let options = RenderOptions { strict_props: true, ..RenderOptions::default() };
let html = render_document(&tree, &options); // 合法时与默认渲染一致，非法时输出诊断页
let checked = render_document_checked(&tree, &RenderOptions::default()); // Err(Vec<PropIssue>)
```

#### 编译后的 typed props（CompiledProps）

`Node` 的 `description` 字符串仍是唯一持久化/JSON 形态，旧构造函数、序列化格式与 HTML 输出保持不变。需要强类型访问或避免渲染时反复解析字符串时，可显式把 props 编译一次：

```rust
use trel::prelude::*;

let node = Node::new("grid", Role::Grid, "Grid").description("cols=3 gap=8");
let props = node.compile_props(); // 或 Role::Grid.compile_props("cols=3 gap=8")
assert!(props.is_valid());
let grid = props.grid_props(None); // GridProps { columns: 3, gap: 8 }
let gap = props.int_or("gap", 12); // 带默认值的 typed 访问
let _ = (grid, gap);

// 严格模式：有非法 token 时返回结构化诊断
let bad = Role::Grid.compile_props("cols=99 bogus=1");
assert!(bad.validate().is_err());
let errors = Node::new("grid", Role::Grid, "Grid")
    .description("cols=99")
    .compile_props_checked()
    .unwrap_err();
assert_eq!(errors[0].code(), "props/out-of-range");
```

`CompiledProps` 提供通用 typed 访问器（`has_flag`/`get`/`prop`/`value`/`int`/`number`/`text`/`enum_value`/`year_month`，以及 `int_or`/`number_or`/`text_or` 默认值访问），以及按角色形态解析的强类型视图（`Alignment`、`WrapAlignment`/`WrapProps`、`TooltipPlacement`、`GridProps`、`PaddingEdges`、`ScrollProps`、`TextInputProps`、`TableProps`、`ColumnHeaderProps`、`RowProps`、`SliderProps`、`NumberInputProps`、`YearMonth`）。数值越界仍保留可钳制的 typed 值并在 `diagnostics()` 中报告（与宽容 HTML 渲染一致），格式错误、未知 token 与非法枚举值同样给出结构化诊断；`validate()` 与 `compile_props_checked()` 供严格调用方直接失败。`CompiledProps` 自身支持 `Clone`/`PartialEq`/`serde` 往返，但不会写回 `Node` 的持久字段。HTML 渲染器的布局/间距/网格/滚动/表格/输入等热路径已改用 `compile_props()` 与这些 typed 视图，输出保持逐字节兼容；`trel-render-gpui` 可后续在原生布局遍历中复用同一 API（当前未改动）。

每个角色都有专用构建器（`trel::components::*`，同时通过 `trel::prelude::*` 导出）以及通用入口 `Role::builder(id, label) -> ComponentBuilder`；所有构建器都实现 `Into<Node>` 并提供 `build()` / `try_build()`。常用交互组件保留强类型方法，方法名与 schema token 对应，数值自动收敛到合法范围，`try_build()` 运行完整校验：

```rust
use trel::prelude::*;

let table = TableBuilder::new("tasks", "Tasks")
    .sticky()
    .dense()
    .page_slice(1, 10)
    .column(ColumnHeaderBuilder::new("tasks/header/title", "Title").width(180).sortable(true))
    .row(
        RowBuilder::new("tasks/row/1", "Row 1")
            .cell(CellBuilder::new("tasks/row/1/title", "Title").value("Ship").editable(true)),
    )
    .build();

let dialog = DialogBuilder::new("dialog.Task", "Create task")
    .text_input(TextInputBuilder::new("dialog.Task/title", "Title").required(true))
    .switch(SwitchBuilder::new("dialog.Task/notify", "Notify").checked(true))
    .cancel_button("Cancel")
    .save_button("Save")
    .try_build()
    .expect("valid dialog props");

let slider = SliderBuilder::new("form/budget", "Budget")
    .min(0.0).max(100.0).step(5.0).suffix("%").value(40)
    .on_change()
    .try_build()
    .expect("valid slider props");
let tooltip = Role::Tooltip.builder("toolbar/info", "Info").flag("bottom").try_build().unwrap();
```

已内置 94 个角色的专用构建器，覆盖既有核心组件（`ButtonBuilder`、`IconButtonBuilder`、`TextInputBuilder`、`TextareaBuilder`、`CheckboxBuilder`、`RadioBuilder`、`SwitchBuilder`、`ComboboxBuilder`、`TableBuilder`、`ColumnHeaderBuilder`、`RowBuilder`、`CellBuilder`、`DialogBuilder`、`ToastBuilder`、`BadgeBuilder`、`StackBuilder`、`PositionedBuilder`、`GridBuilder`、`WrapBuilder`、`PaddingBuilder`）及 `SliderBuilder`、`NumberInputBuilder`、`DatePickerBuilder`、`ChipBuilder`、`CardBuilder`、`IconBuilder`、`ImageBuilder`、`CodeViewerBuilder`、`PaginationBuilder` 等其余角色。gallery 的四个预览语义树与 `examples/tasks` 生成的视图均有测试断言全部节点通过 `validate_tree_props`，`TestApp::tree_json()` 在 debug 构建中也会自动断言当前语义树 schema 合法。

#### 增量语义树补丁与增量视图（TreePatch / ViewPatch）

`trel-core` 提供按稳定 `Node.id` 与显式路径定位的增量补丁协议：`TreePatch` 包含基础根 id 与有序 `NodePatch` 列表，`NodePatch` 支持 `Insert`/`Remove`/`Replace`/`UpdateFields`/`UpdateState`/`SetChildren`/`Reorder`/`Move`；`NodeLocation { path, id }` 在应用时既按路径遍历又校验节点 id，过期或错位补丁会失败。`SemanticTree::diff_patch(&new)` 产出确定性补丁，`apply_patch` 原子应用（任何 `PatchError` 都不会改动原树），`apply_patch_to` 返回新树副本；补丁与错误均可 `serde` 往返，并受 `MAX_PATCH_OPS`、`MAX_PATCH_NODES`、`MAX_PATCH_DEPTH` 约束以防止恶意/畸形补丁滥用：

```rust
use trel::prelude::*;

let before = SemanticTree::new(
    Node::new("app", Role::Window, "App").child(Node::new("row/1", Role::Row, "Old")),
);
let after = SemanticTree::new(
    Node::new("app", Role::Window, "App").child(Node::new("row/1", Role::Row, "New")),
);
let patch: TreePatch = before.diff_patch(&after); // 只包含 row/1 的 UpdateFields
assert_eq!(before.apply_patch_to(&patch).unwrap(), after);

let mut tree = before.clone();
tree.apply_patch(&patch).unwrap();
// 失败的补丁原子回滚：
assert!(before.apply_patch(&TreePatch {
    root: "wrong".into(),
    ops: Vec::new(),
}).is_err());
assert_eq!(tree, after);
```

运行时侧（不改变 observe/checkpoint/undo/redo 语义；补丁查询仍按需懒计算，不写入日志/检查点）：

- `Session::tree_patch_since(rev)` 按现有树快照懒计算从 `rev` 到当前已提交树的补丁；`Session::last_patch()` 是上一 revision 到当前的补丁（rev 0 为空补丁，`snapshot_history = 0` 时上一 revision 不可得，与 `observe(Some(rev))` 一样返回 `validation/invalid`）。`TestApp` 提供同名便捷方法。补丁不写入日志/检查点，历史配置与检查点格式保持不变。
- `App::view_patch(&self, previous: &SemanticTree) -> Option<TreePatch>` 是可选 `ViewPatch` 增量视图契约：返回 `Some(patch)` 时运行时对上一棵已提交树应用补丁得到新树；补丁被拒绝（超限、路径/id 失效等）时安全回退到 `view_shared()` / `view()`。默认实现返回 `None`，手写应用可保持整树 `view()` 或复用 `trel_runtime::ViewCache`；`view_patch` 只在补丁能精确表示当前视图时返回 `Some`，启动与检查点校验仍使用完整 `view()`。
- **生成应用默认增量视图**：`trel_runtime::view` 提供 `ViewCache<S>`/`ViewCacheStats`（内部可变缓存、`#[serde(skip)]` 不进入快照/检查点/状态 hash，`Clone`/`PartialEq`/`Debug` 忽略缓存内容）以及 `node_at_path`/`child_path`/`children_ids_match`、`push_node_updates`、`push_subtree_enabled`、`push_reconcile_children` 辅助。`trel-codegen` 为生成的 `App` 注入 `view_shared()`（同一逻辑视图状态直接复用共享 `Arc`）与 `view_patch()`：缓存上一视图状态后，生成代码按行/表单/Toast 的变化产出定向 `UpdateFields`/`UpdateState` 以及按稳定节点 id 的 `Insert`/`Remove`/`Reorder`（覆盖行内编辑、勾选、选择、筛选/排序、增删行、表单打开/关闭/字段编辑/校验错误与 Toast）；`previous` 结构不匹配或无法表示时返回 `None` 回退完整视图。`restore`（undo/redo/检查点/回滚/持久化回滚）后缓存状态清空并回退一次完整 `view()`，随后重新进入增量路径。生成应用的 `view_cache_stats()` 暴露 `full_builds`/`shared_hits`/`empty_patches`/`patch_hits`/`patch_fallbacks`，默认生成测试与 `examples/tasks`/`examples/tasks-sqlite` 测试验证热路径 `full_builds == 1`、内联编辑补丁仅含更新操作且 `tree == app.view()`。
- 性能：`SemanticTree::apply_patch` 对只含 `UpdateFields`/`UpdateState` 的补丁直接沿路径应用（`O(补丁操作数 × 路径深度)`，不克隆整棵树），含结构操作的补丁在克隆上校验并应用后原子提交，结构性失败不会污染原树；运行时 `apply_patch_to` 从上一共享树生成新树时仍需先克隆整棵树，但不会重新构建或序列化完整视图。

- 热路径优化与原子契约：运行时把逻辑状态 hash 改为 `OnceLock` 懒计算（日志关闭时提交不再调用 `App::state()`；日志开启时仍每步计算一次并缓存到下一提交），`App::state_hash()` 可选返回与 `hash_state(&self.state())` 完全一致的 16 位十六进制 hash 以避免物化完整 state；`tree_diff` 改为单次前序遍历比较，不再为每个节点克隆祖先路径；空 `TreePatch` 直接复用上一棵 `Arc<SemanticTree>`（不克隆整树，`observe(None)` 为无变化）。`App::transitions_are_atomic()` 默认 `false`（保持每步失败回滚快照）；声明 `true` 的应用（生成应用默认声明）承诺失败时不改动自身、effect 合法且不在无快照转移中发出 `Effect::Signal`，运行时于是对无 undo 历史/无 store 的非撤销转移（信号、定时器、宿主事件、只读/不可撤销 intent）跳过完整 `App::snapshot()`；可撤销转移在 `undo_depth > 0` 时仍保存快照，绑定 store 时仍为持久化失败保留快照。生成应用现在同时实现 `view_shared()`/`view_patch()` 与 `transitions_are_atomic()`；手写应用可复用 `ViewCache`（参考 `runtime_patch_tests.rs` 的 `CachedPatchApp`）或自管缓存，无法表达时返回 `None` 安全回退。

**边界**：补丁协议、运行时补丁查询与生成应用默认增量/共享视图已落地；手写应用默认 `App::view()` 仍整树重建，通用局部化构建器需自管缓存或复用 `ViewCache`；`restore`（undo/redo/检查点/回滚）清空缓存并至少回退一次完整视图；运行时每步仍计算整树 `tree_diff` 并为不可变 `Arc` 快照复制树以应用补丁（结构性/更新性应用经 `apply_patch_to` 克隆）；原生/HTML 渲染器尚未直接消费 `TreePatch` 做局部重绘；可撤销转移仍保存完整 `App::snapshot()` 以维持 undo/redo，非原子应用默认仍每步保存失败回滚快照。

### 6. 克隆仓库跑示例

```bash
git clone https://github.com/Yunshiro/trel.git
cd trel
cargo build -p trel-cli

cd examples/tasks
../../target/debug/trel check
../../target/debug/trel test
../../target/debug/trel run --headless --detach --seed 7
../../target/debug/trel preview --serve --open --port 4173
```

## 组件

所有组件由 `Role` + 节点字段驱动；可运行 `trel catalog preview_roles` 查看每个角色的渲染参数，`trel catalog schema:<role>` / `trel catalog schemas` 查询组件 schema、props 与 actions，`trel docs query <词>` 检索内嵌文档。

| 分类 | 组件（Role） | 常用状态 / 参数 |
|---|---|---|
| 操作与输入 | Button (`button`) | primary / secondary / small（`description="small"`）/ disabled / loading（`busy`） |
| | IconButton (`icon_button`) | `value` 图标名（plus、search、filter、trash、more、refresh、x、check、pencil、sliders、download、external、menu、inbox、chevron-*）；`description` 组合 `primary/ghost/sm/lg`；`busy`、`enabled`；可挂子节点 Tooltip |
| | TextInput (`text_input`)、Textarea (`textarea`) | 值、`description` 提示/占位、`required`、`invalid` 错误文案、`enabled`；TextInput 进阶 `description` token：`password` / `clear` / `mono` / `counter` / `maxlength=N` / `prefix=TEXT` / `suffix=TEXT` |
| | Combobox (`combobox`) | 对话框下拉 / 工具栏内联筛选 / 表格行内徽标；`description` 给出选项列表 |
| | Checkbox (`checkbox`)、Radio (`radio`)、Switch (`switch`) | `checked`、`enabled` |
| 展示与反馈 | Tag (`tag`) | `selected` 反色；`description` 指定圆点 `ink/slate/low/live` |
| | Avatar (`avatar`) | 由 `label` 取首字母；`description` 尺寸 `sm/md/lg` |
| | Progress (`progress`) | `value` 0–100；缺省值显示 indeterminate 动画 |
| | Spinner (`spinner`)、Skeleton (`skeleton`) | Spinner 尺寸 `sm/md/lg`；Skeleton 形状 `line/title/circle/pill/block` + `value` 宽度 |
| | Tooltip (`tooltip`) | `description` 位置 `top/bottom/left/right`；IconButton 子节点时 hover/focus 显示，独立渲染为静态气泡 |
| | Banner (`banner`)、Toast (`toast`)、Empty (`empty`)、Separator (`separator`) | Banner：`description="inverse"` 反色、`busy` 加载；Toast：`label` 文案 + 可选 action 子节点按钮，多条 Toast 自动堆叠；Empty：标题 + `description` 文案 + 操作按钮子节点；Separator：`description="vertical"` 纵向分割线 |
| 布局与媒体 | Stack (`stack`)、Positioned (`positioned`)、Grid (`grid`)、Wrap (`wrap`)、Padding (`padding`)、Spacer (`spacer`)、Scroll (`scroll`) | Stack 叠放子节点（`description` 对齐：`center` / `top-right` / `bottom-left` 等）；Positioned 定位 `stack` 子节点；Grid 用 `cols=N gap=N`；Wrap 自动换行 + `gap=N`；Padding 用 `p/px/py/pt/pr/pb/pl=N`；Spacer 弹性占位；Scroll 用 `max-h=N` / `max-w=N` / `horizontal` |
| | Icon (`icon`)、Image (`image`)、Badge (`badge`) | Icon：`value` 图标名（plus/search/home/user/calendar/clock/star/info/warning/lock 等）、`sm/lg muted/accent`；Image：`value` http/https/相对路径/`data:image/*`、`label` 为 alt、`sm/md/lg rounded/circle/contain w/h`，非法协议回退占位；Badge：独立徽标或包裹子节点、`value` 文本、`dot/accent/muted` |
| 进阶输入 | Slider (`slider`)、NumberInput (`number_input`)、Search (`search`)、MultiSelect (`multi_select`)、SegmentedButton (`segmented_button`)、DatePicker (`date_picker`)、TimePicker (`time_picker`) | Slider：`value` + `min/max/step/suffix`，`set-value` 交互；NumberInput：`min/max/step/prefix/suffix`；Search：`value` 查询词、`description` 占位/hint、子节点渲染结果面板；MultiSelect：子节点 Checkbox 选项；SegmentedButton：子节点 Button/Tab + `selected`；DatePicker：`value="YYYY-MM-DD"` 月历，日期/翻月发送 `set-value`；TimePicker：`value="HH:MM"`、`step` |
| 浮层 | PopupMenu (`popup_menu`)、BottomSheet (`bottom_sheet`)、LoadingOverlay (`loading_overlay`)、ConfirmDialog (`confirm_dialog`) | PopupMenu：`expanded=false` 隐藏，子节点 Button/ListItem 渲染为 menuitem，支持方向键/Home/End 焦点移动；BottomSheet：底部模态面板（遮罩 + 面板，window/screen 子节点参与文档级渲染）；LoadingOverlay：spinner + 主/副文案；ConfirmDialog：`label` 标题 + `description` 说明 + 操作按钮子节点，`role="alertdialog"` |
| 数据展示与导航 | Form (`form`)、FormField (`form_field`)、Pagination (`pagination`)、ExpansionTile (`expansion_tile`)、Breadcrumb (`breadcrumb`)、TreeView (`tree_view`)、Stepper (`stepper`)、Statistic (`statistic`)、Chart (`chart`)、Heatmap (`heatmap`)、CodeViewer (`code_viewer`)、RichText (`rich_text`)、TabPanel (`tab_panel`)、Timeline (`timeline`)、Carousel (`carousel`)、Calendar (`calendar`)、RefreshIndicator (`refresh_indicator`)、AppBar (`app_bar`)、NavigationBar/NavigationRail/NavigationDrawer、Scaffold (`scaffold`) | Table 支持 `description="sticky virtual dense striped page=N page-size=N"`；ColumnHeader 支持 `w=N pin=left/right hidden`；Row 支持 `depth=N` 与 `expanded=true` 行展开。Pagination 用 `pages=N` + `value`；ExpansionTile 用 `expanded`；Chart/Heatmap 用逗号分隔数值；CodeViewer `diff`/`lang=rust`；RichText 支持结构化 Markdown（1–6 级标题、段落、嵌套列表、引用、带语言围栏代码块与近似语法高亮/复制按钮、对齐表格、分隔线、强调/粗体/删除线/行内代码/安全链接、流式增量 API，以及 reasoning/tool_call/file_patch `<details>` 折叠块）且全程转义；Carousel 用 `value` 索引和 `set-value` 交互 |
| P1/P2 交互与媒体 | Chip (`chip`)、Upload (`upload`)、ColorPicker (`color_picker`)、Rating (`rating`)、TagInput (`tag_input`)、MaskedInput (`masked_input`)、OtpInput (`otp_input`)、Popover (`popover`)、HoverCard (`hover_card`)、CommandPalette (`command_palette`)、ContextMenu (`context_menu`)、Map (`map`)、WebView (`web_view`)、Video (`video`)、Canvas (`canvas`) | Chip 变体 `filter/choice/input/action` + `selected`；Upload 拖放区；ColorPicker/Rating/TagInput/Masked/Otp 走 `set-value`/`set-text`；CommandPalette 支持 ⌘K 聚焦与命令项；Map 为坐标占位图；WebView 仅允许 http(s) 并沙箱化；Video 仅允许 http(s)/相对路径/`data:video`；不安全 URL 回退占位；Canvas 用 `w/h` token |
| 数据与容器 | Table（`table` / `column_header` / `row` / `cell`） | 可排序表头、行选中、hover、复选框列、徽标列、mono 日期列、行内编辑提示、操作按钮列、空态、行数统计条 |
| | Card (`card`)、Tabs (`tab_list` + `tab`) | Card：`description="wide"` 跨两列；Tabs：`selected`、`enabled` |
| | Scrollbar (`scrollbar`) | `value` 0–1 滑块位置；`description="horizontal"` 横向 |
| | Dialog (`dialog`)、Drawer (`drawer`) | 模态遮罩 + 面板；字段、按钮、内容由子节点组合；Drawer 支持 `description="left"` |
| | List (`list` / `list_item`)、Row (`row`) | 纵向堆叠 / 横向排列容器；`Toolbar` 用于页面工具栏 |
| 页面骨架 | Window、Screen、Toolbar、Heading、Text、Status | 1120px 双轨页面框架、顶栏、hero、工具栏分区与统计 |

## 原生 GPU 渲染（trel-render-gpui，T0/T1 实验）

手写 `impl App`（不依赖 `trel gen`）、异步宿主（tokio/后台线程 → channel → 前台 `Session::signal_batch` → `TrelView::set_tree`）、事件回调表、RichText 聊天/字体/SQLite 持久化范式见 [HANDWRITTEN_APP.md](HANDWRITTEN_APP.md)，可运行示例 `cargo run -p trel-render-gpui --example async_host` 与真实 tokio/OpenCode SSE 示例 `cargo run -p trel-render-gpui --example opencode_sse_host`。

`crates/trel-render-gpui` 在 GPUI 0.3.0 上提供原生窗口渲染、T1 交互层与 T2/T3 基础能力：读取同一份 `SemanticTree`，把 `trel-theme` 的颜色/字体/圆角/间距/阴影/动效 token 映射为 GPUI 类型，全部 94 个角色都有专用原生渲染器（其中 `Map`/`WebView`/`Video`/`Canvas` 为安全占位，不联网/不播放媒体）；包含原生文本编辑/IME（UAX #29 字素簇移动与删除，`Cmd+←/→` 行首行尾、`Cmd+↑/↓` 文档首尾、`Cmd+Backspace/Delete` 行删、`Option+Backspace/Delete` 删词）、`RenderOptions::submit_on_enter(true)` Enter 提交（Textarea Shift+Enter 换行、IME 组合守卫）、`ActionEvent { node_id, role, action, arg }`、焦点陷阱、虚拟滚动列表/表格（含可选动能惯性滚动 `KineticScroll`）、指针拖拽状态机（含 `DragPayload`/`HostEvent::Drag` 转换、可选多选 `selected_ids` 与 Windows OLE 拖入/拖出适配）、主题动效与可复用交互过渡图/可取消可重定向动画控制器（`AnimationController`/`InteractionTransition`）、级联子菜单（含键盘进入/退出子菜单与前缀 typeahead）、HoverCard 延迟/离开宽限期、Toast 自动消失/悬停暂停、多窗口辅助与 JSON 状态持久化/关闭前自动保存、文件对话框/Upload 外部文件拖放接入、本地预览切换（Checkbox/Radio/Switch/Combobox 等）、原生 RichText 对话折叠/共享 `trel_render_html::highlight` 代码高亮与 `StreamingMarkdownCache` 增量流式消费（虚拟化 `List` + `RichText` 聊天示例/测试/基准）、GPUI 内置 AccessKit 接入（保留语义层级的 `a11y_synthetic_children` + `Window::on_a11y_action`，Focus 驱动真实焦点、SetValue 更新本地草稿并上报，`tests/a11y_integration.rs`）、可选快捷键注册表（`shortcuts`）与布局尺寸/偏移/滚动条占位/文本省略与链接样式、CompiledProps typed 消费与 HiDPI 发丝线；Windows/macOS/Linux 平台原语分别位于 `trel-platform-windows`/`trel-platform-macos`/`trel-platform-linux`。它独立于 HTML 预览与 `trel` 门面 crate，不改变现有 `trel` 的依赖与行为。GPUI 0.3.0 跟踪最新 stable（其依赖图当前需要 Rust 1.100+，高于工作区其余部分的 1.85 MSRV）。完整用法、迁移步骤与角色矩阵说明见 [NATIVE_RENDERER_GUIDE.md](NATIVE_RENDERER_GUIDE.md)，版本/兼容/MSRV 策略见 [VERSIONING.md](VERSIONING.md)，可运行基准见 [BENCHMARKS.md](BENCHMARKS.md)，可运行示例为 `cargo run -p trel-render-gpui --example hello`、接 `trel-runtime::Session` 的 `session_counter`、异步信号接入的 `async_host`/`opencode_sse_host`、看板拖拽 `board_drag`、流式聊天 `chat_stream` 与 macOS 平台宿主 `macos_host`（测试见 `runtime_integration.rs`、`input_contracts.rs`、`a11y_integration.rs`、`board_drag.rs`、`chat_stream.rs`、`opencode_sse_host.rs`）。

```rust
use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::{run, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo").child(
        Node::new("screen", Role::Screen, "Demo")
            .child(Node::new("title", Role::Heading, "Hello from GPUI"))
            .child(Node::new("body", Role::Text, "Native Trel rendering")),
    ),
);
run(tree, RenderOptions::default().title("Trel Demo").size(960.0, 640.0));
```

在已有 GPUI `App` 中可调用 `trel_render_gpui::open_window(cx, tree, options)`（或多窗口辅助 `WindowManager` / `open_window_with_config` + `save_state`/`load_state` JSON 状态持久化与 `install_close_autosave` 关闭前自动保存），或直接使用实现 `Render` 的 `TrelView`（`TrelView::set_tree` 更新语义树并重绘）。`RenderOptions::theme(Theme)` 接收自定义 `trel-theme` 主题，`color_scheme(ColorScheme::Dark)` 切换暗色 token；`on_action(...)` 在声明的动作（如 `Action::Click`）触发时收到 `ActionEvent { node_id, role, action, arg }`（`arg` 在带参数的 AccessKit/值动作中填充，否则为 `None`，可直接传给 `Session::act(node_id, action, arg.as_deref())`）；`RenderOptions::submit_on_enter(true)` 开启 Enter 提交语义（`TextInput`/`Textarea` 等按 Enter 发 `Action::Press`/`Click`、`Textarea` 支持 Shift+Enter 换行，IME 组合期间不提交）；`on_text_change(...)` 在可编辑输入框草稿变化时收到 `TextChangeEvent { node_id, text, composing }`；`on_value_change(...)` 接收 Slider/Pagination/DatePicker/Calendar/Scrollbar/Rating/Carousel/ColorPicker/Combobox 及 Checkbox/Radio/Switch 本地预览的值变化（`ValueChangeEvent`），`on_drag_drop(...)` 接收结构化 `DragDropEvent`（可 `to_payload`/`to_host_event` 转为核心模型），`on_host_event`/`forward_drag_drop_to_host_event(...)` 直接接收 `HostEvent::Drag`（含多选 `selected_ids`），`on_toast_dismiss(...)` 接收超时 Toast 事件，`on_files_dropped(...)` 接收外部文件拖放路径并同步到 Upload 本地文件列表（宿主也可从 `OleFileDropTarget`/`TrelView::handle_external_files` 注入 OLE 拖入路径，或用 `RenderOptions::ole_drop(true)` 让渲染器在 Windows 窗口 HWND 上自动尝试注册 OLE 目标并把队列 drain 到同一路径，`TrelView::ole_drop_status()` 报告状态）；`WindowConfig` 的 `always_on_top`/`hide_on_blur` 在 Windows 通过 GPUI 窗口 HWND 的真实 Win32 API 应用、在 macOS 通过 AppKit `NSWindow`（`setLevel:`/`orderFrontRegardless`/`orderOut:`/`hidesOnDeactivate`）应用（`TrelView`/`WindowManager` 的 `set_always_on_top`/`set_skip_taskbar`/`set_hide_on_blur`/`set_window_visible`/`window_style` 可在运行时调整；`skip_taskbar` 在 macOS 返回 `Unsupported`）；拖出可用 `trel_platform_windows::begin_file_drag`/`begin_text_drag` 或 `trel_render_gpui::native` 包装；渲染器从不改写语义树，宿主更新模型后调用 `TrelView::set_tree`。`TrelView::text_value` / `control_value` / `control_checked` / `control_expanded` / `uploaded_files` / `chat_fold_open` / `rich_cache_stats` / `focused_node_id` / `tree` / `virtual_stats` / `node_bounds` 提供本地草稿、预览值/勾选/展开、Upload 文件、对话折叠、RichText 增量解析统计、当前焦点、虚拟列表窗口统计与节点边界查询。`set_shortcuts`/`bind_shortcut`/`set_on_shortcut` 安装可选快捷键；`RenderOptions::hover_card_leave_delay` / `leave-delay=N` 配置 HoverCard 离开宽限；`RenderOptions::kinetic_scroll(true)` / 节点 `kinetic-scroll` 可选启用动能惯性滚动（默认关闭）；`allow_local_images(true)` 显式允许通过 GPUI 图片缓存加载本地图片文件；`reduced_motion(true)` / GPUI `App::reduce_motion()` 跳过非必要动画。

字体族来自主题 `--font-display` / `--font-body` / `--font-mono`，并始终追加 CJK 回退：`Noto Sans SC`、`Noto Sans CJK SC`，在 Windows 追加 `Microsoft YaHei`（macOS 追加 `PingFang SC`）。宿主可通过 `RenderOptions::font_dir(path)` / `register_font_file(path)` / `font_from_bytes(name, bytes, weight, style)` / `register_font_asset(asset)` 注册本地 `.ttf/.otf/.ttc` 字体（`open_window`/`run`/`open_window_with_config` 自动注册，`TrelView::font_registration()` 可查注册与告警；也可直接调用 `fonts::register_font_file(cx, path)` / `register_font_dir` / `register_font_assets`）；校验拒绝非允许扩展名、符号链接、非普通文件、单文件 >32 MiB、目录 >32 文件或合计 >128 MiB、非法 TTF/OTF/TTC 容器，并以结构化 `FontError`（文件/参数错误）与 `FontWarning`（目录跳过项/重复数据）报告，不打包也不联网下载字体。文本整形/双向/换行由 GPUI 平台文本栈负责：Windows DirectWrite `IDWriteTextLayout`、Linux `cosmic-text 0.19` + `harfrust 0.5.2` + `unicode-bidi 0.3.18` + `unicode-linebreak 0.1.5`、macOS CoreText `CTLine`，GPUI 行包装使用 `icu_segmenter`；Windows 真实平台测试（`tests/font_shaping.rs`）验证 CJK 换行、阿拉伯/希伯来/拉丁/CJK 混合 bidi 视觉重排、emoji/ZWJ、normal/bold/italic face 解析与系统字体文件注册（非 Windows 或后端不可用时跳过）。边界：未暴露显式 RTL 段落方向/对齐；编辑器光标移动/删除仍是逻辑字素顺序（无视觉顺序 bidi 光标导航、多光标或富文本编辑）。类型比例、状态视觉与角色参数（Grid cols/gap、Padding 简写、Stack 对齐、Scroll 上限、Progress 百分比、Tag/Badge/Avatar 变体等）与 HTML 预览默认值保持一致。

**角色支持矩阵**（`SUPPORTED_ROLES` / `RenderKind`，共 94 个；`RenderKind::Fallback` 仅为未来未知角色保留通用虚线容器，当前 `fallback_roles()` 为空；`trel-contract-tests` 会校验 94 个 `Role` 的 schema/HTML/GPUI 分发覆盖与主题 token 一致性）：

| 分类 | 已原生渲染的 Role |
|---|---|
| 页面骨架与布局 | `Window`、`Screen`、`Toolbar`、`Row`、`Stack`、`Grid`、`Wrap`、`Padding`、`Spacer`、`Scroll`、`Separator`、`Positioned`、`Scaffold` |
| 文本与状态 | `Text`、`Heading`、`Status`、`Banner`、`Empty`、`RichText`、`CodeViewer`、`Statistic`、`Timeline`、`Breadcrumb` |
| 操作与输入 | `Button`、`IconButton`、`TextInput`、`Textarea`、`Search`、`NumberInput`、`MaskedInput`、`OtpInput`、`TagInput`、`Checkbox`、`Radio`、`Switch`、`Slider`、`Rating`、`ColorPicker`、`Chip`、`Upload` |
| 选择与导航 | `Combobox`、`MultiSelect`、`SegmentedButton`、`DatePicker`、`Calendar`、`TimePicker`、`Pagination`、`Carousel`、`TabList`、`Tab`、`TabPanel`、`AppBar`、`NavigationBar`、`NavigationRail`、`NavigationDrawer`、`TreeView`、`Stepper`、`ExpansionTile` |
| 展示与媒体 | `Tag`、`Avatar`、`Progress`、`Spinner`、`Skeleton`、`Card`、`Badge`、`Icon`、`Image`、`LoadingOverlay`、`RefreshIndicator`、`Chart`、`Heatmap`、`Map`、`WebView`、`Video`、`Canvas` |
| 数据 | `List`、`ListItem`、`Table`、`ColumnHeader`、`Cell`、`Scrollbar` |
| 浮层与表单 | `Dialog`、`Drawer`、`BottomSheet`、`ConfirmDialog`、`CommandPalette`、`Toast`、`Tooltip`、`PopupMenu`、`ContextMenu`、`Popover`、`HoverCard`、`Form`、`FormField` |

状态与边界：

- 原生可编辑 `TextInput`/`Textarea`/`Search`/`NumberInput`/`MaskedInput`/`OtpInput`/`TagInput`：光标/选区（点击、Shift 点击、拖选、双击选词、三击选行）、键盘编辑（方向/Home/End/按词移动、`Cmd+←/→` 行首行尾、`Cmd+↑/↓` 文档首尾、`Cmd+Backspace/Delete` 行删、`Option+Backspace/Delete` 删词、按 UAX #29 扩展字素簇移动与删除、Enter、撤销/重做）、剪贴板复制/剪切/粘贴、密码遮罩、`max-length`（含 MaskedInput 掩码容量与 OtpInput `length`）、`RenderOptions::submit_on_enter(true)` 的 Enter 提交（Textarea Shift+Enter 换行、IME 组合守卫），以及通过 GPUI `EntityInputHandler` 接入的 IME composition/preedit（标记区间下划线、UTF-16 范围转换与 `bounds_for_range` 候选窗光标定位，Windows 上经 `trel_platform_windows::ime_caret_bounds`/`set_ime_caret_from_bounds` 把逻辑 bounds 适配到 IMM32 组合/候选窗，macOS 由 GPUI `NSTextInputClient::firstRectForCharacterRange` 使用同一 bounds 定位候选窗）。草稿变化通过 `on_text_change` 上报，渲染器不修改语义树；禁用输入不可聚焦且不接受编辑，只读输入可聚焦但不接受编辑；`TagInput` 在输入框上方以 chip 展示逗号分隔标签。
- 焦点与键盘：基于语义树确定 Tab 顺序（跳过禁用、隐藏、已关闭与未选中的 TabPanel），`Tab`/`Shift-Tab` 遍历，`Escape` 关闭最上层浮层或失焦，`Enter`/`Space` 按角色首选动作激活；模态角色（Dialog/Drawer/BottomSheet/ConfirmDialog/CommandPalette）捕获焦点并在关闭/宿主移除后恢复；菜单/列表/标签页支持方向键与 Home/End roving 导航；菜单键盘可 Right/Enter/Space 进入级联子菜单并聚焦首项、Left 关闭返回父项、在当前子菜单内 roving，并支持前缀 typeahead（重复单字符循环匹配）；焦点环使用主题焦点 token。
- 浮层与表单：Dialog/ConfirmDialog/Drawer/BottomSheet 带遮罩、焦点陷阱、Escape/点击遮罩/取消按钮关闭与焦点恢复；PopupMenu/ContextMenu/Popover/HoverCard/Tooltip 使用 GPUI 锚点定位（翻转与视口边距 clamp）、点击外部/Escape 关闭，菜单/命令面板支持导航与键盘激活；右键可打开节点或祖先容器挂载的 `ContextMenu`（含 `expanded=false` 的本地打开，锚定在指针位置），菜单项带子项时作为级联子菜单（悬停/点击展开，Escape 先关子菜单，键盘进入/退出与 typeahead，最多 3 层）；`HoverCard` 支持挂载触发/延迟显示与可配置离开宽限期（`leave-delay=N` 或 `RenderOptions::hover_card_leave_delay`，鼠标进入卡片保持可见），`Toast` 右下角堆叠显示最新 5 条并支持可选自动消失计时（`timeout=N` 或 `RenderOptions::toast_auto_dismiss`，悬停暂停倒计时，宿主通过 `on_toast_dismiss` 或保留的语义树回收）；CommandPalette 支持本地过滤、方向键选择、Enter 执行与 Escape 先清空查询再关闭；TabList/Tab/TabPanel、Combobox（触发循环/选项选择本地预览并上报 value/action）、Checkbox/Radio/Switch（本地预览切换并上报）、ExpansionTile/TreeView（本地展开预览）与 Form/FormField 原生渲染；RichText 的 reasoning/tool_call/file_patch 折叠块支持点击本地展开/收起，围栏代码/补丁块复用 `trel_render_html::highlight`，并通过 `StreamingMarkdownCache` 增量消费追加的 `value` 文本。
- 虚拟滚动：`List` 与 `Table` 在达到阈值（默认 80 行）或声明 `virtual` 时只渲染可见行 + `overscan`，`VirtualListModel` 以估算行高 + 布局探测回填实测高度并支持滚动锚定与粘底（`stick-bottom`）；`Table` 支持表头/单元格/斑马行/分页切片；默认滚动惯性仍交给 GPUI 平台/触控板，`RenderOptions::kinetic_scroll(true)` 或节点 `kinetic-scroll` 可选启用纯模型 `KineticScroll`（速度/摩擦沉降/边界夹紧，定时器推进直到沉降，`scroll_node_to` 停止惯性）。
- 动画与主题动效：`--motion-duration-fast/base`、弹性参数与 `--ease` cubic-bezier 已解析并接入模态/浮层/Toast 入场、按钮 `pressed` 反馈、Spinner/RefreshIndicator 与不确定/圆形 Progress 脉冲动画；纯函数 `animation` 模块提供缓动/弹簧/减少动态测试、可取消/可重定向 `AnimationController`（eased/spring、从当前值 retarget、cancel 冻结、reduced-motion 直跳）及可复用交互过渡图（`InteractionGraph`/`interaction_graph`/`InteractionTransition`：disabled > pressed > hover > focus > normal 优先级、主题 fast 动效颜色/透明度插值、运行中重定向从当前显示色续接、减少动态直跳目标），并接入按钮/图标按钮/卡片/输入的状态色；`reduced_motion`/`App::reduce_motion()` 下动画解析为终态（或循环的起始静态态）。`[css]` / `[component.<key>]` 与远程/打包字体仍仅用于 HTML/宿主 GPUI 字体注册边界；全角色逐元素持久动效接线仍为增量工作。
- 拖拽：指针拖拽状态机使用声明 `Action::Drag` 的启用节点作为源、卡片/列表项/行/网格/列表/列头/单元格/Upload 边界作为目标，跨过阈值后高亮目标并将结构化载荷（源/目标 id 与角色、父节点 id、兄弟索引、单字符串 payload、源选中时同父级已选可拖拽兄弟 `selected_ids`）交给 `on_drag_drop`；`DragDropEvent::to_payload`/`to_host_event`/`action_arg` 可转为核心 `DragPayload`/`HostEvent::Drag`/`Action::Drag` 参数，`RenderOptions::on_host_event`（别名 `forward_drag_drop_to_host_event`）直接转发 `HostEvent::Drag { phase: Drop }`；宿主负责重排/跨列移动并更新树，渲染器不改写语义树；`Action::Drag` 仍是单字符串载荷，跨窗口/OS 拖出为宿主/平台边界；Windows 提供最小 OLE 拖出源 helper（`begin_file_drag`/`begin_text_drag`，`CF_HDROP`/`CF_UNICODETEXT` + `IDataObject` + `DoDragDrop`，需 STA 桌面会话/消息泵，交互拖出不在 headless 自动化范围，渲染器不会自动从指针拖拽发起）。
- 图标改为内联 SVG 经 GPUI `svg()` 渲染（无需外部 SVG 资源，未知名称回退中性三角形）；`Image` 默认仍为带 alt 文本的占位框，只有 `allow_local_images(true)` 时才加载本地路径，远程 URL/data URI 永不加载，失败回退占位框。`RichText` 复用公开 Markdown 结构化模型并用 `StreamingMarkdownCache` 增量喂入（`TrelView::rich_cache_stats` 可查），`CodeViewer` 提供基础关键字/字符串/注释/数字高亮与 diff 行样式。
- 多窗口、文件与无障碍：`WindowManager`/`WindowConfig` 包装 GPUI 0.3 的标题、尺寸、最小尺寸、位置、可缩放/移动/聚焦/显示标志、激活与关闭；`WindowManager::save_state(cx, path)` / `load_state(path)` 提供版本化 JSON 状态持久化（≤64 窗口、≤256 KiB、拒绝 `..`/目录/符号链接、同目录原子写入）与 `SavedWindowState::to_window_config` 恢复；`install_close_autosave(cx, path)` 通过 `Window::on_window_should_close` 在受管窗口关闭前自动保存（之后打开的窗口同样注册）；GPUI 0.3 `WindowOptions` 仍没有置顶/跳过任务栏/失焦隐藏字段，渲染器通过 `raw-window-handle` 取得平台句柄：Windows 用 `trel-platform-windows::window_style` 的真实 Win32 API（`SetWindowPos`/`SetWindowLongPtrW`/`ShowWindow`），macOS 用 `trel-platform-macos::window_style`（`NSWindow.setLevel:`/`orderFrontRegardless`/`orderOut:`/`hidesOnDeactivate`），配合 GPUI 激活观察器失焦隐藏并在重新激活时重应用置顶；`skip_taskbar` 在 macOS 返回 `Unsupported`（Dock 图标是应用级策略）。`WindowConfig::flags()`/`WindowFlags` 暴露标志，`TrelView`/`WindowManager` 提供运行时方法。其他目标返回 `Unsupported`，GPUI mock 平台无原生句柄返回 `Unavailable`/`NoWindowHandle`；隐藏窗口 Win32 辅助与 macOS 平台原语有真实/自动化测试，真实 GPUI 窗口效果仍需桌面会话验证。`files::pick_files` / `pick_files_with_app` 包装原生文件对话框；外部文件拖入通过 `on_files_dropped` 接收路径并同步到 Upload 本地记录（按 `accept` 过滤，`TrelView::uploaded_files` 可查），渲染器本身不做文件 I/O；`RenderOptions::ole_drop(true)` 在 Windows 上自动尝试注册 OLE 目标（`ole::OleFileDropTarget` + `OleDropQueue`）并在渲染时把队列 drain 到 `handle_external_files`，`TrelView::ole_drop_status()` 报告 `AlreadyRegistered` 等情况（GPUI 0.3 真实 Windows 窗口自身已注册 `IDropTarget`，文件拖入走 GPUI `on_drop`）；宿主也可手动用 `OleFileDropTarget::register(hwnd)`/`attach_ole_drop(hwnd)`/`drain_ole_drops`。无障碍已接入 GPUI 0.3 内置 AccessKit：`TrelView` 在 `window.is_a11y_active()` 时把语义树节点作为根容器的合成子节点（`a11y_synthetic_children`，稳定 `NodeId`、角色/标签/值/状态/物理像素 bounds）发布，并通过 `window.on_a11y_action` 把 AccessKit 的 Click/Focus/SetValue 请求映射回 `ActionEvent`/`on_action`（`accessibility::synthetic_children` / `synthetic_actions` 可复用）；GPUI 在 macOS/Windows/Linux 自带的平台适配器负责系统侧桥接。`accessibility::build_tree` / `build_tree_with_bounds` 仍提供纯 `trel-platform-windows` 映射供非 GPUI 宿主或测试使用（`UiaBridge::new/update/update_focus/handle_wm_getobject` 仅保留给不走 GPUI 适配器的 Windows 宿主）。`shortcuts` 提供可选快捷键注册表并在 `TrelView` 上可安装。
- 布局、文本与占位：`Positioned` 支持对齐标志与 `left/right/top/bottom`（或 `x`/`y`）像素/百分比偏移；容器/卡片/`Positioned` 支持 `w/h/min-w/min-h/max-w/max-h` 像素或百分比约束；原生布局/组件/覆盖层/虚拟滚动 props 统一通过 `CompiledProps` typed 视图消费；`layout::hairline_px`/`snap_device_pixel` 提供 HiDPI 1 物理像素发丝线与像素对齐（`Separator` 使用窗口缩放因子）；`Scroll` 绘制轻量滚动条占位（`no-scrollbar`/`hide-scrollbar` 关闭）；`Text` 支持 `truncate`/`ellipsis`/`ellipsis=N`/`max-chars=N` 与 `link`/`href`/`url` 下划线强调色视觉样式（不打开 URL）。`Map`/`WebView`/`Video`/`Canvas` 为安全占位：WebView 仅展示显式 http(s) URL、Video 按媒体 allowlist 展示但不播放，均不访问网络。
- 测试使用 `gpui::TestAppContext` / `VisualTestContext` mock 平台与 `tests/support/mod.rs` 的 `Driver`：布局/绘制、点击/键盘、剪贴板、焦点陷阱/恢复、模态/菜单/级联子菜单（含键盘进入子菜单与 typeahead）/标签页/命令面板、IME handler、滚动事件、虚拟列表/表格窗口化（5000 行仅渲染可见区域）与可选动能惯性滚动、拖拽状态机与载荷（含 `DragPayload`/`HostEvent` 桥与多选 `selected_ids`）、右键 ContextMenu、HoverCard 延迟/离开宽限、Toast 自动消失/悬停暂停、滑块/分页/评分/轮播/颜色/复选框等值回调、原生 RichText 对话折叠与 `StreamingMarkdownCache` 增量统计、Upload 外部文件落盘接入、快捷键分发、百分比/最大尺寸与 Positioned 偏移布局、外部文件拖放与本地图片路径分类及 `ole` 纯转换/队列/状态分类与 mock 无 HWND 错误路径；`tests/interaction_driver.rs` 额外覆盖拖拽阈值/取消/重排/多选/宿主事件桥、滚轮 Pixels/Lines/夹紧/默认无内置惯性与可选动能惯性沉降、roving 键盘导航/焦点陷阱、菜单键盘子菜单/typeahead、IME UTF-16 代理对/标记/失焦取消/提交、ContextMenu 关闭与键盘动作、Upload 外部文件 Entered/Pending/Submit/Exited 与 `pick_files`；另有确定性 **CPU 软件回退快照**（`trel_render_gpui::snapshot`：整数几何 paint-list + CPU 光栅化 + crate 内 PNG 编码/SHA-256，`tests/snapshots/` 5 张 golden PNG 与 `manifest.txt`，`examples/snapshots.rs`/`UPDATE_SNAPSHOTS=1` 重生成；固定 5x7 ASCII 点阵与 7x7 CJK 占位块，非 GPUI 场景/GPU 帧捕获）。GPUI 0.3.0 在 Windows 无 `PlatformHeadlessRenderer`，没有真实 GPU/离屏像素帧快照，也没有真实操作系统 IME 候选窗/交互式拖拽 e2e；`trel-platform-windows` 的 Windows 隐藏窗口测试真实覆盖 Win32 窗口置顶/无任务栏/可见性、OLE `FileDropTarget` 注册/撤销与 `CF_HDROP`/`CF_UNICODETEXT` `IDataObject`/拖出编码及 IME bounds 适配，非 Windows 目标经交叉 `cargo check` 验证。Windows CI 的 `native-render-windows` 作业在 `windows-latest` 上以 `UPDATE_SNAPSHOTS=0`、headless mock platform 分步运行 mock-platform/交互测试、`interaction_driver`、软件快照 golden 校验、`trel-contract-tests` 与 `trel-bench --quick --only native` 冒烟（不创建 GPU 设备/真实窗口，不宣称 GPU 像素渲染）。
- 完整原生文本整形（换行/双向文本）、多光标/富文本编辑、真实 OS IME 候选窗/完整 TSF 文本服务与桌面验证（现提供 IMM32 组合字体/结果串/候选列表/开关/转换辅助、`ImeSession` 组合状态机与最小 `TsfSession` 线程/文档上下文探针）、GPU/PNG 像素帧捕获、交互式 OLE 拖出（`DoDragDrop` 需 STA 桌面会话与消息泵，仅提供 helper 与纯/`IDataObject` 测试）、WinRT toast 真实桌面点击端到端验证（现提供 `INotificationActivationCallback` COM 激活器/`IClassFactory` 本地注册、HKCU AUMID/CLSID 注册与 RAII 清理、参数解析与有界队列；Explorer 跨进程点击仍属桌面手工/e2e）、全角色逐元素持久动画、真实 GPUI 窗口 OS 置顶/失焦隐藏的桌面端到端验证（有 `#[ignore]` 手工桌面测试与真实隐藏窗口自动化测试，后台/CI 会话不保证可创建窗口）；无障碍已改接 GPUI 内置 AccessKit（见上），剩余平台/桌面验证边界不变；`trel_render_gpui::is_supported(role)` / `supported_roles()` / `fallback_roles()` 可查询覆盖（当前 94/94，fallback 为空）。

## 工作区结构

| crate | 职责 |
|---|---|
| `trel` | 门面 crate：`trel::prelude::*`、`trel::render_html`、`trel::theme`、`trel::test`、`trel::proto`、`trel::components`、`trel::props`、`#[trel::test]` |
| `trel-core` | `Uuid`、`Date`、`Action`、`Node`/`Role`/`NodeState`/`Origin` 语义树、`TreePatch`/`NodePatch` 增量补丁协议、`IntentSpec`、`Effect`、`TransitionOutcome`、`UserError`、94 角色组件 schema/校验、`CompiledProps` typed props 与类型化构建器 |
| `trel-theme` | 设计 token TOML 模型（完整主题 / `extends = "light"` 覆盖与校验、`[dark.*]` 暗色覆盖、`[css]` 变量与 `[component.<key>]` 安全覆盖）、Geist Light/dark token 与 CSS 变量 |
| `trel-render-html` | 语义树 → 自包含 HTML/CSS 渲染器（含交互脚本、可选 `submit_on_enter` Enter 提交/IME 守卫、公开结构化 Markdown 模型/流式增量 API/近似语法高亮/聊天折叠块与组件画廊示例） |
| `trel-render-gpui` | 实验性 T0/T1/T2 原生 GPUI 渲染器：主题 token 桥接、字体 CJK 回退、全部 94 个 Role 专用渲染（Map/WebView/Video/Canvas 为安全占位；原生文本编辑/IME/UAX #29 字素簇、焦点/模态陷阱、浮层/表单/标签页/级联子菜单、RichText 对话折叠与共享高亮、图表/热力图/日历/树/步骤/时间线/轮播/评分/配色/上传/导航/脚手架）、布局约束/Positioned 偏移/滚动条占位、交互过渡图、虚拟滚动列表/表格、拖拽状态机、多窗口辅助与 JSON 状态持久化/Windows 与 macOS 窗口标志（置顶/无任务栏或可见性/失焦隐藏）与可选 OLE 自动拖入/拖出 helper、文件对话框/Upload 外部拖放接入、GPUI 内置 AccessKit 层级合成子节点与动作映射（Focus 驱动真实焦点、SetValue 更新本地草稿/值预览，`tests/a11y_integration.rs`）、可选快捷键注册表、Enter 提交语义与 IME 组合守卫、macOS 风格行/文档编辑键位、内联 SVG 图标、可选本地图片、确定性 CPU 软件回退快照（`snapshot` 模块 + `tests/snapshots/` PNG/SHA-256 golden + `examples/snapshots.rs`）、mock-platform 交互驱动（`tests/support/mod.rs`）、`Session` → `TrelView` → `Session::act` 端到端测试（`tests/runtime_integration.rs`，dev-dependency 仅 `trel-runtime`）、流式聊天测试/示例/基准（`tests/chat_stream.rs`、`examples/chat_stream.rs`、`trel-bench -- --quick --only chat`，含 RSS 统计）、看板拖拽 recipe（`tests/board_drag.rs`、`examples/board_drag.rs`）、真实 tokio/OpenCode SSE 示例与集成测试（`examples/opencode_sse_host.rs`、`examples/support/opencode_sse.rs`、`tests/opencode_sse_host.rs`）、macOS 平台宿主示例（`examples/macos_host.rs`）与 feature `gpu-snapshot` 真实 GPUI 无头 GPU 快照（Linux wgpu / macOS Metal；Windows 不可用）测试（需要 Rust 1.100+）；含 `examples/hello.rs`、`examples/session_counter.rs`、`examples/async_host.rs`、`examples/opencode_sse_host.rs`、`examples/board_drag.rs`、`examples/chat_stream.rs`、`examples/macos_host.rs` |
| `trel-platform-windows` | Windows 平台集成原语：托盘图标/菜单、全局快捷键、单实例与激活转发（`WM_COPYDATA` + 可选命名管道）、通知（托盘气泡 + WinRT toast 展示/点击激活 COM 激活器 + HKCU AUMID/CLSID 注册）/闪烁/任务栏进度、DPI/深色标题栏、窗口置顶/无任务栏/可见性/样式查询（`window_style`）、IME 定位/通知/组合串/字体/结果串/候选列表/开关辅助、`ImeSession` 组合状态机、最小 TSF 线程/文档上下文探针（`TsfSession`）与逻辑 bounds 适配器、OLE 文件拖入（`IDropTarget`/`CF_HDROP`）与最小 OLE 拖出源（`drag_source`：`CF_HDROP`/`CF_UNICODETEXT` + `IDataObject`/`IDropSource`/`DoDragDrop`）、打开/保存文件对话框（`IFileOpenDialog`/`IFileSaveDialog`）、语义树→AccessKit 映射与 Windows UIA 桥接；非 Windows 目标为可编译的 Unsupported 桩 |
| `trel-platform-macos` | macOS 平台集成原语（独立 workspace crate，非 macOS 编译为 `Unsupported` 桩）：`window_style`（`NSWindow.setLevel:` 置顶、`orderFrontRegardless`/`orderOut:` 可见性、`hidesOnDeactivate` 失焦隐藏；`set_skip_taskbar` 返回 `Unsupported`）、Dock badge/attention、`NSStatusItem` 托盘/菜单（`Tray`/`TrayMenuEntry`/`TrayEvent`）、`UNUserNotificationCenter` 本地通知校验/展示与可选点击激活 delegate（`NotificationActivation` 队列/回调）、GPUI 安全的 Dock reopen 观察器（`install_reopen_observer`/`ReopenEvent`）、Carbon 全局快捷键解析/注册/事件队列、`flock`+Unix socket 单实例与激活转发、Security framework 钥匙串 `SecItem*`、`.app` bundle 字体路径 helper；AppKit 调用非主线程返回 `Unavailable`；`cargo test -p trel-platform-macos --locked` |
| `trel-platform-linux` | Linux 平台集成原语（独立 workspace crate，零依赖；非 Linux 为可编译 `Unsupported` 桩）：`SingleInstance`（真实 `flock`+Unix socket 激活转发）、`window_style`（EWMH `wmctrl`/`xprop` 桥接置顶/跳过任务栏/可见性）、FreeDesktop 通知（`notify-send`）、`secret-tool` 密钥存储桥、XDG 路径/资源字体目录、`Hotkey` 解析与 `Tray` 模型/事件队列；明确边界：Linux 全局快捷键管理器与 StatusNotifierItem 托盘后端仍为 `Unsupported`/后续平台工作 |
| `trel-contract-tests` | HTML/native 共享契约一致性集成测试（94 Role schema/分发/HTML 覆盖、主题 token 在 `trel-theme` → HTML CSS 变量 → GPUI `ResolvedTheme` 的 light/dark 一致性；需要 Rust 1.100+） |
| `trel-bench` | `std::time` 基准二进制 `trel-bench`：启动/GPUI 上下文、运行时转移与流式批次、大列表 diff/observe、HTML 渲染、GPUI mock-platform 帧绘制（需要 Rust 1.100+，用法见 [BENCHMARKS.md](BENCHMARKS.md)） |
| `trel-spec` | `app.toml` 事实模型、校验诊断（`TREL-SPEC-*`）、`trel explain` 规则表 |
| `trel-codegen` | 规格 → 可读 Rust 代码、能力清单、默认测试、规格指纹；sqlite 规格额外生成 `store.rs` 与存储钩子 |
| `trel-store` | 存储抽象 `Store`、`MemoryStore`、`StoreConfig`/`StoreError` 与项目相对存储路径校验/解析（`TREL_STORE_PATH` 覆盖） |
| `trel-store-sqlite` | SQLite 持久化后端（`rusqlite` bundled、`SqliteStore`、`open_store`） |
| `trel-runtime` | 对象安全 `App` trait、确定性 `Session`、虚拟时钟、Timer/Signal 效果、undo/redo、确定性检查点（`SessionCheckpoint`）、事件日志、观察 diff、状态查询 |
| `trel-test` / `trel-macros` | `TestApp` 无头测试驱动（含 `redo`/`signal`/checkpoint）、语义快照、`#[trel::test]` |
| `trel-proto` | 本机逐行 JSON 会话协议（Unix domain socket；Windows 回环 TCP；每会话 token；含 `redo`/`signal`/`checkpoint`/`restore`） |
| `trel-cli` | `trel` 二进制：`new/gen/check/test/bless/run/describe/tree/act/invoke/observe/expect/trace/wait/undo/redo/signal/checkpoint/restore/stop/preview/explain/catalog/docs` |
| `examples/tasks` | Tasks 示例应用（`store = "memory"`）：`table` + `form` 模式、`rules::seed_tasks` / `rules::clean_draft` 钩子、测试与 `previews/` |
| `examples/tasks-sqlite` | Tasks 持久化示例（`store = "sqlite"`、`store_path = "data/tasks.sqlite3"`）：生成存储钩子与跨重启 CRUD/undo/redo 集成测试 |

## 开发与测试

```bash
cargo test --workspace                # 全量测试（spec、codegen、runtime、渲染器、主题、示例）

# 重新生成组件画廊 / Drawer 预览
cargo run -p trel-render-html --example gallery -- examples/tasks/previews/components.html
cargo run -p trel-render-html --example gallery -- --drawer examples/tasks/previews/tasks-drawer.html

# 原生 GPUI mock-platform 测试与 HTML/native 契约一致性测试
cargo test -p trel-render-gpui --locked
cargo test -p trel-render-gpui --test interaction_driver --locked
cargo test -p trel-render-gpui --test snapshots --locked
cargo run -p trel-render-gpui --example snapshots --locked   # 校验软件快照 golden（不改写）
cargo test -p trel-contract-tests --locked

# 软件回退快照更新（先审阅 diff；仅 CPU 光栅化，不是 GPU 帧捕获）
UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked

# 真实 GPUI 无头 GPU 快照（仅 Linux wgpu / macOS Metal；需要 --features gpu-snapshot）
cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked
cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked
# 首次生成/审阅后更新真实 GPU golden（不带已提交 manifest 时 CI 自动生成并上传 artifact）：
UPDATE_GPU_SNAPSHOTS=1 cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked

# 性能基准（std::time，无额外基准框架依赖；用法与基线见 BENCHMARKS.md）
cargo run -p trel-bench --release -- --quick

# 在示例项目里走同一套门禁
cd examples/tasks
../../target/debug/trel check
../../target/debug/trel test
../../target/debug/trel bless          # 审阅后更新语义快照
```

## 当前状态与边界

- 组件库默认仍是**语义树 → HTML/CSS 的预览渲染层**（含 `--serve` 交互式会话驱动）；实验性的 `trel-render-gpui` 提供 T0/T1/T2 原生窗口/GPU 渲染与交互层（GPUI 0.3.0、94 个角色全部专用渲染、其中 Map/WebView/Video/Canvas 为安全占位；原生可编辑输入/IME 组合/预编辑路径与 UAX #29 字素簇导航、剪贴板/撤销重做、焦点遍历与模态陷阱/恢复、Dialog/Drawer/BottomSheet/ConfirmDialog/CommandPalette/Toast/PopupMenu/ContextMenu/Popover/HoverCard/Tooltip/Tabs/Combobox/Form/FormField、Banner/Empty/RichText（含本地对话折叠、共享高亮与 `StreamingMarkdownCache` 增量流式消费）/CodeViewer/Table/ColumnHeader/Cell/Slider/Search/MultiSelect/SegmentedButton/DatePicker/Calendar/TimePicker/Pagination/Rating/ColorPicker/Upload/树/步骤/时间线/轮播/图表/热力图/导航等、本地勾选/开关/下拉/展开预览、虚拟滚动列表/表格与粘底锚定及可选动能惯性滚动、布局尺寸/Positioned/滚动条占位/文本省略与链接样式、CompiledProps typed 消费与 HiDPI 发丝线、可取消/可重定向动画控制器与交互过渡图、指针拖拽状态机（`DragPayload`/`HostEvent::Drag` 转换、可选多选 `selected_ids`、OLE 适配桥）、主题动效/减少动画、级联子菜单（含键盘进入/退出与 typeahead）/HoverCard 离开宽限期/Toast 悬停暂停、多窗口辅助与 JSON 状态持久化/关闭前自动保存及 Windows/macOS 窗口标志（置顶/无任务栏或可见性/失焦隐藏）、可选 Windows OLE 拖入自动注册/手动桥与最小 OLE 拖出源 helper、IME 逻辑 bounds → IMM32 适配、文件对话框/Upload 外部文件拖放接入、GPUI 内置 AccessKit 层级合成子节点/动作映射（Focus 真实转移焦点、SetValue 更新本地草稿/值预览）与纯 AccessKit 投影辅助、可选快捷键注册表、内联 SVG 图标与可选本地图片；mock-platform 测试（含 `tests/support/mod.rs` 交互驱动）、Windows 隐藏窗口真实 Win32 平台原语测试、macOS/Linux 平台原语测试与确定性 CPU 软件回退快照（`snapshot` 模块 + `tests/snapshots/` golden，非 GPU 帧捕获、非 GPU 像素），macOS Metal 无头 GPU 快照已在安装 Metal Toolchain 的本机通过 `--update` 生成并二次校验 5 个 fixture，独立于 `trel` 门面且需要 Rust 1.100+；无障碍已改接 GPUI 内置 AccessKit）。完整原生文本整形（换行/双向）/多光标编辑、真实 OS IME 候选窗/交互式拖拽与 WinRT toast 点击激活、全角色逐元素持久动画、真实 GPUI 窗口置顶/失焦隐藏的桌面端到端验证、Linux 桌面托盘/全局快捷键后端（X11 `XGrabKey`/StatusNotifierItem D-Bus）与各平台真实屏幕阅读器手工 QA 仍属于后续独立里程碑/平台边界，不纳入 0.x HTML 预览层。macOS `.app` 打包/Developer ID 签名/公证流水线不在仓库内（需要 Apple 凭据与发布流程；本地/开发运行无需签名）。`preview` 支持 `--theme light|dark|auto`（默认 light；`dark` 启用主题暗色 token；`auto` 用 `prefers-color-scheme` 媒体查询同时输出两套）、`--theme-file <path>`（自定义主题覆盖 `app.theme`，同样只接受项目内相对 `.toml` 路径）、`--rtl`、`--lang` 与 `--submit-on-enter`（交互预览 Enter 提交，与原生 `RenderOptions::submit_on_enter` 语义一致，含 Textarea Shift+Enter 与 IME 守卫）；`app.toml` 的 `app.theme` 接受项目内相对 `.toml` 主题路径（内置 `design/tokens.toml` 或自定义；拒绝绝对路径、`..` 与逃逸符号链接，不可读/非法主题报 `TREL-SPEC-0013`）。主题可用 `[dark.*]` 覆盖暗色 token（未覆盖继承内置 dark），用 `[css]` 声明 `--trel-*` 自定义变量或用 `[component.<key>]` 做白名单组件级覆盖（暗色版本放 `[dark.css]` / `[dark.component.<key>]`）；渲染器内置样式表的颜色/阴影/遮罩/焦点环/间距（`gap`/`padding`/`margin` 走 `--space-*` 标度，含可选 `xxs`/`2xl`/`3xl`）与圆角均来自主题变量，仅保留 `transparent`、`currentColor`、`50%`/`999px` 形状常量、1px 级边框/光学微调与组件尺寸。预览页面默认完全自包含，不输出任何 Google Fonts 外链，字体依赖 `font` token 的系统回退栈。原生后端缺口与推进顺序见 [NATIVE_RENDERER_GAP.md](NATIVE_RENDERER_GAP.md)。
- 组件 props 仍以 `Node.description` 字符串保存（保证旧构造函数、JSON 与语义快照兼容）；`trel-core` 提供显式编译的 `CompiledProps` 与 typed 视图（`Node::compile_props` / `Role::compile_props` / `ComponentSchema::compile_props`），HTML 预览各渲染函数在入口编译一次并复用，非法 token 仍由 `diagnostics()`/严格渲染报告；原生 GPUI 渲染器布局/组件/覆盖层/虚拟滚动也已统一改用 `CompiledProps` typed/raw 访问器并保持行为与快照输出不变；`Node` 不新增缓存字段。
- `trel-platform-windows` 是独立的 Windows 平台集成原语 crate：托盘图标/上下文菜单（`Shell_NotifyIconW`/`TrackPopupMenuEx`、回调与消息轮询）、全局快捷键（`RegisterHotKey`/`UnregisterHotKey` 与 `WM_HOTKEY`）、单实例（命名互斥量 + 隐藏窗口 `WM_COPYDATA` 激活转发，RAII 释放；可选 `acquire_with_pipe`/`NamedPipeActivationServer` 命名管道传输与 `forward_activation_auto` 回退）、系统通知/窗口闪烁/任务栏进度（托盘气泡、`show_toast` WinRT toast 展示、WinRT 点击激活 `ToastActivator`/`ToastActivatorServer` 的 `INotificationActivationCallback` COM 回调与 `IClassFactory`/`CoRegisterClassObject` 本地服务器、`ToastActivationRegistration` + `register_toast_activation`/`query_toast_activation` HKCU `CLSID\{clsid}\LocalServer32` 与 `AppUserModelId\<AUMID>\CustomActivator` 注册/恢复清理、`parse_toast_activation_arguments` 参数解析与有界队列、`FlashWindowEx`、`ITaskbarList3`）、DPI 感知、深色标题栏/标题颜色、窗口置顶/无任务栏/可见性/样式查询（`window_style`：`SetWindowPos(HWND_TOPMOST/HWND_NOTOPMOST)`、`SetWindowLongPtrW(GWL_EXSTYLE, WS_EX_TOOLWINDOW/WS_EX_APPWINDOW)`、`ShowWindow`/`IsWindowVisible`）、IME 定位/候选窗/`ImmNotifyIME`/组合串与结果串读取/组合字体/候选列表/开关/转换辅助、`ImeSession` 组合状态机、纯 `WM_IME_*` 消息分类与逻辑 bounds 适配（`ime_caret_bounds`/`set_ime_caret_from_bounds`）、最小 TSF `TsfSession`（`ITfThreadMgr` 激活/停用、`ITfDocumentMgr`/`ITfContext`/`ITfContextView` 焦点文档与活动窗口查询）、OLE 文件拖入（`FileDropTarget`/`FileDropEvent`，`RegisterDragDrop` + `CF_HDROP` 解析 + RAII 注销，`IDropTarget` 方法直接合成 `IDataObject`/位置测试）与最小 OLE 拖出源（`drag_source`：`begin_file_drag`/`begin_text_drag` 的 `CF_HDROP`/`CF_UNICODETEXT` `IDataObject` + 默认 `IDropSource` + `DoDragDrop`，纯校验/编码与 `IDataObject::GetData` 测试）、打开/保存文件对话框（`show_open_dialog`/`show_save_dialog`，`IFileOpenDialog`/`IFileSaveDialog`，多选/过滤器/默认扩展名/取消与结构化错误），以及纯语义树→AccessKit 映射与 `accesskit_windows` UIA 桥接；非 Windows 目标可编译并返回 `ErrorKind::Unsupported`。明确边界：WinRT toast 的 `INotificationActivationCallback`/注册/参数解析/队列已有自动化覆盖，但 Explorer 跨进程真实点击激活需要桌面会话手工/端到端验证；命名管道仅在显式调用 `acquire_with_pipe`/`forward_activation_auto` 时使用，默认单实例 API 仍走 `WM_COPYDATA`；OLE 拖入仅处理 `CF_HDROP` 文件（复制语义），拖出源支持 `CF_HDROP` 文件列表与 `CF_UNICODETEXT` 但不支持虚拟文件/立即渲染拖拽图像，交互式 `DoDragDrop` 需 STA 桌面线程与消息泵且无法 headless 自动化；文件对话框与真实桌面 OLE 落盘只在真实桌面会话可用；IME 仍为 IMM32 辅助 + 最小 TSF 线程/上下文探针，不实现完整 TSF 文本服务、候选 UI 或组合编辑；macOS/Linux 平台实现见 `trel-platform-macos`/`trel-platform-linux`（Linux 托盘/全局快捷键仍为文档化边界；非目标平台仅提供返回 `Unsupported` 的可编译桩）。
- `trel-platform-macos` 是独立的 macOS 平台集成原语 crate（非 macOS 编译并返回 `Unsupported` 桩）：`window_style`（`NSWindow` 置顶/可见性/`hidesOnDeactivate`，AppKit 非主线程返回 `Unavailable`，`set_skip_taskbar` 为 `Unsupported`）、Dock badge/attention、`NSStatusItem` 托盘/菜单（`Tray`/`TrayConfig`/`TrayMenuEntry`/`TrayEvent`，有界事件队列/回调；主线程 AppKit）、`UNUserNotificationCenter` 通知校验/展示与显式 `install_notification_delegate` 点击激活队列（`NotificationActivation`）、GPUI 安全的 Dock reopen 观察器（`install_reopen_observer` 动态子类代理现有 `NSApplicationDelegate` 并转发原始实现，`ReopenEvent` 队列）、Carbon 全局快捷键解析/注册/事件队列（需宿主 run loop）、`flock` + Unix domain socket 单实例与激活转发、Security framework 钥匙串 `SecItem*`（环境不可用返回 `Unavailable`）、`.app` bundle 资源/字体路径 helper。`crates/trel-render-gpui/examples/macos_host.rs` 展示 GPUI 宿主接线。边界：真实通知 banner/点击投递需已打包签名的 `.app`，真实桌面托盘/通知/Carbon/窗口效果仍需桌面手工 QA；非 macOS 目标仅提供 `Unsupported` 桩并通过交叉 `cargo check` 验证。
- `trel-platform-linux` 是独立的 Linux 平台集成原语 crate（零依赖、可跨平台编译）：真实 `SingleInstance`（`flock` + Unix socket 激活转发）、EWMH `window_style`（`wmctrl`/`xprop` 桥接，X11/XWayland）、FreeDesktop 通知（`notify-send`）、`secret-tool` Secret Service 桥、XDG 路径/资源字体目录、可移植快捷键解析与托盘模型/事件队列；非 Linux 目标为 `Unsupported` 桩。边界：Linux 全局快捷键管理器（X11 `XGrabKey`/Wayland portal）与 StatusNotifierItem D-Bus 托盘后端尚未实现（API 返回明确 `Unsupported` 与 `backend_status()` 说明）；Linux 运行时行为需在 Linux 桌面/CI 验证（本机仅交叉 `cargo check`/clippy）。

- 规格生成器目前支持单个 `table` 屏 + 至多一个 `form` 对话框；默认 `store = "memory"` 保存在内存状态（生成输出与 `examples/tasks` 对照一致，并默认生成 `ViewCache` 增量视图代码）；`app.store = "sqlite"` 接入 `trel-store-sqlite`（`rusqlite` bundled）与安全项目相对 `store_path`（默认 `.trel/store.sqlite3`，`TREL_STORE_PATH` 可覆盖，非法值/逃逸符号链接报 `TREL-SPEC-0014`），`trel gen` 额外生成 `src/generated/store.rs` 与 `AppInit::store_config` / `App::load_from_store` / `App::save_to_store`，启动时加载并首次写入 `app.init` 种子、每次提交变更后事务替换集合并同步持久化，保存失败回滚内存状态；边界：仅持久化记录行（筛选/排序/选中/对话框/Toast 为瞬态），每次整集合替换、无行级增量/schema 迁移/加密/多写者协调，`TestApp::new` 保持纯内存；`confirm = "always"` 现已在运行时拦截 `invoke`（未确认返回 `confirm/required`，需 `trel invoke ... --confirm` / RPC `confirmed: true` / `TestApp::invoke_confirmed`），并新增 `confirm_dialog` 语义组件用于确认 UI；generated UI 自动编排确认弹窗与多屏路由栈属于后续平台里程碑。
- 运行时默认以 `Principal::admin()` 启动（`Session::launch` / `launch_as` 行为不变），可用 `Session::launch_with_principal` / `set_principal` 限制调用方；每个 intent 需要 `IntentSpec::required_capability()`（可选 `capability` 覆盖，否则为 intent 名；`app.toml` 可写可选 `capability`），缺失时返回 `forbidden`（details 含 `capability` / `intent` / `principal`），且权限检查先于确认检查。`confirm = "when_tainted"` 具备真实污点语义：`mark_tainted` 显式来源、`invoke_with_trust` 的不可信输入、或语义树中 `origin.trust` 为 `user_content` / `agent_output` 的节点都会使会话带污点，未确认返回 `confirm/required`（details 含 `confirm: "when_tainted"` 与 `taint_sources`），显式污点随 undo/redo 快照恢复，也随检查点保存/恢复。
- 运行时新增 **宿主信号与批处理**：`Effect::Signal { name, payload }` 让纯转移发出命名信号，运行时在同一命令链内回灌为 `HostEvent::Signal`（每次回灌各自记录 rev、日志与 diff，效果状态为 `dispatched`），单条命令最多 64 跳（`MAX_SIGNAL_HOPS`），超限返回结构化 `runtime/signal-loop` 并整体回滚状态/日志/revision；`OpReport.delta` 合并信号链中每一步（包括最后不再发信号的处理器）的 domain delta：仅 object delta 参与合并（`null`/数组等非 object delta 被忽略），同名数组按跳顺序追加、其他同名值后者覆盖，且领域 delta 永远不会覆盖语义树保留键 `added`/`removed`/`changed`。`wait()` 也是原子的：任何定时器处理器错误、信号回环或超过 1000 步的定时器级联都会完整恢复 `clock_ms`、定时器队列、app 状态、rev、日志与 undo/redo 栈并返回原错误（失败的 `wait()` 不丢定时器，可重试）。宿主也可用 `Session::signal(name, payload)`、RPC `signal` 或 `trel signal <name> '<json>'` 注入单个外部信号（名称 1..=128 非空白字符，信号转移不可撤销）；流式/高频事件可用 `Session::signal_batch(events)`（`SignalEvent`，RPC `signal_batch { events }`）一次提交 1..=256 条事件，按顺序分发给 `HostEvent::Signal`，整批只产生一次 rev、`view()`、树 diff、快照与 state hash 提交，启用日志时记录单条 `CommandRecord::SignalBatch`（result 为 `{"applied": N}`）；处理器发出的反馈信号仍按顺序在下一显式事件前回灌，整批反馈跳数合计上限 64，超限返回 `runtime/signal-loop`，任何处理器错误、非法信号名或回环都会原子回滚 app 状态、RNG、timers、effect/timer 计数器、rev、树、快照、日志、state hash 与 undo/redo 栈；批处理不可撤销且不清空 redo；返回 delta 合并全部处理器的 domain delta（与信号链相同：仅 object delta、同名数组追加、其余后者覆盖、`added`/`removed`/`changed` 保留树键受保护）与最终树 diff。单条 `signal` 的每次回灌各自 rev/日志/diff 语义保持不变。运行时仍是同步确定性状态机：Trel 只负责视图与同步交互，异步 I/O、后台任务与流式状态由宿主持有并通过 `signal`/`signal_batch` 注入外部结果，不存在内置异步 effect 或后台任务队列。**结构化宿主事件与热路径**：`HostEvent` 新增 `Drag { phase, payload }`、`Window { window }`、`TextComposition { composition }` 变体（旧 `timer_fired`/`signal` JSON 不变）；`Session::act_drag(phase, DragPayload)`/`drag_drop`、`window_event(WindowEvent)`、`text_composition(TextCompositionEvent)` 与通用 `host_event(HostEvent)` 校验源节点存在/启用且声明 `Action::Drag`、目标节点存在、数值有限、组合节点存在且启用等约束，产生不可撤销（保留 redo）的 `CommandRecord::HostEvent` 日志并交给 `App::on_event`；RPC 提供 `drag`/`window_event`/`text_composition`/`host_event`，CLI 提供 `trel drag`/`trel window-event`/`trel text-composition`，`trel catalog host_events` 与 `trel docs query events` 提供内嵌文档。运行时的 `App::transitions_are_atomic()` 契约让生成应用（以及手写应用）在非撤销、无 store 的转移上跳过完整快照，`App::state_hash()` 提供精确 hash 快路径，日志关闭时 `state_hash` 懒计算；`tree_diff` 使用单次前序遍历且空补丁复用原 `Arc`。**redo** 栈与 undo 栈对称（上限 64 帧，保存 app 快照、timers 与 taint），`Session::redo` / `TestApp::redo` / RPC `redo` / `trel redo` 恢复被撤销的操作并记 `CommandRecord::Redo`，任何新的可撤销操作清空 redo，空栈返回 `redo/empty`。**检查点**：`Session::export_checkpoint`/`export_checkpoint_compact`/`restore_checkpoint`/`from_checkpoint`/`from_checkpoint_as`/`from_checkpoint_with_principal`/`save_checkpoint`/`from_checkpoint_file`（及 `_as`/`_with_principal` 变体）与 `trel_proto` 的 `checkpoint { history? }` / `restore { checkpoint }` / 分块 `restore_begin`/`restore_chunk`/`restore_commit`/`restore_abort`、CLI `trel checkpoint [--out FILE] [--compact]` / `trel restore FILE` 保存并恢复确定性状态（seed、RNG、rev/clock、app 快照、timers、undo/redo、taint、日志、能力、树快照）。**检查点安全语义**：`restore_checkpoint`（RPC/CLI restore 与已有会话）永不采纳检查点声明的 `actor`/`principal`，始终保留接收会话当前身份；已有 taint 与检查点 taint 及恢复的 undo/redo 帧 taint 合并（去重），因此恢复或 undo 都不能清除目标会话已有污点；log/timers/snapshots/undo/redo 帧形状（标签、timer order、连续性、时间戳、effect id/状态、边界上限）都会被校验，且每个 undo/redo 帧快照必须能被当前应用 `restore` 才会原子提交。`from_checkpoint`/`from_checkpoint_file` 默认使用不携带任何能力的安全身份（`Actor::agent()` + 无能力 `checkpoint` principal），忽略文件声明的身份；需要特定身份（如受限会话）时调用方显式用 `from_checkpoint_with_principal`/`from_checkpoint_as`（文件对应 `_file_with_principal`/`_file_as`）；`TestApp::from_checkpoint` 与其 `TestApp::new` 一致使用 `Actor::test()` + admin。校验失败原子返回 `checkpoint/invalid`/`checkpoint/version`/`checkpoint/io`/`checkpoint/too-large`。**轻量配置与共享树**：`SessionConfig::default()` 与历史行为一致（256 树快照、10,000 日志、64 undo/redo）；`SessionConfig::lightweight()` 预设 8/256/16，可用 builder 调整或 `without_history()`/`without_log()`/`without_undo()` 禁用对应历史。构造入口包括 `Session::launch_with_config`/`launch_as_with_config`/`launch_with_principal_and_config`、`from_checkpoint_with_principal_and_config`、`TestApp::new_with_config`/`from_checkpoint_with_config`；`Session::config()` 返回夹紧到全局上限后的生效值。`snapshot_history = 0` 仅保留当前 revision（旧 `tree_at`/`observe(Some(rev))` 不可用，`observe(None)` 由每步缓存的树 delta 提供，不依赖保留快照）；`log_capacity = 0` 禁用日志；`undo_depth = 0` 禁用 undo/redo。非默认配置随检查点序列化，恢复时先按检查点自身配置与全局上限校验内容，再按接收会话配置裁剪 snapshots/log/undo/redo 并在既有身份/taint 安全语义下提交；`trel run --headless --detach --profile light`（会话二进制还接受 `--profile light`/`--light`）使用轻量预设。`App::view_shared()` 可选返回缓存/增量共享树（`Arc<SemanticTree>`），配合 `Session::tree_arc()`/`tree_at_arc()` 复用快照，同一 `Arc` 复用会跳过整树 diff；空 `view_patch` 也复用同一 `Arc`；新增按稳定 id 的 `TreePatch` 补丁协议与可选 `App::view_patch()` 增量视图契约、`Session::tree_patch_since(rev)`/`last_patch()` 懒查询（补丁计算与存储不在默认热路径/检查点中，详见“增量语义树补丁与增量视图”）。`App::state_hash()` 可提供精确 hash 快路径，`state_hash` 在日志关闭时懒计算；`App::transitions_are_atomic()` 允许非撤销、无 store 的转移跳过 `snapshot()`，生成应用默认声明该契约与对未知 `HostEvent` 的 no-op 处理。默认仍调用 `App::view()` 并在可撤销/非原子路径保留快照，生成应用默认通过 `ViewCache` 实现 `view_shared()`/`view_patch()`（热路径定向补丁/共享 `Arc`，`restore` 后安全回退完整视图并重建缓存），手写应用默认仍调用 `App::view()`；通用局部化构建器、真实多屏路由、完整自定义 intent 白名单仍属后续边界（SQLite 持久化见上）。
- HTML 预览层的虚拟滚动/列表虚拟化通过 `content-visibility: auto` 与分页切片实现；原生 GPUI 的 `List`/`Table` 已实现真正的窗口化渲染（估算高度 + 布局探测回填、可见范围有界、锚定/粘底）、可选自定义动能惯性滚动、主题动效与拖拽状态机，但列拖拽/分组聚合/导出等高级 data grid 能力与 Windows 真实 GPU 帧捕获/真实窗口像素（已有非 GPU 的确定性软件回退快照 golden；Linux/macOS 另有 `gpu-snapshot` 真实无头 GPU 快照，见 NATIVE_RENDERER_GAP.md 6.1/6.4）仍属于后续里程碑。
- Cupertino 风格组件、Map/WebView/Video 真实内容渲染器为占位/外部嵌入形态。
- 会话协议按平台使用本机传输：macOS / Linux 保持用户私有权限的 Unix domain socket；Windows 使用仅绑定 `127.0.0.1` 的回环 TCP（由操作系统选择随机端口，端点写入临时 discovery 文件，CLI 校验并仅连接数字回环地址）。两种传输都保留每会话 token 强制鉴权、1 MiB 单行请求上限、30 秒空闲读写超时、每连接独立线程、分块恢复限制与预览鉴权；`trel run`（含 `--profile standard|light`）、`invoke`、`act`、`drag`、`window-event`、`text-composition`、`observe`、`expect`、`trace`、`wait`、`undo`、`redo`、`signal`、`signal_batch`（RPC）、`drag`/`window_event`/`text_composition`/`host_event`（RPC）、`checkpoint`、`restore`、`stop`、`preview` 与 `preview --serve` 在 Windows 与 Unix 均可用。
- `trel preview --serve` 为每个进程生成独立的预览 token（`X-Trel-Preview-Token`），校验 `Host` / `Origin` 与 `Content-Type`，限制请求体为 256 KiB，并设置 10 秒读写超时与防点击劫持响应头。
- 会话协议为每个连接使用独立线程（请求串行进入同一会话线程），限制单行请求 1 MiB 并带 30 秒空闲超时，慢/空闲客户端不会阻塞其他客户端；CLI 的 RPC 也带 30 秒读写超时。大检查点恢复走受会话 token 保护的分块上传：`restore_begin { total_bytes }`（≤ 64 MiB，返回 `upload_id`）、`restore_chunk { upload_id, data }`（每块 ≤ 128 KiB 文本，保证转义后的请求行仍远低于 1 MiB）、`restore_commit { upload_id }`（解析后复用安全 `restore_checkpoint` 路径）与 `restore_abort { upload_id }`；每个会话同时只保留一个上传槽位（新 `restore_begin` 替换旧上传），空闲 60 秒或 commit 失败/成功后立即清理，所有方法都要求正确 token；小检查点仍可用内联 `restore { checkpoint }`。`trel restore FILE` 自动读取 ≤ 64 MiB 文件并按 UTF-8 边界分块上传（本地格式错误/超大文件在连接会话前报 `checkpoint/invalid`/`checkpoint/too-large`），Windows 上同样通过回环 TCP 传输执行，协议 dispatch 与分块逻辑也有跨平台单测。
- `trel run` 先通过 `cargo build --bin` 构建，再直接启动会话二进制（记录真实 pid；默认 `--profile standard`，可传 `--profile light` 使用轻量历史配置），会自动清理崩溃遗留的 `.trel/session.json` 与 socket / 端点 discovery 文件；`trel stop` 在 RPC 不可用时会按 pid 兜底终止（Unix 为 TERM/KILL，Windows 为 `tasklist`/`taskkill`）并清理陈旧文件。
- 运行时默认保留最近 256 个 revision 的语义树快照用于 `observe --since`（更早的 revision 会返回 `validation/invalid`），事件日志保留最近 10,000 条，undo/redo 各保留最近 64 帧；长会话可用 `SessionConfig::lightweight()` / 自定义配置或 `trel run --profile light` 降低或禁用快照历史、日志、undo/redo（默认不变）。检查点默认包含这些历史，`--compact` / `export_checkpoint_compact` / `history: false` 仅省略旧树快照（恢复后的未来行为仍完全一致，仅旧 revision 的 `observe --since` 不可用），仍保留有界日志与 undo/redo 栈，因此 compact 检查点仍可能超过单行 1 MiB；大检查点应通过 `trel restore FILE` 的自动分块上传（协议总上限 64 MiB，不再受 1 MiB 单行限制）或 `from_checkpoint_with_principal`/`from_checkpoint_file_with_principal` 恢复。
- 尚未发布到 crates.io，请使用 git 依赖并通过 tag / `rev` 锁定版本；0.x 未稳定 API、MSRV（工作区 1.85 / `trel-render-gpui` 及其测试与基准 1.100+）、兼容/弃用/发布策略见 [VERSIONING.md](VERSIONING.md)。

## 许可证

MIT
