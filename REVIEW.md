# Review focus

- 只报告影响行为、数据、API 兼容性、安全，或文档/示例正确性的问题。
- 不报告格式、命名、风格、死代码或已由 linter 覆盖的问题。
- 每条 finding 必须包含：`file:line`、具体失败场景（最好有失败的测试）、以及是否为既有问题（pre-existing）。
- nit 最多 2 条。跳过生成文件（`examples/tasks/src/generated/`、`examples/tasks/tests/generated_tasks.rs`、`examples/tasks/previews/`）、锁文件（`Cargo.lock`）、vendored 代码与构建产物（`target/`）；仅当锁文件相对 manifest 过期时才报告。
- 高风险路径：
  - `.github/workflows/`（CI/发布工作流）
  - `Cargo.toml`、`crates/*/Cargo.toml`、`examples/tasks/Cargo.toml`、`Cargo.lock`（manifest 与锁文件）
  - `crates/trel-core/src/`、`crates/trel/src/`（公开 API、语义树模型、序列化契约）
  - `crates/trel-spec/src/`、`crates/trel-codegen/src/`、`crates/trel-cli/src/scaffold.rs`（`app.toml` schema/诊断、代码生成与脚手架契约）
  - `crates/trel-proto/src/`、`crates/trel-runtime/src/session.rs`、`crates/trel-cli/src/client.rs`（本机会话协议、token 校验、超时与生命周期）
  - `crates/trel-cli/src/main.rs`、`crates/trel-render-html/src/lib.rs`（`preview --serve` 鉴权、`Host`/`Origin`/`Content-Type` 校验、HTML 转义、URL allowlist 与预览 token 注入）
  - `examples/tasks/app.toml`、`examples/tasks/src/generated/`、`examples/tasks/tests/generated_tasks.rs`（规格与生成契约，漂移检查依赖）
- 结束时按严重级别汇总 finding 数量。若无问题，写：`No issues`。
