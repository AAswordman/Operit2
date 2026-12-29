# MOSS 扩展与记忆视图

[架构](moss-architecture.md) · [记忆](moss-memory.md) · [设备设置](moss-node-settings.md) · [设备工具](../plugins/docs/DEVICE_TOOLS.md)

## 从手机使用电脑上的资料

1. 在放有笔记的电脑打开 MOSS 侧栏「扩展」。用「本机导入 MCP」接入服务。可用仓库的 [Markdown 查询示例](../plugins/packages/examples/moss_markdown_memory/) 连接一个明确选定的笔记目录。命令型服务属于安装它的设备。已有 HTTP 服务可以使用 Streamable HTTP，凭据和地址只在部署端配置。
2. 在电脑的「自定义记忆库」里选择对应的本机 MCP 服务并启用。手机和电脑加入同一 Space 并建立直接连接后，就能按已有的 Space 角色调用这项操作。部署端只需绑定一次服务，新加入的普通成员无需逐台登记。
3. 在手机启用同一项，保留「本机不提供」。指定电脑，或选「自动选择设备」检查同一空间里提供此项服务的设备。资料库有不同内容时建议固定来源。
4. 点「保存选择」，在「只读试用」中点「检查设备」，再输入「杭州」点「查询」。结果附带来源设备和实际方法。也可以在 MOSS 主对话明确要求查扩展，例如「从我的 Markdown 记忆库找杭州旅行的茶馆」。结果会进入本轮模型上下文，回复与历史沿用当前会话的保存、同步设置。
5. 在部署设备停用该项，即停止经此扩展接收新查询。在发起设备停用，停止该设备的扩展查询。已经提交的外部请求可能继续运行。普通工作区、全局 MCP 服务、ToolPkg 自有 API、已授予的独立权限和已有任务各有自己的开关。

「检查设备」会校验实际服务的工具清单，可能启动已绑定的本机服务。探测不携带查询内容。实际请求只提交给一个选中的服务。不要把服务令牌、私人链接或其他设备的本机路径写进对话。

## 在无桌面的服务器绑定服务

在已配对的服务器本机运行 `operit2 cli extension moss help` 查看命令。以下示例使用已通过 MCP 管理命令注册的本机服务 `moss-markdown-memory`。已有绑定的服务可供同一 Space 中的新设备使用。仅在指定提供服务的设备时才需要复制节点 ID。

```sh
operit2 cli --json extension moss devices
operit2 cli extension moss inspect
operit2 cli extension moss configure moss-memory on auto moss-markdown-memory --yes
operit2 cli extension moss probe moss-memory
operit2 cli extension moss query moss-memory 西湖
```

`configure` 的最后两项配置分别为目标（`auto` 或完整设备 ID）、本机服务（MCP 注册名或 `-`）。仅作为查询端时，本机服务写 `-`。使用 `configure moss-memory off auto - --yes` 可取消此项绑定。`devices` 返回当前空间可执行扩展的设备，含离线状态。它不修改任务偏好、Space 成员或审批策略。

## 分开检查安装、授权和使用

`operit2 cli --json extension moss explain <id>` 可检查原生模块、操作 ID、`library:资料库名`、`group:组合名` 或 `toolpkg:完整包名`。查看说明不会探测服务或发送业务查询。全局的工具事件钩子、权限钩子、模型提供者与工作区聊天正文回调有各自的影响范围。工具发现按本轮模型能力、注册、权限与工具列表检查，不依赖调度工具是否可见。

需要区分同一种服务背后的多份笔记时，见 [多库授权与覆盖范围](moss-libraries.md)。本机模块使用 `module <id> on|off --yes`，学习使用 `learning personal|projects on|off --yes`。关注、来源撤回和试算见 [长期关注](moss-lifecycle.md)。

## 哪些能力可替换

| 模块 | 可以做什么 | 停用后的行为 |
| --- | --- | --- |
| 个人记忆 | 使用长期笔记，可单独暂停偏好学习 | 停用后仍保留人设、称呼、相处偏好、浏览器归属和手动编辑。项目学习默认跟随来源，也可独立授权 |
| 项目与经验 | 使用项目、经验、技能 | 独立控制这些目录的上下文及模型条目访问 |
| 情景回忆 | 从可核对的用户原话找回相关主题，明确回顾时可跨越摘要 | 停止自动召回和手动 `recall`，保留历史管理 |
| 长期关注 | 记录暂缓理由、条件和同一配置的新证据 | 不再向模型开放，允许本机查看、取消和清除。默认不发送通知 |
| 时间感 | 由相邻用户发言判断较长间隔和跨日 | 停止注入时间差 |
| 重逢时的关心 | 根据过去交互间隔，在久别后的开放式问候中允许一次回顾建议 | 默认关闭。没有定时唤醒、自动发信或新增模型请求 |
| 形象与动作 | 展示本机的形象和动作 | 暂停展示，保留素材、草稿和编辑入口 |
| 对话创作 | 使用配置的图片、视频与形象预览工具 | 停止提供 MOSS 媒体生成工具，不影响普通对话和手动形象编辑 |
| 浏览器操作 | 在本机 MOSS 发起浏览器工具调用 | 不再发起新操作，原会话与手动窗口继续存在 |
| 设备 Agent | 查看 Codex 历史和连接窗口 | 本机不再接受新的历史和连接请求，已有窗口需要单独断开 |
| 记忆视图 | 在记忆页点标题切换星图、黄金树、简洁列表和已启用的 ToolPkg 视图 | 切换不改记忆，不重置黄金树里程碑 |

默认个人记忆的数据源、项目记录和情景检索见 [MossMemoryProviders](../core/crates/runtime/application/src/services/MossMemoryProviders.rs)。前两个使用现有条目和版本，情景回忆按需读取已选消息版本，无新数据库。外部记忆提供者按本次请求查询，拥有自己的数据、索引和保留规则。它们不能仅凭查询回执修改 MOSS 的长期记忆。忘记一条本机笔记不会删除独立服务上的数据。

### 插件开发者

- **记忆提供者**可在自有 MCP 服务中声明 `moss_recall`，只接受一个必填字符串 `query`，查询限 1–200 字。返回可读文本或带来源的简短结果。在服务端绑定「自定义记忆库」后，其他设备可以直接指定它作为来源。不会自动转发整段会话。
- **记忆视图**通过 ToolPkg 2 的 `registerUiRoute` 和 `registerNavigationEntry` 注册 `moss_memory_view`。用户选中后只挂载该包的该入口。输入是 `locale`、`total` 和 `landscape`，例如 `{"projects":{"count":3,"last":1798300800000}}`。只统计已确认、有效、无冲突且未暂停的条目，按类别汇总后再做列表分页。视图不会通过此入口取得正文、草稿、原始证据或会话标识。包被禁用时显示重新选择入口。见 [记忆年轮示例](../plugins/packages/examples/moss_memory_rings/)。
- **交互建议**见 [积温扩展](../plugins/packages/external/moss_jiwen/)，使用 [Jiwen](https://github.com/ClaraShafiq/jiwen) 的状态演化。0.2.0 通过 `Tools.Chat.mossUserTimes()` 只取最多两个已接受发言的时间戳。权限来自启用的插件身份、`moss_inputs: ["user_times"]` 声明、当前 MOSS 对话和本机时间感开关。
- **独立档案**见 [页边双人书房](../plugins/packages/external/moss_margins/)。模型单独阅读指定片段，待读者回应后才公开双方观点。跨书比较只使用点名的已展开批注。修理铺只按玩家选择推进。两类档案使用独立文件和集合，默认本机，可在明确选择后存入 Space。声明 `moss_inputs: []` 表明不需要 MOSS 历史。
- **离线复盘**见 [方法簿示例](../plugins/packages/examples/moss_methods/)。它按场景存放做法、交付事实、评价和用户选择，只对双方都有完整测量的相同样本打分。临时选择随本轮结束。这个示例需要单独导入，不依赖模型或网络。
- **权限范围**。声明了 `moss_inputs` 的包不能通过 `getMessages` 或 `getMessagesRange` 获取 `moss-main` 正文。未声明的既有插件沿用原契约。该声明只约束这些入口，不构成对文件系统、模型调用、其他插件接口或全局工具事件的统一隔离。

## 支持的项目

选型参考 [AI Companion Atlas](https://www.ailover-atlas.com/?filter=editor-pick#taxonomy)。连接器使用部署端已安装的服务。项目列表和可用操作不同，服务端需要提供下列工具和相应参数。服务端配置、资源消耗和数据去留由用户选择的部署方式决定。

| 项目 | 入口 | 首版范围 |
| --- | --- | --- |
| [Ombre Brain](https://github.com/P0luz/Ombre-Brain) | `breath_search` | 关键词召回。原项目的归档保留原始文件 |
| [Aelios](https://github.com/Aelios-project/Aelios) | `recall` | 把关键词发往已配置的 Cloudflare 服务 |
| [机的独立工作室](https://github.com/Maymay05072/Machine-studio) | `list_projects`、`search` | 项目目录和技术笔记 |
| [共同日记](https://github.com/YUNSHENG613/shared-diary-mcp) | `read_recent`、`get_unread_replies` | 指定参与者可见的日记和回复 |
| [共读室](https://github.com/meowmana/coread) | `list_books`、`get_toc`、`list_highlights` | 书架、章节、划线。后两项使用书籍编号 |
| [Phosphene](https://github.com/3lmglow/Phosphene) | `get_overview` | 挑战、积分和队列概览 |
| [Open Watch Cinema](https://github.com/wynsyl1014/open-watch-cinema) | `cinema_manage` | 固定查询 `list_rooms`。可用[影院适配器](../plugins/packages/examples/moss_cinema_rooms/)只开放房间查询，使用原版 MCP 时需启用管理工具 |
| [Stack-chan](https://github.com/migratorywhale/stackchan-mcp) | `stackchan_status`、`stackchan_sense` | 连接状态和环境传感器 |
| [Cove Sensory](https://github.com/moonlin1213/cove-sensory-mcp) | `sensory_status` | 仅检查媒体处理能力，不上传媒体 |
| [Ghost Vessel](https://github.com/ghdtjrtka/ghost-vessel/blob/main/docs/PRESET_FORMAT.md) | 形象面板 | 选择有权使用的预设视频或图片，映射动作并预览确认。不会执行预设脚本或导入人设 |
| [Time Anchor](https://github.com/See-Sol-Lab/ai-companion-time-anchor) | 原生时间感 | 借鉴真实间隔的交互设计，根据 MOSS 消息时间计算，不安装桌面客户端 Hook |

### 一起看电影

在实际放映影片的电脑上打开影院，在片库导入影片，试播后确认可播放并开启房间。在这台设备上绑定 `open-watch-cinema`。同一空间的其他设备启用此扩展，选「本机不提供」，再选择放映设备即可查询。影院已连接但还没有开房时，空片库提示是正常结果。桌面端和服务器分别维护片库，有多个影院时，自动选择不会汇总不同设备的房间。

[桌面与无头节点接入](../plugins/packages/examples/moss_cinema_rooms/README.md) 复用原项目的 MCP 协议、放映室与观影会话。在 MOSS 中查询只读取当前放映和最近结束的场次。开关房间、同步播放和发送消息不在这一操作的范围内。

## 调用约定

[扩展配置](../core/crates/runtime/application/src/services/MossExtensions.rs) 使用当前身份的 `runtime/moss/extensions.json`。本机面板调用 `manageMossNodeSettings`，传入 `kind=extensions` 和本机 `nodeId`。配置以原子写入保存；连接器名与工具名由 [目录](../core/crates/runtime/application/src/services/MossExtensionCatalog.rs) 定义。

| action | 其余参数 |
| --- | --- |
| `inspect` | 模块、学习范围、本机 MCP 注册名、空间内可执行扩展的设备、连接器、资料库、组合和修订号 |
| `explain` | `id`。返回当前身份的本机设置和状态来源 |
| `set_learning` | `source`、`mode`、`expectedRevision`。项目学习可选 `linked` |
| `set_library_group` | `id`、`libraries`、`expectedRevision`。空列表移除组合 |
| `search_libraries` | `libraries`、`input`、`expectedRevision`。本次授权的资料范围 |
| `set_module` | `id`、`enabled`、`expectedRevision` |
| `set_connector` | `id`、`enabled`、`target`、`server`、`expectedRevision` |
| `probe` | `id`、`expectedRevision` |
| `run` | `id`、`input`、`expectedRevision` |
| `set_visual` | `previous`、`visual`。插件身份为 `toolpkg:` 加包 ID 与入口 ID 的 JSON 二元组 |

模型只见已启用目录，通过前台 `query_moss_extension` 传入 `id` 与可选 `input`。请求由 Core 限定工具、目标、参数和调用方式。连接器里的读取功能保留通用 MCP 执行器的 WRITE 权限级别，仍可能要求授权。

执行归属由 Core 在调用 MCP 前确定。主对话保留当前 MOSS 回合。面板试查和独立 CLI 使用本机节点作为来源，跨设备请求使用认证连接上的来源节点。每个来源有独立的包执行归属，不借用其他对话，也不把发起设备的工作目录交给服务。普通聊天和插件不能用查询参数指定来源。检查设备只验证连接和工具签名，联调还要实际试查一条只有目标设备才有的记录。

跨端遵循 [MossExtensionQueries](../core/crates/runtime/application/src/services/MossExtensionQueries.rs)。候选按本机、跳数和设备标识安排，最多四个并发探测。自动模式选择先确认可用的节点，指定目标不会换端。跨端用已认证的 DeviceTools 来源，核对两端成员、现有 Space 角色、调用标识和版本。面板与主对话共用空间目录，均不读取任务的 `deployment.json`。首版复用节点设置的受信入口，[接收端](../core/crates/tool/services/src/tools/DeviceTools.rs) 会拒绝由另一台 Core 转发的设置请求。只有多跳路由的成员可能在协作列表可见而无法提供扩展。部署端单独检查 MCP 配置和实时工具签名。探测与执行之间配置改变、结果无法确认或执行中断都不会自动重发。

### 检查服务状态

在扩展中心点击「检查设备」只检查连接和工具清单。自动选择且已选「本机不提供」时，本机会作为查询端，面板保留其他设备的可用状态和错误。指定本机或者绑定本机服务后仍能看到本机问题。「查询」会重新发现服务并清除上次检查的提示。用仅存在于目标设备的关键词试查，核对返回的设备、方法和正文。

同一台机器可同时运行多个独立的 stdio 服务。服务完成一次请求后退出时，带正确 ID 的完整末条响应仍可使用，包括没有换行符的末行。仅返回工具清单就退出的服务无法执行查询。中断、响应 ID 不匹配或 JSON 不完整时，请检查服务日志。同一次查询不会自动重发。

### 本地服务的启动检查

本机 stdio 服务在返回最后一页工具清单后，还需在原启动时限内接收一次 `ping` 并回送同一 ID 的 JSON-RPC 应答。该请求不包含查询内容，也不会调用业务工具。返回方法不支持的 JSON-RPC 错误也可确认通道仍然可用。静默忽略 `ping` 的脚本会启动超时。实现时可参考 [Markdown 服务](../plugins/packages/examples/moss_markdown_memory/server.py)。已就绪的进程复用原会话，HTTP 服务握手不变。

## 验收场景

1. 手机只开启自定义记忆库，电脑绑定本机示例 MCP。指定电脑检索，验证只收到一次业务请求，普通聊天与手机的插件安装状态不变。
2. 两台主机分别提供不同资料。关闭其中一台服务，检查结果显示设备名。固定到离线设备时不改派。执行中移出空间或修改配置，旧回执不能被当作新绑定的结果。
3. 关闭个人记忆后发消息，再开启并运行整理；核实停用期间的发言没有被追学。项目及情景开关分别验证。普通聊天共享范围保持原设置。
4. 依次查看星图、黄金树、简洁列表和年轮视图。切换后重进当前身份，检查选择持久化。停用视图包后能重新选择，原记录与版本不变。
5. 导入动作包时保留原形象。试播后只确认选中动作，已有草稿不能被另一窗口的批量导入覆盖。
6. 两台设备按默认角色加入同一空间，保持任务设备偏好为空。在提供端绑定「一起看电影」，手机选「本机不提供」，分别使用自动和指定设备。探测不发业务请求，查询各调用一次 `cinema_manage(list_rooms)`。服务停用或角色受限后再次查询应失败。
7. 用 [多进程回放脚本](../tools/testing/moss_stdio_replay.py) 在临时身份启动 18 个服务。全部就绪后业务日志应为空。停用首个服务，查询末个服务，重新启动首个服务并查询，核对只有目标服务收到对应次数的请求。
