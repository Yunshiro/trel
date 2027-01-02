# Trel 示例

| 示例 | 说明 | 运行 |
|---|---|---|
| [`tasks/`](tasks/) | 内存版 Tasks 应用：`app.toml` + `rules.rs` 生成的 `table + form` CRUD 示例，覆盖筛选、排序、多选、批量操作、确认删除、toast、undo/redo 与语义快照 | `cd tasks && ../../target/debug/trel gen && ../../target/debug/trel test` |
| [`tasks-sqlite/`](tasks-sqlite/) | Tasks 的 SQLite 持久化版本：演示 `store = "sqlite"`、生成的 `store.rs`、重启恢复、跨重启 undo/redo 与增量视图测试 | `cd tasks-sqlite && ../../target/debug/trel gen && ../../target/debug/trel test` |
| [`dashboard/`](dashboard/) | 原生 wgpu 交互式 Dashboard：不经过生成器/HTML，直接构造语义树并用 `run_dynamic` 驱动侧栏、KPI 卡片、图表、表格搜索筛选和设置页；支持离屏 PNG 快照 | `cargo run -p dashboard-app --locked` |
| [`erp/`](erp/) | 原生 ERP Lite：直接实现 `App` trait 并用 `Session` 驱动采购审批/收货、库存、发票、供应商、审计和设置；支持 intent、undo/redo/checkpoint 与快照 | `cargo run -p erp-app --locked` |

## 相关文档

- [README](../README.md) / [中文 README](../README.zh.md)
- [使用指南](../docs/guide/usage.md)
- [原生渲染器说明](../crates/trel-render-wgpu/README.md)
- [Dashboard 示例说明](dashboard/README.md)
- [ERP Lite 示例说明](erp/README.md)
- [Tasks 开发说明](tasks/AGENTS.md)
- [Tasks SQLite 开发说明](tasks-sqlite/AGENTS.md)
