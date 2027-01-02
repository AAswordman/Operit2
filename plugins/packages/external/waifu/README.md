# Waifu 模式插件

独立的 ToolPkg API 2.0.1 插件，包 ID 为 `com.operit.waifu`。普通聊天可按角色卡、角色组或模型对话选择自动分句或 AI 自主分段。QQBot 等插件也可以通过 `requires` 和公开客户端使用分句能力。

## 安装与配置

导入并启用 `waifu.toolpkg` 及其声明依赖的角色卡插件。工具箱的“Waifu 模式”页面按角色卡、角色组和模型对话列出配置，当前使用的角色在组内置顶。列表开关立即生效，也可以在聊天输入菜单中切换。点击一行可编辑对应配置，不会切换当前角色。设置绑定到角色卡、角色组或模型对话选择，普通聊天会按会话实际绑定的角色读取设置。

### 回复方式

打开对应角色卡、角色组或模型对话的「聊天设置」，启用 Waifu 模式，选择回复方式并保存。列表会标出当前使用的项，并显示「已关闭」或已启用的回复方式。

- **自动分句**（`sentence`）在回复生成时按句子拆分文本，每句话显示为一个气泡。
- **AI 自主分段**（`ai`）需要开启工具。AI 自行决定发布哪些内容、如何分段，并主动调用 `waifu:show_messages` 在本次原生回复中追加展示气泡。整个过程在当前聊天中完成，不创建子对话。

两种回复方式共用合并发送、打字速度、自定义提示词、句末标点、表情包和自拍设置。切换回复方式时，这些设置保持不变。AI 自主分段时，聊天界面只显示 AI 主动发布的气泡。长按气泡，选择「查看原始回复」可查看同一条回复的原文和工具记录。如果本轮没有发布气泡，可直接点击「查看原始回复」。

**从旧版迁移**　请停用独立的「AI 分段对话」插件，在 Waifu 模式中为对应角色卡、角色组或模型对话重新选择回复方式并保存。旧子对话和记录原样保留。回复方式不再按聊天单独配置，同一角色卡、角色组或模型对话绑定的聊天共用该选择。

### 普通聊天

会话绑定通过角色卡插件的 `chat.configuration.binding.find` 查询，只用于确定 Waifu 设置所属的选择。关闭角色卡插件期间创建的会话可以没有绑定；后来启用角色卡插件不会自动为这些会话绑定角色。Waifu 对未绑定会话不添加输入开关、不合并输入、不追加提示词，也不接管回复展示，文字、图片及引用按普通聊天流程发送。用户明确绑定后，才使用该选择已有的 Waifu 设置。绑定查询本身的存储或依赖错误仍会报告。

角色设置弹窗分为“聊天设置”“表情包”和“自拍”。聊天设置包含总开关、回复方式、合并发送与等待时间、打字速度、句末标点和自定义提示词。表情包可预览内置图片、导入本地图片、添加网址和移除图片。自拍可配置外貌关键词。点击“保存”后，三个选项卡的设置从下一次回复起生效。关闭弹窗会丢弃未保存的配置。

“合并发送”和“打字速度”可拖动滑块调节，也可点击右侧输入框填写整数毫秒。合并等待时间为 500–10000 毫秒，拖动每档 500 毫秒。每字符延迟为 200–1000 毫秒，拖动每档 50 毫秒。手动输入可精确到 1 毫秒。

在角色卡单聊或模型对话中，开启“合并发送”里的“连续发多条消息”后，每次发送纯文字都会立即显示为独立气泡并保存到聊天记录。每发一条就重新计时，默认停顿 5 秒后，AI 根据这几条消息一起回复一次。持续发送最多等待 15 秒，一批达到 20 条或 16000 个字符也会立即触发回复。群聊由角色卡插件安排发言。连续提交的附件与引用保留原有信息并按顺序发送。通过插件 API 提交的消息不经过人工输入合并。气泡交付使用宿主消息展示接口，每条已交付气泡和完成状态都会写入会话记录；重新进入聊天后保留相同的气泡。模型上下文仍使用完整的原始语义消息。

回退对话或编辑并重发时，宿主先等待 `before_history_truncate` 生命周期完成，再恢复工作区、删除原历史并发送新内容。Waifu 取消该会话等待中的回复和排队发送，等待正在执行的原生请求取消；角色卡插件同时结束原群聊计划并释放恢复游标。新发送不会夹带旧批次，其他会话的输入不受影响。生命周期或取消失败时停止回退，保留原历史。此流程需要同时更新宿主、角色卡和 Waifu 插件。

- 首个文本段立即交付，后续文本段按每字符延迟等待，单段最多 3 秒。等待和网络发送不会阻塞模型流的收集。
- 可移除句末标点，保留省略号、代码和公式。
- 内置旧版的 9 类、53 张表情图片。启用后，提示词要求模型按情绪输出 `<emotion>happy</emotion>` 等标签，接口返回独立图片段。
- `emojis` 保存完整的分类到图片来源映射。`resource:` 指定包内资源，HTTP(S) 地址和 Host 文件路径表示自定义图片。可新增分类或修改已有分类。
- 自拍开关添加外貌和绘图提示规则。需要填写外貌关键词，并安装、配置可用的绘图工具。模型产生的 Markdown 图片也会作为独立图片段交付。
- 自定义 XML 按不透明的原始内容交付，不解析属性、不修改内部文字，也不转成图片或情绪段。普通聊天不对 XML 应用打字延迟，仍将其作为 Markdown 内容交给宿主现有的 XML 渲染链路，由对应插件处理；例如电子嘴巴的 `<voice ...>`。成对标签和自闭合标签整体交付，尚未闭合的内容等待回复完成后原样交付，具体格式是否合法由渲染方判断。依赖 API 保持现有协议，以 `kind: "text"` 原样传递 XML，由消费插件决定如何展示。
- 每次回复固定配置快照。修改配置从下一次回复起生效。

普通聊天模式 CLI 工具：

```text
waifu:waifu_mode_get {}
waifu:waifu_mode_set {"selection":"card:<角色 ID>","mode_json":"完整 Mode JSON"}
```

`Mode` 包含 `enabled`、`replyMode`、`mergeSend`、`mergeDelayMs` 和 `settings`。`replyMode` 为必填字符串，取值为 `"sentence"` 或 `"ai"`。`waifu_mode_get` 返回当前角色选择和完整配置。

外部插件配置通过命名 profile 独立管理，默认名称为 `default`；消费插件明确选择 profile。CLI 工具：

```text
waifu:waifu_settings_get {"profile":"default"}
waifu:waifu_settings_set {"profile":"default","settings_json":"完整 Settings JSON"}
```

## 作为插件依赖调用

在消费插件的 manifest 中声明：

```json
{
  "requires": [{ "id": "com.operit.waifu", "min_version": "1.0.0" }]
}
```

把公开文件 `src/api.ts` 原样复制到消费插件的 `src/dependencies/waifu/api.ts`：

```ts
import { stream } from "./dependencies/waifu/api.js";

/** Delivers native AI output through the declared waifu dependency. */
async function reply(chatId: string, text: string): Promise<void> {
  for await (const event of stream({
    kind: "submit", chatId, runtime: "main",
    input: { text, attachments: [], replyToMessageTimestamp: null },
    turn: { kind: "execute" }, notifyReply: false,
  }, "default")) {
    if (event.type === "segment") {
      // Send text or upload the actual image using the consumer's transport.
      console.log(event.index, event.segment);
    }
  }
}
```

事件协议：

```ts
{ type: "segment", index: 0, segment: { kind: "text", text: "你好。" } }
{ type: "segment", index: 1, segment: { kind: "image", source: "/operitapp/data/cache/...", emotion: "happy" } }
{ type: "completed", result: /* originating native Chat receipt */ }
```

`source` 是 Host 可读的文件路径或图片地址。消费插件负责将图片交付到目标平台。不要把路径当作聊天文本发送。`completed.result.aiResponse` 是原始最终回执，已经交付的句子无需再次发送。

## 调用边界

公开客户端保留调用插件的原生 Chat 执行所有权。模型调用和取消使用该调用方的 `Tools.Chat`；Waifu main runtime 持有设置、分句会话和表情解析，通过 `session.open` / `session.feed` / `session.close` 公共方法接收 JSON。单次 IPC 只处理一个快照，不会挂起整个模型请求，公开调用的 60 秒期限不会限制整个回复时长。

提示钩子作用于已启用普通 Waifu 模式的会话，以及外部消费者明确开启的分句会话。外部消费者持有会话时，由该消费者交付分句，普通聊天展示接口不会重复接管。思考、工具、状态语义部分不会交付为句子。已发送内容遭到改写、未知情绪、图片读取失败、队列超限或模型未成功完成都会明确报错。提前退出迭代会取消实际模型请求、关闭观察器并释放插件会话。最多允许 64 个并发会话，每个会话最多 64 条助手消息；单快照限制 2 MiB，待交付队列限制 256 段。

## 检查

仓库根目录：

```powershell
node plugins/packages/buildin/workflow/node_modules/typescript/bin/tsc --noEmit -p plugins/packages/external/waifu/tsconfig.json
node --test plugins/packages/external/waifu/tests/*.test.mjs plugins/packages/external/qqbot/tests/*.test.mjs
```

正式 CLI 的真实模型与依赖验证：

```powershell
.venv/Scripts/python.exe tools/tests/waifu_cli_smoke.py --chat <chat-id>
```

脚本使用已安装 CLI 的当前身份和持久化设置，调用 QQBot 的真实公开客户端；不创建临时身份或改写模型配置，也不向 QQ 发消息。结果包含文本、图片和交付时间。
