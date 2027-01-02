# Security Policy

## 报告漏洞

请不要为安全漏洞创建公开的 GitHub Issue。

请优先使用仓库的 GitHub 私密漏洞报告渠道：

- <https://github.com/Yunshiro/trel/security/advisories/new>

如果该入口暂不可用，请联系仓库维护者私下沟通，并尽量包含：

- 受影响的 crate / 文件 / 版本或提交
- 复现步骤或 PoC
- 可能的影响范围
- 建议的修复方向（可选）

## 范围

Trel 当前为 0.x 开发阶段，安全相关的高风险路径包括但不限于：

- 会话协议与 token 校验（`crates/trel-proto`、`crates/trel-runtime`、`crates/trel-cli`）
- 交互式 HTML 预览鉴权、HTML/CSS 转义与 URL allowlist（`crates/trel-render-html`、`crates/trel-cli`）
- 检查点恢复、身份/taint 处理与分块恢复限制
- 自定义主题路径校验与 CSS 注入防护（`crates/trel-spec`、`crates/trel-theme`）
- 平台原语中的文件路径、IPC、注册表/钥匙串和拖放数据处理

完整的评审重点见 [`REVIEW.md`](REVIEW.md)。
