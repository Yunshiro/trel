# 版本、兼容性与发布策略

本文档说明 Trel 在 `0.1.0` 未发布公共 alpha 阶段的版本号、兼容性、MSRV、依赖锁定、
弃用与发布预期。它不改变 `NATIVE_RENDERER_GAP.md` 中的功能边界，也不构成 1.0 稳定 API 承诺。

## 1. 当前版本状态（0.1.0）

- 工作区所有 crate 共享 `[workspace.package] version = "0.1.0"`，尚未发布到 crates.io；
  发布状态以 `CHANGELOG.md` 顶部与 git tag 为准。
- `0.1.0` 是公共 alpha：公开 API、`app.toml` 规格细节、生成代码形状、CLI 输出、会话协议与
  原生渲染器都可能在后续 `0.x` 版本变更。
- 各 crate 版本一起升级（workspace 统一版本），不单独发布某一个 crate 的版本；实验性的
  `trel-render-gpui` 同样跟随工作区版本，但保留独立的 `rust-version = "1.100"`。
- 当前唯一支持的安装/依赖方式是 git（见下节）；`README`/脚手架中的 `trel = "0.1.0"` 是
  为未来 crates.io 发布预留的版本号，现阶段不要假设 crates.io 可解析。

## 2. MSRV 与工具链

| 范围 | 最低 Rust | 说明 |
|---|---|---|
| 工作区其余 crate（`trel`、`trel-core`、`trel-theme`、`trel-render-html`、`trel-spec`、`trel-codegen`、`trel-runtime`、`trel-test`、`trel-macros`、`trel-proto`、`trel-cli`） | **1.85** | `Cargo.toml` 的 `rust-version.workspace = true`；CI `msrv` 作业校验 `cargo check --workspace --all-targets --locked --exclude trel-render-gpui --exclude trel-contract-tests --exclude trel-bench` |
| `trel-render-gpui` | **1.100** | 依赖 GPUI 0.3.0；GPUI 跟踪最新 stable 且无 MSRV 保证，其依赖图当前需要 Rust 1.100+ |
| `trel-contract-tests`、`trel-bench` | **1.100** | 测试/基准依赖 `trel-render-gpui`；不参与 1.85 MSRV 作业 |

- 1.85 校验不覆盖原生渲染器及其测试/基准；使用原生后端的应用必须以 1.100+ 工具链构建。
- GPUI 0.3.0 不是 Trel 自身控制的依赖，升级 GPUI（例如 0.3.x 依赖变动）可能提高
  `trel-render-gpui` 的 MSRV 或带来 API 破坏；每次升级都会在 `CHANGELOG.md` 记录，并按需
  调整 `rust-version` 与 CI MSRV 排除列表。不要假设 `trel-render-gpui` 会为支持旧 stable
  而回退 GPUI。
- 不承诺支持比 MSRV 更旧的工具链；CI 在 Ubuntu 上验证 1.85（排除原生 crate），其余矩阵
  使用当前 stable。

## 3. 0.x 兼容性预期

采用语义化版本的思想，但 0.x 阶段规则更宽松：

- **0.x.y（补丁）**：只做缺陷修复、安全修复、文档/测试/基准更新与不改变公开契约的性能改进；
  不应引入有意的公开 API/规格/协议破坏。确需破坏时在 `CHANGELOG.md` 的 `Fixed`/`Changed`
  明确说明并提升次版本号。
- **0.x.0（次版本）**：允许破坏性变更（公开 Rust API、默认生成代码、CLI 参数/输出、
  `app.toml` 字段语义、主题 token、原生角色支持矩阵、会话协议等）；破坏性变更必须写入
  `CHANGELOG.md`，涉及用户操作/迁移的同步更新 `README.md`、`NATIVE_RENDERER_GUIDE.md` 或
  `NATIVE_RENDERER_GAP.md`。
- **1.0 之后**：遵循 SemVer；公开 API 破坏需要主版本号升级。
- **稳定性分层**（0.x 内也不应无故破坏的契约）：
  - 语义树基础模型（`Node`、`Role`、`NodeState`、`Action` 变体与 `Role::ALL` 的 94 个角色）
    尽量只增不删；新增 Role/Action 视为次版本变更，契约测试 `trel-contract-tests` 会提示
    需要同步 schema/HTML/GPUI 映射与文档。
  - 会话协议检查点格式带 `version` 字段；不兼容的检查点格式会明确拒绝并报
    `checkpoint/version`，不静默错误恢复。
  - `app.toml` 诊断码（`TREL-SPEC-*`、`TREL-GEN-*`）视为可依赖的稳定接口；新增码可以，
    重命名/删除按破坏性变更处理。
  - HTML 预览与主题默认 token 值可能随视觉修复微调，但 `trel-theme` 的 CSS 变量命名是
    主题文件的公开契约；重命名变量按破坏性变更处理。
- `trel-render-gpui` 明确标记为实验性 T0：其模块/类型/渲染行为与支持角色集合可在 0.x 次版本
  中变动；只保证当前 `SUPPORTED_ROLES` / `fallback_roles()` 查询结果与文档一致，不保证
  原生渲染逐像素等同 HTML 预览。

## 4. Git / tag / 锁文件锁定

由于尚未发布 crates.io，推荐并支持以下锁定方式：

```toml
# 推荐：锁定到不可变提交
trel = { git = "https://github.com/Yunshiro/trel.git", rev = "<full-commit-sha>" }
# 次选：锁定到发布 tag；不要依赖会移动的分支名（main/master）
trel = { git = "https://github.com/Yunshiro/trel.git", tag = "v0.1.0" }
```

- 发布时在对应提交上打 `vX.Y.Z` tag 并通过 GitHub Release 说明变更；不要在已有 tag 上移动
  或重写提交。预发布可先打预发布 tag 并在 `CHANGELOG.md` 标注。
- 应用必须提交自己的 `Cargo.lock`，CI/构建使用 `--locked`；Trel 仓库内所有检查命令同样
  使用 `--locked`。`Cargo.lock` 仅在 manifest 变更（新增/删除依赖或新成员 crate）时更新。
- 多个 crate 一起引用时，确保全部使用同一 `rev`/`tag`，避免 `trel-core` 与
  `trel-render-gpui` 版本错配。原生后端还要求应用侧 GPUI 为兼容的 `0.3.0`。
- 本地开发可用 `path` 依赖；提交到生产项目时改回 `rev`/`tag` 或 vendored 锁定。

## 5. 弃用与破坏性变更流程

- 在 0.x 公共 alpha 阶段不承诺固定弃用窗口；可行时优先保留至少一个次版本的兼容层或旧入口。
- 计划弃用公开 API 时：在代码添加 `#[deprecated(note = "...")]`（或文档说明替代路径），在
  `CHANGELOG.md` 的 `Deprecated` 段说明迁移方式，并更新相关文档/示例；不要静默删除或静默
  改变语义。
- 移除已弃用 API、改变默认值/输出或提升 MSRV 时，写入 `CHANGELOG.md`；涉及用户迁移的同步
  更新 `README.md`、`NATIVE_RENDERER_GUIDE.md`、`BENCHMARKS.md` 或 `TESTING.md`。
- 安全修复优先于兼容性：涉及预览鉴权/转义、协议 token、检查点恢复身份/污点等高风险路径的
  修复可以较快发布，但仍需记录在 `CHANGELOG.md`，并按 `REVIEW.md` 走高风险评审流程。
- 同一评审意见重复出现时，按 `AGENTS.md` 固化到 `REVIEW.md`、lint 或测试（例如契约测试
  与基准回归）。

## 6. 发布检查清单

项目尚未发布到 crates.io；GitHub Release 发布前至少完成：

1. 更新 `CHANGELOG.md`（`0.1.0 - Unreleased` 改为发布日期/版本，新增内容使用英文）。
2. 按需升级 workspace 版本并刷新 `Cargo.lock`（仅 manifest 变更时）。
3. 运行统一检查（CI 或本地 `sh scripts/check.sh`；Windows 可分别运行等价的 cargo 命令），
   确认 `--locked` 全绿。
4. 确认 `cargo test -p trel-render-gpui --locked`、`cargo test -p trel-contract-tests --locked`
   与 `cargo run -p trel-bench --release -- --quick` 通过；更新 `BENCHMARKS.md` 基线时注明机器/
   配置与日期。
5. 核对 `NATIVE_RENDERER_GAP.md`、`README.md`、`NATIVE_RENDERER_GUIDE.md` 的角色矩阵/边界与
   当前代码一致（`SUPPORTED_ROLES`、94 个 Role、MSRV、测试/CI 作业）。
6. 在目标提交打 `vX.Y.Z` tag，通过 GitHub Release 发布说明；高风险改动先预发布并按回滚方案
   验证。项目尚未发布 crates.io，不要执行 `cargo publish`。
