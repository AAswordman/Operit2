use regex::Regex;

/// Ordered deletion rules applied once before speech is segmented.
#[derive(Debug, Clone)]
pub struct TtsCleaner(Vec<Regex>);

impl TtsCleaner {
    pub const DEFAULT_RULES: &'static str = r"(?m)^[ \t]{0,3}(?:#{1,6}|>+|[-+*])[ \t]+
\]\([^()\n]*\)
!?\[|\]
\*+|~~|`+|\b_+|_+\b";

    /// Compiles nonblank lines and identifies invalid rules by editor line number.
    pub fn new(rules: &str) -> Result<Self, String> {
        rules
            .lines()
            .enumerate()
            .filter(|(_, rule)| !rule.trim().is_empty())
            .map(|(index, rule)| {
                Regex::new(rule).map_err(|error| format!("{}: {error}", index + 1))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }

    /// Removes each rule's matches from the previous rule's output.
    pub fn clean(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for rule in &self.0 {
            if let std::borrow::Cow::Owned(cleaned) = rule.replace_all(&text, "") {
                text = cleaned;
            }
        }
        text.trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::TtsCleaner;

    /// Checks Markdown, ordered custom rules, disabled cleanup and line diagnostics.
    #[test]
    fn speech_rules() {
        let cleaner = TtsCleaner::new(TtsCleaner::DEFAULT_RULES).unwrap();
        assert_eq!(
            cleaner
                .clean("## **你好**（示例）\n- [文档](https://example.org) `my_var` ~~旧~~ _新_"),
            "你好（示例）\n文档 my_var 旧 新"
        );
        assert_eq!(TtsCleaner::new("x\n\nab").unwrap().clean("axb!"), "!");
        assert_eq!(TtsCleaner::new("").unwrap().clean(" **原文** "), "**原文**");
        assert!(TtsCleaner::new("x\n[").unwrap_err().starts_with("2:"));
    }
}
