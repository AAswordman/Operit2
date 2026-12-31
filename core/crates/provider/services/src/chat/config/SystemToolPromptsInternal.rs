use operit_host_api::HostEnvironmentDescriptor;

use crate::chat::config::SystemToolPrompts::{
    SystemToolPromptCategory, SystemToolPrompts, ToolParameterSchema, ToolPrompt,
};

pub struct SystemToolPromptsInternal;

impl SystemToolPromptsInternal {
    #[allow(non_snake_case)]
    pub fn internalToolCategoriesEn() -> Vec<SystemToolPromptCategory> {
        Self::internalToolCategoriesEnForHost(&HostEnvironmentDescriptor::android())
    }

    #[allow(non_snake_case)]
    pub fn internalToolCategoriesEnForHost(
        host_environment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        internalToolCategoriesEnSource()
            .into_iter()
            .map(|category| {
                SystemToolPrompts::applyHostEnvironmentToCategory(category, host_environment, true)
            })
            .collect()
    }

    #[allow(non_snake_case)]
    pub fn internalToolCategoriesCn() -> Vec<SystemToolPromptCategory> {
        Self::internalToolCategoriesCnForHost(&HostEnvironmentDescriptor::android())
    }

    #[allow(non_snake_case)]
    pub fn internalToolCategoriesCnForHost(
        host_environment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        internalToolCategoriesCnSource()
            .into_iter()
            .map(|category| {
                SystemToolPrompts::applyHostEnvironmentToCategory(category, host_environment, false)
            })
            .collect()
    }
}

fn internalToolCategoriesEnSource() -> Vec<SystemToolPromptCategory> {
    vec![
        category(
            "Internal Tools",
            "",
            vec![
                tool(
                    "sleep",
                    "Wait for the specified duration before continuing.",
                    "",
                    vec![param("duration_ms", "integer", "Milliseconds, integer from 0 to 2147483647", false, Some("1000".to_string()))],
                    "",
                    "",
                ),
                tool(
                    "read_file_part",
                    "Read file content by line range.",
                    "",
                    vec![
                        param("path", "string", "VFS file path", true, None),
                        param("start_line", "integer", "starting line number, 1-indexed", false, Some("1".to_string())),
                        param("end_line", "integer", "ending line number, 1-indexed, inclusive, optional", false, Some("start_line + 199".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "create_file",
                    "Create a new file with full content. (write_file is preferred for all writing/creating operations)",
                    "",
                    vec![
                        param("path", "string", "VFS file path", true, None),
                        param("new", "string", "full file content for the new file", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_terminal_info",
                    "Get terminal platform info and supported terminal types.",
                    "",
                    vec![],
                    "On Android, chroot is a real Linux chroot and never nests PRoot. Full-access chroot retains its authorized root identity, mounts Android runtime directories for shell scripts, and recursively mounts the host filesystem at /android-host/; use /android-host/<path> for Android-native paths. Android shell.sh scripts using /system/bin/sh, getprop or cmd can run in full-access chroot. With read-only or workspace-write access, only selected workspace directories, the private chroot home, and /proc, /dev and /sys are mounted; Android system directories and shared storage are not exposed wholesale, so scripts requiring Android must use the android-system profile. The Android system shell runs in the host namespace and uses the configured shell/root transport; use it for host operations such as /system/bin/sh, cmd, su, unshare, or native chroot.",
                    "",
                ),
                tool(
                    "apply_file",
                    "Applies edits to a file by finding and replacing/deleting a matched content block.",
                    "",
                    vec![
                        param("path", "string", "file path", true, None),
                        param("type", "string", "operation type: replace | delete | create", true, None),
                        param("old", "string", "the exact content to be matched and replaced/deleted (required for replace/delete)", false, None),
                        param("new", "string", "the new content to insert (required for replace/create)", false, None)
                    ],
                    "\n  - **How it works**:\n    - The tool finds the best fuzzy match of `old` in the current file content (not by line numbers) and applies the requested operation.\n    - You can call this tool multiple times to apply multiple independent edits.\n\n  - **Parameters**:\n    - `type`:\n      - `replace`: replace the matched `old` content with `new`\n      - `delete`: delete the matched `old` content\n      - `create`: create the file when it does not exist (write `new` as full file content)\n    - `old`: required for `replace` / `delete`\n    - `new`: required for `replace` / `create`\n\n  - **CRITICAL RULES**:\n    1. **If you need to rewrite a whole existing file**: do **NOT** use apply_file to overwrite it. Instead, call `delete_file` first, then use `apply_file` with `type=create`.\n    2. **If you need to modify an existing file**: you **MUST** use `type=replace` (or `type=delete`) and provide `old` / `new`. Do **NOT** delete the whole file and rewrite it.\n",
                    "",
                ),
                tool(
                    "create_terminal_session",
                    "Create or get a terminal session.",
                    "",
                    vec![
                        param("session_name", "string", "terminal session name", true, None),
                        param("type", "string", "Exact interpreter type, such as bash, zsh, powershell, or shell, as advertised by get_terminal_info. Omission requests the host default. Unsupported types are rejected.", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_in_terminal_session",
                    "Execute a command in a terminal session and collect full output.",
                    "",
                    vec![
                        param("session_id", "string", "terminal session id", true, None),
                        param("command", "string", "command to execute", true, None),
                        param("timeout_ms", "integer", "optional, command timeout in milliseconds", false, Some("1800000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_in_terminal_session_streaming",
                    "Execute a command in a terminal session and stream output.",
                    "",
                    vec![
                        param("session_id", "string", "terminal session id", true, None),
                        param("command", "string", "command to execute", true, None),
                        param("timeout_ms", "integer", "optional, command timeout in milliseconds", false, Some("1800000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_hidden_terminal_command",
                    "Execute a command in a hidden non-PTY terminal executor. Commands using the same executor_key reuse the same hidden login context and are not shown in the visible terminal UI.",
                    "",
                    vec![
                        param("command", "string", "command to execute", true, None),
                        param("type", "string", "Exact interpreter type, such as bash, zsh, powershell, or shell, as advertised by get_terminal_info. Omission requests the host default. Unsupported types are rejected.", false, None),
                        param("executor_key", "string", "optional, hidden executor key used to reuse the same background shell context", false, Some("default".to_string())),
                        param("timeout_ms", "integer", "optional, command timeout in milliseconds", false, Some("120000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "input_in_terminal_session",
                    "Write input to a terminal session. At least one of input or control is required. Typical usage is sending input first, then control=enter to submit.",
                    "",
                    vec![
                        param("session_id", "string", "terminal session id", true, None),
                        param("input", "string", "text to write to the terminal (can include newlines)", false, None),
                        param("control", "string", "control key or modifier (e.g. enter/tab/esc/up/down/left/right/home/end/pageup/pagedown, or ctrl with input=c for Ctrl+C)", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "close_terminal_session",
                    "Close a terminal session.",
                    "",
                    vec![
                        param("session_id", "string", "terminal session id", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_terminal_session_screen",
                    "Get only the current visible PTY screen content for a terminal session (single screen, no scrollback/history).",
                    "",
                    vec![
                        param("session_id", "string", "terminal session id", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_play",
                    "Play audio inside the app using the built-in music player.",
                    "",
                    vec![
                        param("source", "string", "audio source", true, None),
                        param("source_type", "string", "source type: path | url | uri", true, None),
                        param("title", "string", "optional display title", false, None),
                        param("artist", "string", "optional display artist", false, None),
                        param("loop", "boolean", "optional, repeat this track", false, None),
                        param("volume", "number", "optional, 0 to 1", false, None),
                        param("start_position_ms", "integer", "optional start position in milliseconds", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_pause",
                    "Pause the current app music playback.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "music_resume",
                    "Resume the current app music playback.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "music_stop",
                    "Stop the current app music playback.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "music_seek",
                    "Seek the current app music playback.",
                    "",
                    vec![
                        param("position_ms", "integer", "target position in milliseconds", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_set_volume",
                    "Set the current app music playback volume.",
                    "",
                    vec![
                        param("volume", "number", "volume from 0 to 1", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_status",
                    "Get the current app music playback status.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "request_bluetooth_permission",
                    "Request Bluetooth permission for the current platform.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "get_bluetooth_state",
                    "Get Bluetooth adapter support, enabled state, and state label.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "request_enable_bluetooth",
                    "Request enabling Bluetooth on the current platform.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "list_bluetooth_bonded_devices",
                    "List bonded Bluetooth devices.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "scan_bluetooth_devices",
                    "Scan nearby Bluetooth classic and BLE devices.",
                    "",
                    vec![
                        param("duration_ms", "integer", "optional scan duration in milliseconds", false, Some("10000".to_string())),
                        param("include_ble", "boolean", "optional, include BLE devices", false, Some("true".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_connect",
                    "Connect to a Bluetooth classic device.",
                    "",
                    vec![
                        param("address", "string", "Bluetooth device address", true, None),
                        param("uuid", "string", "optional service UUID", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_listen",
                    "Create a Bluetooth classic listener.",
                    "",
                    vec![
                        param("name", "string", "optional service name", false, None),
                        param("uuid", "string", "optional service UUID", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_accept",
                    "Accept one Bluetooth classic connection from a listener session.",
                    "",
                    vec![
                        param("listener_session_id", "string", "listener session id", true, None),
                        param("timeout_ms", "integer", "optional timeout in milliseconds", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_send",
                    "Send text or base64 bytes to a Bluetooth classic session.",
                    "",
                    vec![
                        param("session_id", "string", "Bluetooth session id", true, None),
                        param("text", "string", "text payload; provide exactly one of text or data_base64", false, None),
                        param("data_base64", "string", "base64 payload; provide exactly one of text or data_base64", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_read",
                    "Read data from a Bluetooth classic session.",
                    "",
                    vec![
                        param("session_id", "string", "Bluetooth session id", true, None),
                        param("max_bytes", "integer", "optional maximum bytes to read", false, Some("4096".to_string())),
                        param("timeout_ms", "integer", "optional timeout in milliseconds", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_send_and_read",
                    "Send text or base64 bytes to a Bluetooth classic session and read the response.",
                    "",
                    vec![
                        param("session_id", "string", "Bluetooth session id", true, None),
                        param("text", "string", "text payload; provide exactly one of text or data_base64", false, None),
                        param("data_base64", "string", "base64 payload; provide exactly one of text or data_base64", false, None),
                        param("max_bytes", "integer", "optional maximum bytes to read", false, Some("4096".to_string())),
                        param("timeout_ms", "integer", "optional timeout in milliseconds", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_close",
                    "Close a Bluetooth classic listener, classic session, or BLE session.",
                    "",
                    vec![
                        param("session_id", "string", "Bluetooth session id", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_connect",
                    "Connect to a BLE device.",
                    "",
                    vec![
                        param("address", "string", "BLE device address", true, None),
                        param("auto_connect", "boolean", "optional, request auto connect where supported", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_discover_services",
                    "Discover BLE services and characteristics for a BLE session.",
                    "",
                    vec![
                        param("session_id", "string", "BLE session id", true, None),
                        param("timeout_ms", "integer", "optional timeout in milliseconds", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_read_characteristic",
                    "Read a BLE characteristic.",
                    "",
                    vec![
                        param("session_id", "string", "BLE session id", true, None),
                        param("service_uuid", "string", "BLE service UUID", true, None),
                        param("characteristic_uuid", "string", "BLE characteristic UUID", true, None),
                        param("timeout_ms", "integer", "optional timeout in milliseconds", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_write_characteristic",
                    "Write text or base64 bytes to a BLE characteristic.",
                    "",
                    vec![
                        param("session_id", "string", "BLE session id", true, None),
                        param("service_uuid", "string", "BLE service UUID", true, None),
                        param("characteristic_uuid", "string", "BLE characteristic UUID", true, None),
                        param("text", "string", "text payload; provide exactly one of text or data_base64", false, None),
                        param("data_base64", "string", "base64 payload; provide exactly one of text or data_base64", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_write_and_read_characteristic",
                    "Write text or base64 bytes to one BLE characteristic and read another characteristic.",
                    "",
                    vec![
                        param("session_id", "string", "BLE session id", true, None),
                        param("write_service_uuid", "string", "write BLE service UUID", true, None),
                        param("write_characteristic_uuid", "string", "write BLE characteristic UUID", true, None),
                        param("read_service_uuid", "string", "read BLE service UUID", true, None),
                        param("read_characteristic_uuid", "string", "read BLE characteristic UUID", true, None),
                        param("text", "string", "text payload; provide exactly one of text or data_base64", false, None),
                        param("data_base64", "string", "base64 payload; provide exactly one of text or data_base64", false, None),
                        param("timeout_ms", "integer", "optional timeout in milliseconds", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_subscribe_characteristic",
                    "Subscribe or unsubscribe BLE characteristic notifications.",
                    "",
                    vec![
                        param("session_id", "string", "BLE session id", true, None),
                        param("service_uuid", "string", "BLE service UUID", true, None),
                        param("characteristic_uuid", "string", "BLE characteristic UUID", true, None),
                        param("enable", "boolean", "optional, true subscribes and false unsubscribes", false, Some("true".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_read_notifications",
                    "Read queued BLE characteristic notifications for a BLE session.",
                    "",
                    vec![
                        param("session_id", "string", "BLE session id", true, None),
                        param("limit", "integer", "optional maximum notification count", false, Some("50".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_click",
                    "Click an element on the current page by browser_snapshot ref, including refs inside same-origin iframes.",
                    "",
                    vec![
                        param("ref", "string", "target element ref from browser_snapshot output; provide ref or selector", false, None),
                        param("selector", "string", "optional CSS selector used when ref is not available", false, None),
                        param("element", "string", "optional, human-readable element description", false, None),
                        param("doubleClick", "boolean", "optional, perform a double click instead of a single click", false, Some("false".to_string())),
                        param("button", "string", "optional mouse button: left/right/middle", false, Some("left".to_string())),
                        param("modifiers", "array", "optional modifier keys array: Alt/Control/ControlOrMeta/Meta/Shift", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_close",
                    "Close the current browser tab. Closing the last tab also closes the browser overlay.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "browser_close_all",
                    "Close all browser tabs. This also closes the browser overlay.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "browser_console_messages",
                    "Read browser console messages for the current page.",
                    "",
                    vec![
                        param("level", "string", "optional console level: error/warning/info/debug", false, Some("info".to_string())),
                        param("filename", "string", "optional output file name for large results", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_drag",
                    "Perform drag and drop between two page elements.",
                    "",
                    vec![
                        param("startElement", "string", "human-readable source element description", true, None),
                        param("startRef", "string", "source element ref from browser_snapshot output", true, None),
                        param("endElement", "string", "human-readable target element description", true, None),
                        param("endRef", "string", "target element ref from browser_snapshot output", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_evaluate",
                    "Evaluate a JavaScript function on the page or on a target element.",
                    "",
                    vec![
                        param("function", "string", "() => { ... } or (element) => { ... }", true, None),
                        param("element", "string", "optional, human-readable element description", false, None),
                        param("ref", "string", "optional target element ref; required when element is provided", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_file_upload",
                    "Upload one or multiple files to the active file chooser. Omit paths to cancel the chooser.",
                    "",
                    vec![
                        param("paths", "array", "optional absolute file paths", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_fill_form",
                    "Fill multiple form fields on the current page.",
                    "",
                    vec![
                        param("fields", "array", "array of field objects with name/type/value plus ref or selector", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_dialog",
                    "Inspect, accept, or dismiss the current alert, confirm, or prompt. get returns dialog: null when no dialog is open.",
                    "",
                    vec![
                        param("action", "string", "get, accept, or dismiss", true, None),
                        param("promptText", "string", "optional prompt text when handling a prompt dialog", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_hover",
                    "Hover over an element on the current page.",
                    "",
                    vec![
                        param("element", "string", "optional, human-readable element description", false, None),
                        param("ref", "string", "target element ref from browser_snapshot output", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_navigate",
                    "Navigate the active browser tab to a URL. If no tab exists yet, the first tab is created automatically.",
                    "",
                    vec![
                        param("url", "string", "target URL", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_navigate_back",
                    "Go back in the current tab history.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "browser_network_requests",
                    "Read network requests recorded for the current page.",
                    "",
                    vec![
                        param("includeStatic", "boolean", "optional, include static asset requests", false, Some("false".to_string())),
                        param("filename", "string", "optional output file name for large results", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_press_key",
                    "Press a keyboard key in the current page.",
                    "",
                    vec![
                        param("key", "string", "key name, for example ArrowLeft or a", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_resize",
                    "Resize the browser viewport.",
                    "",
                    vec![
                        param("width", "number", "viewport width", true, None),
                        param("height", "number", "viewport height", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_run_code",
                    "Run a JavaScript snippet as an async function body in the current tab; use return to produce a result and await asynchronous work.",
                    "",
                    vec![
                        param("code", "string", "JavaScript snippet executed as an async function body; return produces the result and await is supported", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_select_option",
                    "Select option values in a dropdown element.",
                    "",
                    vec![
                        param("element", "string", "optional, human-readable element description", false, None),
                        param("ref", "string", "target select element ref from browser_snapshot output", true, None),
                        param("values", "array", "option values or visible texts to select", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_snapshot",
                    "Capture a structured accessibility-style snapshot of the current page, including same-origin iframe content.",
                    "",
                    vec![
                        param("filename", "string", "optional output snapshot file name", false, None),
                        param("selector", "string", "optional root element selector for a partial snapshot", false, None),
                        param("depth", "integer", "optional snapshot tree depth limit", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_take_screenshot",
                    "Take a screenshot of the current page or of a specific element.",
                    "",
                    vec![
                        param("type", "string", "optional image type: png or jpeg", false, Some("png".to_string())),
                        param("filename", "string", "optional output file name", false, None),
                        param("element", "string", "optional element description; when present ref is required", false, None),
                        param("ref", "string", "optional element ref; when present element is required", false, None),
                        param("fullPage", "boolean", "optional full-page capture; cannot be used with element screenshots", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_type",
                    "Type text into an editable element.",
                    "",
                    vec![
                        param("element", "string", "optional, human-readable element description", false, None),
                        param("ref", "string", "target element ref from browser_snapshot output", true, None),
                        param("text", "string", "text to type", true, None),
                        param("submit", "boolean", "optional, press Enter after typing", false, Some("false".to_string())),
                        param("slowly", "boolean", "optional, type character by character", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_wait_for",
                    "Wait for text to appear, disappear, or for a duration to pass.",
                    "",
                    vec![
                        param("time", "number", "optional wait duration in seconds", false, None),
                        param("text", "string", "optional text that must appear", false, None),
                        param("textGone", "string", "optional text that must disappear", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_tabs",
                    "List, create, select, or close browser tabs using 0-based indexes.",
                    "",
                    vec![
                        param("action", "string", "one of: list, create, select, close", true, None),
                        param("index", "integer", "optional tab index used by select or close", false, None),
                        param("url", "string", "optional URL to open in the created tab", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "device_info",
                    "Get device information.",
                    "",
                    Vec::new(),
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "Extended HTTP Tools",
            "",
            vec![
                tool(
                    "http_request",
                    "Send HTTP request.",
                    "",
                    vec![
                        param("url", "string", "url", true, None),
                        param("method", "string", "GET/POST/PUT/DELETE", true, None),
                        param("headers", "string", "headers", false, None),
                        param("body", "string", "body", false, None),
                        param("body_type", "string", "json/form/text/xml", false, None),
                        param("ignore_ssl", "boolean", "ignore https certificate verification, true/false", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "multipart_request",
                    "Upload files.",
                    "",
                    vec![
                        param("url", "string", "url", true, None),
                        param("method", "string", "POST/PUT", true, None),
                        param("headers", "string", "headers", false, None),
                        param("form_data", "string", "form_data", false, None),
                        param("files", "string", "JSON array string. Each item is an object: {\"field_name\": string, \"file_path\": string, \"content_type\"?: string, \"file_name\"?: string}", false, None),
                        param("ignore_ssl", "boolean", "ignore https certificate verification, true/false", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "manage_cookies",
                    "Manage cookies.",
                    "",
                    vec![
                        param("action", "string", "get/set/clear", true, None),
                        param("domain", "string", "domain", false, None),
                        param("cookies", "string", "cookies", false, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "Extended File Tools",
            "",
            vec![
                tool(
                    "file_exists",
                    "Check if a file or directory exists.",
                    "",
                    vec![
                        param("path", "string", "target path", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "zip_files",
                    "Compress files or directories.",
                    "",
                    vec![
                        param("source", "string", "path to compress", true, None),
                        param("destination", "string", "output zip file", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "unzip_files",
                    "Extract a zip file.",
                    "",
                    vec![
                        param("source", "string", "zip file path", true, None),
                        param("destination", "string", "extract path", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "open_file",
                    "Open a file using the system's default application.",
                    "",
                    vec![
                        param("path", "string", "file path", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "share_file",
                    "Share a file with other applications.",
                    "",
                    vec![
                        param("path", "string", "file path", true, None),
                        param("title", "string", "optional share title", false, Some("\"Share File\"".to_string()))
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "Chat Tools",
            "",
            vec![
                tool(
                    "start_chat_service",
                    "Start the floating chat service.",
                    "",
                    vec![
                        param("initial_mode", "string", "optional, initial floating mode: WINDOW, BALL, VOICE_BALL, FULLSCREEN, RESULT_DISPLAY, SCREEN_OCR", false, None),
                        param("auto_enter_voice_chat", "boolean", "optional, if true then enter voice mode automatically when opening FULLSCREEN", false, Some("false".to_string())),
                        param("wake_launched", "boolean", "optional, true if launched by wake word so UI can adjust behavior", false, Some("false".to_string())),
                        param("timeout_ms", "integer", "optional, auto close the floating window after this timeout (milliseconds). <=0 disables auto-exit.", false, None),
                        param("keep_if_exists", "boolean", "optional, if true and service already running, do not force floating window mode change", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "stop_chat_service",
                    "Stop the floating chat service.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "create_new_chat",
                    "Create a new chat.",
                    "",
                    vec![
                        param("group", "string", "optional group name for the new chat", false, None),
                        param("set_as_current_chat", "boolean", "optional, whether to switch to the new chat (default true)", false, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "list_chats",
                    "List chats (supports filtering and sorting).",
                    "",
                    vec![
                        param("query", "string", "optional, title keyword filter", false, None),
                        param("match", "string", "optional, contains | exact | regex (default contains)", false, None),
                        param("limit", "integer", "optional, max results (default 50)", false, None),
                        param("sort_by", "string", "optional, updatedAt | createdAt | messageCount (default updatedAt)", false, None),
                        param("sort_order", "string", "optional, asc | desc (default desc)", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "find_chat",
                    "Find a chat by title and return its info.",
                    "",
                    vec![
                        param("query", "string", "title keyword/regex", true, None),
                        param("match", "string", "optional, contains | exact | regex (default contains)", false, None),
                        param("index", "integer", "optional, pick Nth match (default 0)", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "agent_status",
                    "Check a chat's input processing status.",
                    "",
                    vec![
                        param("chat_id", "string", "target chat id", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "switch_chat",
                    "Switch to a chat.",
                    "",
                    vec![
                        param("chat_id", "string", "target chat id", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "update_chat_title",
                    "Update a chat title.",
                    "",
                    vec![
                        param("chat_id", "string", "target chat id", true, None),
                        param("title", "string", "new chat title", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "delete_chat",
                    "Delete a chat by id.",
                    "",
                    vec![
                        param("chat_id", "string", "target chat id", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "send_message_to_ai",
                    "Send a user message to AI.",
                    "",
                    vec![
                        param("message", "string", "message content", true, None),
                        param("chat_id", "string", "optional, target chat id", false, None),
                        param("runtime", "string", "optional, runtime slot for this send: main | floating (default floating)", false, None),
                        param("participant_id", "string", "optional, explicit execution participant from the chat configuration", false, None),
                        param("sender_name", "string", "optional, display name of the sender when AI sends as user", false, None),
                        param("persist_turn", "boolean", "optional, whether this user/AI turn should be persisted to chat history; default true", false, None),
                        param("notify_reply", "boolean", "optional, override whether this turn sends reply-completed notification", false, None),
                        param("hide_user_message", "boolean", "optional, hide user message content in UI and show a placeholder marker while keeping original content in history/context", false, None),
                        param("disable_warning", "boolean", "optional, suppress AI-generated warning markup for this turn; when true, warning-driven retry branches stop instead of continuing", false, None),
                        param("timeout_ms", "integer", "optional, maximum wait time in milliseconds for this send, including response-stream acquisition and AI reply; default 180000", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_chat_messages",
                    "Get messages from a specific chat (cross-chat history read).",
                    "",
                    vec![
                        param("chat_id", "string", "target chat id", true, None),
                        param("order", "string", "optional, asc/desc (default desc)", false, None),
                        param("limit", "integer", "optional, number of messages to return (default 20, max 200)", false, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "Internal File Tools",
            "",
            vec![
                tool(
                    "read_file_full",
                    "Read the full content of a file without enforcing size limit.",
                    "",
                    vec![
                        param("path", "string", "file path", true, None),
                        param("text_only", "boolean", "optional", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "read_file_binary",
                    "Read binary file and return base64 content.",
                    "",
                    vec![
                        param("path", "string", "file path", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "write_file_binary",
                    "Write base64 content to a binary file.",
                    "",
                    vec![
                        param("path", "string", "file path", true, None),
                        param("base64Content", "string", "base64 encoded content", true, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "Internal UI Tools",
            "",
            vec![
                tool(
                    "list_windows",
                    "Discover native system windows with windowId, title, application, bounds and focus state. Use this before selecting a window for UI automation.",
                    "", Vec::new(), "", "",
                ),
                tool(
                    "focus_window",
                    "Select a native window through its host; Windows/macOS/Linux X11 open a viewing preview without foreground activation. Trees, screenshots and input share source-local coordinates starting at (0,0). Omit window_id to close the preview, clear selection and return to the main screen. Reports native hosting errors or stale IDs.",
                    "", vec![param("window_id", "string", "native window ID from list_windows; omit to clear selection", false, None), param("close_windows", "boolean", "when clearing selection, also release all host-owned automation screens", false, None)], "", "",
                ),
                tool(
                    "get_page_info",
                    "Collect the complete native accessibility tree with selectors and key states. An explicit window_id selects that window for subsequent trees, screenshots and input using local coordinates. Omit the ID to keep the current selection; with no selection, inspect the primary active surface in screen coordinates. Use focus_window without an ID to clear selection.",
                    "",
                    vec![param("window_id", "string", "optional native window ID from list_windows", false, None)],
                    "",
                    "",
                ),
                tool(
                    "tap",
                    "Tap at screen coordinates.",
                    "",
                    vec![
                        param("x", "integer", "x coordinate", true, None),
                        param("y", "integer", "y coordinate", true, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "long_press",
                    "Long press at screen coordinates.",
                    "",
                    vec![
                        param("x", "integer", "x coordinate", true, None),
                        param("y", "integer", "y coordinate", true, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "scroll",
                    "Scroll the content and observe again. Omit both coordinates for the center.",
                    "",
                    vec![
                        param("direction", "string", "Viewport direction (up/down/left/right)", true, None),
                        param("x", "integer", "Optional pane x", false, None),
                        param("y", "integer", "Optional pane y", false, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "swipe",
                    "Swipe from start to end coordinates.",
                    "",
                    vec![
                        param("start_x", "integer", "start x", true, None),
                        param("start_y", "integer", "start y", true, None),
                        param("end_x", "integer", "end x", true, None),
                        param("end_y", "integer", "end y", true, None),
                        param("duration", "integer", "optional, duration in ms", false, Some("300".to_string())),
                    ],
                    "",
                    "",
                ),
                tool(
                    "click_element",
                    "Click a UI element by resource id / class name / content description / bounds.",
                    "",
                    vec![
                        param("resourceId", "string", "optional", false, None),
                        param("text", "string", "optional exact text selector", false, None),
                        param("className", "string", "optional", false, None),
                        param("contentDesc", "string", "optional", false, None),
                        param("bounds", "string", "optional, format: [left,top][right,bottom]", false, None),
                        param("partialMatch", "boolean", "optional, enable partial match for selectors", false, Some("false".to_string())),
                        param("index", "integer", "optional", false, Some("0".to_string())),
                    ],
                    "",
                    "",
                ),
                tool(
                    "set_input_text",
                    "Set input text in focused field.",
                    "",
                    vec![
                        param("text", "string", "text to input (can be empty to clear)", true, None),
                        param("resource_id", "string", "optional unique input resource ID", false, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "press_key",
                    "Press a named key supported by the owning platform provider.",
                    "",
                    vec![
                        param("key_code", "string", "named key supported by the provider, such as ENTER or HOME", true, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "capture_screenshot",
                    "Capture the selected window using the same local coordinates as its UI tree and input, or the main screen when window selection is cleared. Return a VFS file path.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
            ],
            "",
        ),
        category(
            "Software Settings Tools",
            "",
            vec![
                tool(
                    "read_environment_variable",
                    "Read an environment variable from its owning package installation.",
                    "",
                    vec![
                        param("package_name", "string", "installed package or subpackage name", true, None),
                        param("key", "string", "environment variable key", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "write_environment_variable",
                    "Write a package environment variable in its installation scope; empty value clears it.",
                    "",
                    vec![
                        param("package_name", "string", "installed package or subpackage name", true, None),
                        param("key", "string", "environment variable key", true, None),
                        param("value", "string", "optional, value to write; empty clears the key", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_cli_command",
                    "Execute an Operit CLI command by argument array and return stdout/stderr output.",
                    "",
                    vec![
                        param("args", "string", "JSON string array of CLI arguments, matching Tools.SoftwareSettings.exec(args)", true, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "Internal System Tools",
            "",
            vec![
                tool(
                    "close_all_virtual_displays",
                    "Close all virtual display overlays.",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "modify_system_setting",
                    "Modify a system setting.",
                    "",
                    vec![
                        param("setting", "string", "setting key (alias: key)", true, None),
                        param("value", "string", "setting value", true, None),
                        param("namespace", "string", "optional, system/secure/global", false, Some("system".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_system_setting",
                    "Get a system setting.",
                    "",
                    vec![
                        param("setting", "string", "setting key (alias: key)", true, None),
                        param("namespace", "string", "optional, system/secure/global", false, Some("system".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "install_app",
                    "Request app installation on the device selected by the package path.",
                    "",
                    vec![
                        param("path", "string", "installer file path: absolute VFS path, path relative to the current file directory, or node:/VFS/path to install on that device; package format must match the target host, for example Android APK, Windows MSI/MSIX/EXE, or Linux desktop installer file", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "uninstall_app",
                    "Request app uninstallation through the current host.",
                    "",
                    vec![
                        param("package_name", "string", "host app/package identifier, for example Android package name, Windows Appx/MSIX package name or MSI product code, or Linux Flatpak app id/local .desktop file", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "list_installed_apps",
                    "List installed apps.",
                    "",
                    vec![
                        param("include_system_apps", "boolean", "optional", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "start_app",
                    "Start an app through the current host.",
                    "",
                    vec![
                        param("package_name", "string", "host app/package identifier or executable name", true, None),
                        param("activity", "string", "optional, Android activity class name", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "stop_app",
                    "Stop an app background process through the current host.",
                    "",
                    vec![
                        param("package_name", "string", "host app/package identifier or process name", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_notifications",
                    "Get current host notifications when the host exposes a notification history/listener API.",
                    "",
                    vec![
                        param("limit", "integer", "optional", false, Some("10".to_string())),
                        param("include_ongoing", "boolean", "optional", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_app_usage_time",
                    "Get foreground or process usage time from the current host. On Android this uses Usage Access; desktop hosts report the data exposed by the platform host.",
                    "",
                    vec![
                        param("package_name", "string", "optional, exact app package name to query", false, None),
                        param("since_hours", "integer", "optional, look back this many hours", false, Some("24".to_string())),
                        param("limit", "integer", "optional, max apps to return when package_name is not provided", false, Some("10".to_string())),
                        param("include_system_apps", "boolean", "optional, include system apps when package_name is not provided", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "toast",
                    "Show a short toast/message on the current host.",
                    "",
                    vec![
                        param("message", "string", "toast text", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "send_notification",
                    "Send a notification using the AI reply completion notification channel.",
                    "",
                    vec![
                        param("title", "string", "optional", false, None),
                        param("message", "string", "notification body", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_device_location",
                    "Get current host device location.",
                    "",
                    vec![
                        param("timeout", "integer", "optional, seconds", false, Some("10".to_string())),
                        param("high_accuracy", "boolean", "optional", false, Some("false".to_string())),
                        param("include_address", "boolean", "optional", false, Some("true".to_string()))
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
    ]
}

fn internalToolCategoriesCnSource() -> Vec<SystemToolPromptCategory> {
    vec![
        category(
            "内部工具",
            "",
            vec![
                tool(
                    "sleep",
                    "等待指定时长后再继续执行。",
                    "",
                    vec![param("duration_ms", "integer", "毫秒，0 到 2147483647 之间的整数", false, Some("1000".to_string()))],
                    "",
                    "",
                ),
                tool(
                    "read_file_part",
                    "按行号范围读取文件内容。",
                    "",
                    vec![
                        param("path", "string", "VFS 文件路径", true, None),
                        param("start_line", "integer", "起始行号，从1开始", false, Some("1".to_string())),
                        param("end_line", "integer", "结束行号，从1开始，包括该行，可选", false, Some("start_line + 199".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "create_file",
                    "创建并写入新文件。（推荐统一使用 write_file 处理写入与创建）",
                    "",
                    vec![
                        param("path", "string", "VFS 文件路径", true, None),
                        param("new", "string", "新文件的完整内容", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_terminal_info",
                    "获取终端平台信息和支持的终端类型。",
                    "",
                    vec![],
                    "在 Android 上，chroot 是真正的 Linux chroot，不会嵌套 PRoot。完整权限 chroot 保留已授权的 root 身份、挂载安卓运行时目录以支持 shell 脚本，并把安卓宿主文件系统递归挂载到 /android-host/；安卓原生路径请使用 /android-host/<path>。使用 /system/bin/sh、getprop 或 cmd 的安卓 shell.sh 可在完整权限 chroot 中运行。只读或工作区读写权限下，仅挂载选定工作区、chroot 私有 home 以及 /proc、/dev、/sys，不会整批暴露 Android 系统目录或共享存储；需要安卓系统环境的脚本请使用 android-system 配置。Android 系统 shell 在宿主命名空间运行并使用已配置的 shell/root 授权；/system/bin/sh、cmd、su、unshare、原生 chroot 等宿主操作使用 shell。",
                    "",
                ),
                tool(
                    "apply_file",
                    "通过查找并替换/删除匹配的内容块来编辑文件。",
                    "",
                    vec![
                        param("path", "string", "文件路径", true, None),
                        param("type", "string", "操作类型：replace | delete | create", true, None),
                        param("old", "string", "用于匹配/替换/删除的原始内容（replace/delete必填）", false, None),
                        param("new", "string", "要插入的新内容（replace/create必填）", false, None)
                    ],
                    "\n  - **工作原理**:\n    - 工具会在文件当前内容中对 `old` 做最佳的模糊匹配（不依赖行号），然后执行指定操作。\n    - 你可以多次调用本工具，对同一个文件做多处独立修改。\n\n  - **参数**:\n    - `type`:\n      - `replace`: 用 `new` 替换匹配到的 `old`\n      - `delete`: 删除匹配到的 `old`\n      - `create`: 当文件不存在时创建文件（用 `new` 作为完整文件内容）\n    - `old`: `replace` / `delete` 必填\n    - `new`: `replace` / `create` 必填\n\n  - **关键规则**:\n    1. **如果需要重写整个已存在文件**：不要用 apply_file 直接覆盖。请先 `delete_file`，再使用 `apply_file` 且 `type=create`。\n    2. **如果需要修改已存在文件**：必须用 `type=replace`（或 `type=delete`）并提供 `old/new`（或 `old`）。不要删除整个文件再重写。\n",
                    "",
                ),
                tool(
                    "create_terminal_session",
                    "创建或获取终端会话。",
                    "",
                    vec![
                        param("session_name", "string", "终端会话名称", true, None),
                        param("type", "string", "明确指定解释器类型，如 bash、zsh、powershell 或 shell，以 get_terminal_info 公布的能力为准。省略表示请求 Host 默认终端；不支持的类型直接报错。", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_in_terminal_session",
                    "在终端会话中执行命令，并一次性返回完整输出。",
                    "",
                    vec![
                        param("session_id", "string", "终端会话 ID", true, None),
                        param("command", "string", "要执行的命令", true, None),
                        param("timeout_ms", "integer", "可选，超时时间（毫秒）", false, Some("1800000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_in_terminal_session_streaming",
                    "在终端会话中执行命令，并流式返回输出。",
                    "",
                    vec![
                        param("session_id", "string", "终端会话 ID", true, None),
                        param("command", "string", "要执行的命令", true, None),
                        param("timeout_ms", "integer", "可选，超时时间（毫秒）", false, Some("1800000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_hidden_terminal_command",
                    "在隐藏的非 PTY 终端执行器中执行命令。使用相同 executor_key 的命令会复用同一个后台登录上下文，且不会显示在可见终端 UI 中。",
                    "",
                    vec![
                        param("command", "string", "要执行的命令", true, None),
                        param("type", "string", "明确指定解释器类型，如 bash、zsh、powershell 或 shell，以 get_terminal_info 公布的能力为准。省略表示请求 Host 默认终端；不支持的类型直接报错。", false, None),
                        param("executor_key", "string", "可选，用于复用同一个后台 shell 上下文的隐藏执行器 key", false, Some("default".to_string())),
                        param("timeout_ms", "integer", "可选，超时时间（毫秒）", false, Some("120000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "input_in_terminal_session",
                    "向终端会话写入输入。input 与 control 至少传一个。通常先发送 input，再发送 control=enter 提交内容。",
                    "",
                    vec![
                        param("session_id", "string", "终端会话 ID", true, None),
                        param("input", "string", "要写入终端的文本（可包含换行）", false, None),
                        param("control", "string", "控制键或修饰键（如 enter/tab/esc/up/down/left/right/home/end/pageup/pagedown，或 control=ctrl 且 input=c 表示 Ctrl+C）", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "close_terminal_session",
                    "关闭终端会话。",
                    "",
                    vec![
                        param("session_id", "string", "终端会话 ID", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_terminal_session_screen",
                    "获取终端会话当前可见 PTY 屏幕内容（仅一屏，不包含历史滚动缓冲）。",
                    "",
                    vec![
                        param("session_id", "string", "终端会话 ID", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_play",
                    "使用应用内置音乐播放器播放音频。",
                    "",
                    vec![
                        param("source", "string", "音频来源", true, None),
                        param("source_type", "string", "来源类型：path | url | uri", true, None),
                        param("title", "string", "可选，显示标题", false, None),
                        param("artist", "string", "可选，显示艺术家", false, None),
                        param("loop", "boolean", "可选，循环当前曲目", false, None),
                        param("volume", "number", "可选，0 到 1", false, None),
                        param("start_position_ms", "integer", "可选，开始播放位置，单位毫秒", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_pause",
                    "暂停当前应用内音乐播放。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "music_resume",
                    "继续当前应用内音乐播放。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "music_stop",
                    "停止当前应用内音乐播放。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "music_seek",
                    "跳转当前应用内音乐播放位置。",
                    "",
                    vec![
                        param("position_ms", "integer", "目标位置，单位毫秒", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_set_volume",
                    "设置当前应用内音乐播放音量。",
                    "",
                    vec![
                        param("volume", "number", "音量，0 到 1", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "music_status",
                    "获取当前应用内音乐播放状态。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "request_bluetooth_permission",
                    "请求当前平台的蓝牙权限。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "get_bluetooth_state",
                    "获取蓝牙适配器支持情况、启用状态和状态标签。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "request_enable_bluetooth",
                    "请求在当前平台启用蓝牙。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "list_bluetooth_bonded_devices",
                    "列出已配对的蓝牙设备。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "scan_bluetooth_devices",
                    "扫描附近的蓝牙 Classic 和 BLE 设备。",
                    "",
                    vec![
                        param("duration_ms", "integer", "可选，扫描时长，单位毫秒", false, Some("10000".to_string())),
                        param("include_ble", "boolean", "可选，是否包含 BLE 设备", false, Some("true".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_connect",
                    "连接蓝牙 Classic 设备。",
                    "",
                    vec![
                        param("address", "string", "蓝牙设备地址", true, None),
                        param("uuid", "string", "可选，服务 UUID", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_listen",
                    "创建蓝牙 Classic 监听会话。",
                    "",
                    vec![
                        param("name", "string", "可选，服务名称", false, None),
                        param("uuid", "string", "可选，服务 UUID", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_accept",
                    "从监听会话接受一个蓝牙 Classic 连接。",
                    "",
                    vec![
                        param("listener_session_id", "string", "监听会话 ID", true, None),
                        param("timeout_ms", "integer", "可选，超时时间，单位毫秒", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_send",
                    "向蓝牙 Classic 会话发送文本或 base64 字节。",
                    "",
                    vec![
                        param("session_id", "string", "蓝牙会话 ID", true, None),
                        param("text", "string", "文本载荷；text 和 data_base64 必须二选一", false, None),
                        param("data_base64", "string", "base64 载荷；text 和 data_base64 必须二选一", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_read",
                    "从蓝牙 Classic 会话读取数据。",
                    "",
                    vec![
                        param("session_id", "string", "蓝牙会话 ID", true, None),
                        param("max_bytes", "integer", "可选，最大读取字节数", false, Some("4096".to_string())),
                        param("timeout_ms", "integer", "可选，超时时间，单位毫秒", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_send_and_read",
                    "向蓝牙 Classic 会话发送文本或 base64 字节并读取响应。",
                    "",
                    vec![
                        param("session_id", "string", "蓝牙会话 ID", true, None),
                        param("text", "string", "文本载荷；text 和 data_base64 必须二选一", false, None),
                        param("data_base64", "string", "base64 载荷；text 和 data_base64 必须二选一", false, None),
                        param("max_bytes", "integer", "可选，最大读取字节数", false, Some("4096".to_string())),
                        param("timeout_ms", "integer", "可选，超时时间，单位毫秒", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_close",
                    "关闭蓝牙 Classic 监听、Classic 会话或 BLE 会话。",
                    "",
                    vec![
                        param("session_id", "string", "蓝牙会话 ID", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_connect",
                    "连接 BLE 设备。",
                    "",
                    vec![
                        param("address", "string", "BLE 设备地址", true, None),
                        param("auto_connect", "boolean", "可选，在支持的平台请求自动连接", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_discover_services",
                    "发现 BLE 会话的服务和特征。",
                    "",
                    vec![
                        param("session_id", "string", "BLE 会话 ID", true, None),
                        param("timeout_ms", "integer", "可选，超时时间，单位毫秒", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_read_characteristic",
                    "读取 BLE 特征。",
                    "",
                    vec![
                        param("session_id", "string", "BLE 会话 ID", true, None),
                        param("service_uuid", "string", "BLE 服务 UUID", true, None),
                        param("characteristic_uuid", "string", "BLE 特征 UUID", true, None),
                        param("timeout_ms", "integer", "可选，超时时间，单位毫秒", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_write_characteristic",
                    "向 BLE 特征写入文本或 base64 字节。",
                    "",
                    vec![
                        param("session_id", "string", "BLE 会话 ID", true, None),
                        param("service_uuid", "string", "BLE 服务 UUID", true, None),
                        param("characteristic_uuid", "string", "BLE 特征 UUID", true, None),
                        param("text", "string", "文本载荷；text 和 data_base64 必须二选一", false, None),
                        param("data_base64", "string", "base64 载荷；text 和 data_base64 必须二选一", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_write_and_read_characteristic",
                    "向一个 BLE 特征写入文本或 base64 字节，并读取另一个 BLE 特征。",
                    "",
                    vec![
                        param("session_id", "string", "BLE 会话 ID", true, None),
                        param("write_service_uuid", "string", "写入 BLE 服务 UUID", true, None),
                        param("write_characteristic_uuid", "string", "写入 BLE 特征 UUID", true, None),
                        param("read_service_uuid", "string", "读取 BLE 服务 UUID", true, None),
                        param("read_characteristic_uuid", "string", "读取 BLE 特征 UUID", true, None),
                        param("text", "string", "文本载荷；text 和 data_base64 必须二选一", false, None),
                        param("data_base64", "string", "base64 载荷；text 和 data_base64 必须二选一", false, None),
                        param("timeout_ms", "integer", "可选，超时时间，单位毫秒", false, Some("30000".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_subscribe_characteristic",
                    "订阅或取消订阅 BLE 特征通知。",
                    "",
                    vec![
                        param("session_id", "string", "BLE 会话 ID", true, None),
                        param("service_uuid", "string", "BLE 服务 UUID", true, None),
                        param("characteristic_uuid", "string", "BLE 特征 UUID", true, None),
                        param("enable", "boolean", "可选，true 表示订阅，false 表示取消订阅", false, Some("true".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "bluetooth_ble_read_notifications",
                    "读取 BLE 会话已缓存的特征通知。",
                    "",
                    vec![
                        param("session_id", "string", "BLE 会话 ID", true, None),
                        param("limit", "integer", "可选，最大通知条数", false, Some("50".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_click",
                    "按 browser_snapshot 的 ref 点击当前页面元素，包括同源 iframe 内的 ref。",
                    "",
                    vec![
                        param("ref", "string", "来自 browser_snapshot 输出的目标元素 ref；ref 和 selector 至少提供一个", false, None),
                        param("selector", "string", "可选，ref 不可用时使用的 CSS 选择器", false, None),
                        param("element", "string", "可选，人类可读元素描述", false, None),
                        param("doubleClick", "boolean", "可选，是否双击", false, Some("false".to_string())),
                        param("button", "string", "可选鼠标按键：left/right/middle", false, Some("left".to_string())),
                        param("modifiers", "array", "可选修饰键数组：Alt/Control/ControlOrMeta/Meta/Shift", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_close",
                    "关闭当前浏览器 tab。关闭最后一个 tab 时也会关闭浏览器浮窗。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "browser_close_all",
                    "关闭全部浏览器 tab，并关闭浏览器浮窗。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "browser_console_messages",
                    "读取当前页面的浏览器控制台消息。",
                    "",
                    vec![
                        param("level", "string", "可选，控制台级别：error/warning/info/debug", false, Some("info".to_string())),
                        param("filename", "string", "可选，大结果输出文件名", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_drag",
                    "在两个页面元素之间执行拖拽。",
                    "",
                    vec![
                        param("startElement", "string", "源元素的人类可读描述", true, None),
                        param("startRef", "string", "源元素 ref", true, None),
                        param("endElement", "string", "目标元素的人类可读描述", true, None),
                        param("endRef", "string", "目标元素 ref", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_evaluate",
                    "在页面上或目标元素上执行 JavaScript 函数。",
                    "",
                    vec![
                        param("function", "string", "() => { ... } 或 (element) => { ... }", true, None),
                        param("element", "string", "可选，人类可读元素描述", false, None),
                        param("ref", "string", "可选，目标元素 ref；提供 element 时必须同时提供", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_file_upload",
                    "向当前 file chooser 上传一个或多个文件。不传 paths 时取消选择器。",
                    "",
                    vec![
                        param("paths", "array", "可选，绝对文件路径数组", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_fill_form",
                    "批量填写当前页面的多个表单字段。",
                    "",
                    vec![
                        param("fields", "array", "字段对象数组，每项包含 name/type/value 以及 ref 或 selector", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_dialog",
                    "查看、接受或取消当前 alert、confirm 或 prompt。get 在没有弹窗时返回 dialog: null。",
                    "",
                    vec![
                        param("action", "string", "get 查看；accept 确认；dismiss 取消", true, None),
                        param("promptText", "string", "可选，处理 prompt 时输入的文本", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_hover",
                    "悬停到当前页面的目标元素上。",
                    "",
                    vec![
                        param("element", "string", "可选，人类可读元素描述", false, None),
                        param("ref", "string", "目标元素 ref", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_navigate",
                    "让当前活动 tab 跳转到指定 URL。若当前没有 tab，会自动创建首个 tab。",
                    "",
                    vec![
                        param("url", "string", "目标 URL", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_navigate_back",
                    "在当前 tab 历史中后退。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "browser_network_requests",
                    "读取当前页面记录到的网络请求。",
                    "",
                    vec![
                        param("includeStatic", "boolean", "可选，是否包含静态资源请求", false, Some("false".to_string())),
                        param("filename", "string", "可选，大结果输出文件名", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_press_key",
                    "在当前页面按下一个键盘按键。",
                    "",
                    vec![
                        param("key", "string", "按键名，例如 ArrowLeft 或 a", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_resize",
                    "调整浏览器视口大小。",
                    "",
                    vec![
                        param("width", "number", "视口宽度", true, None),
                        param("height", "number", "视口高度", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_run_code",
                    "在当前 tab 中以异步函数体形式运行 JavaScript 片段，用 return 返回结果，支持 await。",
                    "",
                    vec![
                        param("code", "string", "以异步函数体形式执行的 JavaScript 片段，用 return 返回结果，支持 await", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_select_option",
                    "在下拉元素中选择一个或多个选项值。",
                    "",
                    vec![
                        param("element", "string", "可选，人类可读元素描述", false, None),
                        param("ref", "string", "来自 browser_snapshot 输出的目标下拉元素 ref", true, None),
                        param("values", "array", "要选择的值或可见文本数组", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_snapshot",
                    "抓取当前页面的结构化无障碍风格快照，包括同源 iframe 内容。",
                    "",
                    vec![
                        param("filename", "string", "可选，输出快照文件名", false, None),
                        param("selector", "string", "可选，局部快照的根元素选择器", false, None),
                        param("depth", "integer", "可选，快照树深度限制", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_take_screenshot",
                    "截取当前页面或特定元素的截图。",
                    "",
                    vec![
                        param("type", "string", "可选，图片类型：png 或 jpeg", false, Some("png".to_string())),
                        param("filename", "string", "可选，输出文件名", false, None),
                        param("element", "string", "可选，元素描述；提供时必须同时提供 ref", false, None),
                        param("ref", "string", "可选，元素 ref；提供时必须同时提供 element", false, None),
                        param("fullPage", "boolean", "可选，是否整页截图；元素截图时不可使用", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_type",
                    "向可编辑元素输入文本。",
                    "",
                    vec![
                        param("element", "string", "可选，人类可读元素描述", false, None),
                        param("ref", "string", "来自 browser_snapshot 输出的目标元素 ref", true, None),
                        param("text", "string", "要输入的文本", true, None),
                        param("submit", "boolean", "可选，输入后是否按 Enter 提交", false, Some("false".to_string())),
                        param("slowly", "boolean", "可选，是否逐字符输入", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_wait_for",
                    "等待文本出现、消失，或等待指定时长。",
                    "",
                    vec![
                        param("time", "number", "可选，等待秒数", false, None),
                        param("text", "string", "可选，等待出现的文本", false, None),
                        param("textGone", "string", "可选，等待消失的文本", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "browser_tabs",
                    "使用 0-based 索引列出、创建、切换或关闭浏览器 tab。",
                    "",
                    vec![
                        param("action", "string", "list/create/select/close 之一", true, None),
                        param("index", "integer", "可选，select 或 close 使用的 tab 索引", false, None),
                        param("url", "string", "可选，create 时新 tab 打开的 URL", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "device_info",
                    "获取设备信息。",
                    "",
                    Vec::new(),
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "拓展 HTTP 工具",
            "",
            vec![
                tool(
                    "http_request",
                    "发送HTTP请求。",
                    "",
                    vec![
                        param("url", "string", "url", true, None),
                        param("method", "string", "GET/POST/PUT/DELETE", true, None),
                        param("headers", "string", "headers", false, None),
                        param("body", "string", "body", false, None),
                        param("body_type", "string", "json/form/text/xml", false, None),
                        param("ignore_ssl", "boolean", "是否忽略HTTPS证书校验，true/false", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "multipart_request",
                    "上传文件。",
                    "",
                    vec![
                        param("url", "string", "url", true, None),
                        param("method", "string", "POST/PUT", true, None),
                        param("headers", "string", "headers", false, None),
                        param("form_data", "string", "form_data", false, None),
                        param("files", "string", "JSON数组字符串。每个元素是对象: {\"field_name\": 字符串, \"file_path\": 字符串, 可选 \"content_type\": 字符串, 可选 \"file_name\": 字符串}", false, None),
                        param("ignore_ssl", "boolean", "是否忽略HTTPS证书校验，true/false", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "manage_cookies",
                    "管理cookies。",
                    "",
                    vec![
                        param("action", "string", "get/set/clear", true, None),
                        param("domain", "string", "domain", false, None),
                        param("cookies", "string", "cookies", false, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "拓展文件工具",
            "",
            vec![
                tool(
                    "file_exists",
                    "检查文件或目录是否存在。",
                    "",
                    vec![
                        param("path", "string", "目标路径", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "zip_files",
                    "压缩文件或目录。",
                    "",
                    vec![
                        param("source", "string", "要压缩的路径", true, None),
                        param("destination", "string", "输出zip文件", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "unzip_files",
                    "解压zip文件。",
                    "",
                    vec![
                        param("source", "string", "zip文件路径", true, None),
                        param("destination", "string", "解压路径", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "open_file",
                    "使用系统默认应用程序打开文件。",
                    "",
                    vec![
                        param("path", "string", "文件路径", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "share_file",
                    "与其他应用程序共享文件。",
                    "",
                    vec![
                        param("path", "string", "文件路径", true, None),
                        param("title", "string", "可选的共享标题", false, Some("\"Share File\"".to_string()))
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "对话工具",
            "",
            vec![
                tool(
                    "start_chat_service",
                    "启动对话服务（悬浮窗）。",
                    "",
                    vec![
                        param("initial_mode", "string", "可选，初始悬浮模式：WINDOW, BALL, VOICE_BALL, FULLSCREEN, RESULT_DISPLAY, SCREEN_OCR", false, None),
                        param("auto_enter_voice_chat", "boolean", "可选，为 true 时在打开 FULLSCREEN 时自动进入语音模式", false, Some("false".to_string())),
                        param("wake_launched", "boolean", "可选，若由唤醒词启动则为 true，以便 UI 调整行为", false, Some("false".to_string())),
                        param("timeout_ms", "integer", "可选，超时后自动关闭悬浮窗（毫秒），<=0 禁用自动关闭", false, None),
                        param("keep_if_exists", "boolean", "可选，若服务已在运行则不强制切换悬浮窗模式", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "stop_chat_service",
                    "停止对话服务（悬浮窗）。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "create_new_chat",
                    "创建新的对话。",
                    "",
                    vec![
                        param("group", "string", "新对话分组名（可选）", false, None),
                        param("set_as_current_chat", "boolean", "可选，是否切换到新对话（默认 true）", false, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "list_chats",
                    "列出所有对话（支持筛选与排序）。",
                    "",
                    vec![
                        param("query", "string", "可选，标题关键字筛选", false, None),
                        param("match", "string", "可选，contains | exact | regex（默认 contains）", false, None),
                        param("limit", "integer", "可选，最多返回条数（默认 50）", false, None),
                        param("sort_by", "string", "可选，updatedAt | createdAt | messageCount（默认 updatedAt）", false, None),
                        param("sort_order", "string", "可选，asc | desc（默认 desc）", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "find_chat",
                    "按标题查找对话并返回其信息。",
                    "",
                    vec![
                        param("query", "string", "标题关键字/正则", true, None),
                        param("match", "string", "可选，contains | exact | regex（默认 contains）", false, None),
                        param("index", "integer", "可选，选择第 N 个匹配（默认 0）", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "agent_status",
                    "查询对话的输入处理状态。",
                    "",
                    vec![
                        param("chat_id", "string", "目标对话 ID", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "switch_chat",
                    "切换到指定对话。",
                    "",
                    vec![
                        param("chat_id", "string", "目标对话 ID", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "update_chat_title",
                    "更新对话标题。",
                    "",
                    vec![
                        param("chat_id", "string", "目标对话 ID", true, None),
                        param("title", "string", "新的对话标题", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "delete_chat",
                    "按 ID 删除对话。",
                    "",
                    vec![
                        param("chat_id", "string", "目标对话 ID", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "send_message_to_ai",
                    "向 AI 发送消息。",
                    "",
                    vec![
                        param("message", "string", "消息内容", true, None),
                        param("chat_id", "string", "可选，目标对话 ID", false, None),
                        param("runtime", "string", "可选，本次发送使用的 runtime：main | floating（默认 floating）", false, None),
                        param("participant_id", "string", "可选，聊天配置中的明确执行参与者 ID", false, None),
                        param("sender_name", "string", "可选，当以用户身份发送时的显示名称", false, None),
                        param("persist_turn", "boolean", "可选，本轮用户消息与 AI 回复是否持久化到聊天历史，默认 true", false, None),
                        param("notify_reply", "boolean", "可选，覆盖本轮是否发送回复完成通知", false, None),
                        param("hide_user_message", "boolean", "可选，仅在 UI 中隐藏用户消息正文并显示占位标记，同时保留原文进入历史与上下文", false, None),
                        param("disable_warning", "boolean", "可选，关闭本轮 AI 生成的 warning 标记；为 true 时，依赖 warning 继续重试的分支会直接停止", false, None),
                        param("timeout_ms", "integer", "可选，本次发送的最长等待时间（毫秒），覆盖响应流获取与 AI 回复等待；默认 180000", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_chat_messages",
                    "读取指定对话的消息内容（跨话题读取）。",
                    "",
                    vec![
                        param("chat_id", "string", "目标对话 ID", true, None),
                        param("order", "string", "可选，asc/desc（默认 desc）", false, None),
                        param("limit", "integer", "可选，返回消息条数（默认20，最大200）", false, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "内部文件工具",
            "",
            vec![
                tool(
                    "read_file_full",
                    "读取完整文件内容（不限制大小）。",
                    "",
                    vec![
                        param("path", "string", "文件路径", true, None),
                        param("text_only", "boolean", "可选", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "read_file_binary",
                    "读取二进制文件并返回 Base64 内容。",
                    "",
                    vec![
                        param("path", "string", "文件路径", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "write_file_binary",
                    "将 Base64 内容写入二进制文件。",
                    "",
                    vec![
                        param("path", "string", "文件路径", true, None),
                        param("base64Content", "string", "Base64 编码内容", true, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "内部 UI 工具",
            "",
            vec![
                tool(
                    "list_windows",
                    "发现系统原生窗口，返回 windowId、标题、应用、边界和焦点状态。进行 UI 自动化前先列出窗口。",
                    "", Vec::new(), "", "",
                ),
                tool(
                    "focus_window",
                    "传入原生 windowId 选择窗口；Windows/macOS/Linux X11 由宿主打开预览小窗，不抢占用户前台。UI 树、截图、输入统一使用原窗口左上角 (0,0) 坐标。省略 window_id 关闭预览、取消选择并回到主屏幕。原生宿主失败或窗口失效时返回错误。",
                    "", vec![param("window_id", "string", "系统窗口 ID；省略可取消选择", false, None), param("close_windows", "boolean", "取消选择时一并关闭宿主自动化小窗并释放屏幕", false, None)], "", "",
                ),
                tool(
                    "get_page_info",
                    "读取完整原生无障碍树，返回保留定位信息和关键状态的精简摘要。传入 window_id 会选择该窗口，后续 UI 树、截图、输入共用窗口坐标；省略则保持已有选择，未选择时读取主屏活动界面并使用屏幕坐标。focus_window 不传 ID 可取消选择。",
                    "",
                    vec![param("window_id", "string", "可选，list_windows 返回的系统窗口 ID", false, None)],
                    "",
                    "",
                ),
                tool(
                    "tap",
                    "点击屏幕坐标。",
                    "",
                    vec![
                        param("x", "integer", "x 坐标", true, None),
                        param("y", "integer", "y 坐标", true, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "long_press",
                    "长按屏幕坐标。",
                    "",
                    vec![
                        param("x", "integer", "x 坐标", true, None),
                        param("y", "integer", "y 坐标", true, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "scroll",
                    "滚动后重新观察。省略坐标时滚动窗口中心。",
                    "",
                    vec![
                        param("direction", "string", "滚动方向 (up/down/left/right)", true, None),
                        param("x", "integer", "可选，区域 x 坐标", false, None),
                        param("y", "integer", "可选，区域 y 坐标", false, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "swipe",
                    "执行滑动手势。",
                    "",
                    vec![
                        param("start_x", "integer", "起始 x", true, None),
                        param("start_y", "integer", "起始 y", true, None),
                        param("end_x", "integer", "结束 x", true, None),
                        param("end_y", "integer", "结束 y", true, None),
                        param("duration", "integer", "可选，持续时间（毫秒）", false, Some("300".to_string())),
                    ],
                    "",
                    "",
                ),
                tool(
                    "click_element",
                    "点击 UI 元素（resourceId / className / contentDesc / bounds）。",
                    "",
                    vec![
                        param("resourceId", "string", "可选", false, None),
                        param("text", "string", "可选，文本选择条件", false, None),
                        param("className", "string", "可选", false, None),
                        param("contentDesc", "string", "可选", false, None),
                        param("bounds", "string", "可选，格式：[left,top][right,bottom]", false, None),
                        param("partialMatch", "boolean", "可选，是否启用部分匹配", false, Some("false".to_string())),
                        param("index", "integer", "可选", false, Some("0".to_string())),
                    ],
                    "",
                    "",
                ),
                tool(
                    "set_input_text",
                    "设置输入框文本（可传空字符串以清空）。",
                    "",
                    vec![
                        param("text", "string", "要输入的文本", true, None),
                        param("resource_id", "string", "可选，唯一输入框资源标识", false, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "press_key",
                    "按下当前平台提供者支持的命名按键。",
                    "",
                    vec![
                        param("key_code", "string", "平台支持的命名按键，例如 ENTER 或 HOME", true, None),
                    ],
                    "",
                    "",
                ),
                tool(
                    "capture_screenshot",
                    "截取当前选中的窗口，与 UI 树和输入共用窗口坐标；取消窗口选择后截取主屏幕。返回 VFS 文件路径。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
            ],
            "",
        ),
        category(
            "软件设置工具",
            "",
            vec![
                tool(
                    "read_environment_variable",
                    "按包归属读取环境变量当前值。",
                    "",
                    vec![
                        param("package_name", "string", "已安装的包或子包名称", true, None),
                        param("key", "string", "环境变量名", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "write_environment_variable",
                    "按包安装归属写入环境变量；value 为空时清除该变量。",
                    "",
                    vec![
                        param("package_name", "string", "已安装的包或子包名称", true, None),
                        param("key", "string", "环境变量名", true, None),
                        param("value", "string", "可选，写入值；空值清除该变量", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "execute_cli_command",
                    "按参数数组执行 Operit CLI 命令，并返回 stdout/stderr 输出。",
                    "",
                    vec![
                        param("args", "string", "CLI 参数 JSON 字符串数组，对应 Tools.SoftwareSettings.exec(args)", true, None)
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
        category(
            "内部系统工具",
            "",
            vec![
                tool(
                    "close_all_virtual_displays",
                    "关闭所有虚拟屏幕。",
                    "",
                    Vec::new(),
                    "",
                    "",
                ),
                tool(
                    "modify_system_setting",
                    "修改系统设置。",
                    "",
                    vec![
                        param("setting", "string", "设置项 key（别名：key）", true, None),
                        param("value", "string", "设置值", true, None),
                        param("namespace", "string", "可选，system/secure/global", false, Some("system".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_system_setting",
                    "获取系统设置。",
                    "",
                    vec![
                        param("setting", "string", "设置项 key（别名：key）", true, None),
                        param("namespace", "string", "可选，system/secure/global", false, Some("system".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "install_app",
                    "在安装文件路径指定的设备上请求安装应用（需要用户确认）。",
                    "",
                    vec![
                        param("path", "string", "安装文件路径：绝对 VFS 路径、相对于当前文件目录的路径，或 节点:/VFS/路径（在该设备安装）；安装包格式须匹配目标 host，例如 Android APK、Windows MSI/MSIX/EXE 或 Linux 桌面安装文件", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "uninstall_app",
                    "通过当前 host 请求卸载应用（需要用户确认）。",
                    "",
                    vec![
                        param("package_name", "string", "host 应用/包标识，例如 Android 包名、Windows Appx/MSIX 包名或 MSI 产品码、Linux Flatpak 应用 ID 或本地 .desktop 文件", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "list_installed_apps",
                    "列出已安装应用。",
                    "",
                    vec![
                        param("include_system_apps", "boolean", "可选", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "start_app",
                    "通过当前 host 启动应用。",
                    "",
                    vec![
                        param("package_name", "string", "host 应用/包标识或可执行文件名", true, None),
                        param("activity", "string", "可选，Android Activity 类名", false, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "stop_app",
                    "通过当前 host 停止应用后台进程。",
                    "",
                    vec![
                        param("package_name", "string", "host 应用/包标识或进程名", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_notifications",
                    "在当前 host 暴露通知历史/监听接口时获取通知。",
                    "",
                    vec![
                        param("limit", "integer", "可选", false, Some("10".to_string())),
                        param("include_ongoing", "boolean", "可选", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_app_usage_time",
                    "读取当前 host 的前台或进程使用时长。Android 使用 Usage Access；桌面 host 返回平台 host 能提供的数据。",
                    "",
                    vec![
                        param("package_name", "string", "可选，精确应用包名", false, None),
                        param("since_hours", "integer", "可选，向前统计多少小时", false, Some("24".to_string())),
                        param("limit", "integer", "可选，不传 package_name 时最多返回多少个应用", false, Some("10".to_string())),
                        param("include_system_apps", "boolean", "可选，不传 package_name 时是否包含系统应用", false, Some("false".to_string()))
                    ],
                    "",
                    "",
                ),
                tool(
                    "toast",
                    "在当前 host 显示短提示。",
                    "",
                    vec![
                        param("message", "string", "Toast 文本", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "send_notification",
                    "使用 AI 回复完成的通知通道发送通知。",
                    "",
                    vec![
                        param("title", "string", "可选", false, None),
                        param("message", "string", "通知内容", true, None)
                    ],
                    "",
                    "",
                ),
                tool(
                    "get_device_location",
                    "获取当前 host 的设备位置信息。",
                    "",
                    vec![
                        param("timeout", "integer", "可选，超时（秒）", false, Some("10".to_string())),
                        param("high_accuracy", "boolean", "可选", false, Some("false".to_string())),
                        param("include_address", "boolean", "可选", false, Some("true".to_string()))
                    ],
                    "",
                    "",
                )
            ],
            "",
        ),
    ]
}

fn category(
    category_name: &str,
    category_header: &str,
    tools: Vec<ToolPrompt>,
    category_footer: &str,
) -> SystemToolPromptCategory {
    SystemToolPromptCategory {
        category_name: category_name.to_string(),
        category_header: category_header.to_string(),
        tools,
        category_footer: category_footer.to_string(),
    }
}

fn tool(
    name: &str,
    description: &str,
    parameters: &str,
    parameters_structured: Vec<ToolParameterSchema>,
    details: &str,
    notes: &str,
) -> ToolPrompt {
    ToolPrompt {
        name: name.to_string(),
        description: description.to_string(),
        parameters: parameters.to_string(),
        parameters_structured,
        details: details.to_string(),
        notes: notes.to_string(),
    }
}

fn param(
    name: &str,
    value_type: &str,
    description: &str,
    required: bool,
    default: Option<String>,
) -> ToolParameterSchema {
    ToolParameterSchema {
        name: name.to_string(),
        value_type: value_type.to_string(),
        description: description.to_string(),
        required,
        default,
    }
}
