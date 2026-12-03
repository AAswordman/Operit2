# CoreNode and Binding Architecture

本文档定义 Operit 多设备协作的最终架构。目标是让 CLI、桌面端、移动端和其他运行
Operit Core 的应用共同组成一个设备空间。设备空间内获得 `storage.provide` 授权且提供 Core 存储服务的节点持续同步持久化
业务数据，Agent 可以在工具调用边界把后续执行切换到任意设备。

## 0. 用户身份

用户身份是设备空间、配对和业务数据之上的本地顶层隔离：

```text
runtime/identities/<identityId>
workspace/identities/<identityId>
```

每个身份独立拥有设备身份、直接配对记录、设备空间成员关系、聊天、配置和工作区。身份
不进入设备空间同步，也不通过 Link 传播。Flutter 在全局抽屉切换身份，CLI 在 Core 启动
前通过 `identity` 命令选择身份；切换身份会重启应用并使用目标目录。浏览器端的 Worker、
OPFS、IndexedDB、本机密钥、下载任务和跨标签运行时所有权也全部按活动身份隔离。

执行模型只包含两个概念：

```text
CoreNode
Binding
```

`Space` 是节点成员、路由和持久化同步的范围。它不是执行容器，不拥有 Agent、聊天或
运行时。

代码中的聊天运行模块只是 CoreNode 内部实现，不是可寻址的分布式实体，也不拥有独立
身份、网络路由或绑定关系。

架构中不引入 Chat Core、Agent Core、Env、Placement、Lease、Circuit、Capability 或
远程数据放置 Ownership 模型。

## 1. CoreNode

一个运行 Operit Core 的应用实例就是一个 `CoreNode`：

```text
CoreNode {
  nodeId
  OperitApplication
  LocalCoreProxy
  HostManager
}
```

Flutter App、CLI 和其他平台 App 使用同一种 CoreNode 身份。每个 CoreNode 只有当前应用
实例已有的一套 `OperitApplication + LocalCoreProxy + HostManager`。文件系统、终端、
浏览器、HTTP 和平台交互都来自该节点自己的 `HostManager`。

CoreNode 不持有环境注册表。需要使用另一台设备或另一套 Host 能力时，Agent 切换到
另一个 CoreNode。

CoreNode 之间地位对等。服务监听方、连接发起方和请求执行方只是一次连接或调用中的
角色，不形成主节点和从节点。

## 2. Space

```text
Space {
  spaceId
  members: Set<nodeId>
}
```

Space 只负责三件事：

```text
确定哪些 CoreNode 属于同一个协作范围
确定哪些已认证连接可以承载 Space 流量
确定持久化数据应当在哪些 CoreNode 之间持续同步
```

Space 不表达执行位置，也不表达数据归属。业务副本由具备 `storage.provide` 且实际
提供 Core 存储服务的成员保存和同步。Edge 的控制状态、自身配置和业务使用边界见
[Edge 架构](edge-architecture.md)。

### 2.1 发现与加入

发现、配对和加入设备空间使用两个明确步骤：

```text
发现一个可连接的 Operit
  -> 使用现有配对握手建立直接信任
  -> 用户明确选择是否加入对方设备空间
  -> 双方通过普通 Link call 采用同一个 Space 投影
  -> 双方开始交换成员可达信息和持久化同步操作
```

配对完成后不会自动加入设备空间。加入和退出不是新的 Link 协议族，也没有
`space/join-request` 一类协议路径；它们是 `RuntimeRemoteLinkService` 上的普通 service
call。配对只建立两个节点之间的直接可信连接。Space 成员关系使请求可以经过其他成员逐跳
到达目标节点，但不会把中间节点与目标节点伪装成直接配对关系。

获准加入同一 Space 后，连接管理器会沿已有空间路由协商短期连接凭证，在预算内自动
探测并补充成员直连。自动连接不新增人工配对记录，撤销成员资格会撤销对应连接授权。
配对、连接、空间组网和实时拓扑的职责见 [自动连接架构](device-space-automatic-connections.md)。

加入申请只允许合并一个与目标不同的源空间。申请人发现目标与其本地 `spaceId` 相同时，
无论本地是否出现在对方快照中都不再提交申请：成员一致说明已经是成员，成员不一致则是
成员表分裂，走对账而不是全新的 `AdmitSpace` 审批。网关侧同样拒绝
`sourceSpaceId == targetSpaceId` 的提交（存量记录仍可取消）。此外，所有本地控制命令
在写入同步日志前先做字段校验，避免一条无法回放的命令永久破坏该空间的控制面状态物化。

成员表分裂通过共享空间对账（`node.space/reconcileSharedSpace`）收敛。控制日志是唯一
权威：双方交换各自持有的该空间控制操作，只接受**对方自源**（`originDeviceId` 为对端）
且属于该空间的操作，去重后并入本地日志，再各自重放合并日志得到一致的策略状态。收敛后
每端把**对端**的成员记录改写到策略一致（本机自己的成员身份不因网络消息改写：发起方在
策略排除自己时按显式退出处理，宿主侧只报告收敛结果）。之后正常流程即可继续：策略仍
承认该设备时无需任何新审批，策略已排除时设备以干净状态重新走标准加入流程。

退出设备空间只重写本机成员记录，保留完整业务数据和直接配对记录，并创建新的单设备
空间。直接配对设备会先双向交换设备空间投影；只有双方 `spaceId` 相同，才继续交换聊天、
配置、Binding 和文件操作。因此退出状态可以传播，但退出后不会继续跨空间同步业务数据。

每个身份首次启动时都会创建一个单设备空间，初始名称使用该设备的显示名称。用户可以
独立重命名设备空间；退出共享空间后，新建的单设备空间同样使用本机设备显示名称。

一个经过配对凭证或空间连接凭证认证的直接通道称为 Peer Link。多个 Peer Link 组成
Space 的实际网络拓扑：

```text
A -------- B -------- C
|                     |
+--------- D ---------+
```

节点通过相邻 Peer Link 发布自己知道的 Space 成员和距离。每个节点据此维护内部
RouteTable。RouteTable 是运行时实现，不是领域概念。

## 3. Binding

Binding 使用业务方法声明的不透明 key：

```text
Binding {
  key
  nodeId
  generation
}
```

它只表达一句话：

> 这个 key 对应的下一次路由执行由哪个 CoreNode 完成。

Binding 层不知道 key 是否来自聊天、任务或其他业务对象。聊天路由直接使用现有 `chatId`
作为 key，但该含义只存在于 Chat 业务代码和方法注解中。Binding 不表示业务数据位于目标
节点；Agent、聊天、消息、记忆、工具结果、配置和 Binding 本身都由 Space 持久化同步
服务复制到获准参与业务存储的成员。

同一个 Agent 的不同聊天可以绑定不同 CoreNode。切换 Binding 不会移动 Agent，也不会
移动其对话。Agent 在当前工具调用上下文中已经拥有 `chatId`，因此切换工具只需要目标
`nodeId`：

```text
list_core_nodes() -> { currentNodeId, nodeIds }
switch_core(nodeId)
```

`list_core_nodes` 只读取本机已经同步的 Space 成员视图。Agent 使用它获得精确节点 ID，
不引入 EnvRegistry、设备选择器或新的绑定概念。每个成员的 `reachable` 与设备面板同源：
只要当前 Peer Link 图能解析出路由计划（含直连的 1 跳）即为可达；`relayHops`/`relayPath`
仅对多跳成员填充。

`switch_core` 在调用时按同一份路由视图校验目标：目标不是 Space 成员或当前不可达时，
工具直接返回失败，而不是让切换在回合结束后异步落空。目标引用可以是完整节点 ID，
也可以是成员名、用户名或唯一 ID 前缀：解析按精确 ID、精确名称、大小写不敏感名称、
唯一前缀的顺序进行，重名或前缀歧义时返回候选列表而不猜测；校验通过时工具返回解析后
的规范 `node_id` 标记，真正的 Binding 提交与目标端续跑发生在本回合完成之后。

每个需要路由的业务 key 必须有一条 Binding。创建可执行聊天时，Chat 仓库单独写入
`Binding(chatId)`。每次比较写入成功后 `generation` 单调递增，它同时标识目标节点即将
执行的 continuation。Binding 缺失或指向非 Space 成员时，请求返回明确错误。

Flutter 聊天输入框在当前设备执行对话时不显示设备后缀；远程执行时显示目标平台和
离线状态。该提示来自 `BindingRouteStatus`，表示对话的执行节点，不表示模型推理位置
或请求是否需要联网。

Binding 的冲突顺序复用持久化同步操作的设备序列和向量时钟。同步元数据不是 Binding
的业务字段。

## 4. 两条独立的数据路径

### 4.1 持久化同步

成员资格、网络可达性和存储授权是三件不同的事。内置 `admin`（通过 `*`）、`user` 和 `relay` 角色均具有 `storage.provide`。
新成员采用默认 `user` 角色后即可参与业务副本同步。业务副本同步（聊天、配置、Binding
日志、对象与文件）只在双方都具备 `storage.provide` 且实际提供 Core 存储服务时运行；
后台任务和接收端均检查当前授权。中继同样保存业务副本，撤权后不能继续接收
业务副本或 blob。

授权变更通过独立的同空间控制交换传播，不依赖业务存储授权，也不推进业务同步
时钟，避免非存储节点先收到较新的权限命令，日后授权时漏取较早的业务记录。
Edge 保留设备身份、配对凭证和必要的成员/权限/审批本地状态；这些不构成空间业务
副本，亦不自动生成业务同步日志、设备索引或同步时钟。旧 Edge 日志只有在确认
全部属于成员展示元数据和权限命令、且权限已持久保存后，才允许精确退役；遇到
未知或业务记录不自动删除。显示聊天的按需读取/内存缓存不等于申请存储角色。
受限 Edge 的后续职责收窄见 [Core 托管入口方案](edge-core-entry-protocol.md)。当前同步已
接入版本/报文上限协商、endpoint 逐条权限导出和发送预检，仍声明 `localReplay`。
托管授权与权威移交尚未完成，本节所述控制交换和本地校验仍然适用。


`SpacePersistenceSyncService` 是 CoreNode 启动后长期运行的服务。它经认证路由与可达成员持续交换本地操作日志和向量时钟：

```text
preferences
chat
object data
agents and memories
tool calls and tool results
Binding
execution completion records
```

节点断开后保留自己的操作日志；重新连接时从双方时钟差异继续同步。同步不是由用户
触发的一次事务，也不依赖当前 Binding。

全量交换由变更门控调度，空闲设备不重复搬运未变化的状态。每个同步周期对每个可达
成员先发送一次常量大小的 `syncClockDigest` 探针（本机写出操作的时钟摘要）；不支持该
方法的旧对端回退到完整 `syncClock` 探针并做同样的摘要比较。仅当下列任一条件成立
才执行投影交换、控制交换和业务复制：对端时钟摘要相对上次完成的交换发生变化；本
节点自身状态摘要（本机写出的复制日志时钟、被投影的控制操作计数、设备偏好 revision）
发生变化——被投影的操作不推进日志时钟，该计数保证中继学到的授权变更由投影方主动
推送给其余成员；或上一次与该对端的交换失败且退避已到期。应用对端操作只会推进该
origin 在本地的已知序列，不计入这两个摘要：否则任一成员写入都会让所有邻居重开一轮
没有内容可交换的全量 pass。成员之间按可达路由直接同步，失联期间落后的成员在重新
可达后从持有该 origin 的成员处拉取。Space 快照导入的拓扑记录只落盘、不以本地 origin
重新发布，避免每轮快照交换把各成员公告互相回写成新操作；本机直连公告在任一链路临近
过期时整组刷新并只写一条记录。插件存储句柄的打开/关闭不写入数据，因此不作为变更
信号。探针仅发往存储复制已获准的对端，非存储成员保持直接交换以继续接收授权。失败按
对端指数退避（2 秒起、60 秒封顶），成功后复位，避免版本不匹配或缺 blob 的节点按周期
重付全量代价。

同步页按字节与条数双重上限导出：单侧一页最多 `DEFAULT_SYNC_PAGE_BYTES`（4 MiB）；
插件存储只物化被选中的载荷，所以一次导出不会随积压大小放大。一次
`SyncApplyOperations` 的合并操作集仍可能超过连接的编码消息上限，发送前按操作边界再切成
多条消息（事务不拆开）。一个同步回合持续换页直到某次交换为空，历史完成标记只由这条空页
携带；单回合页数有上限，持续写入的设备不会把一回合无限拉长。单条操作自身超过上限时，
本端直接以 `SYNC_OPERATION_TOO_LARGE` 报错；链路层把超限与鉴权失败分开报告为
`PEER_MESSAGE_TOO_LARGE`，不再伪装成安全错误。

Runtime 文件的归属由 `RuntimeStorageLayout` 中的路径定义直接声明：

```text
RuntimeStoragePathDefinition {
  path
  ownership: Space | CoreNode | Ephemeral
  shape: Exact | Tree | RelativeFile
}
```

`RuntimeStorageRepository` 读取这份结构化元数据决定写入是否记录同步 operation。
`RuntimeFileSyncStore` 只处理已经声明为 Space 的文件，不维护 Skill、ToolPkg 配置、
USER.md、浏览器数据或临时目录等业务路径清单。未知路径和结构不合法的路径直接报错。

下列数据保持节点本地，不进入 Space 持久化同步：

```text
CoreNode 身份私钥
两两配对密钥和 session
HostManager 平台状态
本机监听地址
应用界面缩放（Ctrl + / - / 0，通过 RuntimeStorageRepository 保存为 CoreNode 本地状态）
本机平台能力和临时交互句柄
```

### 4.2 实时 Core 传输

实时传输承载：

```text
Core call
Core watch
Core push
stream event
Agent turn continuation
Host interaction response
Space 路由控制消息
```

它不负责复制持久化业务数据。实时 continuation 可以要求目标节点先应用到指定同步
时钟；该时钟只是交接屏障，不表示数据迁移。

## 5. 转发层

现有 `CoreCallRequest`、`CoreWatchRequest`、`CorePushRequest`、`CoreEvent` 和
`CorePushItem` 保持不变。经过 Peer Link 时只增加一个外层：

```text
RoutedLink {
  spaceId
  targetNodeId
  ttl
  payload
}
```

`payload` 是现有 Link 消息或 Space 控制消息。外层不携带 chatId、Binding、envId、
文件路径或 Host 配置。

请求路径为：

```text
origin -> next peer -> ... -> target CoreNode
origin <- next peer <- ... <- target CoreNode
```

响应沿正在等待的逐跳调用链返回。标准 Link 的 `requestId` 和 `pushId` 继续
标识逻辑调用与流，不建立第二套流身份。

### 5.1 RouteTable

每个 CoreNode 保存 Space 拓扑，第一跳必须是当前活跃且获准承载该 Space 流量的直接
Peer Link。心跳过期、连接关闭或策略断开时撤销对应连接与本机拓扑边；本机只发布自身
连接事实，远端公告不能证明本机第一跳在线。

链路公告包含方向、生命周期和质量测量。路由按有效边计算加权最短路径，等价路径使用
确定的第一跳顺序。具体代价、公告校验与共享订阅规则见
[路由与分发](device-net-routing-distribution.md)。

路由结果随设备投影与 `list_core_nodes` 暴露给上层。非本机直连的状态标记为
`Announced`，表示由其他成员宣告。`ttl` 每转发一次减一；无有效路径、TTL 用尽或目标
不属于 Space 时属于路由失败。当前实现与目标约束的差异统一记录在
[Link 架构的实现待清理项](link-access-architecture.md#9-当前实现的待清理项)。

转发期间先取得路由和连接句柄，释放互斥锁后再等待网络响应。

### 5.2 Call

每一跳向 nextPeer 发起一个下游 call 并等待结果。目标节点解开 RoutedLink，把原始
`CoreCallRequest` 交给自己的 `LocalCoreProxy`。响应沿原调用栈逐跳返回。

### 5.3 Watch

每一跳在 nextPeer 上打开同一个逻辑订阅，并把下游 `CoreEvent` 按顺序写给上游。上游
关闭、下游完成或 Peer Link 断开时，该跳释放对应订阅。

Binding 不参与普通 watch 转发。持久化聊天界面优先观察本地同步数据；明确观察某个
CoreNode 实时状态的 watch 才发送到该节点。

### 5.4 Push

每一跳固定打开时解析出的 nextPeer，并保持同一 `pushId` 内的 sequence 顺序。关闭
上游 push 时，该跳关闭下游 push。路由中断返回流错误，不把同一个 push 静默改送另一
节点。

## 6. 请求路由

本地 App 始终首先进入本机 CoreNodeRouter：

```text
Flutter / CLI / App
  -> local CoreNodeRouter
       -> ordinary request
            -> LocalCoreProxy
       -> annotated Binding request
            -> Binding(key)
            -> target CoreNode
       -> transport-directed CoreNode request
            -> target CoreNode
```

聊天历史读取、配置编辑和其他持久化数据操作在本地 Core 执行，由持续同步传播。只有
模型执行、工具循环、取消当前执行和实时执行状态进入 Binding 路由。

整段会话删除属于本地持久化操作，不要求存在 Binding，也不要求执行节点在线。退出 Space
不删除业务历史；退出后本地提交的删除在重新加入时通过既有 SQL 操作日志传播。会话 ID
的删除是终态，由 SQL owner 在同一事务内删除历史并记录删除事实。迟到的消息、快照或
Binding 不能重建该 ID；新建或恢复会话必须使用新 ID。收到同步删除的节点停止该会话
的本地生成且不保存半段回复，清除选中状态和待发送队列，不影响其他会话的执行。

请求类型由真实 Core 方法上的 `#[operit_core_route(...)]` 声明，经 typed Core codegen
生成，不通过对象名、方法名或路径字符串猜测业务含义。Flutter、CLI 和其他客户端仍调用
普通 Core 方法，不创建 Binding 引用路径。请求显式携带 Binding key 时直接使用；未携带
时，本机 `CoreNodeRouter` 调用注解声明的 resolver 读取当前 key，把 key 注入真实请求后
再选择 Binding 目标。未标注的方法始终留在本地 Core。

## 7. 工具边界切换 CoreNode

切换 CoreNode 直接携带当前运行上下文续接，不触发会话总结或上下文压缩，也不以压缩成功作为切换前提。切换前的生命周期只检查执行所有权；上下文压缩仍由独立的自动阈值或用户手动操作触发。

当前模型工具循环在同一个进程内从工具结果直接进入下一轮模型请求。CoreNode 切换必须
发生在下面这个边界：

```text
工具调用已经完成
工具结果已经持久化
下一轮模型请求尚未发起
```

完整流程：

```text
Binding(chat-1) = node-A

1. node-A 的模型产生 switch_core(node-D)
2. node-A 验证 node-D 是可达的 Space 成员
3. node-A 在一个事务内持久化 assistant 工具调用、工具结果、chat metadata 和同步操作
4. 响应业务向 Router 返回只包含目标和不透明 payload 的 route transition
5. Router 比较写入 Binding(chat-1) = node-D，得到新的 generation 和 operation
6. Router 把 Binding record 和 operation 放入 Link route context，把不透明 transition 作为业务参数发送到 node-D
7. node-D 的 Router 在调用业务恢复方法前应用并校验 Binding operation，但不提前推进持久化同步 clock
8. node-D 的响应业务只接收 Link 定义的 route key/generation，等待 requiredClock
9. node-D 加载已同步 assistant 消息并使用 switch_core 的工具结果发起下一轮模型请求
10. node-D 的输出事件继续写入原来的逻辑响应流
```

`requiredClock` 是持久化同步屏障。execution generation 来自 Binding 比较写入，不复用
模型进程内部的 execution 或 round 身份。

Router 在比较写入前验证目标属于 Space 且 Link 路由可达。Binding 的比较写入成功后，
它就是新的唯一执行位置；后续持久化同步屏障或 continuation 失败必须返回明确错误，不
自动把 Binding 改回源节点。

用户手动选择执行设备时，若原 Binding 指向的远端节点已不可达，执行离线接管：仍然验证
目标是可执行且可达的 Space 成员，然后比较写入新的 Binding，并将操作安装到目标节点。
此过程不调用原节点的 `beforeChangeRoute`，也不等待原节点的文件同步边界或文件齐备；
原节点离线时，这些条件不能成为收回对话归属的前提。接管使用目标已有的同步副本，
不自动恢复或续跑旧任务，未同步的数据和文件仍需原节点重新上线后同步。

在线原节点仍执行空闲检查和文件准备。Agent 发起的 `requestChangeRoute` 属于任务交接，
始终执行正常交接流程，不能通过离线接管绕过运行状态检查。离线接管不代表能够向断网
设备即时发送停止指令；新的归属通过已有 Binding 同步传播，后续路由按新归属执行。

### 7.1 单一执行者

每轮模型请求开始前，CoreNode 必须确认 `Binding(chatId)` 指向自己。Binding 更新使用
当前值比较写入，只有当前执行节点能够提交 Agent 发起的切换。旧节点观察到 Binding 已
改变后不得继续下一轮模型请求。

目标节点按 `(chatId, executionGeneration)` 识别 continuation。进程内集合只记录正在执行的
generation；启动前读取 assistant 消息的 `completedExecutionGeneration`，已经完成
相同或更高 generation 时直接返回，不重复调用模型或工具。

正常完成时，Binding Store 以不透明 key、当前节点和 generation 建立本地执行门控；门控
持有期间，最终 assistant message、结构化 parts、chat metadata、
`completedExecutionGeneration` 和同步操作在同一个 SQLite 事务内提交。Binding
Store 不读取任何 Chat 类型或表。

### 7.2 响应流连续性

响应流属于一次用户发起的 execution，不属于执行 CoreNode。最初接受请求的
CoreNodeRouter 保持上游流；当前执行节点只产生该 execution 的后续事件。

发生切换时，当前执行节点把 handoff 结果返回给 origin router，origin router 根据新的
Binding 打开下一段 continuation，并把事件继续写入同一个上游 stream。多次切换不会
形成 A -> B -> C 的永久转发链。

## 8. 现有模块职责

| 模块 | 职责 |
| --- | --- |
| `operit-store` | 操作日志、收据、Binding 与各存储 owner 的提交；拓扑记录与确定性路由计算 |
| `operit-link` | Call、Watch、Push、事件、错误和流的协议契约 |
| `node/peer-link` | 认证连接承载、心跳、请求关联和连接生命周期 |
| `node/runtime` | 配对与成员策略、CoreNodeRouter、逐跳转发、共享 Watch 与同步调度 |
| `operit-proxy-local` | 本机类型化代理与业务分发 |
| `runtime/application` | 单节点业务运行时、模型工具循环与 handoff |
| `application/core` | 组装 Core、Proxy、Node 与 Host 的应用树 |

路由分类、Binding resolver、transition 和 resume 由真实 Core 方法注解声明。
transition / resume 仅进入内部 dispatch 与路由元数据。Router 处理不透明的 Binding key
和 Link 请求，业务方法及 continuation 内容由业务 owner 解释。

同步服务先交换认证的空间控制投影，再对可达成员执行获准的数据交换；接收、物化与提交
规则见 [持久化同步](sync-architecture.md)。跨平台能力通过 Host API 与既有 Flutter
bridge 提供。

## 9. 安全与成员边界

每一跳只接受已配对 Peer 的签名流量。收到 RoutedLink 后必须验证：

```text
当前节点属于 spaceId
上一跳属于 spaceId
targetNodeId 属于 spaceId
payload 类型允许在该 Peer Link 上转发
```

中间节点保留真实上一跳 session 作为审计来源。目标 CoreNode 获得 origin nodeId 和经过
的相邻 session 审计记录，不能把所有多跳请求折叠成最后一个中继节点的控制者身份。

设备身份、配对 secret 和 Host 授权保持节点本地。Space 成员资格不授予其他节点直接
读取本机文件或终端的能力；只有在该 CoreNode 上执行的 Agent 工具通过本机 HostManager
访问这些能力。

## 10. 必须保持的约束

```text
一个 CoreNode 只有一个 OperitApplication 和一个 HostManager
获准提供 Core 存储服务的 Space 成员之间持续同步持久化业务数据
Binding 只决定 chat 的下一步执行节点
Binding 改变不移动数据
工具结果持久化完成后才能交接下一轮模型调用
一个 chat 的同一执行轮次只有一个 CoreNode 可以推进
转发只复用已有 Link call/watch/push 身份
两两配对仍是所有直接网络信任的基础
路由和网络等待期间不持有全局 Core 互斥锁
Binding 目标不可达时由发起设备原子接管，显式设备调用仍返回明确错误
```

最终关系是：

> Space 把多个已配对 CoreNode 组成同一个持续同步网络；Binding 决定一个聊天的下一步
> 在哪个 CoreNode 执行；实时转发层把现有 Link 调用和 Agent continuation 送到该节点。
