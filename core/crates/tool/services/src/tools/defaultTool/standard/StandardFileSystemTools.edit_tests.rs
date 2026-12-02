use super::*;

/// Applies unified hunks independently and verifies every removed/context line against the source.
fn apply_patch(original: &str, patch: &str) -> String {
    let source = original.split_inclusive('\n').collect::<Vec<_>>();
    let mut cursor = 0;
    let mut result = String::new();
    let mut lines = patch.lines().peekable();
    while let Some(header) = lines.next() {
        assert!(header.starts_with("@@ "), "{header}");
        let range = header
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim_start_matches('-');
        let (start, count) = range.split_once(',').unwrap();
        let start: usize = start.parse().unwrap();
        let count: usize = count.parse().unwrap();
        let target = if count == 0 { start } else { start - 1 };
        assert!(target >= cursor);
        for line in &source[cursor..target] {
            result.push_str(line);
        }
        cursor = target;
        let mut consumed = 0;
        while lines.peek().is_some_and(|line| !line.starts_with("@@ ")) {
            let line = lines.next().unwrap();
            let (sign, text) = line.split_at(1);
            let mut text = text.to_string();
            if lines.peek() == Some(&"\\ No newline at end of file") {
                lines.next();
            } else {
                text.push('\n');
            }
            match sign {
                "-" | " " => {
                    assert_eq!(
                        source[cursor],
                        text,
                        "source mismatch at line {}",
                        cursor + 1
                    );
                    cursor += 1;
                    consumed += 1;
                    if sign == " " {
                        result.push_str(&text);
                    }
                }
                "+" => result.push_str(&text),
                _ => panic!("Unexpected diff line: {line}"),
            }
        }
        assert_eq!(consumed, count);
    }
    for line in &source[cursor..] {
        result.push_str(line);
    }
    result
}

/// Exact replacements keep every byte outside the matched substring.
#[test]
fn exact_edits_preserve_unicode_and_untouched_bytes() {
    let original = "\t头部\r\nprefix 旧值 suffix\r\n尾部\r\n";
    let (actual, diff) = editFileText(original, "旧值", "新值\n第二行").unwrap();
    assert_eq!(actual, "\t头部\r\nprefix 新值\r\n第二行 suffix\r\n尾部\r\n");
    assert_eq!(
        apply_patch(&normalizeFileLineEndings(original), &diff),
        normalizeFileLineEndings(&actual)
    );
}

/// Both report-sized replacements operate on exact text without an OLD-size rejection.
#[test]
fn report_sized_edits_accept_large_exact_blocks() {
    let original = (0..2200)
        .map(|index| format!("line {index:04} {}\n", "x".repeat(34)))
        .collect::<String>();
    assert!(original.len() >= 96 * 1024);
    for lineCount in [125, 1450] {
        let old = original
            .lines()
            .skip(100)
            .take(lineCount)
            .collect::<Vec<_>>()
            .join("\n");
        let (actual, diff) = editFileText(&original, &old, "replacement 中文").unwrap();
        assert_eq!(actual, original.replacen(&old, "replacement 中文", 1));
        assert_eq!(apply_patch(&original, &diff), actual);
    }
}

/// Large missing text fails after substring searches rather than scoring file windows.
#[test]
fn missing_large_blocks_return_a_match_error() {
    let original = (0..2200)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    let error = editFileText(&original, &"missing\n".repeat(10000), "replacement").unwrap_err();
    assert!(error.starts_with("Could not find old text"), "{error}");
}

/// A 25,000-line file contributes only a small local window to the diff algorithm.
#[test]
fn known_edit_range_limits_diff_to_neighboring_lines() {
    let original = (0..25000)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    let start = original.find("line 12500\n").unwrap();
    let edit = FileTextEdit {
        range: start..start + "line 12500\n".len(),
        replacement: "changed 中文\n".into(),
    };
    let window = fileEditDiffWindow(&original, &edit);
    assert_eq!(
        original[window.clone()].lines().count(),
        FILE_EDIT_DIFF_MARGIN * 2 + 1
    );
    assert!(window.start > 0 && window.end < original.len());
    let (actual, diff) = editFileText(&original, "line 12500\n", "changed 中文\n").unwrap();
    assert_eq!(diff, "@@ -12498,7 +12498,7 @@\n line 12497\n line 12498\n line 12499\n-line 12500\n+changed 中文\n line 12501\n line 12502\n line 12503");
    assert_eq!(apply_patch(&original, &diff), actual);
}

/// Unicode normalization may expand characters, so only touched lines are remapped.
#[test]
fn normalized_matches_preserve_other_lines() {
    let original = "keep “original”  \r\nconst 名称 = “ｏﬃｃｅ”;  \r\nkeep　spaces  \n";
    let (actual, diff) = editFileText(
        original,
        "const 名称 = \"office\";",
        "const 名称 = \"new\";",
    )
    .unwrap();
    assert_eq!(
        actual,
        "keep “original”  \r\nconst 名称 = \"new\";\r\nkeep　spaces  \n"
    );
    assert_eq!(
        apply_patch(&normalizeFileLineEndings(original), &diff),
        normalizeFileLineEndings(&actual)
    );
}

/// Canonical Unicode composition and typographic punctuation are formatting compatibility rules.
#[test]
fn normalization_handles_composition_quotes_dashes_and_spaces() {
    let (actual, _) = editFileText(
        "cafe\u{301} “value”\u{a0}— done  \n",
        "café \"value\" - done",
        "updated",
    )
    .unwrap();
    assert_eq!(actual, "updated\n");
}

/// Similar code, different indentation and different spaces inside strings are never guessed.
#[test]
fn nonformatting_mismatches_are_rejected() {
    for (original, old) in [
        (
            "let result = important_function(argument);\n",
            "let result = important_function(argumenx);",
        ),
        ("    indented();\n", "      indented();"),
        ("value = \"a b\";\n", "value = \"ab\";"),
    ] {
        assert!(
            editFileText(original, old, "replacement").is_err(),
            "accepted {old:?}"
        );
    }
}

/// Duplicate raw or normalized matches must be disambiguated with more context.
#[test]
fn ambiguous_matches_are_rejected_including_overlaps() {
    for (original, old) in [
        ("ababa", "aba"),
        ("甲甲甲", "甲甲"),
        ("“x”\n\"x\"  \n", "\"x\"\t"),
    ] {
        assert!(editFileText(original, old, "replacement")
            .unwrap_err()
            .starts_with("Found multiple"));
    }
}

/// Exact text remains authoritative when a different line only has a normalized resemblance.
#[test]
fn exact_matches_do_not_rewrite_other_normalized_occurrences() {
    let (actual, _) = editFileText("“x”\n\"x\"\n", "\"x\"", "new").unwrap();
    assert_eq!(actual, "“x”\nnew\n");
}

/// Empty replacements delete text, and whitespace itself is a valid exact target.
#[test]
fn deletions_and_whitespace_edits_are_supported() {
    for (original, old, new, expected) in [
        ("first\nremove\nlast\n", "remove\n", "", "first\nlast\n"),
        ("before  after\n", "  ", " ", "before after\n"),
        ("only", "only", "", ""),
    ] {
        let (actual, diff) = editFileText(original, old, new).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(apply_patch(original, &diff), actual);
    }
}

/// BOM and mixed line endings survive edits to an independent line.
#[test]
fn bom_and_mixed_line_endings_are_preserved() {
    let original = "\u{feff}first\r\nsecond\nlast\r\n";
    let (actual, _) = editFileText(original, "second", "changed\ninserted").unwrap();
    assert_eq!(actual, "\u{feff}first\r\nchanged\ninserted\nlast\r\n");
}

/// LF text from model reads maps correctly back to a CRLF region in the source.
#[test]
fn multiline_crlf_matches_keep_the_source_ending() {
    let (actual, diff) = editFileText(
        "first\r\nsecond\r\nlast\r\n",
        "first\nsecond\n",
        "changed\n",
    )
    .unwrap();
    assert_eq!(actual, "changed\r\nlast\r\n");
    assert_eq!(
        apply_patch("first\nsecond\nlast\n", &diff),
        "changed\nlast\n"
    );
}

/// A kept lone CR must not consume an inserted or newly adjacent LF at a splice seam.
#[test]
fn classic_mac_endings_and_splice_seams_keep_logical_lines() {
    for (original, old, new, expected) in [
        (
            "first\rsecond\rlast\r",
            "second\n",
            "updated\ninserted\n",
            "first\rupdated\rinserted\rlast\r",
        ),
        ("first\rX\nlast\n", "X", "", "first\r\n\nlast\n"),
    ] {
        let (actual, diff) = editFileText(original, old, new).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(
            apply_patch(&normalizeFileLineEndings(original), &diff),
            normalizeFileLineEndings(&actual)
        );
    }
}

/// File boundaries, Unicode at window ends and final-newline changes remain valid patches.
#[test]
fn boundary_edits_produce_reconstructable_patches() {
    for (original, old, new) in [
        ("头部\n末尾", "末尾", "尾部\n新增"),
        ("head\nlast\n", "head\n", "first\nextra\n"),
        ("a\n", "a\n", "a"),
        ("a", "a", "a\n"),
        ("abc\n", "abc", "a\nb\nc"),
    ] {
        let (actual, diff) = editFileText(original, old, new).unwrap();
        assert_eq!(apply_patch(original, &diff), actual);
    }
}

/// Empty OLD and no-op replacements are explicit errors.
#[test]
fn invalid_and_noop_edits_are_rejected() {
    assert!(editFileText("abc\n", "", "x").is_err());
    assert!(editFileText("abc\n", "abc", "abc")
        .unwrap_err()
        .starts_with("No changes"));
    assert!(editFileText("", " ", "x").is_err());
}

/// Whole-file write/create diffs retain exact contents, including absent final newlines.
#[test]
fn write_and_create_diffs_reconstruct_both_empty_and_nonempty_files() {
    for original in ["", "a", "a\nb\na\n", "\n\n", "first\r\nsecond\r\n"] {
        for modified in ["", "b", "b\na\nb\n", "\n", "changed\r\n"] {
            let before = normalizeFileLineEndings(original);
            let after = normalizeFileLineEndings(modified);
            let diff = fileTextDiff(original, modified, None);
            if before == after {
                assert_eq!(diff, "No changes detected (files are identical)");
            } else {
                assert_eq!(apply_patch(&before, &diff), after);
            }
        }
    }
}

/// A large replacement still keeps the real common lines rather than emitting a coarse block.
#[test]
fn large_replacements_keep_detailed_diff_alignment() {
    let original = (0..2000)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    let modified = original
        .replace("line 1\n", "changed first\n")
        .replace("line 1998\n", "changed last\n");
    let (actual, diff) = editFileText(&original, &original, &modified).unwrap();
    assert_eq!(actual, modified);
    assert_eq!(diff.lines().filter(|line| line.starts_with('-')).count(), 2);
    assert_eq!(diff.lines().filter(|line| line.starts_with('+')).count(), 2);
    assert_eq!(apply_patch(&original, &diff), actual);
}

/// Large unrelated OLD/NEW blocks still produce a complete exact patch using the local range.
#[test]
fn report_sized_unrelated_replacements_produce_complete_patches() {
    let old = (0..725)
        .map(|index| format!("old {index:04} {}\n", "a".repeat(35)))
        .collect::<String>();
    let new = (0..725)
        .map(|index| format!("new {index:04} {}\n", "b".repeat(35)))
        .collect::<String>();
    let original = format!(
        "{}{}{}",
        "prefix\n".repeat(2500),
        old,
        "suffix\n".repeat(6000)
    );
    let (actual, diff) = editFileText(&original, &old, &new).unwrap();
    assert_eq!(actual, original.replacen(&old, &new, 1));
    assert_eq!(apply_patch(&original, &diff), actual);
}
