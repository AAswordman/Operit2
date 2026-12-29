//! A model must cite an actual request. A quote in a document, a temporary
//! budget or a hypothetical question is not an opt-in to keeping a record.
use super::*;

fn has(text: &str, samples: &[&str]) -> bool {
    samples.iter().any(|s| text.contains(s))
}

fn exact_number(text: &str, value: i64) -> bool {
    text.split(|c: char| !c.is_ascii_digit() && c != '-' && c != '.')
        .any(|s| s.trim_end_matches('.').parse::<i64>() == Ok(value))
}

fn names_fact(text: &str, fact: &Fact) -> bool {
    match fact {
        Fact::Number(n) => exact_number(text, *n),
        Fact::Text(s) => text.contains(&s.to_lowercase()),
        Fact::Flag(true) => {
            has(
                text,
                &[
                    "支持",
                    "满足",
                    "能用",
                    "可以",
                    "可用",
                    "通过",
                    "成功",
                    "有了",
                    "实测可以",
                    "是的",
                    "确实能",
                    "true",
                    "works",
                    "passed",
                    "verified",
                    "supported",
                    "yes",
                ],
            ) && !has(
                text,
                &[
                    "不支持",
                    "没通过",
                    "未通过",
                    "不可用",
                    "不可以",
                    "不能用",
                    "没成功",
                    "未成功",
                    "不满足",
                    "不确定",
                    "not supported",
                    "not verified",
                    "not available",
                    "failed",
                ],
            )
        }
        Fact::Flag(false) => has(
            text,
            &[
                "不支持",
                "没通过",
                "未通过",
                "不可用",
                "不可以",
                "不能用",
                "没成功",
                "未成功",
                "不满足",
                "失败",
                "没有",
                "false",
                "not supported",
                "failed",
                "no ",
            ],
        ),
    }
}

pub(super) fn accepts(cmd: &Command, original: &str, quote: &str) -> bool {
    if quote.trim().chars().count() < 2 || !original.contains(quote) {
        return false;
    }
    let text = original.to_lowercase();
    let q = quote.trim().to_lowercase();
    if has(
        &text,
        &[
            "据说",
            "举个例子",
            "比如说",
            "假设",
            "假如",
            "举例",
            "引用：",
            "引用:",
            "转述",
            "原文如下",
            "模拟一下",
            "角色扮演",
            "仅供参考",
            "只讨论",
            "不要执行",
            "for example",
            "suppose",
            "hypothetically",
            "do not act",
            "do not change",
        ],
    ) || original.contains(['\u{60}', '“', '”', '"', '「', '」'])
    {
        return false;
    }
    let instruction = |words: &[&str]| has(&q, words);
    match cmd {
        Command::Cancel { .. } => {
            return instruction(&[
                "取消关注",
                "取消这个关注",
                "不再关注",
                "不再追踪",
                "别再跟踪",
                "停止关注",
                "结束关注",
                "停止跟踪",
                "停止追踪",
                "以后不要再提",
                "以后别再提",
                "stop tracking",
                "cancel this interest",
                "unfollow",
            ]) && !has(
                &text,
                &[
                    "不要取消",
                    "别取消",
                    "不要停止",
                    "不要结束",
                    "don't stop",
                    "do not cancel",
                ],
            )
        }
        Command::Forget { .. } => {
            return instruction(&[
                "忘掉",
                "忘记",
                "删除",
                "彻底清除",
                "抹掉",
                "清空",
                "erase",
                "delete",
                "forget",
            ]) && !has(
                &text,
                &[
                    "不要忘",
                    "别忘",
                    "不要删",
                    "别删",
                    "保留",
                    "don't forget",
                    "do not delete",
                    "don't delete",
                ],
            )
        }
        Command::Withdraw { .. } => {
            return instruction(&[
                "撤回",
                "撤销",
                "作废",
                "无效",
                "移除这条证据",
                "retract",
                "withdraw",
                "invalidate",
            ]) && !has(&text, &["不要撤", "别撤", "don't withdraw"])
        }
        Command::Pause { .. } => {
            return instruction(&[
                "暂停",
                "先放一放",
                "先放下",
                "暂时别提",
                "先别提",
                "暂时不要提",
                "pause",
                "snooze",
            ]) && !has(&text, &["别暂停", "不要暂停", "don't pause"])
        }
        Command::Resume { .. } => {
            return instruction(&[
                "继续关注",
                "恢复",
                "重新关注",
                "接着跟踪",
                "继续跟踪",
                "resume",
                "unpause",
            ]) && !has(
                &text,
                &[
                    "不要恢复",
                    "别恢复",
                    "不恢复",
                    "不要继续",
                    "别继续",
                    "don't resume",
                ],
            )
        }
        _ => {}
    }
    if has(
        &text,
        &[
            "只比较",
            "这一次",
            "这次",
            "本次",
            "仅此",
            "单次",
            "仅今天",
            "临时",
            "不用记",
            "不要记",
            "不要保存",
            "别记",
            "别存",
            "不要再",
            "不再关注",
            "不想关注",
            "别关注",
            "不用关注",
            "不要关注",
            "不要跟踪",
            "不要留意",
            "不需要",
            "不要改",
            "维持原",
            "保持原",
            "this time",
            "just once",
            "one-off",
            "don't",
            "do not",
            "no need",
        ],
    ) {
        return false;
    }
    match cmd {
        Command::Create { conditions, .. } => {
            instruction(&[
                "留意",
                "长期关注",
                "持续关注",
                "帮我关注",
                "帮我跟踪",
                "持续跟踪",
                "继续跟踪",
                "帮我盯",
                "帮我记住",
                "记下来",
                "先记住",
                "提醒我",
                "再告诉我",
                "再通知我",
                "再跟我说",
                "再提",
                "keep an eye",
                "keep track",
                "track this",
                "let me know",
                "remind me",
                "watch for",
            ]) && conditions
                .iter()
                .all(|c| !matches!(c.value,Fact::Number(v) if !exact_number(&text,v)))
        }
        Command::Revise { .. } => instruction(&[
            "改成",
            "改为",
            "改到",
            "调整",
            "更新",
            "上限改",
            "条件改",
            "收紧",
            "放宽",
            "换成",
            "降到",
            "降至",
            "提高到",
            "改一下",
            "change",
            "revise",
            "update",
            "from now on",
        ]),
        Command::Observe { facts, .. } => {
            !has(
                &text,
                &[
                    "?",
                    "？",
                    "可能",
                    "也许",
                    "猜",
                    "未证实",
                    "未验证",
                    "听说",
                    "如果",
                    "不确定",
                    "might",
                    "unverified",
                    "maybe",
                    "unsure",
                ],
            ) && facts.values().all(|v| names_fact(&q, v))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(v: Value) -> Command {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn interest_scope_requires_explicit_positive_utterance_and_exact_numbers() {
        let cmd = parse(
            json!({"action":"create","id":"x","title":"桌宠","reason":"预算","conditions":[{"key":"totalCNY","value":600,"op":"lt"}]}),
        );
        for wrong in [
            "我觉得桌宠很好玩",
            "不要关注桌宠，600 只是举例",
            "这次帮我关注，600",
            "比如说帮我关注 600",
            "帮我关注 1600",
            "帮我关注 600.5",
            "他说“帮我关注 600”",
        ] {
            assert!(!accepts(&cmd, wrong, wrong), "{wrong}");
        }
        assert!(accepts(
            &cmd,
            "帮我留意桌宠，低于 600 再告诉我。",
            "帮我留意桌宠"
        ));
        let observe = parse(
            json!({"action":"observe","id":"x","version":2,"variant":"F2","source":"test","facts":{"full":579,"offline":true}}),
        );
        for wrong in [
            "F2 不支持离线，报价 579",
            "F2 支持离线，报价 1579",
            "F2 可能支持离线，报价 579",
            "F2 支持离线，报价 579？",
        ] {
            assert!(!accepts(&observe, wrong, wrong), "{wrong}");
        }
        let direct = "F2 离线测试通过，整套 579";
        assert!(accepts(&observe, direct, direct));
        assert!(!accepts(&observe, direct, "F2"));
        let forget = parse(json!({"action":"forget","id":"x","version":1}));
        assert!(!accepts(&forget, "不要忘记这个关注", "忘记这个关注"));
        assert!(accepts(&forget, "删除这个关注", "删除这个关注"));
    }
}
