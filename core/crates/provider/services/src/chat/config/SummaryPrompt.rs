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

/// Instruction header marking additional rules as directives instead of summarizable content.
/// Ported from Operit's `SUMMARY_GLOBAL_RULES_HEADER_*` (LGPL-3.0-only, AAswordman/Operit).
const GLOBAL_RULES_HEADER_CN: &str = "**额外规则（必须严格遵守，优先级高于上述通用要求）：**";
const GLOBAL_RULES_HEADER_EN: &str =
    "**Additional rules (must be followed strictly and take precedence over the generic requirements above):**";

/// Free-form instruction used when every fixed section is disabled.
/// Ported from Operit's `SUMMARY_ALL_SECTIONS_DISABLED_*` (LGPL-3.0-only, AAswordman/Operit).
const ALL_SECTIONS_DISABLED_CN: &str = r#"**所有固定分段均已被关闭，改用自由格式输出：**
1. 保留开头的 `==========对话摘要==========` 标记以便系统识别；不要输出其他等号分隔线或【】分段标题，也不要输出“格式要求”“内容要求”之类的清单。
2. 直接输出若干连贯段落，完整概括上一次的摘要与最近的对话内容，涵盖核心任务与进度、关键信息与上下文、互动与设定、结论与下一步等你认为必要的内容。
3. 保持专业、清晰、客观；摘要必须自包含，重要的证据、路径、命令与原话可直接引用，篇幅自行决定。"#;
const ALL_SECTIONS_DISABLED_EN: &str = r#"**All fixed sections are disabled. Use free-form output instead:**
1. Keep the required opening marker `==========Conversation Summary==========` so the system can recognize the summary. Do not output other separator lines, bracketed section headers, or lists of formatting/content requirements.
2. Write coherent paragraphs covering the core task and progress, key information and context, interactions and setup, conclusions and next steps, as you see fit.
3. Stay professional, clear and objective; keep the summary self-contained, quote evidence, paths, commands or original wording when needed, and decide the length yourself."#;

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

    /// Keeps section instructions separate from the exact output layout shown last.
    pub fn template(&self, english: bool) -> String {
        let any_enabled = self.sections.iter().any(|section| section.enabled);
        let mut prompt = if any_enabled {
            String::from(if english { EN_CONTENT } else { ZH_CONTENT })
        } else {
            String::from(if english { ALL_SECTIONS_DISABLED_EN } else { ALL_SECTIONS_DISABLED_CN })
        };
        if any_enabled {
            let mut layout = String::from(if english { EN_FORMAT } else { ZH_FORMAT });
            for section in self.sections.iter().filter(|section| section.enabled) {
                let title = section.title.trim();
                prompt.push_str(&format!("\n\n{title}\n{}", section.instruction.trim()));
                let body = match (english, section.id == LIST_ID) {
                    (false, false) => "{正文段落}",
                    (false, true) => "- {每条关键信息单独一行}",
                    (true, false) => "{Paragraphs}",
                    (true, true) => "- {One key fact per line}",
                };
                if english {
                    layout.push_str(&format!("\n\n[{title}]\n{body}"));
                } else {
                    layout.push_str(&format!("\n\n【{title}】\n{body}"));
                }
            }
            if !self.globalRules.trim().is_empty() {
                prompt.push_str("\n\n");
                prompt.push_str(if english { GLOBAL_RULES_HEADER_EN } else { GLOBAL_RULES_HEADER_CN });
                prompt.push('\n');
                prompt.push_str(self.globalRules.trim());
            }
            prompt.push_str(&layout);
            prompt.push_str(if english {
                "\n\n======================================="
            } else {
                "\n\n============================"
            });
        } else if !self.globalRules.trim().is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(if english { GLOBAL_RULES_HEADER_EN } else { GLOBAL_RULES_HEADER_CN });
            prompt.push('\n');
            prompt.push_str(self.globalRules.trim());
        }
        prompt
    }
}

const ZH_FORMAT: &str = r#"

只输出下方模板中的摘要。将花括号及其中的提示替换为实际内容，原样保留首尾分隔线、各节标题和列表标记。每个标题按顺序单独占一行，只出现一次。没有相关信息的部分写“无相关信息”。不要添加前言、外层代码块或结束语。

==========对话摘要=========="#;

const ZH_CONTENT: &str = r#"根据上一次的摘要（如有）和最近的对话生成完整、独立的新摘要。它将取代旧摘要，作为后续对话的唯一历史参考。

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

const EN_FORMAT: &str = r#"

Output only the summary in the layout below. Replace each placeholder, including its curly braces, with actual content. Copy the opening and closing lines, section headings and list markers exactly. Keep each heading on its own line, once, in order. Write “No relevant information” for an empty section. Omit any preface, enclosing code fence or closing remarks.

==========Conversation Summary=========="#;

const EN_CONTENT: &str = r#"Use the previous summary (if any) and recent conversation to write a complete, self-contained summary. It will replace the previous summary as the only historical reference for future turns.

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

    /// Checks the literal layout seen by the model after all content instructions.
    #[test]
    fn summary_defaults_end_with_the_output_layout() {
        for (english, layout) in [
            (false, concat!(
                "==========对话摘要==========\n\n",
                "【核心任务状态】\n{正文段落}\n\n",
                "【互动情节与设定】\n{正文段落}\n\n",
                "【对话历程与概要】\n{正文段落}\n\n",
                "【关键信息与上下文】\n- {每条关键信息单独一行}\n\n",
                "============================",
            )),
            (true, concat!(
                "==========Conversation Summary==========\n\n",
                "[Core Task Status]\n{Paragraphs}\n\n",
                "[Interaction & Scenario]\n{Paragraphs}\n\n",
                "[Conversation Progress & Overview]\n{Paragraphs}\n\n",
                "[Key Information & Context]\n- {One key fact per line}\n\n",
                "=======================================",
            )),
        ] {
            let config = SummaryPromptConfig::defaults(english);
            let directive = config.instruction(english);
            let instructions = directive.strip_suffix(layout).unwrap();
            for section in config.sections {
                assert!(instructions.contains(&section.instruction));
            }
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
            let rules_block = if english {
                format!("\n\n{GLOBAL_RULES_HEADER_EN}\nStay concise.\n\n")
            } else {
                format!("\n\n{GLOBAL_RULES_HEADER_CN}\nStay concise.\n\n")
            };
            let (instructions, layout) = prompt.split_once(&rules_block).unwrap();
            assert!(instructions.contains("Scene\nPreserve character names."));
            assert!(instructions.contains(&originals[2].instruction));
            let heading = if english { "[Scene]" } else { "【Scene】" };
            assert_eq!(layout.lines().filter(|line| *line == heading).count(), 1);
            assert!(!layout.lines().any(|line| line.starts_with("- ")));
        }
    }

    /// Global rules are framed as directives instead of summarizable content.
    #[test]
    fn global_rules_are_preceded_by_an_instruction_header() {
        for (english, header) in [
            (false, GLOBAL_RULES_HEADER_CN),
            (true, GLOBAL_RULES_HEADER_EN),
        ] {
            let mut config = SummaryPromptConfig::defaults(english);
            config.globalRules = "Quote constraints verbatim.".into();
            let prompt = config.instruction(english);
            assert!(prompt.contains(&format!("{header}\nQuote constraints verbatim.")));
        }
    }

    /// Disabling every section switches to the executable free-form directive without a layout list.
    #[test]
    fn all_disabled_sections_use_free_form_output() {
        for (english, marker, directive, header) in [
            (
                false,
                "==========对话摘要==========",
                ALL_SECTIONS_DISABLED_CN,
                GLOBAL_RULES_HEADER_CN,
            ),
            (
                true,
                "==========Conversation Summary==========",
                ALL_SECTIONS_DISABLED_EN,
                GLOBAL_RULES_HEADER_EN,
            ),
        ] {
            let mut config = SummaryPromptConfig::defaults(english);
            for section in &mut config.sections {
                section.enabled = false;
            }
            config.globalRules = "Stay concise.".into();
            let prompt = config.instruction(english);
            assert!(prompt.contains(marker));
            assert!(prompt.contains(directive));
            assert!(prompt.contains(&format!("{header}\nStay concise.")));
            for section in SummaryPromptConfig::defaults(english).sections {
                assert!(!prompt.contains(&format!("【{}】", section.title)));
                assert!(!prompt.contains(&format!("[{}]", section.title)));
                assert!(!prompt.contains(&section.instruction));
            }
            assert!(!prompt.contains("【核心任务状态】"));
            assert!(!prompt.contains("[Core Task Status]"));
        }
    }
}
