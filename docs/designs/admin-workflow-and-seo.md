# 第一批：全局搜索、任务中心、发布预检与 SEO — 技术设计

> 最后验证日期：2026-12-26

本文面向 Backend、Admin 与 Public Web 的开发者，约定第一批能力的边界、数据契约、兼容策略和验收方式。实现顺序为数据模型与 Repository、API、Admin、Public Web、端到端验证。

## 1. 背景与目标

现有后台只有静态 Command 菜单，失败任务入口位于概览页；文章发布只校验基本完整性，公开站 SEO 主要复用标题与摘要。本批次建立统一的内容工作流，并保证 Slug 变更不破坏既有链接。

成功标准：

- `Ctrl/Cmd + K` 可同时检索菜单和文章、页面、日志、图库、友链、媒体，键盘可完成选择与跳转；空关键词不请求 Server。
- 所有 `background_jobs` 可在独立任务中心筛选、查看、重试和忽略失败任务，响应不暴露内部路径或 Secret。
- 编辑器能对未保存快照执行预检；发布和定时发布在 Server 复用同一校验，Blocker 不能被客户端绕过。
- 每篇文章支持独立 SEO Title、Description、Canonical 和 `noindex`；密码文章始终强制 `noindex, nofollow`。
- 已发布文章的 Slug 变更后，旧公开 URL 返回 301 到新 URL；多次变更不出现循环。

## 2. 方案

### 方案 A（推荐）：领域能力增量扩展

新增 Admin Search Repository 与独立的 Slug Redirect 存储，扩展 Job 和 Article 既有 Contract；预检使用纯 Domain Rule，HTTP 只负责装配和 DTO 转换。

- 优势：符合 Modular Monolith 依赖方向，可在 Contract Test 中覆盖权限、冲突和公开行为。
- 代价：需要修改 core、infra、server 与两端前端，变更面较大。

### 方案 B：在 HTTP 层组合既有列表接口

全局搜索由前端并发调用各模块列表 API，预检只在浏览器执行，重定向仅记录在前端。

- 优势：早期代码较少。
- 代价：请求放大、权限与结果格式不一致，预检可绕过，SSR 无法可靠发出 301。

### 方案 C：引入独立搜索与规则服务

使用外部搜索引擎和独立规则服务承载全部能力。

- 优势：可独立扩展。
- 代价：部署和一致性成本超出当前规模。

**选型理由**：采用方案 A。PostgreSQL 足以承载当前后台搜索，统一 Domain Rule 才能保证发布约束可靠，且不新增运行时服务。

## 3. 数据模型

Migration `202612260001_admin_workflow_and_seo.sql`：

- `articles` 新增 `seo_title text`、`seo_description text`、`canonical_url text`、`noindex boolean NOT NULL DEFAULT false`；分别限制 200、500、2048 字符。`NULL` 表示回退到现有标题、摘要和本站 Canonical。
- 新建 `article_slug_redirects`：`id`、`article_id`、`old_slug citext UNIQUE`、`created_at`；`article_id` 引用 `articles(id) ON DELETE CASCADE`。
- `background_jobs` 新增 `result jsonb`、`progress smallint NOT NULL DEFAULT 0`、`completed_at timestamptz`、`created_by bigint REFERENCES users(id) ON DELETE SET NULL`；`progress` 限定 0–100。

Slug 更新与重定向写入处于同一事务：锁定文章并校验乐观锁后，检查目标 Slug 不被其他文章或重定向占用；旧值非空且变化时写入或更新历史记录。重定向按 `article_id` 直接解析文章当前 Slug，不逐跳跟踪，因此不会产生链式循环。文章物理删除时级联删除历史记录。

Job 的 `result` 只保存可公开的摘要，例如数量、备份 ID 或资源 ID；原始 `payload` 不进入 Admin 响应。完成时 `progress = 100` 并写 `completed_at`，重试会清空旧结果和完成时间。

## 4. 接口契约

### 4.1 全局搜索

`GET /api/admin/search?q={keyword}&limit={limit}`，需要 `content:manage`。

- `q` Trim 后 1–100 字符，`limit` 默认 20、最大 50。
- 返回 `items: AdminSearchResult[]`：`resource_type`、`id`、`title`、`excerpt`、`status`、`url`、`updated_at`。
- `resource_type` 固定为 `article/page/journal/gallery/link/media`；`url` 仅为 Admin 内部路由。
- SQL 只使用参数化 `ILIKE` 与静态表片段，转义 `%`、`_` 和反斜杠；按类型限量后统一按相关性和更新时间排序。
- 空关键词、超长关键词返回 400 `INVALID_SEARCH_KEYWORD`；无权限返回 403。

静态菜单与主题命令仍在本地匹配；内容结果防抖 250ms，旧请求用 `AbortController` 取消，响应携带关键词并在前端丢弃过期结果。

### 4.2 任务中心

新增 `/api/admin/jobs`、详情、`/{id}/retry` 和 `/{id}` 删除端点；查询需要 `dashboard:view`，重试和删除失败任务沿用现有 Owner 级 `settings:manage` 权限。

- 列表支持 `page/page_size/kind/status`，稳定按 `created_at DESC, id DESC` 排序。
- DTO 返回 `id/kind/status/progress/result/attempts/max_attempts/run_at/error_message/timestamps`，不返回原始 `payload` 或数据库 `last_error`。`error_message` 按 Job Kind 映射为固定安全文案，原始错误只写服务端日志。
- 非终态运行任务提供有限轮询，页面隐藏后停止；失败任务可跳转已有 `job-{id}` 日志追踪视图。

### 4.3 发布预检

`POST /api/admin/articles/preflight` 接收 `article_id`（新建为 `null`）与编辑器当前 Article Payload，返回：

- `status: pass | warning | blocked`；
- `issues: { code, severity: blocker | warning, field, message }[]`；
- `checked_at`，不返回 Markdown 原文或渲染 HTML。

Blocker：标题或正文为空、标题/摘要超长、Slug 非法或被其他资源占用、Canonical 非 HTTP(S) 绝对 URL。Warning：缺少摘要/分类/标签/封面、SEO 标题或描述长度不合适、图片缺少 Alt、站内文章链接不存在。

发布和定时发布前从数据库读取最新快照并运行相同 Blocker；失败返回 409 `ARTICLE_PREFLIGHT_FAILED`，`details.issues` 使用同一结构。Warning 不阻断发布。现有 `validate_publish` 保留为 Repository 最后一道完整性约束。

### 4.4 SEO 与 Slug 跳转

文章 Create/Update/Response DTO 增加四个 SEO 字段，Public Detail 只增加公开安全字段。公开页按 `seo_title → title`、`seo_description → summary → site_description` 回退，Canonical 可为外部 HTTP(S) URL；`noindex` 与密码保护按 OR 计算。

`GET /api/public/article-redirects/{slug}` 在旧 Slug 存在且目标文章已发布时返回 `{ slug, target_path }`，否则 404。Nuxt 文章详情请求 404 后查询该端点；命中时以 `navigateTo(target_path, { redirectCode: 301 })` 结束 SSR 响应，客户端导航使用 replace。新 Slug 详情仍只返回 200，草稿、回收站和密码文章不改变重定向权限语义。

## 5. 组件设计

- `core/search.rs`：Admin Search Result、Query 与 Repository Contract，不包含 SQL 或 Axum 类型。
- `infra/search.rs`：跨内容表的参数化查询与行映射。
- `core/content.rs`：SEO 字段、Slug Redirect Contract 和预检值对象；纯函数只产出规则结果。
- `infra/content.rs`：文章更新、历史 Slug 和冲突检查共用事务。
- `server/http/search.rs`、`jobs.rs`：权限、参数、DTO 和错误映射。
- `server/http/articles.rs`：未保存快照预检，以及发布/定时发布的服务端强制检查。
- Admin `modules/search`、`modules/jobs`、`modules/articles/utils/preflight`：API、状态与展示逻辑分离；Command Panel 只负责组合。
- Public Web 文章页：SEO 映射和旧 Slug 301；通用 SEO 工具增加安全的 Canonical 规范化。

## 6. 关键流程

1. 搜索：打开面板 → 本地菜单立即过滤 → 关键词达到要求后防抖请求 → Server 校验权限并查询 → 按资源类型分组 → Enter 跳转并关闭面板。
2. 发布：点击发布 → 先 flush 自动保存 → 用当前快照预检 → 展示 Blocker/Warning → 无 Blocker 后调用既有状态命令 → Server 对最新版本复检 → 发布成功并记录 Audit。
3. 修改 Slug：事务锁定文章 → 校验版本与目标占用 → 保存旧 Slug → 更新文章和修订 → 提交；旧 URL 请求 → Nuxt 查询重定向 → SSR 301 → 新 URL 200。
4. 任务：业务操作入队 → Worker 更新状态/结果 → 任务中心有限轮询 → 失败可重试或忽略 → 审计记录操作者与任务 ID。

## 7. 风险与回滚

| 场景 | 影响 | 应对 |
|---|---|---|
| 历史文章缺少 SEO 描述 | 发布后 Warning 增多 | 不将 Warning 改为 Blocker，支持逐篇补全 |
| Slug 与历史记录冲突 | 更新返回 409 | 显示占用类型，禁止覆盖其他文章历史 |
| 全局搜索慢查询 | 面板响应延迟 | 限制关键词、单类型限量和总限量，记录慢 SQL，后续再引入专门索引 |
| 任务结果含敏感数据 | 信息泄露 | 各类 Job 只写白名单摘要，禁止直接序列化原始 Payload |
| 新功能异常 | 发布或旧链接受影响 | 应用可回滚；新增列可空、有默认值，旧代码忽略新列，重定向表保留即可 |

## 8. 测试策略

- Domain Unit：Slug 归一化、SEO 回退、预检严重级别、密码文章 `noindex`、任务状态映射。
- DB Integration：跨类型搜索转义与权限、Slug 并发冲突、多次变更、文章删除级联、Job 重试清理结果。
- HTTP Contract：预检未保存内容、发布绕过防护、SEO 字段、重定向公开可见性、任务 DTO 不含 Payload。
- 前端 Vitest：搜索防抖与过期响应、预检按钮状态、SEO Canonical、任务筛选和轮询停止。
- 人工/E2E：Desktop 与 Mobile 键盘搜索、发布/定时发布、旧 URL 的 301 响应、公开页 Meta、失败任务重试。

## 9. 不在范围

- 不建设外部搜索引擎、全文搜索相关性调参后台或搜索建议个性化。
- 不实现任意任务取消和通用任务脚本编辑器。
- 不做全站 SEO 批量 AI 改写，不承诺搜索排名提升。
- 不为分类、标签和自定义页面建立历史 Slug 重定向。
