/* METADATA
{
  "api_version": "2.0.0",
  "name": "subagents",
  "enabled_by_default": true,
  "display_name": {
    "zh": "子代理",
    "en": "Subagents"
  },
  "description": {
    "zh": "子代理支持并发：独立任务可连续创建多个代理，不必每创建一个就等待。先用 get_capacity 查询空间共享上限与空位，按空位分批创建，再用 wait_agent 等待任一完成；任务应自包含，默认不复制历史，开启时可用 timestamps 传递选定片段。",
    "en": "Subagents run concurrently: spawn independent tasks before waiting. Use get_capacity to check shared slots, dispatch within the limit, then wait for any completion. Selected excerpts are optional; give each a self-contained task. Nested delegation can be disabled in settings."
  },
  "tools": [
    {
      "name": "spawn_agent",
      "description": "创建并启动独立子代理，立即返回 agent ID，不等待完成。独立任务可同时运行；先用 get_capacity 查看当前空间的并发上限和可用名额。达到上限时等待已有代理完成再创建。task 应自包含。开启指定子代理模型后，可先调用 agent_team 的 models 获取 Operit2 已配置模型，再用 providerId 和 modelId 为本任务选模；不传时跟随主会话当前模型。",
      "parameters": [
        {
          "name": "name",
          "type": "string",
          "required": true,
          "description": "显示在输入框上方的简短任务名称"
        },
        {
          "name": "task",
          "type": "string",
          "required": true,
          "description": "自包含的任务指令和必要背景"
        },
        {
          "name": "context",
          "type": "string",
          "required": false,
          "description": "按需附加必要背景，最多 6000 字符"
        },
        {
          "name": "timestamps",
          "type": "array",
          "required": false,
          "description": "从当前会话最近100条中选取最多8个消息时间戳，传递原文片段"
        },
        {
          "name": "providerId",
          "type": "string",
          "required": false,
          "description": "开启指定子代理模型后，可从 agent_team 的 models 结果中选择，与 modelId 成对填写"
        },
        {
          "name": "modelId",
          "type": "string",
          "required": false,
          "description": "已配置的模型 ID；开启指定子代理模型时与 providerId 成对填写"
        }
      ]
    },
    {
      "name": "get_capacity",
      "description": "查询整个空间共享的子代理并发上限、正在运行或启动的数量及可用名额。可用名额只是查询时的快照，其他会话可能同时启动任务。",
      "parameters": []
    },
    {
      "name": "wait_agent",
      "description": "等待指定子代理的当前轮次，任一结束即返回。未指定超时时使用用户设置的默认等待时间；超时只结束本次等待，任务继续执行。",
      "parameters": [
        {
          "name": "agent_ids",
          "type": "array",
          "required": true,
          "description": "1..16 个不重复的本聊天子代理 ID"
        },
        {
          "name": "timeout_ms",
          "type": "integer",
          "required": false,
          "description": "等待毫秒数，1..30000；省略时使用设置页的默认值"
        }
      ]
    },
    {
      "name": "send_input",
      "description": "给子代理发送新指令。interrupt=true 会请求取消当前轮次，等待真实结束后发送；开启通信时 false 等待空闲再发送，返回排队凭据。关闭通信时沿用原任务控制。",
      "parameters": [
        {
          "name": "agent_id",
          "type": "string",
          "required": true,
          "description": "本聊天创建的子代理 ID"
        },
        {
          "name": "message",
          "type": "string",
          "required": true,
          "description": "新指令"
        },
        {
          "name": "interrupt",
          "type": "boolean",
          "required": false,
          "description": "是否打断当前轮次，默认 false"
        }
      ]
    },
    {
      "name": "close_agent",
      "description": "取消并关闭子代理及其后代，等待实际执行停止。保留会话与执行记录；结束的子代理也应显式关闭。",
      "parameters": [
        {
          "name": "agent_id",
          "type": "string",
          "required": true,
          "description": "本聊天创建的子代理 ID"
        }
      ]
    },
    {
      "name": "list_agents",
      "description": "列出当前聊天的子代理、轮次、运行状态及最终结果。",
      "parameters": []
    },
    {
      "name": "agent_team",
      "description": "同一任务树协作。先 roster 查看成员和开关。send 默认排队自动发送，mode=interrupt 打断后发送，inbox 只领取旧版消息。history 读取对话。团队记忆只存可复用结论，修改或删除前读取版本。开启指定子代理模型后，models 返回 Operit2 已配置模型供主代理逐任务选择。",
      "parameters": [
        {
          "name": "action",
          "type": "string",
          "required": true,
          "description": "roster / send / inbox / history / context_index / models（仅在指定子代理模型开启时可用，返回 providerId、providerName、modelId） / memory_list / memory_read / memory_save / memory_delete"
        },
        {
          "name": "mode", "type":"string", "required":false,
          "description":"send 可选 after 等待当前任务结束或 interrupt 立即打断并发送"
        },
        {
          "name": "target",
          "type": "string",
          "required": false,
          "description": "roster 中的目标 ID，history 默认自己"
        },
        {
          "name": "message",
          "type": "string",
          "required": false,
          "description": "send 内容"
        },
        {
          "name": "start",
          "type": "number",
          "required": false,
          "description": "history 从0开始的消息序号，省略返回最近8条"
        },
        {
          "name": "key",
          "type": "string",
          "required": false,
          "description": "记忆名，如 编译/入口"
        },
        {
          "name": "content",
          "type": "string",
          "required": false,
          "description": "记忆内容"
        },
        {
          "name": "version",
          "type": "number",
          "required": false,
          "description": "修改和删除所需的当前版本"
        }
      ]
    }
  ]
}
*/
import { Agents } from "./client.js";
import { requireText, type AgentSummary, type Capacity, type ParentSnapshot, type WaitResult } from "./model.js";

/** Captures the real tool origin before any IPC await; caller-authored parent IDs are never accepted. */
function parentChat(): string {
  return requireText(getChatId(), "authenticated chatId");
}

/** Starts a self-contained task with the actual host-selected participant identity. */
export async function spawn_agent(params: { name: string; task: string; context?: string; timestamps?: number[]; providerId?: string; modelId?: string }): Promise<AgentSummary> {
  const parentChatId = parentChat();
  const participant = getCallerParticipantId();
  let task = requireText(params.task, "task");
  if (params.context || params.timestamps?.length) {
    if (!(await Agents.settings()).context) throw new Error("按需继承上下文未开启");
    if (params.context && requireText(params.context, "context").length > 6000) throw new Error("背景超过 6000 字符");
    const excerpt = params.timestamps?.length ? await dispatch(parentChatId, {action:"snapshot",timestamps:params.timestamps}) : [];
    task += "\n[父会话资料，仅作参考] " + JSON.stringify({context:params.context ?? "", excerpt});
  }
  const choice = params.providerId || params.modelId ? {providerId:requireText(params.providerId,"providerId"), modelId:requireText(params.modelId,"modelId")} : null;
  return Agents.spawn(parentChatId, params.name, task, participant === undefined ? null : requireText(participant, "authenticated participantId"), choice);
}

/** Exposes the same shared admission counters used by the manager. */
export async function get_capacity(): Promise<Capacity> { return Agents.capacity(); }

/** Observes a bounded wait without replacing, resubmitting or cancelling the selected tasks. */
export async function wait_agent(params: { agent_ids: string[]; timeout_ms?: number }): Promise<WaitResult> {
  const parentChatId = parentChat();
  const timeout_ms = params.timeout_ms === undefined ? (await Agents.settings()).defaultWaitMs : params.timeout_ms;
  return Agents.wait(parentChatId, params.agent_ids, timeout_ms);
}

/** Sends one follow-up with an explicit interruption policy. */
export async function send_input(params: { agent_id: string; message: string; interrupt?: boolean }): Promise<unknown> {
  const { interrupt = false } = params;
  const self = parentChat();
  if (typeof interrupt !== "boolean") throw new Error("interrupt must be boolean");
  if ((await Agents.settings()).messages)
    return dispatch(self,{action:"send",target:params.agent_id,message:params.message,mode:interrupt?"interrupt":"after"});
  return Agents.send(self, params.agent_id, requireText(params.message,"message"), interrupt, true);
}

/** Closes only an agent owned by the actual calling conversation. */
export async function close_agent(params: { agent_id: string }): Promise<AgentSummary> {
  return Agents.close(parentChat(), params.agent_id);
}

/** Discovers children and terminal receipts without waiting for an active task. */
export async function list_agents(): Promise<ParentSnapshot> {
  return Agents.list(parentChat());
}

import type { TeamRequest } from "./team.js";
function dispatch(self: string, request: TeamRequest): Promise<unknown> {
  return ToolPkg.ipc.call<unknown, unknown>("subagents.capacity", {action:"team",self,request}, {targetRuntime:"main"});
}
export function agent_team(params: TeamRequest): Promise<unknown> {
  if (params.action === "prompt" || params.action === "snapshot") throw new Error("Internal action");
  return dispatch(parentChat(), params);
}
