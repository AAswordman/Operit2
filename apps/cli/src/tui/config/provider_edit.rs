use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};
use ratatui::Frame;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use operit_model::ModelConfigData::{
    ApiProviderType, ProviderAuthMethod, ProviderCatalogEntry, ProviderProfile,
};

use crate::tui::{i18n::TuiText, theme};

const NAME: usize = 0;
const PROVIDER_TYPE: usize = 1;
const AUTH_METHOD: usize = 2;
const ENDPOINT: usize = 3;
const API_KEY: usize = 4;
const CUSTOM_HEADERS: usize = 5;
const REQUEST_LIMIT: usize = 6;
const MAX_CONCURRENT: usize = 7;
const BASIC_FIELD_COUNT: usize = API_KEY + 1;

fn truncate_to_width(s: &str, max_width: usize) -> String {
    let mut result = String::with_capacity(max_width);
    let mut w = 0usize;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(1);
        if w + cw > max_width {
            break;
        }
        w += cw;
        result.push(ch);
    }
    result
}

#[derive(Clone)]
struct FormField {
    label: &'static str,
    value: String,
    cursor: usize,
}

impl FormField {
    fn new(label: &'static str, value: &str) -> Self {
        Self {
            label,
            value: value.to_string(),
            cursor: value.len(),
        }
    }

    fn set(&mut self, value: &str) {
        self.value.clear();
        self.value.push_str(value);
        self.cursor = value.len();
    }

    fn previous_boundary(&self) -> usize {
        self.value[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self) -> usize {
        self.cursor
            + self.value[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }

    fn parse_limit(&self) -> Result<i32, String> {
        match self.value.trim().parse::<i32>() {
            Ok(value) if value >= 0 => Ok(value),
            _ => Err(format!(
                "{} must be a nonnegative integer (0 means unlimited)",
                self.label
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProviderSelector {
    Type,
    AuthMethod,
}

#[derive(Clone)]
pub(crate) struct FormState {
    fields: [FormField; 8],
    focus_index: usize,
    pub(super) editing_field: bool,
    pub(super) advanced: bool,
    pub(super) editing_provider_id: Option<String>,
    pub(super) selector: Option<ProviderSelector>,
    selector_index: usize,
    type_selector_filter: String,
    /// Maps visible rows to entries in the catalog snapshot for this form.
    type_selector_filtered: Vec<usize>,
    catalog: Vec<ProviderCatalogEntry>,
}

impl FormState {
    pub(super) fn new_create(catalog: Vec<ProviderCatalogEntry>) -> Self {
        Self {
            fields: [
                FormField::new("Name", ""),
                FormField::new("Provider Type", ""),
                FormField::new("Auth Method", ""),
                FormField::new("Endpoint", ""),
                FormField::new("API Key", ""),
                FormField::new("Custom Headers (JSON)", "{}"),
                FormField::new("Request Limit / min", "0"),
                FormField::new("Max Concurrent Requests", "0"),
            ],
            focus_index: NAME,
            editing_field: false,
            advanced: false,
            editing_provider_id: None,
            selector: None,
            selector_index: 0,
            type_selector_filter: String::new(),
            type_selector_filtered: Vec::new(),
            catalog,
        }
    }

    pub(super) fn new_edit(profile: &ProviderProfile, catalog: Vec<ProviderCatalogEntry>) -> Self {
        let mut form = Self::new_create(catalog);
        form.load_profile(profile);
        form
    }

    /// Keeps the draft in sync with the saved profile and its Core-assigned ID.
    pub(super) fn load_profile(&mut self, profile: &ProviderProfile) {
        self.fields[NAME].set(&profile.name);
        self.fields[PROVIDER_TYPE].set(&profile.providerTypeId);
        self.fields[AUTH_METHOD].set(profile.authMethodId.as_deref().unwrap_or(""));
        self.fields[ENDPOINT].set(&profile.endpoint);
        self.fields[API_KEY].set(&profile.apiKey);
        self.fields[CUSTOM_HEADERS].set(&profile.customHeaders);
        self.fields[REQUEST_LIMIT].set(&profile.requestLimitPerMinute.to_string());
        self.fields[MAX_CONCURRENT].set(&profile.maxConcurrentRequests.to_string());
        self.editing_provider_id = Some(profile.id.clone());
    }

    fn is_toolpkg(&self) -> bool {
        ApiProviderType::isToolPkgProviderTypeId(&self.fields[PROVIDER_TYPE].value)
    }

    fn selected_type(&self) -> Option<&ProviderCatalogEntry> {
        self.catalog.iter().find(|entry| {
            entry
                .providerTypeId
                .eq_ignore_ascii_case(&self.fields[PROVIDER_TYPE].value)
        })
    }

    fn auth_methods(&self) -> &[ProviderAuthMethod] {
        match self.selected_type() {
            Some(entry) => &entry.authMethods,
            None => &[],
        }
    }

    fn selected_auth_method(&self) -> Option<&ProviderAuthMethod> {
        self.auth_methods()
            .iter()
            .find(|method| method.id == self.fields[AUTH_METHOD].value)
    }

    fn api_key_enabled(&self) -> bool {
        !self.is_toolpkg()
            || self.selected_auth_method().is_some_and(|method| method.kind == "api_key")
    }

    pub(super) fn shows_interactive_auth(&self) -> bool {
        let method = match self.selector {
            Some(ProviderSelector::AuthMethod) => self.auth_methods().get(self.selector_index),
            Some(ProviderSelector::Type) => None,
            None => self.selected_auth_method(),
        };
        method.is_some_and(|method| matches!(method.kind.as_str(), "oauth" | "device_code"))
    }

    pub(super) fn draft_profile(
        &self,
        existing: Option<ProviderProfile>,
    ) -> Result<ProviderProfile, String> {
        let name = &self.fields[NAME].value;
        if name.trim().is_empty() {
            return Err("Enter a provider name".into());
        }
        let provider_type_id = &self.fields[PROVIDER_TYPE].value;
        let provider_type = ApiProviderType::fromProviderTypeId(provider_type_id)
            .ok_or_else(|| "Select a provider type from the catalog".to_string())?;
        let auth_method_id = if self.is_toolpkg() {
            if self.selected_type().is_none() {
                return Err(format!(
                    "ToolPkg provider type {provider_type_id:?} is unavailable on this Core"
                ));
            }
            let method = self
                .selected_auth_method()
                .ok_or_else(|| format!("Select an auth method for {provider_type_id}"))?;
            Some(method.id.clone())
        } else {
            None
        };
        let request_limit = self.fields[REQUEST_LIMIT].parse_limit()?;
        let max_concurrent = self.fields[MAX_CONCURRENT].parse_limit()?;
        let endpoint = &self.fields[ENDPOINT].value;
        let mut profile = match existing {
            Some(mut profile) => {
                profile.name.clone_from(name);
                profile.providerType = provider_type;
                profile.endpoint.clone_from(endpoint);
                profile
            }
            None => ProviderProfile::new(String::new(), name.clone(), provider_type, endpoint.clone()),
        };
        profile.providerTypeId.clone_from(provider_type_id);
        profile.authMethodId = auth_method_id;
        if self.api_key_enabled() {
            profile.apiKey.clone_from(&self.fields[API_KEY].value);
        } else {
            profile.apiKey.clear();
        }
        profile.customHeaders.clone_from(&self.fields[CUSTOM_HEADERS].value);
        profile.requestLimitPerMinute = request_limit;
        profile.maxConcurrentRequests = max_concurrent;
        Ok(profile)
    }

    fn visible_count(&self) -> usize {
        if self.advanced {
            self.fields.len()
        } else {
            BASIC_FIELD_COUNT
        }
    }

    pub(super) fn toggle_advanced(&mut self) {
        self.advanced = !self.advanced;
        self.focus_index = self.focus_index.min(self.visible_count() - 1);
    }

    pub(super) fn move_focus(&mut self, step: isize) {
        let count = match self.selector {
            Some(ProviderSelector::Type) => self.type_selector_filtered.len(),
            Some(ProviderSelector::AuthMethod) => self.auth_methods().len(),
            None if !self.editing_field => self.visible_count(),
            None => return,
        };
        let index = if self.selector.is_some() {
            &mut self.selector_index
        } else {
            &mut self.focus_index
        };
        *index = index.saturating_add_signed(step).min(count.saturating_sub(1));
    }

    pub(super) fn activate_field(&mut self) {
        match self.selector {
            Some(ProviderSelector::Type) => self.confirm_type_selection(),
            Some(ProviderSelector::AuthMethod) => self.confirm_auth_selection(),
            None => match self.focus_index {
                PROVIDER_TYPE => self.open_type_selector(),
                AUTH_METHOD => self.open_auth_selector(),
                API_KEY if !self.api_key_enabled() => {}
                _ => self.editing_field = true,
            },
        }
    }

    pub(super) fn insert_text(&mut self, text: &str) {
        if self.selector == Some(ProviderSelector::Type) {
            self.type_selector_filter.push_str(text);
            self.update_type_filter();
        } else if self.editing_field {
            let field = &mut self.fields[self.focus_index];
            field.value.insert_str(field.cursor, text);
            field.cursor += text.len();
        }
    }

    pub(super) fn edit_text(&mut self, code: KeyCode) {
        if self.selector == Some(ProviderSelector::Type) && code == KeyCode::Backspace {
            self.type_selector_filter.pop();
            self.update_type_filter();
        } else if self.editing_field {
            let field = &mut self.fields[self.focus_index];
            match code {
                KeyCode::Backspace if field.cursor > 0 => {
                    field.cursor = field.previous_boundary();
                    field.value.remove(field.cursor);
                }
                KeyCode::Delete if field.cursor < field.value.len() => {
                    field.value.remove(field.cursor);
                }
                KeyCode::Left => field.cursor = field.previous_boundary(),
                KeyCode::Right => field.cursor = field.next_boundary(),
                KeyCode::Home => field.cursor = 0,
                KeyCode::End => field.cursor = field.value.len(),
                _ => {}
            }
        }
    }

    fn open_type_selector(&mut self) {
        self.selector = Some(ProviderSelector::Type);
        self.type_selector_filter.clear();
        self.selector_index = 0;
        self.update_type_filter();
        let current_id = &self.fields[PROVIDER_TYPE].value;
        if let Some(index) = self.type_selector_filtered.iter().position(|&i| {
            self.catalog[i].providerTypeId.eq_ignore_ascii_case(current_id)
        }) {
            self.selector_index = index;
        }
    }

    fn update_type_filter(&mut self) {
        let filter = self.type_selector_filter.trim().to_lowercase();
        self.type_selector_filtered = self
            .catalog
            .iter()
            .enumerate()
            // Keep legacy OTHER profiles editable without offering OTHER as a new choice.
            .filter(|(_, provider)| provider.providerTypeId != ApiProviderType::OTHER.name())
            .filter_map(|(i, provider)| {
                (filter.is_empty()
                    || provider.providerTypeId.to_ascii_lowercase().contains(&filter)
                    || provider
                        .displayNames
                        .values()
                        .any(|name| name.to_lowercase().contains(&filter)))
                .then_some(i)
            })
            .collect();
        self.selector_index = self
            .selector_index
            .min(self.type_selector_filtered.len().saturating_sub(1));
    }

    fn confirm_type_selection(&mut self) {
        if let Some(&index) = self.type_selector_filtered.get(self.selector_index) {
            let provider = &self.catalog[index];
            if self.fields[PROVIDER_TYPE].value != provider.providerTypeId {
                self.fields[PROVIDER_TYPE].set(&provider.providerTypeId);
                self.fields[ENDPOINT].set(&provider.defaultEndpoint);
                self.fields[AUTH_METHOD].set("");
                self.fields[API_KEY].set("");
                if !provider.authMethods.is_empty() {
                    self.focus_index = AUTH_METHOD;
                }
            }
            self.selector = None;
        }
    }

    fn open_auth_selector(&mut self) {
        let methods = self.auth_methods();
        if !methods.is_empty() {
            self.selector_index = methods
                .iter()
                .position(|method| method.id == self.fields[AUTH_METHOD].value)
                .unwrap_or(0);
            self.selector = Some(ProviderSelector::AuthMethod);
        }
    }

    fn confirm_auth_selection(&mut self) {
        if let Some(method) = self.auth_methods().get(self.selector_index) {
            let id = method.id.clone();
            if self.fields[AUTH_METHOD].value != id {
                self.fields[AUTH_METHOD].set(&id);
                self.fields[API_KEY].set("");
            }
            self.selector = None;
        }
    }

    fn auth_value(&self, text: TuiText) -> String {
        if let Some(method) = self.selected_auth_method() {
            format!("{} ({})", method.label, method.id)
        } else if self.fields[PROVIDER_TYPE].value.is_empty() {
            text.config_auth_choose_type().into()
        } else if !self.is_toolpkg() {
            text.config_auth_built_in().into()
        } else if self.selected_type().is_none() {
            text.config_auth_unavailable().into()
        } else {
            text.config_auth_choose_method().into()
        }
    }

    pub(super) fn render(&self, area: Rect, frame: &mut Frame, text: TuiText) {
        match self.selector {
            Some(ProviderSelector::Type) => return self.render_type_selector(area, frame),
            Some(ProviderSelector::AuthMethod) => return self.render_auth_selector(area, frame),
            None => {}
        }
        let visible_count = self.visible_count();
        let items: Vec<ListItem> = self.fields[..visible_count]
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let is_focused = i == self.focus_index;
                let label_style = if is_focused {
                    Style::default()
                        .fg(theme::ACCENT_STRONG)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme::ACCENT)
                };

                let value_line = if i == AUTH_METHOD || (i == API_KEY && !self.api_key_enabled()) {
                    let value = if i == AUTH_METHOD {
                        self.auth_value(text)
                    } else {
                        text.config_auth_api_key_disabled().to_string()
                    };
                    let style = if is_focused {
                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT)
                    } else {
                        Style::default().fg(theme::TEXT_SUBTLE)
                    };
                    Line::from(Span::styled(value, style))
                } else if is_focused && i != PROVIDER_TYPE {
                    if self.editing_field {
                        // In edit mode: show cursor
                        let cursor = field.cursor.min(field.value.len());
                        let max_visible = area.width.saturating_sub(3) as usize;
                        let value_width = field.value.width();

                        if value_width <= max_visible {
                            if field.value.is_empty() {
                                Line::from(Span::styled(
                                    " ",
                                    Style::default()
                                        .bg(theme::SELECTION_BG)
                                        .fg(theme::SELECTION_TEXT),
                                ))
                            } else if cursor < field.value.len() {
                                let next = field.next_boundary();
                                let before = field.value[..cursor].to_string();
                                let at = field.value[cursor..next].to_string();
                                let after = field.value[next..].to_string();
                                Line::from(vec![
                                    Span::styled(
                                        before,
                                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                                    ),
                                    Span::styled(
                                        at,
                                        Style::default()
                                            .bg(theme::SELECTION_BG)
                                            .fg(theme::SELECTION_TEXT),
                                    ),
                                    Span::styled(
                                        after,
                                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                                    ),
                                ])
                            } else {
                                Line::from(vec![
                                    Span::styled(
                                        field.value.clone(),
                                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                                    ),
                                    Span::styled(" ", Style::default().bg(theme::SELECTION_BG)),
                                ])
                            }
                        } else {
                            // Need horizontal scroll
                            let cursor_width = field.value[..cursor].width();
                            let target_offset = (max_visible * 2 / 3).saturating_sub(1);
                            let scroll_to = if cursor_width > target_offset {
                                cursor_width.saturating_sub(target_offset)
                            } else {
                                0usize
                            };

                            let byte_offset = {
                                let mut w = 0usize;
                                let mut bo = 0usize;
                                for (b, ch) in field.value.char_indices() {
                                    if w >= scroll_to {
                                        bo = b;
                                        break;
                                    }
                                    w += ch.width().unwrap_or(1);
                                    bo = b + ch.len_utf8();
                                }
                                bo
                            };

                            let visible_sub = &field.value[byte_offset..];
                            let visible_str = truncate_to_width(visible_sub, max_visible);

                            let cursor_in_visible =
                                cursor.saturating_sub(byte_offset).min(visible_str.len());
                            if let Some(cc) = visible_str[cursor_in_visible..].chars().next() {
                                let cv = &visible_str[..cursor_in_visible];
                                let cr = &visible_str[cursor_in_visible + cc.len_utf8()..];
                                Line::from(vec![
                                    Span::styled(
                                        cv.to_string(),
                                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                                    ),
                                    Span::styled(
                                        cc.to_string(),
                                        Style::default()
                                            .bg(theme::SELECTION_BG)
                                            .fg(theme::SELECTION_TEXT),
                                    ),
                                    Span::styled(
                                        cr.to_string(),
                                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                                    ),
                                ])
                            } else {
                                Line::from(vec![
                                    Span::styled(
                                        visible_str,
                                        Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                                    ),
                                    Span::styled(" ", Style::default().bg(theme::SELECTION_BG)),
                                ])
                            }
                        }
                    } else {
                        // Not editing: show value with highlight bg but no cursor
                        Line::from(Span::styled(
                            &field.value,
                            Style::default().bg(theme::ACCENT_BG).fg(theme::TEXT),
                        ))
                    }
                } else if is_focused && i == PROVIDER_TYPE {
                    // Provider Type: show with accent bg, hint to press Enter
                    Line::from(Span::styled(
                        &field.value,
                        Style::default()
                            .bg(theme::ACCENT_BG)
                            .fg(theme::TEXT)
                            .add_modifier(Modifier::BOLD),
                    ))
                } else if field.value.is_empty() {
                    Line::from(Span::styled(
                        "(empty)",
                        Style::default().fg(theme::TEXT_SUBTLE),
                    ))
                } else {
                    Line::from(Span::styled(
                        &field.value,
                        Style::default().fg(theme::TEXT_MUTED),
                    ))
                };

                ListItem::new(vec![
                    Line::from(Span::styled(field.label, label_style)),
                    value_line,
                ])
            })
            .collect();

        let mut state = ListState::default();
        state.select(Some(self.focus_index.min(visible_count.saturating_sub(1))));
        frame.render_stateful_widget(List::new(items), area, &mut state);
    }

    fn render_type_selector(&self, area: Rect, frame: &mut Frame) {
        if area.height == 0 {
            return;
        }
        // Search input
        let search_display = if self.type_selector_filter.is_empty() {
            Span::styled(
                "Type to filter provider types...",
                Style::default().fg(theme::TEXT_SUBTLE),
            )
        } else {
            Span::styled(&self.type_selector_filter, Style::default())
        };
        let search_line = Line::from(vec![
            Span::styled("> ", Style::default().fg(theme::ACCENT)),
            search_display,
        ]);
        frame.render_widget(Paragraph::new(search_line), Rect { height: 1, ..area });

        // Items list below search
        let list_area = Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        };
        if self.type_selector_filtered.is_empty() {
            frame.render_widget(
                Paragraph::new("No matching provider types")
                    .style(Style::default().fg(theme::TEXT_SUBTLE)),
                list_area,
            );
            return;
        }

        let items: Vec<ListItem> = self
            .type_selector_filtered
            .iter()
            .map(|&i| {
                let provider = &self.catalog[i];
                let authMethods = provider
                    .authMethods
                    .iter()
                    .map(|method| format!("{}:{}", method.id, method.kind))
                    .collect::<Vec<_>>()
                    .join(", ");
                let package = provider
                    .pluginPackageName
                    .as_deref()
                    .map(|name| format!(" package={name}"))
                    .unwrap_or_default();
                let auth = if authMethods.is_empty() {
                    String::new()
                } else {
                    format!(" auth={authMethods}")
                };
                ListItem::new(Line::from(format!(
                    "[{}] {} ({}){}{}",
                    provider.category,
                    provider.displayNames.get("en").unwrap_or(&provider.displayName),
                    provider.providerTypeId,
                    package,
                    auth
                )))
            })
            .collect();

        self.render_selector(items, list_area, frame);
    }

    fn render_auth_selector(&self, area: Rect, frame: &mut Frame) {
        let items = self
            .auth_methods()
            .iter()
            .map(|method| ListItem::new(format!("{} ({}, {})", method.label, method.id, method.kind)))
            .collect();
        self.render_selector(items, area, frame);
    }

    fn render_selector(&self, items: Vec<ListItem<'_>>, area: Rect, frame: &mut Frame) {
        let mut state = ListState::default();
        state.select(Some(self.selector_index));
        frame.render_stateful_widget(
            List::new(items)
                .highlight_style(
                    Style::default()
                        .bg(theme::ACCENT_BG)
                        .fg(theme::TEXT)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol(">> "),
            area,
            &mut state,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolpkg_auth_picker_can_confirm_none() {
        let mut form = FormState::new_create(vec![ProviderCatalogEntry {
            providerTypeId: "toolpkg:example:provider".into(),
            displayName: "Example provider".into(),
            category: "custom".into(),
            displayNames: Default::default(),
            logoAsset: None,
            logoColored: false,
            pluginPackageName: Some("example".into()),
            authMethods: vec![
                ProviderAuthMethod {
                    id: "api_key".into(),
                    kind: "api_key".into(),
                    label: "API Key".into(),
                    labels: Default::default(),
                },
                ProviderAuthMethod {
                    id: "none".into(),
                    kind: "none".into(),
                    label: "No authentication".into(),
                    labels: Default::default(),
                },
            ],
            defaultEndpoint: "http://localhost:1234/v1/chat/completions".into(),
            endpointOptions: Vec::new(),
            operations: Vec::new(),
            models: Vec::new(),
            officialPricingSchedule: None,
        }]);
        form.fields[NAME].set("Example");
        form.move_focus(1);
        form.activate_field(); // Open the provider type picker.
        form.activate_field(); // Select the ToolPkg type.
        assert!(form
            .draft_profile(None)
            .unwrap_err()
            .contains("Select an auth method"));

        form.activate_field(); // Open the auth method picker.
        form.move_focus(1);
        form.activate_field(); // Select the second method, `none`.
        let profile = form.draft_profile(None).unwrap();
        assert_eq!(profile.authMethodId.as_deref(), Some("none"));
        assert!(!form.api_key_enabled());
    }
}
