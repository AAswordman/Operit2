# MOSS 架构与开发入口

[按功能找代码](#features) · [消息与任务](#turn) · [控制与 ASK](#control) · [设备选路](#placement) · [存储和同步](#storage) · [扩展方法](#extend) · [排障](#diagnosis)

本文说明 MOSS 的实现与验收入口。下文的时序和数值来自源码，具体表现以目标平台的实测为准。

## 1. 先分清谁负责什么

假设手机发起一项后台任务，需要运行一个只有 Linux 安装的转换程序。手机负责保存任务、调用对话选定的模型、接收补充要求。Linux 负责启动程序并返回执行结果。如果用户在另一台设备打开成果，客户端按文件回执寻找保存该版本的节点。**查进度找任务管理设备，继续进程找原会话，打开文件找交付来源。**

| 角色 | 识别依据 | 负责的事 |
| --- | --- | --- |
| 当前对话端 | 当前身份的 CoreNode、固定会话 `moss-main` | 接受消息、选择对话模型、显示本地副本。仅本机部署也能进入主对话，使用云模型仍需供应商可达 |
| 任务管理端 | 任务回执的 `worker` | 保存本次任务、分配步骤、处理暂停与追加、提交摘要。带对话模型的新即时任务与计划通常由发起端管理 |
| 模型调用方 | 任务保存的模型绑定、发起请求的 Core | 按 `providerId` 与 `modelId` 解析配置。模型实际运行位置由供应商配置决定 |
| 工具执行端 | 解析后的 `toolNode`、工具 `node_id`、资源句柄 | 核实权限并调用 Host。`terminalNode` 只描述最近取得回执的终端设备 |
| 定时与自动整理端 | `CoreNodeBindingStore` 中 `moss-main` 的 Binding | `ownsMoss` 核对后执行定时任务与自动记忆整理。适合常在线节点 |
| 产出来源 | `host.moss.artifacts.items[]` 内部的 `worker`、`artifactId`、`version` | 核对该版本对应的文件。汇总计划可以同时引用多个来源 |

同一设备可承担多个角色。协作设备选择、Space 成员关系、执行权限、定时设备绑定分别管理。选择「仅本机」会收窄任务与常规工具的候选范围。跨设备扩展单独使用该服务的目标设置。调整任务范围不会自动移出 Space 或删除已经同步的副本。

## 2. 调用方向与代码边界

```mermaid
flowchart TB
    UI["Flutter 主对话、侧栏和任务面板"] -->|Core 代理| API["ChatServiceCore / OperitApplication"]
    API --> Chat["MessageProcessingDelegate · 前台轮次"]
    API -->|任务与记忆管理| Runtime["Runtime · 调度、记忆、设备目录"]
    Chat --> AI["EnhancedAIService · 上下文、模型和工具批次"]
    AI --> Tools["ToolExecutionManager / AIToolHandler"]
    Tools -->|ToolRuntimeSupport| Runtime
    Runtime -->|后台请求| AI
    Tools -->|本机执行| Host["本地 Host"]
    Runtime -->|已选且可执行| Link["Link · 定向请求与回执"]
    Link --> Peer["目标 Core 校验后调用其 Host"]
    Runtime --> Private["本机任务、执行记录、成长 Git"]
    Runtime --> Shared["可同步的消息、任务摘要与记忆"]
    Shared <--> Space["Space · 成员副本同步"]
    Shared -->|消息和任务流| UI
```

图中箭头表示运行时调用或数据流。编译依赖以 [Core crate 边界](../core/CRATE_BOUNDARIES.md) 为准。`operit-runtime` 组装具体实现，`operit-providers` 与 `operit-tools` 通过各自定义的 trait 请求上层能力，避免反向依赖 Runtime。

| 层 | 代码入口 | 改动原则 |
| --- | --- | --- |
| Flutter | [MOSS 功能目录](../apps/flutter/app/lib/ui/features/moss/)、[ChatViewModel](../apps/flutter/app/lib/ui/features/chat/viewmodel/ChatViewModel.dart) | 渲染、交互、临时草稿和状态订阅。文件、网络、执行权限交给 Core |
| 应用入口 | [ChatServiceCore](../core/crates/runtime/application/src/services/ChatServiceCore.rs)、[OperitApplication](../core/crates/runtime/application/src/core/application/OperitApplication.rs) | 暴露对话及管理接口，启动时绑定同一个 `Workers`。修改对外方法时区分 Core 代理和 [节点路由宏](../core/crates/node/route-macros/README.md) |
| 模型与上下文 | [Provider 聊天目录](../core/crates/provider/services/src/chat/)、[MossContext](../core/crates/runtime/application/src/core/chat/MossContext.rs) | 历史投影、工具声明、请求预算、模型轮次、终止条件及计量 |
| 工具 | [ToolExecutionManager](../core/crates/tool/services/src/ToolExecutionManager.rs)、[AIToolHandler](../core/crates/tool/services/src/tools/AIToolHandler.rs)、[ToolRegistration](../core/crates/tool/services/src/tools/ToolRegistration.rs) | 解析、预检、权限、并发执行、结构化结果。工具侧的 [ToolRuntimeSupport](../core/crates/tool/services/src/runtime_support.rs) 在 [RuntimeToolSupport](../core/crates/runtime/application/src/services/ToolRuntimeSupportService.rs) 中实现 |
| 持久化与设备 | [运行时服务](../core/crates/runtime/application/src/services/)、[存储布局](../core/crates/foundation/host-contract/src/RuntimeStorageLayout.rs)、[Host 实现](../hosts/) | Core 管理任务事实和同步投影。平台实现负责文件系统、终端、窗口和设备特有资源 |

<a id="features"></a>

## 3. 按功能找代码

个人记忆、项目经验、情景召回、长期关注、时间感、重逢提示和形象展示可按本机身份选择。主对话、消息事实、身份、任务归属、权限和编辑能力保留在 Core。[MossExtensions](../core/crates/runtime/application/src/services/MossExtensions.rs) 在当前身份的 `runtime/moss/extensions.json` 保存模块、视图、部署选择和绑定名。面板复用 `manageMossNodeSettings`，模型通过前台 `query_moss_extension` 查询。扩展的面板、主对话与多库检索均使用 `moss_extension_routes` 读取 Space 目录。只有目标匹配的 `moss_node_settings` 扩展请求使用该路由，普通设备工具仍服从本机任务范围。跨端调用走 DeviceTools 的来源校验，候选、探测、操作修订和结果核对见 [MossExtensionQueries](../core/crates/runtime/application/src/services/MossExtensionQueries.rs)。详见 [扩展与记忆视图](moss-extensions.md)。

[长期关注与分来源学习](moss-lifecycle.md) 保存显式决定、可核对的证据和个人偏好与项目经验各自的学习边界。[多库查询](moss-libraries.md) 分开处理资料库、服务实现与执行设备。运行时通过当前身份的授权组合并行查询，每库只把搜索词交给一个通过验证的目标，逐库报告覆盖范围。

连接器的探测与执行分开。面板和独立 CLI 可在没有聊天回合时试查。[MossExtensionTools](../core/crates/runtime/application/src/services/MossExtensionTools.rs) 将这类请求的执行归属绑定到认证来源节点，不创建聊天或继承工作目录。前台 MOSS 模型查询沿用当前回合。两者共用工具权限和包执行器，由部署设备核对服务和工具定义。

本机 stdio 服务由 [MCPBridge](../core/crates/tool/services/src/tools/mcp_runtime/plugins/MCPBridge.rs) 跟踪会话。首次启动在最后一页工具清单之后用一次 `ping` 核实进程仍能应答，计入原有启动时限。复用服务时检查进程状态，管道写入失败也会撤销就绪状态。子进程可以在发完最后一条业务响应后立即退出。读取端检查已收数据，MOSS 在接纳结果前核对响应 ID、同一个会话、工具定义、配置修订和权限。替换或取消会话会使旧回执失效。服务退出后，下一次用户主动查询可以启动新进程，不会重发上一次请求。

[影院接入](../plugins/packages/examples/moss_cinema_rooms/README.md) 在提供端以 MCP 进程运行。桌面入口让影院进程与 MCP 会话一起退出，独立服务入口连接同机的常驻影院。两者共用同一套房间摘要逻辑。跨设备只开放既有目录中的 `cinema_manage(list_rooms)`，由原项目负责片库、放映进度和房间历史。切换提供设备不会搬运影片或转移播放控制权。

[原生 Host 的进程管道](../hosts/common/managed_runtime_pipes.rs) 共享读取线程，按管道轮转读 stdout 和 stderr。每条流独立缓存未结束的行，退出时排空末尾数据。等待排空超时会报告错误。Windows 启动独立网关时隔离启动器的标准管道，调用方无需等网关退出才能收齐启动输出。

[BoundMcpInvocation](../core/crates/tool/services/src/tools/BoundMcpInvocation.rs) 将一次调用交给绑定的 MCP 执行器。普通聊天的工具注册表保持原样，生命周期钩子、权限检查和前台等待仍由 `AIToolHandler` 负责。没有聊天的试查只在本次请求和执行任务之间保留回执，`package_wait` 无法列出或领取它，也不会把设备 ID 当成 ToolPkg 身份。可用[独立 CLI 验证脚本](../plugins/packages/examples/moss_markdown_memory/test_cli_linux.sh)检查真实回执和停用行为。

接收端已在 `DeviceToolService::open` 建立原生调用上下文。只有该上下文的来源和扩展请求的认证来源相同，且没有聊天回合或插件执行身份，才进入设备试查。调用 MCP 时不传入设备通道的路由状态。已启用的全局工具生命周期钩子仍按现有契约观察工具参数和结果，启停记忆视图不会改变这些权限。

表中的方法名可直接用 `rg -n` 定位。`chatRuntimeHolderMain` 是 Flutter 侧常用的对话接口。头像相关方法在 `OperitApplication`。

| 功能 | Flutter 入口 | Core 接口和主要实现 | 专项说明 |
| --- | --- | --- | --- |
| 页面、侧栏、欢迎页 | [MossScreen](../apps/flutter/app/lib/ui/features/moss/MossScreen.dart)、[MossSidebar](../apps/flutter/app/lib/ui/features/moss/MossSidebar.dart)、[MossOnboarding](../apps/flutter/app/lib/ui/features/moss/MossOnboarding.dart) | `ensureMossConversation`、[MossDeployment](../core/crates/runtime/application/src/services/MossDeployment.rs)、[MossNodeSettings](../core/crates/runtime/application/src/services/MossNodeSettings.rs) | [节点设置与布局](moss-node-settings.md) |
| 主对话与插话 | [MossConversation](../apps/flutter/app/lib/ui/features/moss/MossConversation.dart)、[ChatScreenContent](../apps/flutter/app/lib/ui/features/chat/components/ChatScreenContent.dart) | `submitMossMessage`、[MessageProcessingDelegate](../core/crates/runtime/application/src/services/core/MessageProcessingDelegate.rs)、[MossForeground](../core/crates/runtime/application/src/services/MossForeground.rs) | [上下文](moss-context.md) |
| 后台、定时、计划 | [MossScheduleDialog](../apps/flutter/app/lib/ui/features/moss/MossScheduleDialog.dart)、[MossTaskReceipt](../apps/flutter/app/lib/ui/features/moss/MossTaskReceipt.dart) | `mossTasksFlow`、`manageMossSchedules`、[MossScheduleService](../core/crates/runtime/application/src/services/MossScheduleService.rs)、[MossOrchestration](../core/crates/runtime/application/src/services/MossOrchestration.rs) | [执行策略](moss-execution-policy.md) |
| ASK、审批、追问 | [MossAskPanel](../apps/flutter/app/lib/ui/features/moss/MossAskPanel.dart)、[MossReceiptLink](../apps/flutter/app/lib/ui/features/moss/MossReceiptLink.dart) | [MossTaskControl](../core/crates/runtime/application/src/services/MossTaskControl.rs)、[MossTaskFollowUp](../core/crates/runtime/application/src/services/core/MossTaskFollowUp.rs)、[MossTaskFeedback](../core/crates/provider/services/src/chat/MossTaskFeedback.rs) | [任务控制](#control) |
| 工具、文件、终端 | [MossRequestEvidence](../apps/flutter/app/lib/ui/features/moss/MossRequestEvidence.dart) | [MossExecution](../core/crates/tool/services/src/MossExecution.rs)、[DeviceTools](../core/crates/tool/services/src/tools/DeviceTools.rs)、[终端路由](../core/crates/tool/services/src/tools/defaultTool/standard/StandardTerminalTools.routing.rs) | [文件与终端](moss-file-terminal-tools.md) |
| 成果、消息卡片、预览 | [MossResultCards](../apps/flutter/app/lib/ui/features/moss/MossResultCards.dart)、[MossDeliveries](../apps/flutter/app/lib/ui/features/moss/MossDeliveries.dart)、[MossFileViewer](../apps/flutter/app/lib/ui/features/moss/MossFileViewer.dart) | [MossArtifacts](../core/crates/runtime/application/src/services/MossArtifacts.rs)、[MossArtifactCover](../core/crates/runtime/application/src/services/MossArtifactCover.rs)，`deliveries` 和 `delivery_preview` 通过 `manageMossNodeSettings` | [成果协议](moss-results.md) |
| 浏览器与扩展 | [MossSidebarBrowser](../apps/flutter/app/lib/ui/features/moss/MossSidebarBrowser.dart)、[MossBrowser](../apps/flutter/app/lib/ui/features/moss/MossBrowser.dart) | [MossBrowserTool](../core/crates/tool/services/src/tools/MossBrowserTool.rs) 的 `operate_moss_browser`、[浏览器偏好与表现](../core/crates/runtime/application/src/services/MossMemoryRouting.rs)、[Linux 会话](../tools/runtime/linux/moss-browser-session.sh) | [Chrome 扩展](../apps/chrome/moss/README.md) |
| 记忆、相处方式、成长 | [MossMemoryPage](../apps/flutter/app/lib/ui/features/moss/MossMemoryPage.dart)、[MossMemoryTree](../apps/flutter/app/lib/ui/features/moss/MossMemoryTree.dart)、[MossGrowthPage](../apps/flutter/app/lib/ui/features/moss/MossGrowthPage.dart) | `manageMossMemory`、[MossMemoryService](../core/crates/runtime/application/src/services/MossMemoryService.rs)、[MossMemoryLearning](../core/crates/runtime/application/src/services/MossMemoryLearning.rs)、[MossGrowth](../core/crates/runtime/application/src/services/MossGrowth.rs) | [记忆与成长](moss-memory.md) |
| 形象、动作、生成媒体 | [MossDashboard](../apps/flutter/app/lib/ui/features/moss/MossDashboard.dart)、[MossAvatar](../apps/flutter/app/lib/ui/features/moss/MossAvatar.dart) | `mossAvatar`、`mossAvatarBytes`、`importMossAvatar` 和 [MossAvatar.rs](../core/crates/runtime/application/src/services/MossAvatar.rs) | [媒体与确认](moss-results.md) |
| 设备 Agent | [MossCodex](../apps/flutter/app/lib/ui/features/moss/MossCodex.dart)、[MossCodexData](../apps/flutter/app/lib/ui/features/moss/MossCodexData.dart) | `manageMossNodeSettings` 的 `codex_history`、[MossCodexHistory](../core/crates/runtime/application/src/services/MossCodexHistory.rs) | [Codex 历史与窗口](moss-codex-history.md) |
| 外部委派 | [MossExternalTask](../apps/flutter/app/lib/ui/features/moss/MossExternalTask.dart) | [MossExternalTask.rs](../core/crates/runtime/application/src/services/MossExternalTask.rs) 和 [A2A 工具](../core/crates/tool/services/src/tools/a2a/) | [外部 Agent](moss-external-agents.md) |
| 上下文管理与计量 | [MossUsagePanel](../apps/flutter/app/lib/ui/features/moss/MossUsagePanel.dart)、[MossUsageDiagnostics](../apps/flutter/app/lib/ui/features/moss/MossUsageDiagnostics.dart) | `usage_diagnostics`、[MossRequestDiagnostics](../core/crates/provider/services/src/chat/MossRequestDiagnostics.rs)、[MossUsageDiagnostics.rs](../core/crates/runtime/application/src/services/MossUsageDiagnostics.rs) | [用量口径](moss-usage-ui.md) |

<a id="turn"></a>

## 4. 从用户消息到后台交付

### 主对话如何接收新消息

1. `MossScreen` 使用当前设备打开 `moss-main`。`ensureMossConversation` 建立本地对话和目录，恢复前台检查点，初始化记忆。Flutter 的 `workspaceChatId` 排除保留会话。工作区没有历史时同样保持隔离。
2. `ChatViewModel` 走 `submitMossMessage`，以 `submissionId` 标识同一次提交。重送同一提交应沿用原标识。附件由 `consumeMossAttachments` 按已受理的记录消费。嵌入窗口管理附件选择，主运行时统一处理引导、取消和待发消息队列。引导包含待消费附件时，先完成引导再交接，避免只保留文字。
3. `MessageProcessingDelegate` 建立轮次身份并读取上一条有效任务回执。[EnhancedAIService](../core/crates/provider/services/src/chat/EnhancedAIService.rs) 处理可直接识别的请求，或交给模型选择工具。前台批次由 [MossAdmission](../core/crates/provider/services/src/chat/MossAdmission.rs) 在执行前检查。
4. 每批结果经过 [MossTurnBoundary](../core/crates/provider/services/src/chat/MossTurnBoundary.rs) 的 `publish_batch`，回调 `on_moss_tool_boundary` 持久化工具边界。保存失败时停止续轮。`RequestGate` 在下一次请求启动前检查前台是否已让出。
5. 新消息到达时，`yieldMossForeground` 调用 `Foreground::detach`，登记本地续办、保存原轮次事实并释放前台。原请求仍可完成收尾。`settle_owned` 核对已有交付、未配对调用和未确认操作，决定结束、等待核实或从已保存结果继续。

**交接有两个不同的时点。** 前台可以先释放，让下一条消息被接收。继续推理必须等到已发工具的结果持久化，且下一次模型请求尚未开始。正在运行的模型请求、进程和浏览器标签保留在原设备。交接依赖已保存的事实与句柄。

### 发起、追问与交付的调用路径

```mermaid
sequenceDiagram
    participant U as 对话或任务面板
    participant F as 前台 Core
    participant W as 任务管理 Core
    participant E as 工具设备
    U->>F: 提交消息
    F->>F: 核对本轮派单和模型绑定
    F->>W: 提交任务或计划
    W->>W: 持久化任务与触发时间
    W-->>F: 返回真实接单回执
    F-->>U: 展示已受理与任务入口
    W->>E: 只读核实所需程序
    E-->>W: 检查结果与终端配置版本
    W->>E: 审批和准入通过后启动一次
    alt 命令仍在运行
        E-->>W: 原设备与会话句柄
        W->>W: 保存等待状态并让出模型名额
        U->>W: 查询原任务或按版本追加要求
        W->>E: 只读等待原句柄
    end
    E-->>W: 最终回执或无法确认
    alt 有可验证的结果
        W->>W: 核实目标和产物并提交摘要
        W-->>U: 主对话结果与成果卡
    else 结果未知
        W-->>U: 暂停并请求核实
    end
```

图以后台一次性终端任务为例。前台 Core 与任务管理 Core 可以是手机上的同一个实例。任务面板通过 `manageMossSchedules(targetNodeId, command)` 寻址，模型使用 `manage_moss_schedules`。两个入口在 Runtime 共用任务状态，但可接受的命令集合不同。

<a id="control"></a>

### 回执与控制契约

| 字段 | 语义与使用范围 |
| --- | --- |
| `submissionId`、`turn_id`、`callId` | 分别标识一次用户提交、一次逻辑对话轮次、一次工具调用。工具结果与调用按 ID 配对 |
| `worker + id + dueAt` | 唯一定位管理设备上的一次任务执行。摘要 `host.moss.schedule` 使用 `taskId`，Flutter 用 `mossReceiptOccurrence` 归一化。定时任务相邻两次触发的 `dueAt` 不同 |
| `revision` | 一次执行当前可写的版本。追加、暂停、继续、修订等必须匹配。遇到冲突重新展示最新状态，不能换上新版本自动重发旧写入 |
| `requestId` | 一次待答或审批请求的身份。回答 `reply`、查看审批 `review` 和决定 `decide` 同时核对任务、版本和请求 |
| `snapshot` | 标明同步概览。可供展示，不能单凭快照判定命令已执行、设备仍在线或操作仍可批准 |
| `attempt`、`completedSteps` | 分别表示本次执行中的尝试与已记录步骤。恢复尝试、成功执行、模型请求、预检与观察各有口径 |

- **新建**　同一前台逻辑轮次只占一个 `ask`、`run_now` 或 `plan` 的新建名额。多目标使用计划。终端操作与新建分批提交，确保后续工作能使用已保存的结果。身份与持久去重由 `MossAdmission` 和 `Workers::bind_dispatch` 共同处理。
- **查进度**　`preceding_target` 核实相邻消息、当前版本、回执类型和原工具结果。明确的短进度问句可由 `progress_query` 识别，向原 `worker` 查询一次实时 `list`。不能拿聊天正文中的设备名或任务号猜测目标。
- **补充和修订**　`append_current` 是前台的单独请求，模型只给 `text`。`bound_append` 从回执取三元组，`control` 读取实时版本，再发一次 `append`。已完成结果走 `revise`。多个候选、版本变化、外部委派或审批等待不能冒用普通追加路径。
- **ASK 和审批**　前台用 `kind=ask`，后台用 `moss_task_checkpoint` 的 `input` 或 `login`。本地嵌入表单根据回执关联消息，原任务确认接收后收起。登录留在浏览器完成，输入答案不授予工具权限。执行授权还要核对实际工具、参数、参与者和目标设备。
- **取消**　`cancel` 用 `id` 和 `dueAt` 定位本次执行。`cancelling` 表示请求正在处理。`cancelled` 表示调度状态已结束。对外部进程、浏览器或外部 Agent 的真实停止仍需相应设备回执。

### 两个开发窗口怎样共同接入 ASK

假设用户从手机发起任务，浏览器在另一台设备上。表单的接收方仍为任务管理端。以下为虚构字段样例，时间和版本只用于解释接口。

1. **Core 窗口**在发起轮次有已核实的浏览器回执时，保存 `nodeId` 与 `windowId`。前台 `ask` 需要问题和 1 至 6 个字段。每个字段含 `label`，可以有最多 8 个 `options`。问题内容与答案不进入 `public_view` 的任务快照。
2. **Flutter 窗口**使用 `MossReceiptKey` 确认任务。在实时状态为 `waiting_user` 或 `waiting_login` 时向 `run.worker` 请求 `ask_view`，传递 `id`、`dueAt`、`revision`、`requestId`。按回执显示当前问题，同名任务、同名页面不能共用答案。
3. **提交时**调用 `manageMossSchedules`，`targetNodeId` 取 `run.worker`。下面是传给 `command` 的对象。多字段的 `text` 是按原字段顺序编码的 JSON 字符串。无字段的自由补充走文本。

```json
{
  "kind": "reply",
  "id": "report-01",
  "dueAt": 1798329600000,
  "revision": "example-revision",
  "requestId": "example-question",
  "text": "[\"中文\",\"Markdown\"]"
}
```

4. **收尾时**，本地 `submitMossAsk` 检查返回列表是否存在同一实例的实时记录，且修订号和问题标识已变化，才标记旧问题已回答。超时应核对原问题，不得直接显示已接收。后台续做浏览器任务时检查原标签，设备或窗口失效则暂停核实。
5. **审批另走一条路径。** `waiting_approval` 需要 `review` 读取待执行的具体操作，再由用户用 `decide` 给出 `allow`。`TaskControl::Reply` 会拒绝用表单回答代替审批或设备恢复。

## 5. 后台调度器与恢复

`ToolRuntimeSupportService` 安装调度循环，`MossScheduleService::Workers` 管理本机状态。`Workers::claim` 在同一个本机锁下核对任务和活跃执行，写入新状态后开始执行。`TaskSession` 用任务 ID、`dueAt` 和当前活动对象校验回调，阻止旧回调写入已经替换的实例。

| 通道 | 处理内容 | 关键限制 |
| --- | --- | --- |
| `Scheduled` | 已到期的定时任务 | `ownsMoss` 确认绑定。创建任务时定时端须能解析对应的模型 |
| `Background` | 即时任务、原轮次续办、可执行的计划步骤 | 与定时工作受本机 [Policy](../core/crates/runtime/application/src/services/MossExecutionPolicy.rs) 约束。初始并发 3，每次工具步数上限初始 40，可按策略调整 |
| `Observation` | 两条只读等待通道，等待已登记的一次性进程 | 不启动新进程，不占模型名额，不重置原尝试的工具预算 |
| `Publish` | 提交干预通知或最终摘要 | `publishNext` 写入主对话并记录状态。发布和执行分开排查 |
| 计划协调循环 | `start_moss_plans`、`advance_moss_plans` 驱动依赖、分发、检查和汇总 | 计划支持 2 至 32 个步骤。检查重复键、缺失依赖和环。写同一目标的步骤应通过 `dependsOn` 串行 |

```mermaid
stateDiagram-v2
    [*] --> Queued
    Queued --> Running
    Running --> Pausing
    Pausing --> Paused
    Resuming --> Paused
    Paused --> Resuming
    Running --> Waiting
    Waiting --> Resuming
    Running --> Resuming
    Resuming --> Waiting
    Resuming --> Running
    Running --> Ready
    Ready --> Completed
    Ready --> Failed
    Failed --> Resuming: resume
    Completed --> Resuming: revise
    Running --> Cancelling
    Cancelling --> Cancelled
    Waiting --> Cancelled
    Paused --> Cancelled
```

这是主要路径的简图。`queued` 由任务目录推导，`Ready` 对外显示 `publishing`。持有运行中终端句柄的 `Resuming` 对外仍显示 `running`，由观察通道接收。`Waiting` 根据原因显示 `waiting_user`、`waiting_login`、`waiting_device`、`waiting_event`、`waiting_external`、`waiting_approval` 或 `interrupted`。UI 读取 `Schedule::view` 与 `Progress::project`，不从枚举名推断按钮。

**计划恢复**　`MossOrchestration` 保存协调端、步骤 ID、成员关系和依赖摘要。带对话模型的计划由协调端管理各步骤并单独选择工具设备。遇到失联先依据持久化的步骤身份核实接单结果。汇总使用子步骤回执，主对话接收最终结果。取消、删除与迟到回包要一起验证。

<a id="placement"></a>

## 6. 运行时如何选择设备

### 先选任务归属，再选工具环境

[模型工具入口](../core/crates/tool/services/src/tools/ToolRegistration.rs) 调用 `routeMossScheduleCommand`，由 [MossTaskRouting](../core/crates/runtime/application/src/services/MossTaskRouting.rs) 的 `route_moss_tool` 解析。任务面板直接给出 `targetNodeId`，目标 Core 的 `receive_moss_command` 会再次校验身份、操作范围和实际设备。不要把模型入口允许的参数、界面入口允许的参数和内部协议混用。

| 输入 | 实际行为 |
| --- | --- |
| 通过模型发起普通 `run_now` | 发起端保留管理权及对话模型。`pin_immediate` 保存派单身份、目标和归属，同 ID 的重试不能趁拓扑变化改派 |
| `route.capability = terminal` | 只声明终端类别，工具执行前再核实具体依赖。能提供终端不代表安装了所需程序 |
| 指定 `route.nodeId` 或 `route.platform` | 对目标施加约束。控制时仍使用返回的 `worker`。内部的 `route.toolNode` 和 `chatModel` 由运行时绑定，模型工具入口拒绝伪造 |
| `create` 或 `set_enabled` | 面向定时设备。定时端核对 Binding。任务模型不可用时报告配置问题，不传输供应商凭据 |
| `plan` | 发起端验证完整依赖图。带模型绑定的新计划把工具选择与步骤管理分离。每个步骤有独立 ID 与归属 |
| 已有终端、浏览器标签或设备文件地址 | 沿用原始会话、窗口或文件所属设备。不能用另一台设备上的同名资源替代 |

**模型选择。** `initiating_model` 从正在处理的请求或该对话的模型绑定取得模型标识。`execute` 和 `Policy::configure` 依次核对任务显式模型、已保存的对话模型、节点策略模型。三者均未指定时由正常对话配置解析。若指定了模型却无法解析为同一对服务商和模型标识，执行会报告配置错误。任务记录不携带服务地址、请求头和密钥。

运行中切换前台模型不会自动改写已接单的任务。对未指定独立模型的普通任务，失败后由用户 `resume`、完成后由用户 `revise` 时，可以重新绑定当前对话模型。普通暂停再继续和终端观察结束后的自动恢复均保留原任务绑定。

下面是同一个意图的两个接口示例。第一个供前台派单，第二个是该任务内某一步的工具参数。示例中的 `ffmpeg` 只用于读取版本。产品交互中无需让用户填写这些字段。

```json
{
  "kind": "run_now",
  "id": "inspect-media-01",
  "title": "检查视频处理环境",
  "instruction": "只读取转换程序的版本，报告在哪台设备上得到结果。",
  "route": {
    "capability": "terminal",
    "terminal": { "programs": ["ffmpeg"], "resourceKey": "media" }
  }
}
```

```json
{
  "one_shot": true,
  "command": "ffmpeg -version",
  "required_programs": "ffmpeg",
  "resource_key": "media"
}
```

`execute_in_terminal_session` 可使用上面的参数。同一资源已由任务声明依赖时，工具可以省略重复声明。任务字段用 `programs` 数组和 `resourceKey`，工具字段用逗号分隔的 `required_programs` 和 `resource_key`。程序名限 1 至 8 个，不收命令行、路径或凭据。资源代号仅在本次任务内使用。模型收到的 `ref-` 代号只可引用已有绑定。

### 一次终端操作怎样落到设备

1. **建立作用域。** `EnhancedAIService` 给前台轮次提供 `Scope`。后台从 `TaskSession::placement` 恢复执行事实、硬约束和策略。`ToolExecutionManager::executeInvocationsWithPolicy` 仅在 MOSS 的 AI 或无人值守路径调用 `place`。
2. **确定依赖。** 独立启动包括 `execute_in_terminal_session` 的 `one_shot=true` 和 `execute_hidden_terminal_command`。显式工作目录、配置、命名执行器以及已有会话限制迁移。`node_id=auto` 可从简单命令提取首个程序名。无明确选择时，终端任务可在无工作区等条件下推断简单启动程序，普通步骤只隐式识别有限的版本或帮助查询。复合命令应显式声明依赖，不要依赖路由器解析脚本。
3. **取候选。** `moss_routes` 经 `MossDeployment::restrict` 限制在本机和本身份选择的协作设备中，再核对 `reachable`、`canExecute` 与终端能力。固定且无需核实程序的操作可以跳过能力目录。刚加入、快照未到的候选只能靠实时报文核实。明确没有终端的节点直接排除。
4. **核实程序。** [MossProgramProbe](../core/crates/tool/services/src/MossProgramProbe.rs) 通过 `get_terminal_info(check_programs)` 在目标默认配置的临时会话中检查。只发程序清单，业务命令和参数不参与探测。先看已确认的目标和本机，其余按中继跳数分组，一组最多并发检查 3 台。拿到可用回执后停止等待其余候选。明确拒绝与依赖缺失分开处理。
5. **固定执行条件。** 可用缓存 60 秒，缺失缓存 8 秒，共最多 128 项。缓存键含发起节点、候选节点、终端配置修订号和程序集合。配置版本未知时不用旧缓存。检查结果不授予权限。实际调用在选定节点和配置版本上重新做权限和启动校验。
6. **发送并记录。** `TaskSession::admit` 在执行前核实任务、授权和操作占用。跨端由 [device_tools.rs](../core/crates/application/core/src/device_tools.rs) 发起，目标端 [DeviceTools](../core/crates/tool/services/src/tools/DeviceTools.rs) 校验来源、权限和禁止再次转发的约束。业务命令发给一台设备。`finish_step` 处理实际结果。预检失败受尝试预算限制，不增加已执行步数。

**适用范围**　这套程序检查针对可独立启动的终端工具。文件工具按 VFS 归属和工作区边界处理，浏览器按已确认窗口、设备偏好与可用性处理。仅知道程序存在，无法判断外部服务可达、账号已登录或业务目标已完成。

### 等待、拒绝和重复操作

[执行状态](../core/crates/tool/services/src/MossExecutionState.rs) 保存已确认的绑定、待确认操作、拒绝记录和启动中的操作摘要，独立于模型可见的最近 12 条工具证据。每次定时触发独立建状态。前台同轮派单和自动续办只继承可核实的事实。

| 条件 | 调度器动作 | 不能据此推断 |
| --- | --- | --- |
| 后台一次性命令未指定 `timeout_ms`，策略允许等待 | 初次等待默认 3 秒。仍运行则保存 `terminal://节点/会话`，交给观察器 | 3 秒只控制首次等待。显式等待和隐藏命令时限独立 |
| `running` 且具备原始句柄 | `get_terminal_session_screen` 带 `wait_ms=15000` 读取原进程，最多 60 次。等待轮次不发起模型请求 | 单次读屏成功无法证明原命令完成 |
| 收到同一设备、同一会话的关闭回执 | 校验 `commandRunning=false`、`sessionState=closed`、终态与退出码，保存证据并按原剩余步数恢复 | 退出码 0 只说明该进程报告成功，仍须核实交付物和子步骤 |
| 传输超时、回执不匹配、会话丢失或观察次数耗尽 | 无法确认结果时进入人工核实。恢复也保留不确定操作的防重记录 | 超时无法证明从未执行。不要换设备重放 |
| 用户拒绝 | 记住该实例中被拒绝的操作，同一命令改节点、代号或等待值不能绕过 | 用户补充要求不能代替授权 |

[终端证据](../core/crates/tool/services/src/MossTerminalEvidence.rs) 将延迟退出码按原句柄摘要关联到启动步骤，避免把多次取屏计作多次成功。`ProgramCache::reserve` 与本地任务目录中的占用检查只协调该发起 Core 能看到的操作。多台独立发起端同时修改同一外部资源，仍需资源自身支持版本校验或幂等写入。

<a id="storage"></a>

## 7. 数据放在哪里，谁能看到

路径相对于**当前身份的运行时存储根目录**。应用通过 `RuntimeStorageHost` 和 [RuntimeStorageLayout](../core/crates/foundation/host-contract/src/RuntimeStorageLayout.rs) 访问。不要让 Flutter 拼接平台绝对路径或直接改运行中的 JSON。

| 路径或对象 | 所有者与内容 | 读取注意 |
| --- | --- | --- |
| `runtime/moss/deployment.json` | 本机身份的任务设备选择和修订号 | 只约束任务与常规工具。扩展服务使用当前 Space 的设备目录 |
| `runtime/moss/execution-policy.json` | 当前节点的并发、步数、模型与工具策略 | 根据管理节点读取，修改带策略版本 |
| `runtime/moss/schedules.json` | 任务管理端的目录、当前发生实例、私有进度、审批和恢复状态 | `Workers` 持锁更新。其他设备通过控制接口读取所需字段 |
| `runtime/moss/foreground/{assistant}.json` | 原前台设备上的工具批次检查点 | 恢复用，正常结束后清理 |
| `runtime/moss/intents/`、`routes/`、`retired/` | 本机派单意图、已选归属和已移除步骤标记 | 避免重试改变原派单含义或重新接收陈旧步骤 |
| `runtime/moss/runs/{task}/{due}.json` | 本次执行的原始步骤和结果 | 可能含私有工具内容。不要整份写进 Space、聊天或公开缺陷报告 |
| `runtime/moss/runs/{task}/{due}-{attempt}.md` | 满足保存条件的长答案 | 主对话仅送摘要。通过 `full_answer` 按原实例和版本读取 |
| `runtime/config/preferences/moss_tasks.preferences.json` | [MossTaskSync](../core/crates/runtime/application/src/services/MossTaskSync.rs) 发布的 Space 任务投影和能力目录 | `worker/{worker}/{id}` 表示任务概览，`capabilities/{node}` 表示能力快照 |
| `runtime/config/preferences/moss_memory.preferences.json` | 记忆、草稿、候选、版本和整理状态 | 通过记忆服务与 Space 配置同步。普通聊天可见性单独控制 |
| `runtime/moss/growth.git/` | [本机成长仓库](../core/crates/runtime/application/src/services/MossGrowthGit.rs) | 每台设备独立记录，跨设备比内容和版本，Git 提交号可以不同 |
| `runtime/moss/avatar/` | 本机形象、动作和待确认素材，`state.json` 保存选择状态 | 用户确认后应用到指定槽位。模型生成预览不自动替换 |
| 已选助手消息的 `pluginExtensions` | 主对话的结构化回执和交付索引 | 版本切换时重新读取对应消息。文件字节另走文件通道 |

### 聊天消息的结构化字段

| 命名空间 | 消费方式 |
| --- | --- |
| `host.moss.turn` | 逻辑轮次、消息归属与状态。用于前台恢复和识别原始输入 |
| `host.moss.receipt` | 已受理任务的定位信息。点卡片、查进度和绑定后续请求都要核对原回执 |
| `host.moss.intervention` | 需要用户接手的通知。提交前向原任务核实当前问题、修订号和请求 ID |
| `host.moss.schedule` | 最终后台摘要的任务信息，含 `taskId`、`worker`、`dueAt`、`succeeded` 等。区分计划和普通执行 |
| `host.moss.usage` | 请求与累计用量。与当前窗口估算、实时任务列表分开处理 |
| `host.moss.artifacts` | `items` 内保存文件来源、版本和类型。不要从模型文本中的路径生成可信文件授权 |
| `host.moss.browser` | 浏览器卡片。展示实时状态前另核对原设备和标签是否仍可用 |

`public_view` 显式挑选可同步字段。它会发送标题、摘要、里程碑、状态以及部分交付信息，不能假定这些字段私密。`placement`、原始终端回显、审批操作参数和完整执行记录留在私有路径。新写入的 MOSS 助手消息在 [ChatHistoryDelegate](../core/crates/runtime/application/src/services/core/ChatHistoryDelegate.rs) 经 `project_history` 精简终端片段。该处理不重写用户正文、旧历史或普通聊天。

`mossTasksFlow` 用于快速呈现任务变化。用户打开详情或写入前，向任务管理端读取实时信息。离线时能看到快照不等于有可用的控制连接。冲突与重连见 [Space 同步](moss-space-sync.md)、[执行归属](core-node-space-binding-architecture.md) 和 [节点通信](link-access-architecture.md)。

## 8. 记忆、上下文与学习的边界

主对话有三条读取路径。[请求窗口](moss-context.md#请求视图)读取选中版本的最终答复、摘要和近期消息。[情景回忆](moss-memory.md#情景回忆的检索顺序)只用可核验的用户原话。整理任务按时间戳复核原记录，在同一个 SQLite 事务内读取点名消息、版本元数据和选中版本的片段。两个复核点相隔数月时，中间的工具输出不参与这次读取。

- **长期关注。** [MossInterests](../core/crates/runtime/application/src/services/MossInterests.rs) 使用 [本机版本存储](../core/crates/persistence/store/src/MossInterestStore.rs)，主对话和独立 CLI 共用复评逻辑。候选只能在许可的前台交互中领取，单次假设与历史回顾不改变长期决定。它没有独立的调度线程。
- **回忆原文。** [情景检索](../core/crates/runtime/application/src/services/MossArchiveRecall.rs) 在用户明确回顾时可跨过摘要与近期窗口。[索引](../core/crates/persistence/store/src/repository/MossRecallIndex.rs) 随当前身份的聊天仓库存在，保存词项摘要、提交摘要和位置。每次命中都重新读原文、核对选中版本和隐私限制。改名记录也必须有效。
- **学习范围。** [MossLearningPolicy](../core/crates/runtime/application/src/services/MossLearningPolicy.rs) 分别限制偏好、项目经验的起点与会话修订。项目可独立开启，使用原有验证条件。学习总开关、可读取来源、普通对话共享和 Space 数据同步可分别决定。
- **插件输入。** [MossPluginInputs](../core/crates/tool/services/src/tools/MossPluginInputs.rs) 使用宿主验证的 ToolPkg 所有者和对话来限制输入。声明 `moss_inputs` 的插件不能通过两个常规历史读取接口取得 MOSS 正文。仅声明 `user_times` 的插件可以在时间感开启时通过专用接口读取最多两个时间戳。

- **当前请求。** `MossContext::project_for_input` 从允许访问、已选版本的历史投影近期内容与相关旧片段。`MossPrompt` 组织稳定提示和动态状态。需要原始细节时，通过 `manage_moss_memory` 的 `history` 定向查询。
- **请求窗口校准。** [RequestWindow](../core/crates/provider/services/src/chat/enhance/RequestWindow.rs) 将一次成功请求的输入用量与当时的模型服务实例和输入前缀关联。仅在同一服务上追加内容时沿用这次测量。工具变化或压缩改写前缀后按新输入重新估计。预览、取消和失败的请求不更新测量值。
- **本轮工具结果。** [MossToolContext](../core/crates/provider/services/src/chat/MossToolContext.rs) 在前台约 24,000、后台约 16,000 估算 token 触发旧工具结果压缩，小窗口还受模型窗口比例限制。保持最新批次及活跃会话句柄完整。软预算允许单个大批次越过阈值。重复结果由 [MossToolProgress](../core/crates/provider/services/src/chat/MossToolProgress.rs) 判定，必要时 [MossBudgetFinish](../core/crates/provider/services/src/chat/MossBudgetFinish.rs) 只用现有证据总结。
- **已保存记忆。** 开启自动学习后，符合条件、来源可验证的长期偏好可直接生效。临时要求、引用和附件不能自动解释为长期偏好。聊天提出的人设变更先进入草稿，待用户确认。学习权限与工具执行权限分离。
- **经验和技能。** `MossMemoryLearning::qualified` 检查最近 30 天的不同发生实例。经验至少 2 次成功，技能至少 3 次成功且跨 2 个 UTC 日。窗口内出现失败证据会阻止该候选通过此门槛。进入候选、用户确认、实际注入是三个不同事件。
- **同步与回滚。** `MossGrowth::tracked` 只记录经过内容检查的已确认人设和已确认共享技能。私人记忆默认不进 Git。「仅 MOSS 使用」约束普通对话访问，不能据此推断某条记忆仅存在本机。单条回滚先预览差异，核对版本后恢复，不能用整库回退覆盖其他设备的编辑。

## 9. 浏览器、成果和外部系统

**浏览器。** `operate_moss_browser` 通过已有设备工具通道执行。Windows 扩展、Linux 受管浏览器和桌面实时画面有各自的资源生命周期。遇到 ASK 后要保留原节点和标签页 ID，同名页面不能代替原标签。截图、实时预览、输入控制应独立判断。用户取消调试或关闭标签后，不能用标题重新匹配并继续操作。自动接管细节按交接页标注的版本核验。

**成果。** `MossArtifacts::collect` 读取写入、下载、传输或截图等可验证回执，`attach` 将交付项挂到当前回复。列表展示本机已核对的封面，点击后按交付记录和来源节点请求指定版本。预览、保存和分享都需核实权限及内容版本。文本中写着文件路径不构成交付。静态 HTML 预览限制导航、外部资源和脚本，新增交互网页需明确隔离边界。

**生成媒体。** [MediaGenerationTool](../core/crates/tool/services/src/tools/MediaGenerationTool.rs) 和 [MediaGeneration](../core/crates/provider/services/src/chat/llmprovider/MediaGeneration.rs) 分别处理工具请求和供应商适配。主对话与普通聊天都能使用配置好的生成工具。`preview_moss_avatar` 只建立候选。编辑器应保留当前素材，等用户确认后再替换选中的动作。

[参考图动作制作](../core/crates/runtime/application/src/services/MossAvatarMotion.rs) 由同一身份的形象面板和聊天工具共用。每个 Core 实例的 `RuntimeToolSupport` 持有一个制作任务，Host 调度器运行看图编排、逐项生成和预览提交。按任务 ID 停止，写入候选时在同一笔编辑内核对来源形象和目标动作版本。进度仅驻留在本机进程，预览使用原形象存储。聊天提交受对话创作开关约束。详见[操作与接口](moss-results.md#用一张参考图制作动作)。

**形象布局。** [MossChatHeader](../apps/flutter/app/lib/ui/features/moss/MossScreen.dart) 将头像和下方单行名称组成同一个看板入口。顶栏、渐变遮罩和对话列表的顶部留白共用 `heightOf`，随窗口高度和字体缩放调整。[快速看板](../apps/flutter/app/lib/ui/features/moss/MossDashboard.dart) 按可用宽度和窗口高度确定预览直径，光环随预览缩放。名称和动作状态位于预览下方，编辑时上方保留返回、编辑标题和关闭控件。

**动作播放。** [MossAvatar](../apps/flutter/app/lib/ui/features/moss/MossAvatar.dart) 通过 `mossAvatarBytes` 读取当前素材，复用工作区播放器。生成完成只代表 Core 已经保存候选。播放器打开失败或播放中报错时，看板撤销该候选的可应用状态。重试只重建当前素材的播放器。Windows 的 [FVP 适配器](../apps/flutter/thirdparty/fvp/windows/fvp_plugin.cpp) 为普通文件申请 BGRA 绘制能力，只有实时投屏的 Media Foundation 解码器额外申请 `D3D11_CREATE_DEVICE_VIDEO_SUPPORT`。这两条路径在创建设备前按输入类型区分。

**头像视频的音轨和尺寸。** 顶栏、看板和编辑页按显示直径和屏幕像素比计算 `silentPreviewPixels`。[FVP 的单次初始化](../apps/flutter/thirdparty/fvp/lib/src/video_only.dart) 将选项限定在当前异步调用内。MDK 在设置媒体后、准备播放前清空当前播放器的音轨选择，避免暂停循环动画时在界面线程等待音频输出队列。仅将音量设为零仍会解码音频。头像的原生纹理按短边等比例缩小，保留圆形裁切需要的长边，不放大小视频。普通工作区和对话视频沿用各自的音轨和纹理设置。

**设备 Agent 与 A2A。** Codex 历史由来源设备的 Core 通过本机 CLI 和当前登录环境读取。跨端时核对配对会话、Space 成员和双方执行权限。连接 Windows 官方窗口后，输入接管覆盖整个窗口，切换会话也会改变可见内容。外部 A2A 属于显式委派，另有目标、连接版本、外发内容和审批。新增外部 Agent 时先决定使用哪种交互，不能借历史查看接口发送任务。

<a id="extend"></a>

## 10. 并行新增功能的接入方法

先写清用户动作、状态的所有者和完成证据，再决定是否需要新接口。下面按最小改动范围选择入口。

### 只增加页面或卡片

1. 从 [DrawerContent](../apps/flutter/app/lib/ui/main/components/DrawerContent.dart) 和 [OperitScreens](../apps/flutter/app/lib/ui/main/screens/OperitScreens.dart) 查看工作区与 MOSS 如何切换。MOSS 内部导航由 `MossSidebarContent`、`MossRailActions` 组织。新页面独立成文件，沿用 [MossChrome](../apps/flutter/app/lib/ui/features/moss/MossChrome.dart) 和 [MossPress](../apps/flutter/app/lib/ui/features/moss/MossPress.dart)。
2. 任务列表复用 `MossActivityFeed` 和 `mossTasksFlow`。只取当前界面所需的信息。切换身份、客户端或页面后释放旧订阅，忽略旧请求返回的数据。原始工具结果留在 Core，主对话只显示必要状态和成果。
3. 卡片要能从已保存的消息版本恢复。涉及实时数据时，把历史摘要与按需读取的实时状态分开。宽屏和窄屏均验证空内容、长标题、操作进行中、不可达、权限变化、返回后恢复。
4. 把新页面打开动作做成一个明确的函数。并行窗口只需在共享导航文件中接入该函数。新增卡片的解析和渲染也可以独立开发。

### 新增管理操作或 AI 工具

| 需求 | 从这里开始 | 同步检查 |
| --- | --- | --- |
| 任务面板专用操作 | `ChatServiceCore::manageMossSchedules` → `receive_moss_command` → `Workers::manage` | `ScheduleCommand` 参数、作用设备、版本核实、持久化、`notify_ready` 或相应信号、实时和快照字段 |
| 聊天中也能触发的任务操作 | `MossInteraction`、`MossAdmission`、`MossScheduleTool::prepare` → `route_moss_tool` | 模型可以传哪些字段、权限效果、同批冲突、工具输出、接单回执。只在面板开放的审批不能因模型获得工具而自动开放 |
| 记忆条目的新增字段或动作 | `MossMemoryService::manage` 与 `tool` 分别检查，编辑见 [MossMemoryEdits](../core/crates/runtime/application/src/services/MossMemoryEdits.rs) | 旧记录、版本冲突、是否共享给普通对话、自动学习证据、本机 Git 收录、删除后的同步 |
| 已有设备设置接口的新操作 | `MossNodeSettings::handle`、`tool`、`receive` | 本机入口、模型入口、跨端接收端分别核对调用主体。不要将原本本机专属操作开放给转发请求 |
| 可跨设备执行的新工具 | `ToolRegistration`、工具执行器、`ToolAccessSpec`、`ToolRuntimeSupport` 以及目标端处理 | Host 能力来源、执行节点限制、输入校验、操作授权、一次调用的可追踪 ID、结果未确认时的行为 |
| 新的系统能力 | 先读 [Host 契约](../core/crates/foundation/host-contract/src/lib.rs) 和 [依赖方向](../core/CRATE_BOUNDARIES.md) | 平台行为在对应 Host 中实现。Core 选择能力、组织调用。新增对外 API 再核对代理生成入口和版本兼容 |

**示例。** 假设新增「任务详情显示最近工具执行位置」。先确定字段来自哪个经过验证的回执，再由 `Progress::project` 暴露实时值。允许跨端展示时，单独评估该字段能否进入 `MossTaskSync::public_view`。Flutter 将其作为可选信息渲染，旧数据缺字段时不展示。查询、追加和取消仍然发给 `worker`。本轮的 `terminalNode` 就沿用这条路径。

### 两个窗口怎样对齐接口

一方实现独立模块，另一方修改共享入口。先约定一组可复现的成功和失败样例。下表以 `terminalNode` 为例，也可以复制给新功能填写。

| 对齐项 | 已有示例 |
| --- | --- |
| 写入方 | `State::record` 验证终端回执，`Progress::project` 投影最近设备 |
| 读取方 | `MossScheduleDialog` 显示节点名称。和管理端相同时省略重复标签 |
| 数据类型与缺失 | 可选节点 ID 字符串。缺失表示没有可展示的最近终端 |
| 可见性 | 同步概览仅含节点标识，不附带命令、环境变量和登录数据 |
| 失败与恢复 | 目标不可达时，仍能定位原管理设备。未确认执行结果不触发重发 |
| 旧版本 | 旧任务记录无该字段时仍能读取。对新增写入命令另行评估旧端识别能力 |

`ScheduleCommand`、`TaskRoute` 和多种请求结构使用 `deny_unknown_fields`。**旧端能忽略新增的显示字段，不代表它能接受新增的请求字段。** 同一条调用涉及发起端、执行端和读取端时，逐一核对这些契约。现有生成代理只用于核对，源定义和注册路径才是功能改动入口。

<a id="diagnosis"></a>

## 11. 排障与验收入口

### 用一次请求串起日志

Windows 的当前身份可从 `%APPDATA%\Operit2\client\link\local_runtime_storage.json` 的 `activeIdentityId` 定位。查看 `%APPDATA%\Operit2\runtime\identities\<identity-id>\logs\` 中的 `operit.log` 及轮转文件、`client.log`、`toolpkg.log`。跨端任务另取对应执行节点同一时段的日志。记录设备时区和运行版本，完整日志只在授权范围内处理。

| 日志 | 关键字段 | 能回答的问题 |
| --- | --- | --- |
| `MossTurn` | 前台释放事件、任务定位 | 插话后旧任务是否让出前台 |
| `MossRequest` | 轮次、任务、请求序号、窗口估算、实报用量、压缩数 | 哪次模型请求变慢、上下文增长还是累计数变化 |
| `MossProgramCheck` | `call`、`node`、`local`、`hops`、`source`、`fact`、`programCount`、`elapsedMs` | 程序在本机或远端可用、缺失、未核实还是被拒绝，是否命中缓存 |
| `MossToolTiming` | `scope`、`call`、`tool`、`route`、`checked`、`routeMs`、`elapsedMs`、`status` | 选路耗时占多少，调用有没有在派发前被挡住 |
| `MossToolLink` | `call`、`node`、`request` | 把一次工具调用关联到一条或多条跨端请求 |
| `DeviceToolTiming` | `request`、`origin`、`probe`、`queueMs`、`executeMs`、`success` | 区分接收端排队、只读预检和实际执行 |
| `MossSchedule`、`MossTaskSync`、`MossMemory`、`MossGrowth` | 同一时间范围内的处理阶段和错误 | 执行完成后卡在摘要发布、快照、学习或成长记录的哪一环 |

以 `scope`、轮次或任务、`call` 找发起端的调用，再按 `MossToolLink.request` 匹配接收端。`probe=true` 是检查。`checked` 是进入检查批次的候选数，并发命中后未等完的候选可能没有完成日志。关联标识中使用了摘要，不能直接拿原始任务名匹配所有记录。工具总耗时包含选路、审批和等待，各项存在嵌套，不能相加或把差额直接归为网络延迟。

### 常见症状

| 症状 | 第一处检查 | 下一处检查 |
| --- | --- | --- |
| 设备已配对却没被选中 | 本机 `deployment.json`、可达性、`canExecute`、显式目标和工作区 | `MossProgramCheck.fact` 与默认配置修订号。区分缺失、权限拒绝和旧端未返回预检协议 |
| 进度一直显示运行中 | `stage` 是否正在等待原设备，任务管理端 `worker` 与终端是否不同 | 原句柄、`observation=true`、观察通道、是否被暂停、返回状态与退出码 |
| 主对话出现两次结果 | 对照 `submissionId`、轮次、`worker/id/dueAt`、消息版本 | `publishNext`、历史合并、`MossReceiptLink` 与消息组件是否重复渲染 |
| 任务已完成却没有成果卡 | `MossArtifacts::collect` 是否收到真实写入回执 | `items`、当前消息版本、文件来源、文件摘要、同步策略及权限 |
| 只在一台设备看到某项用量 | 对照发起端、模型调用端与当前查看端 | `host.moss.usage`、本机账本、当前窗口估算各自来源 |
| 记忆或人设未生效 | 原始输入与当前消息版本、草稿确认、共享开关 | `MossMemoryReview`、`qualified`、过期证据、当前 Binding 及 Space 版本 |

**用量对账。** 单次请求输入包含缓存命中部分。整轮输入会累加多次工具往返，不能当作当前窗口占用。只有同一批请求同时具备可比的实报输入和缓存数据时，才用缓存输入总和除以输入总和计算命中率。缺失单独标记。后台任务累计与主对话累计分开，末次请求不能再加一次。

### 对应的回归源码

| 改动面 | 从这些用例开始 |
| --- | --- |
| 程序选择、配置版本、缓存、拒绝、重启防重 | [MossExecutionTests](../core/crates/tool/services/src/MossExecutionTests.rs)、[StandardTerminalTools.routing_tests](../core/crates/tool/services/src/tools/defaultTool/standard/StandardTerminalTools.routing_tests.rs) |
| 派单、插话和上下文 | [MossAdmission](../core/crates/provider/services/src/chat/MossAdmission.rs) 内联测试、[MossTurnBoundaryTests](../core/crates/provider/services/src/chat/MossTurnBoundaryTests.rs)、[MossToolProgressTests](../core/crates/provider/services/src/chat/MossToolProgressTests.rs)、[MossRequestTests](../core/crates/provider/services/src/chat/MossRequestTests.rs) |
| 续办、观察、暂停、审批、迟到回执、依赖图 | [MossTaskTests](../core/crates/runtime/application/src/services/MossTaskTests.rs)、[MossTaskFollowUpTests](../core/crates/runtime/application/src/services/core/MossTaskFollowUpTests.rs)、[MossTaskFeedbackTests](../core/crates/provider/services/src/chat/MossTaskFeedbackTests.rs) |
| 记忆、成长、节点配置 | [MossGrowthTests](../core/crates/runtime/application/src/services/MossGrowthTests.rs)、[MossNodeSettingsTests](../core/crates/runtime/application/src/services/MossNodeSettingsTests.rs)、`MossMemoryService` 与 `MossMemoryLearning` 的内联测试 |
| Flutter 交互 | [主界面](../apps/flutter/app/test/moss_main_view_test.dart)、[任务](../apps/flutter/app/test/moss_tasks_test.dart)、[回执](../apps/flutter/app/test/moss_task_receipt_test.dart)、[ASK](../apps/flutter/app/test/moss_ask_panel_test.dart)、[成果](../apps/flutter/app/test/moss_result_cards_test.dart)、[用量](../apps/flutter/app/test/moss_usage_test.dart) |

跨设备联调场景见[三端验收](moss-results.md#三端验收)。
