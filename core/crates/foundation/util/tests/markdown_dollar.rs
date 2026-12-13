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
