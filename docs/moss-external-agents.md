# MOSS 外部 Agent 接口与验收

侧边栏「设备 Agent → Codex」是独立的[会话历史与实时窗口实验](moss-codex-history.md)。历史只读。已配对且具备执行权限的设备连接 Windows 官方窗口后，可在查看画面时选择「接管」。此入口不创建 A2A 任务。下面的连接、审批和发送流程只适用于外部委派。

MOSS 即时任务默认由 MOSS 执行。用户可以在任务面板选择执行设备上已配置的 A2A 连接，逐次核对并授权发送文本。所选 CoreNode 负责调度、权限检查和任务记录，外部 Agent 保留自己的执行环境和任务状态。安装连接不会使它成为 Space 成员。

**验收前先确认连接与授权。** 未确认目标服务、执行节点、允许的操作和可发送内容时，只做仓库内验证，不访问外部端点。读取 Agent Card 也会联网。下文描述项目实现及其验证方法，不代表任何第三方服务已通过互操作验收。

## 接口与调用路径

| 入口 | 当前行为 | 代码 |
| --- | --- | --- |
| MOSS 即时任务 | 在「新建任务」的立即执行模式中选择设备和外部 Agent，核对外发正文，创建后在任务列表中审批。 | [MossScheduleDialog.dart](../apps/flutter/app/lib/ui/features/moss/MossScheduleDialog.dart) · [MossExternalTask.dart](../apps/flutter/app/lib/ui/features/moss/MossExternalTask.dart) · [MossExternalTask.rs](../core/crates/runtime/application/src/services/MossExternalTask.rs) |
| 连接管理 | 通过 `importA2AConfig` 导入 `a2aAgents`，用 `discoverA2AAgent` 读取 Agent Card。可通过 `getA2AConfig`、`setA2AEnabled` 和 `deleteA2A` 读取、启停和删除连接。 | [A2AImportDialog.dart](../apps/flutter/app/lib/ui/features/packages/dialogs/A2AImportDialog.dart) · [OperitApplication.rs](../core/crates/runtime/application/src/core/application/OperitApplication.rs#L591) |
| 手动调用 | 扩展详情页的任务对话框通过 `invokeA2A(id, operation, argumentsJson)` 调用连接，展示返回的 JSON，并在当前对话框内回填任务和上下文标识。 | [A2ATaskDialog.dart](../apps/flutter/app/lib/ui/features/packages/dialogs/A2ATaskDialog.dart#L32) |
| AI 工具 | 连接以 `a2a.<id>` 工具包出现。工具名为 `a2a.<id>:<operation>`，执行器校验参数，并将结果序列化为 JSON 文本。 | [RuntimePackageManager.rs](../core/crates/tool/services/src/tools/packTool/RuntimePackageManager.rs#L2851) · [A2AToolExecutor.rs](../core/crates/tool/services/src/tools/a2a/A2AToolExecutor.rs#L20) |
| ACP 客户端接入 | `operit2 acp` 以 Agent 身份通过标准输入输出接收 ACP v1 客户端的会话请求，转交权限审批和取消。此入口的调用方向是外部客户端驱动 Operit。 | [apps/cli/src/acp.rs](../apps/cli/src/acp.rs#L51) |

连接以 `kind = "a2a"` 的扩展记录保存。新安装默认归属 `device`。同一 ID 同时存在于两个作用域时，[ExtensionStore.activeRecords](../core/crates/persistence/store/src/ExtensionStore.rs#L300) 选择 `space` 记录。验收时按执行节点的生效记录核对连接。

[扩展目录](../core/crates/runtime/application/src/core/application/ExtensionCatalogSupport.rs#L324) 分别报告启用状态和运行状态。前者为 `enabled` 或 `disabled`，后者为 `unconfigured`、`ready` 或 `error`。`ready` 说明配置、Card 和工具包已在该节点就绪。凭据是否有效、服务是否接单、任务是否完成，分别需要服务端响应和任务状态作为证据。

## 在任务面板选择与审批

1. 选择在线且有执行权限的设备。只有点击「选择外部 Agent」时，面板才向该设备调用 `manageMossSchedules(targetNodeId: nodeId, command: {'kind': 'external_agents'})`。执行节点从已保存的配置读取连接的 `id`、`name`、`origin` 和 `version`。打开面板、切换节点和刷新任务列表均不会查询连接或访问 Agent Card。
2. 核对实际节点名称和 ID、连接名称和 ID、服务来源以及完整正文。预览随正文编辑同步更新，去掉首尾空白。切换设备、改为定时、取消编辑或点击「改用 MOSS」都会清除选择。连接仅用于本次即时任务。
3. 点击「创建任务」后，面板向同一节点发送 `run_now`，附带 `route: {nodeId, externalAgent: {id, version}}`。名称和来源仅用于展示。执行节点[核对连接版本和目标设备](../core/crates/runtime/application/src/services/MossTaskRouting.rs)，配置变化后需重新选择。创建任务不会代替外发授权。
4. 在带有「外部 Agent · 连接 ID」的任务上点击「查看并审批」。`review` 返回操作名、实际 `origin` 和 `parameters.message`。发送前核对来源和逐字正文，包括后续补充的文本。面板用同一执行节点、`id`、`dueAt`、`revision`、`requestId` 调用 `decide`。每次允许只覆盖所示操作。标题、聊天记录和附件不作为任务正文附送。

| 执行节点报告的状态 | 任务面板允许的操作 |
| --- | --- |
| `waiting_external` | 等待外部回复，可请求取消。执行节点按原任务标识查询进度。面板刷新只读取任务记录。 |
| `waiting_user` / `waiting_login` | 对当前问题补充文本，或在浏览器完成登录后继续。不要把登录凭据写入回复。 |
| `interrupted` | 仅当实时记录的 `canCheckExternal` 为 `true` 时，点击「复查状态」发送 `{kind: 'check_external', id, dueAt, revision}`。结果未知且无法复查时，在原服务核实，不要重发。 |
| 同步快照 | 只显示任务来源和进度。需要执行节点的实时记录才能审批、复查或取消。 |

## A2A 协议范围

[A2ARepository](../core/crates/tool/services/src/tools/a2a/A2ARepository.rs#L158) 从显式的 `.json` 地址或服务来源的 `/.well-known/agent-card.json` 读取 Card，选择支持的 JSONRPC 接口。已启用的连接首次调用时若缺少 Card，会先发现并保存 Card。请求使用 JSON-RPC 2.0，`A2A-Version` 取所选协议的主次版本。接口声明了租户时，请求参数携带 `tenant`。

| 项目操作 | 输入 | A2A 1.0 | A2A 0.3 |
| --- | --- | --- | --- |
| `send_message` | 必填 `message`。继续已有任务时可传 `task_id`、`context_id`。 | `SendMessage`，`returnImmediately=true` | `message/send`，`blocking=false` |
| `get_task` | 必填 `task_id` | `GetTask` | `tasks/get` |
| `cancel_task` | 必填 `task_id` | `CancelTask` | `tasks/cancel` |

[操作映射](../core/crates/tool/services/src/tools/a2a/A2ARepository.rs#L521) 每次发送生成新的 `messageId`。JSON-RPC 的 `id` 只用于核对单次请求与响应。后续查询和取消使用服务返回的任务 ID。只收到一条消息时，不推断存在可恢复的任务。

客户端通过 [HttpHost](../core/crates/tool/services/src/tools/a2a/A2ARepository.rs#L242) 接收分块数据，合并后解析一份 JSON。每次 HTTP 请求限时 120 秒，响应体上限为 8 MiB。[MOSS 连接适配层](../core/crates/tool/services/src/tools/a2a/MossTask.rs) 绑定服务来源、任务和上下文。进度更新依赖查询原任务，当前接口没有任务事件订阅或服务端推送。

## 权限、数据与失败处理

- 查看审批参数、允许或拒绝操作、选择外部连接及管理外部委派由执行设备本机或直连的管理员操作。执行节点依据已认证对端与当前角色决定权限。普通远端任务列表只返回外部任务的公开快照，不能用任务 ID 操作外部连接。设备工具与通用代理也受本机 A2A 访问边界限制。
- 外部文本放在独立代码块内。长文本通过版本化全文读取，摘要不提取外部内容中的截图、文件路径或链接，不创建本机产出。补充要求仍需逐次确认。

- **连接范围。** [连接配置](../core/crates/tool/services/src/tools/a2a/A2ARepository.rs#L15) 包含地址、请求头、停用状态和 Card。通过 [setExtensionScope](../core/crates/runtime/application/src/core/application/OperitApplication.rs#L683) 迁入 Space 时，认证头也会随配置共享。迁移前须核对成员范围和凭据用途。配置了请求头时，客户端拒绝向不同来源的 Card 接口转发这些请求头，并禁用 HTTP 重定向。
- **调用权限。** [三个 AI 工具](../core/crates/tool/services/src/tools/a2a/A2AToolExecutor.rs#L57) 均声明 `WRITE` 和 `ToolBoundary::None`，包括 `get_task`。[工具预检](../core/crates/tool/services/src/tools/AIToolHandler.rs#L835) 在工作区写入模式下对非文件写操作要求审批。后台任务由 [MossTaskControl](../core/crates/runtime/application/src/services/MossTaskControl.rs#L665) 核对具体调用和授权。手动调用成功不能证明 AI 工具已获授权。
- **调度范围。** [TaskRoute](../core/crates/runtime/application/src/services/MossOrchestration.rs) 的 `externalAgent` 只用于单独的即时任务。模型不能通过调度工具指定外部执行器，多步骤计划不能自动附带其他步骤的输出。执行节点仍受[节点执行策略](../core/crates/runtime/application/src/services/MossExecutionPolicy.rs)约束。[设备能力](../core/crates/runtime/application/src/services/MossTaskSync.rs)和 [ToolPkg 列表](../core/crates/runtime/application/src/services/MossNodeSettings.rs) 均不能证明 A2A 连接可用。
- **结果与中断。** 发送后断线时，接单结果可能未知。客户端不会自动重发。已有任务 ID 时，在获准范围内查询原任务。只有远端状态确认取消，才可记录为已取消。远端返回的文本、链接及文件名应视为外部数据。只有符合 [MossArtifacts](../core/crates/runtime/application/src/services/MossArtifacts.rs#L119) 要求的写入回执才能生成 MOSS 产出引用。

## 验收表

结果栏的「待验证」表示尚未记录运行结论。填写时注明项目版本、平台、验证方式和脱敏证据。不要公开连接地址、认证头、任务正文、任务 ID 或原始回包。

### 仓库内验证

Flutter 用例在 `apps/flutter/app` 目录执行，Rust 用例在仓库根目录执行。任务面板用例使用模拟 Core，A2A 代理用例使用进程内模拟的 `HttpHost`，无需配置外部服务。每项均应核对目标用例实际运行，匹配到零个用例时不能记为通过。

| 验证项 | 执行命令 | 通过条件 | 结果 |
| --- | --- | --- | --- |
| [即时任务面板](../apps/flutter/app/test/moss_external_task_test.dart) | `fvm flutter test test/moss_external_task_test.dart test/moss_tasks_test.dart` | 在 320 像素宽、文字放大时按需读取所选节点。预览和路由正确，迟到响应不生效。审批绑定实际操作，中断不重发，普通任务仍可操作。 | 待验证 |
| [协议与参数](../core/crates/tool/services/src/tools/a2a/tests.rs) | `cargo test --manifest-path core/Cargo.toml -p operit-tools --lib A2ARepository::tests::` | 两版报文结构符合映射，租户保留。不支持的接口、非法地址与请求头被拒绝。 | 待验证 |
| [连接与调用](../core/crates/proxy/local/tests/a2a_package_test.rs#L137) | `cargo test --manifest-path core/Cargo.toml -p operit-proxy-local --test a2a_package_test` | 同一连接只出现一个目录项。发送、补充输入、查询和取消使用预期参数。停用后调用失败，模拟接单后断线只产生一次发送。 | 待验证 |
| [AI 权限](../core/crates/tool/services/src/tools/AIToolHandler.rs#L3263) | `cargo test --manifest-path core/Cargo.toml -p operit-tools --lib package_activation_is_read_only_but_package_execution_requires_write_approval` | 只读和工作区写入模式下，拒绝审批后三项 A2A 操作均不能执行。 | 待验证 |
| [后台审批](../core/crates/runtime/application/src/services/MossTaskTests.rs#L138) | `cargo test --manifest-path core/Cargo.toml -p operit-runtime --lib approval_only_admits_the_shown_call_once_and_stays_out_of_snapshots` | 旧请求、重复决定、变更后的参数被拒绝，公开快照不含审批参数。 | 待验证 |
| [产出可信性](../core/crates/runtime/application/src/services/MossArtifacts.rs#L635) | `cargo test --manifest-path core/Cargo.toml -p operit-runtime --lib prose_reads_shares_failed_calls_and_cross_node_paths_never_mint_references` | 纯文本路径、包代理结果、失败调用和跨节点路径不能单独生成产出引用。 | 待验证 |

代理用例按方法返回固定响应，覆盖调用链和报文处理。[本机 HTTP 联测](../core/crates/node/runtime/src/moss_a2a_tests.rs)用独立存储和回环地址模拟 A2A 1.0 服务。通过原生 HTTP 读取 Agent Card，再验证同一任务请求补充、续办、查询、取消和过期授权拒绝。可运行 `cargo test --manifest-path core/Cargo.toml -p operit-node-runtime --lib moss_a2a_loopback`。这两类测试均不使用真实第三方服务。

### 已授权连接的互操作验收

仅使用已确认的项目连接和专用测试任务。逐项确认服务、租户、操作及允许外发的文本。未获确认的项保持「待确认」，不执行发现、发送、查询或取消。服务未提供某项能力时记录「不适用」及依据。

| 验证项 | 操作 | 通过条件 | 结果 |
| --- | --- | --- | --- |
| 连接与发现 | 核对生效作用域和启用状态，在授权范围内读取 Card。 | 接口来源、JSONRPC 版本和租户与授权目标一致。发现阶段未发送任务。 | 待确认 |
| MOSS 节点与审批 | 在有权使用的两台设备间切换，重新选择后创建专用任务。先拒绝一次，再对独立测试任务核对并允许一次。 | 切换后无残留选择。拒绝的正文未送达，允许的正文仅由所选节点发往已核对的来源一次。 | 待确认 |
| 发送与续办 | 发送一次获准的测试文本。若返回等待输入的任务 A，使用原任务和上下文标识补充已确认的输入，再查询 A。 | 区分消息和任务。续办关联原任务，查询结果与服务端状态一致，达到终态后停止查询。 | 待确认 |
| 取消 | 对独立且仍在运行的测试任务 B 请求取消，核对远端终态。 | 明确区分已取消、已完成、拒绝和结果未知。任务 A 不受影响。 | 待确认 |
| 产出 | 对照任务 A 返回的产出与界面展示，检查是否存在独立的本地写入回执。 | 内容归属正确。没有可信写入回执时，不把远端链接或文件名报告为已落盘文件。 | 待确认 |
