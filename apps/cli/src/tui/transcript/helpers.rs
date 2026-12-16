use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Clear;
use ratatui::Frame;
use std::collections::{HashMap, HashSet};

use operit_model::ChatMessage::ChatMessage;
use operit_model::InputProcessingState::InputProcessingState;
use operit_util::ChatMarkupRegex::{attr_value, tag_ranges, ChatMarkupRegex};

use super::empty_state::render_blue_cat_lines;
use super::fold::{FoldRenderContext, FoldedLines, TranscriptFoldState};
use super::i18n::TuiText;
use super::markdown::{render_markdown_lines_folded, render_message_parts};
use super::selection::mark_soft_wrap_continuation;
use super::theme;
use super::typewriter::TypewriterState;

pub(super) fn render_message_lines(
    messages: &[ChatMessage],
    content_width: usize,
    is_loading: bool,
    input_state: &InputProcessingState,
    thinking_line: &Line<'static>,
    typewriter_state: &mut TypewriterState,
    text: TuiText,
) -> Vec<Line<'static>> {
    let fold_state = TranscriptFoldState::default();
    render_message_lines_folded(
        messages,
        content_width,
        is_loading,
        input_state,
        thinking_line,
        typewriter_state,
        &fold_state,
        text,
    )
    .lines
}

/// Renders transcript messages together with clickable fold hit regions.
pub(super) fn render_message_lines_folded(
    messages: &[ChatMessage],
    content_width: usize,
    is_loading: bool,
    input_state: &InputProcessingState,
    thinking_line: &Line<'static>,
    typewriter_state: &mut TypewriterState,
    fold_state: &TranscriptFoldState,
    text: TuiText,
) -> FoldedLines {
    if messages.is_empty() {
        return FoldedLines {
            lines: render_blue_cat_lines(content_width, text),
            hits: Vec::new(),
            xml: Vec::new(),
        };
    }

    let active_message_timestamps = messages
        .iter()
        .map(|message| message.timestamp)
        .collect::<HashSet<_>>();
    typewriter_state.retain_messages(&active_message_timestamps);

    let mut output = FoldedLines::default();
    for (index, message) in messages.iter().enumerate() {
        if !output.lines.is_empty() {
            output.lines.push(Line::from(""));
        }
        output.extend(render_transcript_message_lines_with_cache(
            message,
            index,
            messages.len(),
            content_width,
            is_loading,
            thinking_line,
            typewriter_state,
            fold_state,
            text,
        ));
    }
    if is_loading && matches!(messages.last(), Some(message) if message.sender == "user") {
        if !output.lines.is_empty() {
            output.lines.push(Line::from(""));
        }
        output.lines.extend(render_loading_ai_placeholder_lines(
            content_width,
            thinking_line,
        ));
    }
    output
        .lines
        .extend(render_input_error_lines(input_state, text));
    output
}

pub(super) fn render_transcript_message_lines_with_cache(
    message: &ChatMessage,
    index: usize,
    messages_len: usize,
    content_width: usize,
    is_loading: bool,
    thinking_line: &Line<'static>,
    typewriter_state: &mut TypewriterState,
    fold_state: &TranscriptFoldState,
    text: TuiText,
) -> FoldedLines {
    if message.sender == "switch" {
        return FoldedLines {
            lines: vec![switch_marker(message, content_width)],
            ..FoldedLines::default()
        };
    }
    let role = message.roleName.trim();
    let sender = message_header_label(message.sender.as_str(), role);
    let color = message_header_color(message.sender.as_str());
    let block_style = message_block_style(message.sender.as_str());
    let message_layout = message_layout(message.sender.as_str(), content_width);
    let message_content_width = message_layout.content_width;
    let mut meta = String::new();
    if !message.provider.trim().is_empty() {
        meta.push_str(&message.provider);
    }
    if !message.modelName.trim().is_empty() {
        if !meta.is_empty() {
            meta.push_str(" / ");
        }
        meta.push_str(&message.modelName);
    }
    let header_spans = if meta.is_empty() {
        vec![Span::styled(
            sender,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )]
    } else {
        vec![
            Span::styled(
                format!("{sender} "),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(meta, Style::default().fg(theme::TEXT_MUTED)),
        ]
    };
    let mut output = FoldedLines::default();
    if message.sender == "user" {
        append_user_message_card(
            &mut output.lines,
            header_spans,
            &message.displayText(),
            content_width,
            text,
        );
        return output;
    }
    output.lines.push(style_message_line(
        Line::from(header_spans),
        message.sender.as_str(),
        block_style,
        message_layout,
    ));
    let is_streaming_message =
        is_streaming_message_for_tui(message, index, messages_len, is_loading);
    if message.parts.iter().all(|part| part.content.is_empty() && part.toolName.is_none()) {
        if is_streaming_message {
            output.lines.push(style_message_line(
                thinking_line.clone(),
                message.sender.as_str(),
                block_style,
                message_layout,
            ));
        } else {
            output.lines.push(style_message_line(
                Line::from(""),
                message.sender.as_str(),
                block_style,
                message_layout,
            ));
        }
        return output;
    }
    let fold = FoldRenderContext {
        message_timestamp: message.timestamp,
        is_streaming: is_streaming_message,
        fold_state,
        thinking_line: Some(thinking_line),
    };
    let mut folded =
        render_message_parts(&message.parts, message_content_width, text, &fold);
    folded = wrap_folded_lines(folded, message_content_width);
    for line in &mut folded.lines {
        *line = style_message_line(
            std::mem::replace(line, Line::from("")),
            message.sender.as_str(),
            block_style,
            message_layout,
        );
    }
    output.extend(folded);
    let _ = typewriter_state;
    output
}

/// Centers a quiet device transition without producing a speaker header or Markdown block.
fn switch_marker(message: &ChatMessage, width: usize) -> Line<'static> {
    let mut spans = Vec::new();
    let label_width = width.saturating_sub(3) / 2;
    for part in &message.parts {
        let (content, color) = match part.partId.as_str() {
            "direction" => (part.content.clone(), theme::ACCENT),
            "to" => (truncate_display_columns(&part.content, label_width), theme::ACCENT_STRONG),
            _ => (truncate_display_columns(&part.content, label_width), theme::TEXT_MUTED),
        };
        spans.push(Span::styled(content, Style::default().fg(color)));
    }
    let used: usize = spans.iter().map(|span| display_width(&span.content)).sum();
    let margin = width.saturating_sub(used) / 2;
    let rule = "─".repeat(margin.saturating_sub(1).min(8));
    let border = Style::default().fg(theme::BORDER);
    if margin > 0 {
        let padding = " ".repeat(margin - display_width(&rule) - 1);
        spans.insert(0, Span::styled(format!("{padding}{rule} "), border));
        spans.push(Span::styled(format!(" {rule}"), border));
    }
    Line::from(spans)
}

pub(super) fn render_loading_ai_placeholder_lines(
    content_width: usize,
    thinking_line: &Line<'static>,
) -> Vec<Line<'static>> {
    let block_style = message_block_style("ai");
    vec![
        style_message_line(
            Line::from(Span::styled(
                "Operit",
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            )),
            "ai",
            block_style,
            message_layout("ai", content_width),
        ),
        style_message_line(
            thinking_line.clone(),
            "ai",
            block_style,
            message_layout("ai", content_width),
        ),
        Line::from(""),
    ]
}

pub(super) fn render_input_error_lines(
    input_state: &InputProcessingState,
    text: TuiText,
) -> Vec<Line<'static>> {
    match input_state {
        InputProcessingState::Error { message } => vec![Line::from(vec![
            Span::styled(
                text.error_prefix(),
                Style::default()
                    .fg(theme::ERROR)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(message.clone(), Style::default().fg(theme::ERROR_DIM)),
        ])],
        _ => Vec::new(),
    }
}

pub(super) fn is_streaming_message_for_tui(
    message: &ChatMessage,
    index: usize,
    messages_len: usize,
    is_loading: bool,
) -> bool {
    message.sender == "ai" && is_loading && index + 1 == messages_len
}

fn message_header_label(sender: &str, role: &str) -> String {
    match sender {
        "user" => "Prompt".to_string(),
        "ai" if role.is_empty() => "Operit".to_string(),
        _ if role.is_empty() => sender.to_string(),
        _ => role.to_string(),
    }
}

fn message_header_color(sender: &str) -> Color {
    match sender {
        "user" => theme::TEXT_MUTED,
        "ai" => theme::ACCENT,
        _ => theme::ACCENT_STRONG,
    }
}

fn message_block_style(sender: &str) -> Style {
    match sender {
        "user" => Style::default().bg(theme::USER_CARD_BG),
        _ => Style::default(),
    }
}

#[derive(Clone, Copy)]
struct MessageLayout {
    outer_indent: usize,
    inner_padding: usize,
    block_width: usize,
    content_width: usize,
}

fn message_layout(sender: &str, available_width: usize) -> MessageLayout {
    match sender {
        "user" => {
            let outer_indent = 2usize.min(available_width);
            let block_width = available_width
                .saturating_sub(outer_indent.saturating_mul(2))
                .max(1);
            let inner_padding = 2usize.min(block_width.saturating_sub(1));
            let content_width = block_width
                .saturating_sub(inner_padding.saturating_mul(2))
                .max(1);
            MessageLayout {
                outer_indent,
                inner_padding,
                block_width,
                content_width,
            }
        }
        _ => {
            let outer_indent = 2usize.min(available_width);
            let content_width = available_width
                .saturating_sub(outer_indent.saturating_mul(2))
                .max(1);
            MessageLayout {
                outer_indent,
                inner_padding: 0,
                block_width: content_width,
                content_width,
            }
        }
    }
}

fn style_message_line(
    mut line: Line<'static>,
    _sender: &str,
    block_style: Style,
    layout: MessageLayout,
) -> Line<'static> {
    let outer_indent = " ".repeat(layout.outer_indent);
    if !outer_indent.is_empty() {
        line.spans.insert(0, Span::raw(outer_indent));
    }
    line.style = block_style;
    line
}

fn append_user_message_card(
    lines: &mut Vec<Line<'static>>,
    header_spans: Vec<Span<'static>>,
    content: &str,
    available_width: usize,
    text: TuiText,
) {
    let layout = message_layout("user", available_width);
    let block_style = message_block_style("user");
    let parsed = parse_user_message_content(content);
    if !parsed.trailing_attachments.is_empty() {
        for line in render_attachment_chip_lines(&parsed.trailing_attachments, layout, text) {
            lines.push(line);
        }
    }
    lines.push(style_user_card_line(Line::from(""), block_style, layout));
    lines.push(style_user_card_line(
        Line::from(header_spans),
        block_style,
        layout,
    ));

    let mut rendered_lines =
        render_markdown_lines_folded(&parsed.processed_text, layout.content_width, text, None)
            .lines;
    trim_blank_edge_lines(&mut rendered_lines);
    if rendered_lines.is_empty() {
        rendered_lines.push(Line::from(""));
    }
    for line in wrap_message_lines(rendered_lines, layout.content_width) {
        lines.push(style_user_card_line(line, block_style, layout));
    }
    lines.push(style_user_card_line(Line::from(""), block_style, layout));
}

#[derive(Clone, Debug)]
struct UserMessageParseResult {
    processed_text: String,
    trailing_attachments: Vec<UserAttachmentData>,
}

#[derive(Clone, Debug)]
struct UserAttachmentData {
    file_name: String,
    mime_type: String,
    file_size: i64,
}

fn parse_user_message_content(content: &str) -> UserMessageParseResult {
    let mut cleaned_content = remove_tag_blocks(content, "memory").trim().to_string();
    cleaned_content = remove_proxy_sender_tag(&cleaned_content).trim().to_string();
    cleaned_content = remove_tag_blocks(&cleaned_content, "reply_to")
        .trim()
        .to_string();

    let mut trailing_attachments = Vec::new();
    let workspace_ranges = ChatMarkupRegex::workspace_attachment_ranges(&cleaned_content);
    if let Some((start, end)) = workspace_ranges.first().copied() {
        trailing_attachments.push(UserAttachmentData {
            file_name: "工作区状态".to_string(),
            mime_type: "application/vnd.workspace-context+xml".to_string(),
            file_size: (end - start) as i64,
        });
        cleaned_content.replace_range(start..end, "");
        cleaned_content = cleaned_content.trim().to_string();
    }

    let attachment_ranges = ChatMarkupRegex::attachment_ranges(&cleaned_content);
    if attachment_ranges.is_empty() {
        return UserMessageParseResult {
            processed_text: cleaned_content,
            trailing_attachments,
        };
    }

    let mut attachment_matches = Vec::new();
    for (start, end) in attachment_ranges {
        let raw = &cleaned_content[start..end];
        let file_name = attr_value(raw, "filename").unwrap_or_else(String::new);
        let mime_type = attr_value(raw, "type").unwrap_or_else(String::new);
        let file_size = attr_value(raw, "size")
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0);
        attachment_matches.push((
            start,
            end,
            UserAttachmentData {
                file_name,
                mime_type,
                file_size,
            },
        ));
    }

    let mut trailing_indices = HashSet::new();
    if let Some((last_start, last_end, _)) = attachment_matches.last() {
        if cleaned_content[*last_end..].trim().is_empty() {
            trailing_indices.insert(attachment_matches.len() - 1);
            for index in (0..attachment_matches.len() - 1).rev() {
                let (_, current_end, _) = attachment_matches[index];
                let (next_start, _, _) = attachment_matches[index + 1];
                if cleaned_content[current_end..next_start].trim().is_empty() {
                    trailing_indices.insert(index);
                } else {
                    break;
                }
            }
        } else {
            let _ = last_start;
        }
    }

    let first_trailing_index = trailing_indices.iter().min().copied();
    let mut message_text = String::new();
    let mut last_index = 0usize;
    let mut parsed_trailing = Vec::new();
    for (index, (start, end, attachment)) in attachment_matches.into_iter().enumerate() {
        let is_trailing = trailing_indices.contains(&index)
            || (attachment.mime_type == "text/json"
                && attachment.file_name == "screen_content.json");
        if start > last_index {
            let text_before = &cleaned_content[last_index..start];
            if !is_trailing || Some(index) == first_trailing_index {
                message_text.push_str(text_before);
            }
        }
        if is_trailing {
            parsed_trailing.push(attachment);
        } else {
            message_text.push('@');
            message_text.push_str(&attachment.file_name);
        }
        last_index = end;
    }
    if last_index < cleaned_content.len() {
        message_text.push_str(&cleaned_content[last_index..]);
    }

    trailing_attachments.extend(parsed_trailing);
    UserMessageParseResult {
        processed_text: message_text.trim().to_string(),
        trailing_attachments,
    }
}

fn remove_tag_blocks(content: &str, tag_name: &str) -> String {
    let mut ranges = tag_ranges(content, tag_name);
    ranges.sort_by_key(|range| range.0);
    remove_ranges(content, &ranges)
}

fn remove_proxy_sender_tag(content: &str) -> String {
    let Some(start) = content.to_ascii_lowercase().find("<proxy_sender") else {
        return content.to_string();
    };
    let Some(relative_end) = content[start..].find("/>") else {
        return content.to_string();
    };
    let end = start + relative_end + 2;
    remove_ranges(content, &[(start, end)])
}

fn remove_ranges(content: &str, ranges: &[(usize, usize)]) -> String {
    if ranges.is_empty() {
        return content.to_string();
    }
    let mut output = String::new();
    let mut last_index = 0usize;
    for (start, end) in ranges.iter().copied() {
        if start > last_index {
            output.push_str(&content[last_index..start]);
        }
        last_index = end;
    }
    if last_index < content.len() {
        output.push_str(&content[last_index..]);
    }
    output
}

fn render_attachment_chip_lines(
    attachments: &[UserAttachmentData],
    layout: MessageLayout,
    text: TuiText,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut spans = Vec::new();
    let mut current_width = 0usize;
    let content_width = layout.content_width.max(1);
    for attachment in attachments {
        let label = attachment_display_label(attachment, text);
        let chip = format!("[{}]", label);
        let chip_width = display_width(&chip);
        let separator_width = if spans.is_empty() { 0 } else { 1 };
        if !spans.is_empty() && current_width + separator_width + chip_width > content_width {
            lines.push(left_aligned_attachment_line(
                std::mem::take(&mut spans),
                layout,
            ));
            current_width = 0;
        }
        if !spans.is_empty() {
            spans.push(Span::raw(" "));
            current_width += 1;
        }
        spans.push(Span::styled(
            chip,
            Style::default()
                .fg(theme::TEXT)
                .bg(theme::USER_CARD_BG)
                .add_modifier(Modifier::BOLD),
        ));
        current_width += chip_width;
    }
    if !spans.is_empty() {
        lines.push(left_aligned_attachment_line(spans, layout));
    }
    lines
}

fn left_aligned_attachment_line(
    mut spans: Vec<Span<'static>>,
    layout: MessageLayout,
) -> Line<'static> {
    let padding = layout.outer_indent;
    if padding > 0 {
        spans.insert(0, Span::raw(" ".repeat(padding)));
    }
    Line::from(spans)
}

fn attachment_display_label(attachment: &UserAttachmentData, text: TuiText) -> String {
    if attachment.mime_type == "text/json" && attachment.file_name == "screen_content.json" {
        text.screen_content_label().to_string()
    } else if attachment.mime_type == "application/vnd.workspace-context+xml" {
        text.workspace_state_label().to_string()
    } else if attachment.file_size > 0 {
        format!(
            "{} {}",
            attachment.file_name,
            format_file_size(attachment.file_size)
        )
    } else {
        attachment.file_name.clone()
    }
}

fn format_file_size(size: i64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1}MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        format!("{:.1}KB", size as f64 / 1024.0)
    } else {
        format!("{}B", size)
    }
}

fn style_user_card_line(
    line: Line<'static>,
    block_style: Style,
    layout: MessageLayout,
) -> Line<'static> {
    let mut spans = Vec::new();
    if layout.outer_indent > 0 {
        spans.push(Span::raw(" ".repeat(layout.outer_indent)));
    }
    if layout.inner_padding > 0 {
        spans.push(Span::styled(" ".repeat(layout.inner_padding), block_style));
    }
    spans.extend(
        line.spans
            .into_iter()
            .map(|span| span.patch_style(block_style)),
    );
    if layout.inner_padding > 0 {
        spans.push(Span::styled(" ".repeat(layout.inner_padding), block_style));
    }
    let visible_width = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum::<usize>();
    let target_width = layout.outer_indent + layout.block_width;
    if visible_width < target_width {
        spans.push(Span::styled(
            " ".repeat(target_width - visible_width),
            block_style,
        ));
    }
    Line::from(spans)
}

/// Wraps folded transcript lines while remapping clickable fold hits.
fn wrap_folded_lines(block: FoldedLines, width: usize) -> FoldedLines {
    let width = width.max(1);
    let mut wrapped_lines = Vec::new();
    let mut wrapped_hits = Vec::new();
    let mut boundaries = vec![0];
    let mut hits_by_line: HashMap<usize, Vec<super::fold::FoldTarget>> = HashMap::new();
    for hit in block.hits {
        hits_by_line
            .entry(hit.line_index)
            .or_default()
            .push(hit.target);
    }
    for (index, line) in block.lines.into_iter().enumerate() {
        let start = wrapped_lines.len();
        wrapped_lines.extend(wrap_message_lines(vec![line], width));
        let end = wrapped_lines.len();
        boundaries.push(end);
        if let Some(targets) = hits_by_line.remove(&index) {
            for target in targets {
                for line_index in start..end {
                    wrapped_hits.push(super::fold::TranscriptFoldHit {
                        line_index,
                        target: target.clone(),
                    });
                }
            }
        }
    }
    FoldedLines {
        xml: block
            .xml
            .into_iter()
            .map(|mut slot| {
                slot.lines = boundaries[slot.lines.start]..boundaries[slot.lines.end];
                slot
            })
            .collect(),
        lines: wrapped_lines,
        hits: wrapped_hits,
    }
}

/// Recognizes the fold-body gutter span emitted by `indent_lines`
/// (markdown.rs): leading spaces, the vertical rule, and a trailing space.
pub(super) fn is_fold_gutter_span(span: &Span<'_>) -> bool {
    let content = span.content.as_ref();
    match content.strip_suffix("│ ") {
        Some(prefix) => prefix.chars().all(|ch| ch == ' '),
        None => false,
    }
}

/// Splits a leading fold gutter off so every wrapped row can carry the rule.
fn split_leading_fold_gutter(
    spans: Vec<Span<'static>>,
) -> (Option<Span<'static>>, Vec<Span<'static>>) {
    match spans.first() {
        Some(span) if is_fold_gutter_span(span) => {
            let mut iter = spans.into_iter();
            let gutter = iter.next().expect("first span checked");
            (Some(gutter), iter.collect())
        }
        _ => (None, spans),
    }
}

fn wrap_message_lines(lines: Vec<Line<'static>>, width: usize) -> Vec<Line<'static>> {
    let width = width.max(1);
    let mut wrapped = Vec::new();
    for line in lines {
        let (gutter, body_spans) = split_leading_fold_gutter(line.spans);
        // The gutter is re-attached to every wrapped row, so the body wraps
        // at the width that remains next to the rule and continuation rows
        // stay aligned under the first row's text.
        let body_width = width
            .saturating_sub(
                gutter
                    .as_ref()
                    .map(|span| display_width(span.content.as_ref()))
                    .unwrap_or(0),
            )
            .max(1);
        let mut current = Vec::new();
        let mut current_width = 0usize;
        let mut emitted_count = 0usize;
        for span in body_spans {
            let style = span.style;
            let mut text = String::new();
            for ch in span.content.chars() {
                let ch_width = char_display_width(ch);
                if current_width > 0 && current_width + ch_width > body_width {
                    push_wrapped_span(&mut current, &mut text, style);
                    push_wrapped_line(&mut wrapped, &mut current, &mut emitted_count, &gutter);
                    current_width = 0;
                }
                text.push(ch);
                current_width += ch_width;
                if current_width >= body_width {
                    push_wrapped_span(&mut current, &mut text, style);
                    push_wrapped_line(&mut wrapped, &mut current, &mut emitted_count, &gutter);
                    current_width = 0;
                }
            }
            push_wrapped_span(&mut current, &mut text, style);
        }
        if !current.is_empty() {
            push_wrapped_line(&mut wrapped, &mut current, &mut emitted_count, &gutter);
        } else if emitted_count == 0 {
            let mut line = Line::from("");
            if let Some(gutter) = &gutter {
                line.spans.insert(0, gutter.clone());
            }
            wrapped.push(line);
        }
    }
    wrapped
}

fn push_wrapped_line(
    wrapped: &mut Vec<Line<'static>>,
    current: &mut Vec<Span<'static>>,
    emitted_count: &mut usize,
    gutter: &Option<Span<'static>>,
) {
    let mut line = Line::from(std::mem::take(current));
    if let Some(gutter) = gutter {
        line.spans.insert(0, gutter.clone());
    }
    if *emitted_count > 0 {
        mark_soft_wrap_continuation(&mut line);
    }
    wrapped.push(line);
    *emitted_count += 1;
}

fn push_wrapped_span(current: &mut Vec<Span<'static>>, text: &mut String, style: Style) {
    if !text.is_empty() {
        current.push(Span::styled(std::mem::take(text), style));
    }
}

fn trim_blank_edge_lines(lines: &mut Vec<Line<'static>>) {
    let start = lines
        .iter()
        .position(|line| !line_is_blank(line))
        .unwrap_or(lines.len());
    if start > 0 {
        lines.drain(0..start);
    }
    let end = lines
        .iter()
        .rposition(|line| !line_is_blank(line))
        .map(|index| index + 1)
        .unwrap_or(0);
    lines.truncate(end);
}

fn line_is_blank(line: &Line<'_>) -> bool {
    line.spans.iter().all(|span| span.content.trim().is_empty())
}

pub(super) fn transcript_max_scroll(lines: &[Line<'_>], area: Rect) -> u16 {
    let content_lines = lines.len() as u16;
    let viewport = area.height.saturating_sub(2);
    content_lines.saturating_sub(viewport)
}

/// Resolves the transcript offset for one frame from the reader's intent.
///
/// Following pins the viewport to the newest line; a reader who scrolled into
/// history keeps their offset while lines are appended below, because only a
/// transcript that shrinks under them pulls them back to the newest line.
pub(super) fn resolve_transcript_scroll(follow: bool, scroll: u16, max_scroll: u16) -> (u16, bool) {
    if follow {
        (max_scroll, true)
    } else if scroll > max_scroll {
        (max_scroll, true)
    } else {
        (scroll, false)
    }
}

pub(super) fn display_width(value: &str) -> usize {
    value.chars().map(char_display_width).sum()
}

/// Clips a transcript label to terminal cells without splitting a wide glyph.
pub(super) fn truncate_display_columns(value: &str, max_width: usize) -> String {
    if display_width(value) <= max_width { return value.to_string(); }
    let marker = "...";
    if max_width <= marker.len() { return marker[..max_width].to_string(); }
    let count = cell_column_to_char_index(value, max_width - marker.len());
    let mut output = value.chars().take(count).collect::<String>();
    output.push_str(marker);
    output
}

/// Converts a terminal cell column within `text` to a char index, rounding
/// down to the wide character that spans the cell.
pub(super) fn cell_column_to_char_index(text: &str, cell_column: usize) -> usize {
    let mut width = 0usize;
    for (index, ch) in text.chars().enumerate() {
        let char_width = char_display_width(ch);
        if width + char_width > cell_column {
            return index;
        }
        width += char_width;
    }
    text.chars().count()
}

/// Converts a char index within `text` to the terminal cell column where
/// that char starts — the inverse of `cell_column_to_char_index`, CJK
/// double-width cells included.
pub(super) fn char_index_to_cell_column(text: &str, char_index: usize) -> usize {
    text.chars().take(char_index).map(char_display_width).sum()
}

pub(super) fn char_display_width(ch: char) -> usize {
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

pub(super) fn short_chat_label(chat_id: &str) -> String {
    chat_id.chars().take(8).collect()
}

pub(super) fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

/// Clears a floating popup area and drops any wide glyph rooted on the cell
/// left of its left border. The transcript paints CJK glyphs across the full
/// terminal width and the frame diff only resends changed cells, so a glyph
/// whose right half falls on the border column would otherwise survive on
/// screen and swallow the resent border cell: a terminal cannot repaint half
/// of a wide glyph (ASCII is replaced cleanly, which is why only Chinese
/// broke the border). Dropping the straddling character — its right half is
/// behind the popup anyway — keeps that cell changing so the terminal tears
/// the glyph down, and because the drop is conditional the underlying text
/// still runs flush against the border everywhere else. Glyphs rooted
/// further left keep their right half outside the popup and render untouched.
pub(super) fn clear_popup_area(frame: &mut Frame, popup: Rect) {
    frame.render_widget(Clear, popup);
    if popup.x == 0 {
        return;
    }
    let buffer = frame.buffer_mut();
    for y in popup.top()..popup.bottom() {
        let cell = &mut buffer[(popup.x - 1, y)];
        if display_width(cell.symbol()) > 1 {
            cell.set_symbol(" ");
            cell.set_style(Style::default());
        }
    }
}

pub(super) fn char_to_byte_index(value: &str, char_index: usize) -> usize {
    match value.char_indices().nth(char_index) {
        Some((index, _)) => index,
        None => value.len(),
    }
}

pub(super) fn wrap_approx_lines(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let raw_lines = text.split('\n').collect::<Vec<_>>();
    for (raw_index, raw_line) in raw_lines.iter().enumerate() {
        let is_last_raw_line = raw_index + 1 == raw_lines.len();
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut width_count = 0usize;
        for ch in raw_line.chars() {
            let char_width = char_display_width(ch);
            if width_count > 0 && width_count + char_width > width {
                lines.push(current);
                current = String::new();
                width_count = 0;
            }
            current.push(ch);
            width_count += char_width;
            if width_count >= width {
                lines.push(current);
                current = String::new();
                width_count = 0;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        } else if is_last_raw_line && width_count == 0 {
            lines.push(String::new());
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Visual rows of `text` at `width` as `(char_start, char_end)` ranges into
/// the buffer, mirroring `wrap_approx_lines` row-for-row (including its
/// trailing row on an exact-width flush) so cursor row math matches the
/// rendered rows. An empty text yields one empty row.
pub(super) fn wrap_visual_ranges(text: &str, width: usize) -> Vec<(usize, usize)> {
    let mut rows: Vec<(usize, usize)> = Vec::new();
    let raw_lines = text.split('\n').collect::<Vec<_>>();
    let last_raw_index = raw_lines.len().saturating_sub(1);
    let mut offset = 0usize;
    for (raw_index, raw_line) in raw_lines.iter().enumerate() {
        let line_chars = raw_line.chars().count();
        if line_chars == 0 {
            rows.push((offset, offset));
        } else {
            let mut segment_start = 0usize;
            let mut width_count = 0usize;
            for (index, ch) in raw_line.chars().enumerate() {
                let char_width = char_display_width(ch);
                if width_count > 0 && width_count + char_width > width {
                    rows.push((offset + segment_start, offset + index));
                    segment_start = index;
                    width_count = 0;
                }
                width_count += char_width;
                if width_count >= width {
                    rows.push((offset + segment_start, offset + index + 1));
                    segment_start = index + 1;
                    width_count = 0;
                }
            }
            if segment_start < line_chars {
                rows.push((offset + segment_start, offset + line_chars));
            } else if raw_index == last_raw_index {
                rows.push((offset + line_chars, offset + line_chars));
            }
        }
        offset += line_chars + 1;
    }
    if rows.is_empty() {
        rows.push((0, 0));
    }
    rows
}

/// Wraps a popup key-hint line into rows that fit `width`, preferring to
/// break at the ` · ` separators between key hints so a key never separates
/// from its action; an item wider than a whole row falls back to
/// character-level breaks. Returns the exact rows to render so a popup can
/// allocate as many rows as the hint needs instead of clipping it into one
/// fixed row.
pub(super) fn wrap_hint_rows(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_string()];
    }
    let mut rows: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let mut current = String::new();
        for item in raw.split(" · ") {
            if display_width(item) > width {
                // The item cannot share a row with anything: flush what is
                // pending, then break the item character-wise.
                if !current.is_empty() {
                    rows.push(std::mem::take(&mut current));
                }
                let mut piece = String::new();
                let mut piece_width = 0usize;
                for ch in item.chars() {
                    let char_width = char_display_width(ch);
                    if piece_width > 0 && piece_width + char_width > width {
                        rows.push(std::mem::take(&mut piece));
                        piece_width = 0;
                    }
                    piece.push(ch);
                    piece_width += char_width;
                }
                current = piece;
                continue;
            }
            let candidate_width = if current.is_empty() {
                display_width(item)
            } else {
                display_width(&current) + 3 + display_width(item)
            };
            if !current.is_empty() && candidate_width > width {
                rows.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push_str(" · ");
            }
            current.push_str(item);
        }
        rows.push(current);
    }
    rows
}

pub(super) fn split_command_line(input: &str) -> Result<Vec<String>, String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote = None::<char>;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(active_quote) => {
                if ch == active_quote {
                    quote = None;
                } else if ch == '\\' && active_quote == '"' {
                    match chars.next() {
                        Some(next) => current.push(next),
                        None => current.push('\\'),
                    }
                } else {
                    current.push(ch);
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                '\\' => match chars.next() {
                    Some(next) => current.push(next),
                    None => current.push('\\'),
                },
                ch if ch.is_whitespace() => {
                    if !current.is_empty() {
                        parts.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(ch),
            },
        }
    }
    if quote.is_some() {
        return Err("unterminated quote".to_string());
    }
    if !current.is_empty() {
        parts.push(current);
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::super::i18n::TuiLanguage;
    use super::*;
    use operit_model::MessagePart::MessagePart;
    use std::collections::BTreeMap;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::text::Text;
    use ratatui::widgets::{Block, Borders, Paragraph};
    use ratatui::Terminal;

    const PREVIEW_WIDTH: u16 = 70;
    const PREVIEW_HEIGHT: u16 = 22;
    const USER_CARD_BG: Color = theme::USER_CARD_BG;

    /// Keeps both endpoints and their direction visible without exposing the stored prompts.
    #[test]
    fn switch_marker_is_a_single_compact_row() {
        let mut marker = ChatMessage::new_with_parts("switch".into(), vec![
            MessagePart::markdown("from".into(), 0, "电脑 · Windows".into()),
            MessagePart::markdown("direction".into(), 1, " → ".into()),
            MessagePart::markdown("to".into(), 2, "手机 · Android".into()),
        ]);
        marker.roleName = "system".into();
        for width in [18, 72] {
            let lines = render_message_lines(std::slice::from_ref(&marker), width, false,
                &InputProcessingState::Idle, &Line::from(""), &mut TypewriterState::default(), TuiLanguage::Chinese.text());
            assert_eq!(lines.len(), 1);
            let row = lines[0].to_string();
            assert!(display_width(&row) <= width);
            assert!(row.contains("电脑") && row.contains('→') && row.contains("手机"));
            assert!(!row.contains("system"));
            if width == 72 { assert!(row.contains("─ 电脑 · Windows → 手机 · Android ─")); }
        }
    }

    #[test]
    fn user_message_workspace_attachment_is_rendered_as_attachment_chip() {
        let parsed =
            parse_user_message_content("你好 <workspace_attachment></workspace_attachment>");

        assert_eq!(parsed.processed_text, "你好");
        assert_eq!(parsed.trailing_attachments.len(), 1);
        assert_eq!(parsed.trailing_attachments[0].file_name, "工作区状态");
        assert_eq!(
            parsed.trailing_attachments[0].mime_type,
            "application/vnd.workspace-context+xml"
        );
    }

    #[test]
    fn user_message_workspace_attachment_is_rendered_above_user_card() {
        let mut user = ChatMessage::new_with_markdown_timestamp(
            "user".to_string(),
            "你好 <workspace_attachment></workspace_attachment>".to_string(),
            1,
        );
        user.roleName = String::new();
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &[user],
            48,
            false,
            &InputProcessingState::Idle,
            &Line::from("thinking"),
            &mut typewriter_state,
            TuiLanguage::Chinese.text(),
        );
        let rendered = dump_logical_lines(&lines);

        let attachment_index = rendered.find("[工作区状态]").expect("attachment chip");
        let prompt_index = rendered.find("Prompt").expect("prompt header");
        assert!(attachment_index < prompt_index);
        assert!(!rendered.contains("<workspace_attachment"));
    }

    #[test]
    fn workspace_attachment_chip_aligns_with_user_card_background_start() {
        let layout = message_layout("user", 48);
        let block_style = message_block_style("user");
        let attachment_line = render_attachment_chip_lines(
            &[UserAttachmentData {
                file_name: "工作区状态".to_string(),
                mime_type: "application/vnd.workspace-context+xml".to_string(),
                file_size: 1,
            }],
            layout,
            TuiLanguage::Chinese.text(),
        )
        .remove(0);
        let card_line = style_user_card_line(Line::from("Prompt"), block_style, layout);

        assert_eq!(
            first_user_card_bg_column(&attachment_line),
            first_user_card_bg_column(&card_line)
        );
    }

    /// Builds a typed thinking fixture with an explicit completion state.
    fn thinking_message(body: &str, visible: &str, incomplete: bool) -> ChatMessage {
        let mut message = ChatMessage::new_with_markdown_timestamp("ai".into(), visible.into(), 1);
        let mut thinking = MessagePart::thinking("reasoning".into(), 0, body.into());
        thinking.incomplete = incomplete;
        message.parts.insert(0, thinking);
        message
    }

    #[test]
    fn ai_thinking_block_is_collapsed_in_transcript() {
        let mut ai = thinking_message("内部推理", "你好！", false);
        ai.provider = "DEEPSEEK".to_string();
        ai.modelName = "deepseek-v4-flash".to_string();
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &[ai],
            48,
            false,
            &InputProcessingState::Idle,
            &Line::from("thinking"),
            &mut typewriter_state,
            TuiLanguage::English.text(),
        );
        let rendered = dump_logical_lines(&lines);

        assert!(rendered.contains("你好"));
        assert!(rendered.contains("Thinking Process"));
        assert!(!rendered.contains("内部推理"));
        assert!(!rendered.contains("<thinking>"));
    }

    #[test]
    fn streaming_open_thinking_block_shows_thinking_content() {
        let ai = thinking_message("内部推理", "", true);
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &[ai],
            48,
            true,
            &InputProcessingState::Idle,
            &Line::from("Thinking Process"),
            &mut typewriter_state,
            TuiLanguage::English.text(),
        );
        let rendered = dump_logical_lines(&lines);

        assert!(rendered.contains("Thinking Process"));
        assert!(rendered.contains("内部推理"));
    }

    /// An expanded fold body is guttered and demoted so it reads as secondary
    /// content even without its header, and conversation prose keeps the normal
    /// text color.
    #[test]
    fn expanded_thinking_body_is_guttered_and_demoted() {
        let message = thinking_message("内部推理", "普通正文", false);
        let mut fold_state = TranscriptFoldState::default();
        fold_state.set_user_expanded(1, "think-reasoning", true);
        let mut typewriter_state = TypewriterState::default();
        let lines = render_transcript_message_lines_with_cache(
            &message,
            0,
            1,
            48,
            false,
            &Line::from("Thinking Process"),
            &mut typewriter_state,
            &fold_state,
            TuiLanguage::English.text(),
        )
        .lines;

        let body = lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.contains("内部推理")))
            .expect("the expanded thinking body must render");
        let gutter = body
            .spans
            .iter()
            .find(|span| span.content.as_ref() == "│ ")
            .expect("the fold body must carry a gutter");
        assert_eq!(gutter.style.fg, Some(theme::TEXT_SUBTLE));
        let prose = body
            .spans
            .iter()
            .find(|span| span.content.contains("内部推理"))
            .expect("body prose span");
        assert_eq!(prose.style.fg, Some(theme::FOLD_BODY_TEXT));

        let conversation = lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.contains("普通正文")))
            .expect("conversation prose must render");
        assert!(
            conversation.spans.iter().all(|span| span
                .style
                .fg
                .is_none_or(|fg| fg != theme::FOLD_BODY_TEXT)
                && span.content.as_ref() != "│ "),
            "conversation text must not pick up the fold body treatment"
        );
    }

    #[test]
    fn closed_thinking_keeps_process_title_while_message_still_streams() {
        let ai = thinking_message("内部推理", "你好", false);
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &[ai],
            48,
            true,
            &InputProcessingState::Idle,
            &Line::from("sweep-title"),
            &mut typewriter_state,
            TuiLanguage::English.text(),
        );
        let rendered = dump_logical_lines(&lines);

        assert!(rendered.contains("Thinking Process"));
        assert!(!rendered.contains("sweep-title"));
        assert!(!rendered.contains("内部推理"));
        assert!(rendered.contains("你好"));
    }

    #[test]
    fn tool_call_and_result_render_as_one_merged_row() {
        let mut ai = ChatMessage::new_with_markdown_timestamp("ai".into(), "done".into(), 1);
        ai.parts.splice(0..0, [
            MessagePart::toolCall("call".into(), 0, "a".into(), "read_file".into(), BTreeMap::from([("path".into(), "a.txt".into())])),
            MessagePart::toolResult("result".into(), 1, Some("a".into()), "read_file".into(), "success".into(), "file body".into()),
        ]);
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &[ai],
            80,
            false,
            &InputProcessingState::Idle,
            &Line::from("thinking"),
            &mut typewriter_state,
            TuiLanguage::English.text(),
        );
        let rendered = dump_logical_lines(&lines);

        assert!(rendered.contains("read_file"));
        assert!(rendered.contains("✓"));
        assert!(!rendered.contains("↳"));
        assert!(!rendered.contains("file body"));
        assert!(rendered.contains("done"));
    }

    /// Literal XML cannot become tool UI; explicit status and call IDs alone control rendering.
    #[test]
    fn semantic_transcript_does_not_infer_tools_or_errors_from_text() {
        let mut ai = ChatMessage::new_with_markdown_timestamp(
            "ai".into(),
            "<tool name=\"injected\">literal</tool>".into(),
            2,
        );
        ai.parts.extend([
            MessagePart::toolCall(
                "call".into(),
                1,
                "a".into(),
                "read_file".into(),
                BTreeMap::new(),
            ),
            MessagePart::toolResult(
                "result".into(),
                2,
                Some("different-call".into()),
                "read_file".into(),
                "success".into(),
                "<error>ordinary text</error>".into(),
            ),
        ]);
        let mut typewriter = TypewriterState::default();
        let lines = render_message_lines(
            &[ai],
            120,
            false,
            &InputProcessingState::Idle,
            &Line::from("thinking"),
            &mut typewriter,
            TuiLanguage::English.text(),
        );
        let rendered = lines.iter().flat_map(|line| line.spans.iter().map(|span| span.content.as_ref())).collect::<String>();
        assert!(rendered.contains("<tool name=\"injected\">literal</tool>"), "{rendered:?}");
        assert!(rendered.contains("↳"), "different calls must not merge");
        assert!(rendered.contains("<error>ordinary text</error>"));
        assert!(rendered.contains("✓"));
        assert!(!rendered.contains("×"));
    }

    #[test]
    fn two_tool_calls_collapse_into_one_group_header() {
        let mut ai = ChatMessage::new_with_markdown_timestamp("ai".into(), "done".into(), 2);
        ai.parts.splice(0..0, [
            MessagePart::toolCall("call-a".into(), 0, "a".into(), "read_file".into(), BTreeMap::new()),
            MessagePart::toolResult("result-a".into(), 1, Some("a".into()), "read_file".into(), "success".into(), "ok".into()),
            MessagePart::toolCall("call-b".into(), 2, "b".into(), "list_files".into(), BTreeMap::new()),
            MessagePart::toolResult("result-b".into(), 3, Some("b".into()), "list_files".into(), "success".into(), "src".into()),
        ]);
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &[ai],
            80,
            false,
            &InputProcessingState::Idle,
            &Line::from("thinking"),
            &mut typewriter_state,
            TuiLanguage::English.text(),
        );
        let rendered = dump_logical_lines(&lines);

        assert!(rendered.contains("Tool Calls (2)"));
        assert!(!rendered.contains("read_file"));
        assert!(!rendered.contains("list_files"));
        assert!(rendered.contains("done"));
    }

    #[test]
    #[ignore = "debug-only TUI preview; run with --ignored --nocapture"]
    fn tui_user_card_preview() {
        let mut user =
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "你好".to_string(), 1);
        user.roleName = String::new();

        let mut ai = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(),
            "你好！\n我是Operit，一个全能AI助手，很高兴为你服务！\n\n我可以帮你完成各种任务，比如：\n- 文件管理 - 浏览、创建、编辑、删除文件\n- 网页访问 - 查看网页内容、下载文件\n- 代码搜索 - 在项目中查找特定代码\n有什么我可以帮你的吗？"
                .to_string(),
            2,
        );
        ai.provider = "DEEPSEEK".to_string();
        ai.modelName = "deepseek-v4-flash".to_string();
        ai.outputTokens = 104;

        let messages = vec![user, ai];
        let mut typewriter_state = TypewriterState::default();
        let lines = render_message_lines(
            &messages,
            PREVIEW_WIDTH.saturating_sub(2) as usize,
            false,
            &InputProcessingState::Idle,
            &Line::from("thinking"),
            &mut typewriter_state,
            TuiLanguage::Chinese.text(),
        );

        println!("logical lines:");
        println!("{}", dump_logical_lines(&lines));

        let backend = TestBackend::new(PREVIEW_WIDTH, PREVIEW_HEIGHT);
        let mut terminal = Terminal::new(backend).expect("create test terminal");
        terminal
            .draw(|frame| {
                let paragraph = Paragraph::new(Text::from(lines))
                    .block(Block::default().title("Conversation").borders(Borders::ALL));
                frame.render_widget(paragraph, frame.area());
            })
            .expect("draw preview");

        println!("screen:");
        println!("{}", dump_buffer_screen(terminal.backend_mut().buffer()));
        println!("user-card background mask (# means user card bg):");
        println!(
            "{}",
            dump_buffer_background_mask(terminal.backend_mut().buffer())
        );
    }

    fn dump_logical_lines(lines: &[Line<'static>]) -> String {
        let mut out = String::new();
        for (index, line) in lines.iter().enumerate() {
            let content = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>();
            let has_user_bg = line
                .spans
                .iter()
                .any(|span| span.style.bg == Some(USER_CARD_BG));
            out.push_str(&format!(
                "{index:02} bg={} {:?}\n",
                if has_user_bg { "user" } else { "none" },
                content
            ));
        }
        out
    }

    fn dump_buffer_screen(buffer: &Buffer) -> String {
        dump_buffer(buffer, |cell| {
            let symbol = cell.symbol();
            if symbol.is_empty() {
                ' '
            } else {
                symbol.chars().next().unwrap_or(' ')
            }
        })
    }

    fn dump_buffer_background_mask(buffer: &Buffer) -> String {
        dump_buffer(
            buffer,
            |cell| {
                if cell.bg == USER_CARD_BG {
                    '#'
                } else {
                    '.'
                }
            },
        )
    }

    fn first_user_card_bg_column(line: &Line<'static>) -> usize {
        let mut column = 0usize;
        for span in &line.spans {
            if span.style.bg == Some(USER_CARD_BG) {
                return column;
            }
            column += display_width(span.content.as_ref());
        }
        column
    }

    fn dump_buffer<F>(buffer: &Buffer, render_cell: F) -> String
    where
        F: Fn(&ratatui::buffer::Cell) -> char,
    {
        let mut out = String::new();
        let width = buffer.area.width;
        let height = buffer.area.height;
        for y in 0..height {
            for x in 0..width {
                let index = y as usize * width as usize + x as usize;
                out.push(render_cell(&buffer.content[index]));
            }
            out.push('\n');
        }
        out
    }

    /// Lines appended below a reader who scrolled into history must not move
    /// the viewport, so a streaming response stays readable above its newest
    /// line.
    #[test]
    fn transcript_scroll_keeps_a_readers_place_while_lines_grow_below() {
        assert_eq!(resolve_transcript_scroll(false, 12, 40), (12, false));
        assert_eq!(resolve_transcript_scroll(false, 40, 60), (40, false));
    }

    /// Following still pins to the newest line, and a transcript that shrinks
    /// under the reader (resize, chat switch) returns them to it.
    #[test]
    fn transcript_scroll_follows_newest_line_or_recovers_from_shrink() {
        assert_eq!(resolve_transcript_scroll(true, 3, 40), (40, true));
        assert_eq!(resolve_transcript_scroll(false, 90, 40), (40, true));
        assert_eq!(resolve_transcript_scroll(true, 0, 0), (0, true));
    }

    /// Hint rows must break at the ` · ` separators between key hints and
    /// pack flush to the width; an item wider than a whole row falls back to
    /// character-level breaks, and CJK cells count double.
    #[test]
    fn hint_rows_wrap_at_separators_and_pack_flush() {
        assert_eq!(wrap_hint_rows("a · b · c", 6), vec!["a · b", "c"]);
        assert_eq!(wrap_hint_rows("a · b", 20), vec!["a · b"]);
        assert_eq!(
            wrap_hint_rows("上/下 选择 · p 配对", 10),
            vec!["上/下 选择", "p 配对"]
        );
        assert_eq!(wrap_hint_rows("abc · defg", 3), vec!["abc", "def", "g"]);
    }

    /// The cursor-movement row ranges must mirror `wrap_approx_lines`
    /// row-for-row — same count, same text — across ASCII, CJK, real and
    /// soft newlines, exact-width flushes, and empty texts.
    #[test]
    fn visual_ranges_mirror_wrap_approx_lines() {
        let corpus = [
            "",
            "abcd",
            "abcde",
            "ab\ncd",
            "a\n\nb",
            "ab\n",
            "中文中文中",
            "中文abc中文",
            "one two three four five six",
        ];
        for text in corpus {
            for width in [1usize, 2, 3, 4, 7, 12] {
                let rows = wrap_visual_ranges(text, width);
                let expected = wrap_approx_lines(text, width);
                assert_eq!(
                    rows.len(),
                    expected.len(),
                    "row count differs for {text:?} at width {width}"
                );
                for ((start, end), row) in rows.iter().zip(&expected) {
                    let sliced = text
                        .chars()
                        .skip(*start)
                        .take(end.saturating_sub(*start))
                        .collect::<String>();
                    assert_eq!(
                        &sliced, row,
                        "row text differs for {text:?} at width {width}"
                    );
                }
            }
        }
    }

    /// A thinking body line longer than the width wraps into rows that all
    /// carry the fold rule — the left gutter stays continuous across soft
    /// wraps — and copying the rows never emits the rule as content.
    #[test]
    fn wrapped_thinking_rows_keep_the_fold_gutter() {
        let prose = "abcdefghij".repeat(10);
        let message = thinking_message(&prose, "", false);
        let mut fold_state = TranscriptFoldState::default();
        fold_state.set_user_expanded(1, "think-reasoning", true);
        let mut typewriter_state = TypewriterState::default();
        let lines = render_transcript_message_lines_with_cache(
            &message,
            0,
            1,
            48,
            false,
            &Line::from("Thinking Process"),
            &mut typewriter_state,
            &fold_state,
            TuiLanguage::English.text(),
        )
        .lines;

        let prose_rows: Vec<&Line<'static>> = lines
            .iter()
            .filter(|line| line.spans.iter().any(|span| span.content.contains("abcdef")))
            .collect();
        assert!(prose_rows.len() >= 2, "the body line must wrap");
        let mut joined = String::new();
        for row in &prose_rows {
            assert!(
                row.spans.iter().any(|span| is_fold_gutter_span(span)),
                "every wrapped row must carry the fold rule"
            );
            let copy = super::super::selection::transcript_copy_line(row);
            assert!(
                !copy.content().contains('│'),
                "the rule must never be copied"
            );
            joined.push_str(&copy.content());
        }
        // Message-level padding survives the copy; the prose itself must
        // reassemble contiguously once whitespace is ignored.
        assert_eq!(joined.split_whitespace().collect::<String>(), prose);
    }

    /// A wide glyph rooted on the cell left of a popup border (its right half
    /// falls on the border column) must be dropped by the popup frame so the
    /// diff includes that cell and the terminal tears the glyph down. The
    /// drop is conditional: a wide glyph rooted further left and a narrow
    /// glyph on the neighbor cell both survive, so text still runs flush
    /// against the border.
    #[test]
    fn popup_clear_resends_the_cell_left_of_the_border() {
        use ratatui::backend::TestBackend;
        use ratatui::buffer::Buffer;
        use ratatui::widgets::{Block, Borders, Paragraph};
        use ratatui::Terminal;

        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        // The leading space shifts glyphs so "七" roots exactly on column 13
        // with its continuation on the border column 14, and "六" roots on
        // column 11 entirely left of the popup. The ASCII line pins that
        // narrow glyphs on the neighbor cell are never dropped. The
        // transcript renders in both frames, matching the live render loop.
        let render_transcript = |frame: &mut ratatui::Frame| {
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(" 一二三四五六七八九十".repeat(3)),
                    Line::from("abcdefghijklmnopqrstuvwxyz0123456789"),
                ]),
                Rect {
                    y: 2,
                    ..frame.area()
                },
            );
        };
        terminal.draw(render_transcript).unwrap();
        let before = terminal.backend().buffer().clone();
        assert_eq!(before[(13, 2)].symbol(), "七");

        let popup = Rect {
            x: 14,
            y: 2,
            width: 20,
            height: 4,
        };
        terminal
            .draw(|frame| {
                render_transcript(frame);
                clear_popup_area(frame, popup);
                frame.render_widget(Block::default().borders(Borders::ALL), popup);
            })
            .unwrap();
        let after = terminal.backend().buffer();

        // The straddling glyph is dropped whole instead of being left to
        // cover the border with its right half…
        assert_eq!(after[(13, 2)].symbol(), " ");
        // …glyphs rooted further left keep rendering,…
        assert_eq!(after[(11, 2)].symbol(), "六");
        // …narrow glyphs on the neighbor cell are never dropped,…
        assert_eq!(after[(13, 3)].symbol(), "n");
        // …the border column renders untouched,…
        assert_eq!(after[(14, 3)].symbol(), "│");
        // …and the frame diff reaches the dropped glyph's cell so the
        // terminal can tear it down before the border draws.
        let diff = Buffer::diff(&before, after);
        assert!(
            diff.iter().any(|(x, y, _)| *x == 13 && *y == 2),
            "frame diff must include the cell left of the popup border"
        );
    }

    /// The input box renders its pre-wrapped rows one row per line. This is
    /// the invariant `input_window` and `cursor_position` are built on, and
    /// it is why `render_input` must not hand the Paragraph to
    /// `Paragraph::wrap`: ratatui's WordWrapper emits an extra empty row for
    /// a whitespace-only line (which every empty input row is — prompt
    /// indent, no text), so text after an empty line shifted out of the box
    /// while the cursor math still counted one row per line.
    #[test]
    fn prewrapped_input_rows_render_one_row_per_line() {
        use ratatui::backend::TestBackend;
        use ratatui::widgets::Paragraph;
        use ratatui::Terminal;

        // The same rows render_input builds for the buffer "a\n\nbcd":
        // prompt-prefixed first row, prompt-indented rows after.
        let rows = wrap_approx_lines("a\n\nbcd", 116);
        let rendered_lines = rows
            .iter()
            .enumerate()
            .map(|(index, line)| {
                if index == 0 {
                    Line::from(format!("> {line}"))
                } else {
                    Line::from(format!("  {line}"))
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 3, "an empty line occupies one row");

        let mut terminal = Terminal::new(TestBackend::new(120, 5)).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(
                    Paragraph::new(ratatui::text::Text::from(rendered_lines)),
                    frame.area(),
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();

        let row_text = |y: u16| -> String {
            (0..120)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        };
        assert_eq!(row_text(0), "> a");
        assert_eq!(row_text(1), "", "the empty line renders exactly one blank row");
        assert_eq!(row_text(2), "  bcd", "content after the empty line stays in place");
    }
}
