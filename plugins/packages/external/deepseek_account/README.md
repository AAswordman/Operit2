# DeepSeek 账号登录 / DeepSeek Account Sign-In

在「官方插件 → 外部插件」导入并启用 **DeepSeek 账号登录**。在模型设置中新建供应商，选择该供应商并保存，再点击登录。浏览器授权后，复制地址栏里的**完整 `http://localhost:…/oauth/callback?...` 地址**到 Operit 登录框。该回调地址不提供网页，即使浏览器显示无法连接，仍应复制地址栏。登录成功后即可获取账号可用的模型并选择模型聊天。

Install and enable **DeepSeek Account Sign-In** from **Official Plugins → External Plugins**. In Model Settings, add and save the provider, then sign in. After browser approval, paste the full localhost callback URL from the browser address bar into Operit, even if the browser cannot load that page. Then fetch the account's models and choose one for chat.

This plugin follows [DeepSeek Harness account authorization](https://github.com/deepseek-ai/deepseek-harness/tree/master/packages/account/deepseek-account) (PKCE) and the [account model route](https://github.com/deepseek-ai/deepseek-harness/tree/master/packages/llm/llm-deepseek-account). Core stores the account token. The plugin only uses it over HTTPS against the official API, without redirects or API keys. It supports text generation through DeepSeek Messages; it does not expose native image input or function calling.
