//! Bounded model views over the existing VFS and typed SDK results.
use super::*;
use operit_host_api::FileInfo;
use operit_tools::tools::ToolResultDataClasses::JsonResultData;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const DEFAULT_LINES: usize = 120;
const DEFAULT_BYTES: usize = 4096;
const MAX_SCAN_BYTES: u64 = 8 * 1024 * 1024;
const SEARCH_BYTES: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 100;
const LIST_BYTES: usize = 8192;

/// Presentation never grants access. A remote page request reaches the same executor
/// via core.tools, whose direct SDK contract otherwise returns unpaged typed data.
pub(super) fn requested(tool: &AITool) -> bool {
    tool.parameters.iter().any(|p| {
        (p.name == "result_format" && p.value == "page") || match tool.name.as_str() {
            "read_file" => matches!(p.name.as_str(), "query" | "byte_offset" | "max_bytes" | "version"),
            "list_files" | "find_files" => matches!(p.name.as_str(), "filter" | "limit" | "offset" | "version"),
            _ => false,
        }
    })
}

fn view(display: ToolResultData, model: Value) -> ToolResultData {
    ToolResultData::presented(display, ToolResultData::JsonResultData(JsonResultData { value: model }))
}

/// The model sees a machine-readable cause as well as the Host's diagnostic.
pub(super) fn finish(result: &mut ToolResult, storage: Arc<dyn RuntimeStorageHost>) {
    if let Some(message) = result.error.as_deref() {
        let tag = message.strip_prefix('[').and_then(|rest| rest.split_once(']')).map(|(tag, _)| tag)
            .filter(|tag| !tag.is_empty() && tag.len() < 48 && tag.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        let code = if let Some(tag) = tag {
            tag
        } else if message.contains("Relative file paths require") {
            "directory_required"
        } else if message.contains("permission denied") || message.contains("Permission denied") || message.contains("Access is denied") {
            "permission_denied"
        } else if message.contains("protected application data") {
            "protected_path"
        } else if message.contains("does not exist") || message.contains("No such file") {
            "not_found"
        } else if message.contains("timed out") {
            "device_timeout"
        } else {
            "file_operation_failed"
        };
        let model = json!({"state":"failed", "code":code});
        let display = std::mem::replace(&mut result.result, stringResultData(""));
        result.result = view(display, model);
        return;
    }
    if let ToolResultData::PresentedResultData(data) = &mut result.result {
        if let ToolResultData::JsonResultData(model) = data.model.as_mut() {
            if let Some(object) = model.value.as_object_mut() {
                if !object.contains_key("nodeId") {
                    // A standalone Host may have no Core identity. Never invent a peer ID.
                    let identity = operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage).identity();
                    object.insert("nodeId".into(), json!(identity.ok().map(|node| node.nodeId)));
                }
            }
        }
    }
}

/// Host modification times can be coarse. This is a weak validator, never a content hash.
pub(super) fn version(size: i64, modified: &str) -> String {
    format!("W/{size}@{modified}")
}

pub(super) fn stat(info: FileInfoData) -> ToolResultData {
    let model = json!({
        "path": info.path, "exists": info.exists, "fileType": info.fileType,
        "size": info.size, "permissions": info.permissions, "lastModified": info.lastModified,
        "version": info.exists.then(|| version(info.size, &info.lastModified)),
    });
    view(ToolResultData::FileInfoData(info), model)
}

pub(super) fn mutation(
    data: FileApplyResultData, bytes: usize, changed: Option<bool>, after: Result<FileInfo, String>,
) -> ToolResultData {
    let mut model = json!({
        "path": data.operation.path, "operation": data.operation.operation,
        "writtenBytes": bytes, "changed": changed,
    });
    // Failure to observe metadata after a committed write must never imply
    // that replaying an append is safe.
    match after {
        Ok(info) if info.exists => {
            model["size"] = json!(info.size);
            model["version"] = json!(version(info.size, &info.lastModified));
        }
        Ok(_) => model["metadataState"] = json!("missing_after_write"),
        Err(_) => model["metadataState"] = json!("stat_failed_after_write"),
    }
    view(ToolResultData::FileApplyResultData(data), model)
}

pub(super) fn share(data: FileOperationData) -> ToolResultData {
    let model = json!({"path":data.path, "operation":"share", "state":"system_share_requested"});
    view(ToolResultData::FileOperationData(data), model)
}

fn unsigned(tool: &AITool, name: &str) -> Result<Option<u64>, String> {
    optionalParameterValue(tool, name).map(|raw| {
        raw.parse::<u64>().map_err(|_| format!("[invalid_range] {name} must be a nonnegative integer"))
    }).transpose()
}

#[derive(Debug)]
struct Window {
    offset: usize,
    position: Option<u64>,
    lines: usize,
    bytes: usize,
    query: Option<String>,
    version: Option<String>,
}

impl Window {
    fn parse(tool: &AITool) -> Result<Self, String> {
        let (offset, limit) = modelReadRange(tool)?;
        let position = unsigned(tool, "byte_offset")?;
        if position.is_some_and(|offset| offset > i64::MAX as u64) {
            return Err("[invalid_range] byte_offset exceeds the Host range".into());
        }
        if position.is_some() && offset != 1 {
            return Err("[invalid_range] byte_offset is absolute. Omit the line offset when using it.".into());
        }
        let bytes = positiveLineParameter(tool, "max_bytes")?.unwrap_or(DEFAULT_BYTES);
        if !(4..=MAX_MODEL_READ_BYTES).contains(&bytes) {
            return Err(format!("[invalid_range] max_bytes must be between 4 and {MAX_MODEL_READ_BYTES}"));
        }
        let query = optionalParameterValue(tool, "query");
        if query.as_deref().is_some_and(|q| q.trim().is_empty() || q.len() > bytes.min(512) || q.contains(['\r', '\n'])) {
            return Err("[invalid_query] Use a nonblank single-line literal of at most min(max_bytes,512) bytes".into());
        }
        Ok(Self {
            offset, position, bytes, query, version: optionalParameterValue(tool, "version"),
            lines: limit.unwrap_or(DEFAULT_LINES).min(MAX_MODEL_READ_LINES),
        })
    }

    fn check(&self, info: &FileInfo) -> Result<String, String> {
        if !info.exists { return Err(format!("[not_found] File does not exist: {}", info.path)); }
        if info.fileType == "directory" {
            return Err(format!("[is_directory] Use list_files for {}", info.path));
        }
        let current = version(info.size, &info.lastModified);
        if self.version.as_ref().is_some_and(|expected| *expected != current) {
            return Err(format!("[version_changed] File changed. Restart at offset 1 with version {current}."));
        }
        Ok(current)
    }
}

#[derive(Debug)]
struct Page {
    text: String,
    start: u64,
    line: Option<usize>,
    more: bool,
    partial: bool,
    matched: Option<bool>,
    next_byte: Option<u64>,
}

impl Page {
    fn data(self, path: String, size: i64, version: String, source: &str) -> ToolResultData {
        let lines = self.text.lines().count();
        let next = self.line.filter(|_| self.more && !self.partial && lines > 0)
            .and_then(|line| line.checked_add(lines));
        let mut model = json!({
            "path": path, "size": size, "version": version, "source": source,
            "offset": self.line, "byteOffset": self.start, "returnedBytes": self.text.len(),
            "returnedLines": lines, "truncated": self.more, "nextOffset": next,
            "nextByteOffset": self.next_byte, "content": self.text,
        });
        if self.partial { model["partialLine"] = json!(true); }
        if let Some(found) = self.matched { model["matched"] = json!(found); }
        view(ToolResultData::FileContentData(FileContentData {
            path, size, content: self.text,
        }), model)
    }
}

/// A byte cursor seeks at the Host boundary. A line-only random seek has no index,
/// so cap its work and tell the caller how far the scan got.
fn read_page(mut reader: impl BufRead, window: &Window) -> Result<Page, String> {
    let io = |e: std::io::Error| format!("[read_failed] {e}");
    let mut start = window.position.unwrap_or(0);
    let mut line = window.position.is_none().then_some(window.offset);
    let sample = reader.fill_buf().map_err(io)?;
    if start > 0 && sample.is_empty() {
        return Err(format!("[offset_out_of_range] byte_offset {start} is beyond the readable file"));
    }
    if sample.first().is_some_and(|byte| *byte & 0xc0 == 0x80) {
        return Err("[invalid_utf8_boundary] byte_offset must start on a UTF-8 character".into());
    }
    if !ranges::text_sample(sample) {
        return Err("[binary_file] Use read_file_binary for binary files".into());
    }
    for _ in 1..window.offset {
        let consumed = Read::by_ref(&mut reader).take(MAX_SCAN_BYTES - start)
            .skip_until(b'\n').map_err(io)?;
        if consumed == 0 { return Err("[offset_out_of_range] offset is beyond end of file".into()); }
        start += consumed as u64;
        if start >= MAX_SCAN_BYTES {
            return Err("[scan_limit] Line lookup reached 8 MiB. Use byte_offset or query to limit the scan.".into());
        }
    }
    if window.offset > 1 && reader.fill_buf().map_err(io)?.is_empty() {
        return Err("[offset_out_of_range] offset is beyond end of file".into());
    }

    // Search a bounded UTF-8 window. Retain enough overlap to find a literal split
    // between pages, including a match inside a single multi-megabyte line.
    if let Some(query) = window.query.as_deref() {
        const SEARCH_BLOCK: usize = 16 * 1024;
        let mut scanned = 0;
        let mut row = Vec::with_capacity(SEARCH_BLOCK + query.len() + 3);
        let mut inside_line = false;
        while scanned < SEARCH_BYTES {
            let count = Read::by_ref(&mut reader).take(SEARCH_BLOCK.min(SEARCH_BYTES - scanned) as u64)
                .read_until(b'\n', &mut row).map_err(io)?;
            if count == 0 { break; }
            scanned += count;
            let complete_line = row.ends_with(b"\n");
            let more = (!complete_line || scanned == SEARCH_BYTES)
                && !reader.fill_buf().map_err(io)?.is_empty();
            let text = utf8_window(&row, more && !complete_line)?;
            if let Some(index) = text.find(query) {
                let from = if inside_line || index + query.len() > window.bytes.min(MAX_MODEL_READ_BYTES / 6) {
                    index
                } else { 0 };
                let joined = Cursor::new(&row[from..]).chain(reader);
                return take_page(joined, window, start + from as u64, line, inside_line || from > 0);
            }
            if !complete_line && !more { start += row.len() as u64; break; }
            // A literal cannot cross a newline. In a long line retain only a
            // possible match prefix, including an unfinished UTF-8 scalar.
            let advance = if complete_line { row.len() } else {
                utf8Prefix(text, text.len().saturating_sub(query.len() - 1)).len()
            };
            start += advance as u64;
            if scanned == SEARCH_BYTES && more {
                return Ok(Page { text: String::new(), start: window.position.unwrap_or(0),
                    line: None, more: true, partial: false, matched: Some(false), next_byte: Some(start) });
            }
            if complete_line { line = line.and_then(|n| n.checked_add(1)); }
            inside_line = !complete_line;
            row.copy_within(advance.., 0);
            row.truncate(row.len() - advance);
        }
        return Ok(Page { text: String::new(), start, line: None, more: false,
            partial: false, matched: Some(false), next_byte: None });
    }
    take_page(reader, window, start, line, false)
}

fn utf8_window(bytes: &[u8], more: bool) -> Result<&str, String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(error) if more && error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).map_err(|e| e.to_string())
        }
        Err(error) => Err(format!("[invalid_utf8] {error}")),
    }
}

/// Keep source line endings so returnedBytes is also the exact byte-cursor advance.
fn take_page(
    mut reader: impl BufRead, window: &Window, start: u64, line: Option<usize>, mid_line: bool,
) -> Result<Page, String> {
    let io = |e: std::io::Error| format!("[read_failed] {e}");
    let mut bytes = Vec::with_capacity(window.bytes);
    for _ in 0..window.lines {
        let remaining = window.bytes - bytes.len();
        if remaining == 0 || Read::by_ref(&mut reader).take(remaining as u64)
            .read_until(b'\n', &mut bytes).map_err(io)? == 0 { break; }
    }
    let next = reader.fill_buf().map_err(io)?.first().copied();
    let mut more = next.is_some();
    if next == Some(b'\n') && bytes.last() == Some(&b'\r') && bytes.len() > 1 {
        bytes.pop();
    }
    let mut text = utf8_window(&bytes, more)?;
    // Count JSON escaping as well, so the common chat limit cannot split a cursor.
    let mut escaped = 0;
    for (index, ch) in text.char_indices() {
        escaped += match ch { '"' | '\\' => 2, '\0'..='\x1f' => 6, _ => ch.len_utf8() };
        if escaped > MAX_MODEL_READ_BYTES {
            text = &text[..index];
            more = true;
            break;
        }
    }
    if more && !text.ends_with('\n') {
        if let Some(index) = text.rfind('\n') { text = &text[..=index]; }
    }
    let partial = mid_line || (more && !text.ends_with('\n'));
    Ok(Page {
        start, line, more, partial, matched: window.query.as_ref().map(|_| true),
        next_byte: more.then_some(start + text.len() as u64), text: text.to_owned(),
    })
}

impl StandardFileSystemTools {
    pub(super) async fn read_page_result(&self, tool: &AITool, path: String) -> ToolResult {
        let vfs = self.vfs();
        let prepare = || {
            let window = Window::parse(tool)?;
            let info = vfs.fileInfo(&path).map_err(|e| format!("[stat_failed] {e}"))?;
            let version = window.check(&info)?;
            Ok::<_, String>((window, info, version))
        };
        let (window, info, version) = match prepare() {
            Ok(values) => values,
            Err(error) => return toolError(tool, String::new(), error),
        };
        let ext = fileExtension(&path);
        let special = isSpecialFileType(&ext);
        let position = window.position.unwrap_or(0);
        let page = if special {
            let direct = if isImageFileType(&ext) { parameterBool(tool, "direct_image") }
                else if let Some(kind) = media_kind(&ext) { parameterBool(tool, &format!("direct_{kind}")) }
                else { false };
            if direct && (window.position.is_some() || window.query.is_some() || window.offset != 1) {
                return toolError(tool, String::new(), "[unsupported_range] Direct media links do not accept text ranges".into());
            }
            if let Some(kind) = media_kind(&ext).filter(|_| !direct && !parameterBool(tool, "text_only")) {
                let mime = mediaMimeType(kind, &ext);
                let model = json!({"path":path, "size":info.size, "version":version, "source":kind, "mime":mime});
                let content = media_description(kind, &path, info.size, &ext, mime);
                return successData(tool, view(ToolResultData::FileContentData(FileContentData {
                    path, content, size:info.size,
                }), model));
            }
            let result = self.read_special(tool, &vfs, &path, &ext, info.size).await;
            // Canonical media tags have quoted attributes. JSON escaping would
            // prevent the existing provider media parser from seeing the link.
            if !result.success || direct { return result; }
            let ToolResultData::FileContentData(data) = result.result else {
                return toolError(tool, String::new(), "[read_failed] Invalid document response".into());
            };
            let mut extracted = Cursor::new(data.content);
            extracted.set_position(position);
            read_page(extracted, &window)
        } else {
            let capacity = if window.offset > 1 || window.query.is_some() { 64 * 1024 } else { window.bytes.max(512) + 1 };
            let reader = VfsPageReader { vfs: &vfs, path: &path, offset: position };
            read_page(BufReader::with_capacity(capacity, reader), &window)
        };
        match page {
            Ok(page) => {
                if special || page.more || window.position.is_some() || window.query.is_some() || window.offset > 1 {
                    match vfs.fileInfo(&path) {
                        Ok(after) if after.exists && after.size == info.size && after.lastModified == info.lastModified => {}
                        Ok(_) => return toolError(tool, String::new(), "[version_changed] File changed during the read. Restart at offset 1.".into()),
                        Err(error) => return toolError(tool, String::new(), format!("[stat_failed] {error}")),
                    }
                }
                successData(tool, page.data(path, info.size, version, if special { "extracted" } else { "text" }))
            }
            Err(error) => toolError(tool, String::new(), error),
        }
    }
}

/// Directory and find pages use one-based positions in the filtered, sorted snapshot.
struct Listing {
    offset: usize,
    limit: usize,
    filter: Option<String>,
    version: Option<String>,
}

fn digest_field(hash: &mut Sha256, value: &str) {
    hash.update((value.len() as u64).to_le_bytes());
    hash.update(value.as_bytes());
}

/// Enumeration order can differ between calls. Fold independent entry digests
/// without sorting or making a second copy of the directory. Bind selection
/// options and the canonical node/path, but allow page size changes.
fn listing_version<T>(
    tool: &AITool, node: Option<&str>, path: &str, items: &[T],
    hash_item: impl Fn(&mut Sha256, &T),
) -> String {
    let mut sums = [0u64; 4];
    for item in items {
        let mut hash = Sha256::new();
        hash_item(&mut hash, item);
        for (sum, chunk) in sums.iter_mut().zip(hash.finalize().chunks_exact(8)) {
            *sum = sum.wrapping_add(u64::from_le_bytes(chunk.try_into().expect("eight-byte word")));
        }
    }
    let mut hash = Sha256::new();
    for field in [tool.name.as_str(), path] { digest_field(&mut hash, field); }
    if let Some(node) = node { digest_field(&mut hash, node); }
    for name in ["filter", "pattern", "max_depth", "use_path_pattern", "case_insensitive"] {
        if let Some(field) = tool.parameters.iter().find(|p| p.name == name) {
            digest_field(&mut hash, name);
            digest_field(&mut hash, &field.value);
        }
    }
    hash.update((items.len() as u64).to_le_bytes());
    for sum in sums { hash.update(sum.to_le_bytes()); }
    format!("D/{:x}", hash.finalize())
}

impl Listing {
    fn parse(tool: &AITool) -> Result<Self, String> {
        let offset = positiveLineParameter(tool, "offset")?.unwrap_or(1);
        let limit = positiveLineParameter(tool, "limit")?.unwrap_or(20).min(MAX_ENTRIES);
        let filter = optionalParameterValue(tool, "filter");
        if filter.as_ref().is_some_and(|value| value.len() > 256 || value.trim().is_empty()) {
            return Err("[invalid_filter] Use a nonblank filename substring of at most 256 bytes".into());
        }
        Ok(Self {
            offset, limit, filter: filter.map(|value| value.to_lowercase()),
            version: optionalParameterValue(tool, "version"),
        })
    }

    fn check_version(&self, version: &str) -> Result<(), String> {
        if self.version.as_deref().is_some_and(|prior| prior != version) {
            return Err("[stale_cursor] Directory or search selection changed. Restart at offset 1 without version.".into());
        }
        Ok(())
    }

    fn select<T>(
        &self, mut items: Vec<T>, compare: impl Fn(&T, &T) -> std::cmp::Ordering + Copy,
        project: impl Fn(&T) -> Value,
    ) -> Result<(Vec<T>, Vec<Value>, Option<usize>), String> {
        let total = items.len();
        if self.offset > total.max(1) {
            return Err(format!("[offset_out_of_range] offset exceeds {total} matching entries"));
        }
        // The Host enumerates the directory once. Partition it in linear time
        // and only sort the requested page, even for a high offset.
        let start = self.offset - 1;
        if start > 0 { items.select_nth_unstable_by(start, compare); }
        let page = &mut items[start..];
        if page.len() > self.limit { page.select_nth_unstable_by(self.limit, compare); }
        let count = page.len().min(self.limit);
        page[..count].sort_unstable_by(compare);
        let mut entries = Vec::new();
        let mut rows = Vec::new();
        let mut bytes = 0;
        for item in items.into_iter().skip(self.offset - 1).take(self.limit) {
            let row = project(&item);
            let cost = row.to_string().len() + 1;
            if bytes + cost > LIST_BYTES {
                if entries.is_empty() { return Err("[entry_too_large] Narrow the search path".into()); }
                break;
            }
            entries.push(item);
            rows.push(row);
            bytes += cost;
        }
        let next = self.offset + entries.len();
        Ok((entries, rows, (next <= total).then_some(next)))
    }
}

pub(super) fn directory(
    tool: &AITool, path: String, mut entries: Vec<FileEntry>, node: Option<String>,
) -> Result<ToolResultData, String> {
    let page = Listing::parse(tool)?;
    if let Some(filter) = page.filter.as_deref() {
        entries.retain(|entry| entry.name.to_lowercase().contains(filter));
    }
    let version = listing_version(tool, node.as_deref(), &path, &entries, |hash, entry| {
        digest_field(hash, &entry.name);
        hash.update([u8::from(entry.isDirectory)]);
        hash.update(entry.size.to_le_bytes());
        digest_field(hash, &entry.lastModified);
        digest_field(hash, &entry.permissions);
    });
    page.check_version(&version)?;
    let total = entries.len();
    let (selected, rows, next) = page.select(entries, |a, b| a.name.cmp(&b.name), |entry| {
        if entry.isDirectory { json!({"name":entry.name, "isDirectory":true}) }
        else { json!({"name":entry.name, "size":entry.size, "isDirectory":false}) }
    })?;
    let model = json!({
        "path":path, "nodeId":node, "version":version, "offset":page.offset, "total":total, "returned":rows.len(),
        "nextOffset": next, "truncated":next.is_some(), "entries":rows,
    });
    Ok(view(ToolResultData::DirectoryListingData(DirectoryListingData {
        path, entries: selected.iter().map(toolFileEntry).collect(),
    }), model))
}

pub(super) fn find(
    tool: &AITool, path: String, pattern: String, files: Vec<String>, node: Option<String>,
) -> Result<ToolResultData, String> {
    let page = Listing::parse(tool)?;
    let version = listing_version(tool, node.as_deref(), &path, &files, |hash, file| digest_field(hash, file));
    page.check_version(&version)?;
    let total = files.len();
    let (files, rows, next) = page.select(files, String::cmp, |path| json!(path))?;
    let model = json!({
        "path":path, "nodeId":node, "version":version, "offset":page.offset, "total":total, "returned":rows.len(),
        "nextOffset": next, "truncated":next.is_some(), "files":rows,
    });
    Ok(view(ToolResultData::FindFilesResultData(FindFilesResultData { path, pattern, files }), model))
}

pub(super) fn grep_request(tool: &AITool) -> Result<(usize, usize), String> {
    let context = unsigned(tool, "context_lines")?.unwrap_or(1).min(8) as usize;
    let matches = positiveLineParameter(tool, "max_results")?.unwrap_or(12).min(MAX_ENTRIES);
    Ok((context, matches))
}

pub(super) fn grep(mut data: GrepResultData, limit: usize) -> ToolResultData {
    let mut rows = Vec::new();
    let mut used = 0;
    let mut clipped = false;
    // A host match can contain an entire minified line. Bound the display and
    // model together, and keep line numbers usable with read_file.
    for file in &mut data.matches {
        file.lineMatches.retain_mut(|hit| {
            if used >= LIST_BYTES { clipped = true; return false; }
            let len = utf8Prefix(&hit.lineContent, 512).len();
            clipped |= len < hit.lineContent.len();
            if len < hit.lineContent.len() {
                hit.lineContent = hit.lineContent[..len].to_owned();
            }
            if let Some(context) = &mut hit.matchContext {
                let len = utf8Prefix(context, 768).len();
                clipped |= len < context.len();
                if len < context.len() { *context = context[..len].to_owned(); }
            }
            let mut row = json!({"path":file.filePath, "line":hit.lineNumber, "text":hit.lineContent});
            if let Some(context) = &hit.matchContext { row["context"] = json!(context); }
            used += row.to_string().len() + 1;
            if used > LIST_BYTES { clipped = true; return false; }
            rows.push(row);
            true
        });
    }
    data.matches.retain(|file| !file.lineMatches.is_empty());
    let model = json!({
        "path": data.searchPath, "filesSearched":data.filesSearched, "returned":rows.len(),
        "limitReached":data.totalMatches as usize >= limit, "truncated":clipped,
        "matches":rows,
    });
    view(ToolResultData::GrepResultData(data), model)
}

pub(super) fn validate(tool: &AITool, operation: &FileSystemToolOperation) -> Result<(), String> {
    match operation {
        FileSystemToolOperation::ReadFile => { Window::parse(tool)?; }
        FileSystemToolOperation::ListFiles | FileSystemToolOperation::FindFiles => {
            Listing::parse(tool)?;
            if *operation == FileSystemToolOperation::FindFiles {
                if optionalParameterValue(tool, "filter").is_some() {
                    return Err("[invalid_filter] find_files uses pattern to filter paths".into());
                }
                if let Some(raw) = optionalParameterValue(tool, "max_depth") {
                    if !raw.parse::<i32>().is_ok_and(|depth| depth >= -1) {
                        return Err("[invalid_range] max_depth must be -1 or a nonnegative integer".into());
                    }
                }
            }
        }
        FileSystemToolOperation::WriteFile => {
            if !tool.parameters.iter().any(|p| matches!(p.name.as_str(), "content" | "new")) {
                return Err("[invalid_payload] Supply content explicitly, including for an empty file".into());
            }
            if optionalParameterValue(tool, "append").is_some_and(|value| !matches!(value.to_ascii_lowercase().as_str(), "true" | "false")) {
                return Err("[invalid_payload] append must be true or false".into());
            }
        }
        FileSystemToolOperation::GrepCode => { grep_request(tool)?; }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
#[path = "StandardFileSystemTools.pages_tests.rs"]
mod tests;
