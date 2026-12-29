# Aries 博客功能地图

> 本文档回答「旧版 Aries 有哪些功能、Aries Next 如何继承、当前做到哪一步」，写给需要判断重写范围与进度的人。状态标记：✅ 已完成、🚧 部分完成、⬜ 未开始。实施顺序与验收标准见 `docs/phases/README.md`。
>
> 最后验证日期：2026-12-27（对照 `backend/server/src/http/`、`apps/admin/src/pages/`、`apps/admin/src/constants/sidebar-data.ts`、`apps/web/app/pages/` 与 `migrations/` 核对）。

## 1. 旧版基线

旧 Aries 的特征（继承策略的出发点）：

- Backend 使用 Gin、GORM 和 MySQL。
- Admin 使用 Vue 2、D2 Admin 和 Element UI。
- Public Web 使用 Go Template，通过主题目录切换页面模板。
- Admin API 使用 JWT，公开评论接口与部分读取接口缺少完整访问边界。
- 数据关系主要依赖 Application 维护，Database 缺少 Foreign Key。

## 2. 当前进度概览

- Backend：Bootstrap、Session、PAT、TOTP 2FA、密码重置 Token 流程、文章发布与修订、媒体库（Local / S3，含自动处理管道）、Markdown 导入与导出、评论与 Dashboard、Audit Log、页面 / 日志 / 图库 / 友链 / 导航、分组设置（appearance / email / integrations / ai / social / subscription / media / backup）、AI 编辑器助手、评论 AI 风险标记与整站定时备份 + S3 异地同步均已实现；公开端点覆盖文章、分类、标签、归档、关键词搜索、站点信息及扩展内容。
- AI 检索（相关文章推荐 + 站内 AI 问答）：已实现，默认关闭；开启方式见 §9。
- Admin：文章、页面、日志、图库、友链、导航、分类、标签、媒体库、评论、审计日志、各组设置页面均已接入真实 API；文章编辑保留 Dialog 形态并内置 AI 助手。
- Public Web：已接入 `/api/public`，页面覆盖首页、文章详情（含评论与访问密码）、分类、标签、归档、搜索、日志、图库、友链、自定义页面，并提供 `sitemap.xml`、`rss.xml`、`robots.txt`。
- 尚未实现：多用户管理、Twikoo Adapter、旧图床 Provider 重写、Legacy 301 精确映射表（切换彩排时按迁移数据填充）、Semantic Search / RAG 的配额与评估项（Phase 08）。
- 已完成现代化升级（P0 + P1）：`appearance`/`integrations` 字段已接通公开站（含 GA4 / Umami / Plausible 受控统计与可插拔 Altcha/Turnstile 人机验证）；JSON-LD `Person` 作者与 Twitter Card；RSS 2.0（全文开关、XSL、分类/标签独立源）+ Atom + JSON Feed + `/llms.txt` + `/llms-full.txt` + `/articles/{slug}.md`；Markdown GitHub Alerts、标题锚点与外链安全属性；代码块 Shiki 亮/暗双主题高亮，主题配对可在 Admin「设置 → 外观」通过 `appearance.code_theme` 配置，也可开启 `appearance.code_theme_always_dark` 让代码块在亮色模式下固定使用暗色子主题；封面宽高元数据、过时提示与版权声明卡；定时发布与草稿临时预览链接；文章 Reactions、日志点赞与评论、专栏（Series）；友链自助申请、探活与朋友圈 RSS 聚合；隐私友好阅读趋势/来源/搜索热词分析看板；出站 Webhook 通知（generic HMAC / Telegram / 飞书 / Discord / Bark）。
- 2026-12-27 新增增强：媒体自动处理管道（`setting_groups.media`，默认无损剥离 EXIF/XMP/tEXt 等隐私元数据、可选智能 WebP 转换带体积守卫、大图限宽与本地缩略图预生成；支持 `?w=<width>&format=webp` 响应且物理清理资产时同步删缓存）；整站备份闭环（`setting_groups.backup`，定时自动备份调度、S3 兼容异地同步与独立保留策略、连通性测试与失败隔离重试）；个人访问令牌 PAT（`/api/admin/tokens`，支持 `media:upload` / `content:manage` 等最小权限 Scope 与免 Origin Bearer 调用，打通 Obsidian/PicGo 工作流）；TOTP 双因素认证 2FA（`/api/admin/profile/totp*` + `/api/admin/auth/login/totp`，RFC 6238 HMAC-SHA1、静态加密存储、防重放与 8 枚一次性恢复码）。

## 3. 旧博客功能清单

| 领域 | 旧版能力 | Aries Next 处理策略 | 状态 |
| --- | --- | --- | --- |
| Authentication | 初始化注册、Captcha 登录、JWT、忘记密码、邮件重置 | 改为一次性 Bootstrap + Server Session + 可选 TOTP 2FA（RFC 6238，8 枚一次性恢复码）+ PAT 个人访问令牌（最小权限 Scope，打通 Obsidian / PicGo）；Admin 登录支持可选 Captcha（复用 `integrations` 的 `login` 作用域，支持 Turnstile / Altcha / 滑块）；忘记密码邮件已接入，投递结果记审计 | ✅ |
| 用户 | 个人资料、头像、签名、修改密码 | 保留；已增加 Role、Session 和 Audit；多用户管理（`users:manage`）权限已定义，API 与页面未实现 | 🚧 |
| 文章 | CRUD、分页、关键词与状态筛选 | 保留；稳定 Pagination、统一状态机，另有 Markdown Preview 与 Revision 历史 | ✅ |
| 发布状态 | 草稿、发布、回收站 | 统一为 `draft`、`published`、`recycled`（`backend/core/src/content.rs`） | ✅ |
| 文章属性 | 置顶、排序、自定义 URL、封面、摘要、SEO 关键词 | 保留；自定义 URL 统一为 `slug`，排序使用显式 `sort_order` | ✅ |
| 文章安全 | 访问密码、是否允许评论 | 保留；只保存 Password Hash，公开访问经 `/api/public/articles/{slug}/access` 换取短期授权 | ✅ |
| Markdown | Vditor、Markdown Source、Rendered HTML | 保留；Admin 仍用 Vditor，Backend 用 Comrak 统一 Render 与 Sanitize，前端只提交 Source | ✅ |
| 文件导入 | 从 Markdown 文件批量导入文章 | 保留为可预览的 Import Job（`/api/admin/articles/imports`），确认后才发布 | ✅ |
| 文件导出 | 导出文章正文与元数据 | 文章列表支持单篇 Markdown 下载与勾选批量 ZIP；YAML Frontmatter 包含标题、Slug、摘要、分类、标签和时间，可经现有导入流程回导为草稿 | ✅ |
| 分类 | 文章、友链、图库三种分类，文章分类支持父子层级 | 同一物理表按 `kind` 隔离三套体系，`(kind, slug)` 唯一；文章分类保留父子层级 | ✅ |
| 标签 | CRUD、文章多标签、文章数统计 | 保留；Count 由查询得出，不手工维护 | ✅ |
| 评论 | 嵌套回复、审核、回收站、Markdown、邮件通知 | Built-in Comment 已实现：嵌套、`pending`/`approved`/`rejected`/`spam`/`recycled` 状态机、Backend 渲染、提交限流与重复提交防护、AI 风险标记（仅标记不自动处置）；邮件通知经 `comment_notification` Background Job 异步发送（根评论通知管理员、回复通知被回复者），投递审计落 `email_deliveries` | ✅ |
| Twikoo | Built-in Comment 与 Twikoo 切换 | 作为可选 Adapter 延后，不阻塞核心博客上线 | ⬜ |
| 页面 | 自定义页面及 Markdown 内容 | 保留；统一 Content Contract，公开 API 为 `/api/public/pages/{slug}`，Web 路由沿用旧版 `/custom/{slug}` | ✅ |
| 日志 | 短内容、公开或私密 | 保留为独立 Content Type，不并入 Article | ✅ |
| 图库 | 分类、图片、名称、描述、地点 | 保留；Gallery Item 引用 Media Asset，另有公开 `/api/public/photos` 聚合 | ✅ |
| 友情链接 | 分类、站点名称、URL、描述、图标 | 保留；分类复用 `kind = link` 的分类体系 | ✅ |
| 导航 | 两级菜单、排序、打开方式、图标 | 保留；目标可引用内部 Content 或外部 URL，支持显式排序 | ✅ |
| 媒体 | 多图上传、查询、删除、存储类型 | 重构为 Media Library + Storage Adapter + 引用检查（`media_usages`），支持批量删除与远程抓取 | ✅ |
| 图床 | 本地、sm.ms、imgbb、Tencent COS 等 | 已支持 Local 与 S3 Compatible（`backend/infra/src/storage/`）；旧 URL 原样迁移；专用 Provider 按需增加 | 🚧 |
| 主题 | 两套 Go Template 主题、主题切换 | 不迁移可执行 Template；Public Web 为 Nuxt 固定组件，外观通过 `appearance` 设置组与 `@aries/design-tokens` 管理 | 🚧 |
| 网站设置 | 名称、描述、URL、Logo、备案、静态根路径、Head/Footer | 安全字段入 `site_settings`；任意 Head/Footer 注入默认不迁移，改为 `integrations` 设置组的受控配置 | ✅ |
| 邮件设置 | SMTP、测试邮件 | SMTP 配置入 `email` 设置组（`smtp_password` 写库不读出）；lettre SMTP Adapter（rustls）、`POST /api/admin/settings/email/test` 测试邮件与 `/api/admin/email-deliveries` 投递审计已实现 | ✅ |
| 参数设置 | 首页、归档、Sitemap 分页大小 | 保留为 `site_settings` 里的强类型字段（`page_size_index` / `page_size_archive` / `page_size_search`） | ✅ |
| 社交信息 | QQ、微信、GitHub、微博、知乎 | 实现为 `setting_groups.social` 有序链接列表（name/url/icon，≤10 条，仅 http/https，URL 去重），Admin「设置 → 社交链接」维护，公开端 footer 渲染图标行；排序按数组顺序 | ✅ |
| Dashboard | 文章数、评论数、最新内容 | 保留；数据来自聚合 API `/api/admin/dashboard`，不由前端拼接 | ✅ |
| Public Web | 首页、文章详情、分类、标签、归档、搜索 | 全部保留并改为 Nuxt SSR | ✅ |
| 扩展页面 | 友链、日志、图库、自定义页 | 全部保留 | ✅ |
| SEO | Go Template SSR、Sitemap | 已扩展为 SSR + Canonical + Open Graph + `sitemap.xml` + `rss.xml` + `robots.txt`；Structured Data 与完整 Redirect 表未完成 | 🚧 |
| 统计 | Visit Count、Comment Count | 保留；Visit 经 `/api/public/articles/{slug}/views` 上报，按客户端指纹去重，不接受客户端写入 Count | ✅ |
| API 文档 | Swagger | 由 `utoipa` 代码注解自动生成 `docs/openapi.yaml`（经 `pnpm sync:api` 同步至 `@aries/api-client`，CI 漂移检查防脱节）；非 production 默认挂载 Scalar UI `/api/docs`，production 需显式设 `OPENAPI_DOCS=true` | ✅ |
| 前端日志 | D2 Admin 本地日志页面 | 不原样迁移；使用统一 Error Boundary（`error.vue`）与后端 Tracing，可选 Error Provider 未接 | 🚧 |

## 4. 公开站页面地图

以下为 `apps/web/app/pages/` 的实际路由：

| 页面 | Route | 核心能力 |
| --- | --- | --- |
| 首页 | `/` | Published Article Feed、置顶、Pagination |
| 文章详情 | `/articles/{slug}` | Markdown、目录、标签、评论、访问密码解锁 |
| 分类索引 | `/categories` | 分类树与文章数量 |
| 分类文章 | `/categories/{slug}` | Category Filter、Pagination |
| 标签索引 | `/tags` | Tag List |
| 标签文章 | `/tags/{slug}` | Tag Filter、Pagination |
| 归档 | `/archives` | 按 Year/Month 聚合文章 |
| 搜索 | `/search?q=` | Keyword Search + 关键词高亮；「问 AI」对话式搜索已实现（`smart_search` 默认关闭，见 §9） |
| 自定义页面 | `/custom/{slug}` | 沿用旧版 xue 主题路由，数据源为 `/api/public/pages/{slug}` |
| 关于 | `/about` | 静态内容页 |
| 日志 | `/journals` | 公开短内容 Timeline |
| 图库 | `/galleries`、`/galleries/{slug}` | Gallery Category 与 Media Asset |
| 友情链接 | `/links` | Link Category 与站点信息 |
| Sitemap | `/sitemap.xml` | Published Content URL（`apps/web/server/routes/`） |
| RSS | `/rss.xml` | 最新 Published Article |
| Robots | `/robots.txt` | Crawler Policy 与 Sitemap 地址 |
| 旧版分页 | `/p/{page}` | 301 跳转到 `/?page=N`；分页形态变化路由由 `apps/web/server/middleware/legacy-redirects.ts` 统一 301（`/category(p)?/…/p/N`、`/tag(s)?/…/p/N`、`/search/p/N`），slug 改名的精确映射表切换彩排时填充 |

Legacy Route 必须在 Phase 07 形成完整 `301 Redirect` 表，不能仅依赖前端跳转；路径形态规则已落地于 `apps/web/server/middleware/legacy-redirects.ts`（含 `/p/{page}` 之外的分页路由），迁移导致 slug 变化的精确映射（`EXACT_REDIRECTS`）在切换彩排时按迁移数据生成填充。

## 5. Admin 信息架构

以下为 `apps/admin/src/constants/sidebar-data.ts` 的实际结构（每项带 Permission 标识，无权限的入口直接隐藏）：

```text
工作台
└── 概览  /dashboard

内容
├── 文章管理
│   ├── 全部文章  /articles
│   ├── 专栏系列  /series
│   ├── 文章分类  /categories
│   └── 标签  /tags
├── 内容健康  /content-health
├── 页面  /pages
├── 日志  /journals
├── 媒体库  /media
├── 外观与展示
│   ├── 首页策划  /homepage
│   ├── 导航菜单  /navigation
│   └── 图库  /galleries
└── 互动
    ├── 评论  /comments
    └── 友情链接  /links

系统
├── 任务中心  /jobs
├── 审计日志  /audit-logs
├── 运行日志  /logs
├── 系统监控  /system
├── 整站备份  /system/backups
└── 设置
    ├── 个人资料  /settings/
    ├── 安全与令牌  /settings/security
    ├── 外观  /settings/appearance
    ├── 站点设置  /settings/site
    ├── 媒体处理  /settings/media
    ├── 邮件设置  /settings/email
    ├── 邮件投递  /settings/deliveries
    ├── 邮件订阅  /settings/subscriptions
    ├── 第三方集成  /settings/integrations
    ├── Webhooks  /settings/webhooks
    ├── 社交链接  /settings/social
    └── AI 设置  /settings/ai
```

与原规划的差异：AI 没有独立的 Sidebar 分组——写作助手与内链建议在文章编辑 Dialog 内（`ArticleAiAssistDialog.vue`），内容巡检在「内容健康」（`/content-health`），评论 AI 审核结论展示在评论列表，配置在「AI 设置」，用量数据经 `/api/admin/ai/usage` 提供；「用户与权限」页面尚未实现。文章创建和编辑继续使用 Dialog，Media Library、Setting、Jobs、Logs、System、Backups 和 Audit 使用独立 Route。

## 6. 核心业务规则

1. AI、Import 和 Autosave 只能产生 Draft，不得自动发布。
2. Published Article 必须有唯一 `slug`、`published_at` 和可渲染正文。
3. Rendered HTML 只由 Backend 生成并执行 Sanitization。
4. Category、Tag、Media 等被引用资源删除前必须进行引用检查。
5. Comment 默认进入 `pending` 或按站点策略审核，客户端不能直接指定审核状态；AI 审核结论仅作标记，不自动通过或删除。
6. Visit Count、Comment Count 和 Tag Count 不接受客户端提交。
7. 所有管理写操作必须记录 Operator、Action、Target 和 Timestamp（`audit_logs`）。
8. Secret 不得通过普通 Setting API 明文返回（`smtp_password`、AI `api_key`、`turnstile_secret_key`、`s3_secret_key` 等只回 `*_set: bool`）。
9. Public API 只返回 Published、可见且未删除的数据。
10. Legacy 数据迁移失败时必须输出 Report，不得静默丢弃。

## 7. 不直接继承的旧实现

- 不继续使用 JWT 存储于 Browser Storage，改用 HttpOnly Session Cookie。
- 不允许 Public Registration 创建管理员，初始化使用一次性 Bootstrap 流程。
- 不运行从旧站迁移来的 Go Template、JavaScript 或任意 Head/Footer HTML。
- 不将旧 GORM Entity 直接映射为 API Response。
- 不继续依赖 Application 手工维护所有关联，PostgreSQL 使用 Foreign Key 与 Constraint。
- 不为每个旧图床 Provider 立即重写 SDK，先建立统一 Storage Adapter。
- 不把 AI 接在 Mock Editor 或不稳定 Content API 上。

## 8. 追踪原则

- 每个功能只能归属一个主要 Phase，后续 Phase 可以扩展但不得重复定义基础 Contract。
- Phase 完成以 Acceptance Gate 为准，不以页面「看起来完成」为准。
- 发生范围变化时，先更新对应 Phase 文档，再修改 Migration、API 或 UI。
- `docs/implementation-plan.md` 保留架构总览；`docs/phases` 负责可交付的执行计划。

## 9. AI 检索（相关文章 + 站内 AI 问答）

默认关闭：不调用任何 Provider、不产生费用。开启步骤（本地 Ollama 免费路线）：

1. 安装 [Ollama](https://ollama.com)，拉取 Embedding 模型：`ollama pull bge-m3`。
2. 管理端「系统 → AI 设置」：打开 `smart_search` 开关，填写 `embedding_base_url`（如 `http://localhost:11434/v1`）与 `embedding_model`（如 `bge-m3`）；AI 问答复用现有 chat 配置（`base_url` / `model` / `api_key`）。
3. 开启后，已发布文章由 `article_embed` 后台任务自动切分（按标题、段落级粒度、单块 ≤800 字）并向量化入库（`article_chunks.embedding`，内置 `real[]`，不依赖 pgvector）；重新编辑或取消发布会增量更新 / 清除向量。
4. 公开站自动出现：文章页「相关阅读」区块（`/api/public/articles/{slug}/related`）与搜索页「问 AI」标签（`/api/public/search/ask`，SSE 流式回答 + 引用文章，匿名限流 5 次/分钟 + 50 次/天）。

Embedding 端点为 OpenAI 兼容 `/embeddings` 协议；任何兼容服务（OpenAI、SiliconFlow、智谱等）均可直接使用。未配置 Embedding 时「问 AI」自动降级为关键词检索摘要回答；开关关闭时两个端点一律 404 `AI_RETRIEVAL_DISABLED`，前端不展示入口。

AI 导读（TL;DR）不受 `smart_search` 开关影响：文章编辑器「导读 → AI 生成」随 `editor_assist` 开关，生成结果存入文章 `ai_brief` 字段，前台文章页标题下方展示。
