# Trel 文档

Trel 是语义驱动的 Rust UI 组件库与确定性无头运行时。根目录 [README（English）](../../README.md) / [README（简体中文）](../../README.zh.md) 提供入口和快速开始，本目录提供进一步文档。

## 推荐阅读

1. [README.md](../../README.md) / [README.zh.md](../../README.zh.md) — 项目概览、快速开始、安装与 Skill 使用
2. [usage.md](usage.md) — 完整使用指南：两种开发方式、语义树、主题、渲染、测试、CLI、边界
3. [trel-render-wgpu README](../../crates/trel-render-wgpu/README.md) — 原生渲染器架构、运行命令、已知限制
4. [NATIVE_WGPU_RENDERER_PLAN.md](../../.opencode/docs/NATIVE_WGPU_RENDERER_PLAN.md) — 原生 wgpu 渲染层设计背景
5. [WGPU_94_ROLE_PARITY_PLAN.md](../../.opencode/docs/WGPU_94_ROLE_PARITY_PLAN.md) — 94 个 Role 的实现范围、状态与保留边界
6. [AGENTS.md](../../AGENTS.md) / [REVIEW.md](../../REVIEW.md) — 仓库开发约定和高风险评审路径

## 项目与贡献

- [CHANGELOG.md](../../CHANGELOG.md) — 版本变更记录
- [CONTRIBUTING.md](../../CONTRIBUTING.md) — 开发、测试和贡献流程
- [SECURITY.md](../../SECURITY.md) — 漏洞报告方式
- [skills/trel/SKILL.md](../../skills/trel/SKILL.md) — 给 AI Agent 的 Trel Skill

## 快速定位代码

| 主题 | 位置 |
|---|---|
| 94 个 Role、Node、Action、状态 | `crates/trel-core/src/` |
| 类型化组件 builder | `crates/trel-core/src/builders.rs` |
| 组件 schema / props 校验 | `crates/trel-core/src/props.rs` |
| 主题与 token | `crates/trel-theme/src/` |
| 确定性运行时、Session、检查点 | `crates/trel-runtime/src/` |
| HTML 预览渲染器 | `crates/trel-render-html/src/` |
| 原生 wgpu 渲染器 | `crates/trel-render-wgpu/src/` |
| CLI 与内嵌帮助 | `crates/trel-cli/src/` |
| 规格与代码生成 | `crates/trel-spec/src/`、`crates/trel-codegen/src/` |
| 平台原语 | `crates/trel-platform-macos/`、`crates/trel-platform-windows/`、`crates/trel-platform-linux/` |
| 示例应用 | `examples/tasks/`、`examples/tasks-sqlite/`、`examples/dashboard/`、`examples/erp/` |

## 生成 Rust API 文档

```sh
cargo doc --workspace --no-deps --locked --open
```

`scripts/check.sh` 会以 `RUSTDOCFLAGS="-D warnings"` 检查文档链接与文档注释。
