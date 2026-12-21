//! 轻量 RSS 2.0 / Atom 1.0 解析器（零额外第三方依赖，仅提取朋友圈所需的标题、链接、纯文本摘要与发布时间）。
use aries_core::links::NewLinkFeedItem;
use time::{
    OffsetDateTime,
    format_description::well_known::{Rfc2822, Rfc3339},
};

/// 解析 RSS `<item>` 或 Atom `<entry>`，过滤非 http/https 链接并剥离 HTML 标签为纯文本摘要。
pub fn parse_feed(xml: &str, max_items: usize) -> Vec<NewLinkFeedItem> {
    let mut items = Vec::new();
    for block in extract_blocks(xml, "item")
        .into_iter()
        .chain(extract_blocks(xml, "entry"))
    {
        if items.len() >= max_items {
            break;
        }
        let title = extract_tag(block, "title")
            .map(|s| strip_and_truncate(&s, 300))
            .unwrap_or_default();
        let url = extract_tag(block, "link")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| extract_atom_link_href(block))
            .map(|s| unescape_xml(s.trim()))
            .unwrap_or_default();
        if title.is_empty()
            || !(url.starts_with("http://") || url.starts_with("https://"))
            || url.len() > 2048
        {
            continue;
        }
        let guid = extract_tag(block, "guid")
            .or_else(|| extract_tag(block, "id"))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| url.clone());
        let summary_raw = extract_tag(block, "description")
            .or_else(|| extract_tag(block, "summary"))
            .or_else(|| extract_tag(block, "content"))
            .unwrap_or_default();
        let summary = strip_and_truncate(&summary_raw, 400);
        let published_raw = extract_tag(block, "pubDate")
            .or_else(|| extract_tag(block, "published"))
            .or_else(|| extract_tag(block, "updated"));
        let published_at = published_raw
            .as_deref()
            .and_then(parse_date)
            .unwrap_or_else(OffsetDateTime::now_utc);
        items.push(NewLinkFeedItem {
            guid,
            title,
            url,
            summary,
            published_at,
        });
    }
    items
}

fn extract_blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut blocks = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after_open = &rest[start + open.len()..];
        let Some(first) = after_open.chars().next() else {
            break;
        };
        if !matches!(first, '>' | ' ' | '\t' | '\r' | '\n') {
            rest = after_open;
            continue;
        }
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let inner_start = &after_open[gt + 1..];
        let Some(end) = inner_start.find(&close) else {
            break;
        };
        blocks.push(&inner_start[..end]);
        rest = &inner_start[end + close.len()..];
    }
    blocks
}

fn extract_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = block;
    while let Some(start) = rest.find(&open) {
        let after_open = &rest[start + open.len()..];
        let first = after_open.chars().next()?;
        if !matches!(first, '>' | ' ' | '\t' | '\r' | '\n') {
            rest = after_open;
            continue;
        }
        let gt = after_open.find('>')?;
        if after_open[..gt].ends_with('/') {
            rest = &after_open[gt + 1..];
            continue;
        }
        let inner = &after_open[gt + 1..];
        let end = inner.find(&close)?;
        let raw = inner[..end].trim();
        let cleaned = raw
            .strip_prefix("<![CDATA[")
            .and_then(|s| s.strip_suffix("]]>"))
            .unwrap_or(raw);
        return Some(cleaned.to_owned());
    }
    None
}

fn extract_atom_link_href(block: &str) -> Option<String> {
    let marker = "<link";
    let mut rest = block;
    while let Some(start) = rest.find(marker) {
        let after = &rest[start + marker.len()..];
        let gt = after.find('>')?;
        let attrs = &after[..gt];
        if let Some(pos) = attrs.find("href=") {
            let val = &attrs[pos + 5..];
            let quote = val.chars().next()?;
            if quote == '"' || quote == '\'' {
                let inner = &val[1..];
                if let Some(end) = inner.find(quote) {
                    return Some(inner[..end].to_owned());
                }
            }
        }
        rest = &after[gt + 1..];
    }
    None
}

fn parse_date(raw: &str) -> Option<OffsetDateTime> {
    let trimmed = raw.trim();
    OffsetDateTime::parse(trimmed, &Rfc3339)
        .or_else(|_| OffsetDateTime::parse(trimmed, &Rfc2822))
        .ok()
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
}

fn strip_and_truncate(raw: &str, max_chars: usize) -> String {
    let unescaped = unescape_xml(raw);
    let mut plain = String::with_capacity(unescaped.len());
    let mut in_tag = false;
    for ch in unescaped.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => plain.push(ch),
            _ => {}
        }
    }
    let collapsed = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let truncated: String = collapsed
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        format!("{truncated}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_and_atom_safely() {
        let rss = r#"<rss><channel>
            <item>
                <title><![CDATA[Hello & <b>World</b>]]></title>
                <link>https://friend.example.com/post-1</link>
                <description><![CDATA[<p>Summary text</p>]]></description>
                <pubDate>Sun, 20 Dec 2026 12:00:00 +0000</pubDate>
            </item>
            <item>
                <title>Bad link</title>
                <link>javascript:alert(1)</link>
            </item>
        </channel></rss>"#;
        let items = parse_feed(rss, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Hello & World");
        assert_eq!(items[0].summary, "Summary text");

        let atom = r#"<feed>
            <entry>
                <title>Atom Post</title>
                <link rel="alternate" href="https://atom.example.com/p" />
                <summary>Atom summary</summary>
                <updated>2026-12-20T12:00:00Z</updated>
            </entry>
        </feed>"#;
        let items = parse_feed(atom, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://atom.example.com/p");
    }
}
