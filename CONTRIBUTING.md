# 参与贡献

感谢帮助改进 Trel。

- 新功能或较大改动请先开 Issue 对齐范围。一个 PR 只做一件事；不要混入无关重构。
- 缺陷修复请先补一个失败的回归测试。
- 提交 PR 前运行完整检查，并把输出作为证据附在 PR 中：

  ```sh
  sh scripts/check.sh
  ```

  （环境要求 Rust 1.85+、rustfmt、clippy；Windows 请用 Git Bash 运行脚本。）

  测试分层、跨平台注意事项与如何更新 HTML 结构摘要见 [TESTING.md](TESTING.md)。

- 在 PR 描述中说明风险等级与回滚方式（revert 本 PR、禁用特性或重新发布上一版本）。
- 欢迎 AI 生成的代码，但提交者必须理解代码并对其负责。AI 评审不能替代人类评审。
- 安全漏洞：不要公开开 Issue。请私下向维护者报告（若仓库启用 GitHub 私密漏洞报告，请优先使用；见 `SECURITY.md`（若存在））。
- 外部贡献者 PR 合并前必须经过人类评审；仅通过 CI 或 AI 批准不算批准。
- 文档语言：用户文档（README 等）使用中文；代码注释/doc comment 与 `CHANGELOG.md` 使用英文。高风险路径见 `REVIEW.md`。
