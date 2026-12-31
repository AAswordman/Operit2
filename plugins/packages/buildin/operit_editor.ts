/* METADATA
{
    "supported_platforms": ["android", "ios", "ohos", "windows", "macos", "linux", "web"],
    "api_version": "2.0.0",
    "name": "operit_editor",
    "display_name": {
        "zh": "Operit 平台编辑器",
        "en": "Operit Platform Editor"
    },
    "description": {
        "zh": "通过真实的 core command 执行入口管理 Operit2 的包、Skill、MCP、模型、偏好设置、聊天与工作区，返回实际执行结果。",
        "en": "Manage Operit2 packages, skills, MCP, models, preferences, chats, and workspaces through the real core command executor."
    },
    "enabledByDefault": true,
    "category": "System",
    "tools": [
        {
            "name": "operit_editor",
            "display": {"label": {"zh": "管理 Operit 配置", "en": "Manage Operit settings"}, "icon": "edit"},
            "description": {
                "zh": "项目命令优先用 super_admin:terminal，避免 terminal input/screen 轮询。执行一条 Operit2 平台编辑命令，例如 package list、skill show PackageBuilder 或 prefs show。先读取真实状态，变更用户配置或删除资源前取得用户确认，修改后重新读取状态核验。仅执行 Core 命令，不执行 shell 或脚本。",
                "en": "Prefer super_admin:terminal for project commands. Run one Operit2 Core command such as package list, skill show PackageBuilder or prefs show. Read state first, obtain user confirmation before changes or deletion, then verify the result. Shell commands and scripts are unsupported."
            },
            "parameters": [
                {
                    "name": "args",
                    "description": {
                        "zh": "命令字符串，省略 operit2。传空字符串查看帮助。用空格分隔参数，含空格的参数可用单引号或双引号包裹。JSON 参数用单引号包裹，例如 package exec 包名:工具名 '{\"name\":\"张 三\"}'。",
                        "en": "Command string without the operit2 executable. Use an empty string for help. Separate arguments with spaces and use single or double quotes around values containing spaces. Single-quote JSON payloads, e.g. package exec sample:hello '{\"name\":\"Jane Doe\"}'."
                    },
                    "type": "string",
                    "required": true
                }
            ]
        }
    ]
}*/

/// <reference path="../../types/v200/index.d.ts" />

type OperitEditorParams = {
    args: string;
};

/** Splits a Core command into arguments without invoking a shell or expanding values. */
function commandArgs(line: string): string[] {
    const args: string[] = [];
    let word: string | undefined;
    let quote = "";
    for (let i = 0; i < line.length; i++) {
        const ch = line[i];
        if (!quote && /\s/.test(ch)) {
            if (word !== undefined) args.push(word);
            word = undefined;
            continue;
        }
        // Opening a quote starts an argument even when its value is empty.
        word ??= "";
        if (ch === quote) {
            quote = "";
        } else if (!quote && (ch === "'" || ch === '"')) {
            quote = ch;
        } else if (ch === "\\" && quote !== "'" && /["'\\\s]/.test(line[i + 1])) {
            word += line[++i];
        } else {
            word += ch;
        }
    }
    if (quote) throw new Error("operit_editor: args 中的引号未闭合。");
    if (word !== undefined) args.push(word);
    return args;
}

/** Executes one command through the host SDK and preserves its result or failure. */
async function operit_editor(params: OperitEditorParams) {
    if (typeof params?.args !== "string" || "query" in params || params.args.trimStart().startsWith("[")) {
        throw new Error('operit_editor: 请传入命令字符串，例如 {"args":"package list"}。传入空字符串获取帮助。');
    }
    const args = commandArgs(params.args);
    // Bound interactive snapshots for the model while leaving direct CLI clients intact.
    if (args.length === 3 && args[0] === "terminal" && args[1] === "screen") {
        return await Tools.SoftwareSettings.exec([...args, "4000"]);
    }
    return await Tools.SoftwareSettings.exec(args);
}

exports.operit_editor = operit_editor;
exports.main = operit_editor;
