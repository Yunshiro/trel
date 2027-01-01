# AGENTS

Trel — 语义驱动的 Rust UI 组件库与确定性无头运行时：同一份语义树同时驱动 HTML 预览、无障碍属性、测试断言与交互，并附带 `trel` CLI 与代码生成器。

- 技术栈：Rust workspace（edition 2021，MSRV 1.85）、Cargo；没有 Node/前端打包链
- 包管理器 / 锁文件：Cargo / `Cargo.lock`（workspace 成员：`crates/*` 与 `examples/tasks`）
- 布局：
  - `crates/trel` — 门面 crate（`trel::prelude::*`、`render_html`、`#[trel::test]`）
  - `crates/trel-core` — 语义树与公开模型（`Node`/`Role`/`NodeState`/`Action`/`Effect`/`IntentSpec` 等）
  - `crates/trel-theme` — 设计 token TOML 模型（完整自定义主题 / `extends = "light"` 部分覆盖与校验、每主题 `[dark.*]` 暗色覆盖、`[css]` 自定义变量与 `[component.<key>]` 安全组件覆盖）、Geist Light/dark token 与 `:root` CSS 变量
  - `crates/trel-render-html` — 语义树 → 自包含 HTML/CSS 渲染器（URL allowlist、交互脚本）；`examples/gallery.rs` 生成画廊与预览
  - `crates/trel-render-gpui` — 实验性 T0/T1/T2 原生 GPUI 渲染器（GPUI 0.3.0）：主题 token 桥接、CJK 字体回退、全部 94 个 Role 专用原生渲染（Map/WebView/Video/Canvas 为安全占位）、原生编辑/IME/焦点/浮层/虚拟滚动/拖拽/多窗口、`examples/hello.rs`、`examples/session_counter.rs`（`Session` 端到端示例）、GPUI mock-platform 布局与交互测试、`runtime_integration` 端到端测试（`Session::act` ↔ `TrelView::set_tree`）、确定性 CPU 软件回退快照（`snapshot` 模块、`examples/snapshots.rs`、`tests/snapshots/` 的 PNG/SHA-256 golden，非 GPU 帧捕获）、feature `gpu-snapshot` 真实 GPUI 无头 GPU 快照（Linux/macOS，Windows 无 headless renderer）、可复用交互驱动（`tests/support/mod.rs`、`tests/interaction_driver.rs`）与 Windows `native` 桥（`raw-window-handle` 取得 HWND 接窗口标志/IME bounds/OLE 拖出，`RenderOptions::ole_drop` 自动 OLE 拖入）；依赖图需要 Rust 1.100+，不参与 1.85 MSRV 检查
  - `crates/trel-platform-macos` — 独立 macOS 平台集成原语 crate：`window_style`（NSWindow 置顶/可见性/hidesOnDeactivate，主线程 AppKit 调用）、Dock badge/attention、NSStatusItem 托盘/菜单、UNUserNotificationCenter 通知校验/展示与点击激活 delegate、GPUI 安全 Dock reopen 观察器、Carbon 全局快捷键解析/注册/事件队列、flock+Unix socket 单实例/激活转发、Security framework 钥匙串 SecItem*、bundle 字体路径；`examples/macos_host.rs` 宿主示例；非 macOS 为可编译 `Unsupported` 桩
  - `crates/trel-platform-linux` — 独立 Linux 平台集成原语 crate（零依赖）：真实 flock+Unix socket 单实例、EWMH `wmctrl`/`xprop` 窗口标志、`notify-send` 通知、`secret-tool` 密钥桥、XDG 路径/字体目录、快捷键解析与托盘模型/队列；Linux 全局快捷键管理器与 StatusNotifierItem 托盘后端返回明确 `Unsupported` 边界，非 Linux 为 `Unsupported` 桩
  - `crates/trel-platform-windows` — 独立 Windows 平台集成原语 crate：托盘图标/菜单、全局快捷键、单实例（命名互斥量 + 窗口消息激活转发 + 可选命名管道 `NamedPipeActivationServer`/`acquire_with_pipe`/`forward_activation_auto`）、托盘气泡/WinRT toast 展示/窗口闪烁/任务栏进度、DPI/深色标题栏、窗口置顶/无任务栏/可见性/样式查询（`window_style`）、IME 定位/逻辑 bounds 适配与 `ImmNotifyIME`/组合串/消息分类辅助、OLE 文件拖入（`FileDropTarget`：`IDropTarget` + `CF_HDROP`）与最小 OLE 拖出源（`drag_source`：`CF_HDROP`/`CF_UNICODETEXT` + `IDataObject`/`IDropSource` + `DoDragDrop`）、文件打开/保存对话框（`IFileOpenDialog`/`IFileSaveDialog`）、语义树→AccessKit 映射与 Windows UIA 桥接；`cfg(windows)` 实现，非 Windows 目标可编译并返回 `ErrorKind::Unsupported`
  - `crates/trel-render-wgpu` — 自建原生 wgpu 渲染层（`wgpu` + `Taffy` 布局 + `cosmic-text` 文本 + `AccessKit` 无障碍 + `winit` 平台壳）：`NativeRenderer`/`WgpuRenderer`、布局/树重用、角色专用场景绘制（Switch/Checkbox/Radio/Progress/Spinner/Slider/Avatar/Tabs/Combobox 等）、打包 Geist 字体、Lucide 风格 SVG 图标、逐角圆角/多 stop 渐变/多层阴影/focus ring、180ms 状态与 overlay 动效、输入/IME/滚动、稳定 AccessKit 映射、真实 GPU 离屏 PNG 与平台 golden、同树 HTML/wgpu 2x `compare` 导出、交互式 94-role `gallery` 应用、`showcase`/`render_fixtures`/`bench` 示例；`rust-version = "1.89"`，不参与 workspace 1.85 MSRV 检查
  - `crates/trel-contract-tests` — HTML/native 共享契约一致性集成测试（94 个 Role 的 schema/dispatch/fallback、`Role::ALL` 覆盖、主题 token 在 `trel-theme` → HTML CSS 变量 → GPUI `ResolvedTheme` 的 light/dark 一致性）；依赖 `trel-render-gpui`，需要 Rust 1.100+
  - `crates/trel-bench` — 可运行 `std::time` 基准套件二进制 `trel-bench`（启动/上下文创建、运行时转移与流式批次吞吐、大列表 diff/observe、HTML 渲染吞吐、GPUI mock-platform 帧绘制）；依赖 `trel-render-gpui`，需要 Rust 1.100+
  - `crates/trel-spec` — `app.toml` 解析、校验诊断（`TREL-SPEC-*`）与 `explain` 规则
  - `crates/trel-codegen` — `app.toml` → 可读 Rust（默认生成 `view_shared`/`view_patch` 增量视图代码）、`capabilities.json`、默认测试与规格指纹；sqlite 规格额外生成 `store.rs` 与存储钩子
  - `crates/trel-store` — 存储抽象 `Store`、`MemoryStore`、`StoreConfig`/`StoreError` 与项目相对存储路径校验/解析（`TREL_STORE_PATH` 覆盖）
  - `crates/trel-store-sqlite` — `rusqlite` bundled SQLite 持久化后端（`SqliteStore`、`open_store`、事务整集合替换）
  - `crates/trel-runtime` — `App` trait、确定性 `Session`、虚拟时钟、undo/redo、确定性检查点、Timer/Signal 效果、事件日志、观察 diff 与查询、`view` 模块（`ViewCache`/增量视图补丁辅助）
  - `crates/trel-test` / `crates/trel-macros` — `TestApp` 无头测试驱动（含 redo/signal/checkpoint）与 `#[trel::test]`
  - `crates/trel-proto` — 本机逐行 JSON 会话协议（Unix domain socket / Windows 回环 TCP；每会话 token；含 redo/signal/checkpoint/restore 与分块 restore_begin/chunk/commit/abort）
  - `crates/trel-cli` — `trel` 二进制：`new/gen/check/test/bless/run/describe/tree/act/invoke/observe/expect/trace/wait/undo/redo/signal/checkpoint/restore/stop/preview/explain/catalog/docs`
  - `examples/tasks` — 示例应用（`table` + `form`，`store = "memory"`）；细节见 `examples/tasks/AGENTS.md`
  - `examples/tasks-sqlite` — 持久化示例应用（`store = "sqlite"`、`store_path = "data/tasks.sqlite3"`，生成存储钩子与跨重启测试）
  - `.github/workflows/ci.yml` — CI（rustfmt / clippy / 三平台测试 / Windows 原生 headless mock-platform 渲染作业（含交互驱动测试与软件快照 golden 校验）/ Linux 真实 GPUI 无头 GPU 快照作业 `native-render-linux-gpu`（lavapipe + `--features gpu-snapshot`）/ macOS 平台与真实 Metal GPU 快照作业 `native-render-macos` / rustdoc / MSRV / 示例与脚手架 e2e）
  - `scripts/check.sh` — 本地统一检查入口（fmt + clippy + 全量测试 + rustdoc + 示例门禁）
  - `docs/` — 用户文档目录：`docs/README.md`、`docs/HANDWRITTEN_APP.md`、`docs/CHANGELOG.md` 等（根目录仅保留 `AGENTS.md` 与 `REVIEW.md`）
  - `docs/TESTING.md` — 测试分层、跨平台注意事项与新增测试约定
  - `docs/BENCHMARKS.md` — `trel-bench` 用法、测量口径与基线结果
  - `docs/NATIVE_RENDERER_GUIDE.md` — `trel-render-gpui` 用法、角色矩阵引用与从 HTML 预览迁移的说明
  - `docs/VERSIONING.md` — 0.1.0 未稳定 API 的版本/兼容/MSRV/发布与弃用策略
  - `docs/STYLE_SYSTEM_PLAN.md` — 样式系统 epic 计划（含 shadcn/ui 1:1 对标）

## Commands

环境要求：Rust 1.85+（stable 即可，含 rustfmt 与 clippy）；POSIX sh（Windows 用 Git Bash 运行脚本）。

```sh
sh scripts/check.sh                    # 统一完整检查：fmt + clippy + 全量测试 + rustdoc + 示例门禁
cargo fetch --locked                   # 按 Cargo.lock 拉取依赖（构建/测试也会自动拉取）

# 单独运行各项检查
cargo fmt -p trel -p trel-core -p trel-theme -p trel-render-html -p trel-render-gpui -p trel-render-wgpu -p trel-platform-windows -p trel-platform-macos -p trel-platform-linux -p trel-spec -p trel-codegen -p trel-store -p trel-store-sqlite -p trel-runtime -p trel-test -p trel-proto -p trel-macros -p trel-cli -p trel-contract-tests -p trel-bench -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo build -p trel-cli --locked       # 构建 CLI → target/debug/trel
(cd examples/tasks && ../../target/debug/trel check && ../../target/debug/trel test)

cargo test -p trel-contract-tests --locked   # HTML/native 契约一致性
cargo run -p trel-bench --release -- --quick # 基准冒烟；完整用法见 docs/BENCHMARKS.md
```

说明：`examples/tasks` 含必须与 `trel gen` 逐字节一致的生成代码，因此 rustfmt 只检查库/CLI crate（与 CI 一致），不要对生成文件跑 rustfmt。

哪里运行：

- 刷新组件画廊/预览：`cargo run -p trel-render-html --example gallery -- examples/tasks/previews/components.html`；Drawer 预览加 `-- --drawer examples/tasks/previews/tasks-drawer.html`。
- 示例应用内：`cd examples/tasks` 后运行 `../../target/debug/trel gen` → `check` → `test`；更新语义快照前先审阅 diff，再运行 `../../target/debug/trel bless`。
- 交互式预览：`trel run --headless --detach --seed 7` 后 `trel preview --serve --open --port 4173`（Windows 与 Unix 均可用；Windows 会话传输为仅回环 TCP）。
- MSRV（Rust 1.85）与 `trel new` 脚手架 e2e 目前只在 CI 对应 job 运行；本地未安装 1.85 工具链时可跳过 MSRV（`trel-render-gpui` 依赖 GPUI 0.3.0，需 Rust 1.100+；`trel-render-wgpu` 依赖 wgpu 31/cosmic-text 0.19，需 Rust 1.89+；`trel-contract-tests` 与 `trel-bench` 依赖它，MSRV job 用 `--exclude trel-render-gpui --exclude trel-render-wgpu --exclude trel-contract-tests --exclude trel-bench` 跳过）。
- 原生 GPUI 渲染 T0 验证：`cargo test -p trel-render-gpui --locked`（含 `tests/interaction_driver.rs` 与 `tests/snapshots.rs`）与 `cargo test -p trel-contract-tests --locked`；软件快照 golden 可用 `cargo run -p trel-render-gpui --example snapshots --locked` 校验，更新先审阅 diff 再运行 `UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked` 或 `--example snapshots -- --update`。真实 GPUI 无头 GPU 快照（仅 Linux/macOS）：`cargo test -p trel-render-gpui --features gpu-snapshot --test gpu_snapshots --locked`、`cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked`、`cargo test -p trel-render-gpui --features gpu-snapshot --lib --locked`；更新用 `UPDATE_GPU_SNAPSHOTS=1` 或 `-- --update`（先审阅；update 先两次渲染确认确定性；初始 `tests/gpu_snapshots/` 只有 README、不可伪造 golden，Linux CI 首次生成 artifact 供提交，之后字节校验）。Windows CI 的 `native-render-windows` 作业在 `UPDATE_SNAPSHOTS=0` 下运行 mock-platform 布局/绘制与交互测试、`interaction_driver`、软件快照 golden 校验、契约一致性测试与 `trel-bench --quick --only native` 冒烟。该作业不创建 GPU 设备或真实窗口，只做 headless mock-platform 布局/绘制记录；`tests/snapshots/` 是确定性 CPU 软件回退光栅化快照（不是 GPUI/GPU 帧捕获，文本为固定点阵/占位块），Windows 上仍无真实 GPU 像素帧捕获（GPUI 0.3.0 不提供 `PlatformHeadlessRenderer`），不要宣称 Windows 真实 GPU 像素渲染。Linux CI 的 `native-render-linux-gpu` 作业在 `ubuntu-latest` 安装 Mesa lavapipe 等依赖后运行真实 `WgpuHeadlessRenderer` 快照；本机（Windows）无法运行 Linux/macOS 真实捕获，Linux 目标仅可做 `cargo check --target x86_64-unknown-linux-gnu --features gpu-snapshot`，不要宣称已本地捕获。
- 基准：`cargo run -p trel-bench --release --`（可选 `--quick` / `--large` / `--only <子串>`），基线见 `docs/BENCHMARKS.md`；基准不纳入默认 `cargo test`。
- Windows/macOS/Linux 平台原语验证：`cargo test -p trel-platform-windows --locked`、`cargo test -p trel-platform-macos --locked`、`cargo test -p trel-platform-linux --locked`，以及 `cargo check -p trel-platform-windows --target x86_64-unknown-linux-gnu --all-targets --locked`、`cargo check -p trel-platform-macos --target x86_64-unknown-linux-gnu --all-targets --locked`、`cargo check -p trel-platform-linux --target x86_64-unknown-linux-gnu --all-targets --locked` 验证非目标平台的 `Unsupported` 桩可编译；Linux 上运行 `cargo test -p trel-platform-linux --locked` 覆盖真实 `flock`+Unix socket 与工具桥（缺失桌面服务返回结构化 `Unavailable`）；macOS GPU 快照作业 `native-render-macos` 以 `--features gpu-snapshot` 运行真实 Metal 无头捕获（本地已验证 5 个 fixture，golden 环境绑定不默认提交）。

## 约定与非目标

- 文档语言：用户文档（`docs/README.md`、`docs/HANDWRITTEN_APP.md`、`docs/BENCHMARKS.md`、`docs/NATIVE_RENDERER_GAP.md`、`docs/NATIVE_RENDERER_GUIDE.md`、`docs/VERSIONING.md`、`docs/CONTRIBUTING.md`、`docs/STYLE_SYSTEM_PLAN.md` 等 `docs/` 下文档）、根目录 `AGENTS.md` 与 `REVIEW.md` 使用中文；代码注释/doc comment、`docs/CHANGELOG.md`、`examples/tasks/AGENTS.md` 使用英文。
- `app.toml` 只声明事实（类型、枚举、表格列、表单字段、意图元信息）；逻辑放在 `src/rules.rs` 钩子中。不要绕过 intent 在钩子里写副作用。
- 检查点恢复不采纳检查点声明的 `actor`/`principal`：已有会话保留当前身份并合并 taint（undo/redo 帧也不能清除已有 taint），新会话用 `from_checkpoint_*` 显式身份或安全默认；协议 `restore`/`restore_commit` 复用同一安全路径；`trel restore FILE` 自动分块上传（每块 ≤128 KiB、总量 ≤64 MiB、空闲 60s 清理）。
- 不要手改生成文件：`examples/tasks/src/generated/**` 与 `examples/tasks/tests/generated_tasks.rs` 带有 `// @generated by trel-codegen ... do not edit by hand` 头；`examples/tasks/previews/**` 由 gallery/`trel preview` 生成。改动规格或生成器后运行 `trel gen`；`trel check` 会报告漂移（`TREL-GEN-0001/0002`）。
- `Cargo.lock` 仅在 manifest 变更时更新；所有检查命令使用 `--locked`。
- 生成代码必须可读且 clippy-clean；Windows 上注意 CRLF/LF 归一化（漂移检查、语义快照与规格测试已处理）。Windows 上静态与会话 CLI 命令均可用：会话协议在 Unix 使用用户私有 Unix domain socket，在 Windows 使用仅绑定 `127.0.0.1` 的回环 TCP 与临时端点 discovery 文件；两平台都保留每会话 token 鉴权、1 MiB 请求行、30 秒超时与分批恢复上限。
- 高风险路径统一列在 `REVIEW.md`。
- 非目标/已知边界：0.x 默认仍交付语义树 → HTML/CSS 预览层；`trel-render-gpui` 是独立的实验性 T0/T1/T2 原生 GPUI 渲染器（94 个原生 Role、原生可编辑输入/IME 路径、焦点/浮层、虚拟滚动/拖拽状态机、内联 SVG 图标、mock-platform 测试与确定性 CPU 软件回退快照、依赖需 Rust 1.100+），不做完整原生文本整形/多光标引擎、真实 GPU 帧捕获/PNG 离屏截图流水线；`trel-platform-windows` 的 OLE 拖入仅处理 `CF_HDROP` 文件（复制语义），OLE 拖出源支持 `CF_HDROP`/`CF_UNICODETEXT` 但不提供虚拟文件/立即渲染图像且交互式 `DoDragDrop` 需桌面 STA 与消息泵、WinRT toast 的 COM 激活器/注册/参数解析/队列已实现但 Explorer 跨进程真实点击需桌面验证、命名管道仅在 `acquire_with_pipe`/`forward_activation_auto` 中启用（默认 API 保持 `WM_COPYDATA`）、IME 仅提供 IMM32 辅助而不实现完整 TSF/候选 UI；`trel-platform-macos` 是独立 macOS 平台原语 crate（NSWindow 窗口标志/可见性/hidesOnDeactivate、Dock badge/attention、NSStatusItem 托盘/菜单、通知校验/展示与点击激活 delegate、GPUI 安全 Dock reopen 观察器、Carbon 快捷键、flock+Unix socket 单实例、钥匙串、bundle 字体路径；真实通知横幅/点击需已打包签名 `.app`，代码签名/公证流水线不在仓库内），`trel-platform-linux` 是零依赖 Linux 平台 crate（真实单实例/EWMH 窗口标志/`notify-send`/`secret-tool`/XDG 路径/快捷键解析/托盘模型；Linux 全局快捷键与 StatusNotifierItem 托盘后端仍为明确 `Unsupported` 边界），GPUI 窗口标志/可见性/失焦隐藏在 Windows（HWND）与 macOS（NSWindow）接线，但 mock 平台无原生句柄，真实 GPUI 窗口/桌面交互/候选窗仍需桌面验证；生成器仅支持单个 `table` 屏 + 至多一个 `form` 对话框，`app.store` 支持 `memory`（默认，生成 `ViewCache` 增量视图代码）与 `sqlite`（`trel-store`/`trel-store-sqlite`，安全项目相对 `store_path`，`TREL_STORE_PATH` 覆盖；仅持久化记录行、整集合事务替换、无迁移/加密），`app.theme` 接受项目内相对 `.toml` 主题路径（内置 `design/tokens.toml` 或自定义；拒绝绝对路径、`..` 与逃逸符号链接，`TREL-SPEC-0013`），主题可声明 `[dark.*]` 暗色 token、`[css]` 自定义变量与 `[component.<key>]` 白名单组件覆盖；Map/WebView/Video 为占位或受限嵌入。详见 `docs/README.md`「当前状态与边界」。不要顺手引入无关依赖、前端打包链或平台级功能。

## Lightweight workflow

- 默认单人改动：直接改代码并增改测试，运行 `sh scripts/check.sh`，按 `REVIEW.md` 做本地评审，然后提交并推送到默认分支 `main`。低/中风险改动不需要 Issue、分支或 PR。
- Issue 是可选的跨会话想法/任务记录；有用时用 `Refs #N` 引用，不要求每个提交关闭 Issue。
- 高风险改动（路径见 `REVIEW.md`）：短生命周期分支 → 本地 `sh scripts/check.sh` → PR 附验证证据、风险等级与回滚方案且 CI 通过 → 新上下文对抗式评审（fresh-context adversarial review）→ 发布前预发布并确认回滚（通常 revert PR）。
- 缺陷修复先写一个失败的回归测试。不做无关重构；新想法另开任务/Issue。
- 同一评审意见重复出现时，将其固化到 `REVIEW.md`、lint 规则或测试中。
- 单人维护仓库不要求 1 个 approval（GitHub 不允许自我 approve）；外部贡献者 PR 必须有人类评审，AI 评审不能替代人类批准。
- 发布：更新 `docs/CHANGELOG.md`，按需升级 workspace 版本并刷新 `Cargo.lock`，打 tag 并通过 GitHub Release 发布说明（项目尚未发布到 crates.io）。高风险改动先预发布。

## Risk levels

| 风险 | 示例 | 门禁 |
|---|---|---|
| 低 | 文档、注释、测试、示例、不改变行为的清理 | 统一检查通过 |
| 中 | 常规功能、缺陷修复、小幅依赖更新 | 统一检查 + 按 `REVIEW.md` 评审 + 自审 diff |
| 高 | `.github/workflows/`、`Cargo.toml`/`Cargo.lock`/各 crate manifest、`crates/trel-core` 公开 API、`crates/trel-spec`/`crates/trel-codegen` 规格与生成契约、`crates/trel-proto`/`crates/trel-runtime/src/session.rs`/`crates/trel-cli/src/client.rs` 会话协议、`crates/trel-cli/src/main.rs` 与 `crates/trel-render-html/src/lib.rs` 预览鉴权与 HTML 安全、生成契约文件 | 以上 + PR + CI + 新上下文评审 + 预发布 + 回滚 |

安全漏洞不要公开提 Issue；仓库目前没有 `SECURITY.md`，请私下联系维护者（或在 GitHub 启用私密漏洞报告后通过该渠道提交）。

## Done

- 已附上验证证据（实际运行 `sh scripts/check.sh` 的结果；缺失工具链时如实说明具体失败）。
- 已新增或更新测试；缺陷修复包含先失败的回归测试。
- 改动范围与任务一致，`git status` 中没有无关修改。
- 用户可见行为/文档/CHANGELOG 已在相关处更新。
