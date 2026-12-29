//! Bounded reads common to model, SDK and command-line file requests.
use super::*;

// These are encoded input limits, not decompressed or decoded sizes. Keep
// individual Host reads below the document provider's range request ceiling.
pub(super) const CHUNK: usize = 256 * 1024;
pub(super) const DOCUMENT_BYTES: usize = 32 * 1024 * 1024;
pub(super) const IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MEDIA_BYTES: usize = 20 * 1024 * 1024;
pub(super) const EDIT_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn needs_preview(size: i64, length: usize, append: bool) -> bool {
    !append && (0..=ToolExecutionLimits::MAX_FILE_READ_BYTES as i64).contains(&size)
        && length <= ToolExecutionLimits::MAX_FILE_READ_BYTES
}

/// Verify small content exactly. Large files use metadata only, avoiding a
/// complete reread and any expensive seek over a document-provider stream.
pub(super) fn verify_text(
    info: &operit_host_api::FileInfo, start: Option<u64>, payload: &[u8],
    read: impl FnOnce(u64, usize) -> Result<Vec<u8>, String>,
) -> Result<&'static str, String> {
    if !info.exists || info.fileType != "file" {
        return Err("destination is missing or is not a regular file".into());
    }
    let Some(start) = start else { return Ok("existence"); };
    let expected = start.checked_add(payload.len() as u64).ok_or("write size overflow")?;
    if info.size >= 0 && expected != info.size as u64 {
        return Err(format!("expected {expected} bytes, observed {}", info.size));
    }
    if expected <= ToolExecutionLimits::MAX_FILE_READ_BYTES as u64 {
        if read(start, payload.len() + 1)?.as_slice() != payload {
            return Err("stored bytes differ from the submitted text".into());
        }
        Ok("content")
    } else if info.size < 0 {
        Ok("existence")
    } else {
        Ok("size")
    }
}

/// A short Host read may end halfway through the first character. Only classify
/// complete scalars. The actual reader still validates the final UTF-8 sequence.
pub(super) fn text_sample(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(512)];
    let complete = match std::str::from_utf8(sample) {
        Err(error) if error.error_len().is_none() => &sample[..error.valid_up_to()],
        _ => sample,
    };
    FileUtils::isTextLikeSample(complete, complete.len())
}

/// The metadata is advisory (some virtual files report zero or unknown sizes).
/// Probe one byte beyond the limit and never issue an unbounded read.
fn collect_limited(mut reader: impl Read, size: i64, cap: usize, kind: &str) -> Result<Vec<u8>, String> {
    let oversized = || format!("[{kind}_too_large] {kind} input exceeds {cap} bytes");
    if size > cap as i64 { return Err(oversized()); }
    let mut output = Vec::with_capacity(size.max(0) as usize);
    let block = if size > 0 { (size as usize + 1).clamp(4096, CHUNK) } else { CHUNK };
    let mut buffer = vec![0; block.min(cap + 1)];
    loop {
        let wanted = buffer.len().min(cap - output.len() + 1);
        let n = reader.read(&mut buffer[..wanted]).map_err(|e| format!("[read_failed] {e}"))?;
        if n == 0 { return Ok(output); }
        if n > cap - output.len() { return Err(oversized()); }
        output.extend_from_slice(&buffer[..n]);
    }
}

pub(super) fn bounded_bytes(
    vfs: &VisualFileSystem, path: &str, size: i64, cap: usize, kind: &str,
) -> Result<Vec<u8>, String> {
    collect_limited(VfsPageReader { vfs, path, offset: 0 }, size, cap, kind)
}

/// The legacy read_file_part contract requires an exact totalLines. Count the
/// tail without retaining it, even for a single extremely long unterminated line.
pub(super) fn numbered(
    path: &str, mut reader: impl Read, start: usize, end: usize,
) -> Result<FilePartContentData, String> {
    if start == 0 || end < start { return Err("Invalid line range".into()); }
    // A normalized newline may take two source bytes. Keep just enough input
    // to fill the output budget and determine whether it was truncated.
    const KEEP: usize = 2 * ToolExecutionLimits::MAX_FILE_READ_BYTES + 4;
    let mut selected = String::new();
    let mut clipped = false;
    let mut total = 0usize;
    let mut unfinished = false;
    let mut buffer = vec![0; 64 * 1024 + 3];
    let mut pending = 0;
    let mut sampled = false;
    loop {
        let n = reader.read(&mut buffer[pending..]).map_err(|e| format!("[read_failed] {e}"))?;
        if n == 0 {
            if pending != 0 { return Err("[invalid_utf8] Incomplete UTF-8 sequence at EOF".into()); }
            break;
        }
        let count = pending + n;
        let valid = match std::str::from_utf8(&buffer[..count]) {
            Ok(_) => count,
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            Err(error) => return Err(format!("[invalid_utf8] {error}")),
        };
        if !sampled && valid > 0 {
            if !text_sample(&buffer[..valid]) {
                return Err("[binary_file] Use read_file_binary for binary files".into());
            }
            sampled = true;
        }
        let text = std::str::from_utf8(&buffer[..valid]).map_err(|error| error.to_string())?;
        for fragment in text.split_inclusive('\n') {
            if total >= start - 1 && total < end && !clipped {
                let part = utf8Prefix(fragment, KEEP - selected.len());
                selected.push_str(part);
                clipped = part.len() != fragment.len();
            }
            unfinished = !fragment.ends_with('\n');
            if !unfinished {
                total += 1;
                if total > i32::MAX as usize { return Err("[line_count_overflow] Use read_file with byte_offset".into()); }
            }
        }
        pending = count - valid;
        buffer.copy_within(valid..count, 0);
    }
    total += usize::from(unfinished);
    if total > i32::MAX as usize { return Err("[line_count_overflow] Use read_file with byte_offset".into()); }
    if start > total && !(start == 1 && total == 0) {
        return Err(format!("start_line {start} is beyond end of file ({total} lines total)"));
    }
    let mut returned_end = start - 1;
    let mut raw_bytes = 0;
    let mut numbered = String::new();
    let width = total.max(1).to_string().len();
    for (index, line) in selected.lines().enumerate() {
        let separator = usize::from(index > 0);
        let remaining = ToolExecutionLimits::MAX_FILE_READ_BYTES.saturating_sub(raw_bytes + separator);
        let fragment = utf8Prefix(line, remaining);
        if raw_bytes + separator > ToolExecutionLimits::MAX_FILE_READ_BYTES
            || (fragment.is_empty() && !line.is_empty())
            || numbered.len() + width + 3 + fragment.len() > ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS
        {
            clipped = true;
            break;
        }
        if separator > 0 { numbered.push('\n'); }
        returned_end = start + index;
        numbered.push_str(&format!("{returned_end:>width$}| {fragment}"));
        raw_bytes += separator + fragment.len();
        if fragment.len() < line.len() { clipped = true; break; }
    }
    if clipped { numbered.push_str("\n\n... (file content truncated) ..."); }
    Ok(FilePartContentData {
        path: path.into(), content: numbered, partIndex: 0, totalParts: 1,
        startLine: (start - 1) as i32, endLine: returned_end as i32, totalLines: total as i32,
    })
}

#[cfg(test)]
#[path = "StandardFileSystemTools.ranges_tests.rs"]
mod tests;
