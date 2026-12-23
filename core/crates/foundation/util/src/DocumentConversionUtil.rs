use std::io::{Cursor, Read};

use lopdf::Document;
use regex::Regex;
use zip::ZipArchive;

/// Converts supported document byte streams into plain text for file tools.
#[derive(Debug, Clone, Default)]
pub struct DocumentConversionUtil;

impl DocumentConversionUtil {
    /// Extracts plain text from a PDF, DOC, or DOCX byte stream.
    pub fn extractText(bytes: &[u8], extension: &str) -> Result<String, String> {
        match extension.trim().to_ascii_lowercase().as_str() {
            "pdf" => Self::extractPdfText(bytes),
            "docx" => Self::extractDocxText(bytes),
            "doc" => Self::extractDocText(bytes),
            value => Err(format!("Unsupported document extension: {value}")),
        }
    }

    /// Decodes page content in document order using each PDF font's character mapping.
    pub fn extractPdfText(bytes: &[u8]) -> Result<String, String> {
        let document = Document::load_mem(bytes).map_err(|error| format!("Invalid PDF: {error}"))?;
        if document.is_encrypted() {
            return Err("PDF requires a password".to_string());
        }

        let mut pages = Vec::new();
        let mut has_text = false;
        for number in document.get_pages().into_keys() {
            let text = document
                .extract_text(&[number])
                .map_err(|error| format!("Cannot extract PDF page {number}: {error}"))?;
            let text = normalizeExtractedText(&text);
            if text.is_empty() {
                pages.push(format!("[Page {number}]\n[No extractable text]"));
            } else {
                has_text = true;
                pages.push(format!("[Page {number}]\n{text}"));
            }
        }
        if !has_text {
            return Err("PDF contains no extractable text. Inspect rendered pages or use OCR.".into());
        }
        Ok(pages.join("\n\n"))
    }

    /// Extracts paragraph text from the WordprocessingML document entry in a DOCX archive.
    pub fn extractDocxText(bytes: &[u8]) -> Result<String, String> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|error| format!("Invalid DOCX archive: {error}"))?;
        let mut documentXml = String::new();
        archive
            .by_name("word/document.xml")
            .map_err(|error| format!("DOCX document.xml is missing: {error}"))?
            .read_to_string(&mut documentXml)
            .map_err(|error| format!("Unable to read DOCX document.xml: {error}"))?;

        let tokenRegex = Regex::new(
            r"(?is)<w:t\b[^>]*>.*?</w:t>|<w:tab\b[^>]*/>|<w:br\b[^>]*/>|</w:p\s*>",
        )
        .expect("DOCX token regex must compile");
        let mut text = String::new();
        for tokenMatch in tokenRegex.find_iter(&documentXml) {
            let token = tokenMatch.as_str();
            if token.starts_with("<w:t") {
                let Some(openEnd) = token.find('>') else {
                    continue;
                };
                let Some(closeStart) = token.rfind("</") else {
                    continue;
                };
                text.push_str(&decodeXmlEntities(&token[openEnd + 1..closeStart]));
            } else if token.starts_with("<w:tab") {
                text.push('\t');
            } else {
                text.push('\n');
            }
        }

        let text = normalizeExtractedText(&text);
        if text.is_empty() {
            return Err("DOCX contains no extractable text".to_string());
        }
        Ok(text)
    }

    /// Extracts visible ASCII and UTF-16LE runs from a legacy DOC stream.
    pub fn extractDocText(bytes: &[u8]) -> Result<String, String> {
        if bytes.len() < 8 || !bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            return Err("Invalid DOC compound document header".to_string());
        }

        let mut fragments = Vec::new();
        let mut ascii = String::new();
        let mut index = 0usize;
        while index < bytes.len() {
            let byte = bytes[index];
            if isVisibleDocByte(byte) {
                ascii.push(byte as char);
            } else {
                appendDocRun(&mut fragments, &mut ascii);
            }
            index += 1;
        }
        appendDocRun(&mut fragments, &mut ascii);

        let mut utf16 = String::new();
        index = 0;
        while index + 1 < bytes.len() {
            let low = bytes[index];
            let high = bytes[index + 1];
            if high == 0 && isVisibleDocByte(low) {
                utf16.push(low as char);
                index += 2;
            } else {
                appendDocRun(&mut fragments, &mut utf16);
                index += 1;
            }
        }
        appendDocRun(&mut fragments, &mut utf16);

        let text = normalizeExtractedText(&fragments.join("\n"));
        if text.is_empty() {
            return Err("DOC contains no extractable text".to_string());
        }
        Ok(text)
    }
}

/// Decodes the XML entities commonly present in WordprocessingML text runs.
fn decodeXmlEntities(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Reports whether a byte is a visible character or document whitespace.
fn isVisibleDocByte(byte: u8) -> bool {
    (32..=126).contains(&byte) || matches!(byte, b'\t' | b'\n' | b'\r')
}

/// Moves a sufficiently long legacy-DOC string run into the output fragments.
fn appendDocRun(fragments: &mut Vec<String>, run: &mut String) {
    let value = run.trim();
    if value.chars().count() >= 3 {
        fragments.push(value.to_string());
    }
    run.clear();
}

/// Normalizes extracted document text while preserving paragraph boundaries.
fn normalizeExtractedText(value: &str) -> String {
    let mut lines = Vec::new();
    let mut blankLines = 0usize;
    for line in value.lines().map(str::trim_end) {
        if line.trim().is_empty() {
            blankLines += 1;
            if blankLines <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blankLines = 0;
            lines.push(line.to_string());
        }
    }
    lines.join("\n").trim().to_string()
}
