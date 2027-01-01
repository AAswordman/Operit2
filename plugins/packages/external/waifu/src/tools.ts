/* METADATA
{
    "api_version": "2.0.1",
  "name": "waifu",
  "display_name": {
    "zh": "Waifu 模式",
    "en": "Waifu Mode"
  },
  "description": {
    "zh": "管理 Waifu 模式和外部分句配置，在 AI 自主分段模式中发布消息。",
    "en": "Manage Waifu profiles and publish bubbles in the current AI reply."
  },
  "category": "Chat",
  "tools": [
    {
      "name": "waifu_settings_get",
      "description": {
        "zh": "读取 Waifu 命名配置。",
        "en": "Read a named waifu profile."
      },
      "parameters": [
        {
          "name": "profile",
          "type": "string",
          "required": false,
          "description": {
            "zh": "配置名称，默认 default",
            "en": "Profile name, default: default"
          }
        }
      ]
    },
    {
      "name": "waifu_settings_set",
      "description": {
        "zh": "保存完整 Waifu 配置。settings_json 为包含打字延迟、表情、自拍及提示词的完整 JSON。",
        "en": "Save a complete waifu profile."
      },
      "parameters": [
        {
          "name": "profile",
          "type": "string",
          "required": true,
          "description": {
            "zh": "配置名称",
            "en": "Profile name"
          }
        },
        {
          "name": "settings_json",
          "type": "string",
          "required": true,
          "description": {
            "zh": "完整 Settings JSON",
            "en": "Complete Settings JSON"
          }
        }
      ]
    },
    {
      "name": "waifu_mode_get",
      "description": {
        "zh": "读取当前角色卡或角色组的普通聊天 Waifu 设置。",
        "en": "Read the active role-bound native chat mode."
      },
      "parameters": []
    },
    {
      "name": "waifu_mode_set",
      "description": {
        "zh": "保存指定角色绑定的完整普通聊天 Waifu 设置。",
        "en": "Save a complete role-bound native chat mode."
      },
      "parameters": [
        {
          "name": "selection",
          "type": "string",
          "required": true,
          "description": {
            "zh": "角色插件返回的绑定标识",
            "en": "Selection returned by the character plugin"
          }
        },
        {
          "name": "mode_json",
          "type": "string",
          "required": true,
          "description": {
            "zh": "完整 Mode JSON，包含 enabled、replyMode（sentence 或 ai）、mergeSend、mergeDelayMs 和 settings",
            "en": "Complete Mode JSON"
          }
        }
      ]
    },
    {
      "name": "show_messages",
      "description": {
        "zh": "将气泡按顺序加入本轮 AI 自主分段回复。重试使用相同 message_id 和相同内容。",
        "en": "Queue selected bubbles in order for this AI reply. Retry with the same message_id and content."
      },
      "parameters": [
        {
          "name": "session_id",
          "type": "string",
          "required": true,
          "description": {
            "zh": "系统提示词提供的当前展示会话 ID。",
            "en": "Current display session ID from the system prompt."
          }
        },
        {
          "name": "message_id",
          "type": "string",
          "required": true,
          "description": {
            "zh": "本次展示调用的唯一标识。",
            "en": "Unique ID for this display batch."
          }
        },
        {
          "name": "segments_json",
          "type": "string",
          "required": true,
          "description": {
            "zh": "JSON 数组，每项包含 text（Markdown 正文）和可选 delayMs（展示前等待 0～3000 毫秒），每次 1～32 段。",
            "en": "JSON array of 1–32 items with text (Markdown) and optional delayMs (0–3000 ms before display)."
          }
        }
      ]
    }
  ],
  "enabled_by_default": true
}
*/
import { validateSegments, type PublishRequest } from "./presentation/model.js";
import { callAdmin } from "./admin.js";
import type { Mode, ModeContext } from "./mode.js";
import type { Settings } from "./api.js";

/** Reads a named profile from the provider's authoritative runtime. */
export function waifu_settings_get(params: { profile?: string } = {}): Promise<Settings> {
  const { profile = "default" } = params;
  return callAdmin({ action: "get", profile });
}

/** Parses and saves one explicitly supplied complete profile. */
export function waifu_settings_set(params: { profile: string; settings_json: string }): Promise<Settings> {
  return callAdmin({ action: "set", profile: params.profile, settings: JSON.parse(params.settings_json) });
}

/** Reads the active character's normal-chat mode through the same channel as the settings page. */
export function waifu_mode_get(): Promise<ModeContext> {
  return callAdmin({ action: "mode.get" });
}

/** Saves a complete ordinary-chat mode for an explicitly selected role binding. */
export function waifu_mode_set(params: { selection: string; mode_json: string }): Promise<Mode> {
  return callAdmin({ action: "mode.set", selection: params.selection, mode: JSON.parse(params.mode_json) });
}

/** Publishes an explicit batch for the current assistant revision through the main runtime. */
export async function show_messages(params: { session_id: string; message_id: string; segments_json: string }): Promise<{ queued: number }> {
  const callerChatId = getChatId();
  if (!callerChatId) throw new Error("展示工具缺少当前聊天身份");
  return ToolPkg.ipc.call<PublishRequest & { callerChatId: string }, { queued: number }>("waifu.publish", {
    callerChatId,
    sessionId: params.session_id, messageId: params.message_id, segments: validateSegments(JSON.parse(params.segments_json)),
  }, { targetRuntime: "main" });
}
