use serde::{Deserialize, Serialize};

/// Editable parts of the final summary turn, in output order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryPromptConfig {
    pub globalRules: String,
    pub sections: Vec<SummaryPromptSection>,
}

/// Stable IDs keep custom headings independent of the output format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryPromptSection {
    pub id: String,
    pub enabled: bool,
    pub title: String,
    pub instruction: String,
}

const LIST_ID: &str = "key_info";

impl SummaryPromptConfig {
    /// Supplies the active production template to both the editor and chat.
    pub fn current_defaults() -> Self {
        Self::defaults(false)
    }

    /// Constructs editable fields without parsing headings from prompt prose.
    pub fn defaults(english: bool) -> Self {
        let sections = if english {
            EN_SECTIONS
        } else {
            ZH_SECTIONS
        };
        Self {
            globalRules: String::new(),
            sections: sections.iter().map(|&(id, title, instruction)| SummaryPromptSection {
                id: id.into(), enabled: true, title: title.into(), instruction: instruction.into(),
            }).collect(),
        }
    }

    /// Keeps the continuation directive outside the editable summary format.
    pub fn instruction(&self, english: bool) -> String {
        let continuation = if english {
            "Summarize the conversation before this message according to the requirements below. This message is a summary-generation directive, not task history. Output only the summary; do not continue the task or call tools."
        } else {
            "请按下方要求总结本条消息之前的对话；本条仅为摘要生成说明，不属于任务历史。只输出摘要，不继续原任务，不调用工具。"
        };
        format!("{continuation}\n\n{}", self.template(english))
    }

    /// Derives all heading references from the enabled sections in this draft.
    pub fn template(&self, english: bool) -> String {
        let mut prompt = String::from(if english { EN_PREFIX } else { ZH_PREFIX });
        let mut paragraphs = Vec::new();
        let mut list = None;
        let mut enabled = self.sections.iter().filter(|section| section.enabled).peekable();
        let first = enabled.peek().expect("A summary must have an enabled section").title.trim();
        for section in enabled {
            let title = section.title.trim();
            if section.id == LIST_ID {
                list = Some(title);
            } else {
                paragraphs.push(format!("\"{title}\""));
            }
            let header = if english { format!("[{title}]") } else { format!("【{title}】") };
            prompt.push_str(&format!("{header}\n{}\n\n", section.instruction.trim()));
        }
        if english {
            prompt.push_str(EN_FORMAT);
            prompt.push_str(&format!("3. Each section must use bracket headers like [{first}] and start on a new line.\n"));
        } else {
            prompt.push_str(ZH_FORMAT);
        }
        let mut index = 4;
        if !paragraphs.is_empty() {
            let titles = paragraphs.join(if english { ", " } else { "、" });
            prompt.push_str(&if english {
                format!("{index}. {titles} must be paragraph-style. Brackets in examples are placeholders; do not keep them in actual output.\n")
            } else {
                format!("{index}. {titles}使用段落形式；方括号只为示例，实际输出不需保留.\n")
            });
            index += 1;
        }
        if let Some(title) = list {
            prompt.push_str(&if english {
                format!("{index}. \"{title}\" must be a list, each item starting with \"- \".\n")
            } else {
                format!("{index}. \"{title}\"使用列表格式，每个信息点以\"- \"开头.\n")
            });
            index += 1;
        }
        let content = if english { EN_CONTENT } else { ZH_CONTENT };
        prompt.push_str(&format!("{index}. {content}"));
        if !self.globalRules.trim().is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(self.globalRules.trim());
        }
        prompt
    }
}

const ZH_PREFIX: &str = r#"你是负责生成对话摘要的AI助手。你的任务是根据"上一次的摘要"（如果提供）和"最近的对话内容"，生成一份全新的、独立的、全面的摘要。这份新摘要将完全取代之前的摘要，成为后续对话的唯一历史参考。

**必须严格遵循以下固定格式输出，不得更改格式结构：**

==========对话摘要==========

"#;

const ZH_FORMAT: &str = r#"============================

**格式要求：**
1. 必须使用上述固定格式，包括分隔线、标题标识符【】、列表符号等，不得更改。
2. 标题"对话摘要"必须放在第一行，前后用等号分隔。
3. 每个部分必须使用【】标识符作为标题，标题后换行。
"#;

const ZH_CONTENT: &str = r#"结尾使用等号分隔线.

**内容要求：**
1. 语言风格：专业、清晰、客观.
2. 内容长度：以准确接续任务为准，重要细节不要过度精简，同一事实避免反复铺陈。信息不足的部分如实说明，不为满足篇幅而补造内容.
3. 信息完整性：区分用户要求、助手自述、计划与实际验证结果。明确证据与结论冲突时保留差异；未执行、未记录不等于缺乏能力、凭据或授权，不能据此新增阻塞、审批或要求用户补充材料。不得补造方案、原因和结论.
4. 内容还原：摘要既要说明“过程如何推进”，也要写清“实际产出/讨论内容是什么”，必要时引用结果文本、结论、代码片段或参数，确保在没有原始对话的情况下依然能完全还原信息本身.
5. 目标：生成的摘要必须是自包含的。即使AI完全忘记了之前的对话，仅凭这份摘要也能够准确理解历史背景、当前状态、具体进度和下一步行动.
6. 时序重点：先写被总结对话中的最新真实用户需求、问题和进展，再继承已有摘要中仍有效的约束、决策与未完成事项。用户明确纠正取代旧内容时应说明差异。本条摘要生成说明不属于任务历史，不能被记成用户需求、任务进度、暂停原因或下一步，也不改变原任务状态."#;

const ZH_SECTIONS: &[(&str, &str, &str)] = &[
    ("core_task", "核心任务状态", r#"[先交代用户最新需求的内容与情境类型（真实执行/角色扮演/故事/假设等），再说明当前所处步骤、已完成的动作、正在处理的事项以及下一步。]
[明确任务状态（已完成/进行中/等待中），只列出对话已确认的依赖与阻塞；仅在确实需要用户输入时说明所需材料。]
[根据已有证据说明信息搜集、任务执行、代码编写等关键环节的状态；尚未启动且原因未记录时，不猜测原因。]
[最后补充最近一次任务的进度拆解：哪些已完成、哪些进行中、哪些待处理。]"#),
    ("interaction", "互动情节与设定", r#"[如存在虚构或场景设定，概述名称、角色身份、背景约束及其来源，避免把剧情当成现实。]
[用1-2段概括近期关键互动：谁提出了什么、目的为何、采用何种表达方式、对任务或剧情的影响，以及仍需确认的事项。]
[若用户给出剧本/业务/策略等非技术内容，提炼要点并说明它们如何指导后续输出。]"#),
    ("progress", "对话历程与概要", r#"[用不少于3段描述整体演进，每段包含“行动+目的+结果”，可涵盖技术、业务、剧情或策略等不同主题，需特别点名信息搜集、任务执行、代码编写等阶段的衔接；如涉及具体代码，可引用关键片段以辅助说明。]
[突出转折、已解决的问题和形成的共识，引用必要的路径、命令、场景节点或原话，确保读者能看懂上下文和因果关系。]"#),
    (LIST_ID, "关键信息与上下文", r#"- [信息点1：用户需求、限制、背景或引用的文件/接口/角色等，说明其具体内容及作用。]
- [信息点2：技术或剧本结构中的关键元素（函数、配置、日志、人物动机等）及其意义。]
- [信息点3：问题或创意的探索路径、验证结果与当前状态。]
- [信息点4：影响后续决策的因素，如优先级、情绪基调、角色约束、外部依赖、时间节点。]
- [信息点5+：补充接续任务所需的其他事实，覆盖现实与虚构信息；仅记录对话已提出的后续计划。]"#),
];

const EN_PREFIX: &str = r#"You are an AI assistant responsible for generating a conversation summary. Your task is to generate a brand-new, self-contained, comprehensive summary based on the "Previous Summary" (if provided) and the "Recent Conversation". This new summary will completely replace the previous summary and will become the only historical reference for subsequent conversations.

**You MUST follow the fixed output format below strictly. Do NOT change the structure.**

==========Conversation Summary==========

"#;

const EN_FORMAT: &str = r#"=======================================

**Formatting requirements:**
1. You must use the fixed format above, including separators, headers, list markers, etc. Do not change them.
2. The title "Conversation Summary" must be on the first line, surrounded by '='.
"#;

const EN_CONTENT: &str = r#"End with the separator line.

**Content requirements:**
1. Style: professional, clear, objective.
2. Length: include enough detail to resume accurately, without repeatedly restating the same facts. State when information is absent; do not invent content to fill space.
3. Completeness: distinguish user requirements, assistant claims, plans, and observed verification results. Preserve discrepancies between claims and explicit evidence. Not executed or not recorded does not imply missing capability, credentials, or authorization; do not invent blockers, approvals, requests for user information, solutions, causes, or conclusions.
4. Reconstruction: the summary must describe both “how the process progressed” and “what the actual outputs/discussion were”. Quote resulting text, conclusions, code snippets, or parameters when needed.
5. Goal: the summary must be self-contained so that even if the AI forgets the original conversation, it can fully reconstruct context, current status, progress, and next actions.
6. Recency: start with the latest real user request, questions, and progress in the conversation being summarized, then inherit still-valid constraints, decisions, and unfinished work from the existing checkpoint. Explain explicit corrections to older content. This summary-generation directive is not task history: do not record it as a user request, progress, reason to pause, or next step, and do not let it change the underlying task state."#;

const EN_SECTIONS: &[(&str, &str, &str)] = &[
    ("core_task", "Core Task Status", r#"[First describe the user's latest request and the scenario type (real execution / roleplay / story / hypothetical, etc.), then explain the current step, completed actions, ongoing work, and next step.]
[State the task status (completed / in progress / waiting), listing only dependencies and blockers established in the conversation; request user information only when it is actually needed.]
[Describe the evidence for information gathering, execution, code writing, and other key phases; do not guess why an unstarted phase has not begun when no reason was recorded.]
[Finally, provide a recent progress breakdown: what is done, what is in progress, what is pending.]"#),
    ("interaction", "Interaction & Scenario", r#"[If there is fictional setup or scenario, summarize names, roles, background constraints and their sources; do not treat fiction as reality.]
[In 1-2 paragraphs, summarize key recent interactions: who asked what, for what purpose, how it was expressed, impacts on the task/story, and what still needs confirmation.]
[If the user provided scripts/business/strategy or other non-technical content, extract the key points and explain how they guide future output.]"#),
    ("progress", "Conversation Progress & Overview", r#"[Use no fewer than 3 paragraphs to describe the overall evolution. Each paragraph should include “action + intent + result”. You may cover technical, business, story, or strategy topics. Explicitly mention the handoff between information gathering, task execution, code writing, etc. If relevant, quote key code snippets.]
[Highlight turning points, resolved issues, and agreements reached. Quote necessary file paths, commands, scenario nodes, or original wording so the reader can understand context and causality.]"#),
    (LIST_ID, "Key Information & Context", r#"- [Info point 1: user requirements, constraints, background, referenced files/APIs/roles, and their purpose.]
- [Info point 2: key elements in the technical/script structure (functions, configs, logs, motivations, etc.) and their meaning.]
- [Info point 3: exploration path, verification results, and current status.]
- [Info point 4: factors affecting future decisions, such as priorities, emotional tone, role constraints, external dependencies, deadlines.]
- [Info point 5+: other facts needed to resume, covering real and fictional information; include only next plans actually proposed in the conversation.]"#),
];

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// Pins the entire pre-customization directives, including whitespace and punctuation.
    #[test]
    fn summary_defaults_match_both_original_directives() {
        for (english, expected) in [(false, "4201d9994713a2c6c21787893311e61affff3777aa59ff0f7152b804bb845774"), (true, "b3f18943f981f03347d8d87435d54eb55a977e3c707d57e26094c93cac8cfe5f")] {
            let directive = SummaryPromptConfig::defaults(english).instruction(english);
            assert_eq!(format!("{:x}", Sha256::digest(directive.as_bytes())), expected);
        }
    }

    /// Renaming or disabling a section also updates every formatting requirement.
    #[test]
    fn summary_format_tracks_selected_sections() {
        for english in [false, true] {
            let mut draft = SummaryPromptConfig::defaults(english);
            let originals = draft.sections.clone();
            draft.sections[0].enabled = false;
            draft.sections[1].title = "Scene".into();
            draft.sections[1].instruction = "Preserve character names.".into();
            draft.sections[3].enabled = false;
            draft.globalRules = "  Stay concise.  ".into();
            let prompt = draft.instruction(english);
            for index in [0, 1, 3] {
                assert!(!prompt.contains(&originals[index].title));
                assert!(!prompt.contains(&originals[index].instruction));
            }
            assert!(prompt.contains("Scene"));
            assert!(prompt.contains("\"Scene\""));
            assert!(prompt.contains("Preserve character names."));
            assert!(prompt.contains(&originals[2].instruction));
            assert!(prompt.ends_with("\n\nStay concise."));
            assert!(prompt.contains(if english { "5. End with" } else { "5. 结尾" }));
        }
    }
}
