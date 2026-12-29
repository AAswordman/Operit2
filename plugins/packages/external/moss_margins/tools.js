/* METADATA
{
  "api_version": "2.0.1",
  "name": "moss_margins",
  "display_name": {
    "zh": "页边 · MOSS 双人书房",
    "en": "Margins · MOSS reading room"
  },
  "description": {
    "zh": "仅在 MOSS 主对话按用户指令共读、找回阅读上的分歧或继续虚构修理铺。默认本机。用户明确同意空间保存时才选择 space。",
    "en": "In MOSS only, on request. Separate reading notes and fictional saves. Choose space only on explicit consent to sync."
  },
  "category": "Life",
  "enabled_by_default": true,
  "tools": [
    {
      "name": "reading",
      "display": {
        "label": {
          "zh": "双人批注",
          "en": "Separate readings"
        },
        "icon": "file"
      },
      "description": {
        "zh": "只使用用户选定的段落。seal 会把该段落发给单独的对话模型并封存判断。读者提交自己的看法后用 respond 对照，不能代写读者意见。没有授权就不要调用。",
        "en": "Seal one model interpretation before receiving the reader's view. Use only a user-selected excerpt. Never supply or invent the reader's view. No automatic reading."
      },
      "parameters": [
        {
          "name": "command",
          "description": {
            "zh": "JSON: {action,id,shelf}. seal + title,edition,position,excerpt. respond + version,thought. read. pause/resume/erase + version. list has no id, optional after. shelf=device (default) or space. Use a new id per reading.",
            "en": "JSON: {action,id,shelf}. seal + title,edition,position,excerpt. respond + version,thought. read. pause/resume/erase + version. list has no id, optional after. shelf=device (default) or space. Use a new id per reading."
          },
          "type": "string",
          "required": true
        }
      ]
    },
    {
      "name": "echo",
      "display": {
        "label": {
          "zh": "跨书回声",
          "en": "Connections"
        },
        "icon": "search"
      },
      "description": {
        "zh": "用户明确要求时，在指定的 2–4 份已展开批注中找出观点联系。仅将这几份批注及问题发给对话模型。回答带上书名、位置和分歧。",
        "en": "On explicit request, look for connections across two to four selected and opened readings. Sends their notes and the question to the chat model."
      },
      "parameters": [
        {
          "name": "command",
          "description": {
            "zh": "JSON: {ids:[id,id],question,shelf}. shelf=device (default) or space.",
            "en": "JSON: {ids:[id,id],question,shelf}. shelf=device (default) or space."
          },
          "type": "string",
          "required": true
        }
      ]
    },
    {
      "name": "workshop",
      "display": {
        "label": {
          "zh": "雾港修理铺",
          "en": "Fog Harbor"
        },
        "icon": "file"
      },
      "description": {
        "zh": "纯虚构小游戏。只按玩家本次选择推进一步。绝不把剧情写为真实记忆、关系、承诺或任务。",
        "en": "A fictional repair shop. Advance exactly one move selected by the player. Never treat the story as real commitments, tasks or memories."
      },
      "parameters": [
        {
          "name": "command",
          "description": {
            "zh": "JSON: {action,id,shelf}. open. play + version,move (salvage|repair|promise|deliver|beacon). read/export. import + code into a new paused save. pause/resume/erase + version. list has no id, optional after. shelf=device (default) or space.",
            "en": "JSON: {action,id,shelf}. open. play + version,move (salvage|repair|promise|deliver|beacon). read/export. import + code into a new paused save. pause/resume/erase + version. list has no id, optional after. shelf=device (default) or space."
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

const { withShelf } = require("./store.js");
const { reading, echo } = require("./reading.js");
const { workshop } = require("./workshop.js");

exports.reading = (params) => withShelf("readings", params, reading);
exports.echo = (params) => withShelf("readings", params, echo);
exports.workshop = (params) => withShelf("fiction", params, workshop);
