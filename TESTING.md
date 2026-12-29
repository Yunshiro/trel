# 测试指南

本文档说明 Trel 的测试分层、质量门禁、本地运行方式，以及新增测试时需要遵守的约定。

## 统一质量门禁

提交前运行：

```sh
sh scripts/check.sh
```

脚本与 CI（`.github/workflows/ci.yml`）保持一致，依次执行：

1. `cargo fmt`（仅库与 CLI crate，不含 `examples/tasks` 与 `examples/tasks-sqlite` 生成代码）
2. `cargo clippy --workspace --all-targets --locked -- -D warnings`
3. `cargo test --workspace --locked --all-targets`（含集成测试、示例 target、SQLite 存储与跨平台 CLI e2e）
4. `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
5. 构建 `trel` CLI，并在 `examples/tasks` 与 `examples/tasks-sqlite` 中运行 `trel check` 与 `trel test`

CI 还会在 Ubuntu、macOS、Windows 上运行测试矩阵，并单独执行 MSRV（Rust 1.85）`cargo check --workspace --all-targets --locked --exclude trel-render-gpui --exclude trel-contract-tests --exclude trel-bench` 与脚手架 e2e；另有 `native-render-windows` 作业在 `windows-latest` 上以 `UPDATE_SNAPSHOTS=0` 分步运行 mock-platform 布局/绘制与既有交互测试、`cargo test -p trel-render-gpui --test interaction_driver --locked`、软件快照 golden 校验 `cargo test -p trel-render-gpui --test snapshots --locked`、`cargo test -p trel-contract-tests --locked` 以及 `cargo run -p trel-bench --locked -- --quick --only native` 冒烟（不创建 GPU 设备/真实窗口；快照校验的是确定性 CPU 软件回退光栅化器与提交的 PNG/SHA-256 golden，不是 GPU 帧捕获）。新增 `native-render-linux-gpu` 作业（`ubuntu-latest`）安装 Mesa lavapipe（软件 Vulkan）、`libvulkan1`/`libegl1`/`libgl1-mesa-dri`、`libxkbcommon0`、`libfontconfig1` 与 DejaVu/Noto CJK 字体，以 `--features gpu-snapshot` 运行真实 GPUI 无头 GPU 快照（`WgpuHeadlessRenderer` 回读 PNG/SHA-256）：若已提交 `crates/trel-render-gpui/tests/gpu_snapshots/manifest.txt` 则校验已提交字节/hash，否则先 `-- --update`（两次渲染一致性检查后写盘）生成真实 Linux 截图并上传 artifact 供审阅提交，随后运行示例校验；另运行 `--features gpu-snapshot --lib` 纯辅助测试。该 Linux GPU 作业尚未在真实 GitHub Actions 验证（本地无 Linux/macOS GPU 运行环境），初始 `tests/gpu_snapshots/` 只有 README、不伪造 PNG/hash；macOS Metal 路径需主线程且未配置 CI/未实测。Windows 上会话协议通过仅绑定 `127.0.0.1` 的回环 TCP 与临时端点 discovery 文件运行，因此跨平台测试覆盖真实会话的 `run`/`invoke`/`observe`/`signal`/`checkpoint`/`restore`/`preview --serve` 与 `stop`（包括 pid 兜底终止）；静态 CLI 命令与所有纯逻辑/渲染/解析测试同样在 Windows 运行。Windows 本地请用 Git Bash 运行 `scripts/check.sh`（若本机 shell/PATH 环境导致脚本失败，可直接分别运行等价的 cargo 命令）。

## 测试分层与位置

| 范围 | 位置 | 关注点 |
|---|---|---|
| 单元测试 | 各 crate `src/` 内 `#[cfg(test)]` | 解析、布局/渲染片段、运行时策略、脚手架模板 |
| 角色 schema 与构建器 | `crates/trel-core/tests/schema_consistency.rs`、`crates/trel-core/tests/model_extensions.rs`、`crates/trel-core/tests/host_events.rs` | 94 个 `Role` schema 完整性、token 约束边界、数值 `value` 语义范围边界（Progress/Scrollbar/Pagination/Grid/Padding/Scroll/Rating/Slider/NumberInput/Carousel）、`parse_props`/`validate_props` 诊断、`validate_tree_props`、全部 typed builders；`model_extensions.rs` 覆盖 `NodeState` 瞬态字段（`hovered`/`pressed`/`dragging`/`drop_target`）与 `Action` 新增变体（`hover`/`resize`/`scroll`/`close`/`window-event`/`compose-text`）的旧 JSON 兼容、序列化往返、`needs_arg`、构建器辅助方法、角色 schema 接受/拒绝诊断与树级校验；`host_events.rs` 覆盖结构拖拽 (`DragPayload`/`DragPhase`)、窗口事件 (`WindowEvent`) 与 IME 组合 (`TextCompositionEvent`/`CompositionPhase`) 的 serde 往返、旧 `HostEvent` JSON 兼容、`Action` 仍为 `Copy`/15 变体、`ComponentSchema::supports_structured_drag` 与输入校验（空 id、非有限坐标、窗口几何、光标范围） |
| 编译后的 typed props | `crates/trel-core/tests/compiled_props.rs` | `CompiledProps` 的 typed 访问器/默认值/约束钳制与角色视图（Grid/Padding/Wrap/Scroll/Alignment/Tooltip/Table/ColumnHeader/Row/TextInput/Slider/NumberInput/DatePicker）、非法 token 诊断与 `compile_props_checked`、旧 `Node` 构造/serde/`parse_props` 兼容、构建器编译结果；对全部 94 个 Role 与固定种子随机 description 逐一比对 `CompiledProps` 与 `parse_description`/`ParsedProps` 的 flags/props/raw 访问器/诊断/free_text 及 serde 往返 |
| 增量语义树补丁 | `crates/trel-core/tests/tree_patch.rs` | `TreePatch`/`NodePatch`/`NodeLocation`/`NodeFields` 的字段/状态更新、插入/删除/重排/跨父移动/根替换、serde 往返、确定性 diff、原子失败（更新型校验先于写入、结构性在克隆上校验）、缺失/重复 id、越界索引、环路、非法顺序、根不匹配、操作数/负载节点数/深度上限与结构化 `PatchError`；固定种子随机树变异 80 轮 `apply_patch(tree, diff_patch(tree, next)) == next` 往返；数千节点单行更新补丁操作数/字节数保持极小且反复应用正确（另有 `--ignored` 计时基准） |
| 运行时补丁与增量视图 | `crates/trel-runtime/tests/runtime_patch_tests.rs`、`crates/trel-runtime/src/view.rs` | `Session::tree_patch_since(rev)`/`last_patch()` 在 intent、结构变化、signal/`signal_batch`、undo/redo、检查点恢复后与 `tree_at` 快照 diff 一致且可重建当前树；`snapshot_history` 禁用/淘汰时与 `observe` 一致的 `validation/invalid` 边界；`App::view_patch` 命中时不再调用 `view()`、无法表示时回退完整视图、非法补丁安全回退；`trel_runtime::ViewCache` 同状态复用共享 `Arc`/空补丁、状态快照生成补丁与统计、恢复后缓存失效、补丁被拒后重建缓存与后续增量恢复；`view` 模块辅助（节点路径、enabled 子树传播、节点级更新 diff、子节点按 id 增删/插入/重排）与 `push_node_updates`/`push_reconcile_children` 的补丁应用正确性；taint/undo/redo/检查点形状与确定性 hash 不变 |
| 标识符/参数边界与模糊 | `crates/trel-core/tests/id_boundaries.rs` | `Uuid`/`Date` 严格解析、固定种子随机输入不 panic、`params` 任意 JSON |
| 主题解析模糊 | `crates/trel-theme/tests/theme_fuzz.rs` | 随机/畸形 TOML 与结构化 token/扩展段（`[css]`/`[dark.css]`/`[component.*]`/`[dark.component.*]`/`[dark.*]`）文档不 panic；接受主题的全部输出 API（`:root`/暗色/媒体查询/scoped/组件 CSS）不得注入声明、未闭合引号括号或资源加载函数；失败结果诊断非空；另含合法扩展段输出与分隔符回归测试 |
| 规格解析模糊 | `crates/trel-spec/tests/spec_fuzz.rs` | `parse_str` 随机/变异 TOML（含 `store`/`store_path` token）不 panic、诊断结构完整、`FieldType`/theme 路径边界；`spec_tests.rs` 覆盖 `store = "memory"|"sqlite"`、项目相对 `store_path` 语法/逃逸符号链接（Unix）与 `TREL-SPEC-0014` explain，内存默认规格指纹保持 `f386d62485adff6d` |
| 存储抽象与路径 | `crates/trel-store/tests/store_tests.rs` | `MemoryStore` 按集合 CRUD/顺序/`None` 与空集合区分、非法行原子拒绝；`validate_store_path` 与 `resolve_store_path_with_override` 覆盖绝对/反斜杠/盘符/`.`/`..`/扩展名/目录目标、Unix 符号链接逃逸与 `TREL_STORE_PATH` 覆盖 |
| SQLite 后端 | `crates/trel-store-sqlite/tests/sqlite_tests.rs` | `SqliteStore` 文件与内存库的集合 CRUD、顺序/集合存在性/重启往返、Unicode/JSON 往返、非法行事务回滚、损坏数据库文件/损坏行/ID 不匹配/schema 版本拒绝、`open_store` 的 memory/sqlite 相对路径与拒绝逃逸路径 |
| 生成器存储输出 | `crates/trel-codegen/tests/codegen_tests.rs` | memory 默认生成与 `examples/tasks` 逐字节一致且不含 store 钩子；默认生成代码包含 `ViewCache`、`view_shared`/`view_patch`、`patch_view`/`patch_screen`、`build_row_node`/`build_empty_node` 与 `generated_incremental_view_matches_full_tree_and_reuses_cache` 测试；sqlite 规格生成 `store.rs`、`AppInit::store_config`、`App::load_from_store`/`save_to_store`、`fresh_id` 与重启往返测试；`examples/tasks-sqlite` 生成文件与生成器一致；生成应用声明 `transitions_are_atomic() -> true` 且 `on_event` 对未知 `HostEvent` 使用通配 no-op 分支（新增宿主事件变体后仍可编译） |
| 运行时存储集成 | `crates/trel-runtime/tests/runtime_store_tests.rs` | 启动时首次种子持久化与已有行加载、`invoke`/undo/redo/`restore_checkpoint` 后同步、加载失败与保存失败（invoke/undo/redo）返回 `store/error` 并完整回滚内存状态与存储内容 |
| 持久化示例 | `examples/tasks-sqlite/tests/sqlite_store.rs`、`tests/generated_tasks.rs` | 表单创建/编辑/删除、complete、undo/redo 跨重启往返、种子顺序与 ID 稳定、同 seed 新建 ID 防碰撞、生成 `store_config` 路径解析与 `store/corrupt` 畸形行；生成测试包含 `generated_sqlite_store_persists_across_restart` |
| 运行时状态机不变量 | `crates/trel-runtime/tests/runtime_invariants.rs` | 随机操作序列下 rev 单调、日志/快照上限、state hash 可复现、失败操作不可观测、undo/timer/taint 恢复、权限+taint 组合、`observe` 与 `tree_diff` 一致、同脚本重放一致 |
| 运行时轻量配置与视图复用 | `crates/trel-runtime/tests/runtime_config_tests.rs` | `SessionConfig` 默认与历史行为一致、`lightweight`、构造器、超界夹紧与检查点 `config` 校验/裁剪；`snapshot_history`/`log_capacity`/`undo_depth` 为 0 或小值时的 observe/undo/redo/taint/principal 安全语义；`App::view_shared` 缓存复用与共享 `Arc` 树 diff 跳过 |
| 运行时宿主事件与热路径契约 | `crates/trel-runtime/tests/runtime_host_event_tests.rs` | 结构化拖拽 phase/payload 分发、源/目标/启用/坐标校验与原子失败、`CommandRecord::HostEvent` 日志/检查点往返与篡改拒绝、窗口与 IME 组合事件校验/分发、通用 `host_event` 对 `Signal` 的旧日志形状保留与 `TimerFired` 拒绝；`App::transitions_are_atomic` 跳过快照契约（非撤销/无 store 转移 snapshot 0 次，可撤销转移仍快照，store/非原子应用保持失败回滚），空 `view_patch` 复用 `Arc`，`App::state_hash` 快路径与日志关闭时 `state_hash` 懒计算 |
| 运行时事件批处理 | `crates/trel-runtime/tests/runtime_batch_tests.rs` | `Session::signal_batch` 顺序交付、单次 rev/log/snapshot 提交、timer/effect id、domain delta 合并与保留树键、空/超界/非法输入、错误/回环/非法信号原子回滚、RNG/taint/redo/principal 语义、确定性重放与检查点往返、伪造批处理日志拒绝；`trel-proto` 同步覆盖 RPC、`drag`/`window_event`/`text_composition`/`host_event` 与 `--profile` 参数 |
| 解析器/校验器模糊 | `crates/trel-runtime/tests/parser_fuzz.rs` | 状态查询词法/解析、JSON Schema `validate_with_defaults` 随机输入不 panic 与边界/默认值 |
| 全角色 HTML 安全矩阵 | `crates/trel-render-html/tests/role_safety_matrix.rs` | 94 个 Role 的恶意文本/属性转义、`data-node` 覆盖、ARIA/语义标记、URL allowlist 回退（image/avatar/web_view/video/rich_text link）、重复节点 id/label、gallery 树全角色可渲染 |
| HTML 稳定性 | `crates/trel-render-html/tests/html_stability.rs` | 关键组件树的确定性、语义/ARIA 断言、节点 id 列表与结构摘要（非全页字节快照）；渲染器布局/表格/输入热路径使用 `CompiledProps` 后保持既有字节级输出与宽容钳制行为 |
| 原生 GPUI 渲染与交互（T0/T1/T2） | `crates/trel-render-gpui/src/*`、`tests/mock_render.rs`、`tests/interaction.rs`、`tests/advanced.rs`、`tests/roles_and_interactions.rs`、`tests/interaction_driver.rs`、`tests/support/mod.rs` | 主题 token→GPUI 映射、字体栈 CJK 回退、layout token/尺寸 min-max/百分比/Positioned 偏移解析、94 角色分发（Fallback 保留但当前无角色使用）、内联 SVG 图标与本地图片路径分类、字素簇感知文本缓冲/UTF-16/IME 标记、虚拟滚动窗口化（估算高度 + 布局探测回填、可见范围有界、锚定/粘底）、可选动能惯性 `KineticScroll`（速度/摩擦/沉降/边界夹紧与 `VirtualListState` 开关）、拖拽状态机阈值/命中/结构化载荷与 `DragDropEvent::to_payload`/`to_host_event`/多选 `selected_ids` 桥接、缓动/弹簧/减少动态/交互过渡图/可取消可重定向 `AnimationController`/`InteractionTransition`、菜单键盘 roving 进入级联子菜单与 typeahead、`StreamingMarkdownCache` 增量喂入与最终块/HTML 一致性、`CompiledProps` 迁移后的布局/组件解析保持、HiDPI `hairline_px`/`snap_device_pixel` 纯函数、日历/共享高亮/分页窗口/动画/占位安全策略/图表/热力图/评分/掩码/上传接受规则/快捷键纯函数与窗口配置/JSON 状态持久化/`install_close_autosave` 映射、`ole` 纯转换/队列/注册状态分类（含 mock 无 HWND 错误路径，跨平台）、`native` 窗口 HWND 提取/无 HWND 结构化错误、`WindowConfig` 新增 `hide_on_blur`/`WindowFlags` 映射与 `WindowManager` 新窗口方法错误路径的纯单测；GPUI mock 平台（`TestAppContext`/`VisualTestContext`）下 94 角色树布局/绘制、点击 `ActionEvent`/值回调、Checkbox/Radio/Switch/Combobox 本地预览、ExpansionTile/TreeView 折叠预览、Scrollbar/Rating/Carousel/ColorPicker 交互、NumberInput/MaskedInput/OtpInput 原生编辑长度限制、可编辑输入/剪贴板/IME handler 调用、只读与禁用输入、Tab/Shift-Tab、模态焦点陷阱/焦点恢复、Escape/遮罩关闭、CommandPalette 过滤与 Escape/重开重置、PopupMenu 方向键/点击外部/焦点恢复与级联子菜单、TabList roving 导航、5000 行虚拟列表/2000 行表格仅渲染可见行与滚轮/程序化滚动、指针拖拽/放置目标/主机载荷、右键打开 ContextMenu、HoverCard 延迟/离开宽限、Toast 自动消失/悬停暂停、RichText 对话折叠块切换、Upload 外部文件按 `accept` 落盘、快捷键分发、百分比/最大宽度与 Positioned 偏移布局、外部文件拖放回调与多窗口管理器；可复用 `support::Driver` 驱动指针拖拽阈值/取消/结构化重载/多选+`HostEvent` 桥、虚拟列表滚轮 Pixels/Lines/夹紧/默认无内置惯性与可选动能惯性沉降、键盘 Tab/Shift-Tab/roving/Home/End/Space/Enter/模态陷阱/Escape 恢复、菜单键盘进入/退出子菜单与 typeahead、IME UTF-16 代理对/标记/失焦取消/提交、ContextMenu 关闭/键盘动作、RichText 流式缓存增量统计、Upload 外部文件 Entered/Pending/Submit/Exited 与 `pick_files`；**软件回退快照** `tests/snapshots.rs` 校验 5 张 PNG + SHA-256 manifest（CPU 软件光栅化，固定点阵/占位块文本，`UPDATE_SNAPSHOTS=1` 重生成；非 GPUI/GPU 帧捕获）；不覆盖真实 OS IME 候选窗、真实 GPU 像素或交互式 OS 拖拽/GPUI 真实窗口置顶效果 |
| HTML/原生共享契约 | `crates/trel-contract-tests/tests/contract_consistency.rs` | 94 个 Role 在 `trel-core` schema、`Role::ALL`、GPUI `RenderKind`/`SUPPORTED_ROLES`/fallback 与 HTML 渲染 hook 之间一致；`trel-theme` token 注册表 → HTML CSS 变量（light/dark）→ GPUI `ResolvedTheme` 全字段（颜色/字体/圆角/间距/阴影/动效）一致，内置与自定义主题覆盖均验证 |
| Windows 平台原语 | `crates/trel-platform-windows/src/*`、`crates/trel-render-gpui/src/{ole,native,windows}.rs`（可选 GPUI OLE 桥的纯转换/队列/状态分类与无效句柄测试、窗口 HWND 提取/无 HWND 错误路径、窗口标志配置映射） | 热键规范解析/错误、菜单校验、托盘事件解码、单实例名称/载荷校验与 RAII 激活转发、命名管道帧/路径校验与 Windows 管道往返/超时/缺失服务端、任务栏状态/参数校验、文件对话框过滤器/扩展名/选项校验与取消/错误路径、toast XML 转义/AUMID 校验、IME `WM_IME_*` 消息解码与参数校验、逻辑 bounds → 物理客户区 `ime_caret_bounds` 校验/缩放（含非法/非有限值）、全部 94 角色→AccessKit 映射（状态/动作/数值/实时区域/可选边界）与 UIA 动作映射、HDROP 路径解析（含合成 `IDataObject` 提取）、`drag_source` 路径/文本校验/宽字符编码/`DragEffect` 位集合与 Windows 合成 `IDataObject`（`CF_HDROP`/`CF_UNICODETEXT` `GetData`/格式拒绝）；Windows 隐藏窗口冒烟测试覆盖 `RegisterHotKey`/`WM_HOTKEY` 轮询、托盘（无 Explorer 时接受结构化 OS 失败）、`FlashWindowEx`、DPI、任务栏 COM、单实例互斥量/`WM_COPYDATA`/命名管道监听与 `forward_activation_auto` 回退、窗口置顶/无任务栏/可见性/样式查询（显示隐藏窗口上的真实 `SetWindowPos`/`SetWindowLongPtrW`/`ShowWindow`）、OLE 拖放目标注册/重复注册失败/撤销（服务会话接受结构化错误）、IME 无可用的上下文/`set_ime_caret_from_bounds` 结构化失败、AccessKit `WM_GETOBJECT` 激活；非 Windows 目标验证所有新 API 的 `Unsupported` 桩并交叉 `cargo check -p trel-platform-windows --target x86_64-unknown-linux-gnu --all-targets --locked` |
| 交互脚本行为 | `crates/trel-render-html/tests/js_harness.js`（由 `tests/interactive_js.rs` 调用） | 零 npm 依赖的 Node harness 从 `js.rs` 提取 IIFE 并配最小 DOM/fetch stub，真实执行队列按最后编辑顺序合并、Upload 子按钮与拖放、旧响应不覆盖新输入、clear 控件、Disabled/未声明 action 控件不请求且不本地改写（含 Upload/TagInput/Rating/Row/Slider/通用按钮）、小数 Rating roving、CommandPalette 关闭重开不泄漏过滤值、CommandPalette/Dialog Escape、TagInput/Masked/Otp、Markdown 代码块复制按钮（从带高亮 span 的代码提取纯文本，成功/失败反馈且不发预览请求）、聊天 `<details>` 折叠状态跨 morph 保留，以及 gallery 与 Rust 渲染 fixture（disabled upload/tag、rating 2.5、Row 声明 select）实际标记；本机无 `node` 时测试打印 skip 说明并通过 |
| 结构化 Markdown | `crates/trel-render-html/tests/markdown.rs` | 块/行内解析模型、HTML 渲染、新元素 XSS/转义与手写恶意模型防绕过、部分/未闭合流式输入容错、表格对齐与代码/转义管道；近似代码语法高亮（各支持语言 token 覆盖与 XSS 转义）、`MarkdownStream` 逐字符/固定种子随机分块与一次性解析的文档/HTML/delta/哈希一致性、`clear`/`reset`、`diff`/`patch`/稳定块哈希、reasoning/tool_call/file_patch 聊天折叠块解析/渲染/属性与标签转义 |
| CLI 跨平台 e2e | `crates/trel-cli/tests/cli_e2e.rs` | `trel new`/`gen`/`check --no-cargo`/`explain`/`catalog`/`docs`，JSON/人类输出、退出码、诊断码、`gen` 幂等与漂移检测（`TREL-GEN-0001/0002/0003`）、CRLF 归一化、临时目录清理 |
| 会话传输与 CLI 会话 e2e | `crates/trel-proto/tests/transport_roundtrip.rs`、`crates/trel-cli/tests/session_e2e.rs` | 跨平台（含 Windows 回环 TCP）真实会话服务器连接发现与清理、token 鉴权、`describe`/`invoke`/`observe`/`signal`/`checkpoint`/`restore`（含分块）/`undo`/`redo`/shutdown，以及 `drag`/`window_event`/`text_composition`/`host_event` RPC 与 `trel drag`/`window-event`/`text-composition` CLI 校验、`preview --serve` 安全头/token 拒绝与 `trel stop` pid 兜底终止 |
| 预览安全纯函数 | `crates/trel-cli/src/main.rs` 内 `preview_security_tests` | 跨平台（含 Windows）验证 `Host`/`Origin`/token 常量时间比较、HTML 转义、HTTP 请求头解析、`Content-Type` 与 `Content-Length` 边界 |
| 示例应用 | `examples/tasks/tests/`、`examples/tasks-sqlite/tests/` | `examples/tasks` 手写流程、生成测试与语义快照、HTML 预览断言（`store = "memory"`），以及 `generated_incremental_views_cover_hot_paths_and_fallbacks`（行内编辑/勾选/选择/表单打开关闭与字段/校验错误/筛选空态/增删行/Toast 的定向补丁与 `tree == view()`、`full_builds == 1`、无变化 `Arc` 复用、undo/redo/checkpoint 正确性）；`examples/tasks-sqlite` 持久化表单/意图/undo/redo/重启/损坏存储测试，以及跨 SQLite 重启的增量视图与完整视图一致性/热路径不重建测试 |
| 性能与规模 | `crates/trel-runtime/tests/runtime_perf.rs`、`crates/trel-core/tests/tree_patch.rs`、`crates/trel-bench` | 大树 diff/observe/undo 正确性；非忽略测试用 `view_calls` 计数证明批处理相对逐条 `signal` 只做一次整树提交，以及轻量配置裁剪历史；`hot_path_atomic_streaming_skips_snapshots_and_lazy_hash_on_large_tree` 用 200 行树证明原子应用默认/轻量流式路径 `snapshot()` 0 次、日志关闭时提交阶段 `state()` 0 次直到 `state_hash()`/检查点懒计算、非原子应用仍逐次快照；生成应用测试通过 `view_cache_stats()`/`last_patch()` 计数证明热路径 `full_builds == 1` 且使用 `view_patch`/共享 `Arc`；`tree_patch.rs` 验证数千节点树单行更新只产生少量更新操作且补丁字节数远小于整树，并循环应用补丁保持正确；忽略计时基准分别用 `cargo test -p trel-runtime --test runtime_perf -- --ignored --nocapture` 与 `cargo test -p trel-core --test tree_patch -- --ignored --nocapture` 手动运行；`trel-bench` 覆盖启动/GPUI 上下文创建、运行时转移与流式批次吞吐、大列表 diff/observe、HTML 渲染吞吐与 GPUI mock-platform 帧绘制（`cargo run -p trel-bench --release -- --quick`），口径与基线见 `BENCHMARKS.md` |

## 单独运行

```sh
cargo test --workspace --locked --all-targets
cargo test -p trel-render-html --test role_safety_matrix --locked
cargo test -p trel-render-gpui --locked
cargo test -p trel-render-gpui --test interaction_driver --locked
cargo test -p trel-render-gpui --test font_shaping --locked
cargo test -p trel-render-gpui --test snapshots --locked
cargo run -p trel-render-gpui --example snapshots --locked   # 校验 golden（不改写）
# 真实 GPUI 无头 GPU 快照（Linux wgpu / macOS Metal；Windows 不可用；初始无已提交 golden 时用 -- --update 生成并审阅）：
cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked
cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked
UPDATE_GPU_SNAPSHOTS=1 cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked
cargo test -p trel-render-gpui --features gpu-snapshot --lib --locked
cargo test -p trel-contract-tests --locked
cargo test -p trel-platform-windows --locked
cargo check -p trel-platform-windows --target x86_64-unknown-linux-gnu --all-targets --locked
cargo run -p trel-bench --release -- --quick
cargo test -p trel-cli --test cli_e2e --locked
cargo test -p trel-runtime --test runtime_invariants --locked
cargo test -p trel-runtime --test runtime_config_tests --test runtime_batch_tests --test runtime_patch_tests --test runtime_host_event_tests --test runtime_perf --locked
cargo test -p trel-core --test tree_patch --locked
cargo test -p trel-spec --test spec_fuzz --locked
cargo test -p trel-theme --test theme_fuzz --locked
cargo test -p trel-core --test schema_consistency --test id_boundaries --test model_extensions --test compiled_props --test host_events --locked
cargo test -p trel-store -p trel-store-sqlite --locked
cargo test -p trel-runtime --test runtime_store_tests --locked
cargo test -p trel-codegen -p trel-spec -p trel-test --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

cargo build -p trel-cli --locked
(cd examples/tasks && ../../target/debug/trel check && ../../target/debug/trel test)
(cd examples/tasks-sqlite && ../../target/debug/trel check && ../../target/debug/trel test)
```

## 约定

- **不引入新依赖**：除经评审的渲染后端依赖（`trel-render-gpui` 使用的 GPUI 0.3.0 及其平台 crate，以及 GPUI 已在 `Cargo.lock` 传递依赖中的 `raw-window-handle` 0.6；复用同工作区 `trel-render-html` 的 Markdown/高亮模型、`trel-platform-windows` 的纯 AccessKit 映射，以及已在 `Cargo.lock`/缓存中的 `accesskit`、`unicode-segmentation` 1.14（UAX #29 字素簇导航）、`serde`/`serde_json`（窗口状态持久化））、Windows 平台集成依赖（`trel-platform-windows` 使用的 `accesskit`/`accesskit_windows`/`windows`/`windows-core`/`windows-sys`）与 SQLite 持久化后端依赖（`trel-store-sqlite` 使用的 `rusqlite` 0.32.1 bundled，经 `libsqlite3-sys`/`cc` 编译内置 SQLite，无需系统库）外不新增依赖；模糊/属性式测试使用固定种子的本地伪随机数（xorshift），所有命令使用 `--locked`。交互脚本行为测试只调用环境中的 `node` 运行手写 harness，不提交 `package.json`/`node_modules` 或前端打包链；缺少 `node` 时按 skip 处理并通过。
- **原生 GPUI 测试**：`trel-render-gpui` 需要 Rust 1.89+（高于工作区 1.85 MSRV），依赖它的 `trel-contract-tests` 与 `trel-bench` 同样需要 1.89+，CI MSRV job 使用 `--exclude trel-render-gpui --exclude trel-contract-tests --exclude trel-bench`；其测试使用 `gpui::TestAppContext` / `VisualTestContext` 的 mock 平台（`tests/support/mod.rs` 的 `Driver` 封装）做布局/绘制、点击/键盘/剪贴板/焦点/IME handler/滚动事件/指针拖拽/右键/级联子菜单/计时器/外部文件拖放/Upload/快捷键断言，不依赖真实 GPU 或显示器，也不宣称真实 OS IME 候选窗、交互式 OLE 拖出或真实 GPUI 窗口置顶/失焦隐藏效果（mock 窗口不暴露 HWND；Windows 平台原语的真实隐藏窗口测试另在 `trel-platform-windows` 运行）。PNG golden（`tests/snapshots/`）来自 `snapshot` 模块的确定性 **CPU 软件回退光栅化器**（整数几何 paint-list、固定 5x7 ASCII 点阵/7x7 CJK 占位块、crate 内 PNG 编码与 SHA-256，无新增依赖），用于回归主题 token 与代表性布局/组件绘制，不是 GPUI 场景或 GPU 帧捕获；更新 golden 必须先审阅 diff 再运行 `UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked`（或 `cargo run -p trel-render-gpui --example snapshots --locked -- --update`），CI 设置 `UPDATE_SNAPSHOTS=0` 只校验不回写；Windows `native-render-windows` 作业运行 headless mock-platform/交互驱动/软件快照校验、契约测试与 `trel-bench --quick --only native` 冒烟，不宣称真实 GPU 像素渲染。计时器测试通过 `VisualTestContext::executor().advance_clock(...)` 确定性推进虚拟时钟。
- **契约一致性**：新增或改动 `Role`、`ComponentSchema`、GPUI `RenderKind`/`SUPPORTED_ROLES`、`trel-theme` token 或 GPUI `ResolvedTheme` 字段时，同步更新 `trel-contract-tests` 与 `NATIVE_RENDERER_GUIDE.md`/`README.md` 的支持矩阵；主题 token 表必须与 `trel_theme::tokens()` 完全对应。
- **基准**：`trel-bench` 只依赖 `std::time` 与现有 workspace/GPUI 依赖，不引入 criterion 等新基准框架；基线机器与结果记录在 `BENCHMARKS.md`，数字仅用于同机/同配置对比。
- **Windows 平台原语测试**：`trel-platform-windows` 的纯解析/映射/错误路径测试在 Linux/macOS 也会运行（编译为 `Unsupported` 桩）；真实 Win32 冒烟测试使用隐藏顶层窗口，不显示 UI、不依赖 GPU（窗口样式测试会短暂显示测试窗口以验证 `WS_EX_TOPMOST`/任务栏/可见性标志，随后隐藏并在 Drop 销毁；隐藏窗口上的 topmost band 在显示前不生效，因此测试先显示再断言）。托盘图标在无 Explorer 的服务会话中会接受结构化 OS 失败，OLE 拖放注册在无桌面会话中接受结构化错误，跨进程 `WM_COPYDATA` 单实例激活需要主实例运行消息循环；OLE 拖出仅测试编码/校验与合成 `IDataObject`，交互式 `DoDragDrop` 需要桌面 STA + 消息泵，不在自动化中运行。文件对话框（模态 UI）与 WinRT toast（需已注册 AppUserModelID）不做真实 UI 展示测试，只覆盖选项校验/XML 转义/错误路径；命名管道激活使用真实本机 `\\.\pipe\...` 往返、超时与缺失服务端测试。
- **确定性**：随机测试必须固定种子，失败可复现；不要使用真实时间、网络或未播种随机数。持久化测试使用每个测试独立的临时 SQLite 路径并在 `Drop` 中清理，`TestApp::new` 保持纯内存；生成 sqlite 规格额外生成 `fresh_id` 以避免同一 seed 重启后新行 ID 与已加载行碰撞。存储失败/损坏测试覆盖 `store/error`、`store/corrupt` 以及保存失败时内存转移与 undo/redo 栈的原子回滚。结构化宿主事件测试需覆盖校验失败不推进 rev/状态/日志、检查点往返/篡改拒绝与旧 `HostEvent` JSON 兼容；声明 `App::transitions_are_atomic() == true` 的测试应用必须保证 `Err` 分支不改动自身状态、effect 合法且不在无快照的非撤销转移中发出 `Effect::Signal`，并同时覆盖 store/可撤销路径仍快照的回归。
- **跨平台**：路径比较先归一化 `\`/`/`；文件内容比较先归一化 CRLF/LF；会话传输测试通过平台端点工作（Unix socket / Windows 回环 TCP），仅平台专属逻辑（如 Unix socket 文件类型检查、Windows `taskkill` 路径）使用 `#[cfg(unix)]`/`#[cfg(not(unix))]`。标记为 cross-platform 的测试应在 Windows 可编译可运行。
- **临时目录**：CLI e2e 在系统临时目录创建唯一目录并在 `Drop` 中清理；若测试中断，可手动删除名称以 `trel cli e2e-` 开头的残留目录。
- **HTML 稳定性摘要**：`crates/trel-render-html/tests/html_stability.rs` 中的 `STABLE_STRUCTURE_HASH` 由 body 内语义标签、`data-node`、`role`/`aria-*`/`data-*` 及少量结构属性计算，忽略 `<style>`、文案与 `class`/`style` 展示属性。仅当有意修改组件标记/ARIA/节点结构时，运行测试并把断言输出中的新摘要更新到常量；主题、CSS 与纯文案改动不应改动它。
- **生成文件**：不要手改 `examples/tasks/src/generated/**`、`examples/tasks/tests/generated_*.rs`、`examples/tasks-sqlite/src/generated/**`、`examples/tasks-sqlite/tests/generated_*.rs` 或 `previews/**`；修改规格或生成器后运行 `trel gen`，语义快照更新先审阅 diff 再 `trel bless`。memory 默认生成输出须与 `codegen_tests`/`examples/tasks` 对照一致，sqlite 生成输出须与 `examples/tasks-sqlite` 一致（默认生成器变更需同步重新生成两处示例并更新 codegen 断言）。
- **缺陷修复**：先写失败的回归测试，再修复。高风险路径见 `REVIEW.md`。
