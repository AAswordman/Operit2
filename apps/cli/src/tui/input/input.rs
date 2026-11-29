use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_store::FileSyncPolicy::FileSyncPolicy;
use operit_util::stream::ReverseStream::ReverseStream;
use std::path::PathBuf;

use super::app::{OperitTui, QueuedAttachmentToken, QueuedAttachmentTokenKind};
use super::commands::{
    complete_command_input, ghost_hint, matching_command_specs, value_suggestions,
    ValueContext, TuiCommandSuggestion,
};
use super::helpers::{
    char_display_width, char_to_byte_index, display_width, wrap_approx_lines, wrap_visual_ranges,
};

const PASTE_ATTACHMENT_CHAR_THRESHOLD: usize = 2_048;
const PASTE_ATTACHMENT_LINE_THRESHOLD: usize = 8;
/// How many submitted inputs stay recallable with the arrow keys.
const INPUT_HISTORY_LIMIT: usize = 200;

/// Readline-style input history for the input box.
///
/// Browsing holds the in-progress text as a draft, so stepping past the newest
/// entry hands the reader back exactly what they were typing.
#[derive(Clone, Debug, Default)]
pub(super) struct InputHistory {
    entries: Vec<String>,
    /// Entry currently recalled; `None` while the draft itself is being edited.
    index: Option<usize>,
    draft: String,
}

impl InputHistory {
    /// Records one submitted input, skipping blanks and consecutive repeats.
    pub(super) fn record(&mut self, input: &str) {
        let entry = input.trim_end();
        if entry.is_empty() || self.entries.last().map(String::as_str) == Some(entry) {
            self.reset();
            return;
        }
        self.entries.push(entry.to_string());
        if self.entries.len() > INPUT_HISTORY_LIMIT {
            self.entries.remove(0);
        }
        self.reset();
    }

    /// Leaves history browsing, dropping any saved draft.
    pub(super) fn reset(&mut self) {
        self.index = None;
        self.draft.clear();
    }

    /// Returns whether a recall is in progress, which keeps the arrow keys on
    /// history instead of the command suggestion list.
    pub(super) fn is_browsing(&self) -> bool {
        self.index.is_some()
    }

    /// Recalls the previous submitted input, saving `draft` on the first step.
    pub(super) fn previous(&mut self, draft: &str) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let index = match self.index {
            None => {
                self.draft = draft.to_string();
                self.entries.len() - 1
            }
            Some(0) => return None,
            Some(index) => index - 1,
        };
        self.index = Some(index);
        Some(self.entries[index].clone())
    }

    /// Recalls the next submitted input, or the saved draft past the newest.
    pub(super) fn next(&mut self) -> Option<String> {
        let index = self.index?;
        if index + 1 < self.entries.len() {
            self.index = Some(index + 1);
            return Some(self.entries[index + 1].clone());
        }
        self.index = None;
        Some(std::mem::take(&mut self.draft))
    }
}

impl OperitTui {
    /// Handles one bracketed paste payload for the input area.
    pub(super) async fn handle_paste(&mut self, text: String) -> Result<(), String> {
        if self.attach_pasted_paths(&text)? {
            return Ok(());
        }
        if is_large_paste(&text) {
            let attachment = self.create_paste_attachment(text);
            let token = format!("@{}", attachment.fileName);
            self.insert_attachment_token(&token);
            self.status_message = self
                .text()
                .attached_pasted_text(&attachment.fileName, &format_bytes(attachment.fileSize));
            self.queued_attachment_tokens.push(QueuedAttachmentToken {
                token,
                kind: QueuedAttachmentTokenKind::Inline {
                    file_path: attachment.filePath.clone(),
                },
            });
            self.queued_inline_attachments.push(attachment);
        } else {
            self.insert_text(&text);
        }
        Ok(())
    }

    /// Handles one keyboard event while the input area is focused.
    pub(super) async fn handle_input_key(&mut self, key: KeyEvent) -> Result<(), String> {
        match (key.code, key.modifiers) {
            (KeyCode::Tab, _) if self.has_command_suggestions() => {
                self.complete_selected_command();
            }
            // History recall lives on Shift+Up/Down so the plain arrows stay
            // cursor keys, matching every GUI editor's input box.
            (KeyCode::Up, modifiers) if modifiers.contains(KeyModifiers::SHIFT) => {
                self.recall_previous_input();
            }
            (KeyCode::Down, modifiers) if modifiers.contains(KeyModifiers::SHIFT) => {
                self.recall_next_input();
            }
            // A recall in progress keeps the plain arrows off the suggestion
            // list: a recalled slash command opens the list, but the user
            // asked for those keys to move the cursor, not re-select it.
            (KeyCode::Up, _)
                if self.has_command_suggestions() && !self.input_history.is_browsing() =>
            {
                self.move_command_selection_up();
            }
            (KeyCode::Down, _)
                if self.has_command_suggestions() && !self.input_history.is_browsing() =>
            {
                self.move_command_selection_down();
            }
            (KeyCode::Up, _) => self.move_cursor_up(),
            (KeyCode::Down, _) => self.move_cursor_down(),
            (KeyCode::Enter, KeyModifiers::NONE) => {
                // Enter is reserved for submission; completion belongs to
                // Tab (with Up/Down selecting the candidate).
                self.submit_input().await?;
            }
            // Kitty keyboard protocol reports Shift+Enter distinctly; without
            // it terminals cannot distinguish the combo from plain Enter.
            (KeyCode::Enter, KeyModifiers::SHIFT) => self.insert_char('\n'),
            (KeyCode::Char('j'), KeyModifiers::CONTROL) => self.insert_char('\n'),
            // Text paste is the terminal's own bracketed paste (Ctrl+Shift-V
            // in common emulators). Plain Ctrl+V deliberately does nothing:
            // over SSH it always failed with a clipboard error, and the
            // muscle memory expects Ctrl+Shift-V anyway. The clipboard image
            // attach moves to Ctrl+Shift+V, which keyboards that forward the
            // combo (kitty protocol, extended keys) still deliver.
            (KeyCode::Char('v'), modifiers)
                if modifiers.contains(KeyModifiers::CONTROL)
                    && modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.attach_clipboard_image().await?;
            }
            (KeyCode::Backspace, _) => self.delete_before_cursor(),
            (KeyCode::Delete, _) => self.delete_at_cursor(),
            (KeyCode::Left, _) => self.move_cursor_left(),
            (KeyCode::Right, _) => self.move_cursor_right(),
            (KeyCode::Home, _) | (KeyCode::Char('a'), KeyModifiers::CONTROL) => {
                self.move_cursor_home()
            }
            (KeyCode::End, _) | (KeyCode::Char('e'), KeyModifiers::CONTROL) => {
                self.move_cursor_end()
            }
            (KeyCode::Char(ch), modifiers)
                if modifiers.is_empty() || modifiers == KeyModifiers::SHIFT =>
            {
                self.insert_char(ch);
            }
            _ => {}
        }
        Ok(())
    }

    /// Returns command suggestions matching the current input buffer. Once
    /// the command path is fully typed, falls back to argument-value
    /// candidates from the live app state.
    pub(super) fn command_suggestions(&self) -> Vec<TuiCommandSuggestion> {
        let mut suggestions = matching_command_specs(&self.input, &self.plugin_commands);
        if suggestions.is_empty() {
            suggestions = value_suggestions(
                &self.input,
                &self.plugin_commands,
                &self.value_completion_context(),
            );
        }
        suggestions
    }

    /// Gathers the dynamic completion sources for argument values.
    fn value_completion_context(&self) -> ValueContext {
        ValueContext {
            chat_ids: self.chats.iter().map(|chat| chat.id.clone()).collect(),
            // Device topology snapshots live inside the hub/device-manager
            // modals only; there is no resident copy on the app state yet,
            // so device candidates stay empty until that changes.
            device_ids: Vec::new(),
        }
    }

    /// Returns the muted ghost hint of remaining parameters, if the buffer
    /// fully matches a command path.
    pub(super) fn input_ghost_hint(&self) -> Option<String> {
        ghost_hint(&self.input, &self.plugin_commands)
    }

    /// Returns the selected command suggestion index within the available range.
    pub(super) fn selected_command_index(&self, suggestions_len: usize) -> usize {
        if suggestions_len == 0 {
            0
        } else {
            self.autocomplete_index.min(suggestions_len - 1)
        }
    }

    /// Computes the visible input window: cursor-anchored (the cursor line is
    /// always inside) while clamped to the tail of the content. Returns
    /// `(start_line, total_lines, visible_lines)`.
    pub(super) fn input_window(&self, width: usize, height: usize) -> (usize, usize, usize) {
        let total = wrap_approx_lines(&self.input, width.max(1)).len();
        let visible = height.max(1);
        let prefix = self
            .input
            .chars()
            .take(self.input_cursor)
            .collect::<String>();
        let cursor_line = wrap_approx_lines(&prefix, width.max(1)).len().saturating_sub(1);
        let start = cursor_line
            .saturating_sub(visible.saturating_sub(1))
            .min(total.saturating_sub(visible));
        (start, total, visible)
    }

    /// Returns the visible input text window for the given terminal dimensions.
    pub(super) fn input_view_text(&self, width: usize, height: usize) -> String {
        let (start, total, visible) = self.input_window(width, height);
        let lines = wrap_approx_lines(&self.input, width.max(1));
        let start = start.min(total.saturating_sub(visible));
        lines[start..].join("\n")
    }

    /// Returns the cursor position within the visible input window.
    pub(super) fn cursor_position(&self, width: usize, height: usize) -> (usize, usize) {
        let (start, _total, visible) = self.input_window(width, height);
        let prefix = self
            .input
            .chars()
            .take(self.input_cursor)
            .collect::<String>();
        let lines = wrap_approx_lines(&prefix, width.max(1));
        let line_index = lines.len().saturating_sub(1);
        let visible_line = line_index.saturating_sub(start);
        let col = lines.last().map(|line| display_width(line)).unwrap_or(0);
        (
            col.min(width.saturating_sub(1)),
            visible_line.min(height.saturating_sub(1)),
        )
    }

    /// Scrollbar geometry for the input: `Some((total_lines, start_line))`
    /// only when the content overflows the visible window.
    pub(super) fn input_scrollbar(&self, width: usize, height: usize) -> Option<(usize, usize)> {
        let (start, total, visible) = self.input_window(width, height);
        if total > visible {
            Some((total, start))
        } else {
            None
        }
    }

    /// Returns human-readable labels for queued input attachments.
    pub(super) fn queued_attachment_labels(&self) -> Vec<String> {
        let mut labels = self.queued_attachment_paths.clone();
        labels.extend(self.queued_inline_attachments.iter().map(|attachment| {
            format!(
                "@{} ({})",
                attachment.fileName,
                format_bytes(attachment.fileSize)
            )
        }));
        labels
    }

    /// Clears all queued attachments and removes their tokens from the input.
    pub(super) fn clear_queued_attachments(&mut self) {
        let tokens = self
            .queued_attachment_tokens
            .iter()
            .map(|attachment| attachment.token.clone())
            .collect::<Vec<_>>();
        for token in tokens {
            self.input = self.input.replace(&token, "");
        }
        self.input_cursor = self.input_cursor.min(self.input.chars().count());
        self.queued_attachment_paths.clear();
        self.queued_inline_attachments.clear();
        self.queued_attachment_tokens.clear();
        self.autocomplete_index = 0;
    }

    /// Returns whether command suggestions are currently available.
    fn has_command_suggestions(&self) -> bool {
        !self.command_suggestions().is_empty()
    }

    /// Replaces the input box with the previous submitted input.
    fn recall_previous_input(&mut self) {
        if let Some(recalled) = self.input_history.previous(&self.input) {
            self.set_input_from_recall(recalled);
        }
    }

    /// Replaces the input box with the next submitted input or the saved draft.
    fn recall_next_input(&mut self) {
        if let Some(recalled) = self.input_history.next() {
            self.set_input_from_recall(recalled);
        }
    }

    /// Shows one history entry in the input box with the cursor at its end.
    fn set_input_from_recall(&mut self, recalled: String) {
        self.input_cursor = recalled.chars().count();
        self.input = recalled;
        self.autocomplete_index = 0;
    }

    /// Applies the selected command suggestion to the input buffer.
    fn complete_selected_command(&mut self) {
        let suggestions = self.command_suggestions();
        if suggestions.is_empty() {
            return;
        }
        let index = self.selected_command_index(suggestions.len());
        let (input, cursor) = complete_command_input(&self.input, &suggestions[index]);
        self.input = input;
        self.input_cursor = cursor;
        self.autocomplete_index = 0;
    }

    /// Moves the command suggestion selection up by one row.
    fn move_command_selection_up(&mut self) {
        let suggestions_len = self.command_suggestions().len();
        if suggestions_len == 0 {
            return;
        }
        if self.autocomplete_index == 0 {
            self.autocomplete_index = suggestions_len - 1;
        } else {
            self.autocomplete_index -= 1;
        }
    }

    /// Moves the command suggestion selection down by one row.
    fn move_command_selection_down(&mut self) {
        let suggestions_len = self.command_suggestions().len();
        if suggestions_len == 0 {
            return;
        }
        self.autocomplete_index = (self.autocomplete_index + 1) % suggestions_len;
    }

    /// Inserts one character at the current cursor position.
    fn insert_char(&mut self, ch: char) {
        let byte_index = char_to_byte_index(&self.input, self.input_cursor);
        self.input.insert(byte_index, ch);
        self.input_cursor += 1;
        self.autocomplete_index = 0;
    }

    /// Deletes the character or attachment token before the cursor.
    fn delete_before_cursor(&mut self) {
        if self.remove_attachment_token_before_cursor() {
            return;
        }
        if self.input_cursor == 0 {
            return;
        }
        let start = char_to_byte_index(&self.input, self.input_cursor - 1);
        let end = char_to_byte_index(&self.input, self.input_cursor);
        self.input.replace_range(start..end, "");
        self.input_cursor -= 1;
        self.autocomplete_index = 0;
    }

    /// Deletes the character or attachment token at the cursor.
    fn delete_at_cursor(&mut self) {
        if self.remove_attachment_token_at_cursor() {
            return;
        }
        if self.input_cursor >= self.input.chars().count() {
            return;
        }
        let start = char_to_byte_index(&self.input, self.input_cursor);
        let end = char_to_byte_index(&self.input, self.input_cursor + 1);
        self.input.replace_range(start..end, "");
        self.autocomplete_index = 0;
    }

    /// Moves the input cursor one character left.
    fn move_cursor_left(&mut self) {
        self.input_cursor = self.input_cursor.saturating_sub(1);
    }

    /// Moves the input cursor one character right.
    fn move_cursor_right(&mut self) {
        let char_count = self.input.chars().count();
        if self.input_cursor < char_count {
            self.input_cursor += 1;
        }
    }

    /// Moves the input cursor one visual row up, keeping the display column;
    /// soft wraps count as rows. The first row is sticky.
    fn move_cursor_up(&mut self) {
        self.input_cursor = move_cursor_vertical_index(
            &self.input,
            self.input_cursor,
            self.input_wrap_width,
            false,
        );
    }

    /// Moves the input cursor one visual row down, keeping the display
    /// column; soft wraps count as rows. The last row is sticky.
    fn move_cursor_down(&mut self) {
        self.input_cursor = move_cursor_vertical_index(
            &self.input,
            self.input_cursor,
            self.input_wrap_width,
            true,
        );
    }

    /// Clears the input box: text, cursor and command-completion state
    /// reset; the submitted-input history stays untouched.
    pub(super) fn clear_input_buffer(&mut self) {
        self.input.clear();
        self.input_cursor = 0;
        self.autocomplete_index = 0;
    }

    /// Moves the input cursor to the start of the buffer.
    fn move_cursor_home(&mut self) {
        self.input_cursor = 0;
    }

    /// Moves the input cursor to the end of the buffer.
    fn move_cursor_end(&mut self) {
        self.input_cursor = self.input.chars().count();
    }

    /// Inserts text at the current cursor position.
    fn insert_text(&mut self, text: &str) {
        let byte_index = char_to_byte_index(&self.input, self.input_cursor);
        self.input.insert_str(byte_index, text);
        self.input_cursor += text.chars().count();
        self.autocomplete_index = 0;
    }

    /// Inserts an attachment token with surrounding spacing when needed.
    fn insert_attachment_token(&mut self, token: &str) {
        let needs_prefix_space = self.input_cursor > 0
            && self
                .input
                .chars()
                .nth(self.input_cursor - 1)
                .map(|ch| !ch.is_whitespace())
                .unwrap_or(false);
        let needs_suffix_space = self
            .input
            .chars()
            .nth(self.input_cursor)
            .map(|ch| !ch.is_whitespace())
            .unwrap_or(false);
        let mut text = String::new();
        if needs_prefix_space {
            text.push(' ');
        }
        text.push_str(token);
        if needs_suffix_space {
            text.push(' ');
        }
        let byte_index = char_to_byte_index(&self.input, self.input_cursor);
        self.input.insert_str(byte_index, &text);
        self.input_cursor += token.chars().count() + usize::from(needs_prefix_space);
        self.autocomplete_index = 0;
    }

    /// Creates one virtual text attachment for a large paste payload.
    fn create_paste_attachment(&mut self, content: String) -> AttachmentInfo {
        self.paste_attachment_counter += 1;
        let file_name = format!("pasted-text-{}.txt", self.paste_attachment_counter);
        AttachmentInfo {
            nodeId: None,
            vfsPath: None,
            filePath: format!("tui-paste:{file_name}"),
            fileName: file_name,
            mimeType: "text/plain".to_string(),
            fileSize: content.as_bytes().len() as i64,
            content,
        }
    }

    /// Imports clipboard PNG bytes through the same policy and writer as other selections.
    async fn create_clipboard_image_attachment(
        &mut self,
        png: Vec<u8>,
    ) -> Result<AttachmentInfo, String> {
        let chat_id = self.current_chat_id()?;
        self.paste_attachment_counter += 1;
        let file_name = format!(
            "clipboard-image-{}-{}.png",
            currentTimeMillis(),
            self.paste_attachment_counter
        );
        let mut transfer = self.core.services_attachment_transfer_manager();
        let policy_json = transfer.selectedAttachmentPolicy(chat_id.clone()).await
            .map_err(|error| error.to_string())?;
        let policy: FileSyncPolicy = serde_json::from_str(&policy_json)
            .map_err(|error| error.to_string())?;
        let size = i64::try_from(png.len()).map_err(|_| "Clipboard image size overflow")?;
        if size as u64 > policy.maxTotalBytes {
            return Err("Clipboard image exceeds the retention limit in .operit/sync.json".into());
        }
        let large = size as u64 > policy.maxFileBytes;
        let id = transfer.beginAttachmentUpload(file_name.clone(), Some(size)).await
            .map_err(|error| error.to_string())?;
        let (mut sender, input) = ReverseStream::channel();
        let producer = async {
            for chunk in png.chunks(1024 * 1024) {
                sender.send(chunk.to_vec()).await?;
            }
            sender.send(Vec::new()).await?;
            sender.close();
            Ok::<_, String>(())
        };
        let consumer = async {
            if large {
                transfer.writeAttachmentSource(id.clone(), file_name.clone(), Some(size),
                    i64::try_from(policy.maxTotalBytes).unwrap_or(i64::MAX), input).await
            } else {
                transfer.writeSelectedAttachment(chat_id.clone(), id.clone(), file_name.clone(), Some(size), input).await
            }
        };
        let (produced, written) = tokio::join!(producer, consumer);
        written.map_err(|error| error.to_string())?;
        produced?;
        if large {
            let reference = transfer.completeAttachmentSource(id, file_name, Some(size)).await
                .map_err(|error| error.to_string())?;
            transfer.createReferenceAttachment(chat_id, reference).await
                .map_err(|error| error.to_string())
        } else {
            transfer.completeSelectedAttachment(chat_id, id, file_name, Some(size)).await
                .map_err(|error| error.to_string())
        }
    }

    /// Reads a clipboard image and queues it as a direct file attachment.
    async fn attach_clipboard_image(&mut self) -> Result<(), String> {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            self.status_message = self.text().clipboard_unavailable().to_string();
            return Ok(());
        };
        let Ok(image) = clipboard.get_image() else {
            self.status_message = self.text().clipboard_no_image().to_string();
            return Ok(());
        };
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                image.bytes.as_ref(),
                image.width as u32,
                image.height as u32,
                ColorType::Rgba8.into(),
            )
            .map_err(|error| error.to_string())?;
        let attachment = self.create_clipboard_image_attachment(png).await?;
        let token = format!("@{}", attachment.fileName);
        self.insert_attachment_token(&token);
        self.status_message = self
            .text()
            .attached_clipboard_image(&attachment.fileName, &format_bytes(attachment.fileSize));
        self.queued_attachment_tokens.push(QueuedAttachmentToken {
            token,
            kind: QueuedAttachmentTokenKind::Inline {
                file_path: attachment.filePath.clone(),
            },
        });
        self.queued_inline_attachments.push(attachment);
        Ok(())
    }

    /// Attaches pasted filesystem paths and inserts their input tokens.
    fn attach_pasted_paths(&mut self, text: &str) -> Result<bool, String> {
        let paths = pasted_file_paths(text);
        if paths.is_empty() {
            return Ok(false);
        }
        for path in paths {
            let display_path = path
                .to_str()
                .ok_or_else(|| format!("pasted path is not UTF-8: {}", path.display()))?
                .to_string();
            let file_name = path
                .file_name()
                .and_then(|value| value.to_str())
                .ok_or_else(|| self.text().attachment_file_name_invalid(&display_path))?
                .to_string();
            let token = format!("@{file_name}");
            self.queued_attachment_paths.push(display_path.clone());
            self.queued_attachment_tokens.push(QueuedAttachmentToken {
                token: token.clone(),
                kind: QueuedAttachmentTokenKind::Path { path: display_path },
            });
            self.insert_attachment_token(&token);
        }
        self.status_message = self
            .text()
            .attached_files_total(self.queued_attachment_tokens.len());
        Ok(true)
    }

    /// Removes the attachment token directly before the cursor.
    fn remove_attachment_token_before_cursor(&mut self) -> bool {
        let cursor = self.input_cursor;
        let token_range = self
            .attachment_token_ranges()
            .into_iter()
            .find(|range| cursor > range.start && cursor <= range.end);
        self.remove_attachment_token_range(token_range)
    }

    /// Removes the attachment token directly under the cursor.
    fn remove_attachment_token_at_cursor(&mut self) -> bool {
        let cursor = self.input_cursor;
        let token_range = self
            .attachment_token_ranges()
            .into_iter()
            .find(|range| cursor >= range.start && cursor < range.end);
        self.remove_attachment_token_range(token_range)
    }

    /// Removes one attachment token and its queued attachment record.
    fn remove_attachment_token_range(&mut self, token_range: Option<AttachmentTokenRange>) -> bool {
        let Some(token_range) = token_range else {
            return false;
        };
        let start = char_to_byte_index(&self.input, token_range.start);
        let end = char_to_byte_index(&self.input, token_range.end);
        self.input.replace_range(start..end, "");
        self.input_cursor = token_range.start.min(self.input.chars().count());
        match token_range.kind {
            QueuedAttachmentTokenKind::Path { path } => {
                self.queued_attachment_paths
                    .retain(|queued_path| queued_path != &path);
            }
            QueuedAttachmentTokenKind::Inline { file_path } => {
                self.queued_inline_attachments
                    .retain(|attachment| attachment.filePath.as_str() != file_path.as_str());
            }
        }
        self.queued_attachment_tokens.retain(|attachment_token| {
            attachment_token.token.as_str() != token_range.token.as_str()
        });
        self.autocomplete_index = 0;
        true
    }

    /// Returns the input ranges occupied by queued attachment tokens.
    fn attachment_token_ranges(&self) -> Vec<AttachmentTokenRange> {
        let mut ranges = Vec::new();
        for attachment_token in &self.queued_attachment_tokens {
            let token = &attachment_token.token;
            let mut search_start = 0usize;
            while let Some(relative_start) = self.input[search_start..].find(token.as_str()) {
                let byte_start = search_start + relative_start;
                let byte_end = byte_start + token.len();
                let char_start = self.input[..byte_start].chars().count();
                let char_end = char_start + token.chars().count();
                ranges.push(AttachmentTokenRange {
                    start: char_start,
                    end: char_end,
                    token: token.clone(),
                    kind: attachment_token.kind.clone(),
                });
                search_start = byte_end;
            }
        }
        ranges
    }
}

#[derive(Clone, Debug)]
struct AttachmentTokenRange {
    start: usize,
    end: usize,
    token: String,
    kind: QueuedAttachmentTokenKind,
}

/// Moves `cursor` one visual row up or down through `text` wrapped at
/// `width` cells (soft wraps count as rows), keeping the display column; a
/// wide char straddling the column takes the cursor onto it. The top and
/// bottom rows are sticky. Uses the same wrap helpers as the renderer so
/// movement and rendering agree on what a row is.
fn move_cursor_vertical_index(text: &str, cursor: usize, width: usize, down: bool) -> usize {
    let width = width.max(1);
    let rows = wrap_visual_ranges(text, width);
    let prefix = text.chars().take(cursor).collect::<String>();
    let prefix_rows = wrap_approx_lines(&prefix, width);
    let row = prefix_rows.len().saturating_sub(1);
    let column = prefix_rows
        .last()
        .map(|line| display_width(line))
        .unwrap_or(0);
    let target = if down {
        row + 1
    } else {
        match row.checked_sub(1) {
            Some(target) => target,
            None => return cursor,
        }
    };
    let Some(&(start, end)) = rows.get(target) else {
        return cursor;
    };
    char_index_for_column(text, start, end, column)
}

/// Finds the char index within the visual row `[start, end)` carrying
/// `column` display cells — the first char whose cell span covers the
/// column, so the cursor boundary lands exactly there; past the row end
/// resolves to the row end.
fn char_index_for_column(text: &str, start: usize, end: usize, column: usize) -> usize {
    let mut width = 0usize;
    for (offset, ch) in text.chars().skip(start).take(end - start).enumerate() {
        let char_width = char_display_width(ch);
        if width + char_width > column {
            return start + offset;
        }
        width += char_width;
    }
    end
}

/// Returns whether pasted text should become a virtual text attachment.
fn is_large_paste(text: &str) -> bool {
    text.chars().count() >= PASTE_ATTACHMENT_CHAR_THRESHOLD
        || text.lines().count() > PASTE_ATTACHMENT_LINE_THRESHOLD
}

/// Formats a byte count for TUI status text.
fn format_bytes(size: i64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size as f64 / 1024.0 / 1024.0)
    }
}

/// Parses pasted text as filesystem paths when every parsed part is a file.
fn pasted_file_paths(text: &str) -> Vec<PathBuf> {
    let parts = parse_pasted_path_parts(text);
    if parts.is_empty() {
        return Vec::new();
    }
    let paths = parts.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    if paths.iter().all(|path| path.is_file()) {
        paths
    } else {
        Vec::new()
    }
}

/// Splits pasted path text while preserving quoted paths with whitespace.
fn parse_pasted_path_parts(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote = None::<char>;
    for ch in text.replace("\r\n", "\n").replace('\r', "\n").chars() {
        match quote {
            Some(active_quote) => {
                if ch == active_quote {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                } else if ch.is_whitespace() {
                    push_pasted_path_part(&mut parts, &mut current);
                } else {
                    current.push(ch);
                }
            }
        }
    }
    push_pasted_path_part(&mut parts, &mut current);
    parts
}

/// Pushes a non-empty parsed path segment.
fn push_pasted_path_part(parts: &mut Vec<String>, current: &mut String) {
    let value = current.trim();
    if !value.is_empty() {
        parts.push(value.to_string());
    }
    current.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recalling walks backwards through submissions and keeps the in-progress
    /// draft, so stepping past the newest entry hands the draft back.
    #[test]
    fn history_recalls_submissions_and_restores_the_draft() {
        let mut history = InputHistory::default();
        history.record("第一条");
        history.record("第二条");

        assert_eq!(history.previous("正在输入"), Some("第二条".to_string()));
        assert_eq!(history.previous("ignored while browsing"), Some("第一条".to_string()));
        assert_eq!(history.previous("ignored"), None, "the oldest entry is the end");
        assert!(history.is_browsing());

        assert_eq!(history.next(), Some("第二条".to_string()));
        assert_eq!(history.next(), Some("正在输入".to_string()));
        assert!(!history.is_browsing());
        assert_eq!(history.next(), None, "browsing ended at the draft");
    }

    /// Blank submissions and consecutive repeats stay out of history.
    #[test]
    fn history_skips_blanks_and_consecutive_repeats() {
        let mut history = InputHistory::default();
        history.record("  ");
        assert_eq!(history.previous("draft"), None);

        history.record("go");
        history.record("go");
        assert_eq!(history.previous("draft"), Some("go".to_string()));
        assert_eq!(history.previous("draft"), None);
    }

    /// Older entries leave history first once the cap is reached.
    #[test]
    fn history_drops_the_oldest_entry_at_its_limit() {
        let mut history = InputHistory::default();
        for index in 0..INPUT_HISTORY_LIMIT + 2 {
            history.record(&format!("entry-{index}"));
        }
        let oldest = history.previous("draft").expect("the newest entry");
        assert_eq!(oldest, format!("entry-{}", INPUT_HISTORY_LIMIT + 1));
        let mut last = oldest;
        while let Some(entry) = history.previous("draft") {
            last = entry;
        }
        assert_eq!(last, "entry-2");
    }

    /// Submitting ends a browse, so the next arrow press starts from the newest
    /// entry again instead of resuming the old position.
    #[test]
    fn recording_resets_browsing_state() {
        let mut history = InputHistory::default();
        history.record("one");
        history.record("two");
        assert_eq!(history.previous("draft"), Some("two".to_string()));
        history.record("two");
        assert!(!history.is_browsing());
    }

    /// Vertical arrows cross real newlines keeping the display column, and
    /// the top and bottom rows are sticky.
    #[test]
    fn vertical_arrows_cross_real_lines_keeping_the_column() {
        //        0123 456789
        let text = "ab\ncd中文";
        let end = text.chars().count();
        // Up from the second row lands on the first row's boundary at the
        // same column (clamped to that row's width); the clamped column is
        // what a following Down keeps.
        assert_eq!(move_cursor_vertical_index(text, end, 20, false), 2);
        assert_eq!(move_cursor_vertical_index(text, 2, 20, false), 2, "top row");
        assert_eq!(move_cursor_vertical_index(text, 2, 20, true), 5);
        assert_eq!(
            move_cursor_vertical_index(text, end, 20, true),
            end,
            "bottom row"
        );
    }

    /// Soft wraps count as rows: moving up/down crosses wrapped halves of
    /// one physical line and preserves the display column.
    #[test]
    fn vertical_arrows_follow_soft_wraps() {
        let text = "abcdefgh";
        // Wrapped at width 4: rows "abcd" and "efgh".
        assert_eq!(move_cursor_vertical_index(text, 6, 4, false), 2);
        assert_eq!(move_cursor_vertical_index(text, 2, 4, true), 6);
    }

    /// CJK columns map through double-width cells: a column that lands
    /// between a wide char and its neighbor keeps the cursor boundary there.
    #[test]
    fn vertical_arrows_keep_cjk_columns() {
        let text = "中文\nab";
        let end = text.chars().count();
        // Column 2 on the "ab" row is the boundary between 中 and 文.
        assert_eq!(move_cursor_vertical_index(text, end, 10, false), 1);
        assert_eq!(move_cursor_vertical_index(text, 1, 10, true), end);
    }
}
