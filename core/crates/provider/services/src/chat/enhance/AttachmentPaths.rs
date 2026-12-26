//! Resolve attachment paths only in the model-facing copy of user messages.
use crate::chat::llmprovider::MediaLinkParser::unescape_xml_attribute;
use operit_model::MessagePart::MessagePartKind;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_util::ChatMarkupRegex::{attr_value, ChatMarkupRegex};
use operit_vfs::VfsPath;
use regex::Regex;

pub(in crate::chat) fn use_relative_attachment_paths(history: &mut [PromptTurn], base: &str) {
    for turn in history
        .iter_mut()
        .filter(|turn| turn.kind == PromptTurnKind::USER)
    {
        rewrite_content(&mut turn.content, base);
        for part in &mut turn.parts {
            if part.kind == MessagePartKind::Markdown {
                rewrite_content(&mut part.content, base);
            }
        }
    }
}

fn rewrite_content(content: &mut String, base: &str) {
    // Replace from the end so earlier byte offsets remain valid.
    for (start, end) in ChatMarkupRegex::attachment_ranges(content).into_iter().rev() {
        let Some(offset) = content[start..end].find('>') else {
            continue;
        };
        let opening = start..start + offset;
        let rewritten = rewrite_opening_tag(&content[opening.clone()], base);
        content.replace_range(opening, &rewritten);
    }

    for (start, end) in ChatMarkupRegex::workspace_attachment_ranges(content)
        .into_iter()
        .rev()
    {
        let Some(offset) = content[start..end].find('>') else {
            continue;
        };
        let body = start + offset + 1;
        let Some(length) = content[body..end].rfind('<') else {
            continue;
        };
        let path = body..body + length;
        if let Ok(relative) = VfsPath::relativeFileToolPath(base, &content[path.clone()]) {
            content.replace_range(path, &relative);
        }
    }
}

fn is_vfs_path(path: &str) -> bool {
    ["/app/", "/operitapp/", "/mnt/", "/virtual/"]
        .iter()
        .any(|root| path.starts_with(root))
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&#39;")
}

fn source_path(opening: &str) -> Option<String> {
    let node = unescape_xml_attribute(&attr_value(opening, "node_id")?);
    let path = unescape_xml_attribute(&attr_value(opening, "path")?);
    if node.trim().is_empty() || !is_vfs_path(&path) {
        return None;
    }
    Some(VfsPath::nodePath(&node, &path))
}

/// Rewrites file attributes relative to the attachment root.
fn rewrite_opening_tag(opening: &str, base: &str) -> String {
    thread_local! {
        static ATTRIBUTES: Regex =
        Regex::new(r#"(?i)(\b(?:id|path)\s*=\s*)(?:"([^"]*)"|'([^']*)')"#)
            .expect("attachment attribute regex must compile");
    }

    let mut rewritten = ATTRIBUTES.with(|attributes| {
        attributes
            .replace_all(opening, |capture: &regex::Captures<'_>| {
                let value = capture
                    .get(2)
                    .or_else(|| capture.get(3))
                    .expect("quoted attribute");
                let path = unescape_xml_attribute(value.as_str());
                if !is_vfs_path(&path) {
                    return capture[0].to_string();
                }
                match VfsPath::relativeFileToolPath(base, &path) {
                    Ok(relative) => format!("{}\"{}\"", &capture[1], escape_attribute(&relative)),
                    Err(_) => capture[0].to_string(),
                }
            })
            .into_owned()
    });

    // Preserve the original node address even when the local path is relative.
    if let Some(source) = source_path(opening) {
        let at = rewritten.len() - usize::from(rewritten.ends_with('/'));
        rewritten.insert_str(at, &format!(" source_path=\"{}\"", escape_attribute(&source)));
    }
    rewritten
}

#[cfg(test)]
mod relative_attachment_tests {
    use super::*;

    fn prepared(content: &str, base: &str) -> String {
        let stored = PromptTurn::new(PromptTurnKind::USER, content);
        let mut history = vec![stored.clone()];
        use_relative_attachment_paths(&mut history, base);
        assert_eq!(stored.content, content);
        history.remove(0).content
    }

    #[test]
    fn workspace_and_output_attachments_expose_the_same_relative_path() {
        for base in ["/operitapp/workspaces/project", "/operitapp/outputs/family"] {
            let source = format!(
                r#"<attachment id="{base}/.operit/attachments/id/report.pdf" path="{base}/.operit/attachments/id/report.pdf" node_id="source">body</attachment>"#
            );
            let visible = prepared(&source, base);
            assert!(visible.contains(r#"id=".operit/attachments/id/report.pdf""#));
            assert!(visible.contains(r#"path=".operit/attachments/id/report.pdf""#));
            assert!(visible.contains(r#"node_id="source""#));
            assert!(visible.contains(&format!(
                r#"source_path="source://{}/.operit/attachments/id/report.pdf""#,
                base.trim_start_matches('/')
            )));
            assert!(visible.ends_with(">body</attachment>"));
        }
    }

    #[test]
    fn history_is_rebased_from_stable_locators_after_a_workspace_change() {
        let content = r#"<attachment id="/operitapp/outputs/family/.operit/attachments/id/file.pdf" path="/operitapp/outputs/family/.operit/attachments/id/file.pdf"/>"#;
        assert!(prepared(content, "/operitapp/outputs/family")
            .contains(r#"path=".operit/attachments/id/file.pdf""#));
        let visible = prepared(content, "/operitapp/workspaces/project");
        let path = unescape_xml_attribute(&attr_value(&visible, "path").unwrap());
        assert_eq!(
            VfsPath::resolveFileToolPath(Some("/operitapp/workspaces/project"), &path).unwrap(),
            "/operitapp/outputs/family/.operit/attachments/id/file.pdf"
        );
    }

    /// A source address stays absolute when the execution directory belongs to another conversation.
    #[test]
    fn remote_attachment_source_survives_rebasing_and_xml_escaping() {
        let path = "/operitapp/outputs/phone/.operit/attachments/id/图 & \"quote\".png";
        let content = r#"<attachment path="/operitapp/outputs/phone/.operit/attachments/id/图 &amp; &quot;quote&quot;.png" node_id="android-source"/>"#;
        let visible = prepared(content, "/operitapp/outputs/desktop");
        assert!(visible.ends_with("/>"));
        let source = unescape_xml_attribute(&attr_value(&visible, "source_path").unwrap());
        assert_eq!(source, format!("android-source:/{path}"));
        assert_eq!(prepared(&visible, "/operitapp/outputs/desktop"), visible);
        let local = unescape_xml_attribute(&attr_value(&visible, "path").unwrap());
        assert_eq!(
            VfsPath::resolveFileToolPath(Some("/operitapp/outputs/desktop"), &local).unwrap(),
            path
        );
        let legacy = prepared(
            r#"<attachment path="/operitapp/outputs/phone/file.png"/>"#,
            "/operitapp/outputs/desktop",
        );
        assert!(!legacy.contains("source_path="));
    }

    #[test]
    fn attributes_keep_escaping_and_attachment_bodies_are_not_rewritten() {
        let base = "/app/workspaces/a&b";
        let content = r#"prefix <attachment path = '/operitapp/workspaces/a&amp;b/中文 &quot;file&#39;.pdf' id="/operitapp/workspaces/a&amp;b/中文 &quot;file&#39;.pdf" content="/operitapp/workspaces/unchanged">/operitapp/body</attachment> suffix"#;
        let visible = prepared(content, base);
        assert_eq!(
            unescape_xml_attribute(&attr_value(&visible, "path").unwrap()),
            "中文 \"file'.pdf"
        );
        assert!(visible.contains(r#"content="/operitapp/workspaces/unchanged""#));
        assert!(visible.ends_with(">/operitapp/body</attachment> suffix"));
    }

    #[test]
    fn multimodal_and_inline_identifiers_are_preserved_while_reference_paths_are_relative() {
        let content = r#"<image_link id="pool-id"/><attachment id="pasted_text_1" content="inline"/><attachment id="/operitapp/outputs/family/.operit/attachments/id/big.zip.operit-ref.json" path="/operitapp/outputs/family/.operit/attachments/id/big.zip.operit-ref.json"/>"#;
        let visible = prepared(content, "/operitapp/outputs/family");
        assert!(visible
            .starts_with(r#"<image_link id="pool-id"/><attachment id="pasted_text_1" content="inline"/>"#));
        assert!(visible.contains(r#"path=".operit/attachments/id/big.zip.operit-ref.json""#));
    }

    #[test]
    fn workspace_notices_use_dot_without_modifying_other_message_roles() {
        let content = "<workspace_attachment>/operitapp/workspaces/project</workspace_attachment>";
        assert_eq!(
            prepared(content, "/app/workspaces/project"),
            "<workspace_attachment>.</workspace_attachment>"
        );
        let mut history = vec![PromptTurn::new(PromptTurnKind::ASSISTANT, content)];
        use_relative_attachment_paths(&mut history, "/app/workspaces/project");
        assert_eq!(history[0].content, content);
    }
}
