# 模型目录与模型识别

拉取模型、添加模型和对话时用到的价格、上下文长度、能力（工具调用、图片/音频/视频输入）
和思考档位来自 [models.dev](https://models.dev) 目录。程序内置一份完整快照，首次安装离线也能
进入模型界面并识别能力；后台下载成功后，完整替换当前使用的数据。

## 内置供应商目录

`core/crates/foundation/model/src/ModelCatalog.rs` 集中维护供应商的稳定 ID、名称、端点、操作和展示元数据。
`getProviderCatalogEntries` 返回 `category`（`subscription` 订阅、`plugin` 来自插件、`vendor` 供应商、
`relay` 中转、`local` 本地、`custom` 自定义）、`displayNames`（包含 `en`、`zh`、`fr`）、可空的
`logoAsset` 和表示图标使用原色的 `logoColored`，以及端点、操作和固定模型。

Flutter 的「添加供应商」先显示可搜索的分类网格，条目包含图标、名称和已添加标记，按可用宽度与字体大小
调整列数。选择后进入配置页，自动填写名称和默认地址；名称重名时使用数字后缀。配置页的供应商类型字段
打开同一个选择器，返回配置页时保留草稿，选择另一类型时应用该类型的默认地址。OpenAI Codex 归入「订阅」；
「自定义」提供 OpenAI 兼容、OpenAI Responses、Anthropic 兼容和 Gemini 兼容四种内置协议，不需要插件。
旧 `OTHER` 类型不再作为 Flutter/TUI 的新建选项，现有配置和 CLI ID 保持可用。

供应商条目按 Magpie 的预设命名：英文名用厂商自己的产品品牌名（Kimi、Qwen、Volcengine Ark、Baidu Qianfan、Zhipu GLM），
中文名用官方中文名，没有官方中文名的保留英文品牌名；同一厂商的区域和套餐放在同一条件的端点选项里。
已停运的厂商从目录移除（`BAICHUAN`、`FOUR_ROUTER`、`ALIPAY_BAILING`），枚举值保留以读取旧配置。

CLI 的 `provider-type-list` 通过同一入口读取目录，文本显示分类，JSON 输出完整条目。TUI 选择器读取同一目录，
按稳定 ID 或任一语言的名称搜索，确认时回填稳定 ID。

需要 API Key 的供应商在编辑弹窗主体里显示「账号」列表，每个账号一把 Key，请求在启用的账号间轮换；
第一项同时写在 profile 的 `apiKey` 字段，两项及以上时启用 `useMultipleApiKeys`。「添加供应商」始终创建独立配置，
同一协议类型和相同 API 地址都可以用于多个配置；类型的已添加标记仅作提示。向已有供应商添加账号需打开该供应商的编辑弹窗，在账号列表中添加 Key。
Codex、本地模型和使用浏览器/设备码登录的插件供应商只有一个账号，不显示该列表。

## ToolPkg 供应商

启用的 ToolPkg 在 `registerToolPkg()` 中调用 `ToolPkg.registerAiProvider` 注册供应商。其 `id` 是包内稳定 ID；Core 根据实际包名生成 `toolpkg:<packageName>:<providerId>`，并作为配置中稳定的 `providerTypeId`。包名由启用的 Core 注册表绑定，不由插件自报。活动注册才能用于模型发现、连接测试和对话执行。

供应商档案（含模型）继续由 `ModelConfigManager` 的模型偏好 owner 保存，沿用原有事务、
身份合并和备份导入机制。安装范围只决定插件代码在当前节点是否可执行，不建立安装目录内的
第二套模型配置存储；停用或卸载插件保留已保存档案，执行时验证活动注册和认证方式。
模型选择沿用唯一的存储归属：全局及各功能绑定保存在功能偏好中，单个对话的覆盖项
保存在 SQL 对话记录的 `host.chat.model.selection` 中。插件安装范围不改变这些设置的
存储位置，不建立节点文件覆盖层。对话没有覆盖项时明确继承全局聊天绑定；界面读取与
请求执行通过同一个解析入口获取这组选择。缺少插件或模型时保留选择，执行时报告不可用。
额度、预算、查询配置和签到状态继续使用原有供应商额度偏好 owner。

角色卡的固定模型或跟随模型规则属于插件自己的参与者配置。插件显示和执行共用其
模型绑定解析规则，收到的默认模型是 Core 已解析的对话模型；该规则不新增 Core 模型存储。

注册可声明 `displayNames`（`en`、`zh`、`fr`）、`defaultEndpoint`、`endpointOptions` 和 `authMethods`。端点选项有 `endpoint` 与 `label`。验证后的元数据用于默认地址和端点选择；Core 将所有活动的 ToolPkg 供应商归入「来自插件」（`plugin`），不受注册中 `category` 的影响。无内置品牌图标的插件供应商使用名称缩写图标。

`authMethods` 声明 `api_key`、`none`、`oauth` 或 `device_code`。未填写时按 API Key 方法处理。OAuth 和设备码方法必须提供 `start` 与 `complete` handler，可以提供 `refresh`。授权 hook 的 `event` 与 `eventName` 分别为 `toolpkg_ai_provider_auth_start`、`toolpkg_ai_provider_auth_complete` 或 `toolpkg_ai_provider_auth_refresh`。hook 使用标准 ToolPkg `event.eventPayload`：包含插件内 `providerId`、`authMethodId` 和所选 `endpoint`；`complete` 还接收 Core 持有的 `state` 与 `code`（设备码轮询时为 `null`），`refresh` 接收 `refreshToken`。`start` 返回 HTTPS 授权 URL，可附带说明、用户码和过期/轮询间隔；`complete` 返回 `pending` 或带 `accessToken` 的 `authorized` 结果。

交互式登录由 Core 按已保存的 provider profile 发起。会话绑定 profile、动态 provider ID、插件包及版本、endpoint 和认证方法；设备码轮询间隔及有效期由 Core 限制。访问/刷新 token 写入 CoreNode 本地 secret store，不返回 Flutter/CLI，也不随 provider profile 的 Space 同步数据传输。在 Flutter 中通过浏览器授权页或设备码完成交互式登录。CLI 的 `provider-type-list` 会提示需要从图形设置完成授权；TUI 显示认证方式供选择与配置。

授权结果可以带 `pluginData`：一个插件自有的 JSON 对象（例如厂商用户 ID、租户域名），Core 与凭据一起保存在本地 secret store，并在后续 provider hook 中通过 `auth.pluginData` 原样交回；`refresh` 的 payload 也带 `auth`，刷新结果没有给 `pluginData` 时沿用已保存的值。

### 用量与签到

注册可以声明 `usage` 与 `checkin` 两个可选 handler，事件名分别为 `toolpkg_ai_provider_usage` 与 `toolpkg_ai_provider_checkin`。payload 含 `providerId`、`authMethodId`、`endpoint`、`config`（profile 的公开字段，`apiKey` 为 access token 或 profile 密钥）和 `auth`（`authMethodId`、`accountLabel`、`pluginData`）。

`usage` 返回账号额度：`accountKind`（`BALANCE`、`SUBSCRIPTION`、`LOCAL_COMPUTE`、`UNSUPPORTED`）、`status`（`ok`、`unauthorized`、`unsupported`、`error`）、`plan`、`accountLabel`、`balance`、`windows`（`name`、`kind`、`display`、`used`、`remaining`、`limit`、`usedPercent`、`resetsAtMs`、`unit` 等，数字可以是 JSON 字符串）、`consoleUrl`、`error`。设置里的「用量与额度」页对 ToolPkg 供应商按此读取快照，没有声明 `usage` 的插件显示为不支持额度查询。协议为 `TOOLPKG_PLUGIN`，不产生逐 Key 快照。

`checkin` 按厂商的每日签到（签到），返回 `outcome`（`claimed`、`done`、`ineligible`、`inactive`、`captcha`、`failed`、`own_app`）及可选的 `credit`、`streak`、`message`、`until`（毫秒时间戳，到时即使同一天也再问一次）。Core 以北京时间（UTC+8）划分厂商日：`claimed`、`done`、`ineligible`、`captcha`、`own_app` 当天不再询问；`failed` 与 `inactive` 30 分钟后重试，同一天最多 8 次；hook 抛错按 `failed` 记录原因，未知的 `outcome` 也按 `failed` 记录。Core 不解验证码，`captcha` 提示用户在厂商自己的应用里签到。

统计页每张支持签到的供应商卡片显示今日结果，并提供「签到」按钮。顶部的「全部签到」对所有当天未结算的供应商各按一次。每张卡片的「自动签到」开关默认关闭，打开后 Core 在插件注册表就绪 2 分钟后以及之后每 30 分钟检查一次，只对已打开且到期的供应商执行。签到成功后立即重新读取该供应商的额度快照。仅当前设备的供应商在本机保存用量、预算和签到偏好，设备空间的供应商使用共享偏好。

`listModels` 返回的每个模型除 `id`、`name` 外可以声明厂商列表给出的事实：`contextTokens`、`outputTokens`、`capabilities`（`imageInput`、`toolCall`）、`efforts`（`minimal`…`max`，可含 `none`）、`canDisableThinking`、`creditRate`（套餐积分倍率，`0` 表示套餐内免费；数字可以是 `"x0.03"` 这样的字符串）。这些保存在 profile 的 `listed` 里，在 models.dev 不认识该模型时作为上下文窗口、能力、思考档位的来源（思考来源记为 `Listed`）；同步模型时列表里的免费模型显示「免费」徽标，其余按倍率显示「0.03×」。

`usage` 返回 `plan`、`accountLabel`、`status`（`ok` / `unauthorized` / `unsupported` / `error`）、`error`、
`consoleUrl` 和 `windows[]`。每个窗口是插件对一项额度的事实陈述，用量页按同一套规则画所有插件的所有窗口，
插件不描述 UI：

- `name`、`display`、`unit`：名称、插件给的计数文本（如 `"1044.45 / 6000"`）和单位（`credits`、`USD`）。
- `used` / `limit` / `usedPercent`：按数量计时给前两项，Core 算出百分比；只有百分比时直接给 `usedPercent`。
  都没有就是一行文字，不画进度条。
- `balance`：没有总额、只能说剩多少的钱包（预付余额），页面显示「剩余 N」。
- `resetsAtMs` / `resetSecs`：窗口何时重置、周期多长。
- `aside: true`：用完不会停用账号（套餐外积分、按量付费），进度条用中性色。
- `runsOutAtMs` / `runsOut`：重置之前就会失效的一笔积分（各自有到期日的积分包），页面显示
  「N 将于…过期」。
- `kind`（`HOUR_5` / `DAY_1` / `DAY_7` / `MONTH` / `BALANCE` / `TOTAL` / `CUSTOM`）、`model`、
  `spanLabel`、`unlimited`：重置节律与按模型计的窗口。

`checkin` 返回 `outcome`（`claimed` / `done` / `ineligible` / `inactive` / `captcha` / `own_app` / `failed`）、
`credit`、`streak`、`message` 和可选的 `until`（epoch 毫秒）：这个答案到什么时候有效。不给时按北京日
（UTC+8）一天问一次；像 Qoder 那样上午 10 点才开门的活动，插件给 `until` 即可，Core 到点再问。

模型列表、连接检测和对话经 ToolPkg 已注册 handler 执行，不按目录中的 HTTP 操作调用内置协议适配器。handler 配置使用 `config.modelId`、`apiEndpoint` 与 Core 注入的 `apiKey`；API Key 方法沿用 profile 的密钥/key pool，`none` 注入空密钥，OAuth/device-code 在请求时取得 access token 并由 Core 按需刷新。

流式 provider 可通过 `OkHttp3` 请求的 `onIntermediateResult` 接收真实响应头与网络 chunk，并按 OpenAI-compatible SSE 自行解析。取消执行会关闭对应的 HTTP response stream。这个流式入口只接受 Core provider runtime；普通插件 `toolCall` 的中间结果约束仍然有效。

Core 实时转发插件的正文和用量，按请求内的 `index` 分别收集结构化工具调用的参数。插件通过 `toolCall` 上报增量，通过 `toolCallDone` 标记单个调用结束，或通过 `toolCallsDone` 标记已经上报的调用全部结束。插件也可用 `toolCalls` 数组提交完整调用，省略 `index` 的调用使用数组位置作为序号。`sendMessage` 成功返回后，Core 在正文末尾按序号输出完整调用。非空参数必须是 JSON 对象，参数无效时这一批调用返回请求错误。

## 数据来源与更新

- Core 下载 `https://models.dev/api.json`（各服务商的模型）和 `https://models.dev/models.json`
  （各厂商的模型，补充没有服务商列出、但账号可以调用的模型），保存在设备本地的
  `runtime/cache/models_dev/`，不参与 Space 同步。实现见
  `core/crates/runtime/application/src/services/ModelCatalogService.rs`。
- `tools/build_scripts/models_dev_bundle.py` 下载两份目录并校验后，原子更新
  `core/crates/runtime/application/assets/models_dev/catalog.json.gz`。App 和 CLI 的发布构建通过
  公共 Cargo 构建入口自动执行；Web 发布流水线也会刷新。该快照由 `.gitignore` 排除，不提交
  上游目录数据。开发构建入口在快照缺失时自动准备，已有快照的开发检查不要求联网。
  首次直接使用 Cargo 检查或直接打发布包时，先手动运行该 Python 脚本。
- 内置目录是初始默认数据，不作为最终权威。设备上已完成下载的目录优先使用，下载成功后整份
  替换当前目录，重启也继续读取下载版本。内置版本不会写成已下载的缓存，也不会推迟首次更新。
- 启动时在后台检查，运行期间每小时检查一次，已下载目录超过 24 小时会更新。进入模型界面、
  读取配置、添加或列出模型时直接使用当前目录，不等待 models.dev 请求。
- 下载失败保留当前目录，只记诊断日志和 `getModelCatalogStatus.lastError`，不作为模型配置命令
  错误上抛，界面也不显示后台下载失败。30 分钟内不会自动重试；界面「更新」按钮可手动重试
  （`refreshModelCatalog`）。两份目录完整下载、解析和保存成功才替换，失败不会采用半份目录。
- 本地运行的模型不依赖此目录。模型服务商自身的模型列表请求和连接错误仍按原流程处理。
- 没有模型列表接口的服务商（ChatGPT Codex）使用 `core/crates/foundation/model/collects/ModelCatalog.rs`
  里手工维护的固定列表。

上下文窗口以整数 tokens 存储，取值规范至 1～2,147,483,647；超大数值取上限，NaN 取默认 200,000 tokens。
旧配置中的 K tokens 会在配置迁移时按 1 K = 1,000 tokens 换算一次。变成 `null` 的上下文长度和摘要阈值会在解码时恢复为默认 200,000 tokens 和 85%，保留其他模型及供应商字段；无须清空数据或重新配置。

## 识别规则

匹配在 `core/crates/foundation/model/src/ModelsDevCatalog.rs`，按下面顺序查找，先找到的生效：

1. 服务商自己在 models.dev 里的条目。服务商按接口地址对应到 models.dev 的 `api` 字段；
   models.dev 没有记录地址的官方服务商（OpenAI、Anthropic、Google 等）按服务商类型对应，但只限
   接口地址在该厂商自己的服务器上。填了中转或自建地址的服务商没有对应的列表：模型列表只列出
   这个地址 `/models` 返回的模型，模型按第 2 条起的规则识别，也不带厂商的价格。
2. 不分服务商，按去掉 `/` 前缀的小写模型 ID 查找。上下文、能力取多数条目的说法，所以同一个
   模型在任何服务商、中转都能识别。条目的 `canonical_model_id` 也算这个模型的 ID。
3. 去掉 Bedrock 区域前缀、`(档位)` 后缀或 `:标签`。
4. 去掉中转的窗口标记（`[1m]`，窗口按标记计）、`claude-` 前缀或渠道词（`nyro-`）。只有剩下的部分
   是已知且带版本号的模型时才去掉。
5. 版本号的点和横线视为相同，忽略大小写、空格和快照日期（`-20260801`、方舟的 `-261024`）。
6. 去掉括号里的渠道标签（`(WB)`、`【WB】`）。

`-pro-max` 和 `-pro`、`-mini`、`:batch`、`-2507` 等变体不会被当成同一个模型。价格只取对应服务商
自己的条目，不使用其他服务商的价格。

价格查询同样对服务商模型 ID 和官方 `canonical_model_id` 建立规范化哈希索引，统一大小写、
分隔符、版本号写法和末尾快照日期。例如目录里的 `deepseek-v4-1-flash-economy-261017`
也可以用 `DeepSeek V4.1 Flash Economy` 查询，仍然使用该服务商的 economy 报价；`economy`
不会被删除，也不会混用普通 flash 的价格。完整 ID 命中的条目保持原来的优先级。多个条目
规范化后同名且报价不同的，不能仅凭规范化名称选价，仍需完整 ID。

索引随目录解析一次性建立。每次查询只规范化当前名称并查哈希表，工作量随名称长度增长，
不扫描全量目录，也不逐段缩短名称猜型号。服务商地址未对应到目录时，即使全局能识别该模型，
也不会把某个其他服务商的报价当成当前服务商的价格。例如这个 economy ID 同时收录于
火山引擎和 BytePlus，两者有各自的价格。

## 用户设置与目录的关系

- 模型配置里的 `*Override` 字段只保存用户改过的值，按字段区分。没改过的字段在读取时按目录计算，
  所以目录更新后，已添加模型里用户没改过的字段会跟着更新。
- 保存时，和目录值相同的字段不会记为用户设置。上下文按整千 token 比较，因为设置页按整千显示，存储值仍是精确 token。
- 目录识别不了的模型，使用添加时服务商列表自带的信息（目前只有 OpenRouter 提供），再使用默认值。
- 本机安装的本地模型不参与识别，按本地运行配置描述。

官方时段倍率与固定模型、TTS 音色一样，在 `core/crates/foundation/model/collects/ModelCatalog.rs` 声明目录数据。通用解析器按供应商、官方端点、模型、时区、星期和除外日期匹配，并复用自定义时段的计算逻辑。价格继续取 models.dev，目录时段不会写入用户配置。DeepSeek 的声明覆盖北京时间工作日 09:00–12:00、14:00–18:00 的 2 倍规则及 2026–2027 年中国节假日，具体依据见目录数据旁的官方链接。

## 思考档位

- 模型能怎么思考取自 models.dev 条目的 `reasoning` 和 `reasoning_options`：一个开关、若干 effort
  档位、一个 token 预算，或者都没有（总是思考，不能调）。这些按服务商（托管方）记录，所以先取
  服务商自己的条目，再取多数条目的说法；厂商目录（`models.json`）不记录思考控制。
- 档位怎么写进请求由接口协议决定，写在 `core/crates/provider/services/src/chat/llmprovider/ThinkingDialect.rs`：
  OpenAI Chat 的 `reasoning_effort`、Responses 的 `reasoning.effort`、Anthropic 的预算或
  adaptive 加 `output_config.effort`、Gemini 的 `thinkingLevel`/`thinkingBudget`、DeepSeek 等的
  `thinking.type`、通义和硅基流动的 `enable_thinking`/`thinking_budget`、OpenRouter 的 `reasoning`。
  协议写不出的控制不提供档位；一个模型同时有 effort 和预算时，Anthropic 和通义用预算，其他用 effort。
- 档位统一成 `off`、`enabled`、`minimal`、`low`、`medium`、`high`、`xhigh`、`max`，界面在各种语言下都
  显示这些写法。预算档位按 2k/8k/16k/32k token 换算并限制在目录给的范围内，范围上限超过 32k 时
  再加一个 `max`。
- 档位按模型保存（`ModelProfile.thinkingLevel`）。没设置过的模型沿用最近一次在任意模型上设置的
  档位，换成这个模型最接近的一档：先保持开或关，再取强度最接近的，一样近取更强的；从没设置过
  时为 `off`。存的档位后来不再提供时按同样规则换算。
- 目录没有或说得不对的模型，用户可以自己描述（`ModelProfile.thinkingOverride`），描述整体替换
  目录的说法。本机运行的本地模型由内置运行时处理，每个模型都可开关思考。

## 模型连接检测结果

模型设置中的单模型检测和批量检测会在每个模型完成时，由 Rust Core 保存最后一次结果。
保存内容包括整体通过状态、聊天／工具调用／图片／音频／视频各项结果，以及未能启动检测的错误。
关闭供应商弹窗或重启应用后，列表会重新读取结果，恢复通过、失败、受限状态和错误详情。排队和检测中的状态
只存在于当前页面；停止批量检测时，未开始的模型重新显示上一次已完成的结果。

批量检测最多同时测试 32 个模型，待测模型不足 32 个时按实际数量执行。每个模型内部的聊天、
工具调用和媒体检查依次执行；完成一个模型后，立即开始下一个排队的模型。

单模型和批量检测共用独立的输出预算：每个探测请求设置 1,024 token 上限，替换模型配置中的输出
长度参数，采样等其他参数仍沿用模型设置。该预算只用于检测，不写回模型配置。各协议使用其对应
的输出长度字段；ChatGPT Codex 接口不接受这些字段，由已有适配器移除。

HTTP 402（额度或请求预算不足）和 HTTP 429（限流或上游冷却）显示为黄色的「检测受限」，批量
统计单独计数；原始错误仍可查看和复制。受限项不用于关闭模型能力开关，通过的检查和其他已完成
检查仍正常应用。已保存的旧结果也在读取时按相同规则显示。

结果通过 `CoreNodeStateStore` 原子写入
`runtime/diagnostics/model_connection_tests.preferences.json`，归当前 CoreNode 所有，不参与 Space
同步。使用远程 Core 的客户端读取该 Core 的记录，因此结果对应实际发起请求的节点。该文件属于
持久化诊断状态，不放入临时缓存目录。

记录按供应商 ID 和模型 ID 区分，每个模型只保存最新一次结果。连接设置的 SHA-256 摘要用于检查
结果是否仍适用：供应商类型、接口地址、密钥及密钥池启用情况、自定义请求头、限流、模型请求参数
和本地推理配置变化后，旧结果不再显示。摘要不保存密钥原文，密钥使用次数和轮换位置不影响结果。
检测后自动应用的能力开关、显示名称、价格和摘要设置不使刚完成的检测失效。删除供应商或模型时
一并删除对应记录。此前仅留在弹窗内存里的结果需要重新检测一次才能保存。

## 命令行

```text
operit2 model provider-type-list
operit2 model catalog-status
operit2 model catalog-refresh
operit2 model thinking <provider-id> <model-id> [off|enabled|minimal|low|medium|high|xhigh|max]
```

`provider-model-available-list` 的输出会列出每个模型识别成的目录模型。
