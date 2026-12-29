# MOSS 多库与跨设备查询

[扩展总览](moss-extensions.md) · [长期关注](moss-lifecycle.md) · [只读 Markdown 示例](../plugins/packages/examples/moss_markdown_memory/README.md)

## 选择要查的资料

假设桌面机有读书笔记，服务器有实验手册，两边的 MCP 都叫 `paper`。两份资料都支持 `moss_recall(query)`。在各自部署设备上明确把它们绑定为 `books` 和 `lab`，发起端用同一个资料库名指定想查的内容。服务注册名只在部署端解析。另一份私人日记即使包含相同关键词，也必须被明确选入才会收到该次查询。

每个名称都代表用户认可的一份资料。名称相同并不能证明数据相同。只有愿意把同一搜索词交给其中任一副本时才用 `auto`。需要区分两份资料就给它们不同的名称。固定节点用完整 ID，不能用显示名。资料库使用同一 Space 的成员身份和现有执行权限。加入空间后，无需再在服务器上逐台登记查询设备。

## 两端配置示例

先查看 `operit2 cli --json extension moss devices` 取得真实设备 ID。命令中的尖括号为占位符。安装 MCP 后用 `extension moss inspect` 确认对应的本机服务存在。

部署端将服务绑定为手册库，只需配置一次。

```sh
operit2 cli extension moss library lab on <server-node-id> paper --yes
```

发起端选择读书笔记和远端手册。远端库在发起设备上的本机服务用 `-` 表示留空。

```sh
operit2 cli extension moss library books on <reader-node-id> paper --yes
operit2 cli extension moss library lab on <server-node-id> - --yes
operit2 cli --json extension moss explain library:lab
operit2 cli --json extension moss probe library:lab
operit2 cli --json extension moss query library:books 纸桥
operit2 cli --json extension moss search books,lab 纸桥
```

`explain` 不启动服务，只展示本机能核实的授权和可达性。连接器的 `unverified` 表示没有现场验证。未指定服务时无法从安装名推断真实资料。`probe` 不携带查询词，可以启动已绑定服务，核对其操作签名。单次 `search` 只接收显式点名的库，不保存一份新的长期授权。

如希望在主对话中使用固定组合，先在发起端创建。组合内每项记录当前绑定版本，模型看不到服务配置，不可提交任意成员或原始 RPC。

```sh
operit2 cli extension moss group experiment books,lab --yes
operit2 cli --json extension moss explain group:experiment
operit2 cli --json extension moss query group:experiment 纸桥
operit2 cli extension moss group experiment - --yes
operit2 cli extension moss library lab off --yes
```

最后两条分别移除组合和本机授权。部署端的同名绑定要在部署端关闭。移除组合不会删除原始资料或停用本机的各个库。一个库改绑、停用、删除后重建，原组合都不能继续使用，必须重新设置组合。每个库名限 1–32 个文字、数字、短横线或下划线。组合包含 2–4 个不同的库。单次检索允许 1–4 个库。不允许通过 `*` 查询所有资料。

## 如何读取结果

| 字段 | 含义 |
| --- | --- |
| `complete` | 只有所有指定库均返回可用答复或明确空结果，且没有截断时才为真 |
| `coverage` | 每个被选库各一行，记录状态。有效答复包含执行节点、绑定修订和结果位置 |
| `answered`、`empty` | 有答复或服务明确报告空集合。自然语言「没找到」仍按文本回复处理 |
| `offline`、`not_authorized_or_unbound`、`unavailable` | 离线、未选择或未获执行许可、调用未取得可用结果。不能据此认定库内没有资料 |
| `grant_changed`、`invalid_response`、`truncated` | 权限或配置已变化、响应不可核验、内容截断。失去资格的正文会被丢弃 |
| `results` | 完全相同的有效载荷合并为一份，保留所有来源名称。不同载荷中的局部重复仍需按原件核对 |
| `contentDigest`、`bindingRevision` | 本次返回内容的 SHA-256 和服务绑定版本。都不能证明外部原件的版本或两个资料库互为副本 |

例子中只查到 A 的三枚硬币、手册显示离线时，应明确说还缺 B 的结果。不能自行转查日记，不能把上次手册的六枚视为本次已核实。

## 实现边界

- [目录](../core/crates/runtime/application/src/services/MossExtensionCatalog.rs) 用一份声明生成面板操作和 MCP 服务签名。原有 15 个操作仍用原 ID。新增命名库固定使用 `moss-memory` 的 `moss_recall(query)`，只收一个 1–200 字的查询词。
- [资料库](../core/crates/runtime/application/src/services/MossLibraries.rs) 与 [覆盖报告](../core/crates/runtime/application/src/services/MossLibraryResults.rs) 只在查询端拆分组合。每份库独立执行探测和一次正式查询，配置与权限分别验证。单库模式的自动选择仍只交给第一个可用目标。已发给外部系统的查询无法由本机撤回。
- [分发](../core/crates/runtime/application/src/services/MossExtensionQueries.rs) 保持现有 DeviceTools 直连身份、Space 成员与角色、接收端配置与实时 MCP 签名校验。远端只接收具体资料库，不接收组合授权。查询过程中更改组合会使整份组合失效，更改个别库会使相应资料失效。
- [权限说明](../core/crates/runtime/application/src/services/MossExtensionExplain.rs) 区分本机原生模块、`toolpkg:包名`、连接器、`library:名称` 和 `group:名称`。只读查询沿用普通 MCP 执行器的 WRITE 审批级别。`WorkspaceWrite` 可要求非文件类操作审批。没有审批人的 CLI 会话不能凭一次探测取得执行授权。独立聊天权限和其他插件权限不会因为 MOSS 关闭某个库而消失。
- 启用的单库和有效组合按注册工具、前台状态、当前模型能力、工具列表和权限提供给主对话。通过 `query_moss_extension` 的 `id` 和 `input` 调用。后台、普通对话与直接 SDK 请求不能借此查询。
- [MCP 回放](../tools/testing/moss_libraries_replay.py) 记录三份独立资料实际收到的业务查询。[双节点回放](../tools/testing/moss_space_replay.py) 在本机回环 TCP 上运行两个临时 Core，使用真实配对、入空间、授权、断线与恢复流程。仅使用合成资料，不复用开发身份。
