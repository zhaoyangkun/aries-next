//! 文章 Markdown 导出格式：供公开阅读与管理端下载共用。

use aries_core::content::{Article, Category, Tag};

/// 将文章原文与分类、标签元数据序列化为带 YAML Frontmatter 的 Markdown。
pub(crate) fn build_article_markdown(
    article: &Article,
    category: Option<&Category>,
    tags: &[Tag],
) -> String {
    let published = article
        .published_at
        .and_then(|dt| {
            dt.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default();
    let updated = article
        .updated_at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let mut frontmatter = String::from("---\n");
    frontmatter.push_str(&format!("title: {}\n", yaml_escape(&article.title)));
    frontmatter.push_str(&format!("slug: {}\n", yaml_escape(&article.slug)));
    if !article.summary.trim().is_empty() {
        frontmatter.push_str(&format!("summary: {}\n", yaml_escape(&article.summary)));
    }
    if let Some(category) = category {
        frontmatter.push_str(&format!("category: {}\n", yaml_escape(&category.name)));
    }
    if !tags.is_empty() {
        let formatted_tags: Vec<String> = tags.iter().map(|tag| yaml_escape(&tag.name)).collect();
        frontmatter.push_str(&format!("tags: [{}]\n", formatted_tags.join(", ")));
    }
    if !published.is_empty() {
        frontmatter.push_str(&format!("published_at: {published}\n"));
    }
    if !updated.is_empty() {
        frontmatter.push_str(&format!("updated_at: {updated}\n"));
    }
    frontmatter.push_str("---\n\n");
    format!("{frontmatter}{}\n", article.markdown_source.trim_end())
}

/// 生成 ZIP 条目和 UTF-8 下载头共用的安全 Markdown 文件名。
pub(crate) fn article_markdown_filename(article: &Article) -> String {
    let slug: String = article
        .slug
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "article" } else { slug };
    format!("{slug}-{}.md", article.id)
}

/// 轻量 YAML 双引号转义（保证 Frontmatter 标题/摘要含冒号或引号时仍可合法解析）。
fn yaml_escape(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', "");
    format!("\"{escaped}\"")
}
