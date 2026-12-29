use super::*;
use operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName;

fn tool(name: &str, params: &[(&str, &str)]) -> AITool {
    AITool {
        name: name.into(),
        parameters: params.iter().map(|(key, value)| ToolParameter {
            name: (*key).into(), value: (*value).into(),
        }).collect(),
    }
}

fn window(params: &[(&str, &str)]) -> Window {
    Window::parse(&tool("read_file", params)).unwrap()
}

fn model(data: &ToolResultData) -> Value {
    serde_json::from_str(&data.toModelString()).unwrap()
}

#[test]
fn pages_preserve_bytes_and_typed_display_across_crlf_and_utf8() {
    let text = "a\r\n雪山\r\nb\nlast";
    let limits = window(&[("offset", "2"), ("limit", "2")]);
    let page = read_page(BufReader::with_capacity(3, Cursor::new(text)), &limits).unwrap();
    let data = page.data("/a".into(), text.len() as i64, "W/16@1".into(), "text");
    assert!(BuiltinToolName::ReadFile.accepts_runtime_result(&data));
    let ToolResultData::FileContentData(display) = data.displayData() else { panic!() };
    assert_eq!(display.content, "雪山\r\nb\n");
    let first = model(&data);
    assert_eq!(first["byteOffset"], 3);
    assert_eq!(first["returnedBytes"], 10);
    assert_eq!(first["returnedLines"], 2);
    assert_eq!(first["nextOffset"], 4);
    assert_eq!(first["nextByteOffset"], 13);
    assert_eq!(first["truncated"], true);
    let second = read_page(Cursor::new(&text.as_bytes()[13..]), &window(&[("byte_offset", "13")])).unwrap();
    assert_eq!(second.text, "last");
    assert!(!second.more);
    assert_eq!(second.next_byte, None);
}

#[test]
fn default_page_does_not_consume_the_rest_of_a_large_file() {
    let source = Cursor::new("row\n".repeat(100_000));
    let mut input = BufReader::with_capacity(1024, source);
    let page = read_page(&mut input, &window(&[])).unwrap();
    assert_eq!(page.text.lines().count(), DEFAULT_LINES);
    assert!(input.get_ref().position() <= 1024);
    assert!(page.more);
    assert_eq!(page.next_byte, Some((DEFAULT_LINES * 4) as u64));
    let high = read_page(Cursor::new("only this suffix"), &window(&[("byte_offset", "900000000")])).unwrap();
    assert_eq!(high.start, 900_000_000);
    assert_eq!(high.text, "only this suffix");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn vfs_byte_cursor_starts_at_the_requested_position_without_sampling_the_head() {
    let root = std::env::temp_dir().join(format!("operit-window-{}", uuid::Uuid::new_v4()));
    let vfs = VisualFileSystem::builtinOnly(
        Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()),
        root.join("runtime"), root.join("workspaces"),
    );
    let path = "/operitapp/workspaces/fixture/big.txt";
    let prefix = 256 * 1024;
    let mut bytes = vec![b'x'; prefix];
    bytes.extend_from_slice("雨天\r\nnext".as_bytes());
    vfs.writeFileBytes(path, &bytes).unwrap();
    let limits = window(&[("byte_offset", &prefix.to_string()), ("limit", "1")]);
    let mut input = BufReader::with_capacity(32, VfsPageReader {
        vfs:&vfs, path, offset:limits.position.unwrap(),
    });
    let page = read_page(&mut input, &limits).unwrap();
    assert_eq!(page.text, "雨天\r\n");
    assert_eq!(page.next_byte, Some(prefix as u64 + 8));
    assert_eq!(input.get_ref().offset, bytes.len() as u64);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn grep_previews_keep_reusable_line_numbers_and_flag_clipped_content() {
    let data = grep(GrepResultData {
        searchPath: "/src".into(), pattern: "key".into(), totalMatches: 1, filesSearched: 4,
        matches: vec![GrepFileMatch {
            filePath: "/src/lib".into(), lineMatches: vec![GrepLineMatch {
                lineNumber: 12, lineContent: format!("key{}", "雪".repeat(4000)),
                matchContext: Some("🪴".repeat(1000)),
            }],
        }],
    }, 1);
    let result = model(&data);
    assert_eq!(result["matches"][0]["line"], 12);
    assert_eq!(result["truncated"], true);
    assert_eq!(result["limitReached"], true);
    assert!(result["matches"][0]["text"].as_str().unwrap().len() <= 512);
    assert!(result["matches"][0]["context"].as_str().unwrap().len() <= 768);
    assert!(BuiltinToolName::GrepCode.accepts_runtime_result(&data));
}

#[test]
fn partial_long_lines_always_advance_on_utf8_boundaries() {
    let text = format!("{}\r\nlast", "雪🪴".repeat(32));
    let mut combined = String::new();
    let mut offset = 0;
    loop {
        let limits = window(&[("byte_offset", &offset.to_string()), ("max_bytes", "7")]);
        let page = read_page(Cursor::new(&text.as_bytes()[offset..]), &limits).unwrap();
        assert!(page.text.len() <= 7 && !page.text.is_empty());
        combined.push_str(&page.text);
        let Some(next) = page.next_byte else { break; };
        assert!(next as usize > offset);
        offset = next as usize;
    }
    assert_eq!(combined, text);
    let cut = read_page(Cursor::new("雪".repeat(4096)), &window(&[])).unwrap();
    assert!(cut.partial);
    assert!(cut.text.len() <= DEFAULT_BYTES);
    let data = cut.data("/x".into(), 12288, "test".into(), "text");
    assert!(model(&data)["nextOffset"].is_null());
    assert_eq!(model(&data)["nextByteOffset"], 4095);
}

#[test]
fn literal_location_handles_headings_and_search_window_overlap() {
    let heading = read_page(Cursor::new("title\n## 节一\nbody\n## two"), &window(&[
        ("query", "## 节一"), ("limit", "2")
    ])).unwrap();
    assert_eq!(heading.line, Some(2));
    assert_eq!(heading.text, "## 节一\nbody\n");
    assert_eq!(heading.matched, Some(true));
    let text = format!("{}雪山\n", "x".repeat(SEARCH_BYTES - 2));
    let first = read_page(Cursor::new(text.as_bytes()), &window(&[("query", "雪山")])).unwrap();
    assert_eq!(first.matched, Some(false));
    let next = first.next_byte.unwrap() as usize;
    assert!(next > 0 && text.is_char_boundary(next));
    let second = read_page(Cursor::new(&text.as_bytes()[next..]), &window(&[
        ("byte_offset", &next.to_string()), ("query", "雪山")
    ])).unwrap();
    assert_eq!(second.matched, Some(true));
    assert!(second.text.contains("雪山"));
    let missing = read_page(Cursor::new("alpha\nbeta"), &window(&[("query", "absent")])).unwrap();
    assert_eq!(missing.matched, Some(false));
    assert!(!missing.more && missing.text.is_empty());
}

#[test]
fn stale_versions_and_bad_ranges_do_not_become_successful_empty_reads() {
    let info = FileInfo { path: "/virtual/project/a".into(), exists: true, fileType: "file".into(),
        size: 20, lastModified: "100".into(), permissions: String::new(), owner: String::new(),
        group: String::new(), rawStatOutput: String::new() };
    let current = version(20, "100");
    assert_eq!(window(&[("version", &current)]).check(&info).unwrap(), current);
    assert!(window(&[("version", "W/19@100")]).check(&info).unwrap_err().contains("version_changed"));
    for (key, value) in [("offset", "0"), ("limit", "-1"), ("max_bytes", "3"),
        ("byte_offset", "1.2"), ("query", "\n")] {
        assert!(Window::parse(&tool("read_file", &[(key, value)])).is_err());
    }
    assert!(Window::parse(&tool("read_file", &[("offset","5"), ("byte_offset","6")])).is_err());
    assert!(read_page(Cursor::new("a\n"), &window(&[("offset","2")])).is_err());
    assert!(read_page(Cursor::new(&[0x80u8, b'a'][..]), &window(&[("byte_offset","1")])).is_err());
    let empty = read_page(Cursor::new(""), &window(&[])).unwrap();
    assert!(!empty.more && empty.text.is_empty());
}

#[test]
fn directory_filters_before_sort_and_cursor_and_preserves_sdk_types() {
    let entry = |name: &str| FileEntry {
        name: name.into(), isDirectory: false, size: 7, permissions: "rw-".into(), lastModified: "100".into()
    };
    let listing = || vec![entry("z.rs"), entry("a.ts"), entry("A.RS"), entry("demo.rs")];
    let first = directory(&tool("list_files", &[("filter", ".rs"), ("limit", "2")]), "/src".into(), listing(), None).unwrap();
    assert!(BuiltinToolName::ListFiles.accepts_runtime_result(&first));
    let rows = model(&first);
    assert_eq!(rows["entries"][0]["name"], "A.RS");
    assert_eq!(rows["entries"][1]["name"], "demo.rs");
    assert!(rows["entries"][0].get("permissions").is_none());
    assert_eq!(rows["nextOffset"], 3);
    assert_eq!(rows["total"], 3);
    let second = directory(&tool("list_files", &[("filter", ".rs"), ("offset", "3")]), "/src".into(), listing(), None).unwrap();
    assert_eq!(model(&second)["entries"][0]["name"], "z.rs");
    assert!(model(&second)["nextOffset"].is_null());
    let empty = directory(&tool("list_files", &[("filter","none")]), "/src".into(), listing(), None).unwrap();
    assert_eq!(model(&empty)["total"], 0);
    let large = (0..100).map(|i| format!("/src/{i:03}{}", "雪".repeat(100))).collect();
    let found = find(&tool("find_files", &[("limit", "100")]), "/src".into(), "*".into(), large, None).unwrap();
    assert!(model(&found)["nextOffset"].as_u64().unwrap() < 100);
    assert!(found.toModelString().len() < LIST_BYTES + 256);
}

#[test]
fn a_short_first_chunk_can_split_the_first_character_and_the_last_crlf() {
    let text = "雪🪴\r\nabc\r\n末";
    for width in 1..=4 {
        let reader = BufReader::with_capacity(width, Cursor::new(text));
        let page = read_page(reader, &window(&[("limit", "1")])).unwrap();
        assert_eq!(page.text, "雪🪴\r\n");
        assert_eq!(page.next_byte, Some(9));
        let reader = BufReader::with_capacity(width, Cursor::new("abc\r\n雪"));
        let page = read_page(reader, &window(&[("max_bytes", "4")])).unwrap();
        assert_eq!(page.text, "abc");
        assert_eq!(page.next_byte, Some(3));
    }
    let reader = BufReader::with_capacity(1, Cursor::new("雪"));
    assert_eq!(read_page(reader, &window(&[])).unwrap().text, "雪");
}

#[test]
fn a_literal_split_inside_a_multibyte_character_survives_block_boundaries() {
    let text = format!("{}雪🪴\r\nlast", "x".repeat(16 * 1024 - 1));
    let page = read_page(BufReader::with_capacity(7, Cursor::new(&text)),
        &window(&[("query", "雪🪴"), ("limit", "1")])).unwrap();
    assert_eq!(page.text, "雪🪴\r\n");
    assert_eq!(page.start, 16 * 1024 - 1);
    assert!(page.partial && page.more);
    assert_eq!(page.matched, Some(true));
}

#[test]
fn large_directory_snapshot_ignores_enumeration_order_but_rejects_stale_pages() {
    let listing = || (0..10_000).rev().map(|i| FileEntry {
        name: format!("{i:05}.txt"), isDirectory: false, size: 8,
        permissions: "r".into(), lastModified: "100".into(),
    }).collect::<Vec<_>>();
    let page = |args: &[(&str, &str)], files, node: &str| {
        directory(&tool("list_files", args), "/reports".into(), files, Some(node.into()))
    };
    let first = model(&page(&[("limit","3")], listing(), "node-a").unwrap());
    let version = first["version"].as_str().unwrap();
    assert_eq!(first["nextOffset"], 4);
    let mut files = listing();
    files.reverse();
    let args = [("offset","9999"), ("version",version)];
    let end = model(&page(&args, files, "node-a").unwrap());
    assert_eq!(end["returned"], 2);
    assert_eq!(end["entries"][0]["name"], "09998.txt");
    assert!(end["nextOffset"].is_null());
    let mut replaced = listing();
    replaced[9000].name = "replaced.txt".into();
    assert!(page(&args, replaced, "node-a").err().unwrap().contains("stale_cursor"));
    let mut removed = listing();
    removed.truncate(1);
    assert!(page(&args, removed, "node-a").err().unwrap().contains("stale_cursor"));
    assert!(page(&args, listing(), "node-b").is_err());
    assert!(page(&[("version", version), ("filter", ".txt")], listing(), "node-a").is_err());
}

#[test]
fn search_cursor_is_bound_to_the_selection_and_directory() {
    let search = |pattern: &str, path: &str, args: &[(&str, &str)]| {
        let mut request = tool("find_files", args);
        request.parameters.push(ToolParameter { name: "pattern".into(), value: pattern.into() });
        find(&request, path.into(), pattern.into(), vec!["/a/b".into(), "/a/a".into()], None)
    };
    let first = model(&search("*", "/a", &[("limit","1")]).unwrap());
    let args = [("version", first["version"].as_str().unwrap()), ("offset", "2")];
    assert_eq!(model(&search("*", "/a", &args).unwrap())["files"][0], "/a/b");
    assert!(search("*", "/b", &args).is_err());
    assert!(search("?", "/a", &args).is_err());
    assert!(search("*", "/a", &[("offset", "3")]).is_err());
}

#[test]
fn qualified_writes_cannot_skip_the_workspace_boundary_by_using_an_alias() {
    let write = |params: &[(&str, &str)], base: Option<&str>| {
        let spec = ToolAccessSpec {
            effect: ToolEffect::WRITE,
            boundary: ToolBoundary::FilePath { effect: ToolEffect::WRITE },
        };
        protect_addressed_write(spec, &tool("write_file", params), base).boundary
    };
    assert!(matches!(write(&[("path", "a.txt")], Some("/operitapp/workspaces/w")), ToolBoundary::FilePath { .. }));
    assert!(matches!(write(&[("path", "desk:/outside")], None), ToolBoundary::None));
    assert!(matches!(write(&[("path", "/outside"), ("node_id", "desk")], None), ToolBoundary::None));
    assert!(matches!(write(&[("path", "a.txt")], Some("desk:/outside")), ToolBoundary::None));
    let read = ToolAccessSpec {
        effect: ToolEffect::READ,
        boundary: ToolBoundary::FilePath { effect: ToolEffect::READ },
    };
    let scoped = protect_addressed_write(read, &tool("read_file", &[("path", "desk:/file")]), None);
    assert!(matches!(scoped.boundary, ToolBoundary::FilePath { effect: ToolEffect::READ }));
}

#[test]
fn invalid_append_must_never_be_treated_as_overwrite() {
    for (value, valid) in [("true", true), ("FALSE", true), ("yes", false), ("", false)] {
        let call = tool("write_file", &[("path", "/a"), ("content", "data"), ("append", value)]);
        assert_eq!(validateOperationParameters(&FileSystemToolOperation::WriteFile, &call).valid, valid);
    }
}

#[test]
fn writes_require_explicit_model_payload_and_emit_only_facts() {
    let operation = FileSystemToolOperation::WriteFile;
    assert!(validate(&tool("write_file", &[("path", "/a")]), &operation).is_err());
    assert!(validate(&tool("write_file", &[("path", "/a"), ("content", "")]), &operation).is_ok());
    let display = FileApplyResultData {
        operation: fileOperationData("write", "/operitapp/outputs/chat/x", true, "saved".into()),
        aiDiffInstructions: String::new(), diffContent: Some("+private text".into()),
    };
    let result = mutation(display, 12, Some(true), Err("stat failure".into()));
    assert_eq!(model(&result)["metadataState"], "stat_failed_after_write");
    assert!(BuiltinToolName::WriteFile.accepts_runtime_result(&result));
    assert_eq!(model(&result)["writtenBytes"], 12);
    assert!(!result.toModelString().contains("private text"));
    let share = share(fileOperationData("share", "/x", true, "requested".into()));
    assert_eq!(model(&share)["state"], "system_share_requested");
}
