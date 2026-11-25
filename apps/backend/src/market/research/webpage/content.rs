use super::{PageError, WebpageMetadata};
use encoding_rs::{Encoding, UTF_8};
use reqwest::header::HeaderValue;
use scraper::{node::Element, Html, Node};
use std::sync::LazyLock;
use url::Url;

pub(super) struct Media {
    html: bool,
    charset: Option<&'static Encoding>,
}

impl Media {
    pub(super) fn from_header(header: Option<&HeaderValue>) -> Result<Self, PageError> {
        let mime = header
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<mime::Mime>().ok())
            .ok_or(PageError::UnsupportedContent)?;
        let html = match mime.essence_str() {
            "text/html" | "application/xhtml+xml" => true,
            "text/plain" => false,
            _ => return Err(PageError::UnsupportedContent),
        };
        let charset = mime
            .get_param("charset")
            .map(|s| {
                Encoding::for_label(s.as_str().as_bytes()).ok_or(PageError::UnsupportedContent)
            })
            .transpose()?;
        Ok(Self { html, charset })
    }
}

fn decoded(bytes: &[u8], media: &Media) -> Result<String, PageError> {
    static META_CHARSET: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new(r#"(?i)<meta\s+[^<>]*?\bcharset\s*=\s*["']?([a-z0-9_-]+)"#)
            .expect("constant HTML charset pattern")
    });
    let (encoding, offset) = Encoding::for_bom(bytes).unwrap_or_else(|| {
        let declared = media.charset.or_else(|| {
            if !media.html {
                return None;
            }
            let capture = META_CHARSET.captures(&bytes[..bytes.len().min(1024)])?;
            Encoding::for_label(capture.get(1)?.as_bytes())
        });
        (declared.unwrap_or(UTF_8), 0)
    });
    let text = encoding
        .decode_without_bom_handling_and_without_replacement(&bytes[offset..])
        .ok_or(PageError::UnsupportedContent)?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}'))
    {
        return Err(PageError::UnsupportedContent);
    }
    Ok(text.into_owned())
}

fn skip(element: &Element, in_content: bool) -> bool {
    if matches!(
        element.name(),
        "script"
            | "style"
            | "template"
            | "noscript"
            | "iframe"
            | "canvas"
            | "svg"
            | "object"
            | "embed"
            | "audio"
            | "video"
            | "form"
            | "nav"
            | "footer"
            | "aside"
            | "address"
            | "dialog"
            | "button"
            | "select"
            | "textarea"
    ) || (element.name() == "header" && !in_content)
        || element.attr("hidden").is_some()
        || element.attr("inert").is_some()
        || element
            .attr("aria-hidden")
            .is_some_and(|s| s.eq_ignore_ascii_case("true"))
        || matches!(
            element.attr("role"),
            Some("navigation" | "banner" | "contentinfo" | "menu" | "search" | "complementary")
        )
    {
        return true;
    }
    element.attr("style").is_some_and(|style| {
        style
            .split(';')
            .filter_map(|s| s.split_once(':'))
            .any(|(k, v)| {
                let value = v.split('!').next().unwrap_or("").trim();
                (k.trim().eq_ignore_ascii_case("display") && value.eq_ignore_ascii_case("none"))
                    || (k.trim().eq_ignore_ascii_case("visibility")
                        && (value.eq_ignore_ascii_case("hidden")
                            || value.eq_ignore_ascii_case("collapse")))
            })
    })
}

// A DOM walk reads text in document order and prunes whole hidden subtrees.
// Prefer the site's main landmark, then articles, then body text.
#[derive(Clone, Copy, Default)]
struct Region {
    title: bool,
    body: bool,
    main: bool,
    article: bool,
    heading: bool,
    legacy_heading: bool,
}

fn append(target: &mut String, text: &str, limit: usize) {
    for word in text.split_whitespace() {
        // Respect complete tokens so contact details and links can be redacted.
        if target.len() >= limit {
            break;
        }
        if word.len() > limit {
            continue;
        }
        if !target.is_empty() {
            target.push(' ');
        }
        target.push_str(word);
    }
}

fn html_text(text: &str) -> Result<(String, String), PageError> {
    // Bound the HTML5 parser's work even for highly fragmented markup.
    if text.bytes().filter(|b| *b == b'<').take(12_001).count() > 12_000 {
        return Err(PageError::UnsupportedContent);
    }
    let document = Html::parse_document(text);
    let mut stack = vec![(*document.root_element(), Region::default())];
    let (mut title, mut heading, mut legacy_heading) =
        (String::new(), String::new(), String::new());
    let (mut body, mut main, mut article) = (String::new(), String::new(), String::new());
    while let Some((node, mut region)) = stack.pop() {
        match node.value() {
            Node::Element(el) => {
                if skip(el, region.main || region.article) {
                    continue;
                }
                let tag = el.name();
                if tag == "details" && el.attr("open").is_none() {
                    if let Some(summary) = node.children().find(|n| {
                        n.value()
                            .as_element()
                            .is_some_and(|el| el.name() == "summary")
                    }) {
                        stack.push((summary, region));
                    }
                    continue;
                }
                region.title |= tag == "title";
                region.body |= tag == "body";
                region.main |= tag == "main" || el.attr("role") == Some("main");
                region.article |= tag == "article";
                let aria_heading =
                    el.attr("role") == Some("heading") && el.attr("aria-level") == Some("1");
                region.heading |= heading.is_empty() && (tag == "h1" || aria_heading);
                region.legacy_heading |=
                    legacy_heading.is_empty() && el.classes().any(|class| class == "h1");
            }
            Node::Text(value) => {
                if region.title {
                    append(&mut title, value, 512);
                }
                if region.body {
                    if region.heading {
                        append(&mut heading, value, 512);
                    }
                    if region.legacy_heading {
                        append(&mut legacy_heading, value, 512);
                    }
                    append(&mut body, value, 4096);
                    if region.main {
                        append(&mut main, value, 4096);
                    }
                    if region.article {
                        append(&mut article, value, 4096);
                    }
                }
                continue;
            }
            _ => continue,
        }
        stack.extend(node.children().rev().map(|n| (n, region)));
    }
    let best = [main, article, body]
        .into_iter()
        .find(|s| !s.is_empty())
        .ok_or(PageError::NoReadableText)?;
    let title = [title, heading, legacy_heading]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    Ok((title, best))
}

pub(super) fn extract(bytes: &[u8], media: Media, url: Url) -> Result<WebpageMetadata, PageError> {
    let text = decoded(bytes, &media)?;
    let (title, content) = if media.html {
        html_text(&text)?
    } else {
        let mut content = String::new();
        append(&mut content, &text, 4096);
        let mut title = String::new();
        if let Some(first) = text.lines().find(|line| !line.trim().is_empty()) {
            append(&mut title, first, 512);
        }
        (title, content)
    };
    if content.trim().is_empty() {
        return Err(PageError::NoReadableText);
    }
    let clean = super::super::text::prompt_excerpt;
    Ok(WebpageMetadata {
        final_url: url.to_string(),
        title: clean(&title, 160),
        excerpt: clean(&content, 1200),
    })
}
