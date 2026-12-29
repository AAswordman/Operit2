use std::collections::{BTreeSet, HashMap};
use std::fmt::{self, Display};

use operit_host_api::HostEnvironmentDescriptor;
use operit_tools::PackageExecution::{PACKAGE_WAIT_MAX_MS, PACKAGE_WAIT_MS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::chat::config::SystemToolPromptsInternal::SystemToolPromptsInternal;
use crate::chat::hooks::PromptHookRegistry::{PromptHookContext, PromptHookRegistry};

/// Included only in the foreground Moss command schema.
pub(crate) const MOSS_NODE_SETTINGS_SUMMARY: &str =
    "Use node_settings for immediate device inspection or one device-owned plugin switch. The receipt is the result.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolParameterSchema {
    pub name: String,
    #[serde(rename = "type")]
    pub value_type: String,
    pub description: String,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPrompt {
    pub name: String,
    pub description: String,
    pub parameters: String,
    #[serde(rename = "parametersStructured")]
    pub parameters_structured: Vec<ToolParameterSchema>,
    pub details: String,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemToolPromptCategory {
    #[serde(rename = "categoryName")]
    pub category_name: String,
    #[serde(rename = "categoryHeader")]
    pub category_header: String,
    pub tools: Vec<ToolPrompt>,
    #[serde(rename = "categoryFooter")]
    pub category_footer: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManageableToolPrompt {
    #[serde(rename = "categoryName")]
    pub category_name: String,
    pub name: String,
    pub description: String,
}

pub struct SystemToolPrompts;

impl Display for ToolParameterSchema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.default {
            Some(default) => write!(
                f,
                "- {} ({}, {}, default={}): {}",
                self.name,
                self.value_type,
                if self.required {
                    "required"
                } else {
                    "optional"
                },
                default,
                self.description
            ),
            None => write!(
                f,
                "- {} ({}, {}): {}",
                self.name,
                self.value_type,
                if self.required {
                    "required"
                } else {
                    "optional"
                },
                self.description
            ),
        }
    }
}

impl Display for ToolPrompt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "### {}", self.name)?;
        writeln!(f, "{}", self.description)?;
        if !self.parameters_structured.is_empty() {
            writeln!(f, "Parameters:")?;
            for parameter in &self.parameters_structured {
                writeln!(f, "{}", parameter)?;
            }
        } else if !self.parameters.is_empty() {
            writeln!(f, "Parameters: {}", self.parameters)?;
        }
        if !self.details.is_empty() {
            writeln!(f, "{}", self.details)?;
        }
        if !self.notes.is_empty() {
            writeln!(f, "{}", self.notes)?;
        }
        Ok(())
    }
}

impl Display for SystemToolPromptCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "## {}", self.category_name)?;
        if !self.category_header.is_empty() {
            writeln!(f, "{}", self.category_header)?;
        }
        for tool in &self.tools {
            writeln!(f)?;
            write!(f, "{}", tool)?;
        }
        if !self.category_footer.is_empty() {
            writeln!(f)?;
            write!(f, "{}", self.category_footer)?;
        }
        Ok(())
    }
}

impl SystemToolPrompts {
    #[allow(non_snake_case)]
    pub fn getAIAllCategoriesEn(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
    ) -> Vec<SystemToolPromptCategory> {
        Self::getAIAllCategoriesEnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            &HostEnvironmentDescriptor::android(),
        )
    }

    #[allow(non_snake_case)]
    pub fn getAIAllCategoriesEnForHost(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        host_environment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        let mut file_system = file_system_tools_en();
        file_system = Self::applyHostEnvironmentToCategory(file_system, host_environment, true);
        vec![
            basic_tools_en(),
            file_system,
            terminal_tools(true),
            http_tools_en(),
        ]
    }

    #[allow(non_snake_case)]
    pub fn getAllCategoriesEn(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
    ) -> Vec<SystemToolPromptCategory> {
        Self::getAllCategoriesEnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            &HostEnvironmentDescriptor::android(),
        )
    }

    #[allow(non_snake_case)]
    pub fn getAllCategoriesEnForHost(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        host_environment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        let mut categories = Self::getAIAllCategoriesEnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            host_environment,
        );
        categories.extend(SystemToolPromptsInternal::internalToolCategoriesEnForHost(
            host_environment,
        ));
        categories
    }

    #[allow(non_snake_case)]
    pub fn getAIAllCategoriesCn(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
    ) -> Vec<SystemToolPromptCategory> {
        Self::getAIAllCategoriesCnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            &HostEnvironmentDescriptor::android(),
        )
    }

    #[allow(non_snake_case)]
    pub fn getAIAllCategoriesCnForHost(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        host_environment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        let mut file_system = file_system_tools_cn();
        file_system = Self::applyHostEnvironmentToCategory(file_system, host_environment, false);
        vec![
            basic_tools_cn(),
            file_system,
            terminal_tools(false),
            http_tools_cn(),
        ]
    }

    #[allow(non_snake_case)]
    pub fn getAllCategoriesCn(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
    ) -> Vec<SystemToolPromptCategory> {
        Self::getAllCategoriesCnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            &HostEnvironmentDescriptor::android(),
        )
    }

    #[allow(non_snake_case)]
    pub fn getAllCategoriesCnForHost(
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        host_environment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        let mut categories = Self::getAIAllCategoriesCnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            host_environment,
        );
        categories.extend(SystemToolPromptsInternal::internalToolCategoriesCnForHost(
            host_environment,
        ));
        categories
    }

    /// Returns the built-in tool catalog available for explicit execution access policies.
    #[allow(non_snake_case)]
    pub fn getManageableToolPrompts(use_english: bool) -> Vec<ManageableToolPrompt> {
        let base_categories = if use_english {
            vec![
                basic_tools_en(),
                file_system_tools_en(),
                terminal_tools(true),
                http_tools_en(),
            ]
        } else {
            vec![
                basic_tools_cn(),
                file_system_tools_cn(),
                terminal_tools(false),
                http_tools_cn(),
            ]
        };
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for category in base_categories {
            for tool in category.tools {
                if seen.insert(tool.name.clone()) {
                    result.push(ManageableToolPrompt {
                        category_name: category.category_name.clone(),
                        name: tool.name,
                        description: tool.description,
                    });
                }
            }
        }
        result
    }



    #[allow(non_snake_case)]
    /// Propagates registered tool-policy errors before exposing any prompt to the model.
    pub async fn generateToolsPromptEn(
        prompt_hooks: &PromptHookRegistry,
        chat_id: Option<String>,
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        tool_visibility: &HashMap<String, bool>,
        hook_metadata: HashMap<String, Value>,
    ) -> Result<String, String> {
        Self::generateToolsPromptEnForHost(
            prompt_hooks,
            chat_id,
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            &HostEnvironmentDescriptor::android(),
            tool_visibility,
            hook_metadata,
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Propagates registered tool-policy errors before exposing any prompt to the model.
    pub async fn generateToolsPromptEnForHost(
        prompt_hooks: &PromptHookRegistry,
        chat_id: Option<String>,
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        host_environment: &HostEnvironmentDescriptor,
        tool_visibility: &HashMap<String, bool>,
        hook_metadata: HashMap<String, Value>,
    ) -> Result<String, String> {
        let categories = Self::getAIAllCategoriesEnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            host_environment,
        );
        compose_tool_prompt(
            prompt_hooks,
            chat_id,
            true,
            categories,
            tool_visibility,
            hook_metadata,
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Propagates registered tool-policy errors before exposing any prompt to the model.
    pub async fn generateToolsPromptCn(
        prompt_hooks: &PromptHookRegistry,
        chat_id: Option<String>,
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        tool_visibility: &HashMap<String, bool>,
        hook_metadata: HashMap<String, Value>,
    ) -> Result<String, String> {
        Self::generateToolsPromptCnForHost(
            prompt_hooks,
            chat_id,
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            &HostEnvironmentDescriptor::android(),
            tool_visibility,
            hook_metadata,
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Propagates registered tool-policy errors before exposing any prompt to the model.
    pub async fn generateToolsPromptCnForHost(
        prompt_hooks: &PromptHookRegistry,
        chat_id: Option<String>,
        has_backend_image_recognition: bool,
        chat_model_has_direct_image: bool,
        has_backend_audio_recognition: bool,
        has_backend_video_recognition: bool,
        chat_model_has_direct_audio: bool,
        chat_model_has_direct_video: bool,
        saf_bookmark_names: &[String],
        host_environment: &HostEnvironmentDescriptor,
        tool_visibility: &HashMap<String, bool>,
        hook_metadata: HashMap<String, Value>,
    ) -> Result<String, String> {
        let categories = Self::getAIAllCategoriesCnForHost(
            has_backend_image_recognition,
            chat_model_has_direct_image,
            has_backend_audio_recognition,
            has_backend_video_recognition,
            chat_model_has_direct_audio,
            chat_model_has_direct_video,
            saf_bookmark_names,
            host_environment,
        );
        compose_tool_prompt(
            prompt_hooks,
            chat_id,
            false,
            categories,
            tool_visibility,
            hook_metadata,
        )
        .await
    }

    #[allow(non_snake_case)]
    pub fn applyHostEnvironmentToCategory(
        mut category: SystemToolPromptCategory,
        host_environment: &HostEnvironmentDescriptor,
        use_english: bool,
    ) -> SystemToolPromptCategory {
        category.category_header = join_non_empty_lines(vec![
            category.category_header,
            hostPromptHeader(host_environment, use_english),
        ]);
        for tool in &mut category.tools {
            applyHostEnvironmentToTool(tool, host_environment, use_english);
        }
        category
    }
}

fn join_non_empty_lines(lines: Vec<String>) -> String {
    lines
        .into_iter()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[allow(non_snake_case)]
fn hostPromptHeader(host_environment: &HostEnvironmentDescriptor, use_english: bool) -> String {
    if use_english {
        format!(
            "File host {} (`{}`). Use . for the current directory. For another node use node_id with a path on that node, or nodeName:/path.",
            host_environment.displayName,
            host_environment.id
        )
    } else {
        format!(
            "当前文件 Host 为 {}（`{}`）。用 . 表示当前目录。跨设备传 node_id 和目标端路径，或使用 nodeName:/路径。",
            host_environment.displayName,
            host_environment.id
        )
    }
}

#[allow(non_snake_case)]
fn applyHostEnvironmentToTool(
    tool: &mut ToolPrompt,
    host_environment: &HostEnvironmentDescriptor,
    use_english: bool,
) {
    tool.parameters_structured.retain(|parameter| {
        !matches!(
            parameter.name.as_str(),
            "environment" | "source_environment" | "dest_environment"
        )
    });

    for parameter in &mut tool.parameters_structured {
        match parameter.name.as_str() {
            "path" | "source" | "destination" | "folder_path" => {
                parameter.description = hostPathParameterDescription(host_environment, use_english);
            }
            _ => {}
        }
    }

    if tool.name == "copy_file" {
        tool.description = if use_english {
            "Copy a file or directory through VFS paths.".to_string()
        } else {
            "通过 VFS 路径复制文件或目录。".to_string()
        };
    }
}

#[allow(non_snake_case)]
fn hostPathParameterDescription(
    _host_environment: &HostEnvironmentDescriptor,
    use_english: bool,
) -> String {
    if use_english {
        "Relative to the bound directory, or an absolute VFS or native path on the selected node.".to_string()
    } else {
        "相对绑定目录的路径，或目标端的 VFS 或原生绝对路径。".to_string()
    }
}

#[allow(non_snake_case)]
fn applyToolVisibility(
    categories: Vec<SystemToolPromptCategory>,
    tool_visibility: &HashMap<String, bool>,
) -> Vec<SystemToolPromptCategory> {
    if tool_visibility.is_empty() {
        return categories;
    }
    categories
        .into_iter()
        .filter_map(|mut category| {
            category
                .tools
                .retain(|tool| tool_visibility.get(&tool.name).copied().unwrap_or(true));
            if category.tools.is_empty() {
                None
            } else {
                Some(category)
            }
        })
        .collect()
}

/// Renders only the actual tools retained by registered prompt policy hooks.
async fn compose_tool_prompt(
    prompt_hooks: &PromptHookRegistry,
    chat_id: Option<String>,
    use_english: bool,
    categories: Vec<SystemToolPromptCategory>,
    tool_visibility: &HashMap<String, bool>,
    hook_metadata: HashMap<String, Value>,
) -> Result<String, String> {
    let visible_categories = applyToolVisibility(categories, tool_visibility);
    let available_tools = buildToolHookPayload(&visible_categories);
    let mut metadata = HashMap::from([
        ("toolVisibility".to_string(), json!(tool_visibility)),
    ]);
    metadata.extend(hook_metadata);

    let build_context = prompt_hooks
        .dispatchToolPromptComposeHooks(PromptHookContext {
            stage: "build_tool_prompt".to_string(),
            tools_enabled: Some(true),
            chat_id: chat_id.clone(),
            function_type: None,
            prompt_function_type: None,
            use_english: Some(use_english),
            raw_input: None,
            processed_input: None,
            chat_history: Vec::new(),
            prepared_history: Vec::new(),
            system_prompt: None,
            tool_prompt: None,
            model_parameters: Vec::new(),
            available_tools,
            metadata,
        })
        .await?;
    let before_context = prompt_hooks
        .dispatchToolPromptComposeHooks(PromptHookContext {
            stage: "before_compose_tool_prompt".to_string(),
            ..build_context
        })
        .await?;
    let mut prompt = match &before_context.tool_prompt {
        Some(prompt) => prompt.clone(),
        None => renderToolPromptFromAvailableTools(&before_context.available_tools),
    };
    let filter_context = prompt_hooks
        .dispatchToolPromptComposeHooks(PromptHookContext {
            stage: "filter_tool_prompt_items".to_string(),
            tool_prompt: Some(prompt),
            ..before_context
        })
        .await?;
    prompt = match &filter_context.tool_prompt {
        Some(prompt) => prompt.clone(),
        None => renderToolPromptFromAvailableTools(&filter_context.available_tools),
    };
    let after_context = prompt_hooks
        .dispatchToolPromptComposeHooks(PromptHookContext {
            stage: "after_compose_tool_prompt".to_string(),
            tool_prompt: Some(prompt),
            ..filter_context
        })
        .await?;
    let after_available_tools = after_context.available_tools.clone();
    Ok(match after_context.tool_prompt {
        Some(prompt) => prompt,
        None => renderToolPromptFromAvailableTools(&after_available_tools),
    })
}

#[allow(non_snake_case)]
fn buildToolHookPayload(categories: &[SystemToolPromptCategory]) -> Vec<HashMap<String, Value>> {
    categories
        .iter()
        .flat_map(|category| {
            category.tools.iter().map(move |tool| {
                HashMap::from([
                    ("categoryName".to_string(), json!(category.category_name)),
                    (
                        "categoryHeader".to_string(),
                        json!(category.category_header),
                    ),
                    (
                        "categoryFooter".to_string(),
                        json!(category.category_footer),
                    ),
                    ("name".to_string(), json!(tool.name)),
                    ("description".to_string(), json!(tool.description)),
                    ("parameters".to_string(), json!(tool.parameters)),
                    ("details".to_string(), json!(tool.details)),
                    ("notes".to_string(), json!(tool.notes)),
                    (
                        "parametersStructured".to_string(),
                        json!(tool.parameters_structured),
                    ),
                ])
            })
        })
        .collect()
}

#[allow(non_snake_case)]
fn renderToolPromptFromAvailableTools(available_tools: &[HashMap<String, Value>]) -> String {
    if available_tools.is_empty() {
        return String::new();
    }
    buildToolPromptCategories(available_tools)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[allow(non_snake_case)]
fn buildToolPromptCategories(
    available_tools: &[HashMap<String, Value>],
) -> Vec<SystemToolPromptCategory> {
    let mut categories: Vec<SystemToolPromptCategory> = Vec::new();
    for item in available_tools {
        let category_name = string_field(item, "categoryName");
        let tool_name = string_field(item, "name");
        let description = string_field(item, "description");
        let category_index = categories
            .iter()
            .position(|category| category.category_name == category_name);
        let tool = ToolPrompt {
            name: tool_name,
            description,
            parameters: string_field(item, "parameters"),
            parameters_structured: parseToolParameterSchemas(item.get("parametersStructured")),
            details: string_field(item, "details"),
            notes: string_field(item, "notes"),
        };
        match category_index {
            Some(index) => categories[index].tools.push(tool),
            None => categories.push(SystemToolPromptCategory {
                category_name,
                category_header: string_field(item, "categoryHeader"),
                tools: vec![tool],
                category_footer: string_field(item, "categoryFooter"),
            }),
        }
    }
    categories
}

#[allow(non_snake_case)]
fn parseToolParameterSchemas(value: Option<&Value>) -> Vec<ToolParameterSchema> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| serde_json::from_value::<ToolParameterSchema>(item.clone()).ok())
            .collect(),
        _ => Vec::new(),
    }
}

fn string_field(item: &HashMap<String, Value>, key: &str) -> String {
    item.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn category(name: &str, tools: Vec<ToolPrompt>) -> SystemToolPromptCategory {
    SystemToolPromptCategory {
        category_name: name.to_string(),
        category_header: String::new(),
        tools,
        category_footer: String::new(),
    }
}

fn tool(name: &str, description: &str, parameters: Vec<ToolParameterSchema>) -> ToolPrompt {
    ToolPrompt {
        name: name.to_string(),
        description: description.to_string(),
        parameters: String::new(),
        parameters_structured: parameters,
        details: String::new(),
        notes: String::new(),
    }
}

fn param(
    name: &str,
    value_type: &str,
    description: &str,
    required: bool,
    default: Option<&str>,
) -> ToolParameterSchema {
    ToolParameterSchema {
        name: name.to_string(),
        value_type: value_type.to_string(),
        description: description.to_string(),
        required,
        default: default.map(ToOwned::to_owned),
    }
}

fn basic_tools_en() -> SystemToolPromptCategory {
    let default_wait_ms = PACKAGE_WAIT_MS.to_string();
    category(
        "Available tools",
        vec![
            tool(
                "package_wait",
                "Collect new output and results from an existing execution. Before waiting, complete any useful work that can proceed without the pending result. Call package_wait only when no such work remains and further progress requires that result. To collect several results concurrently, specify a distinct execution_id for each wait in the same response. Omitting the ID collects one pending result. current_time records when the receipt was returned.",
                vec![
                    param("execution_id", "string", "Execution ID returned by a package call", false, None),
                    param("timeout_ms", "integer", &format!("Maximum wait in milliseconds (0 to {PACKAGE_WAIT_MAX_MS}, defaults to {PACKAGE_WAIT_MS}). Use 0 to read immediately, a small positive value for a brief check, or a longer budget when the next step requires completion. Returns early on completion."), false, Some(&default_wait_ms)),
                ],
            ),
            tool(
                "use_package",
                "Activate a package for use in the current session.",
                vec![param(
                    "package_name",
                    "string",
                    "name of the package to activate",
                    true,
                    None,
                )],
            ),
            tool(
                "list_core_nodes",
                "List the current device and every device in the current device space, including each device name, platform, model, ID, and current reachability. Every listed device name or ID is a valid switch_core target.",
                vec![],
            ),
            tool(
                "switch_core",
                "Emit a target-device marker for another currently reachable device. The runtime prepares this chat's synced files on the target before moving execution after the turn; unavailable files abort the switch and preserve the current owner. External mounts remain on their source device. Fails when the target is not a reachable device-space member. Accepts a device name, a user name, a unique ID prefix, or the exact ID from list_core_nodes.",
                vec![param(
                    "node_id",
                    "string",
                    "target device: a name or exact ID from list_core_nodes, or a unique ID prefix",
                    true,
                    None,
                )],
            ),
        ],
    )
}

fn basic_tools_cn() -> SystemToolPromptCategory {
    let default_wait_ms = PACKAGE_WAIT_MS.to_string();
    category(
        "可用工具",
        vec![
            tool(
                "package_wait",
                "领取已有执行的新增输出和结果。等待前先完成所有不依赖该结果、能推进当前任务的工作。只有这些工作都已做完，且继续推进必须用到该结果时，才调用 package_wait。需要同轮并发领取多个结果时，为每次等待指定不同的 execution_id。省略 ID 时领取一份待领取结果。current_time 记录回执返回时间。",
                vec![
                    param("execution_id", "string", "包调用返回的执行 ID", false, None),
                    param("timeout_ms", "integer", &format!("等待上限为 0 至 {PACKAGE_WAIT_MAX_MS} 毫秒，省略时为 {PACKAGE_WAIT_MS}。0 表示立即读取，较小的正值用于短暂查看，下一步必须等到任务结束时可给更长预算。任务完成会提前返回。"), false, Some(&default_wait_ms)),
                ],
            ),
            tool(
                "use_package",
                "在当前会话中激活包。",
                vec![param("package_name", "string", "要激活的包名", true, None)],
            ),
            tool(
                "list_core_nodes",
                "列出当前设备和当前设备空间内的全部设备，包括每台设备的名称、平台、型号、ID 和当前是否可达。列表中的设备名称或 ID 均可作为 switch_core 的目标。",
                vec![],
            ),
            tool(
                "switch_core",
                "为当前设备空间内另一台当前可达的设备输出目标标记；本轮结束后，运行时先为目标设备下载当前聊天的同步文件，确认落盘后再切换执行；文件不可用则中止切换，保留原设备。外部挂载仍在来源设备。目标不是可达的空间成员时会返回失败。接受设备名、用户名、唯一 ID 前缀或 list_core_nodes 返回的完整 ID。",
                vec![param("node_id", "string", "目标设备：list_core_nodes 返回的设备名或完整 ID，或唯一 ID 前缀", true, None)],
            ),
        ],
    )
}

fn node_parameter(english: bool) -> ToolParameterSchema {
    param("node_id", "string", if english {
        "Device name, ID or unique prefix from list_core_nodes. Omit for local calls."
    } else { "list_core_nodes 返回的设备名、ID 或唯一前缀。本机可省略。" }, false, None)
}

fn mutation_parameter(english: bool) -> ToolParameterSchema {
    param("idempotency_key", "string", if english {
        "Unique key for one intent. Reuse it with identical arguments on retry. New intent, new key."
    } else { "每个操作意图用唯一键。同一意图重试时复用原键和参数。再次执行需换新键。" }, false, None)
}

/// Public terminal definitions are shared by the text prompt, native tool schema and access settings.
fn terminal_tools(english: bool) -> SystemToolPromptCategory {
    let msg = |en: &'static str, cn: &'static str| if english { en } else { cn };
    let node = || node_parameter(english);
    let session = || param("session_id", "string", msg(
        "Exact live terminal://node/session handle. Never reuse a closed one-shot ID.",
        "原样传入存活的 terminal://节点/会话 句柄。已关闭的一次性会话不可复用。"), true, None);
    let command = || param("command", "string", msg("Command for the selected shell", "目标解释器的命令"), true, None);
    let cwd = || param("cwd", "string", msg(
        "Relative to a listed workspace on the executing node. Omit to use its configured directory.",
        "执行节点已列出的工作区相对路径。省略时沿用该节点目录规则。"), false, None);
    category(msg("Terminal Tools", "终端工具"), vec![
        tool("get_terminal_info", msg(
            "List available shell profiles, defaultProfileId and profileRevision on the selected node.",
            "查询执行节点的可用解释器、profile ID、默认配置和配置修订号。"), vec![node()]),
        tool("execute_hidden_terminal_command", msg(
            "Use the shared hidden shell for short checks needing the same environment. Inspect exitCode, timedOut and truncated. For an isolated command use execute_in_terminal_session with one_shot=true.",
            "复用同一隐藏执行环境的短检查，查看 exitCode、timedOut 和 truncated。独立单次命令使用 execute_in_terminal_session 并传 one_shot=true。"), vec![
            command(), node(), cwd(),
            param("executor_key", "string", msg("Hidden shell context key", "隐藏执行环境标识"), false, Some("default")),
            param("timeout_ms", "integer", msg("Command deadline in ms", "命令超时毫秒数"), false, Some("120000")),
        ]),
        tool("create_terminal_session", msg(
            "Open a persistent interactive shell only when a TTY or shared state is needed. Keep its sessionId.",
            "需要交互或保留状态时打开持久终端，保存返回的 sessionId。"), vec![
            param("session_name", "string", msg("Session name", "会话名"), true, None),
            node(), cwd(),
            param("profile_id", "string", msg("Saved profile ID from get_terminal_info", "get_terminal_info 返回的配置 ID"), false, None),
            param("type", "string", msg("Interpreter type, mutually exclusive with profile_id", "解释器类型，与 profile_id 互斥"), false, None),
        ]),
        tool("execute_in_terminal_session", msg(
            "For one noninteractive command set one_shot=true and supply command and optional node_id directly. No session creation or discovery required. A private process closes after exit. Otherwise use a live session. Never resubmit running work or reuse a closed handle.",
            "一次性非交互命令直接传 one_shot=true、command 和可选 node_id，无需查找或创建会话。专属进程退出后自动关闭。交互操作使用存活会话。running 时勿重发，closed 后勿复用。"), vec![
            param("session_id", "string", msg(
                "Required live handle unless one_shot=true, when this field must be omitted.",
                "交互执行必填存活的 terminal://节点/会话 句柄。one_shot=true 时禁止传入。"), false, None),
            param("one_shot", "boolean", msg(
                "Run in an isolated process with automatic cleanup on exit.",
                "在专属进程中执行，退出后自动回收。"), false, Some("false")),
            command(), node(),
            param("timeout_ms", "integer", msg("Foreground wait in ms", "前台等待毫秒数"), false, Some("20000")),
        ]),
        tool("get_terminal_session_screen", msg(
            "Read the visible screen tail of a live session (4 KiB).", "读取存活会话的可见屏幕末尾，最多 4 KiB。"), vec![session(), node()]),
        tool("input_in_terminal_session", msg(
            "Send text or a control key to a live session.", "向存活会话发送文本或控制键。"), vec![
            session(), node(),
            param("input", "string", msg("Literal text", "原样输入的文本"), false, None),
            param("control", "string", msg("Control key, e.g. enter", "控制键，如 enter"), false, None),
        ]),
        tool("close_terminal_session", msg(
            "Release a live session once. Closed IDs are retired.", "关闭存活会话。关闭后句柄失效。"), vec![session(), node()]),
    ])
}

fn file_category(name: &str, mut tools: Vec<ToolPrompt>, english: bool) -> SystemToolPromptCategory {
    for item in &mut tools {
        item.parameters_structured.push(node_parameter(english));
        if matches!(item.name.as_str(), "write_file" | "edit_file" | "delete_file" | "make_directory"
            | "copy_file" | "move_file" | "download_file") {
            item.parameters_structured.push(mutation_parameter(english));
        }
    }
    category(name, tools)
}

fn file_system_tools_en() -> SystemToolPromptCategory {
    file_category("File System Tools", vec![
        tool("list_files", "List a small page sorted by name. Use file_info for a known path.", vec![
            param("path", "string", "Directory", true, None),
            param("filter", "string", "Case-insensitive name substring", false, None),
            param("offset", "integer", "1-based index or nextOffset", false, Some("1")),
            param("limit", "integer", "Entries, at most 100", false, Some("20")),
        ]),
        tool("read_file", "Read bounded text. Use query to locate a section. Continue with version and byte_offset=nextByteOffset, including partialLine. Media handling is automatic.", vec![
            param("path", "string", "File path", true, None),
            param("offset", "integer", "1-based starting line or nextOffset", false, Some("1")),
            param("limit", "integer", "Maximum lines, capped at 2000", false, Some("120")),
            param("max_bytes", "integer", "UTF-8 byte budget, 4 to 51200", false, Some("4096")),
            param("byte_offset", "integer", "Zero-based byte cursor instead of offset. Documents use extracted text.", false, None),
            param("query", "string", "Single-line literal. If unmatched with nextByteOffset, continue the search there.", false, None),
            param("version", "string", "Weak file version from read_file or file_info", false, None),
        ]),
        tool("write_file", "Create or overwrite. Always set idempotency_key for append. Reuse it after a lost reply. Never repeat an uncertain write with a new key.", vec![param("path", "string", "File path", true, None), param("content", "string", "File content", true, None), param("append", "boolean", "Append to the file", false, Some("false"))]),
        tool("edit_file", "Edit an existing file by replacing one uniquely matched text region.", vec![param("path", "string", "VFS file path", true, None), param("old", "string", "the exact content to be matched; include enough context to identify one location", true, None), param("new", "string", "replacement text; an empty string deletes the matched text", true, None)]),
        tool("delete_file", "Delete a file or directory.", vec![param("path", "string", "target VFS path", true, None), param("recursive", "boolean", "boolean", false, Some("false"))]),
        tool("make_directory", "Create a directory.", vec![param("path", "string", "VFS directory path", true, None), param("create_parents", "boolean", "boolean", false, Some("false"))]),
        tool("move_file", "Move or rename a file or directory.", vec![param("source", "string", "source VFS path", true, None), param("destination", "string", "destination VFS path", true, None)]),
        tool("copy_file", "Copy a file or directory.", vec![param("source", "string", "source VFS path", true, None), param("destination", "string", "destination VFS path", true, None), param("recursive", "boolean", "copy directories recursively", false, Some("false"))]),
        tool("file_info", "Stat one path for existence, type, size, permissions, modification time and version.", vec![param("path", "string", "File or directory", true, None)]),
        tool("find_files", "Find paths by pattern, ordered and paginated.", vec![param("path", "string", "VFS search path", true, None), param("pattern", "string", "search pattern, e.g. \"*.jpg\"", true, None), param("max_depth", "integer", "optional, controls depth of subdirectory search, -1=unlimited", false, None), param("use_path_pattern", "boolean", "boolean", false, Some("false")), param("case_insensitive", "boolean", "boolean", false, Some("false")), param("offset", "integer", "1-based index or nextOffset", false, Some("1")), param("limit", "integer", "Entries, at most 100", false, Some("20"))]),
        tool("grep_code", "Locate regex hits with file paths and line numbers. Refine capped searches.", vec![param("path", "string", "VFS search path", true, None), param("pattern", "string", "regex pattern", true, None), param("file_pattern", "string", "file filter", false, Some("\"*\"")), param("case_insensitive", "boolean", "boolean", false, Some("false")), param("context_lines", "integer", "lines of context before/after match", false, Some("1")), param("max_results", "integer", "max matches", false, Some("12"))]),
        tool("download_file", "Download a file from the internet. Two modes: (1) Provide `url` + `destination`. (2) Provide `visit_key` + (`link_number` or `image_number`) + `destination` to download an item by index from a previous `visit_web` result.", vec![param("url", "string", "optional, file URL. If omitted, use visit_key + link_number/image_number to download from a previous visit_web result", false, None), param("visit_key", "string", "optional, visitKey from a previous visit_web result", false, None), param("link_number", "integer", "optional, 1-based link index from Results (use with visit_key)", false, None), param("image_number", "integer", "optional, 1-based image index from Images (use with visit_key)", false, None), param("destination", "string", "destination VFS path", true, None), param("headers", "string", "optional HTTP headers as JSON object string, e.g. {\"Referer\":\"...\"}", false, None)]),
    ], true)
}

fn file_system_tools_cn() -> SystemToolPromptCategory {
    file_category("文件系统工具", vec![
        tool("list_files", "按名称分页列目录。已知路径直接用 file_info。", vec![
            param("path", "string", "目录", true, None),
            param("filter", "string", "名称子串，忽略大小写", false, None),
            param("offset", "integer", "从 1 开始，续页用 nextOffset", false, Some("1")),
            param("limit", "integer", "条目数，最多 100", false, Some("20")),
        ]),
        tool("read_file", "有界读取，先用 query 定位章节。续读传 version 和 byte_offset=nextByteOffset，超长行 partialLine 也可续读。媒体自动处理。", vec![
            param("path", "string", "文件路径", true, None),
            param("offset", "integer", "起始行从 1 开始，续页可用 nextOffset", false, Some("1")),
            param("limit", "integer", "行数，最多 2000", false, Some("120")),
            param("max_bytes", "integer", "UTF-8 字节预算，4 到 51200", false, Some("4096")),
            param("byte_offset", "integer", "从 0 开始的字节位置，不叠加行偏移。文档按提取文本计。", false, None),
            param("query", "string", "单行字面量。未命中且有 nextByteOffset 时从该处续搜。", false, None),
            param("version", "string", "前次读取或 file_info 返回的弱版本", false, None),
        ]),
        tool("write_file", "创建或覆写。追加务必传 idempotency_key。回执丢失时复用原键，结果不明时勿换键重发。", vec![param("path", "string", "文件路径", true, None), param("content", "string", "文件内容", true, None), param("append", "boolean", "追加写入", false, Some("false"))]),
        tool("edit_file", "精准编辑已存在文件，将唯一匹配的原始内容替换为新内容。", vec![param("path", "string", "VFS 文件路径", true, None), param("old", "string", "用于精确匹配的原始内容，需包含足够上下文以唯一定位", true, None), param("new", "string", "替换后的内容；空字符串表示删除匹配内容", true, None)]),
        tool("delete_file", "删除文件或目录。", vec![param("path", "string", "目标 VFS 路径", true, None), param("recursive", "boolean", "布尔值", false, Some("false"))]),
        tool("make_directory", "创建目录。", vec![param("path", "string", "VFS 目录路径", true, None), param("create_parents", "boolean", "布尔值", false, Some("false"))]),
        tool("move_file", "移动或重命名文件或目录。", vec![param("source", "string", "源 VFS 路径", true, None), param("destination", "string", "目标 VFS 路径", true, None)]),
        tool("copy_file", "复制文件或目录。", vec![param("source", "string", "源 VFS 路径", true, None), param("destination", "string", "目标 VFS 路径", true, None), param("recursive", "boolean", "是否递归复制目录", false, Some("false"))]),
        tool("file_info", "查询单个路径是否存在、类型、大小、权限、修改时间和版本。", vec![param("path", "string", "文件或目录", true, None)]),
        tool("find_files", "按模式搜索文件，按路径排序分页。", vec![param("path", "string", "VFS 搜索路径", true, None), param("pattern", "string", "搜索模式，例如\"*.jpg\"", true, None), param("max_depth", "integer", "可选，控制子目录搜索深度，-1=无限", false, None), param("use_path_pattern", "boolean", "布尔值", false, Some("false")), param("case_insensitive", "boolean", "布尔值", false, Some("false")), param("offset", "integer", "起始位置或 nextOffset", false, Some("1")), param("limit", "integer", "条目数，最多 100", false, Some("20"))]),
        tool("grep_code", "正则检索，返回路径和行号。结果受限时缩小范围。", vec![param("path", "string", "VFS 搜索路径", true, None), param("pattern", "string", "正则表达式模式", true, None), param("file_pattern", "string", "文件过滤", false, Some("\"*\"")), param("case_insensitive", "boolean", "布尔值", false, Some("false")), param("context_lines", "integer", "匹配行前后的上下文行数", false, Some("1")), param("max_results", "integer", "最大匹配数", false, Some("12"))]),
        tool("download_file", "从互联网下载文件。有两种用法：1）提供 `url` + `destination` 直接下载。2）提供 `visit_key` +（`link_number` 或 `image_number`）+ `destination`，从上一次 `visit_web` 的 Results/Images 编号中按序号下载。", vec![param("url", "string", "可选, 文件URL。不传时可使用 visit_key + link_number/image_number 从上一次 visit_web 结果按编号下载", false, None), param("visit_key", "string", "可选, 上一次 visit_web 返回的 visitKey", false, None), param("link_number", "integer", "可选, 整数, Results 中的链接编号（从1开始，需要配合 visit_key）", false, None), param("image_number", "integer", "可选, 整数, Images 中的图片编号（从1开始，需要配合 visit_key）", false, None), param("destination", "string", "保存到的 VFS 路径", true, None), param("headers", "string", "可选：HTTP请求头，JSON对象字符串，例如{\"Referer\":\"...\"}", false, None)]),
    ], false)
}

#[cfg(test)]
mod file_terminal_contract_tests {
    use super::*;

    #[test]
    fn both_languages_expose_one_managed_schema_per_operation() {
        for english in [true, false] {
            let categories = if english {
                SystemToolPrompts::getAIAllCategoriesEn(false, false, false, false, false, false, &[])
            } else {
                SystemToolPrompts::getAIAllCategoriesCn(false, false, false, false, false, false, &[])
            };
            let catalog = SystemToolPrompts::getManageableToolPrompts(english);
            for (name, fields) in [
                ("read_file", &["path", "offset", "limit", "max_bytes", "byte_offset", "version", "query"][..]),
                ("list_files", &["filter", "offset", "limit"][..]),
                ("find_files", &["pattern", "offset", "limit"][..]),
                ("write_file", &["content", "append", "idempotency_key"][..]),
                ("get_terminal_info", &[][..]),
                ("execute_hidden_terminal_command", &["command", "executor_key", "timeout_ms", "cwd"][..]),
                ("create_terminal_session", &["profile_id", "type", "session_name", "cwd"][..]),
                ("execute_in_terminal_session", &["command", "session_id", "one_shot", "timeout_ms"][..]),
                ("get_terminal_session_screen", &["session_id"][..]),
                ("input_in_terminal_session", &["session_id", "input", "control"][..]),
                ("close_terminal_session", &["session_id"][..]),
            ] {
                let mut tools = categories.iter().flat_map(|group| &group.tools).filter(|item| item.name == name);
                let prompt = tools.next().unwrap();
                assert!(tools.next().is_none(), "{name} listed twice");
                assert_eq!(catalog.iter().filter(|item| item.name == name).count(), 1);
                for key in fields.iter().copied().chain(std::iter::once("node_id")) {
                    assert_eq!(prompt.parameters_structured.iter().filter(|p| p.name == key).count(), 1, "{name}.{key}");
                }
                assert!(!prompt.parameters_structured.iter().any(|p| p.name == "result_format"));
                if name == "execute_in_terminal_session" {
                    let field = |key: &str| prompt.parameters_structured.iter().find(|p| p.name == key).unwrap();
                    assert!(field("command").required);
                    assert!(!field("session_id").required);
                    assert_eq!(field("one_shot").value_type, "boolean");
                    assert_eq!(field("one_shot").default.as_deref(), Some("false"));
                }
            }
            let visible = applyToolVisibility(categories, &HashMap::from([("execute_hidden_terminal_command".into(), false)]));
            assert!(!visible.iter().flat_map(|group| &group.tools).any(|tool| tool.name == "execute_hidden_terminal_command"));
        }
    }
}

fn http_tools_en() -> SystemToolPromptCategory {
    category("HTTP Tools", vec![tool("visit_web", "Visit a webpage and extract information (including optional image links). Two modes: (1) Provide `url` to visit a new page. (2) Follow a link from a previous visit by providing `visit_key` + `link_number`. The returned text often includes a `Results:` section like `[1] ...`, `[2] ...` - those bracketed numbers are 1-based indices. Use that exact number as `link_number` (range: 1..links.length). If you need images, set `include_image_links=true` and the tool will return an `Images:` section with 1-based indices. IMPORTANT: do NOT use `link_number` to download images; instead use `download_file` with `visit_key` + `image_number`. IMPORTANT: this tool is for webpage browsing/extraction, not a replacement for raw HTTP GET/POST requests; if you use it where you actually need API responses or precise response bodies, it may return empty or incomplete content. NOTE: this tool is browsing-only/read-only and does not perform interactive actions such as login, click, fill, submit, or workflow automation.", vec![param("url", "string", "optional, webpage URL", false, None), param("visit_key", "string", "optional, string, the visitKey from a previous visit_web result", false, None), param("link_number", "integer", "optional, int, 1-based index of the link to follow (matches the `[n]` in Results; range 1..links.length)", false, None), param("include_image_links", "boolean", "optional, boolean, when true include extracted image links in the result (imageLinks)", false, None), param("headers", "string", "optional HTTP headers as JSON object string, e.g. {\"Referer\":\"...\"}", false, None), param("user_agent_preset", "string", "optional, quick select user agent: desktop/android", false, None), param("user_agent", "string", "optional, full custom user agent override", false, None)])])
}

fn http_tools_cn() -> SystemToolPromptCategory {
    category("HTTP工具", vec![tool("visit_web", "访问网页并提取信息（可选包含图片链接）。有两种用法：1）提供 `url` 访问新页面。2）提供上一次 visit_web 返回的 `visit_key` + `link_number`，用来继续访问结果里的某个链接。返回文本通常会包含 `Results:` 段落，形如 `[1] ...`、`[2] ...` -- 中括号里的数字是从 1 开始的编号，请把该编号原样作为 `link_number`（范围：1..links.length），不要按 0 起始。若需要图片，请设置 `include_image_links=true`，工具会额外返回 `Images:` 段落以及从 1 开始的图片编号。重要：下载图片不要用 `link_number` 乱点页面链接；请使用 `download_file` 的 `visit_key` + `image_number` 按图片编号下载。重要：这个工具用于网页浏览/提取，不能替代原始 HTTP GET/POST 请求；如果你实际需要的是接口返回体或精确响应内容，用它时可能会得到空结果或不完整内容。注意：该工具仅支持浏览/读取操作，不执行登录、点击、填写、提交等交互自动化。", vec![param("url", "string", "可选, 网页URL", false, None), param("visit_key", "string", "可选, 字符串, 上一次 visit_web 返回的 visitKey", false, None), param("link_number", "integer", "可选, 整数, 要继续访问的链接编号（从1开始，对应 Results 里的 `[n]`；范围 1..links.length）", false, None), param("include_image_links", "boolean", "可选, boolean, 为 true 时在结果中额外包含提取到的图片链接列表（imageLinks）", false, None), param("headers", "string", "可选：HTTP请求头，JSON对象字符串，例如{\"Referer\":\"...\"}", false, None), param("user_agent_preset", "string", "可选：UA预设，快速选择：desktop/android", false, None), param("user_agent", "string", "可选：完整自定义UA（优先级高于预设）", false, None)])])
}
