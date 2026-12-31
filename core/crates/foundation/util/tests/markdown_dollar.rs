use operit_util::MarkdownRenderStream::MarkdownRenderEventStream;

/// Returns inline chunk values with their semantic node types.
fn inline_chunks(
    events: &[operit_util::MarkdownRenderStream::MarkdownStreamEvent],
) -> Vec<(Option<String>, String)> {
    let mut chunks: Vec<(Option<String>, String)> = Vec::new();
    for event in events
        .iter()
        .filter(|event| event.eventType == "markdownInlineChunk")
    {
        let kind = event.nodeType.clone();
        let text = event.value.clone().unwrap_or_default();
        if let Some((last_kind, last_text)) = chunks.last_mut() {
            if *last_kind == kind {
                last_text.push_str(&text);
                continue;
            }
        }
        chunks.push((kind, text));
    }
    chunks
}

/// Parses input chunks through the same public stream API used by chat rendering.
fn parse_chunks(chunks: &[&str]) -> Vec<operit_util::MarkdownRenderStream::MarkdownStreamEvent> {
    let mut stream = MarkdownRenderEventStream::new("test".to_string());
    let mut events = Vec::new();
    for chunk in chunks {
        events.extend(stream.pushChunk(chunk));
    }
    events.extend(stream.finish());
    events
}

/// Emits unmatched dollar signs and their contents as ordinary Markdown text.
#[test]
fn unmatched_dollar_text_is_preserved() {
    for source in [
        "Personal Go $10 is cheaper",
        "Price $10, another $20",
        r"escaped \$10 and open $10 more words",
        "个人版 Go $10 更划算——多人时才值得上 Teams（多出来的钱主要是买\"独立额度 + 一张公司账单\"）。",
        "价格 $10，另一个 $20（括号内容）← 两个 $ 成对",
    ] {
        let events = MarkdownRenderEventStream::fromContent(source.to_string());
        let chunks = inline_chunks(&events);
        let expected = source.replace(r"\$", "$");
        assert_eq!(
            chunks
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<String>(),
            expected
        );
        assert!(chunks.iter().all(|(kind, _)| kind.as_deref() != Some("InlineLatex")));

        let character_chunks = source
            .char_indices()
            .map(|(index, character)| &source[index..index + character.len_utf8()])
            .collect::<Vec<_>>();
        let streamed = inline_chunks(&parse_chunks(&character_chunks));
        assert_eq!(streamed, chunks, "source={source}");
    }
}

/// Keeps complete math delimiters in the semantic content for error display.
#[test]
fn complete_dollar_math_retains_its_source_delimiters() {
    let events = MarkdownRenderEventStream::fromContent("value $x^2$ end".to_string());
    let math = inline_chunks(&events)
        .into_iter()
        .find(|(kind, _)| kind.as_deref() == Some("InlineLatex"))
        .unwrap();
    assert_eq!(math.1, "$x^2$");
}

/// Collects rendered characters with active strong style and inline math status.
fn styled_text(
    events: &[operit_util::MarkdownRenderStream::MarkdownStreamEvent],
) -> Vec<(char, bool, bool)> {
    let mut bold = 0;
    let mut out = Vec::new();
    for event in events {
        let kind = event.nodeType.as_deref();
        match event.eventType.as_str() {
            "markdownInlineStyleStart" if kind == Some("Bold") => bold += 1,
            "markdownInlineStyleEnd" if kind == Some("Bold") => bold -= 1,
            "markdownInlineChunk" => {
                out.extend(
                    event
                        .value
                        .as_deref()
                        .unwrap_or_default()
                        .chars()
                        .map(|ch| (ch, bold > 0, kind == Some("InlineLatex"))),
                );
            }
            _ => {}
        }
    }
    assert_eq!(bold, 0);
    out
}

/// Compare actual chat semantics for complete, character, and every two-piece input.
fn assert_chunk_independent(source: &str, expected: &[(char, bool, bool)]) {
    let full = MarkdownRenderEventStream::fromContent(source.to_string());
    assert_eq!(styled_text(&full), expected, "complete: {source}");
    let characters = source
        .char_indices()
        .map(|(i, ch)| &source[i..i + ch.len_utf8()])
        .collect::<Vec<_>>();
    assert_eq!(
        styled_text(&parse_chunks(&characters)),
        expected,
        "characters: {source}"
    );
    for (i, _) in source.char_indices() {
        assert_eq!(
            styled_text(&parse_chunks(&[&source[..i], &source[i..]])),
            expected,
            "split {i}: {source}"
        );
    }
}

#[test]
fn currency_closers_followed_by_digits_do_not_swallow_markdown() {
    let prefix = "所以你说的“$1 套餐”确实存在：";
    let strong = "Command Code Go，$1/月换最高 $10 模型额度";
    let suffix = "喵。";
    let source = format!("{prefix}**{strong}**{suffix}");
    let expected = prefix
        .chars()
        .map(|ch| (ch, false, false))
        .chain(strong.chars().map(|ch| (ch, true, false)))
        .chain(suffix.chars().map(|ch| (ch, false, false)))
        .collect::<Vec<_>>();
    assert_chunk_independent(&source, &expected);

    for source in ["$1-$2", "$x$2", "$10 **sale**", "**$10 sale**"] {
        let expected = match source {
            "$10 **sale**" => "$10 "
                .chars()
                .map(|ch| (ch, false, false))
                .chain("sale".chars().map(|ch| (ch, true, false)))
                .collect(),
            "**$10 sale**" => "$10 sale".chars().map(|ch| (ch, true, false)).collect(),
            _ => source
                .chars()
                .map(|ch| (ch, false, false))
                .collect::<Vec<_>>(),
        };
        assert_chunk_independent(source, &expected);
    }
}

#[test]
fn complete_math_keeps_the_same_semantics_at_eof_and_before_text() {
    for (source, math) in [
        ("$2+3$", "$2+3$"),
        ("$x^2$ end", "$x^2$"),
        (r"\(x^2\)2", r"\(x^2\)"),
        ("$a$ and $b$", "$a$ and $b$"),
    ] {
        let expected = if source == "$a$ and $b$" {
            "$a$"
                .chars()
                .map(|ch| (ch, false, true))
                .chain(" and ".chars().map(|ch| (ch, false, false)))
                .chain("$b$".chars().map(|ch| (ch, false, true)))
                .collect::<Vec<_>>()
        } else {
            source
                .char_indices()
                .map(|(i, ch)| (ch, false, i < math.len()))
                .collect()
        };
        assert_chunk_independent(source, &expected);
    }
}

#[test]
fn currency_fallback_preserves_escapes_code_and_valid_math() {
    let source = r"\$1 before **$x+1$** and $10 `$20` **sale**";
    let expected = "$1 before "
        .chars()
        .map(|ch| (ch, false, false))
        .chain("$x+1$".chars().map(|ch| (ch, true, true)))
        .chain(" and $10 $20 ".chars().map(|ch| (ch, false, false)))
        .chain("sale".chars().map(|ch| (ch, true, false)))
        .collect::<Vec<_>>();
    assert_chunk_independent(source, &expected);
    let chunks = inline_chunks(&MarkdownRenderEventStream::fromContent(source.to_string()));
    assert!(chunks
        .iter()
        .any(|(kind, value)| kind.as_deref() == Some("InlineCode") && value == "$20"));

    let source = "$1-$2-$3-$4";
    let expected = source
        .chars()
        .map(|ch| (ch, false, false))
        .collect::<Vec<_>>();
    assert_chunk_independent(source, &expected);
}
