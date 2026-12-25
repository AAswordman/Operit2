# A2A 服务端

`operit2 a2a serve` 将当前身份的 Operit Core 作为 **A2A 0.3 JSON-RPC Agent** 提供给第三方客户端。这是独立的 CLI HTTP 前端，不是设备互联端口，也不是市场里的 “Publish A2A”。ACP 的 `operit2 acp` 入口保持不变。

## 启动

先在 Operit 中配置好聊天模型、工具和权限策略。然后在 PowerShell 中设置一个足够长的随机访问 token 并启动：

```powershell
$env:OPERIT_A2A_TOKEN = '<替换为你生成的随机访问 token>'
operit2 a2a serve
```

默认监听 `127.0.0.1:42288`，启动并连接当前身份的 Core 网关，不另建聊天运行时。

- Agent Card：`GET http://127.0.0.1:42288/.well-known/agent-card.json`
- JSON-RPC：`POST http://127.0.0.1:42288/a2a`
- RPC 请求头：`Authorization: Bearer <token>`、`Content-Type: application/json`
- Agent Card 可以公开读取，不包含 token。所有执行、查询和取消请求都必须携带 token。

局域网监听示例：

```powershell
operit2 a2a serve --bind 0.0.0.0:42288 --public-url http://192.168.1.10:42288
```

`--public-url` 是客户端能访问的 HTTP(S) **源地址**，不含路径、查询或用户名密码。绑定通配地址时必须显式指定，避免 Agent Card 发布不可连接的 `0.0.0.0`。通过 HTTPS 反向代理对外服务时，将它设为代理的源地址，并转发 `/.well-known/agent-card.json` 和 `/a2a`。

**token 持有者可以调用节点已启用的模型和工具；仅向可信客户端提供。跨不可信网络访问必须使用 HTTPS。** 服务不会替客户端提升工具权限，也不会替它更改节点的权限策略；需要人工授权时仍在 Operit 的现有授权界面处理。

## 发送和继续对话

向 `/a2a` 发送：

```json
{
  "jsonrpc": "2.0",
  "id": "request-1",
  "method": "message/send",
  "params": {
    "message": {
      "kind": "message",
      "role": "user",
      "messageId": "client-message-1",
      "parts": [{"kind": "text", "text": "你好，请介绍一下你能做什么。"}]
    },
    "configuration": {"blocking": true}
  }
}
```

结果为 A2A Task，包含 `id`、`contextId`、`status`、`history`，有文本回复时包含 `artifacts`。默认等待本轮完成；`configuration.blocking: false` 则返回运行中的 Task，随后用 `tasks/get` 查询。

继续对话时发送新的 `messageId`，并把上一轮返回的 `contextId` 放入 `message.contextId`。服务会复用同一个 Operit 聊天，但创建新的 Task。不要把已结束的 `taskId` 当作下一轮任务；同一 context 同时只运行一个任务。客户端不能用现有 Operit chat ID 访问其他聊天。

查询：

```json
{"jsonrpc":"2.0","id":"request-2","method":"tasks/get","params":{"id":"<task-id>","historyLength":2}}
```

取消：

```json
{"jsonrpc":"2.0","id":"request-3","method":"tasks/cancel","params":{"id":"<task-id>"}}
```

取消调用的是 Core 的真实取消操作；只有原生回执确认取消，才返回 `canceled`。任务已结束或无法取消时返回协议错误，不会伪造取消成功。HTTP 客户端断开不会自动取消已经提交的任务，也不会自动重放消息。

## 首版范围

- 支持 A2A **0.3.0 / JSONRPC**，方法为 `message/send`、`tasks/get`、`tasks/cancel`。
- 输入、输出为 `text/plain`；不接受文件、结构化 data part 或远程文件 URI。
- 支持同步等待、异步轮询，以及 `historyLength`。
- 不提供 SSE、重订阅、推送通知、A2A 1.0 方法或 App 内的服务开关；Agent Card 如实声明能力。
- task/context 索引只保存在本服务进程内，重启后旧的 A2A ID 失效。实际聊天仍由 Core 按现有机制保存。
- 同一 token 下的客户端共享这一个受信服务入口，不是多租户隔离服务。
