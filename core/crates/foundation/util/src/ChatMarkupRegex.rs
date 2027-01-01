use operit_host_api::AtomicCounter::AtomicU64;
use std::sync::atomic::Ordering;

/// Character class used for generated tool tag suffixes.
pub const TOOL_TAG_SUFFIX_REGEX_SOURCE: &str = "[A-Za-z0-9_]+";
/// Regular-expression source for tool-call tag names.
pub const TOOL_TAG_NAME_REGEX_SOURCE: &str = "tool(?:_(?!result(?:_|$))[A-Za-z0-9_]+)?";
/// Regular-expression source for tool-result tag names.
pub const TOOL_RESULT_TAG_NAME_REGEX_SOURCE: &str = "tool_result(?:_[A-Za-z0-9_]+)?";
/// Metadata provider name used to store Gemini thought signatures.
pub const GEMINI_THOUGHT_SIGNATURE_PROVIDER: &str = "gemini:thought_signature";

static RANDOM_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Eq, PartialEq)]
/// Parsed tool-call XML block with tag metadata and body text.
pub struct ToolCallMatch {
    pub tag_name: String,
    pub name: String,
    pub body: String,
    pub start: usize,
    pub end: usize,
}

/// Parser helpers for assistant-visible XML-like chat markup.
pub struct ChatMarkupRegex;

impl ChatMarkupRegex {
    /// Returns whether a tag name identifies a tool call.
    pub fn is_tool_tag_name(tag_name: Option<&str>) -> bool {
        tag_name
            .map(|name| {
                let lower = name.to_ascii_lowercase();
                lower == "tool"
                    || (lower.starts_with("tool_")
                        && !lower.starts_with("tool_result")
                        && lower["tool_".len()..].chars().all(is_tool_suffix_char))
            })
            .unwrap_or(false)
    }

    /// Returns whether a tag name identifies a tool result.
    pub fn is_tool_result_tag_name(tag_name: Option<&str>) -> bool {
        tag_name
            .map(|name| {
                let lower = name.to_ascii_lowercase();
                lower == "tool_result"
                    || (lower.starts_with("tool_result_")
                        && lower["tool_result_".len()..]
                            .chars()
                            .all(is_tool_suffix_char))
            })
            .unwrap_or(false)
    }

    /// Normalizes generated tool-like tag names to their canonical names.
    pub fn normalize_tool_like_tag_name(tag_name: Option<&str>) -> Option<String> {
        match tag_name {
            Some(name) if Self::is_tool_tag_name(Some(name)) => Some("tool".to_string()),
            Some(name) if Self::is_tool_result_tag_name(Some(name)) => {
                Some("tool_result".to_string())
            }
            Some(name) => Some(name.to_string()),
            None => None,
        }
    }

    /// Returns whether content contains a tool-call start tag.
    pub fn contains_tool_tag(content: &str) -> bool {
        contains_start_tag(content, Self::is_tool_tag_name)
    }

    /// Returns whether content contains a tool-result start tag.
    pub fn contains_tool_result_tag(content: &str) -> bool {
        contains_start_tag(content, Self::is_tool_result_tag_name)
    }

    /// Returns whether content contains any tool-call or tool-result tag.
    pub fn contains_any_tool_like_tag(content: &str) -> bool {
        Self::contains_tool_tag(content) || Self::contains_tool_result_tag(content)
    }

    /// Extracts the opening tag name from an XML-like snippet.
    pub fn extract_opening_tag_name(xml: &str) -> Option<String> {
        let trimmed = xml.trim_start();
        if !trimmed.starts_with('<') {
            return None;
        }
        let mut name = String::new();
        for ch in trimmed[1..].chars() {
            if name.is_empty() {
                if ch.is_ascii_alphabetic() {
                    name.push(ch);
                } else {
                    return None;
                }
            } else if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
                name.push(ch);
            } else {
                break;
            }
        }
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }

    /// Generates a randomized tool-call tag name.
    pub fn generate_random_tool_tag_name() -> String {
        format!("tool_{}", generate_random_tag_code(4))
    }

    /// Generates a randomized tool-result tag name.
    pub fn generate_random_tool_result_tag_name() -> String {
        format!("tool_result_{}", generate_random_tag_code(4))
    }

    /// Builds a Gemini thought-signature metadata tag.
    pub fn gemini_thought_signature_meta_tag(signature_base64: &str) -> String {
        format!(r#"<meta provider="{GEMINI_THOUGHT_SIGNATURE_PROVIDER}">{signature_base64}</meta>"#)
    }

    /// Extracts the latest Gemini thought signature from content.
    pub fn extract_gemini_thought_signature(content: &str) -> Option<String> {
        let mut last = None;
        for (start, end) in tag_ranges(content, "meta") {
            let tag = &content[start..end];
            if attr_value(tag, "provider")
                .map(|provider| provider.eq_ignore_ascii_case(GEMINI_THOUGHT_SIGNATURE_PROVIDER))
                .unwrap_or(false)
            {
                if let Some(body) = tag_body(tag, "meta") {
                    let trimmed = body.trim();
                    if !trimmed.is_empty() {
                        last = Some(trimmed.to_string());
                    }
                }
            }
        }
        last
    }

    /// Removes hidden protocol metadata, including its payload, from summary text.
    pub fn remove_meta_tags(content: &str) -> String {
        let mut output = String::new();
        let mut cursor = 0;
        for (start, end) in tag_ranges(content, "meta") {
            output.push_str(&content[cursor..start]);
            output.push(' ');
            cursor = end;
        }
        output.push_str(&content[cursor..]);
        output
    }

    /// Removes Gemini thought-signature metadata tags from content.
    pub fn remove_gemini_thought_signature_meta(content: &str) -> String {
        let mut out = String::new();
        let mut cursor = 0;
        let mut removed = false;
        for (start, end) in tag_ranges(content, "meta") {
            let tag = &content[start..end];
            let is_signature = attr_value(tag, "provider")
                .map(|provider| provider.eq_ignore_ascii_case(GEMINI_THOUGHT_SIGNATURE_PROVIDER))
                .unwrap_or(false);
            if is_signature {
                out.push_str(&content[cursor..start]);
                cursor = end;
                removed = true;
            }
        }
        out.push_str(&content[cursor..]);
        if removed {
            out.trim_end().to_string()
        } else {
            content.to_string()
        }
    }

    /// Extracts named tool-call blocks from content.
    pub fn tool_call_matches(content: &str) -> Vec<ToolCallMatch> {
        find_named_blocks(content, Self::is_tool_tag_name)
            .into_iter()
            .filter_map(|block| {
                let name = attr_value(&block.raw, "name")?;
                Some(ToolCallMatch {
                    tag_name: block.tag_name,
                    name,
                    body: block.body,
                    start: block.start,
                    end: block.end,
                })
            })
            .collect()
    }

    /// Extracts tool-result XML blocks from content.
    pub fn tool_result_blocks(content: &str) -> Vec<XmlBlock> {
        find_named_blocks(content, Self::is_tool_result_tag_name)
    }

    /// Returns ranges for thinking markup blocks.
    pub fn think_ranges(content: &str) -> Vec<(usize, usize)> {
        let mut ranges = tag_ranges(content, "think");
        ranges.extend(tag_ranges(content, "thinking"));
        ranges.sort_by_key(|range| range.0);
        ranges
    }

    /// Returns ranges for search markup blocks.
    pub fn search_ranges(content: &str) -> Vec<(usize, usize)> {
        tag_ranges(content, "search")
    }

    /// Returns ranges for attachment markup blocks.
    pub fn attachment_ranges(content: &str) -> Vec<(usize, usize)> {
        tag_ranges(content, "attachment")
    }

    /// Returns ranges for workspace attachment markup blocks.
    pub fn workspace_attachment_ranges(content: &str) -> Vec<(usize, usize)> {
        tag_ranges(content, "workspace_attachment")
    }

    /// Extracts the sender name from a proxy sender marker.
    pub fn proxy_sender_name(content: &str) -> Option<String> {
        let start = content.find("<proxy_sender")?;
        let end = content[start..].find("/>")? + start + 2;
        attr_value(&content[start..end], "name")
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
/// XML-like block with raw text, parsed body, and byte offsets.
pub struct XmlBlock {
    pub tag_name: String,
    pub raw: String,
    pub body: String,
    pub start: usize,
    pub end: usize,
}

/// Reads a quoted or bare attribute from the opening tag, excluding nested markup.
pub fn attr_value(text: &str, attr_name: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut cursor = 0;
    while cursor < bytes.len() && bytes[cursor] != b'>' {
        if !is_attr_name_byte(bytes[cursor]) {
            cursor += 1;
            continue;
        }
        let name_start = cursor;
        while cursor < bytes.len() && is_attr_name_byte(bytes[cursor]) {
            cursor += 1;
        }
        let name_end = cursor;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'=') {
            continue;
        }
        cursor += 1;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let first = *bytes.get(cursor)?;
        let value_start;
        let value_end;
        if first == b'"' || first == b'\'' {
            cursor += 1;
            value_start = cursor;
            while cursor < bytes.len() && bytes[cursor] != first {
                cursor += 1;
            }
            if cursor == bytes.len() {
                return None;
            }
            value_end = cursor;
            cursor += 1;
        } else {
            value_start = cursor;
            while cursor < bytes.len()
                && !bytes[cursor].is_ascii_whitespace()
                && bytes[cursor] != b'>'
                && !(bytes[cursor] == b'/' && bytes.get(cursor + 1) == Some(&b'>'))
            {
                if matches!(bytes[cursor], b'<' | b'"' | b'\'' | b'`' | b'=') {
                    return None;
                }
                cursor += 1;
            }
            value_end = cursor;
            if value_start == value_end {
                return None;
            }
        }
        if text[name_start..name_end].eq_ignore_ascii_case(attr_name) {
            return Some(text[value_start..value_end].to_string());
        }
    }
    None
}

/// Returns the inner body for a complete XML-like tag.
pub fn tag_body<'a>(tag: &'a str, tag_name: &str) -> Option<&'a str> {
    let open_end = tag.find('>')? + 1;
    let close = format!("</{tag_name}>");
    let close_start = tag
        .to_ascii_lowercase()
        .rfind(&close.to_ascii_lowercase())?;
    if close_start < open_end {
        return None;
    }
    Some(&tag[open_end..close_start])
}

/// Returns byte ranges for complete XML-like tags with the requested name.
pub fn tag_ranges(content: &str, tag_name: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cursor = 0;
    let lower = content.to_ascii_lowercase();
    let open_prefix = format!("<{}", tag_name.to_ascii_lowercase());
    let close = format!("</{}>", tag_name.to_ascii_lowercase());
    while let Some(relative_start) = lower[cursor..].find(&open_prefix) {
        let start = cursor + relative_start;
        let after_name = start + open_prefix.len();
        if lower
            .as_bytes()
            .get(after_name)
            .map(|byte| is_tag_boundary(*byte))
            .unwrap_or(false)
        {
            if let Some(open_end) = lower[after_name..].find('>') {
                let end = after_name + open_end + 1;
                if lower[start..end].trim_end_matches('>').trim_end().ends_with('/') {
                    ranges.push((start, end));
                    cursor = end;
                    continue;
                }
            }
            if let Some(relative_close) = lower[after_name..].find(&close) {
                let end = after_name + relative_close + close.len();
                ranges.push((start, end));
                cursor = end;
                continue;
            }
            ranges.push((start, content.len()));
            break;
        }
        cursor = after_name;
    }
    ranges
}

fn find_named_blocks(content: &str, predicate: fn(Option<&str>) -> bool) -> Vec<XmlBlock> {
    let mut blocks = Vec::new();
    let mut cursor = 0;
    while let Some(relative_start) = content[cursor..].find('<') {
        let start = cursor + relative_start;
        let Some(name) = ChatMarkupRegex::extract_opening_tag_name(&content[start..]) else {
            cursor = start + 1;
            continue;
        };
        if !predicate(Some(&name)) {
            cursor = start + 1;
            continue;
        }
        let close = format!("</{name}>");
        let lower_tail = content[start..].to_ascii_lowercase();
        let close_lower = close.to_ascii_lowercase();
        if let Some(relative_end) = lower_tail.find(&close_lower) {
            let end = start + relative_end + close.len();
            let raw = content[start..end].to_string();
            let body = tag_body(&raw, &name).unwrap_or("").to_string();
            blocks.push(XmlBlock {
                tag_name: name,
                raw,
                body,
                start,
                end,
            });
            cursor = end;
        } else {
            cursor = start + 1;
        }
    }
    blocks
}

fn contains_start_tag(content: &str, predicate: fn(Option<&str>) -> bool) -> bool {
    let mut cursor = 0;
    while let Some(relative_start) = content[cursor..].find('<') {
        let start = cursor + relative_start;
        if let Some(name) = ChatMarkupRegex::extract_opening_tag_name(&content[start..]) {
            if predicate(Some(&name)) {
                return true;
            }
        }
        cursor = start + 1;
    }
    false
}

fn generate_random_tag_code(length: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let now = operit_host_api::TimeUtils::currentTimeMillisU128() as u64;
    let mut value = now ^ RANDOM_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut out = String::with_capacity(length);
    for _ in 0..length {
        value = value.wrapping_mul(6364136223846793005).wrapping_add(1);
        out.push(CHARS[(value as usize) % CHARS.len()] as char);
    }
    out
}

fn is_tool_suffix_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_tag_boundary(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte == b'>' || byte == b'/'
}

fn is_attr_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

#[cfg(test)]
mod tests {
    use super::{attr_value, tag_body, ChatMarkupRegex};

    #[test]
    fn summary_meta_cleanup_removes_all_providers_without_touching_other_tags() {
        let text = r#"正文<meta provider="gemini:thought_signature">SECRET_A</meta><META provider="openai:reasoning">SECRET_B</META><meta provider="other"/>后文<metadata>keep</metadata>"#;
        assert_eq!(
            ChatMarkupRegex::remove_meta_tags(text),
            "正文   后文<metadata>keep</metadata>"
        );
        assert_eq!(ChatMarkupRegex::remove_meta_tags("plain text"), "plain text");
    }

    #[test]
    fn summary_meta_cleanup_discards_interrupted_payloads() {
        assert_eq!(
            ChatMarkupRegex::remove_meta_tags(r#"正文<meta provider="openai:reasoning">SECRET"#),
            "正文 "
        );
    }

    #[test]
    fn attachment_ranges_keep_adjacent_self_closing_and_paired_tags_separate() {
        let markup = r#"prefix <attachment id="a"/> between <attachment id="b">body</attachment> suffix <attachment id="c"/> end"#;
        let ranges = ChatMarkupRegex::attachment_ranges(markup);
        let blocks = ranges.iter().map(|(start, end)| &markup[*start..*end]).collect::<Vec<_>>();
        assert_eq!(blocks, [r#"<attachment id="a"/>"#, r#"<attachment id="b">body</attachment>"#, r#"<attachment id="c"/>"#]);
    }


    /// Verifies malformed parameter markup cannot produce an invalid slice range.
    #[test]
    fn malformed_parameter_markup_has_no_attribute_or_body() {
        let markup = r#"<param name="various_search</param>"#;

        assert_eq!(attr_value(markup, "name"), None);
        assert_eq!(tag_body(markup, "param"), None);
    }
}
