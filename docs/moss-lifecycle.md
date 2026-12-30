# MOSS 长期关注与分来源学习

[架构](moss-architecture.md) · [记忆](moss-memory.md) · [扩展](moss-extensions.md) · [多库查询](moss-libraries.md)

## 什么时候建立关注

「有空想做个桌面伙伴」可以作为一次普通讨论。「替我留意这套桌面伙伴，等 F2 能离线、整套低于 600 元再告诉我」才表达了持续关注的意图。模型通过主对话的 `manage_moss_memory` 提交结构化决定，Core 复核来源和权限。条件不清或存在多种计价口径时要先澄清。

一条关注有自己的 ID、标题、理由、条件历史、观测记录、状态和版本。它不创建定时任务、监控网页、后台运行模型、发送通知或执行购买。新证据来自用户当前明确提供的内容或本机 CLI。外部服务的返回内容不会自动转为关注证据。

本机 CLI 通过 `extension moss` 访问当前身份。记录使用 `runtime/moss/interests.preferences.json`，由 [MossInterestStore](../core/crates/persistence/store/src/MossInterestStore.rs) 原子修改。不会写入成长 Git 或复制到 Space。外部服务、原聊天历史和同步过的聊天副本分别遵循自己的保存规则。

## 一次实用的复评

以下为 PowerShell 示例。先用 `operit2 cli extension moss interest help` 查看说明。每个写命令使用上一步返回的版本，读命令不会消耗一次建议。

```powershell
$rules = '[{"key":"totalCNY","op":"lt","value":600},{"key":"offline","op":"eq","value":true}]'
$one = operit2 cli --json extension moss interest create desk '桌面伙伴' '全套价格和离线能力还不合适' $rules --yes | ConvertFrom-Json
$two = operit2 cli --json extension moss interest observe desk $one.version F2 '离线实测' '{"offline":true}' --yes | ConvertFrom-Json
$three = operit2 cli --json extension moss interest observe desk $two.version F2 '套装报价' '{"totalCNY":690}' --yes | ConvertFrom-Json
operit2 cli --json extension moss interest compare desk '[{"key":"totalCNY","op":"lt","value":900}]'
operit2 cli --json extension moss interest review desk --at $three.updatedAt
$four = operit2 cli --json extension moss interest observe desk $three.version F2 '套装报价' '{"totalCNY":579}' --yes | ConvertFrom-Json
operit2 cli --json extension moss interest read desk
```

报价 690 在单次比较里满足 900 的假设。长期上限仍是严格低于 600，恰好 600 也不通过。F2 的 579 元报价与同一版本的离线实测同时有效时，`state` 为 `met`，差额 `targetMinusValue` 为 21。没有测过噪声就不能宣称安静。

| 操作 | 参数与含义 |
| --- | --- |
| `list`、`read` | 查主题和历史。可带 `--offset N`，每页最多 12 条。历史按修订倒序排列 |
| `create` | 新 ID、标题、暂缓理由和条件数组。重名会拒绝 |
| `revise` | ID、当前版本、新理由和整组新条件。历史决定仍可查 |
| `observe` | ID、当前版本、对象型号或配置、稳定来源名和事实对象。可带 `--at MS` 与 `--expires MS`。时间单位为 Unix 毫秒 |
| `review` | 按当前资料复评。带 `--at MS` 时只用当时已经记录的决定与资料，仍服从现在的撤回和来源有效性。历史状态字段 `currentStatus` 表示当前许可状态 |
| `compare` | 临时指定已有条件的替换值。返回 `standingDecision`、`standingState` 和 `hypotheticalConditions`。不持久化，也不产生提醒 |
| `withdraw` | ID、当前版本、证据版本。清掉这次观测的值，保留必要的字段位置和撤回时间，防止旧值复活 |
| `offer` | 在允许一次回顾时，按当前版本领取建议。重复结论、冲突、暂停、已取消和未开启重逢提示都不能领取。领取不代表用户已阅或采纳 |
| `pause`、`resume`、`cancel` | 暂停、继续和结束。暂停时禁止新增证据或修订。结束后不接受新观测或恢复 |
| `forget` | 删除本机这条关注。再次使用同名 ID 时，新版本不会被旧指令覆盖。原对话和服务原件不随之删除 |

CLI 变更都要有 `--yes`。除创建外，写操作还需要 ID 和当前 `version`。版本由当前身份的关注集合分配，不能自行推算下一个版本。关闭 `interests` 后，本机仍可用 `list`、`read`、`cancel` 和 `forget` 管理原记录。

## 证据如何计算

列表先核验最初决定和当前决定的来源，再按查询条件和页码选出本页的关注，最后只复评这一页。更新时间相同的记录按 ID 排列。失去原文的记录不会通过标题搜索命中。用户仍可在本机按 ID 找到这类记录，标题保持隐藏。详情页先按版本定位，再读取本页的决定与观测内容。两类列表都保留原有的总数和翻页位置。

- 条件名要唯一。整数支持 `lt/lte/gt/gte/eq`，短文字和布尔值支持 `eq`。保持前后类型和单位一致。不同配置使用不同 `variant`。
- 同一配置、字段和来源按观测时间选最新一条，观测时间相同再按版本排序。过期或撤回发生在选取之后，旧报价不会自动成为当前报价。另一份独立资料可以单独提供证据。
- 一份配置内所有条件同时为真才算通过。多个来源的同一事实互相矛盾时列为 `conflict`。不足为 `unknown` 或 `partial`，已知未达标为 `blocked`。逐个查看 `variants[].checks[]` 可以区分不同配置。存在一份完整通过的配置时，整体结果为 `met`。
- 主对话改动需要本轮用户原文中的直接指令或证据片段 `quote`。宿主提供提交 ID 和时间，Core 核对 `host.moss.turn`、原始选中版本、摘要与当前可见性。引用、附件、临时假设和未经确认的模型推断不能代替原话。结构化参数由模型解释，来源校验无法替代对型号、语义和单位的人工核对。
- 决定原文丢失或不再匹配时返回 `source_changed`，不继续使用该决定。证据失效时不再显示原内容。模型读取、当前条件判断、历史复评和领取建议使用相同的校验。
- 默认不主动打扰。开启 `initiative` 和 `interests` 后，用户主动询问近况或灵感时，主对话最多收到一个候选 ID 和版本。模型用 `offer` 领取，再说明证据和剩余未知项。当前去重范围为本机同一身份，不保证跨设备全局仅一次。

## 模型接口

命令通过 `manage_moss_memory` 的 `command` JSON 字符串传入。长期关注使用 `kind=interest`，操作名位于 `action`。历史回看用 `review` 的 `asOf`，单次试算用 `review` 的 `overrides`。普通聊天和后台任务均不开放该入口。读取按 READ 校验，变更按 WRITE 校验。模型不能指定执行身份、原话时间戳、提交摘要或工作节点。

记忆检索可用 `{"kind":"recall","query":"窗台剧院"}`。它只返回当前许可的少量用户发言和时间。完整历史定位仍使用原有 `history`。关闭情景回忆会停用自动检索和 `recall`，不删除对话。

## 学习与访问

```powershell
operit2 cli --json extension moss inspect
operit2 cli extension moss learning personal off --yes
operit2 cli extension moss learning projects on --yes
operit2 cli extension moss learning personal on --yes
operit2 cli extension moss learning projects linked --yes
operit2 cli --json extension moss explain projects
```

自动学习总开关仍然有效。停学和读取已存笔记各自控制。个人偏好要有个人记忆来源与个人学习许可。项目经验要有项目来源与项目学习许可。项目学习默认 `linked`，关闭个人记忆来源时一同暂停。明确设置 `projects on` 后允许项目独立学习。`personal off` 只停止偏好学习，已保存的可读偏好仍可使用。

[学习策略](../core/crates/runtime/application/src/services/MossLearningPolicy.rs) 分别维护有效起点和会话修订。候选、已整理经验、每周回顾与模型返回都要检查适用范围。恢复后不采用暂停期间的事件。原有的技能证据门槛、人工确认、普通聊天共享、Space 同步和工具审批各自生效。

## 主对话与 CLI 的执行线程

`link session` 的本地 `call` 通过已有 `SharedLocalCore` 派发。宿主工作线程执行生成的 Core RPC，交互终端负责读写请求与回执。Windows Debug 下，直接在主线程调用 `submitMossMessage` 曾耗尽默认 1 MiB 栈。修复后测试使用正常编译的二进制，不需要修改可执行文件的栈大小。

[主对话回放](../tools/testing/moss_chat_replay.py) 从真实 `submitMossMessage` 入站，使用回环 HTTP 模拟模型来确定下一步工具调用。提示生成、授权、消息持久化、来源校验和关注写入由真实 Core 完成。该测试覆盖工具协议，不评估某个在线模型理解自然语言的准确率。

## 对应源码和验收

- [本机关注命令](../core/crates/runtime/application/src/services/MossInterests.rs) · [复评](../core/crates/runtime/application/src/services/MossInterestReview.rs) · [临时比较和历史](../core/crates/runtime/application/src/services/MossInterestPerspective.rs)
- [长期检索](../core/crates/runtime/application/src/services/MossArchiveRecall.rs) · [内存索引](../core/crates/persistence/store/src/repository/MossRecallIndex.rs) · [跨摘要回放](../core/crates/runtime/application/src/services/MossArchiveRecallTests.rs)
- [CLI 双身份回放](../tools/testing/moss_lifecycle_replay.py) · [插件验收](../tools/testing/moss_plugins_replay.py) · [原生 JavaScript 验收](../core/crates/tool/services/src/tools/MossToolPkgAcceptance.rs)
