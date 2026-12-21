//! 隐私友好分析域：按日阅读量、来源域名与搜索热词/零结果词聚合（不存原始 IP/UA）。
use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct DailyViewPoint {
    pub day: String,
    pub views: i64,
}

#[derive(Debug, Clone)]
pub struct TopArticleStat {
    pub article_id: i64,
    pub slug: String,
    pub title: String,
    pub views: i64,
}

#[derive(Debug, Clone)]
pub struct ReferrerStat {
    pub host: String,
    pub hits: i64,
}

#[derive(Debug, Clone)]
pub struct SearchTermStat {
    pub query: String,
    pub count: i64,
    pub avg_results: f64,
}

#[derive(Debug, Clone)]
pub struct AnalyticsOverview {
    pub days: u32,
    pub total_views: i64,
    pub daily_views: Vec<DailyViewPoint>,
    pub top_articles: Vec<TopArticleStat>,
    pub top_referrers: Vec<ReferrerStat>,
    pub top_searches: Vec<SearchTermStat>,
    pub zero_result_searches: Vec<SearchTermStat>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AnalyticsError {
    #[error("analytics store unavailable")]
    StoreUnavailable,
}

#[async_trait]
pub trait AnalyticsRepository: Send + Sync {
    async fn record_article_view(
        &self,
        article_id: i64,
        referer_host: Option<&str>,
    ) -> Result<(), AnalyticsError>;
    async fn record_search_query(
        &self,
        query: &str,
        result_count: i32,
    ) -> Result<(), AnalyticsError>;
    async fn overview(&self, days: u32) -> Result<AnalyticsOverview, AnalyticsError>;
    async fn purge_old_search_logs(&self, retention_days: i32) -> Result<u64, AnalyticsError>;
}
