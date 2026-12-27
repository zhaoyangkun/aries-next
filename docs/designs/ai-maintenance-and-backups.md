# 第三批：AI 内链、内容巡检与完整备份 — 技术设计

> 最后验证日期：2026-12-27

本文约定可审阅的 AI 内链建议、可重复执行的内容健康巡检，以及由 Owner 主动触发的数据库与媒体完整归档。实现遵循「AI 只建议、人决定是否修改正文」和「备份默认包含敏感配置、仅限 Owner」两条边界。

## 1. 背景与目标

现有 AI 能力覆盖编辑器改写、摘要、元数据、标签和导读，但缺少发布后的内容维护；部署脚本具备备份能力，Admin 尚无统一入口。

成功标准：

- 管理员可针对当前文章生成内链建议，查看原句、建议锚文本、目标文章和理由，经 Preview 后显式 Accept/Reject。
- 内容巡检能发现过期内容、缺失 SEO 元数据、失效站内链接和图片 Alt 问题；结果可按文章与严重级别筛选、忽略和重新扫描。
- AI 调用具备独立 Feature Switch、Prompt Version、Model/Usage/Latency/Error Audit，失败进入任务中心。
- Owner 可在 Admin 创建、下载和删除 ZIP 备份；归档包含全部数据库表、Migration 清单与媒体文件，并提供完整性校验信息。
- 备份失败不留下 Ready 记录或可被误下载的半成品，下载不暴露服务器路径，操作写 Audit。

## 2. 方案

### 方案 A（推荐）：建议工作流 + 确定性巡检 + 可移植逻辑归档

AI 输出结构化建议，正文更新仍走现有编辑器和乐观锁；巡检规则优先使用确定性代码，AI 仅补充语义建议。Backup Worker 用 SQLx 将各表导出为 JSON，复用 `MediaStorage::get` 读取 Local/S3 对象，在临时目录生成 ZIP 后原子改名。

- 优势：不引入 Model Vendor 依赖或 `pg_dump` Binary，Local/S3 行为一致，结果可测试，适配现有容器。
- 代价：逻辑备份不是 PostgreSQL 物理快照；恢复需要按 Manifest 和 Migration 执行受控流程，首版不提供一键 Restore。

### 方案 B：AI 自动改正文 + 调用 `pg_dump`

允许 AI 直接写回文章，并在 Server 容器调用 PostgreSQL Client。

- 优势：自动改正文操作少，`pg_dump` 是标准数据库备份格式。
- 代价：AI 误修改风险高；容器需安装与 Server 兼容的 Client，媒体备份仍需另行实现。

### 方案 C：接入外部内容审计和备份 SaaS

把正文和配置发送给外部服务，由平台保存备份。

- 优势：平台能力丰富。
- 代价：敏感数据和密钥暴露面大，可用性与成本受第三方约束。

**选型理由**：采用方案 A。它保留人工内容决策，备份覆盖整个应用数据边界且无需新增系统依赖。归档明确标记格式版本，为后续独立 Restore Tool 保留稳定契约。

## 3. 数据模型

Migration `202612260003_ai_maintenance_and_backups.sql`：

### 3.1 AI 与内容建议

`ai_requests.feature` 和 `AiFeature` 增加 `editor_internal_links`、`content_audit`；AI Setting Toggles 增加对应开关，默认关闭，不改变既有功能默认值。

`content_suggestions`：

- `id`、`article_id`、`kind`（`internal_link/stale_content/broken_link/missing_metadata/missing_alt`）；
- `severity`（`info/warning/blocker`）、`status`（`pending/accepted/dismissed/resolved`）；
- `source_excerpt`、`suggested_anchor`、`target_article_id`、`message`、`reason`；
- `content_hash`、`created_by`、`created_at/updated_at`。

`target_article_id` 引用文章并 `ON DELETE CASCADE`，只允许已发布且非当前文章。`content_hash` 用于提示文章已变化，不自动删除旧建议。同一文章、Kind、目标、Anchor、Hash 建去重依据，重新扫描复用记录并更新检测时间，已 Dismissed 不自动恢复为 Pending。

### 3.2 备份

`site_backups`：`id`、`status`（`running/ready/failed`）、`file_name`、`size_bytes`、`sha256`、`table_count`、`media_count`、`error`、`created_by`、`started_at/completed_at/created_at`。

> 2026-12-27 扩展（`migrations/202612270001_media_backup_pat_totp.sql`）：新增 `trigger_source`（`manual/scheduled`）与远端同步状态列 `remote_status`、`remote_key`、`remote_synced_at`、`remote_error`；调度周期、本地/远端保留份数与 S3 异地同步目标（`s3_secret_key` 为 write-only Secret）统一存放在 `setting_groups.backup`。

文件系统路径由受信 `BACKUP_DIR` 和备份 ID 推导，不存入公开 DTO。新增 `BACKUP_DIR`（默认 `./data/backups`）和 `BACKUP_RETENTION`（默认 5，允许 1–20）。Job Kind 增加 `ai_internal_links`、`content_audit`、`subscription_dispatch/notification` 的上一批取值，以及 `site_backup`。

ZIP 结构：

- `manifest.json`：`format_version`、应用版本、创建时间、Schema、每表字段/类型/行数、表/媒体总数、逐文件 SHA-256 清单和「包含敏感配置」标识；
- `database/{table}.json`：当前 Schema 每张基础表的完整行数组，包含 `_sqlx_migrations`；
- `migrations/`：编译进 Binary 的 SQLx Migration 原文；
- `media/{object_key}`：数据库中未删除媒体资产对应的原始字节。

数据库导出使用受信 Schema/表名的安全 Identifier Quote 和 `SELECT to_jsonb(row)`，不对用户输入拼接 SQL。每表分批读取并写临时文件，媒体逐个异步读取落临时目录；`spawn_blocking` 仅负责 ZIP 压缩和 Hash。成功后 fsync/原子 rename 并将记录置 Ready；失败删除 Working Directory 与半成品。

## 4. 接口契约

### 4.1 AI 内链

- `POST /api/admin/articles/{id}/internal-links`：基于最近保存的文章版本创建 `ai_internal_links` Job 并返回任务 DTO；需要 `content:manage`。编辑器先保存未提交修改，再生成和应用建议。
- `GET /api/admin/articles/{id}/suggestions?kind=&status=`：分页返回建议，不包含 Prompt。
- `POST /api/admin/suggestions/{id}/accept` 与 `/dismiss`：只改变建议状态，不直接更新正文。
- AI 输入只包含当前文章必要片段和候选已发布文章的 `id/slug/title/summary`，候选数量、正文长度和输出条数有硬上限；Prompt 明确把正文视为不可信数据。
- Provider 必须返回约定 JSON；目标 ID 不在候选集合、Anchor 为空或原句不匹配的建议丢弃并记 `invalid_output`，不能生成任意 URL。

Accept 在编辑器中显示替换前后 Diff；只有 `source_excerpt` 唯一匹配时才允许替换，实际保存仍调用既有 Article Update 并携带最新 `expected_version`。0 处或多处匹配提示手工定位。文章 Hash 已变化时要求重新扫描。

### 4.2 内容巡检

- `POST /api/admin/content-audits`：`scope` 为单篇或全部已发布，`include_ai` 默认 false；创建 `content_audit` Job。
- `GET /api/admin/content-audits/suggestions`：按文章、Kind、Severity、Status 分页筛选。
- 批量扫描先运行确定性规则；`include_ai = true` 时对明确选择的少量文章补充语义建议，单批最多 20 篇并写独立 AI Audit。
- 过期阈值沿用 Site Setting；站内链接和 SEO/Alt 规则复用第一批预检定义。内容修复后重新扫描将对应 Finding 置 Resolved。

### 4.3 完整备份

所有端点要求已认证且 Role 为 `owner`，不能仅凭通用 `settings:manage`：

- `POST /api/admin/backups`：创建 Running 记录并入队，返回 Backup DTO；已有 Running 时返回 409。
- `GET /api/admin/backups`：按创建时间倒序返回状态、大小、数量、Hash、错误和时间，不返回路径。
- `GET /api/admin/backups/{id}/download`：仅 Ready 可下载，`Content-Disposition: attachment`、`Cache-Control: no-store`，文件名使用安全白名单。
- `DELETE /api/admin/backups/{id}`：删除 Ready/Failed 记录及对应文件；Running 不可删除。
- `POST /api/admin/backups/{id}/sync`（2026-12-27 扩展）：将指定 Ready 本地备份手动同步/重试至 S3 异地存储；同步失败不影响本地 Ready 终态，并触发 `backup.remote_sync_failed` Webhook。
- `POST /api/admin/backups/s3/test`（2026-12-27 扩展）：测试已配置（或提交）的 S3 异地存储连通性。

上述备份端点均强制要求 Owner 交互式 Cookie Session（拒绝 PAT）。创建、下载、同步和删除均写 Audit。备份归档包含 SMTP/AI 等配置，API 永不内联展示数据库 JSON；下载响应不经过参数日志记录 Body。超过 Retention 时仅清理最旧 Ready 文件，失败先记日志，不删除正在下载或 Running 的文件；删除备份时会尽力清理对应的远端 S3 对象。

## 5. 组件设计

- `core/content_suggestions.rs`：Suggestion、Audit Query、状态迁移与 Repository Contract。
- `infra/content_suggestions.rs`：去重、分页、状态更新和内容 Hash 校验。
- `server/ai_maintenance.rs`：候选裁剪、Prompt Version、结构化输出校验、AI Request Audit；与 HTTP 解耦以便 Unit Test。
- `server/content_audit.rs`：确定性巡检规则和扫描装配；与发布预检共享规则定义，避免结论不一致。
- Admin `ArticleAiAssistDialog` 增加内链视图，独立 `pages/content-health` 提供巡检结果；Diff 和 Accept 复用编辑器状态。
- `core/backups.rs`、`infra/backups.rs`：Backup 记录和查询 Contract。
- `server/backup/`：Database Exporter、Media Exporter、Archive Writer 分模块；Worker 只负责编排和错误回写。
- Admin `pages/system/backups`：创建、状态轮询、下载和删除，明确显示敏感数据提示与失败原因。

## 6. 关键流程

1. 内链：管理员发起 → Job 读取快照与候选 → Provider Chat → JSON 白名单校验 → 保存 Pending 建议并记录 Usage → 用户 Preview Diff → Accept 后先更新编辑器并通过现有 Save 流程持久化 → 保存成功后标记建议 Accepted；保存冲突时不改变建议状态。
2. 巡检：选择范围 → 创建 Job → 逐篇运行确定性规则 → 可选 AI 规则 → Upsert 建议 → Job Result 写入扫描/新增/解决/失败数量 → 页面展示并可忽略或重扫。
3. 备份：Owner 创建 → Running 记录 + Job → 分批导出表与媒体到临时目录 → 写 Manifest → 压缩、Hash、原子改名 → Ready + Job Result → Owner 下载；任一步失败均清理并标 Failed。
4. 恢复边界：从归档 Manifest 确认版本与 Hash → 在隔离环境应用 Migration → 按外键依赖导入 JSON → 恢复 Media Object → 校验行数、Hash 和引用。首版只提供归档与校验信息，自动 Restore Tool 另行设计。

## 7. 风险与回滚

| 场景 | 影响 | 应对 |
|---|---|---|
| Prompt Injection 或 hallucinated link | 错误建议进入编辑器 | 正文标记为不可信、候选 ID 白名单、JSON Schema 校验、人工 Diff |
| 全量 AI 巡检成本高 | Token 与延迟增加 | 默认仅确定性规则，AI 显式开启且单批最多 20 篇 |
| 文章扫描后继续变化 | 建议不再适用 | Content Hash 检查，Accept 前要求重新扫描 |
| 备份包含密钥或个人数据 | 下载后的敏感归档泄露 | Owner 限制、no-store、Audit、UI 明示，保留期默认 5 份 |
| 大站点备份耗尽内存或磁盘 | Worker/宿主机受影响 | 分批与临时文件流式处理、单 Running、失败清理；后续增加配额监控 |
| 导出期间数据持续写入 | 表间不是同一物理快照 | 使用单 DB Transaction 的 Repeatable Read 导出表，媒体按导出时资产清单读取并校验 |
| 媒体在导出时被清理 | 归档缺文件 | 资产软删除/清理协调；缺失使备份 Failed，不生成虚假 Ready |
| 回滚应用 | 新任务无法被旧 Worker 识别 | 回滚前完成或忽略新任务；保留表和归档，旧 Worker 对未知 Kind 记录失败而不丢数据 |

## 8. 测试策略

- Unit：Prompt 输出解析、候选白名单、原句唯一匹配、巡检规则、Suggestion 状态机、Identifier Quote、Manifest/Hash。
- DB Integration：建议去重、已忽略不复活、Content Hash、Backup 状态与并发创建、全表分批导出。
- Storage Test：Local/S3 Mock 读取、缺失媒体失败、ZIP 条目与 SHA-256、半成品清理、Retention。
- Contract：非 Owner 403、下载安全 Header、路径不泄露、Audit、AI Feature Disabled、单 Running 409。
- 前端 Vitest：Diff 可用条件、扫描 Loading/Error、筛选和备份状态轮询。
- 人工/E2E：使用 Fake Provider 完成建议 Accept/Reject；真实 Local 与可用 S3 各生成一次归档并解压核对；在隔离数据库完成恢复演练后才认定备份可用。

## 9. 不在范围

- 不允许 AI 自动发布、覆盖、删除正文或自动接受建议。
- 不做外部链接全网爬取、抄袭检测、事实正确性保证或无限量定时 AI 扫描。
- 首版不做 Admin 一键 Restore、跨 PostgreSQL 大版本物理恢复、增量备份或客户端侧异地加密上传（定时自动备份与 S3 兼容异地同步已于 2026-12-27 补齐）。
- 不用逻辑归档替代部署侧定期离线备份；两者保留不同恢复用途。
