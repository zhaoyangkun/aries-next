//! 文章发布预检的纯领域规则，供未保存快照和发布状态命令共用。
use serde::{Deserialize, Serialize};

/// 预检问题严重级别；Blocker 阻断发布，Warning 仅提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreflightSeverity {
    Blocker,
    Warning,
}

/// 一条预检结果，`field` 对应编辑器字段或 `content`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightIssue {
    pub code: String,
    pub severity: PreflightSeverity,
    pub field: String,
    pub message: String,
}

/// 执行预检所需的文章快照；不包含密码或内部存储信息。
#[derive(Debug, Clone)]
pub struct ArticlePreflight {
    pub title: String,
    pub slug: String,
    pub summary: String,
    pub markdown_source: String,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub canonical_url: Option<String>,
    pub category_id: Option<i64>,
    pub tag_ids: Vec<i64>,
    pub cover_url: Option<String>,
    pub slug_available: bool,
}

/// 校验当前文章快照，返回顺序稳定的 Blocker 与 Warning。
pub fn evaluate_article(article: &ArticlePreflight) -> Vec<PreflightIssue> {
    let mut issues = Vec::new();
    if article.title.trim().is_empty() {
        push(
            &mut issues,
            "TITLE_REQUIRED",
            PreflightSeverity::Blocker,
            "title",
            "请输入文章标题",
        );
    } else if article.title.chars().count() > 200 {
        push(
            &mut issues,
            "TITLE_TOO_LONG",
            PreflightSeverity::Blocker,
            "title",
            "标题不能超过 200 个字符",
        );
    }
    if article.slug.trim().is_empty() {
        push(
            &mut issues,
            "SLUG_REQUIRED",
            PreflightSeverity::Blocker,
            "slug",
            "请输入 URL 别名",
        );
    } else if crate::content::normalize_slug(&article.slug).is_err() {
        push(
            &mut issues,
            "SLUG_INVALID",
            PreflightSeverity::Blocker,
            "slug",
            "URL 别名格式无效",
        );
    }
    if !article.slug_available {
        push(
            &mut issues,
            "SLUG_CONFLICT",
            PreflightSeverity::Blocker,
            "slug",
            "URL 别名已被其他文章或历史链接占用",
        );
    }
    if article.markdown_source.trim().is_empty() {
        push(
            &mut issues,
            "CONTENT_REQUIRED",
            PreflightSeverity::Blocker,
            "content",
            "正文不能为空",
        );
    }
    if article.summary.chars().count() > 500 {
        push(
            &mut issues,
            "SUMMARY_TOO_LONG",
            PreflightSeverity::Blocker,
            "summary",
            "摘要不能超过 500 个字符",
        );
    }
    if let Some(url) = article
        .canonical_url
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        && !is_absolute_http_url(url)
    {
        push(
            &mut issues,
            "CANONICAL_INVALID",
            PreflightSeverity::Blocker,
            "canonical_url",
            "Canonical URL 必须是有效的 HTTP(S) 绝对地址",
        );
    }
    if article.summary.trim().is_empty() {
        push(
            &mut issues,
            "SUMMARY_MISSING",
            PreflightSeverity::Warning,
            "summary",
            "建议填写摘要，用于列表和搜索结果",
        );
    }
    if article.category_id.is_none() {
        push(
            &mut issues,
            "CATEGORY_MISSING",
            PreflightSeverity::Warning,
            "category_id",
            "建议为文章选择分类",
        );
    }
    if article.tag_ids.is_empty() {
        push(
            &mut issues,
            "TAGS_MISSING",
            PreflightSeverity::Warning,
            "tag_ids",
            "建议添加标签以完善内容关联",
        );
    }
    if article.cover_url.as_deref().is_none_or(str::is_empty) {
        push(
            &mut issues,
            "COVER_MISSING",
            PreflightSeverity::Warning,
            "cover_url",
            "建议设置封面图",
        );
    }
    let seo_title = article
        .seo_title
        .as_deref()
        .unwrap_or(&article.title)
        .trim();
    if seo_title.chars().count() > 60 {
        push(
            &mut issues,
            "SEO_TITLE_LONG",
            PreflightSeverity::Warning,
            "seo_title",
            "SEO 标题超过 60 个字符，搜索结果可能截断",
        );
    }
    let description = article
        .seo_description
        .as_deref()
        .unwrap_or(&article.summary)
        .trim();
    if description.is_empty() {
        push(
            &mut issues,
            "SEO_DESCRIPTION_MISSING",
            PreflightSeverity::Warning,
            "seo_description",
            "建议填写 SEO 描述",
        );
    } else if description.chars().count() > 160 {
        push(
            &mut issues,
            "SEO_DESCRIPTION_LONG",
            PreflightSeverity::Warning,
            "seo_description",
            "SEO 描述超过 160 个字符，搜索结果可能截断",
        );
    }
    if markdown_images_missing_alt(&article.markdown_source) {
        push(
            &mut issues,
            "IMAGE_ALT_MISSING",
            PreflightSeverity::Warning,
            "content",
            "部分图片缺少 Alt 文本",
        );
    }
    issues
}

fn push(
    issues: &mut Vec<PreflightIssue>,
    code: &str,
    severity: PreflightSeverity,
    field: &str,
    message: &str,
) {
    issues.push(PreflightIssue {
        code: code.to_owned(),
        severity,
        field: field.to_owned(),
        message: message.to_owned(),
    });
}

fn is_absolute_http_url(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty() && !host.chars().any(char::is_whitespace) && value.chars().count() <= 2048
}

fn markdown_images_missing_alt(markdown: &str) -> bool {
    let mut rest = markdown;
    while let Some(start) = rest.find("![") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("](") else {
            return false;
        };
        if rest[..end].trim().is_empty() {
            return true;
        }
        rest = &rest[end + 2..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_article() -> ArticlePreflight {
        ArticlePreflight {
            title: "标题".to_owned(),
            slug: "valid".to_owned(),
            summary: "摘要".to_owned(),
            markdown_source: "正文".to_owned(),
            seo_title: None,
            seo_description: None,
            canonical_url: None,
            category_id: Some(1),
            tag_ids: vec![1],
            cover_url: Some("/cover.webp".to_owned()),
            slug_available: true,
        }
    }

    #[test]
    fn valid_snapshot_passes() {
        assert!(evaluate_article(&valid_article()).is_empty());
    }

    #[test]
    fn blockers_and_warnings_are_deterministic() {
        let mut article = valid_article();
        article.title = " ".to_owned();
        article.slug_available = false;
        article.summary.clear();
        article.markdown_source = "![ ](image.png)".to_owned();
        let issues = evaluate_article(&article);
        assert_eq!(issues[0].code, "TITLE_REQUIRED");
        assert!(
            issues.iter().any(|issue| issue.code == "SLUG_CONFLICT"
                && issue.severity == PreflightSeverity::Blocker)
        );
        assert!(issues.iter().any(|issue| issue.code == "IMAGE_ALT_MISSING"));
        assert!(
            issues
                .iter()
                .any(|issue| issue.code == "SEO_DESCRIPTION_MISSING")
        );
    }

    #[test]
    fn canonical_requires_absolute_http_url() {
        let mut article = valid_article();
        article.canonical_url = Some("javascript:alert(1)".to_owned());
        assert!(
            evaluate_article(&article)
                .iter()
                .any(|issue| issue.code == "CANONICAL_INVALID")
        );
        article.canonical_url = Some("https://example.com/post".to_owned());
        assert!(
            !evaluate_article(&article)
                .iter()
                .any(|issue| issue.code == "CANONICAL_INVALID")
        );
    }
}
