# 模型服务与接入协议

服务配置保存身份、凭据、端点和模型绑定。接入协议决定标准请求的构造与响应解析。创建服务与选择聊天模型是两个步骤；创建时不联网，也不假定供应商会开放某个固定模型。

## 预设供应商

选择目录中的厂商或托管中转服务，填写 API Key 即可保存。名称和地址从目录取得；提供多个地区或套餐时可选目录中的地址。自建网关不要借用官方供应商的身份。Codex 登录、本地模型、Local Gateway、插件及有专用适配器的服务仍使用各自的认证与传输流程。

```sh
operit2 cli model provider-type-list
operit2 cli model provider-preset OPENAI_RESPONSES @/operitapp/workspaces/demo/key
```

`@` 表示读取已有的 Operit VFS 文件，示例路径请替换为受保护的凭据文件；不要把密钥写进命令历史、代码仓库或共享工作区。

## 自定义模型服务

填写名称、接入协议、地址和所需凭据。用网关的实际协议而非模型名称选后端。同一网关的不同协议可分别建服务。

| 协议 | CLI 标识 | 沿用的存储编码 |
|---|---|---|
| OpenAI Chat Completions | `openai-completions` | `OPENAI_GENERIC` |
| OpenAI Responses | `openai-responses` | `OPENAI_RESPONSES_GENERIC` |
| Anthropic Messages | `anthropic-messages` | `ANTHROPIC_GENERIC` |
| Gemini API | `google-generative-ai` | `GEMINI_GENERIC` |

```sh
operit2 cli model provider-custom Gateway openai-responses https://gateway.example/v1 @/operitapp/workspaces/demo/key
# 将下列 PROVIDER_ID 换成创建时返回的 ID。可手填模型，无须网关支持模型列表。
operit2 cli model provider-model-create PROVIDER_ID MODEL_ID
operit2 cli model use PROVIDER_ID MODEL_ID
```

OpenAI 和 Anthropic 支持主机或以 `/v1` 结尾的地址自动补全；非标准路径可填完整请求 URL。Gemini 按 Gemini 后端的地址规则配置。Responses 请求自动派生 `prompt_cache_key`，由模型、工具调用开关、工具定义和首条用户输入决定。显式模型参数优先，旧的固定测试键不会自动删除。命中仍取决于提示词前缀和上游缓存策略。

## 兼容性

不批量改写旧数据，原 ID、模型、凭据和绑定继续使用。旧预设的非目录地址作为自定义地址显示，保存其他设置不会改回官方地址。通过旧创建命令指定非目录地址时，OpenAI、OpenAI Responses、Anthropic 和 Google 转到对应自定义协议；专有适配器不能安全猜测接入协议，须显式创建自定义服务。切换供应商类型时不自动沿用旧密钥或密钥池。旧版客户端仍能识别四个存储编码，但需要升级实际发请求的 Core 才能获得新的缓存行为。
