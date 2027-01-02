/// Classifies reviewable tool calls for the AI compliance review gate.
///
/// High-risk tools are not workspace-scoped and are governed by their own toggle. File tools are
/// identified by their access boundary plus this local-name set so package-qualified file tools
/// (`pkg:copy_file`) follow the same review path.
pub struct HighRiskToolCatalog;

impl HighRiskToolCatalog {
    /// Optional declaration parameter read only by the review flow and stripped before execution.
    pub const CALL_PURPOSE_PARAM: &'static str = "call_purpose";

    /// Shared schema description for the optional call-purpose declaration.
    pub const CALL_PURPOSE_DESCRIPTION: &'static str = "optional, one short sentence declaring WHY this call is needed (purpose and expected effect), used for AI compliance review; 可选：一句话说明本次调用的目的与预期效果，用于 AI 合规审查";

    /// High-risk tools exposed by the AI surface (24-equivalent core destructive set).
    pub const HIGH_RISK_TOOLS: &'static [&'static str] = &[
        // Command/code execution
        "execute_cli_command",
        "execute_in_terminal_session",
        "execute_in_terminal_session_streaming",
        "execute_hidden_terminal_command",
        "input_in_terminal_session",
        "edge_execute",
        "io_execute",
        // App and system management
        "install_app",
        "uninstall_app",
        "stop_app",
        "start_app",
        "modify_system_setting",
        // Browser code execution and file upload
        "browser_evaluate",
        "browser_run_code",
        "browser_file_upload",
        // Network egress
        "http_request",
        "multipart_request",
        // Proxy and orchestration entry points
        "use_package",
        "package_proxy",
        "send_message_to_ai",
    ];

    /// Workspace-protected file tool local names (built-in and package-qualified).
    pub const FILE_TOOLS: &'static [&'static str] = &[
        "list_files",
        "read_file",
        "read_file_part",
        "read_file_full",
        "read_file_binary",
        "write_file",
        "write_file_binary",
        "create_file",
        "edit_file",
        "apply_file",
        "delete_file",
        "make_directory",
        "find_files",
        "grep_code",
        "file_exists",
        "move_file",
        "copy_file",
        "file_info",
        "zip_files",
        "unzip_files",
        "open_file",
        "share_file",
        "download_file",
    ];

    /// Returns whether a tool name (possibly package-qualified) is in the high-risk catalog.
    pub fn isHighRiskTool(toolName: &str) -> bool {
        let localName = local_tool_name(toolName);
        Self::HIGH_RISK_TOOLS.contains(&localName)
    }

    /// Returns whether a tool name (possibly package-qualified) is a workspace-protected file tool.
    pub fn isFileTool(toolName: &str) -> bool {
        let localName = local_tool_name(toolName);
        Self::FILE_TOOLS.contains(&localName)
    }

    /// Returns whether a tool is covered by AI compliance review (file tools plus high-risk tools).
    pub fn isReviewableTool(toolName: &str) -> bool {
        Self::isHighRiskTool(toolName) || Self::isFileTool(toolName)
    }

    /// Returns the English operation summary for high-risk tools; non-catalog tools return None.
    pub fn operationSummary(toolName: &str) -> Option<&'static str> {
        match local_tool_name(toolName) {
            "execute_cli_command" => Some("execute a shell/CLI command"),
            "execute_in_terminal_session" | "execute_in_terminal_session_streaming" => {
                Some("execute a command in a terminal session")
            }
            "execute_hidden_terminal_command" => {
                Some("execute a hidden terminal command without visible UI")
            }
            "input_in_terminal_session" => {
                Some("send input into a running terminal session (may drive an interactive shell/REPL)")
            }
            "edge_execute" | "io_execute" => Some("execute an external device/IO operation"),
            "install_app" => Some("install an application"),
            "uninstall_app" => Some("uninstall an application"),
            "stop_app" => Some("force-stop an application"),
            "start_app" => Some("launch an installed application"),
            "modify_system_setting" => Some("modify system settings"),
            "browser_evaluate" => Some("execute JavaScript in the active browser page"),
            "browser_run_code" => Some("execute browser automation code"),
            "browser_file_upload" => {
                Some("upload a local file through the active browser file chooser")
            }
            "http_request" => Some("perform an arbitrary HTTP request (potential data exfiltration)"),
            "multipart_request" => Some("perform a multipart HTTP upload (potential data exfiltration)"),
            "use_package" => Some("invoke an arbitrary package tool (proxy execution)"),
            "package_proxy" => Some("proxy-execute another tool by name"),
            "send_message_to_ai" => Some("send a message to an AI conversation, triggering another agent turn"),
            _ => None,
        }
    }
}

/// Returns the unqualified tool name after any package prefix.
fn local_tool_name(toolName: &str) -> &str {
    toolName.rsplit_once(':').map_or(toolName, |(_, local)| local)
}

#[cfg(test)]
mod tests {
    use super::HighRiskToolCatalog;

    /// Package-qualified names resolve through their local suffix.
    #[test]
    fn package_qualified_names_match_their_local_tool() {
        assert!(HighRiskToolCatalog::isHighRiskTool("system_tools:install_app"));
        assert!(HighRiskToolCatalog::isHighRiskTool("browser:browser_run_code"));
        assert!(HighRiskToolCatalog::isFileTool("extended_file_tools:copy_file"));
        assert!(HighRiskToolCatalog::isReviewableTool("extended_file_tools:delete_file"));
        assert!(!HighRiskToolCatalog::isReviewableTool("unknown_package:custom_tool"));
    }

    /// Every catalog entry carries a non-empty operation summary for the review prompt.
    #[test]
    fn catalog_entries_have_operation_summaries() {
        for tool in HighRiskToolCatalog::HIGH_RISK_TOOLS {
            assert!(
                HighRiskToolCatalog::operationSummary(tool).is_some_and(|summary| !summary.is_empty()),
                "missing summary for {tool}"
            );
        }
    }
}
