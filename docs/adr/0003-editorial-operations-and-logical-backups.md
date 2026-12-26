# ADR 0003：以统一任务与人工建议扩展内容运营能力

> 最后验证日期：2026-12-26。

## 状态

已接受。

## 背景

后台需要全局搜索、任务治理、发布预检、首页策划、邮件订阅、AI 内链、内容巡检和整站备份。若各功能分别建立任务、通知和状态模型，会产生重复 Worker、不同权限口径和无法追踪的异步操作。

## 决策

- 继续使用 Modular Monolith；Domain Contract 位于 `core`，PostgreSQL 实现位于 `infra`，HTTP 与 Worker 编排位于 `server`。
- 所有耗时运营操作复用 `background_jobs`，任务中心提供统一状态、结果摘要、失败重试与日志追踪；原始 Payload 和内部错误不进入 Admin DTO。
- 发布预检由纯 Domain Rule 与 Server 强制检查共同承担；AI 内链和巡检只生成建议，正文必须经编辑器与乐观锁保存。
- 首页使用白名单 Section，而非任意 Page Builder；本地收藏与阅读进度仅存浏览器。
- 邮件订阅使用 Double Opt-in、限流、Captcha、签名退订和事务化投递去重。
- Admin 备份使用可移植 ZIP：Repeatable Read 数据库 JSON、Migration 原文、媒体与 SHA-256 Manifest；仅限 Owner。它补充部署侧 `pg_dump` 与 Volume 备份，不取代离线灾备。

## 后果

- 新任务类型必须同步 Job Kind、数据库约束、Worker、任务标签和安全错误映射。
- AI 新能力必须配置独立 Feature Switch、Prompt Version、请求审计和结构化输出白名单。
- 逻辑备份包含 SMTP、AI 与个人数据，必须限制下载权限、禁止缓存并记录 Audit。
- 一键 Restore 不在当前范围；恢复工具需要根据 Manifest 单独设计和演练。

## 验证

三份设计位于 `docs/designs/`。实现必须保留 PostgreSQL Contract、Fake Provider AI 场景、真实 ZIP 下载与 Hash 校验，以及前端 Desktop/Mobile 主流程验证。
