use super::*;

/// Force a read boundary inside each UTF-8 scalar and CRLF pair.
struct ShortReads<R>(R, usize);
impl<R: Read> Read for ShortReads<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let size = self.1.min(buffer.len());
        self.0.read(&mut buffer[..size])
    }
}

#[test]
fn short_reads_preserve_utf8_blank_rows_and_crlf() {
    for block in 1..=8 {
        let source = ShortReads(Cursor::new("雪\r\n🦀\n\n末行"), block);
        let result = numbered("/test", source, 1, 4).unwrap();
        assert_eq!(result.content, "1| 雪\n2| 🦀\n3| \n4| 末行");
        assert_eq!((result.startLine, result.endLine, result.totalLines), (0, 4, 4));
    }
}

#[test]
fn short_samples_allow_only_an_unfinished_utf8_suffix() {
    let text = "雪🦀".as_bytes();
    for end in 1..=text.len() { assert!(text_sample(&text[..end])); }
    assert!(!text_sample(&[0, 0, 0]));
    let invalid = ShortReads(Cursor::new(vec![b'a', b'\n', 0xe9, 0x9b]), 1);
    assert!(numbered("/test", invalid, 1, 2).err().unwrap().contains("invalid_utf8"));
}

#[test]
fn legacy_part_counts_tail_and_only_retains_the_requested_rows() {
    let large = std::io::repeat(b'x').take(4 * 1024 * 1024);
    let input = Cursor::new("first\n").chain(large).chain(Cursor::new("\nlast\n"));
    let result = numbered("/test", input, 3, 3).unwrap();
    assert_eq!(result.content, "3| last");
    assert_eq!(result.totalLines, 3);
    let many = std::io::repeat(b'\n').take(100_000);
    let result = numbered("/test", many, 1, 100_000).unwrap();
    assert_eq!(result.totalLines, 100_000);
    assert!(result.content.ends_with("... (file content truncated) ..."));
    assert!(result.content.len() < 65_000);
}

#[test]
fn appends_and_large_overwrites_do_not_read_the_previous_body_for_a_diff() {
    let cap = ToolExecutionLimits::MAX_FILE_READ_BYTES;
    assert!(!needs_preview(12, 1, true));
    assert!(!needs_preview(-1, 2, false));
    assert!(!needs_preview(10_000_000_000, 16, false));
    assert!(!needs_preview(1, cap + 1, false));
    assert!(needs_preview(cap as i64, cap, false));
}

#[test]
fn verify_small_appends_exactly_and_large_appends_by_size_only() {
    let mut info = operit_host_api::FileInfo {
        path: "/log".into(), exists: true, fileType: "file".into(), size: 13,
        owner: String::new(), group: String::new(), permissions: String::new(),
        lastModified: "1".into(), rawStatOutput: String::new(),
    };
    assert_eq!(verify_text(&info, Some(10), "雪".as_bytes(), |offset, len| {
        assert_eq!((offset, len), (10, 4));
        Ok("雪".as_bytes().to_vec())
    }).unwrap(), "content");
    assert!(verify_text(&info, Some(10), b"abc", |_, _| Ok(b"xyz".to_vec())).is_err());
    assert!(verify_text(&info, Some(10), b"longer", |_, _| panic!("wrong size")).is_err());
    info.size = 5_000_000_003;
    assert_eq!(verify_text(&info, Some(5_000_000_000), b"abc", |_, _| panic!("full read")).unwrap(), "size");
    info.exists = false;
    assert!(verify_text(&info, Some(0), b"", |_, _| panic!("missing file")).is_err());
}

#[test]
fn large_edits_keep_exact_bytes_without_allocating_a_line_diff() {
    for content in ["a".repeat(256 * 1024), "\n".repeat(100_000)] {
        let old = format!("begin{content}end");
        let original = format!("before\n{old}\nafter");
        let (modified, preview) = prepare_text_edit(&original, &old, "雪").unwrap();
        assert_eq!(modified, "before\n雪\nafter");
        assert!(preview.is_none());
    }
}

#[test]
fn source_size_is_checked_before_reading_and_also_during_streaming() {
    struct NeverRead;
    impl Read for NeverRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("oversized declared input must be rejected before the first read")
        }
    }
    assert!(collect_limited(NeverRead, 11, 10, "document").unwrap_err().contains("document_too_large"));
    for size in [-1, 0, 10] {
        let mut stream = Cursor::new(vec![b'a'; 128]);
        assert!(collect_limited(&mut stream, size, 10, "media").is_err());
        assert_eq!(stream.position(), 11);
    }
    let short = ShortReads(Cursor::new("雪🦀"), 1);
    assert_eq!(collect_limited(short, 7, 7, "image").unwrap(), "雪🦀".as_bytes());
}
