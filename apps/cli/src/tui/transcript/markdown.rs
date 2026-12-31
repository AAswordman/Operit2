use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName;
use operit_util::streamnative::NativeMarkdownSplitter::{
    MarkdownNodeStable, MarkdownProcessorType, NativeMarkdownSplitter,
};
use operit_util::streamnative::NativeMarkdownStreamOperators::NativeMarkdownStreamOperators;
use operit_util::ChatMarkupRegex::{attr_value, tag_body, ChatMarkupRegex};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use super::fold::{
    count_search_nodes, count_tool_nodes, details_should_auto_expand, details_summary_and_body,
    fold_group_kind, fold_group_title, group_markdown_nodes, group_should_auto_expand,
    match_tool_merge, think_is_in_progress, think_should_auto_expand, xml_inner_body, xml_tag_name,
    FoldRenderContext, FoldedLines, GroupedItem, ToolMergeKind, ToolMergeNode,
};
use super::i18n::{TuiLanguage, TuiText};
use super::theme;

const TOOL_CALL_INLINE_DETAIL_CHAR_LIMIT: usize = 160;
const TOOL_RESULT_INLINE_DETAIL_CHAR_LIMIT: usize = 80;
const TOOL_RESULT_PREFIX_DISPLAY_WIDTH: usize = 8;
const STREAMING_MARKDOWN_TAIL_BLOCKS: usize = 4;

#[derive(Clone, Debug, Default)]
pub(super) struct MarkdownRenderCache {
    blocks: HashMap<usize, CachedMarkdownBlock>,
}

#[derive(Clone, Debug)]
struct CachedMarkdownBlock {
    key: MarkdownBlockRenderKey,
    lines: Vec<Line<'static>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MarkdownBlockRenderKey {
    content_width: usize,
    node_hash: u64,
    language: TuiLanguage,
}

pub(super) fn render_markdown_lines(
    content: &str,
    content_width: usize,
    text: TuiText,
) -> Vec<Line<'static>> {
    render_markdown_lines_folded(content, content_width, text, None).lines
}

/// Renders Markdown with main-app fold groups and tool call/result merge rows.
pub(super) fn render_markdown_lines_folded(
    content: &str,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    let nodes = content.nativeMarkdownSplitByBlock();
    render_markdown_nodes_folded(&nodes, content_width, text, fold)
}

/// Renders semantic parts directly; only exact adjacent call identities share a row.
pub(super) fn render_message_parts(
    parts: &[MessagePart],
    content_width: usize,
    text: TuiText,
    fold: &FoldRenderContext,
) -> FoldedLines {
    render_message_part_range(parts, content_width, text, fold, true)
}

/// Groups consecutive typed calls while preserving the event order inside expanded groups.
fn render_message_part_range(
    parts: &[MessagePart],
    content_width: usize,
    text: TuiText,
    fold: &FoldRenderContext,
    group_tools: bool,
) -> FoldedLines {
    let mut output = FoldedLines::default();
    let mut index = 0;
    while let Some(part) = parts.get(index) {
        if group_tools && part.kind == MessagePartKind::ToolCall {
            let end = index
                + parts[index..]
                    .iter()
                    .take_while(|part| {
                        matches!(
                            part.kind,
                            MessagePartKind::ToolCall | MessagePartKind::ToolResult
                        )
                    })
                    .count();
            let count = parts[index..end]
                .iter()
                .filter(|part| part.kind == MessagePartKind::ToolCall)
                .count();
            if count > 1 {
                let key = format!("tools-{}", part.partId);
                let expanded = fold.is_expanded(&key, false);
                let start = output.lines.len();
                output.lines.push(fold_header_line(
                    expanded,
                    title_line(&text.tools_group_title_with_count(count)),
                ));
                if expanded {
                    let mut inner = render_message_part_range(
                        &parts[index..end],
                        content_width.saturating_sub(2).max(1),
                        text,
                        fold,
                        false,
                    );
                    indent_folded_lines(&mut inner, 2);
                    output.extend(inner);
                }
                output.push_hit_range(start..output.lines.len(), fold.target(key, expanded));
                index = end;
                continue;
            }
        }
        match part.kind {
            MessagePartKind::Markdown | MessagePartKind::Status => {
                output.extend(render_literal_markdown(&part.content, content_width, text))
            }
            MessagePartKind::Thinking => output.extend(render_thinking_body(
                &part.content,
                format!("think-{}", part.partId),
                part.incomplete,
                part.incomplete,
                content_width,
                text,
                Some(fold),
            )),
            MessagePartKind::ToolCall => {
                let name = match part.toolName.as_deref() {
                    Some(name) => name,
                    None => "…",
                };
                let params = match part.toolParameters() {
                    Ok(params) if !part.incomplete => params.into_iter().collect(),
                    _ => vec![("fragment".into(), part.content.clone())],
                };
                let result = parts.get(index + 1).filter(|result| {
                    result.kind == MessagePartKind::ToolResult
                        && part.toolCallId.is_some()
                        && result.toolCallId == part.toolCallId
                });
                if let Some(result) = result {
                    let call = ToolMergeNode {
                        kind: ToolMergeKind::Call,
                        tool_name: name.into(),
                        match_tool_name: name.into(),
                        params,
                        result_text: String::new(),
                        is_success: false,
                    };
                    let result = ToolMergeNode {
                        kind: ToolMergeKind::Result,
                        tool_name: name.into(),
                        match_tool_name: name.into(),
                        params: Vec::new(),
                        result_text: result.content.clone(),
                        is_success: result.attributes.get("status").map(String::as_str)
                            == Some("success"),
                    };
                    output.extend(render_merged_tool_pair(
                        &(call, result),
                        content_width,
                        Some(fold),
                        format!("tool-{}", part.partId),
                        0,
                    ));
                    index += 1;
                } else {
                    output
                        .lines
                        .extend(render_tool_call_part(name, &params, content_width));
                }
            }
            MessagePartKind::ToolResult => output.lines.extend(render_tool_result_part(
                part.attributes.get("status").map(String::as_str),
                &part.content,
                content_width,
            )),
        }
        index += 1;
    }
    output
}

/// Parses presentation Markdown with semantic XML processors disabled.
fn render_literal_markdown(content: &str, width: usize, text: TuiText) -> FoldedLines {
    render_markdown_nodes_folded(
        &NativeMarkdownSplitter::split_literal_markdown(content),
        width,
        text,
        None,
    )
}

pub(super) fn render_markdown_lines_cached(
    content: &str,
    content_width: usize,
    cache: &mut MarkdownRenderCache,
    is_streaming: bool,
    text: TuiText,
) -> Vec<Line<'static>> {
    let nodes = content.nativeMarkdownSplitByBlock();
    render_markdown_nodes_lines_cached(&nodes, content_width, cache, is_streaming, text)
}

pub(super) fn render_markdown_nodes_lines(
    nodes: &[MarkdownNodeStable],
    content_width: usize,
    text: TuiText,
) -> Vec<Line<'static>> {
    render_markdown_nodes_folded(nodes, content_width, text, None).lines
}

/// Renders Markdown nodes with grouping, merge rows, and clickable fold headers.
pub(super) fn render_markdown_nodes_folded(
    nodes: &[MarkdownNodeStable],
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    let grouped = group_markdown_nodes(nodes);
    let mut output = FoldedLines::default();
    let mut previous_kind: Option<RenderedBlockKind> = None;
    let mut item_offset = 0usize;
    while item_offset < grouped.len() {
        match &grouped[item_offset] {
            GroupedItem::Group {
                start_index,
                end_index_inclusive,
                stable_key,
            } => {
                let kind = RenderedBlockKind::Tool;
                if should_insert_block_spacing(previous_kind, kind)
                    && !last_line_is_blank(&output.lines)
                {
                    output.lines.push(Line::from(""));
                }
                let before = output.lines.len();
                output.extend(render_fold_group(
                    nodes,
                    *start_index,
                    *end_index_inclusive,
                    stable_key,
                    content_width,
                    text,
                    fold,
                ));
                if output.lines.len() > before {
                    previous_kind = Some(kind);
                }
                item_offset += 1;
            }
            GroupedItem::Single(start) => {
                let range_start = *start;
                let mut range_end = range_start;
                item_offset += 1;
                while item_offset < grouped.len() {
                    match grouped[item_offset] {
                        GroupedItem::Single(next) if next == range_end + 1 => {
                            range_end = next;
                            item_offset += 1;
                        }
                        _ => break,
                    }
                }
                output.extend(render_merged_range(
                    nodes,
                    range_start,
                    range_end,
                    content_width,
                    text,
                    fold,
                    true,
                    0,
                    &mut previous_kind,
                ));
            }
        }
    }
    if output.lines.is_empty() {
        output.lines.push(Line::from(""));
    }
    output
}

pub(super) fn render_markdown_nodes_lines_cached(
    nodes: &[MarkdownNodeStable],
    content_width: usize,
    cache: &mut MarkdownRenderCache,
    is_streaming: bool,
    text: TuiText,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut previous_kind: Option<RenderedBlockKind> = None;
    let tail_start_index = if is_streaming {
        streaming_tail_start_index(nodes)
    } else {
        nodes.len()
    };
    let mut live_indexes = HashSet::new();

    for (index, node) in nodes.iter().enumerate() {
        if is_blank_text_block(node) {
            continue;
        }
        live_indexes.insert(index);
        let kind = rendered_block_kind(node);
        if should_insert_block_spacing(previous_kind, kind) && !last_line_is_blank(&lines) {
            lines.push(Line::from(""));
        }

        let before_len = lines.len();
        let block_lines = render_cached_markdown_block(
            index,
            node,
            content_width,
            cache,
            index >= tail_start_index,
            text,
        );
        lines.extend(block_lines);
        if lines.len() > before_len {
            previous_kind = Some(kind);
        }
    }

    cache.blocks.retain(|index, _| live_indexes.contains(index));

    if lines.is_empty() {
        lines.push(Line::from(""));
    }
    lines
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderedBlockKind {
    Text,
    Header,
    Tool,
    List,
    Table,
    HorizontalRule,
    Code,
    Other,
}

/// Renders one collapsed thinking/tool/search group with an expandable body.
fn render_fold_group(
    nodes: &[MarkdownNodeStable],
    start_index: usize,
    end_index_inclusive: usize,
    stable_key: &str,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    let tool_count = count_tool_nodes(nodes, start_index, end_index_inclusive);
    let search_count = count_search_nodes(nodes, start_index, end_index_inclusive);
    let title = fold_group_title(
        fold_group_kind(stable_key, tool_count, search_count),
        tool_count,
        text,
    );
    let auto_expand = fold
        .map(|context| group_should_auto_expand(nodes, end_index_inclusive, context.is_streaming))
        .unwrap_or(false);
    let expanded = fold
        .map(|context| context.is_expanded(stable_key, auto_expand))
        .unwrap_or(auto_expand);
    let mut output = FoldedLines::default();
    let header_start = output.lines.len();
    output
        .lines
        .push(fold_header_line(expanded, title_line(&title)));
    if expanded {
        let inner_width = content_width.saturating_sub(2).max(1);
        let mut inner_kind = None;
        let mut inner = render_merged_range(
            nodes,
            start_index,
            end_index_inclusive,
            inner_width,
            text,
            fold,
            false,
            2,
            &mut inner_kind,
        );
        indent_folded_lines(&mut inner, 2);
        output.extend(inner);
    }
    if let Some(context) = fold {
        // The whole disclosure is one click target: a reader deep inside a long
        // thinking or tool block collapses it by clicking the body text instead
        // of scrolling back to the header.
        output.push_hit_range(
            header_start..output.lines.len(),
            context.target(stable_key.to_string(), expanded),
        );
    }
    output
}

/// Renders a node range after applying tool call/result merge matching.
fn render_merged_range(
    nodes: &[MarkdownNodeStable],
    start_index: usize,
    end_index_inclusive: usize,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
    render_non_xml: bool,
    indent: usize,
    previous_kind: &mut Option<RenderedBlockKind>,
) -> FoldedLines {
    let mut output = FoldedLines::default();
    let mut index = start_index;
    while index <= end_index_inclusive {
        if let Some(merge) = match_tool_merge(nodes, index, end_index_inclusive) {
            let kind = RenderedBlockKind::Tool;
            if should_insert_block_spacing(*previous_kind, kind)
                && !last_line_is_blank(&output.lines)
            {
                output.lines.push(Line::from(""));
            }
            for (pair_index, pair) in merge.pairs.iter().enumerate() {
                output.extend(render_merged_tool_pair(
                    pair,
                    content_width,
                    fold,
                    format!(
                        "merged-tool-{}-{}-{pair_index}",
                        merge.start_index, merge.end_index_inclusive
                    ),
                    indent,
                ));
            }
            *previous_kind = Some(kind);
            index = merge.end_index_inclusive + 1;
            continue;
        }
        let node = &nodes[index];
        let should_render = if render_non_xml {
            !is_blank_text_block(node)
        } else {
            node.r#type == MarkdownProcessorType::XmlBlock
        };
        if should_render {
            let kind = rendered_block_kind(node);
            if should_insert_block_spacing(*previous_kind, kind)
                && !last_line_is_blank(&output.lines)
            {
                output.lines.push(Line::from(""));
            }
            let before = output.lines.len();
            output.extend(render_foldable_node(node, index, content_width, text, fold));
            if output.lines.len() > before {
                *previous_kind = Some(kind);
            }
        }
        index += 1;
    }
    output
}

/// Renders one node, using fold panels for thinking, search, and details tags.
fn render_foldable_node(
    node: &MarkdownNodeStable,
    index: usize,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    match xml_tag_name(node).as_deref() {
        Some("think") | Some("thinking") => {
            render_think_panel(node, index, content_width, text, fold)
        }
        Some("search") => render_search_panel(node, index, content_width, text, fold),
        Some("details") => render_details_panel(node, index, content_width, text, fold),
        _ => {
            let lines = render_markdown_block_lines(node, content_width, text);
            let mut output = FoldedLines {
                lines,
                ..Default::default()
            };
            if let (Some(context), Some(tag)) = (fold, xml_tag_name(node)) {
                output.xml.push(super::compose::XmlSurfaceSlot {
                    key: (context.message_timestamp, index, tag.clone()),
                    tag,
                    content: node.content.clone(),
                    lines: 0..output.lines.len(),
                });
            }
            output
        }
    }
}

/// Renders one completed tool invocation as a compact merged row.
fn render_merged_tool_pair(
    pair: &(ToolMergeNode, ToolMergeNode),
    content_width: usize,
    fold: Option<&FoldRenderContext>,
    stable_key: String,
    indent: usize,
) -> FoldedLines {
    let expanded = fold
        .map(|context| context.is_expanded(&stable_key, false))
        .unwrap_or(false);
    let inner_width = content_width.saturating_sub(indent).max(1);
    let mut output = FoldedLines::default();
    let header_start = output.lines.len();
    output.lines.push(render_merged_tool_call_result_line(
        &pair.0.tool_name,
        &pair.0.params,
        pair.1.is_success,
        inner_width,
    ));
    if expanded {
        output
            .lines
            .extend(render_merged_tool_detail_lines(pair, inner_width));
    }
    if let Some(context) = fold {
        output.push_hit_range(
            header_start..output.lines.len(),
            context.target(stable_key.clone(), expanded),
        );
    }
    output
}

/// Renders a disclosure panel for assistant thinking content.
fn render_think_panel(
    node: &MarkdownNodeStable,
    index: usize,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    render_thinking_body(
        xml_inner_body(&node.content),
        format!("think-{index}"),
        think_is_in_progress(node),
        think_should_auto_expand(node),
        content_width,
        text,
        fold,
    )
}

/// Renders one typed thinking body without parsing a surrounding tag.
fn render_thinking_body(
    body: &str,
    stable_key: String,
    in_progress: bool,
    auto_expand: bool,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    let expanded = fold
        .map(|context| context.is_expanded(&stable_key, auto_expand))
        .unwrap_or(auto_expand);
    let title = if in_progress {
        fold.and_then(|context| context.thinking_line.cloned())
            .unwrap_or_else(|| title_line(text.thinking_process()))
    } else {
        title_line(text.thinking_process())
    };
    let mut output = FoldedLines::default();
    let header_start = output.lines.len();
    output.lines.push(fold_header_line(expanded, title));
    if expanded {
        let body = body.trim();
        if !body.is_empty() {
            let inner_width = content_width.saturating_sub(2).max(1);
            let mut inner = render_literal_markdown(body, inner_width, text).lines;
            indent_lines(&mut inner, 2);
            output.lines.extend(inner);
        }
    }
    if let Some(context) = fold {
        output.push_hit_range(
            header_start..output.lines.len(),
            context.target(stable_key, expanded),
        );
    }
    output
}

/// Renders a disclosure panel for search XML content.
fn render_search_panel(
    node: &MarkdownNodeStable,
    index: usize,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    render_named_fold_panel(
        node,
        format!("search-{index}"),
        text.search_sources(),
        false,
        content_width,
        text,
        fold,
    )
}

/// Renders a disclosure panel for HTML details tags.
fn render_details_panel(
    node: &MarkdownNodeStable,
    index: usize,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    let (summary, body) = details_summary_and_body(&node.content);
    let title = if summary.is_empty() {
        text.details_summary().to_string()
    } else {
        summary
    };
    let stable_key = format!("details-{index}");
    let auto_expand = details_should_auto_expand(&node.content);
    let expanded = fold
        .map(|context| context.is_expanded(&stable_key, auto_expand))
        .unwrap_or(auto_expand);
    let mut output = FoldedLines::default();
    let header_start = output.lines.len();
    output
        .lines
        .push(fold_header_line(expanded, title_line(&title)));
    if expanded && !body.is_empty() {
        let inner_width = content_width.saturating_sub(2).max(1);
        let mut inner = render_markdown_lines(&body, inner_width, text);
        indent_lines(&mut inner, 2);
        output.lines.extend(inner);
    }
    if let Some(context) = fold {
        output.push_hit_range(
            header_start..output.lines.len(),
            context.target(stable_key, expanded),
        );
    }
    output
}

/// Renders a named disclosure panel whose body is the XML inner text.
fn render_named_fold_panel(
    node: &MarkdownNodeStable,
    stable_key: String,
    title: &str,
    auto_expand: bool,
    content_width: usize,
    text: TuiText,
    fold: Option<&FoldRenderContext>,
) -> FoldedLines {
    let expanded = fold
        .map(|context| context.is_expanded(&stable_key, auto_expand))
        .unwrap_or(auto_expand);
    let mut output = FoldedLines::default();
    let header_start = output.lines.len();
    output
        .lines
        .push(fold_header_line(expanded, title_line(title)));
    if expanded {
        let body = xml_inner_body(&node.content).trim();
        if !body.is_empty() {
            let inner_width = content_width.saturating_sub(2).max(1);
            let mut inner = render_markdown_lines(body, inner_width, text);
            indent_lines(&mut inner, 2);
            output.lines.extend(inner);
        }
    }
    if let Some(context) = fold {
        output.push_hit_range(
            header_start..output.lines.len(),
            context.target(stable_key, expanded),
        );
    }
    output
}

/// Builds one compact merged tool row with a trailing success or error mark.
fn render_merged_tool_call_result_line(
    tool_name: &str,
    params: &[(String, String)],
    is_success: bool,
    content_width: usize,
) -> Line<'static> {
    let display_name = tool_name.trim().to_string();
    let summary = render_tool_param_summary(params, "");
    let leading_symbol = tool_leading_symbol(&display_name);
    let status_mark = if is_success { "✓" } else { "×" };
    let prefix_width = display_width(leading_symbol) + 1 + display_width(&display_name);
    let status_width = 1 + display_width(status_mark);
    let summary_limit = content_width
        .saturating_sub(prefix_width)
        .saturating_sub(status_width)
        .saturating_sub(1)
        .min(TOOL_CALL_INLINE_DETAIL_CHAR_LIMIT);
    let mut spans = vec![
        Span::styled(
            leading_symbol.to_string(),
            Style::default().fg(theme::ACCENT),
        ),
        Span::raw(" "),
        Span::styled(
            display_name,
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    let summary = if summary_limit >= 4 {
        compact_tool_summary(&summary, summary_limit)
    } else {
        String::new()
    };
    if !summary.is_empty() {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            summary,
            Style::default().fg(theme::TEXT_SUBTLE),
        ));
    }
    spans.push(Span::raw(" "));
    spans.push(Span::styled(
        status_mark.to_string(),
        Style::default().fg(if is_success {
            theme::TOOL_RESULT
        } else {
            theme::ERROR
        }),
    ));
    Line::from(spans)
}

/// Renders expanded call parameters and result text under a merged tool row.
fn render_merged_tool_detail_lines(
    pair: &(ToolMergeNode, ToolMergeNode),
    content_width: usize,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (name, value) in &pair.0.params {
        let raw = format!("{name}={}", normalize_tool_display_text(value));
        lines.push(Line::from(Span::styled(
            compact_tool_summary(&raw, content_width.saturating_sub(2).max(1)),
            Style::default().fg(theme::TEXT_MUTED),
        )));
    }
    if !pair.1.result_text.trim().is_empty() {
        let result = normalize_tool_display_text(&pair.1.result_text);
        for raw in result.lines() {
            lines.push(Line::from(Span::styled(
                compact_tool_summary(raw, content_width.saturating_sub(2).max(1)),
                Style::default().fg(if pair.1.is_success {
                    theme::TOOL_RESULT
                } else {
                    theme::ERROR
                }),
            )));
        }
    }
    indent_lines(&mut lines, 2);
    lines
}

/// Builds a fold disclosure header with a triangle and title.
fn fold_header_line(expanded: bool, mut title: Line<'static>) -> Line<'static> {
    let arrow = if expanded { "▾ " } else { "▸ " };
    title.spans.insert(
        0,
        Span::styled(arrow.to_string(), Style::default().fg(theme::TEXT_MUTED)),
    );
    title
}

/// Builds a muted fold title line.
fn title_line(title: &str) -> Line<'static> {
    Line::from(Span::styled(
        title.to_string(),
        Style::default().fg(theme::TEXT_MUTED),
    ))
}

/// Indents every line in a folded block.
fn indent_folded_lines(block: &mut FoldedLines, indent: usize) {
    indent_lines(&mut block.lines, indent);
}

/// Prepends the indent of an expanded fold body to every rendered line.
///
/// The indent doubles as a muted gutter rule and demotes unstyled prose one
/// step, so expanded thinking, search, tool, and details content stays
/// distinguishable from the conversation text around it - including when the
/// reader has scrolled far enough that the fold header is off screen.
fn indent_lines(lines: &mut [Line<'static>], indent: usize) {
    if indent == 0 {
        return;
    }
    let gutter = if indent >= 2 {
        Span::styled(
            format!("{}│ ", " ".repeat(indent - 2)),
            Style::default().fg(theme::TEXT_SUBTLE),
        )
    } else {
        Span::raw(" ".repeat(indent))
    };
    for line in lines {
        line.spans.insert(0, gutter.clone());
        for span in line.spans.iter_mut().skip(1) {
            if span.style.fg.is_none() {
                span.style = span.style.fg(theme::FOLD_BODY_TEXT);
            }
        }
    }
}

fn render_cached_markdown_block(
    index: usize,
    node: &MarkdownNodeStable,
    content_width: usize,
    cache: &mut MarkdownRenderCache,
    render_live_tail: bool,
    text: TuiText,
) -> Vec<Line<'static>> {
    let key = MarkdownBlockRenderKey {
        content_width,
        node_hash: stable_markdown_node_hash(node),
        language: text.language(),
    };
    if !render_live_tail {
        if let Some(cached) = cache.blocks.get(&index).filter(|cached| cached.key == key) {
            return cached.lines.clone();
        }
    }
    let lines = render_markdown_block_lines(node, content_width, text);
    cache.blocks.insert(
        index,
        CachedMarkdownBlock {
            key,
            lines: lines.clone(),
        },
    );
    lines
}

fn render_markdown_block_lines(
    node: &MarkdownNodeStable,
    content_width: usize,
    text: TuiText,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    render_block_node(node, content_width, &mut lines, text);
    lines
}

fn streaming_tail_start_index(nodes: &[MarkdownNodeStable]) -> usize {
    let mut seen = 0usize;
    for (index, node) in nodes.iter().enumerate().rev() {
        if is_blank_text_block(node) {
            continue;
        }
        seen += 1;
        if seen == STREAMING_MARKDOWN_TAIL_BLOCKS {
            return index;
        }
    }
    0
}

fn stable_markdown_node_hash(node: &MarkdownNodeStable) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hash_markdown_node(node, &mut hasher);
    hasher.finish()
}

fn hash_markdown_node(node: &MarkdownNodeStable, hasher: &mut impl Hasher) {
    (node.r#type as i32).hash(hasher);
    node.content.hash(hasher);
    node.children.len().hash(hasher);
    for child in &node.children {
        hash_markdown_node(child, hasher);
    }
}

fn rendered_block_kind(node: &MarkdownNodeStable) -> RenderedBlockKind {
    match node.r#type {
        MarkdownProcessorType::Header => RenderedBlockKind::Header,
        MarkdownProcessorType::CodeBlock | MarkdownProcessorType::BlockLatex => {
            RenderedBlockKind::Code
        }
        MarkdownProcessorType::OrderedList | MarkdownProcessorType::UnorderedList => {
            RenderedBlockKind::List
        }
        MarkdownProcessorType::HorizontalRule => RenderedBlockKind::HorizontalRule,
        MarkdownProcessorType::Table => RenderedBlockKind::Table,
        MarkdownProcessorType::XmlBlock => {
            let raw_tag = ChatMarkupRegex::extract_opening_tag_name(&node.content);
            match ChatMarkupRegex::normalize_tool_like_tag_name(raw_tag.as_deref()).as_deref() {
                Some("tool") | Some("tool_result") => RenderedBlockKind::Tool,
                _ => RenderedBlockKind::Other,
            }
        }
        MarkdownProcessorType::PlainText | MarkdownProcessorType::HtmlBreak => {
            RenderedBlockKind::Text
        }
        _ => RenderedBlockKind::Other,
    }
}

fn should_insert_block_spacing(
    previous: Option<RenderedBlockKind>,
    current: RenderedBlockKind,
) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if previous == RenderedBlockKind::Tool && current == RenderedBlockKind::Tool {
        return false;
    }
    if previous == RenderedBlockKind::List && current == RenderedBlockKind::List {
        return false;
    }
    if previous == RenderedBlockKind::Table && current == RenderedBlockKind::Table {
        return false;
    }
    matches!(
        (previous, current),
        (RenderedBlockKind::Tool, RenderedBlockKind::Text)
            | (RenderedBlockKind::Tool, RenderedBlockKind::Header)
            | (RenderedBlockKind::Text, RenderedBlockKind::Tool)
            | (RenderedBlockKind::Header, RenderedBlockKind::Tool)
            | (RenderedBlockKind::HorizontalRule, RenderedBlockKind::Text)
            | (RenderedBlockKind::HorizontalRule, RenderedBlockKind::Header)
            | (RenderedBlockKind::Text, RenderedBlockKind::HorizontalRule)
            | (RenderedBlockKind::Header, RenderedBlockKind::HorizontalRule)
            | (RenderedBlockKind::Text, RenderedBlockKind::Text)
            | (RenderedBlockKind::Table, RenderedBlockKind::Text)
            | (RenderedBlockKind::Text, RenderedBlockKind::Table)
            | (RenderedBlockKind::Code, RenderedBlockKind::Text)
            | (RenderedBlockKind::Text, RenderedBlockKind::Code)
    )
}

fn last_line_is_blank(lines: &[Line<'static>]) -> bool {
    lines.last().map(line_is_blank).unwrap_or(false)
}

fn is_blank_text_block(node: &MarkdownNodeStable) -> bool {
    matches!(
        node.r#type,
        MarkdownProcessorType::PlainText | MarkdownProcessorType::HtmlBreak
    ) && node.content.trim().is_empty()
        && node.children.iter().all(is_blank_text_block)
}

fn render_block_node(
    node: &MarkdownNodeStable,
    content_width: usize,
    lines: &mut Vec<Line<'static>>,
    text: TuiText,
) {
    match node.r#type {
        MarkdownProcessorType::Header => render_header(node, lines),
        MarkdownProcessorType::BlockQuote => render_block_quote(node, lines),
        MarkdownProcessorType::CodeBlock => render_code_block(&node.content, lines),
        MarkdownProcessorType::OrderedList => render_list_block(node, true, lines),
        MarkdownProcessorType::UnorderedList => render_list_block(node, false, lines),
        MarkdownProcessorType::HorizontalRule => lines.push(Line::from(Span::styled(
            "--------------------------------",
            Style::default().fg(theme::TEXT_SUBTLE),
        ))),
        MarkdownProcessorType::BlockLatex => render_latex_block(&node.content, lines),
        MarkdownProcessorType::Table => render_table_block(&node.content, lines),
        MarkdownProcessorType::XmlBlock => {
            render_xml_block(&node.content, content_width, lines, text)
        }
        MarkdownProcessorType::Image => {
            lines.extend(render_inline_nodes(&[node.clone()], Style::default()))
        }
        MarkdownProcessorType::PlainText | MarkdownProcessorType::HtmlBreak => {
            render_plain_text_node(node, lines);
        }
        _ => lines.extend(render_inline_nodes(&[node.clone()], Style::default())),
    }
}

fn render_plain_text_node(node: &MarkdownNodeStable, lines: &mut Vec<Line<'static>>) {
    let rendered = if node.children.is_empty() {
        render_plain_lines(&node.content, Style::default())
    } else {
        render_inline_nodes(&node.children, Style::default())
    };
    lines.extend(compact_plain_text_lines(rendered));
}

fn render_header(node: &MarkdownNodeStable, lines: &mut Vec<Line<'static>>) {
    let trimmed = node.content.trim_start();
    let level = trimmed
        .chars()
        .take_while(|ch| *ch == '#')
        .count()
        .clamp(1, 6);
    let text = trimmed.get(level..).unwrap_or("").trim_start();
    let prefix = "#".repeat(level.min(4));
    let mut spans = vec![Span::styled(
        format!("{prefix} "),
        Style::default().fg(theme::TEXT_SUBTLE),
    )];
    let inline_nodes = text.nativeMarkdownSplitByInline();
    spans.extend(render_inline_spans(
        &inline_nodes,
        Style::default()
            .fg(theme::ACCENT)
            .add_modifier(Modifier::BOLD),
    ));
    lines.push(Line::from(spans));
}

fn render_prefixed_inline_block(
    content: &str,
    prefix: &str,
    prefix_style: Style,
    content_style: Style,
    lines: &mut Vec<Line<'static>>,
) {
    let inline_nodes = content.nativeMarkdownSplitByInline();
    let inline_lines = render_inline_nodes(&inline_nodes, content_style);
    for line in inline_lines {
        let mut spans = vec![Span::styled(prefix.to_string(), prefix_style)];
        spans.extend(line.spans);
        lines.push(Line::from(spans));
    }
}

fn render_block_quote(node: &MarkdownNodeStable, lines: &mut Vec<Line<'static>>) {
    let content = strip_block_quote_marker(&node.content);
    render_prefixed_inline_block(
        &content,
        "> ",
        Style::default().fg(theme::TEXT_SUBTLE),
        Style::default()
            .fg(theme::TEXT_MUTED)
            .add_modifier(Modifier::ITALIC),
        lines,
    );
}

fn render_code_block(content: &str, lines: &mut Vec<Line<'static>>) {
    let mut iter = content.lines();
    let first = iter.next().unwrap_or("");
    let language = first
        .trim_start()
        .strip_prefix("```")
        .map(str::trim)
        .unwrap_or("");
    let title = if language.is_empty() {
        "``` code".to_string()
    } else {
        format!("``` code {language}")
    };
    lines.push(Line::from(Span::styled(
        title,
        Style::default()
            .fg(theme::TEXT_SUBTLE)
            .add_modifier(Modifier::BOLD),
    )));
    let is_diff = language.eq_ignore_ascii_case("diff");
    for raw in iter {
        if raw.trim_start().starts_with("```") {
            continue;
        }
        let style = if is_diff {
            if raw.starts_with('+') && !raw.starts_with("+++") {
                Style::default()
                    .fg(theme::DIFF_ADD_FG)
                    .bg(theme::DIFF_ADD_BG)
            } else if raw.starts_with('-') && !raw.starts_with("---") {
                Style::default()
                    .fg(theme::DIFF_DELETE_FG)
                    .bg(theme::DIFF_DELETE_BG)
            } else if raw.starts_with("@@") {
                Style::default()
                    .fg(theme::DIFF_HUNK_FG)
                    .add_modifier(Modifier::DIM)
            } else {
                Style::default().fg(theme::TEXT).bg(theme::ACCENT_BG)
            }
        } else {
            Style::default().fg(theme::ACCENT_STRONG).bg(theme::ACCENT_BG)
        };
        lines.push(Line::from(Span::styled(
            format!("  {raw}"),
            style,
        )));
    }
    lines.push(Line::from(Span::styled(
        "```",
        Style::default().fg(theme::TEXT_SUBTLE),
    )));
}

fn render_list_block(node: &MarkdownNodeStable, ordered: bool, lines: &mut Vec<Line<'static>>) {
    let (marker, text) = if ordered {
        split_ordered_marker(&node.content)
    } else {
        ("- ".to_string(), strip_unordered_marker(&node.content))
    };
    let inline_nodes = text.trim_end().nativeMarkdownSplitByInline();
    let mut spans = vec![Span::styled(marker, Style::default().fg(theme::ACCENT))];
    spans.extend(render_inline_spans(&inline_nodes, Style::default()));
    lines.push(Line::from(spans));
}

fn render_latex_block(content: &str, lines: &mut Vec<Line<'static>>) {
    lines.push(Line::from(Span::styled(
        "$$",
        Style::default()
            .fg(theme::TEXT_SUBTLE)
            .add_modifier(Modifier::BOLD),
    )));
    for raw in strip_latex_block_delimiters(content).lines() {
        lines.push(Line::from(Span::styled(
            raw.to_string(),
            Style::default().fg(theme::ACCENT_STRONG),
        )));
    }
    lines.push(Line::from(Span::styled(
        "$$",
        Style::default().fg(theme::TEXT_SUBTLE),
    )));
}

fn render_table_block(content: &str, lines: &mut Vec<Line<'static>>) {
    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_table_separator(trimmed) {
            lines.push(Line::from(Span::styled(
                "--------------------------------",
                Style::default().fg(theme::TEXT_SUBTLE),
            )));
            continue;
        }
        let cells = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect::<Vec<_>>();
        let mut spans = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                spans.push(Span::styled(
                    " | ".to_string(),
                    Style::default().fg(theme::TEXT_SUBTLE),
                ));
            }
            let inline_nodes = cell.nativeMarkdownSplitByInline();
            spans.extend(render_inline_spans(
                &inline_nodes,
                Style::default().fg(theme::TEXT_MUTED),
            ));
        }
        lines.push(Line::from(spans));
    }
}

fn render_xml_block(
    content: &str,
    content_width: usize,
    lines: &mut Vec<Line<'static>>,
    text: TuiText,
) {
    let raw_tag = ChatMarkupRegex::extract_opening_tag_name(content);
    if raw_tag.as_deref() == Some("file-diff") {
        for file in super::diff::parse_file_diffs_from_text(content) {
            lines.extend(super::diff::render_inline_diff_card(&file, 25));
        }
        return;
    }
    let tag = ChatMarkupRegex::normalize_tool_like_tag_name(raw_tag.as_deref());
    match tag.as_deref() {
        Some("tool") => render_tool_xml(content, false, content_width, lines),
        Some("tool_result") => render_tool_xml(content, true, content_width, lines),
        Some("attachment") => render_attachment_xml(content, lines),
        Some("image_link") | Some("audio_link") | Some("video_link") | Some("media_link") => {
            render_media_link_xml(content, lines)
        }
        Some("error") => render_error_xml(content, lines, text),
        Some("think") | Some("thinking") => {
            let tag_name = raw_tag
                .as_deref()
                .unwrap_or(tag.as_deref().unwrap_or("thinking"));
            if tag_body(content, tag_name).is_none() {
                render_named_xml_body("thinking", content, lines);
            }
        }
        Some("status") => render_status_xml(content, lines),
        Some("meta") => {}
        Some(name) => render_named_xml_body(name, content, lines),
        None => lines.extend(render_plain_lines(
            content,
            Style::default().fg(theme::TEXT_SUBTLE),
        )),
    }
}

fn render_tool_xml(
    content: &str,
    is_result: bool,
    content_width: usize,
    lines: &mut Vec<Line<'static>>,
) {
    let name = attr_value(content, "name").unwrap_or_else(|| "tool".to_string());
    let status = attr_value(content, "status");
    let tag_name = ChatMarkupRegex::extract_opening_tag_name(content).unwrap_or_else(|| {
        if is_result {
            "tool_result".to_string()
        } else {
            "tool".to_string()
        }
    });
    let body = tag_body(content, &tag_name).unwrap_or("").trim();
    if is_result {
        lines.extend(render_tool_result_part(
            status.as_deref(),
            body,
            content_width,
        ));
        return;
    }

    let (name, params) = normalize_tool_display_for_strict_proxy(&name, &extract_param_pairs(body));
    lines.extend(render_tool_call_part(&name, &params, content_width));
}

/// Renders a structured tool-call part without reconstructing XML markup.
pub(super) fn render_tool_call_part(
    name: &str,
    params: &[(String, String)],
    content_width: usize,
) -> Vec<Line<'static>> {
    let display_name = name.trim().to_string();
    let summary = render_tool_param_summary(params, "");
    let leading_symbol = tool_leading_symbol(&display_name);
    let name_width = display_width(&display_name);
    let prefix_width = display_width(leading_symbol) + 1 + name_width;
    let summary_limit = content_width
        .saturating_sub(prefix_width)
        .saturating_sub(1)
        .min(TOOL_CALL_INLINE_DETAIL_CHAR_LIMIT);
    let mut header = vec![
        Span::styled(
            leading_symbol.to_string(),
            Style::default().fg(theme::ACCENT),
        ),
        Span::raw(" "),
        Span::styled(
            display_name,
            Style::default()
                .fg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    let summary = if summary_limit >= 4 {
        compact_tool_summary(&summary, summary_limit)
    } else {
        String::new()
    };
    if !summary.is_empty() && summary_limit > 0 {
        header.push(Span::styled(" ".to_string(), Style::default()));
        header.push(Span::styled(
            summary,
            Style::default().fg(theme::TEXT_SUBTLE),
        ));
    }
    vec![Line::from(header)]
}

fn render_attachment_xml(content: &str, lines: &mut Vec<Line<'static>>) {
    let file_name = attr_value(content, "filename").unwrap_or_else(|| "attachment".to_string());
    let mime_type = attr_value(content, "type").unwrap_or_default();
    let size = attr_value(content, "size")
        .and_then(|value| value.parse::<i64>().ok())
        .map(format_attachment_size);
    let mut spans = vec![
        Span::styled("@".to_string(), Style::default().fg(theme::ACCENT)),
        Span::styled(
            file_name,
            Style::default()
                .fg(theme::TEXT_MUTED)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if !mime_type.is_empty() {
        spans.push(Span::styled(" ".to_string(), Style::default()));
        spans.push(Span::styled(
            mime_type,
            Style::default().fg(theme::TEXT_SUBTLE),
        ));
    }
    if let Some(size) = size {
        spans.push(Span::styled(" ".to_string(), Style::default()));
        spans.push(Span::styled(size, Style::default().fg(theme::TEXT_SUBTLE)));
    }
    lines.push(Line::from(spans));
}

fn render_media_link_xml(content: &str, lines: &mut Vec<Line<'static>>) {
    let id = attr_value(content, "id").unwrap_or_else(|| "media".to_string());
    let label = id
        .rsplit(|ch| ch == '/' || ch == '\\' || ch == ':')
        .next()
        .filter(|value| !value.is_empty())
        .unwrap_or(id.as_str())
        .to_string();
    lines.push(Line::from(vec![
        Span::styled("@".to_string(), Style::default().fg(theme::ACCENT)),
        Span::styled(
            label,
            Style::default()
                .fg(theme::TEXT_MUTED)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
}

/// Classifies the canonical built-in catalog exhaustively, plus historical tools.
fn tool_leading_symbol(tool_name: &str) -> &'static str {
    if tool_name.split_once(':').is_some() {
        return "→";
    }
    match tool_name {
        "search_tools" => return "⌕",
        "get_memory_by_title"
        | "create_memory"
        | "update_memory"
        | "delete_memory"
        | "move_memory"
        | "update_user_preferences"
        | "link_memories"
        | "update_memory_link"
        | "delete_memory_link" => return "→",
        _ => {}
    }
    // A model can emit an unknown or still incomplete tool name.
    let Some(tool) = BuiltinToolName::from_name(tool_name) else {
        return "?";
    };
    // New built-in tools must receive a symbol here before the CLI can compile.
    match tool {
        BuiltinToolName::ListFiles
        | BuiltinToolName::ReadFile
        | BuiltinToolName::ReadFilePart
        | BuiltinToolName::ReadFileFull
        | BuiltinToolName::ReadFileBinary
        | BuiltinToolName::WriteFile
        | BuiltinToolName::WriteFileBinary
        | BuiltinToolName::DeleteFile
        | BuiltinToolName::FileExists
        | BuiltinToolName::MoveFile
        | BuiltinToolName::CopyFile
        | BuiltinToolName::FileInfo
        | BuiltinToolName::ZipFiles
        | BuiltinToolName::UnzipFiles
        | BuiltinToolName::OpenFile
        | BuiltinToolName::ShareFile
        | BuiltinToolName::DownloadFile
        | BuiltinToolName::ApplyFile
        | BuiltinToolName::CreateFile
        | BuiltinToolName::EditFile
        | BuiltinToolName::StorageRequest
        | BuiltinToolName::BrowserFileUpload
        | BuiltinToolName::ReadEnvironmentVariable
        | BuiltinToolName::WriteEnvironmentVariable => "▣",
        BuiltinToolName::FindChat => "⌕",
        BuiltinToolName::ExecuteCliCommand
        | BuiltinToolName::GetTerminalInfo
        | BuiltinToolName::ExecuteInTerminalSession
        | BuiltinToolName::ExecuteInTerminalSessionStreaming
        | BuiltinToolName::TerminalObserve
        | BuiltinToolName::ExecuteHiddenTerminalCommand
        | BuiltinToolName::CreateTerminalSession
        | BuiltinToolName::CloseTerminalSession
        | BuiltinToolName::InputInTerminalSession
        | BuiltinToolName::GetTerminalSessionScreen => ">",
        BuiltinToolName::GrepCode | BuiltinToolName::BrowserRunCode => "{}",
        BuiltinToolName::WebSocket | BuiltinToolName::HttpRequest | BuiltinToolName::VisitWeb => {
            "◎"
        }
        BuiltinToolName::UiCapabilities
        | BuiltinToolName::ListWindows
        | BuiltinToolName::FocusWindow
        | BuiltinToolName::GetPageInfo
        | BuiltinToolName::CaptureUiFrame
        | BuiltinToolName::Tap
        | BuiltinToolName::LongPress
        | BuiltinToolName::ClickElement
        | BuiltinToolName::SetInputText
        | BuiltinToolName::PressKey
        | BuiltinToolName::Scroll
        | BuiltinToolName::Swipe
        | BuiltinToolName::EdgeExecute
        | BuiltinToolName::IoExecute
        | BuiltinToolName::MakeDirectory
        | BuiltinToolName::FindFiles
        | BuiltinToolName::BrowserClick
        | BuiltinToolName::BrowserClose
        | BuiltinToolName::BrowserCloseAll
        | BuiltinToolName::BrowserConsoleMessages
        | BuiltinToolName::BrowserDrag
        | BuiltinToolName::BrowserEvaluate
        | BuiltinToolName::BrowserFillForm
        | BuiltinToolName::BrowserDialog
        | BuiltinToolName::BrowserHover
        | BuiltinToolName::BrowserNavigate
        | BuiltinToolName::BrowserNavigateBack
        | BuiltinToolName::BrowserNetworkRequests
        | BuiltinToolName::BrowserPressKey
        | BuiltinToolName::BrowserResize
        | BuiltinToolName::BrowserSelectOption
        | BuiltinToolName::BrowserWaitFor
        | BuiltinToolName::BrowserSnapshot
        | BuiltinToolName::BrowserTakeScreenshot
        | BuiltinToolName::BrowserType
        | BuiltinToolName::BrowserTabs
        | BuiltinToolName::MultipartRequest
        | BuiltinToolName::ManageCookies
        | BuiltinToolName::Sleep
        | BuiltinToolName::GetSystemSetting
        | BuiltinToolName::ModifySystemSetting
        | BuiltinToolName::Toast
        | BuiltinToolName::SetClipboardText
        | BuiltinToolName::SendNotification
        | BuiltinToolName::InstallApp
        | BuiltinToolName::UninstallApp
        | BuiltinToolName::ListInstalledApps
        | BuiltinToolName::StartApp
        | BuiltinToolName::StopApp
        | BuiltinToolName::DeviceInfo
        | BuiltinToolName::GetNotifications
        | BuiltinToolName::GetAppUsageTime
        | BuiltinToolName::GetDeviceLocation
        | BuiltinToolName::CaptureScreenshot
        | BuiltinToolName::RequestBluetoothPermission
        | BuiltinToolName::GetBluetoothState
        | BuiltinToolName::RequestEnableBluetooth
        | BuiltinToolName::ListBluetoothBondedDevices
        | BuiltinToolName::ScanBluetoothDevices
        | BuiltinToolName::BluetoothConnect
        | BuiltinToolName::BluetoothListen
        | BuiltinToolName::BluetoothAccept
        | BuiltinToolName::BluetoothSend
        | BuiltinToolName::BluetoothRead
        | BuiltinToolName::BluetoothSendAndRead
        | BuiltinToolName::BluetoothClose
        | BuiltinToolName::BluetoothBleConnect
        | BuiltinToolName::BluetoothBleDiscoverServices
        | BuiltinToolName::BluetoothBleReadCharacteristic
        | BuiltinToolName::BluetoothBleWriteCharacteristic
        | BuiltinToolName::BluetoothBleWriteAndReadCharacteristic
        | BuiltinToolName::BluetoothBleSubscribeCharacteristic
        | BuiltinToolName::BluetoothBleReadNotifications
        | BuiltinToolName::ModelsListSummaries
        | BuiltinToolName::TtsSynthesize
        | BuiltinToolName::TtsSpeak
        | BuiltinToolName::TtsCancel
        | BuiltinToolName::SttTranscribe
        | BuiltinToolName::TtsListConfigs
        | BuiltinToolName::TtsGetCurrentConfigId
        | BuiltinToolName::TtsSetCurrentConfigId
        | BuiltinToolName::MediaRegister
        | BuiltinToolName::MediaRegisterFromPath
        | BuiltinToolName::ThemeListConfigs
        | BuiltinToolName::ThemeApplyConfig
        | BuiltinToolName::UsePackage
        | BuiltinToolName::CatalogReadToolSources
        | BuiltinToolName::ListCoreNodes
        | BuiltinToolName::SwitchCore
        | BuiltinToolName::PackageProxy
        | BuiltinToolName::PackageWait
        | BuiltinToolName::MusicPlay
        | BuiltinToolName::MusicPause
        | BuiltinToolName::MusicResume
        | BuiltinToolName::MusicStop
        | BuiltinToolName::MusicSeek
        | BuiltinToolName::MusicSetVolume
        | BuiltinToolName::MusicStatus
        | BuiltinToolName::StartChatService
        | BuiltinToolName::StopChatService
        | BuiltinToolName::CreateNewChat
        | BuiltinToolName::ListChats
        | BuiltinToolName::AgentStatus
        | BuiltinToolName::SwitchChat
        | BuiltinToolName::UpdateChatTitle
        | BuiltinToolName::UpdateChatGroup
        | BuiltinToolName::UpdateChatPinned
        | BuiltinToolName::UpdateChatLocked
        | BuiltinToolName::PromoteChatToRoot
        | BuiltinToolName::ReorderChats
        | BuiltinToolName::DeleteChat
        | BuiltinToolName::SendMessageToAi
        | BuiltinToolName::SendMessageToAiStreaming
        | BuiltinToolName::ChatSendMessage
        | BuiltinToolName::ChatObserve
        | BuiltinToolName::ChatDeliverPrepared
        | BuiltinToolName::ChatListScheduledMessages
        | BuiltinToolName::ChatScheduleMessage
        | BuiltinToolName::ChatCancelScheduledMessage
        | BuiltinToolName::ChatCancel
        | BuiltinToolName::ChatReadExtension
        | BuiltinToolName::ChatWriteExtension
        | BuiltinToolName::ChatDeleteExtension
        | BuiltinToolName::CallChatModel
        | BuiltinToolName::GetChatMessages
        | BuiltinToolName::GetChatMessagesRange => "→",
    }
}

/// Renders a structured tool-result part without parsing XML tags.
pub(super) fn render_tool_result_part(
    status: Option<&str>,
    content: &str,
    content_width: usize,
) -> Vec<Line<'static>> {
    let content = content.trim();
    let is_error = status != Some("success");
    let result_limit = content_width
        .saturating_sub(TOOL_RESULT_PREFIX_DISPLAY_WIDTH)
        .min(TOOL_RESULT_INLINE_DETAIL_CHAR_LIMIT)
        .max(8);
    let result = compact_tool_summary(
        &normalize_tool_display_text(content),
        result_limit,
    );
    let mut header = vec![
        Span::raw("    "),
        Span::styled(
            "↳".to_string(),
            Style::default().fg(if is_error {
                theme::ERROR
            } else {
                theme::TOOL_RESULT
            }),
        ),
        Span::raw(" "),
        Span::styled(
            if is_error { "×" } else { "✓" }.to_string(),
            Style::default().fg(if is_error {
                theme::ERROR
            } else {
                theme::TOOL_RESULT
            }),
        ),
        Span::raw(" "),
    ];
    if !result.is_empty() {
        header.push(Span::styled(
            result.clone(),
            Style::default().fg(theme::TOOL_RESULT),
        ));
    }
    vec![Line::from(header)]
}

fn render_tool_param_summary(params: &[(String, String)], body: &str) -> String {
    if params.is_empty() {
        return normalize_tool_display_text(body);
    }
    params
        .iter()
        .map(|(name, value)| {
            let normalized_value = normalize_tool_display_text(value);
            format!("{name}={normalized_value}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Decodes the explicitly imported XML tool display at its markup boundary.
pub(super) fn normalize_tool_display_for_strict_proxy(
    tool_name: &str,
    params: &[(String, String)],
) -> (String, Vec<(String, String)>) {
    if tool_name != "package_proxy" {
        return (tool_name.to_string(), params.to_vec());
    }

    let raw_target_tool_name = params
        .iter()
        .find(|(name, _)| name == "tool_name")
        .map(|(_, value)| value.trim())
        .unwrap_or("");
    let raw_proxied_params = params
        .iter()
        .find(|(name, _)| name == "params")
        .map(|(_, value)| value.trim())
        .unwrap_or("");

    let display_tool_name = normalize_escaped_text_for_display(raw_target_tool_name);
    let display_params = if raw_proxied_params.is_empty() {
        params.to_vec()
    } else {
        // Decode JSON before display normalization can rewrite escaped quotes in scripts.
        parse_proxy_json_params(raw_proxied_params)
            .or_else(|| parse_proxy_json_params(normalize_escaped_text_for_display(raw_proxied_params).trim()))
            .unwrap_or_else(|| params.to_vec())
    };

    (
        if display_tool_name.trim().is_empty() {
            tool_name.to_string()
        } else {
            display_tool_name
        },
        display_params,
    )
}

fn normalize_escaped_text_for_display(input: &str) -> String {
    let unescaped = xml_unescape(input).replace("\\\"", "\"");
    let trimmed = unescaped.trim();
    if (trimmed.starts_with("\"{") && trimmed.ends_with("}\""))
        || (trimmed.starts_with("\"[") && trimmed.ends_with("]\""))
    {
        trimmed[1..trimmed.len().saturating_sub(1)].replace("\\\"", "\"")
    } else {
        unescaped
    }
}

fn parse_proxy_json_params(input: &str) -> Option<Vec<(String, String)>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let value = serde_json::from_str::<serde_json::Value>(trimmed).ok()?;
    match value {
        serde_json::Value::Object(object) => Some(
            object
                .into_iter()
                .map(|(name, value)| (name, json_value_to_param_text(value)))
                .collect(),
        ),
        serde_json::Value::Array(array) => Some(
            array
                .into_iter()
                .enumerate()
                .map(|(index, value)| (index.to_string(), json_value_to_param_text(value)))
                .collect(),
        ),
        _ => None,
    }
}

fn json_value_to_param_text(value: serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "null".to_string(),
        serde_json::Value::String(text) => text,
        serde_json::Value::Bool(value) => value.to_string(),
        serde_json::Value::Number(value) => value.to_string(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => value.to_string(),
    }
}

fn compact_tool_summary(value: &str, char_limit: usize) -> String {
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if display_width(&normalized) <= char_limit {
        return normalized;
    }
    let max_width = char_limit.saturating_sub(3);
    let mut summary = String::new();
    let mut width = 0usize;
    for ch in normalized.chars() {
        let char_width = char_display_width(ch);
        if width + char_width > max_width {
            break;
        }
        summary.push(ch);
        width += char_width;
    }
    summary.push_str("...");
    summary
}

fn format_attachment_size(size: i64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size as f64 / 1024.0 / 1024.0)
    }
}

fn display_width(value: &str) -> usize {
    value.chars().map(char_display_width).sum()
}

fn char_display_width(ch: char) -> usize {
    if ch == '\0' || ch.is_control() {
        0
    } else if is_wide_char(ch) {
        2
    } else {
        1
    }
}

fn is_wide_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

fn extract_param_pairs(content: &str) -> Vec<(String, String)> {
    extract_tag_blocks(content, "param")
        .into_iter()
        .filter_map(|block| {
            let name = attr_value(block.opening_tag, "name")?;
            Some((name, xml_unescape(block.body.trim())))
        })
        .collect()
}

struct SimpleXmlBlock<'a> {
    opening_tag: &'a str,
    body: &'a str,
}

fn extract_tag_blocks<'a>(content: &'a str, tag_name: &str) -> Vec<SimpleXmlBlock<'a>> {
    let mut blocks = Vec::new();
    let mut cursor = 0usize;
    let lower = content.to_ascii_lowercase();
    let open_prefix = format!("<{}", tag_name.to_ascii_lowercase());
    let close = format!("</{}>", tag_name.to_ascii_lowercase());
    while let Some(relative_start) = lower[cursor..].find(&open_prefix) {
        let start = cursor + relative_start;
        let after_name = start + open_prefix.len();
        if !lower
            .as_bytes()
            .get(after_name)
            .map(|byte| is_xml_tag_boundary(*byte))
            .unwrap_or(false)
        {
            cursor = after_name;
            continue;
        }
        let Some(open_end_relative) = lower[start..].find('>') else {
            break;
        };
        let open_end = start + open_end_relative + 1;
        let Some(close_relative) = lower[open_end..].find(&close) else {
            break;
        };
        let close_start = open_end + close_relative;
        let end = close_start + close.len();
        blocks.push(SimpleXmlBlock {
            opening_tag: &content[start..open_end],
            body: &content[open_end..close_start],
        });
        cursor = end;
    }
    blocks
}

fn is_xml_tag_boundary(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte == b'>' || byte == b'/'
}

fn normalize_tool_display_text(value: &str) -> String {
    value.replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn xml_unescape(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn render_status_xml(content: &str, lines: &mut Vec<Line<'static>>) {
    let title = attr_value(content, "title");
    let status_type = attr_value(content, "type");
    let label = title
        .or(status_type)
        .unwrap_or_else(|| "status".to_string());
    lines.push(Line::from(vec![
        Span::styled("* ".to_string(), Style::default().fg(theme::TEXT_SUBTLE)),
        Span::styled(label, Style::default().fg(theme::TEXT_MUTED)),
    ]));
}

fn render_error_xml(content: &str, lines: &mut Vec<Line<'static>>, text: TuiText) {
    let body = tag_body(content, "error")
        .map(xml_unescape)
        .or_else(|| attr_value(content, "message"))
        .or_else(|| attr_value(content, "error"))
        .unwrap_or_else(|| xml_unescape(content))
        .trim()
        .to_string();
    lines.push(Line::from(vec![
        Span::styled(
            text.error_prefix().to_string(),
            Style::default()
                .fg(theme::ERROR)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(body, Style::default().fg(theme::ERROR_DIM)),
    ]));
}

fn render_named_xml_body(name: &str, content: &str, lines: &mut Vec<Line<'static>>) {
    let tag_name =
        ChatMarkupRegex::extract_opening_tag_name(content).unwrap_or_else(|| name.to_string());
    let body = tag_body(content, &tag_name).unwrap_or(content).trim();
    lines.push(Line::from(Span::styled(
        format!("<{name}>"),
        Style::default().fg(theme::TEXT_SUBTLE),
    )));
    if !body.is_empty() {
        lines.extend(render_plain_lines(
            body,
            Style::default().fg(theme::TEXT_MUTED),
        ));
    }
}

fn render_inline_nodes(nodes: &[MarkdownNodeStable], base_style: Style) -> Vec<Line<'static>> {
    let spans = render_inline_spans(nodes, base_style);
    split_spans_by_newline(spans)
}

fn render_inline_spans(nodes: &[MarkdownNodeStable], base_style: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for node in nodes {
        match node.r#type {
            MarkdownProcessorType::Bold => spans.push(Span::styled(
                strip_pair(&node.content, "**").unwrap_or_else(|| node.content.clone()),
                base_style.add_modifier(Modifier::BOLD),
            )),
            MarkdownProcessorType::Italic => spans.push(Span::styled(
                strip_pair(&node.content, "*").unwrap_or_else(|| node.content.clone()),
                base_style.add_modifier(Modifier::ITALIC),
            )),
            MarkdownProcessorType::InlineCode => spans.push(Span::styled(
                strip_pair(&node.content, "`").unwrap_or_else(|| node.content.clone()),
                Style::default()
                    .fg(theme::ACCENT_STRONG)
                    .bg(theme::ACCENT_BG),
            )),
            MarkdownProcessorType::Link => spans.extend(render_link_spans(&node.content)),
            MarkdownProcessorType::Image => spans.extend(render_image_spans(&node.content)),
            MarkdownProcessorType::Strikethrough => spans.push(Span::styled(
                strip_pair(&node.content, "~~").unwrap_or_else(|| node.content.clone()),
                base_style.fg(theme::TEXT_SUBTLE),
            )),
            MarkdownProcessorType::Underline => spans.push(Span::styled(
                strip_pair(&node.content, "__").unwrap_or_else(|| node.content.clone()),
                base_style.add_modifier(Modifier::UNDERLINED),
            )),
            MarkdownProcessorType::InlineLatex => spans.push(Span::styled(
                strip_inline_latex_delimiters(&node.content),
                Style::default().fg(theme::ACCENT_STRONG),
            )),
            MarkdownProcessorType::PlainText | MarkdownProcessorType::HtmlBreak => {
                spans.push(Span::styled(node.content.clone(), base_style))
            }
            _ => spans.push(Span::styled(node.content.clone(), base_style)),
        }
    }
    if spans.is_empty() {
        spans.push(Span::raw(""));
    }
    spans
}

fn render_link_spans(content: &str) -> Vec<Span<'static>> {
    let Some((label, url)) = parse_markdown_link(content) else {
        return vec![Span::styled(content.to_string(), Style::default())];
    };
    vec![
        Span::styled(
            label,
            Style::default()
                .fg(theme::ACCENT_STRONG)
                .add_modifier(Modifier::UNDERLINED),
        ),
        Span::styled(format!(" ({url})"), Style::default().fg(theme::TEXT_SUBTLE)),
    ]
}

fn render_image_spans(content: &str) -> Vec<Span<'static>> {
    let text = content.strip_prefix('!').unwrap_or(content);
    let Some((label, url)) = parse_markdown_link(text) else {
        return vec![Span::styled(
            content.to_string(),
            Style::default().fg(theme::ACCENT_STRONG),
        )];
    };
    vec![
        Span::styled(
            format!("[image: {label}]"),
            Style::default()
                .fg(theme::ACCENT_STRONG)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {url}"), Style::default().fg(theme::TEXT_SUBTLE)),
    ]
}

fn render_plain_lines(content: &str, style: Style) -> Vec<Line<'static>> {
    content
        .trim()
        .lines()
        .map(|line| Line::from(Span::styled(line.to_string(), style)))
        .collect::<Vec<_>>()
}

fn compact_plain_text_lines(lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut previous_blank = false;
    for line in trim_empty_edge_lines(lines) {
        let blank = line_is_blank(&line);
        if blank && previous_blank {
            continue;
        }
        previous_blank = blank;
        out.push(line);
    }
    out
}

fn trim_empty_edge_lines(lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    let start = lines
        .iter()
        .position(|line| !line_is_blank(line))
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|line| !line_is_blank(line))
        .map(|index| index + 1)
        .unwrap_or(start);
    lines[start..end].to_vec()
}

fn line_is_blank(line: &Line<'static>) -> bool {
    line.spans.iter().all(|span| span.content.trim().is_empty())
}

fn split_spans_by_newline(spans: Vec<Span<'static>>) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut current = Vec::new();
    for span in spans {
        let style = span.style;
        let value = span.content.to_string();
        let parts = value.split('\n').collect::<Vec<_>>();
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                lines.push(Line::from(std::mem::take(&mut current)));
            }
            if !part.is_empty() {
                current.push(Span::styled((*part).to_string(), style));
            }
        }
    }
    lines.push(Line::from(current));
    lines
}

fn split_ordered_marker(content: &str) -> (String, String) {
    let trimmed = content.trim_start();
    let Some(dot) = trimmed.find('.') else {
        return ("1. ".to_string(), trimmed.to_string());
    };
    if trimmed[..dot].chars().all(|ch| ch.is_ascii_digit()) {
        let text = trimmed
            .get(dot + 1..)
            .unwrap_or("")
            .trim_start()
            .to_string();
        (format!("{}. ", &trimmed[..dot]), text)
    } else {
        ("1. ".to_string(), trimmed.to_string())
    }
}

fn strip_unordered_marker(content: &str) -> String {
    let trimmed = content.trim_start();
    for marker in ["- ", "* ", "+ "] {
        if let Some(value) = trimmed.strip_prefix(marker) {
            return value.to_string();
        }
    }
    trimmed.to_string()
}

fn strip_block_quote_marker(content: &str) -> String {
    content
        .lines()
        .map(|line| {
            line.trim_start()
                .strip_prefix('>')
                .map(str::trim_start)
                .unwrap_or(line)
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_table_separator(line: &str) -> bool {
    line.trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().replace(':', ""))
        .all(|cell| !cell.is_empty() && cell.chars().all(|ch| ch == '-'))
}

fn parse_markdown_link(content: &str) -> Option<(String, String)> {
    let close_label = content.find("](")?;
    let label = content
        .strip_prefix('[')?
        .get(..close_label - 1)?
        .to_string();
    let url_start = close_label + 2;
    let url_end = content[url_start..].find(')')? + url_start;
    Some((label, content[url_start..url_end].to_string()))
}

fn strip_pair(content: &str, delimiter: &str) -> Option<String> {
    content
        .strip_prefix(delimiter)
        .and_then(|value| value.strip_suffix(delimiter))
        .map(ToString::to_string)
}

fn strip_latex_block_delimiters(content: &str) -> String {
    let trimmed = content.trim();
    if let Some(value) = strip_pair(trimmed, "$$") {
        return value.trim().to_string();
    }
    if trimmed.starts_with("\\[") && trimmed.ends_with("\\]") {
        return trimmed[2..trimmed.len().saturating_sub(2)]
            .trim()
            .to_string();
    }
    trimmed.to_string()
}

fn strip_inline_latex_delimiters(content: &str) -> String {
    if let Some(value) = strip_pair(content, "$") {
        return value;
    }
    if content.starts_with("\\(") && content.ends_with("\\)") {
        return content[2..content.len().saturating_sub(2)].to_string();
    }
    content.to_string()
}

#[cfg(test)]
mod tests {
    use super::render_tool_call_part;
    use super::*;
    use crate::tui::fold::TranscriptFoldState;
    use operit_util::streamnative::NativeMarkdownStreamOperators::NativeMarkdownStreamOperators;

    /// Package proxy scripts preserve quotes, backslashes, entities, and final newlines.
    #[test]
    fn proxy_json_parameters_preserve_script_text() {
        let content = "print(\"&lt;tag&gt; \\\"quoted\\\"\")  \n\n";
        let payload = serde_json::json!({"path": "/tmp/demo.py", "content": content}).to_string();
        for name in ["package_proxy"] {
            let escaped = payload.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            let markup = format!("<param name=\"tool_name\">files:write</param><param name=\"params\">{escaped}</param>");
            let (target, params) = normalize_tool_display_for_strict_proxy(name, &extract_param_pairs(&markup));
            assert_eq!(target, "files:write");
            let params = params.into_iter().collect::<std::collections::BTreeMap<_, _>>();
            assert_eq!(params["path"], "/tmp/demo.py");
            assert_eq!(params["content"], content);
        }
    }

    /// Covers wait calls in both pending and completed transcript rows.
    #[test]
    fn renders_package_wait_in_all_tool_rows() {
        let wait_params = vec![("execution_id".to_string(), "execution-test".to_string())];
        for (name, params) in [
            ("package_wait", &wait_params),
            ("\n package_wait \r\n", &wait_params),
        ] {
            let lines = render_tool_call_part(name, params, 120);
            assert_eq!(lines.len(), 1);
            let text = lines[0].to_string();
            assert!(text.starts_with("→ package_wait "), "{text}");
            assert!(text.contains("execution_id=execution-test"), "{text}");
            for (success, status) in [(true, "✓"), (false, "×")] {
                let text =
                    render_merged_tool_call_result_line(name, params, success, 120).to_string();
                assert!(text.starts_with("→ package_wait "), "{text}");
                assert!(text.contains("execution_id=execution-test"), "{text}");
                assert!(text.ends_with(status), "{text}");
            }
        }
    }

    /// Keeps unrecognized names visible independently of the execution result.
    #[test]
    fn renders_unknown_tool_in_pending_and_failed_rows() {
        let name = "list_fileslist_files";
        let lines = render_tool_call_part(name, &[], 80);
        assert_eq!(lines[0].to_string(), "? list_fileslist_files");
        let failed = render_merged_tool_call_result_line(name, &[], false, 80);
        assert_eq!(failed.to_string(), "? list_fileslist_files ×");
    }

    /// Ensures every canonical built-in can render tool rows.
    #[test]
    fn renders_complete_builtin_tool_catalog() {
        for tool in BuiltinToolName::ALL {
            let name = tool.as_str();
            let lines = render_tool_call_part(name, &[], 120);
            assert_eq!(lines.len(), 1, "{name}");
            assert!(lines[0].to_string().contains(name), "{name}");
            let completed = render_merged_tool_call_result_line(name, &[], true, 120);
            assert!(completed.to_string().ends_with('✓'), "{name}");
        }
    }

    /// Verifies that a generated switch_core tool card renders successfully.
    #[test]
    fn renders_switch_core_tool_call() {
        let params = vec![("node_id".to_string(), "core-test".to_string())];
        let lines = render_tool_call_part("switch_core", &params, 80);
        assert_eq!(lines.len(), 1);
    }

    /// Verifies that transport whitespace does not change the generated tool classification.
    #[test]
    fn trims_switch_core_tool_name_before_classification() {
        let params = vec![("node_id".to_string(), "core-test".to_string())];
        let lines = render_tool_call_part("\n switch_core \r\n", &params, 80);
        assert_eq!(lines.len(), 1);
    }

    /// An expanded group is one click target down to its last body line, and a
    /// nested tool row inside it keeps its own later hit so clicking that row
    /// toggles the row rather than collapsing the group.
    #[test]
    fn expanded_group_body_records_hits_and_nested_rows_win() {
        let markup = concat!(
            "<tool name=\"read_file\" call_id=\"a\"><param name=\"path\">a.txt</param></tool>",
            "<tool_result name=\"read_file\" status=\"success\"><content>ok</content></tool_result>",
            "<tool name=\"list_files\" call_id=\"b\"><param name=\"path\">.</param></tool>",
            "<tool_result name=\"list_files\" status=\"success\"><content>ok2</content></tool_result>",
        );
        let nodes = markup.nativeMarkdownSplitByBlock();
        let mut fold_state = TranscriptFoldState::default();
        fold_state.set_user_expanded(7, "tools-only-0", true);
        let context = FoldRenderContext {
            message_timestamp: 7,
            is_streaming: false,
            fold_state: &fold_state,
            thinking_line: None,
        };

        let rendered = render_fold_group(
            &nodes,
            0,
            nodes.len() - 1,
            "tools-only-0",
            60,
            TuiLanguage::English.text(),
            Some(&context),
        );

        let line_text = |line: &Line<'static>| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        };
        let nested_line = rendered
            .lines
            .iter()
            .position(|line| line_text(line).contains("list_files"))
            .expect("the second tool row must render inside the expanded group");
        assert!(
            rendered.hits.len() > 2,
            "every line of the expanded group must be clickable, hits={:?}",
            rendered
                .hits
                .iter()
                .map(|hit| (hit.line_index, hit.target.stable_key.as_str()))
                .collect::<Vec<_>>()
        );
        assert!(
            rendered
                .hits
                .iter()
                .any(|hit| hit.line_index == nested_line && hit.target.stable_key == "tools-only-0"),
            "the group must cover its body lines"
        );
        let innermost = rendered
            .hits
            .iter()
            .rev()
            .find(|hit| hit.line_index == nested_line)
            .expect("the nested row must record a hit");
        assert!(
            innermost.target.stable_key.starts_with("merged-tool-"),
            "the innermost hit must be the nested tool row, got {}",
            innermost.target.stable_key
        );
    }
}
