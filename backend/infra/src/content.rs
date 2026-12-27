//! 内容存储实现：PostgresContentRepository（SQLx 参数化查询），Database Entity 与 Domain Object 的映射在此完成。
use std::str::FromStr;

use crate::like::{like_pattern, prefix_pattern};
use crate::logged::{logged_query, logged_query_as, logged_query_scalar};
use aries_core::content::{
    ALLOWED_ARTICLE_REACTIONS, ArchiveArticle, ArchiveMonth, ArchivePage, Article,
    ArticleListQuery, ArticleNeighbor, ArticleNeighbors, ArticlePage, ArticlePreviewLink,
    ArticleReactionsSnapshot, ArticleRevision, ArticleSort, ArticleStatus, ArticleUpdate, Category,
    CategoryKind, CategoryPage, CategorySummary, CategoryUpdate, ContentError, ContentRepository,
    DEFAULT_ARTICLE_REVISION_LIMIT, MoveDirection, NewArticle, NewCategory, NewTag,
    PublicArticleQuery, PublicAuthor, RevisionMetadata, RevisionRestore, SearchHit, SearchPage,
    SearchSuggestion, SortOrder, Tag, TagPage, TagSummary, TagUpdate, TaxonomyListQuery,
    normalize_slug, validate_draft, validate_publish, validate_taxonomy_name,
};
use aries_core::search;
use async_trait::async_trait;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;

#[derive(Clone)]
pub struct PostgresContentRepository {
    pool: PgPool,
}

impl PostgresContentRepository {
    /// 新建仓储实例，持有连接池。
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// 查目标在同一 `is_pinned` 分组内、`sort_order ASC, id DESC` 序下的相邻文章：
    /// Up 取前驱（值更小，或同值 id 更大中 id 最小者）、Down 取后继（对称）；
    /// 目标已在分组边界时返回 `None`。返回 `(邻居 id, 邻居 sort_order)`。
    async fn article_move_neighbor(
        &self,
        article_id: i64,
        is_pinned: bool,
        sort_order: i32,
        direction: MoveDirection,
    ) -> Result<Option<(i64, i32)>, ContentError> {
        let query = if direction == MoveDirection::Up {
            logged_query_as::<(i64, i32)>(
                "SELECT id, sort_order FROM articles \
                 WHERE deleted_at IS NULL AND is_pinned = $1 \
                   AND (sort_order < $2 OR (sort_order = $2 AND id > $3)) \
                 ORDER BY sort_order DESC, id ASC LIMIT 1",
            )
        } else {
            logged_query_as::<(i64, i32)>(
                "SELECT id, sort_order FROM articles \
                 WHERE deleted_at IS NULL AND is_pinned = $1 \
                   AND (sort_order > $2 OR (sort_order = $2 AND id < $3)) \
                 ORDER BY sort_order ASC, id DESC LIMIT 1",
            )
        };
        query
            .bind(is_pinned)
            .bind(sort_order)
            .bind(article_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)
    }
}

#[derive(Debug, FromRow)]
struct PreviewLinkRow {
    id: i64,
    article_id: i64,
    label: String,
    created_by: Option<i64>,
    expires_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
    access_count: i64,
    last_accessed_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

impl From<PreviewLinkRow> for ArticlePreviewLink {
    fn from(row: PreviewLinkRow) -> Self {
        Self {
            id: row.id,
            article_id: row.article_id,
            label: row.label,
            created_by: row.created_by,
            expires_at: row.expires_at,
            revoked_at: row.revoked_at,
            access_count: row.access_count,
            last_accessed_at: row.last_accessed_at,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct ArticleRow {
    id: i64,
    author_id: i64,
    category_id: Option<i64>,
    status: String,
    slug: String,
    title: String,
    summary: String,
    ai_brief: Option<String>,
    cover_url: Option<String>,
    markdown_source: String,
    rendered_html: String,
    seo_keywords: Vec<String>,
    seo_title: Option<String>,
    seo_description: Option<String>,
    canonical_url: Option<String>,
    noindex: bool,
    tag_ids: Vec<i64>,
    password_protected: bool,
    allow_comments: bool,
    is_pinned: bool,
    sort_order: i32,
    version: i64,
    visit_count: i64,
    comment_count: i64,
    scheduled_at: Option<OffsetDateTime>,
    published_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<ArticleRow> for Article {
    type Error = ContentError;

    /// 查询行 → 领域对象：status 字符串解析为枚举，失败映射 InvalidData。
    fn try_from(row: ArticleRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            author_id: row.author_id,
            category_id: row.category_id,
            status: ArticleStatus::from_str(&row.status)?,
            slug: row.slug,
            title: row.title,
            summary: row.summary,
            ai_brief: row.ai_brief,
            cover_url: row.cover_url,
            markdown_source: row.markdown_source,
            rendered_html: row.rendered_html,
            seo_keywords: row.seo_keywords,
            seo_title: row.seo_title,
            seo_description: row.seo_description,
            canonical_url: row.canonical_url,
            noindex: row.noindex,
            tag_ids: row.tag_ids,
            password_protected: row.password_protected,
            allow_comments: row.allow_comments,
            is_pinned: row.is_pinned,
            sort_order: row.sort_order,
            version: row.version,
            visit_count: row.visit_count,
            comment_count: row.comment_count,
            scheduled_at: row.scheduled_at,
            published_at: row.published_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const ARTICLE_COLUMNS: &str = "id, author_id, category_id, status, slug::text AS slug, title, \
    summary, ai_brief, cover_url, markdown_source, rendered_html, seo_keywords, \
    seo_title, seo_description, canonical_url, noindex, \
    COALESCE((SELECT array_agg(tag_id ORDER BY tag_id) FROM article_tags \
        WHERE article_id = articles.id), ARRAY[]::bigint[]) AS tag_ids, \
    access_password_hash IS NOT NULL AS password_protected, allow_comments, is_pinned, sort_order, \
    version, \
    visit_count, comment_count, scheduled_at, published_at, created_at, updated_at";

#[derive(Debug, FromRow)]
struct CategoryRow {
    id: i64,
    parent_id: Option<i64>,
    kind: String,
    name: String,
    slug: String,
    description: String,
}

impl TryFrom<CategoryRow> for Category {
    type Error = ContentError;

    /// 查询行 → 领域对象：kind 字符串解析为 CategoryKind。
    fn try_from(row: CategoryRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            parent_id: row.parent_id,
            kind: row.kind.parse()?,
            name: row.name,
            slug: row.slug,
            description: row.description,
        })
    }
}

#[derive(Debug, FromRow)]
struct TagRow {
    id: i64,
    name: String,
    slug: String,
}

impl From<TagRow> for Tag {
    /// 查询行 → 领域对象（Tag 字段无失败转换）。
    fn from(row: TagRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            slug: row.slug,
        }
    }
}

#[derive(Debug, FromRow)]
struct RevisionRow {
    article_id: i64,
    revision_no: i64,
    markdown_source: String,
    metadata_snapshot: serde_json::Value,
    operator_id: i64,
    created_at: OffsetDateTime,
}

impl TryFrom<RevisionRow> for ArticleRevision {
    type Error = ContentError;

    /// 查询行 → 领域对象：metadata_snapshot 反序列化失败映射 InvalidRevisionSnapshot。
    fn try_from(row: RevisionRow) -> Result<Self, Self::Error> {
        let metadata: RevisionMetadata = serde_json::from_value(row.metadata_snapshot)
            .map_err(|_| ContentError::InvalidRevisionSnapshot)?;
        Ok(Self {
            article_id: row.article_id,
            revision_no: row.revision_no,
            markdown_source: row.markdown_source,
            metadata,
            operator_id: row.operator_id,
            created_at: row.created_at,
        })
    }
}

#[async_trait]
impl ContentRepository for PostgresContentRepository {
    /// 事务内完成「校验分类 → INSERT → 同步标签 → 锁行回读」，返回带标签的完整文章。
    async fn create_article(&self, mut article: NewArticle) -> Result<Article, ContentError> {
        article.slug = normalize_slug(&article.slug)?;
        validate_draft(&article.title, &article.summary, &article.slug)?;
        normalize_tag_ids(&mut article.tag_ids);

        // INSERT、标签同步与回读必须在同一事务内完成，任一步失败整体回滚。
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        ensure_slug_not_redirected(&mut transaction, &article.slug, None).await?;
        validate_category(&mut transaction, article.category_id).await?;
        let query = format!(
            "INSERT INTO articles (author_id, category_id, slug, title, summary, ai_brief, cover_url, \
             markdown_source, rendered_html, seo_keywords, access_password_hash, allow_comments, \
             is_pinned, seo_title, seo_description, canonical_url, noindex) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17) \
             RETURNING {ARTICLE_COLUMNS}"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(article.author_id)
            .bind(article.category_id)
            .bind(article.slug)
            .bind(article.title)
            .bind(article.summary)
            .bind(article.ai_brief)
            .bind(article.cover_url)
            .bind(article.markdown_source)
            .bind(article.rendered_html)
            .bind(article.seo_keywords)
            .bind(article.access_password_hash)
            .bind(article.allow_comments)
            .bind(article.is_pinned)
            .bind(article.seo_title)
            .bind(article.seo_description)
            .bind(article.canonical_url)
            .bind(article.noindex)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        sync_tags(&mut transaction, row.id, &article.tag_ids).await?;
        let article = lock_article(&mut transaction, row.id).await?;
        transaction.commit().await.map_err(map_sqlx)?;
        Ok(article)
    }

    /// 按 id 查询未软删除文章。
    async fn find_article(&self, article_id: i64) -> Result<Option<Article>, ContentError> {
        let query =
            format!("SELECT {ARTICLE_COLUMNS} FROM articles WHERE id = $1 AND deleted_at IS NULL");
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(article_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    /// 按 slug 查已发布文章（citext 大小写不敏感，命中索引）。
    async fn find_published_article_by_slug(
        &self,
        slug: &str,
    ) -> Result<Option<Article>, ContentError> {
        // 绑定参数按 text 传参，显式 cast 回 citext 以保留大小写不敏感语义并命中索引。
        let query = format!(
            "SELECT {ARTICLE_COLUMNS} FROM articles \
             WHERE slug = $1::citext AND status = 'published' AND deleted_at IS NULL"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(slug)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    /// 按 slug 查文章（不限状态；管理端与导入冲突检测用）。
    async fn find_article_by_slug(&self, slug: &str) -> Result<Option<Article>, ContentError> {
        // 与 find_published_article_by_slug 的 cast 一致，保留 citext 大小写不敏感语义。
        let query = format!(
            "SELECT {ARTICLE_COLUMNS} FROM articles \
             WHERE slug = $1::citext AND deleted_at IS NULL"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(slug)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    /// 当前文章与历史重定向共同占用 Slug 命名空间。
    async fn is_slug_available(
        &self,
        slug: &str,
        article_id: Option<i64>,
    ) -> Result<bool, ContentError> {
        let article_exists = logged_query_scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM articles WHERE slug = $1::citext \
             AND deleted_at IS NULL AND ($2::bigint IS NULL OR id <> $2))",
        )
        .bind(slug)
        .bind(article_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if article_exists {
            return Ok(false);
        }
        let redirect_exists = logged_query_scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM article_slug_redirects WHERE old_slug = $1::citext \
             AND ($2::bigint IS NULL OR article_id <> $2))",
        )
        .bind(slug)
        .bind(article_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(!redirect_exists)
    }

    /// 历史 Slug 直接解析到目标文章当前 Slug，并隐藏未发布目标。
    async fn find_published_slug_redirect(
        &self,
        slug: &str,
    ) -> Result<Option<String>, ContentError> {
        logged_query_scalar::<String>(
            "SELECT a.slug::text FROM article_slug_redirects r \
             JOIN articles a ON a.id = r.article_id \
             WHERE r.old_slug = $1::citext AND a.status = 'published' AND a.deleted_at IS NULL",
        )
        .bind(slug)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)
    }

    /// 首页手动区块批量取文，查询本身不定义展示顺序。
    async fn list_published_by_ids(&self, ids: &[i64]) -> Result<Vec<Article>, ContentError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = format!(
            "SELECT {ARTICLE_COLUMNS} FROM articles WHERE id = ANY($1) \
             AND status = 'published' AND deleted_at IS NULL"
        );
        let rows = logged_query_as::<ArticleRow>(&query)
            .bind(ids)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// 管理端分页列表：count + 列表两条语句；排序字段白名单映射，sort_order 模式置顶恒在前。
    async fn list_articles(&self, query: ArticleListQuery) -> Result<ArticlePage, ContentError> {
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);
        let offset = i64::from(page - 1) * i64::from(page_size);
        let status = query.status.map(|value| value.as_str().to_owned());
        let keyword = query
            .keyword
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(|value| like_pattern(&value));

        let total = logged_query_scalar::<i64>(
            "SELECT count(*) FROM articles WHERE deleted_at IS NULL \
             AND ($1::text IS NULL OR status = $1) \
             AND ($2::bigint IS NULL OR category_id = $2) \
             AND ($3::bigint IS NULL OR EXISTS (SELECT 1 FROM article_tags \
                 WHERE article_id = articles.id AND tag_id = $3)) \
             AND ($4::text IS NULL OR title ILIKE $4 ESCAPE '\\' \
                 OR slug::text ILIKE $4 ESCAPE '\\')",
        )
        .bind(status.as_deref())
        .bind(query.category_id)
        .bind(query.tag_id)
        .bind(keyword.as_deref())
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;

        // 排序字段只从白名单枚举映射到固定 SQL 片段，客户端输入绝不直接拼接。
        let sort_column = match query.sort {
            ArticleSort::UpdatedAt => "updated_at",
            ArticleSort::CreatedAt => "created_at",
            ArticleSort::PublishedAt => "published_at",
            ArticleSort::Title => "title",
            ArticleSort::SortOrder => "sort_order",
        };
        let sort_direction = match query.order {
            SortOrder::Asc => "ASC",
            SortOrder::Desc => "DESC",
        };
        // 「排序」模式下置顶文章恒在最前，与公开列表语义一致；其余排序字段保持原逻辑。
        let order_clause = if query.sort == ArticleSort::SortOrder {
            format!("is_pinned DESC, sort_order {sort_direction}, id DESC")
        } else {
            format!("{sort_column} {sort_direction}, id DESC")
        };
        let list_query = format!(
            "SELECT {ARTICLE_COLUMNS} FROM articles WHERE deleted_at IS NULL \
             AND ($1::text IS NULL OR status = $1) \
             AND ($2::bigint IS NULL OR category_id = $2) \
             AND ($3::bigint IS NULL OR EXISTS (SELECT 1 FROM article_tags \
                 WHERE article_id = articles.id AND tag_id = $3)) \
             AND ($4::text IS NULL OR title ILIKE $4 ESCAPE '\\' \
                 OR slug::text ILIKE $4 ESCAPE '\\') \
             ORDER BY {order_clause} LIMIT $5 OFFSET $6"
        );
        let rows = logged_query_as::<ArticleRow>(&list_query)
            .bind(status.as_deref())
            .bind(query.category_id)
            .bind(query.tag_id)
            .bind(keyword.as_deref())
            .bind(i64::from(page_size))
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        let items = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<_>, _>>()?;

        Ok(ArticlePage {
            items,
            total,
            page,
            page_size,
        })
    }

    /// 公开列表固定排序：置顶优先，其次手工排序值，再按发布时间倒序；`id DESC` 兜底稳定。
    /// 过滤条件同时支持 ID 与 Slug 两种形态，Slug 走 citext 索引保持大小写不敏感。
    async fn list_public_articles(
        &self,
        query: PublicArticleQuery,
    ) -> Result<ArticlePage, ContentError> {
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);
        let offset = i64::from(page - 1) * i64::from(page_size);
        let keyword = query
            .keyword
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(|value| like_pattern(&value));

        // count 与列表查询复用同一 FILTERS 片段，保证两次查询条件一致；Slug 形态走 citext 子查询保持大小写不敏感。
        const FILTERS: &str = "FROM articles WHERE status = 'published' AND deleted_at IS NULL \
             AND ($1::bigint IS NULL OR category_id = $1) \
             AND ($2::bigint IS NULL OR EXISTS (SELECT 1 FROM article_tags \
                 WHERE article_id = articles.id AND tag_id = $2)) \
             AND ($3::text IS NULL OR title ILIKE $3 ESCAPE '\\') \
             AND ($4::citext IS NULL OR category_id = (SELECT id FROM categories \
                 WHERE slug = $4::citext AND kind = 'article' AND deleted_at IS NULL)) \
             AND ($5::citext IS NULL OR EXISTS (SELECT 1 FROM article_tags \
                 JOIN tags ON tags.id = article_tags.tag_id \
                 WHERE article_tags.article_id = articles.id AND tags.slug = $5::citext))";
        let total = logged_query_scalar::<i64>(&format!("SELECT count(*) {FILTERS}"))
            .bind(query.category_id)
            .bind(query.tag_id)
            .bind(keyword.as_deref())
            .bind(query.category_slug.as_deref())
            .bind(query.tag_slug.as_deref())
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?;
        // 排序与公开列表语义一致：置顶优先，手工排序值其次，id DESC 兜底分页稳定。
        let rows = logged_query_as::<ArticleRow>(&format!(
            "SELECT {ARTICLE_COLUMNS} {FILTERS} \
             ORDER BY is_pinned DESC, sort_order ASC, published_at DESC, id DESC \
             LIMIT $6 OFFSET $7"
        ))
        .bind(query.category_id)
        .bind(query.tag_id)
        .bind(keyword.as_deref())
        .bind(query.category_slug.as_deref())
        .bind(query.tag_slug.as_deref())
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let items = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ArticlePage {
            items,
            total,
            page,
            page_size,
        })
    }

    /// 公开搜索：FTS（simple 分词）与 ILIKE 兜底中文场景，标题命中优先，摘要在应用层截取。
    async fn search_public_articles(
        &self,
        keyword: &str,
        page: u32,
        page_size: u32,
    ) -> Result<SearchPage, ContentError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let offset = i64::from(page - 1) * i64::from(page_size);
        // FTS 用 `simple` 分词；中文场景分词退化为整串匹配，因此 OR ILIKE 兜底标题与摘要。
        // FTS 保留原始 keyword（plainto_tsquery 自带语法）；ILIKE 侧绑定转义后的 like_pattern。
        const FILTERS: &str = "FROM articles WHERE status = 'published' AND deleted_at IS NULL \
             AND (to_tsvector('simple', coalesce(title, '') || ' ' || coalesce(summary, '') \
                 || ' ' || coalesce(markdown_source, '')) @@ plainto_tsquery('simple', $1) \
             OR title ILIKE $2 ESCAPE '\\' OR summary ILIKE $2 ESCAPE '\\')";
        // 相关度排序：标题命中 > 摘要命中 > 仅正文命中，同档按发布时间倒序
        const ORDERING: &str = "ORDER BY CASE WHEN title ILIKE $2 ESCAPE '\\' THEN 0 \
             WHEN summary ILIKE $2 ESCAPE '\\' THEN 1 ELSE 2 END, \
             published_at DESC, id DESC";
        let total = logged_query_scalar::<i64>(&format!("SELECT count(*) {FILTERS}"))
            .bind(keyword)
            .bind(like_pattern(keyword))
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?;
        let rows = logged_query_as::<ArticleRow>(&format!(
            "SELECT {ARTICLE_COLUMNS} {FILTERS} {ORDERING} LIMIT $3 OFFSET $4"
        ))
        .bind(keyword)
        .bind(like_pattern(keyword))
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let items = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<Article>, _>>()?
            .into_iter()
            .map(|article| {
                let snippet =
                    search::build_snippet(keyword, &article.summary, &article.markdown_source);
                SearchHit { article, snippet }
            })
            .collect();
        Ok(SearchPage {
            items,
            total,
            page,
            page_size,
        })
    }

    /// 搜索建议（slug + 标题）：前缀命中排在包含命中之前。
    async fn search_suggest(
        &self,
        keyword: &str,
        limit: u32,
    ) -> Result<Vec<SearchSuggestion>, ContentError> {
        let limit = i64::from(limit.clamp(1, 20));
        // 前缀命中优先于包含命中，同档按发布时间倒序
        let rows = logged_query_as::<(String, String)>(
            "SELECT slug::text, title FROM articles \
             WHERE status = 'published' AND deleted_at IS NULL \
                 AND (title ILIKE $1 ESCAPE '\\' OR summary ILIKE $1 ESCAPE '\\') \
             ORDER BY CASE WHEN title ILIKE $2 ESCAPE '\\' THEN 0 ELSE 1 END, \
                 published_at DESC, id DESC LIMIT $3",
        )
        .bind(like_pattern(keyword))
        .bind(prefix_pattern(keyword))
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .map(|(slug, title)| SearchSuggestion { slug, title })
            .collect())
    }

    /// 用窗口函数在与公开列表完全一致的排序上取前后邻居。
    async fn public_article_neighbors(
        &self,
        article_id: i64,
    ) -> Result<ArticleNeighbors, ContentError> {
        // 窗口函数在与列表完全一致的排序上取前后邻居，保证详情页导航与列表顺序一致。
        #[derive(FromRow)]
        struct NeighborRow {
            prev_slug: Option<String>,
            prev_title: Option<String>,
            next_slug: Option<String>,
            next_title: Option<String>,
        }
        const ORDER: &str = "ORDER BY is_pinned DESC, sort_order ASC, published_at DESC, id DESC";
        let row = logged_query_as::<NeighborRow>(&format!(
            "SELECT prev_slug, prev_title, next_slug, next_title FROM ( \
                 SELECT id, LAG(slug::text) OVER ({ORDER}) AS prev_slug, \
                     LAG(title) OVER ({ORDER}) AS prev_title, \
                     LEAD(slug::text) OVER ({ORDER}) AS next_slug, \
                     LEAD(title) OVER ({ORDER}) AS next_title \
                 FROM articles WHERE status = 'published' AND deleted_at IS NULL \
             ) neighbors WHERE id = $1"
        ))
        .bind(article_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let neighbor = |slug: Option<String>, title: Option<String>| {
            slug.zip(title)
                .map(|(slug, title)| ArticleNeighbor { slug, title })
        };
        Ok(match row {
            Some(row) => ArticleNeighbors {
                previous: neighbor(row.prev_slug, row.prev_title),
                next: neighbor(row.next_slug, row.next_title),
            },
            None => ArticleNeighbors::default(),
        })
    }

    /// 取文章访问密码 hash（未设置为 NULL）；文章不存在视为 NotFound。
    async fn article_password_hash(&self, article_id: i64) -> Result<Option<String>, ContentError> {
        let hash = logged_query_scalar::<Option<String>>(
            "SELECT access_password_hash FROM articles WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(article_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::NotFound)?;
        Ok(hash)
    }

    /// visit_count 原子 +1 并返回新值；仅限已发布文章，避免探测草稿存在性。
    async fn increment_visit_count(&self, article_id: i64) -> Result<i64, ContentError> {
        // 只允许给已发布文章计数，避免通过 ID 探测草稿存在性。
        let count = logged_query_scalar::<i64>(
            "UPDATE articles SET visit_count = visit_count + 1 \
             WHERE id = $1 AND status = 'published' AND deleted_at IS NULL RETURNING visit_count",
        )
        .bind(article_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::NotFound)?;
        Ok(count)
    }

    /// 查询公开文章 Reactions 计数与当前访客指纹已选中的 key。
    async fn get_article_reactions(
        &self,
        article_id: i64,
        fingerprint_hash: &str,
    ) -> Result<ArticleReactionsSnapshot, ContentError> {
        #[derive(FromRow)]
        struct ReactionCountRow {
            reaction: String,
            cnt: i64,
        }
        let mut counts = std::collections::BTreeMap::new();
        for key in ALLOWED_ARTICLE_REACTIONS {
            counts.insert(key.to_owned(), 0);
        }
        let rows = logged_query_as::<ReactionCountRow>(
            "SELECT reaction, COUNT(*)::bigint AS cnt FROM article_reactions \
             WHERE article_id = $1 GROUP BY reaction",
        )
        .bind(article_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        for row in rows {
            counts.insert(row.reaction, row.cnt);
        }
        let selected: Vec<String> = logged_query_scalar::<String>(
            "SELECT reaction FROM article_reactions \
             WHERE article_id = $1 AND fingerprint_hash = $2 ORDER BY reaction ASC",
        )
        .bind(article_id)
        .bind(fingerprint_hash)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(ArticleReactionsSnapshot { counts, selected })
    }

    /// 切换公开文章 Reaction 状态（指纹去重）并返回最新聚合快照。
    async fn toggle_article_reaction(
        &self,
        article_id: i64,
        reaction: &str,
        fingerprint_hash: &str,
    ) -> Result<ArticleReactionsSnapshot, ContentError> {
        if !ALLOWED_ARTICLE_REACTIONS.contains(&reaction) {
            return Err(ContentError::InvalidStatus);
        }
        let removed = logged_query(
            "DELETE FROM article_reactions \
             WHERE article_id = $1 AND reaction = $2 AND fingerprint_hash = $3",
        )
        .bind(article_id)
        .bind(reaction)
        .bind(fingerprint_hash)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?
        .rows_affected();
        if removed == 0 {
            logged_query(
                "INSERT INTO article_reactions (article_id, reaction, fingerprint_hash) \
                 VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
            )
            .bind(article_id)
            .bind(reaction)
            .bind(fingerprint_hash)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        }
        self.get_article_reactions(article_id, fingerprint_hash)
            .await
    }

    /// 分类摘要：文章数实时 count（不维护冗余计数字段）。
    async fn list_public_categories(&self) -> Result<Vec<CategorySummary>, ContentError> {
        #[derive(FromRow)]
        struct SummaryRow {
            id: i64,
            name: String,
            slug: String,
            description: String,
            article_count: i64,
        }
        // 文章数实时 Count：手工维护的计数字段在并发与回滚场景下不可靠。
        let rows = logged_query_as::<SummaryRow>(
            "SELECT c.id, c.name::text AS name, c.slug::text AS slug, c.description, \
                 (SELECT count(*) FROM articles a WHERE a.category_id = c.id \
                     AND a.status = 'published' AND a.deleted_at IS NULL) AS article_count \
             FROM categories c WHERE c.kind = 'article' AND c.deleted_at IS NULL \
             ORDER BY c.sort_order ASC, c.id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .map(|row| CategorySummary {
                id: row.id,
                name: row.name,
                slug: row.slug,
                description: row.description,
                article_count: row.article_count,
            })
            .collect())
    }

    /// 公开作者信息：仅查询展示名与头像，排除已删除用户，绝不返回邮箱/密码哈希。
    async fn find_public_author(
        &self,
        author_id: i64,
    ) -> Result<Option<PublicAuthor>, ContentError> {
        #[derive(FromRow)]
        struct AuthorRow {
            display_name: String,
            avatar_url: Option<String>,
        }
        let row = logged_query_as::<AuthorRow>(
            "SELECT display_name, avatar_url FROM users WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(author_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(row.map(|row| PublicAuthor {
            display_name: row.display_name,
            avatar_url: row.avatar_url.filter(|url| !url.trim().is_empty()),
        }))
    }

    /// 批量解析文章封面宽高：优先查 `media_usages` 的 `article_cover` 关联，
    /// 缺失时再按 `cover_url` 精确匹配活跃 `media_assets`（兼容旧站迁入未建引用的文章）。
    async fn find_article_cover_dimensions(
        &self,
        articles: &[(i64, String)],
    ) -> Result<std::collections::HashMap<i64, (i32, i32)>, ContentError> {
        use std::collections::HashMap;
        if articles.is_empty() {
            return Ok(HashMap::new());
        }
        #[derive(FromRow)]
        struct UsageDimRow {
            target_id: i64,
            width: i32,
            height: i32,
        }
        let article_ids: Vec<i64> = articles.iter().map(|(id, _)| *id).collect();
        let usage_rows = logged_query_as::<UsageDimRow>(
            "SELECT mu.target_id, ma.width, ma.height \
             FROM media_usages mu \
             JOIN media_assets ma ON ma.id = mu.asset_id \
             WHERE mu.target_type = 'article_cover' \
               AND mu.target_id = ANY($1) \
               AND ma.status = 'active' AND ma.deleted_at IS NULL \
               AND ma.width IS NOT NULL AND ma.height IS NOT NULL",
        )
        .bind(&article_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;

        let mut map: HashMap<i64, (i32, i32)> = usage_rows
            .into_iter()
            .map(|row| (row.target_id, (row.width, row.height)))
            .collect();

        // 对尚未命中的文章按 cover_url 兜底查询，避免逐篇 N+1。
        let fallback_urls: Vec<String> = articles
            .iter()
            .filter(|(id, url)| !map.contains_key(id) && !url.trim().is_empty())
            .map(|(_, url)| url.clone())
            .collect();
        if !fallback_urls.is_empty() {
            #[derive(FromRow)]
            struct UrlDimRow {
                url: String,
                width: i32,
                height: i32,
            }
            let url_rows = logged_query_as::<UrlDimRow>(
                "SELECT url, width, height FROM media_assets \
                 WHERE url = ANY($1) \
                   AND status = 'active' AND deleted_at IS NULL \
                   AND width IS NOT NULL AND height IS NOT NULL",
            )
            .bind(&fallback_urls)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
            let url_dims: HashMap<String, (i32, i32)> = url_rows
                .into_iter()
                .map(|row| (row.url, (row.width, row.height)))
                .collect();
            for (id, url) in articles {
                if !map.contains_key(id)
                    && let Some(&dims) = url_dims.get(url)
                {
                    map.insert(*id, dims);
                }
            }
        }
        Ok(map)
    }

    /// 标签摘要：文章数实时 count。
    async fn list_public_tags(&self) -> Result<Vec<TagSummary>, ContentError> {
        #[derive(FromRow)]
        struct SummaryRow {
            id: i64,
            name: String,
            slug: String,
            article_count: i64,
        }
        let rows = logged_query_as::<SummaryRow>(
            "SELECT t.id, t.name::text AS name, t.slug::text AS slug, \
                 (SELECT count(*) FROM article_tags JOIN articles a ON a.id = article_tags.article_id \
                     WHERE article_tags.tag_id = t.id \
                     AND a.status = 'published' AND a.deleted_at IS NULL) AS article_count \
             FROM tags t ORDER BY t.name, t.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .map(|row| TagSummary {
                id: row.id,
                name: row.name,
                slug: row.slug,
                article_count: row.article_count,
            })
            .collect())
    }

    /// 按 slug + kind 查分类（citext）。
    async fn find_category_by_slug(
        &self,
        kind: CategoryKind,
        slug: &str,
    ) -> Result<Option<Category>, ContentError> {
        let row = logged_query_as::<CategoryRow>(
            "SELECT id, parent_id, kind, name::text AS name, slug::text AS slug, description \
             FROM categories WHERE slug = $1::citext AND kind = $2 AND deleted_at IS NULL",
        )
        .bind(slug)
        .bind(kind.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        match row {
            Some(r) => Ok(Some(r.try_into()?)),
            None => Ok(None),
        }
    }

    /// 按 slug 查标签（citext）。
    async fn find_tag_by_slug(&self, slug: &str) -> Result<Option<Tag>, ContentError> {
        let row = logged_query_as::<TagRow>(
            "SELECT id, name::text AS name, slug::text AS slug FROM tags WHERE slug = $1::citext",
        )
        .bind(slug)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(row.map(Into::into))
    }

    /// 按 id 查分类；不按 kind 过滤，links/galleries 模块复用此方法解析各自分类。
    async fn find_category(&self, category_id: i64) -> Result<Option<Category>, ContentError> {
        // id 全局唯一，不按 kind 过滤，links/galleries 模块复用此方法解析各自分类。
        let row = logged_query_as::<CategoryRow>(
            "SELECT id, parent_id, kind, name::text AS name, slug::text AS slug, description \
             FROM categories WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(category_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        match row {
            Some(r) => Ok(Some(r.try_into()?)),
            None => Ok(None),
        }
    }

    /// 文章关联的标签列表（按名称排序）。
    async fn list_tags_of_article(&self, article_id: i64) -> Result<Vec<Tag>, ContentError> {
        let rows = logged_query_as::<TagRow>(
            "SELECT t.id, t.name::text AS name, t.slug::text AS slug FROM tags t \
             JOIN article_tags ON article_tags.tag_id = t.id \
             WHERE article_tags.article_id = $1 ORDER BY t.name, t.id",
        )
        .bind(article_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// 归档：窗口函数保留全站与月份总数，LIMIT/OFFSET 后按年月顺序扫描分组。
    async fn list_public_archives(
        &self,
        page: u32,
        page_size: u32,
    ) -> Result<ArchivePage, ContentError> {
        #[derive(FromRow)]
        struct ArchiveRow {
            slug: String,
            title: String,
            published_at: OffsetDateTime,
            year: i32,
            month: i32,
            month_count: i64,
            total_count: i64,
        }
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let offset = page.saturating_sub(1).saturating_mul(page_size);
        let rows = logged_query_as::<ArchiveRow>(
            "SELECT slug::text AS slug, title, published_at, \
                 EXTRACT(YEAR FROM published_at)::int AS year, \
                 EXTRACT(MONTH FROM published_at)::int AS month, \
                 COUNT(*) OVER (PARTITION BY \
                     EXTRACT(YEAR FROM published_at), EXTRACT(MONTH FROM published_at)) AS month_count, \
                 COUNT(*) OVER () AS total_count \
             FROM articles WHERE status = 'published' AND deleted_at IS NULL \
             ORDER BY year DESC, month DESC, published_at DESC, id DESC \
             LIMIT $1 OFFSET $2",
        )
        .bind(i64::from(page_size))
        .bind(i64::from(offset))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        let total = rows.first().map_or(0, |row| row.total_count);
        // SQL 已按 (year, month) 排序；count 是完整月份总数，不受当前页截断影响。
        let mut months: Vec<ArchiveMonth> = Vec::new();
        for row in rows {
            let entry = ArchiveArticle {
                slug: row.slug,
                title: row.title,
                published_at: row.published_at,
            };
            match months.last_mut() {
                Some(month) if month.year == row.year && month.month == row.month => {
                    month.articles.push(entry);
                }
                _ => months.push(ArchiveMonth {
                    year: row.year,
                    month: row.month,
                    count: row.month_count,
                    articles: vec![entry],
                }),
            }
        }
        Ok(ArchivePage {
            months,
            total,
            page,
            page_size,
        })
    }

    /// 乐观锁更新：锁行比对 version；已发布文章先用新值跑发布校验；密码列三态（None 不改动），省略子句时占位符前移。
    async fn update_article(
        &self,
        article_id: i64,
        mut update: ArticleUpdate,
    ) -> Result<Article, ContentError> {
        update.slug = normalize_slug(&update.slug)?;
        validate_draft(&update.title, &update.summary, &update.slug)?;
        normalize_tag_ids(&mut update.tag_ids);

        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        ensure_slug_not_redirected(&mut transaction, &update.slug, Some(article_id)).await?;
        validate_category(&mut transaction, update.category_id).await?;
        let mut current = lock_article(&mut transaction, article_id).await?;
        let previous_slug = current.slug.clone();
        if current.version != update.expected_version {
            return Err(ContentError::Conflict);
        }
        if current.status == ArticleStatus::Published {
            current.slug.clone_from(&update.slug);
            current.title.clone_from(&update.title);
            current.summary.clone_from(&update.summary);
            current.markdown_source.clone_from(&update.markdown_source);
            current.rendered_html.clone_from(&update.rendered_html);
            validate_publish(&current)?;
        }
        record_revision(&mut transaction, article_id, update.operator_id).await?;

        // `None` 表示不改动密码列，SQL 中直接省略该赋值，避免把现有 hash 覆盖成 NULL。
        let set_password = update.access_password_hash.is_some();
        // PostgreSQL 预处理语句的占位符必须从 $1 连续编号，省略密码子句时后续参数前移一位。
        let (password_clause, comments_param, pinned_param, seo_params) = if set_password {
            (
                "access_password_hash = $11, ",
                "$12",
                "$13",
                ("$14", "$15", "$16", "$17"),
            )
        } else {
            ("", "$11", "$12", ("$13", "$14", "$15", "$16"))
        };
        let query = format!(
            "UPDATE articles SET category_id = $2, slug = $3, title = $4, summary = $5, \
             ai_brief = $10, cover_url = $6, markdown_source = $7, rendered_html = $8, \
             seo_keywords = $9, {password_clause}allow_comments = {comments_param}, \
             is_pinned = {pinned_param}, seo_title = {}, seo_description = {}, \
             canonical_url = {}, noindex = {}, version = version + 1, updated_at = now() \
             WHERE id = $1 RETURNING {ARTICLE_COLUMNS}",
            seo_params.0, seo_params.1, seo_params.2, seo_params.3
        );
        let statement = logged_query_as::<ArticleRow>(&query)
            .bind(article_id)
            .bind(update.category_id)
            .bind(update.slug.clone())
            .bind(update.title)
            .bind(update.summary)
            .bind(update.cover_url)
            .bind(update.markdown_source)
            .bind(update.rendered_html)
            .bind(update.seo_keywords)
            .bind(update.ai_brief);
        // 占位符按绑定顺序编号，密码子句存在时才绑定 $11。
        let statement = if set_password {
            statement.bind(update.access_password_hash.flatten())
        } else {
            statement
        };
        let row = statement
            .bind(update.allow_comments)
            .bind(update.is_pinned)
            .bind(update.seo_title)
            .bind(update.seo_description)
            .bind(update.canonical_url)
            .bind(update.noindex)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        if previous_slug != update.slug {
            // 当前文章重新启用自己的历史 Slug 时，先移除该条记录，避免自指向重定向。
            logged_query(
                "DELETE FROM article_slug_redirects WHERE article_id = $1 AND old_slug = $2::citext",
            )
            .bind(article_id)
            .bind(&update.slug)
            .execute(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
            logged_query(
                "INSERT INTO article_slug_redirects (article_id, old_slug) VALUES ($1, $2) \
                 ON CONFLICT (old_slug) DO UPDATE SET article_id = EXCLUDED.article_id",
            )
            .bind(article_id)
            .bind(previous_slug)
            .execute(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        }
        sync_tags(&mut transaction, article_id, &update.tag_ids).await?;
        let article = lock_article(&mut transaction, row.id).await?;
        transaction.commit().await.map_err(map_sqlx)?;
        Ok(article)
    }

    /// 状态机流转：锁行 → 校验 version 与转换合法性 → 已发布状态跑发布校验；published_at 随状态联动。
    async fn transition_article(
        &self,
        article_id: i64,
        expected_version: i64,
        target: ArticleStatus,
        operator_id: i64,
    ) -> Result<Article, ContentError> {
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        let current = lock_article(&mut transaction, article_id).await?;
        if current.version != expected_version {
            return Err(ContentError::Conflict);
        }
        if !current.status.can_transition_to(target) {
            return Err(ContentError::InvalidTransition);
        }
        if target == ArticleStatus::Published {
            validate_publish(&current)?;
        }
        record_revision(&mut transaction, article_id, operator_id).await?;

        // published_at / scheduled_at 随状态联动：首次发布补当前时间，转草稿清空，离开发定时状态清空 scheduled_at。
        let query = format!(
            "UPDATE articles SET status = $2, \
             scheduled_at = CASE WHEN $2 = 'scheduled' THEN scheduled_at ELSE NULL END, \
             published_at = CASE WHEN $2 = 'published' THEN COALESCE(published_at, now()) \
                 WHEN $2 = 'draft' THEN NULL ELSE published_at END, \
             version = version + 1, updated_at = now() \
             WHERE id = $1 RETURNING {ARTICLE_COLUMNS}"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(article_id)
            .bind(target.as_str())
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        transaction.commit().await.map_err(map_sqlx)?;
        row.try_into()
    }

    /// 物理删除（仅限 recycled）：显式删除关联表再删主行，删除范围清晰可查。
    async fn delete_article(&self, article_id: i64) -> Result<(), ContentError> {
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        let current = lock_article(&mut transaction, article_id).await?;
        // 只允许物理删除已回收的文章，防止误删可见内容；其他状态必须先走回收流程。
        if current.status != ArticleStatus::Recycled {
            return Err(ContentError::NotRecycled);
        }
        // 外键虽有 ON DELETE CASCADE，这里显式删除关联数据，保证删除范围清晰可查。
        for statement in [
            "DELETE FROM article_tags WHERE article_id = $1",
            "DELETE FROM article_revisions WHERE article_id = $1",
            "DELETE FROM article_chunks WHERE article_id = $1",
            "DELETE FROM articles WHERE id = $1",
        ] {
            logged_query(statement)
                .bind(article_id)
                .execute(&mut *transaction)
                .await
                .map_err(map_sqlx)?;
        }
        transaction.commit().await.map_err(map_sqlx)
    }

    /// 设定/修改定时发布时间：允许 `draft` 或 `scheduled` 状态下设置，要求正文完整。
    async fn schedule_article(
        &self,
        article_id: i64,
        expected_version: i64,
        scheduled_at: OffsetDateTime,
        operator_id: i64,
    ) -> Result<Article, ContentError> {
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        let current = lock_article(&mut transaction, article_id).await?;
        if current.version != expected_version {
            return Err(ContentError::Conflict);
        }
        if !matches!(
            current.status,
            ArticleStatus::Draft | ArticleStatus::Scheduled
        ) {
            return Err(ContentError::InvalidTransition);
        }
        validate_publish(&current)?;
        record_revision(&mut transaction, article_id, operator_id).await?;
        let query = format!(
            "UPDATE articles SET status = 'scheduled', scheduled_at = $2, \
             version = version + 1, updated_at = now() \
             WHERE id = $1 RETURNING {ARTICLE_COLUMNS}"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(article_id)
            .bind(scheduled_at)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        transaction.commit().await.map_err(map_sqlx)?;
        row.try_into()
    }

    /// 取消定时发布：`scheduled` 退回 `draft` 并清空 `scheduled_at`。
    async fn unschedule_article(
        &self,
        article_id: i64,
        expected_version: i64,
        operator_id: i64,
    ) -> Result<Article, ContentError> {
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        let current = lock_article(&mut transaction, article_id).await?;
        if current.version != expected_version {
            return Err(ContentError::Conflict);
        }
        if current.status != ArticleStatus::Scheduled {
            return Err(ContentError::InvalidTransition);
        }
        record_revision(&mut transaction, article_id, operator_id).await?;
        let query = format!(
            "UPDATE articles SET status = 'draft', scheduled_at = NULL, \
             version = version + 1, updated_at = now() \
             WHERE id = $1 RETURNING {ARTICLE_COLUMNS}"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(article_id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        transaction.commit().await.map_err(map_sqlx)?;
        row.try_into()
    }

    /// 后台 Worker 调用：使用 `FOR UPDATE SKIP LOCKED` 原子晋升所有已到点的定时文章。
    async fn promote_due_scheduled_articles(
        &self,
        now: OffsetDateTime,
        limit: i64,
    ) -> Result<Vec<Article>, ContentError> {
        let limit = limit.clamp(1, 50);
        let query = format!(
            "UPDATE articles SET status = 'published', \
             published_at = COALESCE(published_at, scheduled_at, $1), \
             scheduled_at = NULL, version = version + 1, updated_at = now() \
             WHERE id IN ( \
                 SELECT id FROM articles \
                 WHERE status = 'scheduled' AND scheduled_at <= $1 AND deleted_at IS NULL \
                 ORDER BY scheduled_at ASC, id ASC \
                 LIMIT $2 \
                 FOR UPDATE SKIP LOCKED \
             ) RETURNING {ARTICLE_COLUMNS}"
        );
        let rows = logged_query_as::<ArticleRow>(&query)
            .bind(now)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// 创建草稿预览链接（仅保存 `token_hash`）。
    async fn create_preview_link(
        &self,
        article_id: i64,
        token_hash: &str,
        label: &str,
        created_by: i64,
        expires_at: OffsetDateTime,
    ) -> Result<ArticlePreviewLink, ContentError> {
        let exists = logged_query_scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM articles WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(article_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if !exists {
            return Err(ContentError::NotFound);
        }
        let row = logged_query_as::<PreviewLinkRow>(
            "INSERT INTO article_preview_links \
             (article_id, token_hash, label, created_by, expires_at) \
             VALUES ($1, $2, $3, $4, $5) \
             RETURNING id, article_id, label, created_by, expires_at, revoked_at, \
             access_count, last_accessed_at, created_at",
        )
        .bind(article_id)
        .bind(token_hash)
        .bind(label)
        .bind(created_by)
        .bind(expires_at)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(row.into())
    }

    /// 列出指定文章的预览链接（不含 `token_hash`）。
    async fn list_preview_links(
        &self,
        article_id: i64,
    ) -> Result<Vec<ArticlePreviewLink>, ContentError> {
        let rows = logged_query_as::<PreviewLinkRow>(
            "SELECT id, article_id, label, created_by, expires_at, revoked_at, \
             access_count, last_accessed_at, created_at \
             FROM article_preview_links \
             WHERE article_id = $1 \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(article_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// 撤销预览链接。
    async fn revoke_preview_link(
        &self,
        article_id: i64,
        link_id: i64,
    ) -> Result<bool, ContentError> {
        let affected = logged_query(
            "UPDATE article_preview_links SET revoked_at = COALESCE(revoked_at, now()) \
             WHERE id = $1 AND article_id = $2",
        )
        .bind(link_id)
        .bind(article_id)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?
        .rows_affected();
        Ok(affected > 0)
    }

    /// 校验并消费预览链接：未撤销、未过期、文章未软删除时原子递增访问计数。
    async fn consume_preview_link(
        &self,
        token_hash: &str,
        now: OffsetDateTime,
    ) -> Result<Option<(Article, ArticlePreviewLink)>, ContentError> {
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        let link = logged_query_as::<PreviewLinkRow>(
            "UPDATE article_preview_links \
             SET access_count = access_count + 1, last_accessed_at = $2 \
             WHERE token_hash = $1 \
               AND revoked_at IS NULL \
               AND expires_at > $2 \
               AND EXISTS(SELECT 1 FROM articles WHERE id = article_preview_links.article_id AND deleted_at IS NULL) \
             RETURNING id, article_id, label, created_by, expires_at, revoked_at, \
             access_count, last_accessed_at, created_at",
        )
        .bind(token_hash)
        .bind(now)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(map_sqlx)?;
        let Some(link) = link else {
            return Ok(None);
        };
        let article_query =
            format!("SELECT {ARTICLE_COLUMNS} FROM articles WHERE id = $1 AND deleted_at IS NULL");
        let article = logged_query_as::<ArticleRow>(&article_query)
            .bind(link.article_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        let Some(article) = article else {
            return Ok(None);
        };
        transaction.commit().await.map_err(map_sqlx)?;
        Ok(Some((article.try_into()?, link.into())))
    }

    /// 下锚重排：这批文章整体落到原 sort_order 槽位区间正前方的连续新区块
    /// （base = 批内最小 sort_order，新值 = base - len + 序位），块内顺序即入参顺序。
    /// 块内值严格递增互不冲突；未入参文章的相对位置不受影响；
    /// 全表同值（如默认 0）时新区块全部小于 base，批内顺序同样立即可见。
    async fn reorder_articles(&self, ordered_ids: Vec<i64>) -> Result<(), ContentError> {
        if ordered_ids.is_empty() {
            return Ok(());
        }
        let positions: Vec<i32> = (0..ordered_ids.len() as i32).collect();
        // base 取批内最小 sort_order 减去批长，新区间 [base, base+len) 落在原区间正前方
        // 且与批外任何 ≥ 原最小值的槽位错开；批内严格递增，无自冲突。
        let result = logged_query(
            "WITH base AS (SELECT MIN(sort_order) - $3 AS v FROM articles WHERE id = ANY($1)), \
             newpos AS (SELECT u.id, u.ord FROM unnest($1::bigint[], $2::int4[]) AS u(id, ord)) \
             UPDATE articles SET sort_order = (SELECT v FROM base) + newpos.ord \
             FROM newpos WHERE articles.id = newpos.id",
        )
        .bind(&ordered_ids)
        .bind(&positions)
        .bind(ordered_ids.len() as i32)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        // 入参混入不存在/重复 id 时行数必然对不上，保持 NotFound 语义且不产生部分写入
        // （单条 UPDATE 语句自身是原子的）。
        if result.rows_affected() != ordered_ids.len() as u64 {
            return Err(ContentError::NotFound);
        }
        Ok(())
    }

    /// 局部写入语义（不做全表稠密重编号）：只在同一 `is_pinned` 分组内写受影响的行，
    /// 组内可见顺序为 `sort_order ASC, id DESC`。Up/Down 先找该序下的相邻文章 Y
    /// （Up 取前驱、Down 取后继，见 `article_move_neighbor`），Y 不存在说明 X 已在
    /// 分组边界（置顶组/非置顶组的最前或最后），不做任何写入并返回 `Ok(false)`：
    /// 1. `X.sort_order != Y.sort_order`：只 UPDATE X、Y 两行交换值。
    /// 2. `X.sort_order == Y.sort_order`（并列组，常见于默认值 0）：组内顺序由
    ///    `id DESC` 决定，交换必须让 X 与 Y 取不同的值。Up（Y 在 X 前，Y.id > X.id）
    ///    时把 `{组内 id < X.id} ∪ {Y}` 整体上抬一个值（s+1）：X 与组内 id 更大的成员
    ///    留在 s，按 id DESC 仍排在 X 前，Y 落到 s+1 值层，于是 X 恰好越过 Y 一位；
    ///    Down（Y.id < X.id）对称地把 `{组内 id > X.id} ∪ {Y}` 下沉到 s-1。两条
    ///    UPDATE 的 WHERE 都限定 `is_pinned + sort_order = s`，不触碰组外与其他值层
    ///    的行。正确性反例说明：若改为「X 与其前方成员整体平移」（同值平移且不分离
    ///    X、Y），并列组内相对顺序不变，移动是无效 no-op——因此平移集必须只含 X、Y
    ///    中的一侧。精确性边界：纯并列组（默认全 0）与纯 distinct 值状态下 X 恰好
    ///    逐位移动；混合状态（distinct 交换中邻居属于另一个并列组，或 s±1 值层已被
    ///    其他成员占据）下 X 的落位由目标值层的 `id DESC` 决定，可能一次越过整个
    ///    并列组——这是局部写入相对旧全表稠密重编号的语义折衷，移动方向与边界判定
    ///    保持一致。
    /// Top/Bottom：边界判定等价于「Up 无前驱 / Down 无后继」；不在边界时单条
    /// UPDATE 把 X 写到分组 `MIN(sort_order) - 1` / `MAX(sort_order) + 1`（Top 落到
    /// 分组最前、Bottom 落到分组最后），不写其他行。
    /// 与 reorder_articles 一致，不更新 `updated_at`。
    async fn move_article(
        &self,
        article_id: i64,
        direction: MoveDirection,
    ) -> Result<bool, ContentError> {
        let (is_pinned, sort_order) = logged_query_as::<(bool, i32)>(
            "SELECT is_pinned, sort_order FROM articles WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(article_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::NotFound)?;

        // Top 已在分组最前等价于「Up 无前驱」，Bottom 已在最后等价于「Down 无后继」。
        let neighbor_direction = match direction {
            MoveDirection::Top => MoveDirection::Up,
            MoveDirection::Bottom => MoveDirection::Down,
            step => step,
        };
        let neighbor = self
            .article_move_neighbor(article_id, is_pinned, sort_order, neighbor_direction)
            .await?;
        let Some((neighbor_id, neighbor_order)) = neighbor else {
            return Ok(false);
        };

        match direction {
            MoveDirection::Top | MoveDirection::Bottom => {
                let query = if direction == MoveDirection::Top {
                    logged_query(
                        "UPDATE articles SET sort_order = ( \
                             SELECT MIN(sort_order) FROM articles \
                             WHERE deleted_at IS NULL AND is_pinned = $1 \
                         ) - 1 WHERE id = $2",
                    )
                } else {
                    logged_query(
                        "UPDATE articles SET sort_order = ( \
                             SELECT MAX(sort_order) FROM articles \
                             WHERE deleted_at IS NULL AND is_pinned = $1 \
                         ) + 1 WHERE id = $2",
                    )
                };
                query
                    .bind(is_pinned)
                    .bind(article_id)
                    .execute(&self.pool)
                    .await
                    .map_err(map_sqlx)?;
            }
            MoveDirection::Up | MoveDirection::Down if neighbor_order != sort_order => {
                // 值不同：只 UPDATE X、Y 两行交换 sort_order，单条语句自身原子。
                logged_query(
                    "UPDATE articles SET sort_order = CASE id WHEN $1 THEN $3 WHEN $2 THEN $4 END \
                     WHERE id IN ($1, $2)",
                )
                .bind(article_id)
                .bind(neighbor_id)
                .bind(neighbor_order)
                .bind(sort_order)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx)?;
            }
            MoveDirection::Up => {
                // 并列组（Y.id > X.id）：上抬 {组内 id < X.id} ∪ {Y} 到 s+1。
                logged_query(
                    "UPDATE articles SET sort_order = sort_order + 1 \
                     WHERE deleted_at IS NULL AND is_pinned = $1 AND sort_order = $2 \
                       AND (id < $3 OR id = $4)",
                )
                .bind(is_pinned)
                .bind(sort_order)
                .bind(article_id)
                .bind(neighbor_id)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx)?;
            }
            MoveDirection::Down => {
                // 并列组（Y.id < X.id）：下沉 {组内 id > X.id} ∪ {Y} 到 s-1。
                logged_query(
                    "UPDATE articles SET sort_order = sort_order - 1 \
                     WHERE deleted_at IS NULL AND is_pinned = $1 AND sort_order = $2 \
                       AND (id > $3 OR id = $4)",
                )
                .bind(is_pinned)
                .bind(sort_order)
                .bind(article_id)
                .bind(neighbor_id)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx)?;
            }
        }
        Ok(true)
    }

    /// 版本列表，新→旧（受 `site_settings.article_revision_limit` 上限约束，0 表示不限制）。
    async fn list_revisions(&self, article_id: i64) -> Result<Vec<ArticleRevision>, ContentError> {
        let limit = load_article_revision_limit(&self.pool).await?;
        let rows = if limit > 0 {
            logged_query_as::<RevisionRow>(
                "SELECT article_id, revision_no, markdown_source, metadata_snapshot, operator_id, \
                 created_at FROM article_revisions WHERE article_id = $1 \
                 ORDER BY revision_no DESC LIMIT $2",
            )
            .bind(article_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?
        } else {
            logged_query_as::<RevisionRow>(
                "SELECT article_id, revision_no, markdown_source, metadata_snapshot, operator_id, \
                 created_at FROM article_revisions WHERE article_id = $1 \
                 ORDER BY revision_no DESC",
            )
            .bind(article_id)
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx)?
        };
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// 按版本号取单个历史版本。
    async fn find_revision(
        &self,
        article_id: i64,
        revision_no: i64,
    ) -> Result<Option<ArticleRevision>, ContentError> {
        let row = logged_query_as::<RevisionRow>(
            "SELECT article_id, revision_no, markdown_source, metadata_snapshot, operator_id, \
             created_at FROM article_revisions WHERE article_id = $1 AND revision_no = $2",
        )
        .bind(article_id)
        .bind(revision_no)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.map(TryInto::try_into).transpose()
    }

    /// 恢复历史版本：锁行校验 → 已发布文章先用恢复值跑发布校验 → 为当前版留档 → 全字段覆盖。
    async fn restore_revision(
        &self,
        article_id: i64,
        restore: RevisionRestore,
    ) -> Result<Article, ContentError> {
        let mut transaction = self.pool.begin().await.map_err(map_sqlx)?;
        let mut current = lock_article(&mut transaction, article_id).await?;
        if current.version != restore.expected_version {
            return Err(ContentError::Conflict);
        }
        let revision = logged_query_as::<RevisionRow>(
            "SELECT article_id, revision_no, markdown_source, metadata_snapshot, operator_id, \
             created_at FROM article_revisions WHERE article_id = $1 AND revision_no = $2",
        )
        .bind(article_id)
        .bind(restore.revision_no)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::RevisionNotFound)?;
        let revision = ArticleRevision::try_from(revision)?;
        let metadata = revision.metadata;

        validate_draft(&metadata.title, &metadata.summary, &metadata.slug)?;
        ensure_slug_not_redirected(&mut transaction, &metadata.slug, Some(article_id)).await?;
        let previous_slug = current.slug.clone();
        // 已发布文章恢复后仍必须满足发布校验，否则会违反 articles_published_content_check 约束。
        if current.status == ArticleStatus::Published {
            current.slug.clone_from(&metadata.slug);
            current.title.clone_from(&metadata.title);
            current.summary.clone_from(&metadata.summary);
            current
                .markdown_source
                .clone_from(&revision.markdown_source);
            current.rendered_html.clone_from(&restore.rendered_html);
            validate_publish(&current)?;
        }
        // 恢复前先为当前版本留档，保证任何一次写操作都可回溯。
        record_revision(&mut transaction, article_id, restore.operator_id).await?;

        let query = format!(
            "UPDATE articles SET category_id = $2, slug = $3, title = $4, summary = $5, \
             ai_brief = $13, cover_url = $6, markdown_source = $7, rendered_html = $8, \
             seo_keywords = $9, access_password_hash = $10, allow_comments = $11, is_pinned = $12, \
             seo_title = $14, seo_description = $15, canonical_url = $16, noindex = $17, \
             version = version + 1, updated_at = now() \
             WHERE id = $1 RETURNING {ARTICLE_COLUMNS}"
        );
        let row = logged_query_as::<ArticleRow>(&query)
            .bind(article_id)
            .bind(metadata.category_id)
            .bind(metadata.slug.clone())
            .bind(metadata.title)
            .bind(metadata.summary)
            .bind(metadata.cover_url)
            .bind(revision.markdown_source)
            .bind(restore.rendered_html)
            .bind(metadata.seo_keywords)
            .bind(metadata.access_password_hash)
            .bind(metadata.allow_comments)
            .bind(metadata.is_pinned)
            .bind(metadata.ai_brief)
            .bind(metadata.seo_title)
            .bind(metadata.seo_description)
            .bind(metadata.canonical_url)
            .bind(metadata.noindex)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        if previous_slug != metadata.slug {
            logged_query(
                "DELETE FROM article_slug_redirects WHERE article_id = $1 AND old_slug = $2::citext",
            )
            .bind(article_id)
            .bind(&metadata.slug)
            .execute(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
            logged_query(
                "INSERT INTO article_slug_redirects (article_id, old_slug) VALUES ($1, $2) \
                 ON CONFLICT (old_slug) DO UPDATE SET article_id = EXCLUDED.article_id",
            )
            .bind(article_id)
            .bind(previous_slug)
            .execute(&mut *transaction)
            .await
            .map_err(map_sqlx)?;
        }
        sync_tags(&mut transaction, article_id, &metadata.tag_ids).await?;
        let article = lock_article(&mut transaction, row.id).await?;
        transaction.commit().await.map_err(map_sqlx)?;
        Ok(article)
    }

    /// 按 kind 列分类（排序：sort_order, name, id）。
    async fn list_categories(&self, kind: CategoryKind) -> Result<Vec<Category>, ContentError> {
        let rows = logged_query_as::<CategoryRow>(
            "SELECT id, parent_id, kind, name, slug::text AS slug, description FROM categories \
             WHERE kind = $1 AND deleted_at IS NULL \
             ORDER BY sort_order, name, id",
        )
        .bind(kind.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        rows.into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<_>, _>>()
    }

    /// 按 kind 分页查询分类，支持 keyword 匹配 name / slug。
    async fn list_categories_page(
        &self,
        kind: CategoryKind,
        query: TaxonomyListQuery,
    ) -> Result<CategoryPage, ContentError> {
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);
        let offset = i64::from(page - 1) * i64::from(page_size);
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(like_pattern);

        let total = logged_query_scalar::<i64>(
            "SELECT count(*) FROM categories \
             WHERE kind = $1 AND deleted_at IS NULL \
             AND ($2::text IS NULL OR name ILIKE $2 ESCAPE '\\' OR slug::text ILIKE $2 ESCAPE '\\')",
        )
        .bind(kind.as_str())
        .bind(keyword.as_deref())
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;

        let rows = logged_query_as::<CategoryRow>(
            "SELECT id, parent_id, kind, name, slug::text AS slug, description FROM categories \
             WHERE kind = $1 AND deleted_at IS NULL \
             AND ($2::text IS NULL OR name ILIKE $2 ESCAPE '\\' OR slug::text ILIKE $2 ESCAPE '\\') \
             ORDER BY sort_order, name, id \
             LIMIT $3 OFFSET $4",
        )
        .bind(kind.as_str())
        .bind(keyword.as_deref())
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;

        let items = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(CategoryPage {
            items,
            total,
            page,
            page_size,
        })
    }

    /// 新建分类（name/slug 规范化）。
    async fn create_category(&self, mut category: NewCategory) -> Result<Category, ContentError> {
        category.name = validate_taxonomy_name(&category.name)?;
        category.slug = normalize_slug(&category.slug)?;
        let row = logged_query_as::<CategoryRow>(
            "INSERT INTO categories (parent_id, kind, name, slug, description) \
             VALUES ($1, $2, $3, $4, $5) \
             RETURNING id, parent_id, kind, name, slug::text AS slug, description",
        )
        .bind(category.parent_id)
        .bind(category.kind.as_str())
        .bind(category.name)
        .bind(category.slug)
        .bind(category.description.trim())
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        row.try_into()
    }

    /// 更新分类；WHERE 带 kind 防止跨 kind 误改。
    async fn update_category(
        &self,
        category_id: i64,
        kind: CategoryKind,
        mut update: CategoryUpdate,
    ) -> Result<Category, ContentError> {
        update.name = validate_taxonomy_name(&update.name)?;
        update.slug = normalize_slug(&update.slug)?;
        let row = logged_query_as::<CategoryRow>(
            "UPDATE categories SET name = $3, slug = $4, updated_at = now() \
             WHERE id = $1 AND kind = $2 AND deleted_at IS NULL \
             RETURNING id, parent_id, kind, name, slug::text AS slug, description",
        )
        .bind(category_id)
        .bind(kind.as_str())
        .bind(update.name)
        .bind(update.slug)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::NotFound)?;
        row.try_into()
    }

    /// 引用保护：仍被内容使用时返回引用数拒绝删除；物理删除以释放 (kind, slug) 唯一槽位（软删会挡住同名重建）。
    async fn delete_category(
        &self,
        category_id: i64,
        kind: CategoryKind,
    ) -> Result<(), ContentError> {
        // 引用保护：仍有内容使用时拒绝删除并返回引用数，避免产生悬空分类。
        // 引用表随 kind 而变：article → articles，gallery → galleries，link → links。
        let references_sql = match kind {
            CategoryKind::Article => {
                "SELECT count(*) FROM articles WHERE category_id = $1 AND deleted_at IS NULL"
            }
            CategoryKind::Gallery => {
                "SELECT count(*) FROM galleries WHERE category_id = $1 AND deleted_at IS NULL"
            }
            CategoryKind::Link => {
                "SELECT count(*) FROM links WHERE category_id = $1 AND deleted_at IS NULL"
            }
        };
        let references = logged_query_scalar::<i64>(references_sql)
            .bind(category_id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx)?;
        if references > 0 {
            return Err(ContentError::Referenced { count: references });
        }
        // 物理删除：UNIQUE (kind, slug) 不区分已删除行，软删除会导致同名 slug 无法重建。
        let result = logged_query(
            "DELETE FROM categories WHERE id = $1 AND kind = $2 AND deleted_at IS NULL",
        )
        .bind(category_id)
        .bind(kind.as_str())
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(ContentError::NotFound);
        }
        Ok(())
    }

    /// 全部标签（按名称排序）。
    async fn list_tags(&self) -> Result<Vec<Tag>, ContentError> {
        let rows = logged_query_as::<TagRow>(
            "SELECT id, name::text AS name, slug::text AS slug FROM tags ORDER BY name, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// 分页查询标签，支持 keyword 匹配 name / slug。
    async fn list_tags_page(&self, query: TaxonomyListQuery) -> Result<TagPage, ContentError> {
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);
        let offset = i64::from(page - 1) * i64::from(page_size);
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(like_pattern);

        let total = logged_query_scalar::<i64>(
            "SELECT count(*) FROM tags \
             WHERE ($1::text IS NULL OR name::text ILIKE $1 ESCAPE '\\' OR slug::text ILIKE $1 ESCAPE '\\')",
        )
        .bind(keyword.as_deref())
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;

        let rows = logged_query_as::<TagRow>(
            "SELECT id, name::text AS name, slug::text AS slug FROM tags \
             WHERE ($1::text IS NULL OR name::text ILIKE $1 ESCAPE '\\' OR slug::text ILIKE $1 ESCAPE '\\') \
             ORDER BY name, id \
             LIMIT $2 OFFSET $3",
        )
        .bind(keyword.as_deref())
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;

        Ok(TagPage {
            items: rows.into_iter().map(Into::into).collect(),
            total,
            page,
            page_size,
        })
    }

    /// 新建标签（name/slug 规范化）。
    async fn create_tag(&self, mut tag: NewTag) -> Result<Tag, ContentError> {
        tag.name = validate_taxonomy_name(&tag.name)?;
        tag.slug = normalize_slug(&tag.slug)?;
        let row = logged_query_as::<TagRow>(
            "INSERT INTO tags (name, slug) VALUES ($1, $2) \
             RETURNING id, name::text AS name, slug::text AS slug",
        )
        .bind(tag.name)
        .bind(tag.slug)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(row.into())
    }

    /// 更新标签。
    async fn update_tag(&self, tag_id: i64, mut update: TagUpdate) -> Result<Tag, ContentError> {
        update.name = validate_taxonomy_name(&update.name)?;
        update.slug = normalize_slug(&update.slug)?;
        let row = logged_query_as::<TagRow>(
            "UPDATE tags SET name = $2, slug = $3, updated_at = now() WHERE id = $1 \
             RETURNING id, name::text AS name, slug::text AS slug",
        )
        .bind(tag_id)
        .bind(update.name)
        .bind(update.slug)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::NotFound)?;
        Ok(row.into())
    }

    /// 引用保护：仍被文章关联时返回引用数拒绝删除。
    async fn delete_tag(&self, tag_id: i64) -> Result<(), ContentError> {
        // 引用保护：仍被文章关联时拒绝删除并返回引用数。
        let references = logged_query_scalar::<i64>(
            "SELECT count(*) FROM article_tags \
             WHERE tag_id = $1 AND EXISTS (SELECT 1 FROM articles \
                 WHERE id = article_tags.article_id AND deleted_at IS NULL)",
        )
        .bind(tag_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_sqlx)?;
        if references > 0 {
            return Err(ContentError::Referenced { count: references });
        }
        let result = logged_query("DELETE FROM tags WHERE id = $1")
            .bind(tag_id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        if result.rows_affected() == 0 {
            return Err(ContentError::NotFound);
        }
        Ok(())
    }
}

/// 写入前校验分类存在且 kind = article；None 表示不分类，直接通过。
async fn validate_category(
    transaction: &mut Transaction<'_, Postgres>,
    category_id: Option<i64>,
) -> Result<(), ContentError> {
    let Some(category_id) = category_id else {
        return Ok(());
    };
    let exists = logged_query_scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM categories \
         WHERE id = $1 AND kind = 'article' AND deleted_at IS NULL)",
    )
    .bind(category_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(map_sqlx)?;
    if !exists {
        return Err(ContentError::NotFound);
    }
    Ok(())
}

/// 锁定重定向表并拒绝占用其他文章历史 Slug；表锁只覆盖短暂写入事务，避免跨表检查竞态。
async fn ensure_slug_not_redirected(
    transaction: &mut Transaction<'_, Postgres>,
    slug: &str,
    article_id: Option<i64>,
) -> Result<(), ContentError> {
    logged_query("LOCK TABLE article_slug_redirects IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **transaction)
        .await
        .map_err(map_sqlx)?;
    let exists = logged_query_scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM article_slug_redirects WHERE old_slug = $1::citext \
         AND ($2::bigint IS NULL OR article_id <> $2))",
    )
    .bind(slug)
    .bind(article_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(map_sqlx)?;
    if exists {
        return Err(ContentError::Conflict);
    }
    Ok(())
}

/// SELECT ... FOR UPDATE 锁行返回当前版本：乐观锁比对与状态校验的并发基础。
async fn lock_article(
    transaction: &mut Transaction<'_, Postgres>,
    article_id: i64,
) -> Result<Article, ContentError> {
    let query = format!(
        "SELECT {ARTICLE_COLUMNS} FROM articles \
         WHERE id = $1 AND deleted_at IS NULL FOR UPDATE"
    );
    let row = logged_query_as::<ArticleRow>(&query)
        .bind(article_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(map_sqlx)?
        .ok_or(ContentError::NotFound)?;
    row.try_into()
}

/// 把文章当前版本留档到 article_revisions（INSERT ... SELECT，版本号取当前 version）。
async fn record_revision(
    transaction: &mut Transaction<'_, Postgres>,
    article_id: i64,
    operator_id: i64,
) -> Result<(), ContentError> {
    logged_query(
        "INSERT INTO article_revisions \
         (article_id, revision_no, markdown_source, metadata_snapshot, operator_id) \
         SELECT id, version, markdown_source, jsonb_build_object( \
             'title', title, 'slug', slug::text, 'summary', summary, 'ai_brief', ai_brief, \
             'category_id', category_id, \
             'cover_url', cover_url, 'seo_keywords', seo_keywords, \
             'seo_title', seo_title, 'seo_description', seo_description, \
             'canonical_url', canonical_url, 'noindex', noindex, \
             'access_password_hash', access_password_hash, 'allow_comments', allow_comments, \
             'is_pinned', is_pinned, 'status', status, 'published_at', published_at, \
             'tag_ids', COALESCE((SELECT jsonb_agg(tag_id ORDER BY tag_id) FROM article_tags \
                 WHERE article_id = articles.id), '[]'::jsonb)), $2 \
         FROM articles WHERE id = $1",
    )
    .bind(article_id)
    .bind(operator_id)
    .execute(&mut **transaction)
    .await
    .map_err(map_sqlx)?;
    let limit = load_article_revision_limit_tx(transaction).await?;
    if limit > 0 {
        prune_revisions(transaction, article_id, limit).await?;
    }
    Ok(())
}

/// 读取站点配置的文章历史版本保留上限；若单行设置缺失则回退默认值。
async fn load_article_revision_limit(pool: &PgPool) -> Result<i64, ContentError> {
    let limit =
        logged_query_scalar::<i32>("SELECT article_revision_limit FROM site_settings WHERE id = 1")
            .fetch_optional(pool)
            .await
            .map_err(map_sqlx)?
            .unwrap_or(DEFAULT_ARTICLE_REVISION_LIMIT);
    Ok(i64::from(limit))
}

/// 事务内读取站点配置的文章历史版本保留上限；若单行设置缺失则回退默认值。
async fn load_article_revision_limit_tx(
    transaction: &mut Transaction<'_, Postgres>,
) -> Result<i64, ContentError> {
    let limit =
        logged_query_scalar::<i32>("SELECT article_revision_limit FROM site_settings WHERE id = 1")
            .fetch_optional(&mut **transaction)
            .await
            .map_err(map_sqlx)?
            .unwrap_or(DEFAULT_ARTICLE_REVISION_LIMIT);
    Ok(i64::from(limit))
}

/// 裁剪超出上限的旧历史版本，保留 `revision_no` 最大的 `max_revisions` 条记录。
/// 利用 `(article_id, revision_no DESC)` 索引定位第 `max_revisions + 1` 条并一次性删除更早记录；
/// 未超限时子查询返回 NULL，SQL 删除 0 行。
async fn prune_revisions(
    transaction: &mut Transaction<'_, Postgres>,
    article_id: i64,
    max_revisions: i64,
) -> Result<(), ContentError> {
    if max_revisions <= 0 {
        return Ok(());
    }
    logged_query(
        "DELETE FROM article_revisions \
         WHERE article_id = $1 \
           AND revision_no <= ( \
               SELECT revision_no \
               FROM article_revisions \
               WHERE article_id = $1 \
               ORDER BY revision_no DESC \
               OFFSET $2 \
               LIMIT 1 \
           )",
    )
    .bind(article_id)
    .bind(max_revisions)
    .execute(&mut **transaction)
    .await
    .map_err(map_sqlx)?;
    Ok(())
}

/// 全量同步文章-标签关联：先校验标签全部存在，再删旧插新。
async fn sync_tags(
    transaction: &mut Transaction<'_, Postgres>,
    article_id: i64,
    tag_ids: &[i64],
) -> Result<(), ContentError> {
    // 先校验标签全部存在，避免部分写入产生悬挂引用。
    if !tag_ids.is_empty() {
        let found = logged_query_scalar::<i64>("SELECT count(*) FROM tags WHERE id = ANY($1)")
            .bind(tag_ids)
            .fetch_one(&mut **transaction)
            .await
            .map_err(map_sqlx)?;
        if found != i64::try_from(tag_ids.len()).map_err(|_| ContentError::StoreUnavailable)? {
            return Err(ContentError::NotFound);
        }
    }

    // 全量替换语义：删旧再插新。
    logged_query("DELETE FROM article_tags WHERE article_id = $1")
        .bind(article_id)
        .execute(&mut **transaction)
        .await
        .map_err(map_sqlx)?;
    if !tag_ids.is_empty() {
        logged_query(
            "INSERT INTO article_tags (article_id, tag_id) \
             SELECT $1, tag_id FROM unnest($2::bigint[]) AS u(tag_id)",
        )
        .bind(article_id)
        .bind(tag_ids)
        .execute(&mut **transaction)
        .await
        .map_err(map_sqlx)?;
    }
    Ok(())
}

/// 标签 ID 归一：排序 + 去重，与数据库数组比较语义保持一致。
fn normalize_tag_ids(tag_ids: &mut Vec<i64>) {
    tag_ids.sort_unstable();
    tag_ids.dedup();
}

/// SQLx 错误到 ContentError 的映射（存储故障记日志后归为 StoreUnavailable）。
fn map_sqlx(error: sqlx::Error) -> ContentError {
    if error
        .as_database_error()
        .is_some_and(|database_error| database_error.is_unique_violation())
    {
        ContentError::Conflict
    } else if error
        .as_database_error()
        .is_some_and(|database_error| database_error.is_foreign_key_violation())
    {
        ContentError::NotFound
    } else {
        tracing::error!(error = %error, "content repository operation failed");
        ContentError::StoreUnavailable
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, ensure};
    use aries_core::content::MarkdownRenderer;
    use uuid::Uuid;

    use super::*;
    use crate::ComrakMarkdownRenderer;

    #[tokio::test]
    async fn postgresql_repository_covers_article_publish_lifecycle() -> anyhow::Result<()> {
        if std::env::var("ARIES_RUN_DATABASE_TESTS").as_deref() != Ok("1") {
            return Ok(());
        }
        let _ = dotenvy::dotenv();
        let base_config = crate::PostgresConfig::from_env()?;
        let admin_pool = crate::connect_postgres(&base_config).await?;
        let test_schema = format!("aries_test_{}", Uuid::now_v7().simple());

        // 随机 Schema 隔离业务数据，测试无论成功或失败都会执行清理。
        logged_query(&format!("CREATE SCHEMA \"{test_schema}\""))
            .execute(&admin_pool)
            .await
            .context("failed to create isolated content test schema")?;
        let test_config = crate::PostgresConfig {
            options: base_config.options.clone(),
            schema: format!("{test_schema},{}", base_config.schema()),
            slow_query_ms: 0,
        };
        let test_pool = crate::connect_postgres(&test_config).await?;
        let scenario_result = async {
            crate::run_migrations(&test_pool).await?;
            run_repository_scenario(&test_pool).await
        }
        .await;

        test_pool.close().await;
        let cleanup_result = logged_query(&format!("DROP SCHEMA \"{test_schema}\" CASCADE"))
            .execute(&admin_pool)
            .await
            .context("failed to remove isolated content test schema");
        admin_pool.close().await;

        scenario_result?;
        cleanup_result?;
        Ok(())
    }

    #[tokio::test]
    async fn postgresql_repository_reorder_articles_keeps_slots() -> anyhow::Result<()> {
        if std::env::var("ARIES_RUN_DATABASE_TESTS").as_deref() != Ok("1") {
            return Ok(());
        }
        let _ = dotenvy::dotenv();
        let base_config = crate::PostgresConfig::from_env()?;
        let admin_pool = crate::connect_postgres(&base_config).await?;
        let test_schema = format!("aries_test_{}", Uuid::now_v7().simple());
        logged_query(&format!("CREATE SCHEMA \"{test_schema}\""))
            .execute(&admin_pool)
            .await
            .context("failed to create isolated content test schema")?;
        let test_config = crate::PostgresConfig {
            options: base_config.options.clone(),
            schema: format!("{test_schema},{}", base_config.schema()),
            slow_query_ms: 0,
        };
        let test_pool = crate::connect_postgres(&test_config).await?;
        let scenario_result = async {
            crate::run_migrations(&test_pool).await?;
            let user_id = logged_query_scalar::<i64>(
                "INSERT INTO users \
                 (username, email, password_hash, display_name, role, status) \
                 VALUES ('editor', 'editor@example.com', 'hash', 'Editor', 'editor', 'active') \
                 RETURNING id",
            )
            .fetch_one(&test_pool)
            .await?;
            let repository = PostgresContentRepository::new(test_pool.clone());
            let rendered = "<p>x</p>".to_owned();
            let mut ids = Vec::new();
            for index in 0..4 {
                let article = repository
                    .create_article(NewArticle {
                        author_id: user_id,
                        category_id: None,
                        slug: format!("reorder-{index}"),
                        title: format!("Reorder {index}"),
                        summary: String::new(),
                        ai_brief: None,
                        cover_url: None,
                        markdown_source: "x".to_owned(),
                        rendered_html: rendered.clone(),
                        seo_keywords: Vec::new(),
                        seo_title: None,
                        seo_description: None,
                        canonical_url: None,
                        noindex: false,
                        access_password_hash: None,
                        allow_comments: true,
                        is_pinned: false,
                        tag_ids: Vec::new(),
                    })
                    .await?;
                ids.push(article.id);
            }
            // 初始 sort_order 全部为默认值 0（不可区分槽位）。
            // 全量倒序重排：新区块 [-4,-3,-2,-1] 全部小于 0，批内顺序立即可见。
            repository
                .reorder_articles(vec![ids[3], ids[2], ids[1], ids[0]])
                .await?;
            let page = repository
                .list_articles(ArticleListQuery {
                    page: 1,
                    page_size: 10,
                    sort: ArticleSort::SortOrder,
                    order: SortOrder::Asc,
                    ..ArticleListQuery::default()
                })
                .await?;
            let listed: Vec<i64> = page.items.iter().map(|article| article.id).collect();
            ensure!(listed == vec![ids[3], ids[2], ids[1], ids[0]]);

            // 部分批重排：制造可区分槽位后，批 [id2(30), id0(10)] 换序
            // 落到新区间 [8,9]——id1(20)/id3(40) 的值与相对位置严格不变。
            logged_query("UPDATE articles SET sort_order = id * 10")
                .execute(&test_pool)
                .await?;
            repository.reorder_articles(vec![ids[2], ids[0]]).await?;
            let after = repository
                .list_articles(ArticleListQuery {
                    page: 1,
                    page_size: 10,
                    sort: ArticleSort::SortOrder,
                    order: SortOrder::Asc,
                    ..ArticleListQuery::default()
                })
                .await?;
            let orders: Vec<(i64, i32)> = after
                .items
                .iter()
                .map(|article| (article.id, article.sort_order))
                .collect();
            ensure!(
                orders == vec![(ids[2], 8), (ids[0], 9), (ids[1], 20), (ids[3], 40)],
                "below-base reorder violated: {orders:?}"
            );

            // 混入不存在 id：NotFound，且不产生部分写入。
            ensure!(matches!(
                repository.reorder_articles(vec![ids[1], i64::MAX]).await,
                Err(ContentError::NotFound)
            ));
            let unchanged = repository
                .list_articles(ArticleListQuery {
                    page: 1,
                    page_size: 10,
                    sort: ArticleSort::SortOrder,
                    order: SortOrder::Asc,
                    ..ArticleListQuery::default()
                })
                .await?;
            ensure!(
                unchanged
                    .items
                    .iter()
                    .map(|article| article.id)
                    .collect::<Vec<_>>()
                    == orders.iter().map(|(id, _)| *id).collect::<Vec<_>>()
            );
            Ok(())
        }
        .await;

        test_pool.close().await;
        let cleanup_result = logged_query(&format!("DROP SCHEMA \"{test_schema}\" CASCADE"))
            .execute(&admin_pool)
            .await
            .context("failed to remove isolated content test schema");
        admin_pool.close().await;

        scenario_result?;
        cleanup_result?;
        Ok(())
    }

    /// 「排序」模式下的列表顺序（置顶优先 + sort_order 升序 + id 倒序兜底）。
    async fn list_sort_order_ids(
        repository: &PostgresContentRepository,
    ) -> anyhow::Result<Vec<i64>> {
        let page = repository
            .list_articles(ArticleListQuery {
                page: 1,
                page_size: 10,
                sort: ArticleSort::SortOrder,
                order: SortOrder::Asc,
                ..ArticleListQuery::default()
            })
            .await?;
        Ok(page.items.iter().map(|article| article.id).collect())
    }

    /// 全表 `(id, sort_order)` 快照，用于断言未涉及行的值未被改写（局部性）。
    async fn sort_order_snapshot(pool: &PgPool) -> anyhow::Result<Vec<(i64, i32)>> {
        Ok(
            logged_query_as::<(i64, i32)>("SELECT id, sort_order FROM articles ORDER BY id")
                .fetch_all(pool)
                .await?,
        )
    }

    fn sort_order_of(snapshot: &[(i64, i32)], id: i64) -> i32 {
        snapshot
            .iter()
            .find(|(row_id, _)| *row_id == id)
            .map(|(_, order)| *order)
            .unwrap()
    }

    /// move_article 测试的公共搭建：随机 Schema + 迁移 + editor + 4 篇 sort_order 全 0 的文章。
    /// 返回 (admin_pool, test_pool, test_schema, repository, ids)，调用方负责 teardown_move_scenario。
    async fn setup_move_scenario()
    -> anyhow::Result<(PgPool, PgPool, String, PostgresContentRepository, Vec<i64>)> {
        let _ = dotenvy::dotenv();
        let base_config = crate::PostgresConfig::from_env()?;
        let admin_pool = crate::connect_postgres(&base_config).await?;
        let test_schema = format!("aries_test_{}", Uuid::now_v7().simple());
        logged_query(&format!("CREATE SCHEMA \"{test_schema}\""))
            .execute(&admin_pool)
            .await
            .context("failed to create isolated content test schema")?;
        let test_config = crate::PostgresConfig {
            options: base_config.options.clone(),
            schema: format!("{test_schema},{}", base_config.schema()),
            slow_query_ms: 0,
        };
        let test_pool = crate::connect_postgres(&test_config).await?;
        crate::run_migrations(&test_pool).await?;
        let user_id = logged_query_scalar::<i64>(
            "INSERT INTO users \
             (username, email, password_hash, display_name, role, status) \
             VALUES ('editor', 'editor@example.com', 'hash', 'Editor', 'editor', 'active') \
             RETURNING id",
        )
        .fetch_one(&test_pool)
        .await?;
        let repository = PostgresContentRepository::new(test_pool.clone());
        let rendered = "<p>x</p>".to_owned();
        let mut ids = Vec::new();
        for index in 0..4 {
            let article = repository
                .create_article(NewArticle {
                    author_id: user_id,
                    category_id: None,
                    slug: format!("move-{index}"),
                    title: format!("Move {index}"),
                    summary: String::new(),
                    ai_brief: None,
                    cover_url: None,
                    markdown_source: "x".to_owned(),
                    rendered_html: rendered.clone(),
                    seo_keywords: Vec::new(),
                    seo_title: None,
                    seo_description: None,
                    canonical_url: None,
                    noindex: false,
                    access_password_hash: None,
                    allow_comments: true,
                    is_pinned: false,
                    tag_ids: Vec::new(),
                })
                .await?;
            ids.push(article.id);
        }
        Ok((admin_pool, test_pool, test_schema, repository, ids))
    }

    async fn teardown_move_scenario(
        admin_pool: PgPool,
        test_pool: PgPool,
        test_schema: &str,
    ) -> anyhow::Result<()> {
        test_pool.close().await;
        let cleanup_result = logged_query(&format!("DROP SCHEMA \"{test_schema}\" CASCADE"))
            .execute(&admin_pool)
            .await
            .context("failed to remove isolated content test schema");
        admin_pool.close().await;
        cleanup_result?;
        Ok(())
    }

    #[tokio::test]
    async fn postgresql_repository_move_article_swaps_neighbors() -> anyhow::Result<()> {
        if std::env::var("ARIES_RUN_DATABASE_TESTS").as_deref() != Ok("1") {
            return Ok(());
        }
        let (admin_pool, test_pool, test_schema, repository, ids) = setup_move_scenario().await?;
        let scenario_result = async {
            // 初始 sort_order 全为默认 0（并列组）：可见顺序退化为 id DESC。
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[3], ids[2], ids[1], ids[0]]
            );

            // 并列组连续同向逐位上移：底部文章每次恰好越过一位邻居。
            ensure!(repository.move_article(ids[0], MoveDirection::Up).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[3], ids[2], ids[0], ids[1]]
            );
            ensure!(repository.move_article(ids[0], MoveDirection::Up).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[3], ids[0], ids[2], ids[1]]
            );
            ensure!(repository.move_article(ids[0], MoveDirection::Up).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[3], ids[2], ids[1]]
            );
            // 已在分组最前，上移为 no-op。
            ensure!(!repository.move_article(ids[0], MoveDirection::Up).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[3], ids[2], ids[1]]
            );

            // 反向（并列组连续下移）：重置为全 0 后顶部文章逐位下沉到底部。
            logged_query("UPDATE articles SET sort_order = 0")
                .execute(&test_pool)
                .await?;
            ensure!(repository.move_article(ids[3], MoveDirection::Down).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[3], ids[1], ids[0]]
            );
            ensure!(repository.move_article(ids[3], MoveDirection::Down).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[1], ids[3], ids[0]]
            );
            ensure!(repository.move_article(ids[3], MoveDirection::Down).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[1], ids[0], ids[3]]
            );
            // 已在分组最后，下移为 no-op。
            ensure!(!repository.move_article(ids[3], MoveDirection::Down).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[1], ids[0], ids[3]]
            );

            // distinct 值交换：制造可区分槽位 id*10，上移只交换 X、Y 两行的值。
            logged_query("UPDATE articles SET sort_order = id * 10")
                .execute(&test_pool)
                .await?;
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[2], ids[3]]
            );
            let before = sort_order_snapshot(&test_pool).await?;
            ensure!(repository.move_article(ids[2], MoveDirection::Up).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[2], ids[1], ids[3]]
            );
            let after = sort_order_snapshot(&test_pool).await?;
            // X、Y 交换值；未涉及行的 sort_order 严格不变（局部性）。
            ensure!(sort_order_of(&after, ids[2]) == sort_order_of(&before, ids[1]));
            ensure!(sort_order_of(&after, ids[1]) == sort_order_of(&before, ids[2]));
            ensure!(sort_order_of(&after, ids[0]) == sort_order_of(&before, ids[0]));
            ensure!(sort_order_of(&after, ids[3]) == sort_order_of(&before, ids[3]));

            // 混合值层下的并列组平移也只写并列组内的行：ids[1]/ids[2] 并列于 50，
            // 两侧 10/90 值层的行不被触碰。
            logged_query(
                "UPDATE articles SET sort_order = CASE id \
                 WHEN $1 THEN 10 WHEN $2 THEN 50 WHEN $3 THEN 50 WHEN $4 THEN 90 END",
            )
            .bind(ids[0])
            .bind(ids[1])
            .bind(ids[2])
            .bind(ids[3])
            .execute(&test_pool)
            .await?;
            // 50 并列组内 id DESC：ids[2] 在 ids[1] 前。
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[2], ids[1], ids[3]]
            );
            ensure!(repository.move_article(ids[1], MoveDirection::Up).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[2], ids[3]]
            );
            let after = sort_order_snapshot(&test_pool).await?;
            ensure!(sort_order_of(&after, ids[0]) == 10);
            ensure!(sort_order_of(&after, ids[1]) == 50);
            ensure!(sort_order_of(&after, ids[2]) == 51);
            ensure!(sort_order_of(&after, ids[3]) == 90);

            // 不存在的 id → NotFound。
            ensure!(matches!(
                repository.move_article(i64::MAX, MoveDirection::Up).await,
                Err(ContentError::NotFound)
            ));

            // 置顶组边界：把 ids[2] 置顶并给一个大于其他文章的 sort_order（1000 vs 0），
            // 回归断言「排序」模式 list_articles 恒置顶优先。
            logged_query("UPDATE articles SET is_pinned = TRUE, sort_order = 1000 WHERE id = $1")
                .bind(ids[2])
                .execute(&test_pool)
                .await?;
            logged_query("UPDATE articles SET sort_order = 0 WHERE is_pinned = FALSE")
                .execute(&test_pool)
                .await?;
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[3], ids[1], ids[0]]
            );
            // 非置顶第一篇上移跨分组 → no-op 且顺序不变；置顶文章组内下移 → no-op。
            ensure!(!repository.move_article(ids[3], MoveDirection::Up).await?);
            ensure!(!repository.move_article(ids[2], MoveDirection::Down).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[3], ids[1], ids[0]]
            );
            Ok(())
        }
        .await;

        let cleanup_result = teardown_move_scenario(admin_pool, test_pool, &test_schema).await;
        scenario_result?;
        cleanup_result?;
        Ok(())
    }

    #[tokio::test]
    async fn postgresql_repository_move_article_top_bottom() -> anyhow::Result<()> {
        if std::env::var("ARIES_RUN_DATABASE_TESTS").as_deref() != Ok("1") {
            return Ok(());
        }
        let (admin_pool, test_pool, test_schema, repository, ids) = setup_move_scenario().await?;
        let scenario_result = async {
            // 非置顶组 distinct 值：id*10，可见顺序即 id 升序。
            logged_query("UPDATE articles SET sort_order = id * 10")
                .execute(&test_pool)
                .await?;
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[2], ids[3]]
            );

            // Top：ids[2] 落到分组 MIN-1，单条 UPDATE 不写其他行。
            let before = sort_order_snapshot(&test_pool).await?;
            ensure!(repository.move_article(ids[2], MoveDirection::Top).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[2], ids[0], ids[1], ids[3]]
            );
            let after = sort_order_snapshot(&test_pool).await?;
            ensure!(sort_order_of(&after, ids[2]) == sort_order_of(&before, ids[0]) - 1);
            ensure!(sort_order_of(&after, ids[0]) == sort_order_of(&before, ids[0]));
            ensure!(sort_order_of(&after, ids[1]) == sort_order_of(&before, ids[1]));
            ensure!(sort_order_of(&after, ids[3]) == sort_order_of(&before, ids[3]));
            // 已在分组最前 → no-op。
            ensure!(!repository.move_article(ids[2], MoveDirection::Top).await?);

            // Bottom：ids[2] 落到分组 MAX+1；已在最后再 Bottom 为 no-op。
            let before = sort_order_snapshot(&test_pool).await?;
            ensure!(
                repository
                    .move_article(ids[2], MoveDirection::Bottom)
                    .await?
            );
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[3], ids[2]]
            );
            let after = sort_order_snapshot(&test_pool).await?;
            ensure!(sort_order_of(&after, ids[2]) == sort_order_of(&before, ids[3]) + 1);
            ensure!(sort_order_of(&after, ids[0]) == sort_order_of(&before, ids[0]));
            ensure!(sort_order_of(&after, ids[1]) == sort_order_of(&before, ids[1]));
            ensure!(sort_order_of(&after, ids[3]) == sort_order_of(&before, ids[3]));
            ensure!(
                !repository
                    .move_article(ids[2], MoveDirection::Bottom)
                    .await?
            );

            // 置顶 ids[0]/ids[1]（保留各自的 id*10 值，组内 ids[0] 在前）。
            logged_query("UPDATE articles SET is_pinned = TRUE WHERE id IN ($1, $2)")
                .bind(ids[0])
                .bind(ids[1])
                .execute(&test_pool)
                .await?;
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[3], ids[2]]
            );

            // 非置顶组 Top = 紧接置顶组之后，不是全站最前。
            ensure!(repository.move_article(ids[2], MoveDirection::Top).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[2], ids[3]]
            );
            // 已在非置顶组最前 → no-op（尽管它前面还有置顶组文章）。
            ensure!(!repository.move_article(ids[2], MoveDirection::Top).await?);

            // 置顶组 Top = 全站最前；已在最前 → no-op。
            ensure!(repository.move_article(ids[1], MoveDirection::Top).await?);
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[1], ids[0], ids[2], ids[3]]
            );
            ensure!(!repository.move_article(ids[1], MoveDirection::Top).await?);

            // 置顶组 Bottom = 置顶组最后（全站第 2），不会落入非置顶组。
            ensure!(
                repository
                    .move_article(ids[1], MoveDirection::Bottom)
                    .await?
            );
            ensure!(
                list_sort_order_ids(&repository).await? == vec![ids[0], ids[1], ids[2], ids[3]]
            );
            ensure!(
                !repository
                    .move_article(ids[1], MoveDirection::Bottom)
                    .await?
            );

            // 单成员分组的 Top/Bottom 均为 no-op：取消 ids[0] 置顶后置顶组只剩 ids[1]。
            logged_query("UPDATE articles SET is_pinned = FALSE WHERE id = $1")
                .bind(ids[0])
                .execute(&test_pool)
                .await?;
            ensure!(!repository.move_article(ids[1], MoveDirection::Top).await?);
            ensure!(
                !repository
                    .move_article(ids[1], MoveDirection::Bottom)
                    .await?
            );
            Ok(())
        }
        .await;

        let cleanup_result = teardown_move_scenario(admin_pool, test_pool, &test_schema).await;
        scenario_result?;
        cleanup_result?;
        Ok(())
    }

    async fn run_repository_scenario(pool: &PgPool) -> anyhow::Result<()> {
        let user_id = logged_query_scalar::<i64>(
            "INSERT INTO users \
             (username, email, password_hash, display_name, role, status) \
             VALUES ('editor', 'editor@example.com', 'hash', 'Editor', 'editor', 'active') \
             RETURNING id",
        )
        .fetch_one(pool)
        .await?;
        let repository = PostgresContentRepository::new(pool.clone());
        let category = repository
            .create_category(NewCategory {
                parent_id: None,
                kind: CategoryKind::Article,
                name: "Backend".to_owned(),
                slug: "Backend".to_owned(),
                description: String::new(),
            })
            .await?;
        let tag = repository
            .create_tag(NewTag {
                name: "Rust".to_owned(),
                slug: "Rust".to_owned(),
            })
            .await?;
        let tag_id = tag.id;
        ensure!(repository.list_categories(CategoryKind::Article).await? == vec![category.clone()]);
        ensure!(repository.list_tags().await? == vec![tag]);
        ensure!(matches!(
            repository
                .create_tag(NewTag {
                    name: "Rust".to_owned(),
                    slug: "rust-duplicate".to_owned(),
                })
                .await,
            Err(ContentError::Conflict)
        ));

        let rendered_html = ComrakMarkdownRenderer.render("# First post")?;
        let article = repository
            .create_article(NewArticle {
                author_id: user_id,
                category_id: Some(category.id),
                slug: " First_Post ".to_owned(),
                title: "First post".to_owned(),
                summary: "Repository integration test".to_owned(),
                ai_brief: None,
                cover_url: None,
                markdown_source: "# First post".to_owned(),
                rendered_html,
                seo_keywords: vec!["rust".to_owned()],
                seo_title: None,
                seo_description: None,
                canonical_url: None,
                noindex: false,
                access_password_hash: None,
                allow_comments: true,
                is_pinned: false,
                tag_ids: vec![tag_id, tag_id],
            })
            .await?;
        ensure!(article.slug == "first-post");
        ensure!(article.version == 1);
        ensure!(article.category_id == Some(category.id));
        ensure!(article.tag_ids == vec![tag_id]);
        // Draft 对 Public 站不可见，按 slug 查询必须返回 None。
        ensure!(
            repository
                .find_published_article_by_slug("first-post")
                .await?
                .is_none()
        );

        let page = repository
            .list_articles(ArticleListQuery {
                page: 1,
                page_size: 20,
                keyword: Some("First".to_owned()),
                status: Some(ArticleStatus::Draft),
                category_id: None,
                tag_id: Some(tag_id),
                sort: ArticleSort::default(),
                order: SortOrder::default(),
            })
            .await?;
        ensure!(page.total == 1 && page.items.len() == 1);

        let updated = repository
            .update_article(
                article.id,
                ArticleUpdate {
                    category_id: Some(category.id),
                    slug: article.slug.clone(),
                    title: "First post, revised".to_owned(),
                    summary: article.summary.clone(),
                    ai_brief: Some("AI 导读草稿".to_owned()),
                    cover_url: None,
                    markdown_source: "# First post\n\nRevised.".to_owned(),
                    rendered_html: ComrakMarkdownRenderer.render("# First post\n\nRevised.")?,
                    seo_keywords: article.seo_keywords.clone(),
                    seo_title: article.seo_title.clone(),
                    seo_description: article.seo_description.clone(),
                    canonical_url: article.canonical_url.clone(),
                    noindex: article.noindex,
                    access_password_hash: None,
                    allow_comments: true,
                    is_pinned: false,
                    tag_ids: vec![tag_id],
                    expected_version: article.version,
                    operator_id: user_id,
                },
            )
            .await?;
        ensure!(updated.version == 2);
        ensure!(updated.tag_ids == vec![tag_id]);
        // ai_brief 与 summary 同语义：全量赋值，随 ARTICLE_COLUMNS 读回。
        ensure!(updated.ai_brief.as_deref() == Some("AI 导读草稿"));

        let published = repository
            .transition_article(
                article.id,
                updated.version,
                ArticleStatus::Published,
                user_id,
            )
            .await?;
        ensure!(published.status == ArticleStatus::Published);
        ensure!(published.published_at.is_some());
        ensure!(published.version == 3);
        let found_by_slug = repository
            .find_published_article_by_slug("first-post")
            .await?
            .context("published article must be visible by slug")?;
        ensure!(found_by_slug.id == article.id);
        ensure!(found_by_slug.tag_ids == vec![tag_id]);
        // slug 列为 citext，大小写不敏感命中同一条记录。
        ensure!(
            repository
                .find_published_article_by_slug("FIRST-POST")
                .await?
                .is_some()
        );
        ensure!(matches!(
            repository
                .update_article(
                    article.id,
                    ArticleUpdate {
                        category_id: None,
                        slug: published.slug.clone(),
                        title: published.title.clone(),
                        summary: published.summary.clone(),
                        ai_brief: None,
                        cover_url: None,
                        markdown_source: String::new(),
                        rendered_html: String::new(),
                        seo_keywords: published.seo_keywords.clone(),
                        seo_title: published.seo_title.clone(),
                        seo_description: published.seo_description.clone(),
                        canonical_url: published.canonical_url.clone(),
                        noindex: published.noindex,
                        access_password_hash: None,
                        allow_comments: true,
                        is_pinned: false,
                        tag_ids: vec![tag_id],
                        expected_version: published.version,
                        operator_id: user_id,
                    },
                )
                .await,
            Err(ContentError::PublishValidation)
        ));
        ensure!(matches!(
            repository
                .transition_article(article.id, 2, ArticleStatus::Recycled, user_id)
                .await,
            Err(ContentError::Conflict)
        ));

        let revision_count = logged_query_scalar::<i64>(
            "SELECT count(*) FROM article_revisions WHERE article_id = $1",
        )
        .bind(article.id)
        .fetch_one(pool)
        .await?;
        ensure!(revision_count == 2);

        // Revision 列表按 revision_no DESC，恢复后内容、标签与元数据与快照一致并产生新 Revision。
        let revisions = repository.list_revisions(article.id).await?;
        ensure!(revisions.len() == 2);
        ensure!(revisions[0].revision_no == 2 && revisions[1].revision_no == 1);
        let oldest = repository
            .find_revision(article.id, 1)
            .await?
            .context("missing oldest revision")?;
        ensure!(oldest.markdown_source == "# First post");
        ensure!(oldest.metadata.title == "First post");
        ensure!(oldest.metadata.tag_ids == vec![tag_id]);

        let restored = repository
            .restore_revision(
                article.id,
                RevisionRestore {
                    revision_no: 1,
                    rendered_html: ComrakMarkdownRenderer.render(&oldest.markdown_source)?,
                    expected_version: published.version,
                    operator_id: user_id,
                },
            )
            .await?;
        ensure!(restored.title == "First post");
        ensure!(restored.markdown_source == "# First post");
        ensure!(restored.tag_ids == vec![tag_id]);
        ensure!(restored.status == ArticleStatus::Published);
        ensure!(restored.version == published.version + 1);
        ensure!(repository.list_revisions(article.id).await?.len() == 3);
        ensure!(matches!(
            repository
                .restore_revision(
                    article.id,
                    RevisionRestore {
                        revision_no: 1,
                        rendered_html: String::new(),
                        expected_version: 1,
                        operator_id: user_id,
                    },
                )
                .await,
            Err(ContentError::Conflict)
        ));
        ensure!(matches!(
            repository
                .restore_revision(
                    article.id,
                    RevisionRestore {
                        revision_no: 99,
                        rendered_html: String::new(),
                        expected_version: restored.version,
                        operator_id: user_id,
                    },
                )
                .await,
            Err(ContentError::RevisionNotFound)
        ));

        // 访问密码三层语义：Some(Some) 设置、None 保持不变、Some(None) 清除。
        let mut current = restored;
        for (password, expected) in [
            (Some(Some("argon2-hash".to_owned())), true),
            (None, true),
            (Some(None), false),
        ] {
            current = repository
                .update_article(
                    article.id,
                    ArticleUpdate {
                        category_id: current.category_id,
                        slug: current.slug.clone(),
                        title: current.title.clone(),
                        summary: current.summary.clone(),
                        ai_brief: None,
                        cover_url: None,
                        markdown_source: current.markdown_source.clone(),
                        rendered_html: ComrakMarkdownRenderer.render(&current.markdown_source)?,
                        seo_keywords: current.seo_keywords.clone(),
                        seo_title: current.seo_title.clone(),
                        seo_description: current.seo_description.clone(),
                        canonical_url: current.canonical_url.clone(),
                        noindex: current.noindex,
                        access_password_hash: password,
                        allow_comments: true,
                        is_pinned: false,
                        tag_ids: vec![tag_id],
                        expected_version: current.version,
                        operator_id: user_id,
                    },
                )
                .await?;
            ensure!(current.password_protected == expected);
        }

        // Taxonomy 写操作与引用保护。
        let renamed_category = repository
            .update_category(
                category.id,
                CategoryKind::Article,
                CategoryUpdate {
                    name: "Backend Core".to_owned(),
                    slug: "Backend Core".to_owned(),
                },
            )
            .await?;
        ensure!(renamed_category.slug == "backend-core");
        let renamed_tag = repository
            .update_tag(
                tag_id,
                TagUpdate {
                    name: "Rust Lang".to_owned(),
                    slug: "rust-lang".to_owned(),
                },
            )
            .await?;
        ensure!(renamed_tag.name == "Rust Lang");
        ensure!(matches!(
            repository
                .delete_category(category.id, CategoryKind::Article)
                .await,
            Err(ContentError::Referenced { count: 1 })
        ));
        ensure!(matches!(
            repository.delete_tag(tag_id).await,
            Err(ContentError::Referenced { count: 1 })
        ));

        let invalid_result = repository
            .create_article(NewArticle {
                author_id: user_id,
                category_id: None,
                slug: "invalid-tag".to_owned(),
                title: "Invalid tag".to_owned(),
                summary: String::new(),
                ai_brief: None,
                cover_url: None,
                markdown_source: String::new(),
                rendered_html: String::new(),
                seo_keywords: Vec::new(),
                seo_title: None,
                seo_description: None,
                canonical_url: None,
                noindex: false,
                access_password_hash: None,
                allow_comments: true,
                is_pinned: false,
                tag_ids: vec![i64::MAX],
            })
            .await;
        ensure!(matches!(invalid_result, Err(ContentError::NotFound)));
        ensure!(
            logged_query_scalar::<i64>("SELECT count(*) FROM articles")
                .fetch_one(pool)
                .await?
                == 1
        );

        // 仅 recycled 状态允许物理删除；删除后 Revision 与关联同步清除。
        ensure!(matches!(
            repository.delete_article(article.id).await,
            Err(ContentError::NotRecycled)
        ));
        let recycled = repository
            .transition_article(
                article.id,
                current.version,
                ArticleStatus::Recycled,
                user_id,
            )
            .await?;
        ensure!(recycled.status == ArticleStatus::Recycled);
        // Recycled 对 Public 站不可见。
        ensure!(
            repository
                .find_published_article_by_slug("first-post")
                .await?
                .is_none()
        );
        repository.delete_article(article.id).await?;
        ensure!(repository.find_article(article.id).await?.is_none());
        ensure!(
            logged_query_scalar::<i64>(
                "SELECT count(*) FROM article_revisions WHERE article_id = $1",
            )
            .bind(article.id)
            .fetch_one(pool)
            .await?
                == 0
        );
        // 引用解除后 Category 与 Tag 可以删除。
        repository
            .delete_category(category.id, CategoryKind::Article)
            .await?;
        repository.delete_tag(tag_id).await?;
        Ok(())
    }

    #[tokio::test]
    async fn revisions_are_pruned_to_max_limit() -> anyhow::Result<()> {
        if std::env::var("ARIES_RUN_DATABASE_TESTS").as_deref() != Ok("1") {
            return Ok(());
        }
        let (admin_pool, test_pool, test_schema, repository, ids) = setup_move_scenario().await?;
        let scenario_result = async {
            let mut article = repository
                .find_article(ids[0])
                .await?
                .context("missing seeded article")?;
            let default_limit = i64::from(DEFAULT_ARTICLE_REVISION_LIMIT);
            let total_updates = default_limit + 3;
            for step in 1..=total_updates {
                article = repository
                    .update_article(
                        article.id,
                        ArticleUpdate {
                            category_id: article.category_id,
                            slug: article.slug.clone(),
                            title: format!("Revision {step}"),
                            summary: String::new(),
                            ai_brief: None,
                            cover_url: None,
                            markdown_source: format!("body {step}"),
                            rendered_html: format!("<p>body {step}</p>"),
                            seo_keywords: Vec::new(),
                            seo_title: None,
                            seo_description: None,
                            canonical_url: None,
                            noindex: false,
                            access_password_hash: None,
                            allow_comments: true,
                            is_pinned: false,
                            tag_ids: Vec::new(),
                            expected_version: article.version,
                            operator_id: article.author_id,
                        },
                    )
                    .await?;
            }

            // 1. 默认上限 50：53 次更新后仅保留最近 50 条（53..=4）。
            let count = logged_query_scalar::<i64>(
                "SELECT count(*) FROM article_revisions WHERE article_id = $1",
            )
            .bind(article.id)
            .fetch_one(&test_pool)
            .await?;
            ensure!(count == default_limit, "got {count}");

            let revisions = repository.list_revisions(article.id).await?;
            ensure!(i64::try_from(revisions.len())? == default_limit);
            ensure!(revisions[0].revision_no == total_updates);
            ensure!(revisions[revisions.len() - 1].revision_no == 4);
            ensure!(repository.find_revision(article.id, 1).await?.is_none());
            ensure!(repository.find_revision(article.id, 4).await?.is_some());
            ensure!(
                repository
                    .find_revision(article.id, total_updates)
                    .await?
                    .is_some()
            );

            // 2. 调低上限为 5：再更新一次即裁剪为最近 5 条（54..=50）。
            logged_query("UPDATE site_settings SET article_revision_limit = 5 WHERE id = 1")
                .execute(&test_pool)
                .await?;
            article = repository
                .update_article(
                    article.id,
                    ArticleUpdate {
                        category_id: article.category_id,
                        slug: article.slug.clone(),
                        title: "Revision custom".to_owned(),
                        summary: String::new(),
                        ai_brief: None,
                        cover_url: None,
                        markdown_source: "body custom".to_owned(),
                        rendered_html: "<p>body custom</p>".to_owned(),
                        seo_keywords: Vec::new(),
                        seo_title: None,
                        seo_description: None,
                        canonical_url: None,
                        noindex: false,
                        access_password_hash: None,
                        allow_comments: true,
                        is_pinned: false,
                        tag_ids: Vec::new(),
                        expected_version: article.version,
                        operator_id: article.author_id,
                    },
                )
                .await?;
            let count = logged_query_scalar::<i64>(
                "SELECT count(*) FROM article_revisions WHERE article_id = $1",
            )
            .bind(article.id)
            .fetch_one(&test_pool)
            .await?;
            ensure!(count == 5, "expected 5 revisions, got {count}");
            let revisions = repository.list_revisions(article.id).await?;
            ensure!(revisions.len() == 5);
            ensure!(revisions[0].revision_no == 54 && revisions[4].revision_no == 50);

            // 3. 设为 0（不限制）：继续更新 3 次全部保留（共 8 条）。
            logged_query("UPDATE site_settings SET article_revision_limit = 0 WHERE id = 1")
                .execute(&test_pool)
                .await?;
            for step in 1..=3 {
                article = repository
                    .update_article(
                        article.id,
                        ArticleUpdate {
                            category_id: article.category_id,
                            slug: article.slug.clone(),
                            title: format!("Revision unlimited {step}"),
                            summary: String::new(),
                            ai_brief: None,
                            cover_url: None,
                            markdown_source: format!("body unlimited {step}"),
                            rendered_html: format!("<p>body unlimited {step}</p>"),
                            seo_keywords: Vec::new(),
                            seo_title: None,
                            seo_description: None,
                            canonical_url: None,
                            noindex: false,
                            access_password_hash: None,
                            allow_comments: true,
                            is_pinned: false,
                            tag_ids: Vec::new(),
                            expected_version: article.version,
                            operator_id: article.author_id,
                        },
                    )
                    .await?;
            }
            let count = logged_query_scalar::<i64>(
                "SELECT count(*) FROM article_revisions WHERE article_id = $1",
            )
            .bind(article.id)
            .fetch_one(&test_pool)
            .await?;
            ensure!(
                count == 8,
                "expected 8 revisions when unlimited, got {count}"
            );
            ensure!(repository.list_revisions(article.id).await?.len() == 8);
            Ok(())
        }
        .await;

        let cleanup_result = teardown_move_scenario(admin_pool, test_pool, &test_schema).await;
        scenario_result?;
        cleanup_result?;
        Ok(())
    }
}
