# 第二批：首页策划、本地阅读库与邮件订阅 — 技术设计

> 最后验证日期：2026-12-26

本文约定首页内容编排、仅保存在访客浏览器的收藏/继续阅读，以及具备 Double Opt-in 和退订能力的邮件订阅。目标读者为 Backend、Admin 和 Public Web 开发者。

## 1. 背景与目标

首页目前只有 Hero 与最新文章列表，缺少编辑策划能力；公开站没有访客侧的内容留存工具；现有邮件系统只覆盖评论、密码重置与测试邮件。

成功标准：

- 管理员可创建、排序、启停首页区块，手动选文或按分类组织内容，公开首页只展示已发布文章。
- 访客可收藏文章、取消收藏，并在独立页面继续上次阅读；无 Cookie 账号、无服务端阅读行为画像。
- 订阅经过邮件确认后才生效，每封通知都有可用退订入口；接口限流、防枚举并复用 Captcha 配置。
- 新发布文章的通知通过 Background Job 和 Email Delivery 异步投递，重复调度不产生重复邮件。

## 2. 方案

### 方案 A（推荐）：受约束的首页区块 + 本地阅读库 + 事务化订阅

首页使用固定类型的 Section，而非通用页面搭建器；阅读数据仅存 Browser Storage；订阅使用 PostgreSQL 状态机、现有 Setting Group、Email Sender 和 Job Queue。

- 优势：满足运营需求，SSR 输出稳定，安全边界清晰，不引入第三方订阅平台。
- 代价：需要实现订阅 Token、邮件模板、去重和后台管理。

### 方案 B：Site Settings JSON + 第三方邮件服务

首页配置整体写入一个 JSON 字段，订阅交给外部平台。

- 优势：初始开发量较小。
- 代价：配置校验和排序语义弱，外部平台增加隐私、成本和网络依赖。

### 方案 C：通用 Page Builder + 用户账号系统

允许拖拽任意组件，并以注册用户同步收藏和订阅。

- 优势：长期自由度高。
- 代价：远超当前需求，显著增加权限、安全和前端复杂度。

**选型理由**：采用方案 A，保留明确的渲染白名单和订阅数据所有权；本地阅读库符合无账号博客的轻量定位。

## 3. 数据模型

Migration `202612260002_home_library_and_subscriptions.sql`：

### 3.1 首页区块

`homepage_sections`：`id`、`kind`、`title`、`subtitle`、`article_ids jsonb`、`category_id`、`item_count`、`position`、`enabled`、`created_at/updated_at`。

- `kind IN ('manual_articles', 'latest_articles', 'category_articles')`。
- `article_ids` 默认为 `[]`，只允许 1–12 个正整数 ID；`item_count` 为 1–12。
- `category_id` 引用 `categories(id) ON DELETE RESTRICT`；仅 Category Section 必须设置分类。
- `position` 与 `id` 共同保证稳定排序；批量排序在一个事务内覆盖全部现有区块。

公开响应直接包含解析后的 `PublicArticleListItem`，过滤草稿、回收站、软删除文章及失效分类；手动区块保持编辑指定顺序，自动区块按既有文章排序规则查询。没有启用区块时首页保持现有 Hero + 最新文章。

### 3.2 订阅设置与订阅者

`setting_groups` 新增 `subscription` 分组，默认 `{ enabled: false, notify_on_publish: true }`，沿用乐观锁版本。

`subscription_subscribers`：

- `id`、`email citext UNIQUE`、`status`（`pending/active/unsubscribed`）；
- `confirm_token_hash`、`confirm_expires_at`、`confirmed_at`、`unsubscribed_at`；
- `created_at/updated_at`。

只保存确认 Token 的 SHA-256 Hash。退订使用 `subscriber_id + HMAC(bootstrap_secret, subscriber_id + email)` 签名，不在数据库保存可逆 Token；邮件地址不变时链接持续有效。

`subscription_deliveries`：`id`、`subscriber_id`、`article_id`、`email_delivery_id`、`job_id`、`created_at`，对 `(subscriber_id, article_id)` 建唯一约束，`email_delivery_id/job_id` 分别唯一引用现有投递与任务。发布调度在同一数据库事务内创建 Email Delivery、订阅投递关系和 Background Job；唯一冲突视为已登记，不重复发信，事务回滚不会留下未入队的孤儿记录。

### 3.3 本地阅读库

Browser `localStorage` Key 为 `aries:reader-library:v1`，结构包含 `favorites[]` 与 `reading{}`。条目只保存 `article_id/slug/title/cover_url/published_at/progress/updated_at`，不保存正文、评论、Email 或其他访客信息。

- 收藏上限 200，继续阅读保留最近 20 篇，进度 Clamp 到 0–100。
- 读取时做结构校验；JSON 损坏、Storage 禁用或超额时静默退化为空库，不阻塞页面。
- 仅在 Client 挂载后读取，SSR 首屏不依赖本地数据，避免 Hydration 差异。

## 4. 接口契约

### 4.1 首页策划

Admin 需要 `content:manage`：

- `GET/POST /api/admin/homepage-sections`；
- `GET/PUT/DELETE /api/admin/homepage-sections/{id}`；
- `PUT /api/admin/homepage-sections/order`，Body 为完整 `section_ids`；
- 创建和更新按 Kind 校验字段互斥、标题长度、文章 ID 数量、分类 Kind 和资源存在性。

`GET /api/public/homepage` 返回启用的已解析区块；无草稿字段、作者 Email 或管理信息。公开响应使用短 Cache，并在区块或文章变更后依靠既有缓存 TTL 收敛。Nuxt 首页仅在第一页展示策划区块，分页页继续展示最新文章，避免重复内容影响 Canonical。

### 4.2 本地阅读库

无 HTTP API。新增 `/library`，包含「我的收藏」与「继续阅读」；文章卡片和详情提供一致的收藏按钮，详情按滚动进度更新当前条目。继续阅读链接使用 `/articles/{slug}#article-content`，条目显示百分比和最近阅读时间。清空阅读库需要二次确认。

### 4.3 邮件订阅

Public：

- `POST /api/public/subscriptions`：Email + 可选 Captcha Token；无论邮箱是否已存在均返回 202 通用消息。
- `POST /api/public/subscriptions/confirm`：一次性确认 Token；成功转为 Active，过期或非法返回 400 通用错误。
- `POST /api/public/subscriptions/unsubscribe`：ID + 签名；成功转为 Unsubscribed，重复退订幂等。
- Public Site 响应增加 `subscription_enabled`，仅在功能开关和 SMTP 配置都可用时开启。

邮件链接指向 Public Web 的 `/subscription/confirm#token=...` 与 `/subscription/unsubscribe#id=...&token=...`。Token 放 Fragment，避免进入访问日志；页面加载后通过 POST 提交，不写 GET 状态变更端点。订阅接口复用 IP Rate Limit 与 `subscription` Captcha Scope。

Admin 需要 `settings:manage`：订阅设置、订阅者分页/状态筛选/数量汇总，以及为隐私请求物理删除单个订阅者。Admin 列表不返回 Token Hash。发布文章后入队 `subscription_dispatch`；Worker 分批读取 Active Subscriber，为每人创建 Email Delivery 和 `subscription_notification` Job。确认邮件使用独立 `subscription_confirmation` Job/Template，投递审计统一进入现有邮件投递页。

## 5. 组件设计

- `core/homepage.rs`：Section Domain、校验与 Repository Contract。
- `infra/homepage.rs`：区块 CRUD、原子排序与公开区块解析。
- `core/subscriptions.rs`：订阅状态机、Token 摘要/签名输入和 Repository Contract。
- `infra/subscriptions.rs`：PostgreSQL 状态迁移、分批 Active 查询和投递去重。
- `server/http/homepage.rs` 与 `public/subscriptions.rs`：权限、Rate Limit、DTO、Audit。
- `server/notify.rs`：确认与新文章邮件模板；所有插值做 Header 清理与 HTML 转义，URL 只由受信 Site URL 生成。
- `server/worker.rs`：调度与单订阅者通知，瞬时 SMTP 错误走既有退避，永久错误标记终态。
- Admin `pages/homepage`、`pages/settings/subscriptions`：区块编辑与订阅管理复用现有 Table、Dialog、Setting Layout。
- Web `composables/useReaderLibrary`：唯一 Storage 读写入口；`ArticleFavoriteButton`、`ContinueReadingCard` 只处理展示。

## 6. 关键流程

1. 首页：编辑选择 Kind 和内容 → Server 校验并保存 → 原子排序 → Public Homepage 解析已发布内容 → Nuxt 单次 SSR 请求渲染全部启用区块。
2. 收藏/阅读：访客点击收藏 → Composable 校验并写 Storage → 所有打开组件同步状态；阅读时按 5% 粒度节流记录 → `/library` 读取快照并跳转。
3. 订阅：提交 Email → 通用 202 → 新建 Pending 或轮换确认 Token → 发确认邮件 → Fragment 页面 POST Token → Active；已 Active 地址再次提交只返回通用结果，不泄露状态。
4. 新文通知：文章首次发布 → Dispatch Job → 在事务内完成唯一 Delivery 登记与每订阅者 Job 入队 → SMTP 投递 → 邮件中的退订 Fragment 页面 POST 签名 → Unsubscribed，后续调度自动排除。
5. 重试：Dispatch 重试只补未登记记录；已登记记录能通过 `job_id` 追踪实际任务。单邮件重试复用 Delivery ID，不重复建行；已 Sent 的 Job 重试前检查状态，避免重复发送。

## 7. 风险与回滚

| 场景 | 影响 | 应对 |
|---|---|---|
| 已选文章下线或分类删除 | 首页区块数量变化 | 读取时过滤；分类有引用时禁止删除 |
| 订阅被暴力提交或邮件轰炸 | SMTP 资源消耗 | IP 限流、Captcha、通用响应、Active 地址不重发确认邮件 |
| Token 进入日志或邮件被转发 | 订阅状态被他人修改 | Fragment + POST；确认 Token 只存 Hash 且限时；退订仅影响单个订阅者 |
| 发布重试造成重复邮件 | 用户体验受损 | Subscriber + Article 唯一约束、Delivery 状态检查、Job 幂等 |
| 本地数据损坏或跨版本 | 阅读库无法使用 | 版本化 Schema、严格解析、静默回退和一键清空 |
| 功能回滚 | 旧首页或邮件行为异常 | 关闭订阅开关并回滚应用；旧首页无 Section 时保持原样，数据表保留供恢复 |

## 8. 测试策略

- Unit：Section Payload 互斥校验、手动顺序、订阅状态机、Token Hash/HMAC、邮件转义、Storage 解析/限额/进度。
- DB Integration：区块排序事务、公开过滤、重复订阅、确认过期、退订幂等、Delivery 唯一约束与分批边界。
- Contract：Admin 权限、Public Site 开关、订阅防枚举、确认/退订不泄露 Hash、发布只调度一次。
- 前端 Vitest：收藏跨组件同步、SSR 安全、继续阅读链接、订阅 Loading/Error/Success、首页空区块。
- 人工/E2E：Mobile/Desktop 首页与阅读库；真实 SMTP 测试邮箱完成订阅、确认、收文和退订；重复执行 Worker 验证不重复投递。

## 9. 不在范围

- 不做自由拖拽 Page Builder、首页区块自定义 HTML 或 A/B Test。
- 不做跨设备收藏同步、访客账号或服务端阅读历史。
- 不做订阅分组、按分类订阅、周刊、RSS 转邮件、广告邮件和营销自动化。
- 不接入外部邮件营销平台，不提供批量导入邮箱，避免未经同意的订阅。
