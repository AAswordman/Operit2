/* METADATA
{
  "api_version": "2.0.1",
  "name": "moss_methods",
  "display_name": {
    "zh": "MOSS 方法簿",
    "en": "MOSS Methods"
  },
  "description": {
    "zh": "仅在 MOSS 主对话中按指令记录和复盘经过用户明确选择的样本。交付、满意度和长期做法分开。禁止自行采集历史、评价或虚构测量。",
    "en": "MOSS only. Compare explicitly provided samples without collecting history, inferring satisfaction or modifying preferences."
  },
  "category": "Productivity",
  "enabled_by_default": true,
  "tools": [
    {
      "name": "notebook",
      "display": {
        "label": {
          "zh": "管理方法簿",
          "en": "Manage methods"
        },
        "icon": "file"
      },
      "description": {
        "zh": "按场景记录做法和用户提供的证据。明确要求时才写入。每次先读出记录版本。record 只记录一次交付及测量。feedback 需要用户的原话。choose 只记录明确的长期选择。",
        "en": "Store one topic's methods and supplied facts. Only on explicit request. Record each outcome separately. An opinion or choice needs literal user feedback. Never infer acceptance from a delivery."
      },
      "parameters": [
        {
          "name": "command",
          "description": {
            "zh": "JSON {action,id,shelf}. create + title,methods:[{id,label}],criteria:[key]. read + optional sample. record + version,sample,method,source,delivered:boolean,observed:{key:boolean}. feedback + version,sample,method,helpful:boolean,quote. choose + version,method,quote. withdraw + version,sample,method. pause/resume/erase + version. list + optional after, no id. shelf defaults to device. Use space only with explicit sync consent.",
            "en": "JSON {action,id,shelf}. create + title,methods:[{id,label}],criteria:[key]. read + optional sample. record + version,sample,method,source,delivered:boolean,observed:{key:boolean}. feedback + version,sample,method,helpful:boolean,quote. choose + version,method,quote. withdraw + version,sample,method. pause/resume/erase + version. list + optional after, no id. shelf defaults to device. Use space only with explicit sync consent."
          },
          "type": "string",
          "required": true
        }
      ]
    },
    {
      "name": "compare",
      "display": {
        "label": {
          "zh": "离线对照",
          "en": "Compare offline"
        },
        "icon": "file"
      },
      "description": {
        "zh": "同一批已授权样本的离线对照，不查询网络、不运行原任务。读不到的资料标为缺失，输出不改写长期选择。",
        "en": "Compare two methods under the same explicit criteria on matched examples only. Missing observations are unknown. No execution or persistence."
      },
      "parameters": [
        {
          "name": "command",
          "description": {
            "zh": "JSON {id,shelf,left,right,samples:[id,...],criteria:[key,...]}. The two method IDs must differ. All selected criteria are equally weighted. shelf defaults to device. Use space only with explicit sync consent.",
            "en": "JSON {id,shelf,left,right,samples:[id,...],criteria:[key,...]}. The two method IDs must differ. All selected criteria are equally weighted. shelf defaults to device. Use space only with explicit sync consent."
          },
          "type": "string",
          "required": true
        }
      ]
    },
    {
      "name": "resolve",
      "display": {
        "label": {
          "zh": "查看长期和单次选择",
          "en": "Resolve one request"
        },
        "icon": "file"
      },
      "description": {
        "zh": "使用指定场景的已记录做法。once 可传这次的临时要求，不保存。只有读者明确选择过的做法才是长期选择。",
        "en": "Read the declared choice for one topic. A one-time override never becomes a stored choice."
      },
      "parameters": [
        {
          "name": "command",
          "description": {
            "zh": "JSON {id,shelf,once?}. once is a short temporary instruction. shelf defaults to device. Use space only with explicit sync consent.",
            "en": "JSON {id,shelf,once?}. once is a short temporary instruction. shelf defaults to device. Use space only with explicit sync consent."
          },
          "type": "string",
          "required": true
        }
      ]
    }
  ]
}
*/
"use strict";

// Only explicit evidence is recorded. A package receipt cannot promote a method.
const { plan, compare, resolve } = require("./methods.js");

async function run(params, operation) {
  if (getChatId() !== "moss-main") throw new Error("方法簿只在 MOSS 主对话中使用。");
  if (typeof params?.command !== "string" || params.command.length > 12000 ||
      Object.keys(params).length !== 1) throw new Error("请只提供 JSON 字符串 command。");
  const { shelf = "device", ...request } = JSON.parse(params.command);
  if (shelf !== "space" && shelf !== "device") throw new Error("请选择本机或空间。");
  const root = shelf === "space" ? ToolPkg.getSpaceDataDir() : ToolPkg.getLocalDataDir();
  const db = await Tools.Storage.objects.open({ path: root + "/moss-methods.sqlite" });
  try {
    const pages = db.collection("methods");
    const result = await operation(pages, request);
    return { shelf, domain: "method_review", ...result };
  } finally {
    await db.close();
  }
}

exports.notebook = params => run(params, plan);
exports.compare = params => run(params, compare);
exports.resolve = params => run(params, resolve);
