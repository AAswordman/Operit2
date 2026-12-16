---
name: server-connect
display_name: 服务器部署与连接
description: "通过 SSH 自动部署 Operit CLI、启动常驻 Core、配对并加入当前设备空间；支持域名、DDNS、动态 IPv4/IPv6 和已配对服务器地址更新。适用于手机连接服务器、远程安装和维护服务器连接。"
default_visible: true
---

# 服务器部署与连接

目标是让用户提供 SSH 登录信息后，由你完成安装、常驻运行、配对和入空间。使用已有终端工具与 Core 命令，不要求用户手动找下载包、抄验证码或在两端反复操作。

用户明确要求安装并配对已授权执行这一流程；沿用已经提供的地址、账号、端口及认证方式，只询问实际缺失的信息。密码只在 SSH / sudo 的交互式密码提示中输入，不拼进 shell 命令、脚本、环境变量或文件，不在回复中复述。SSH 主机密钥发生变化时停止并报告；首次连接核对指纹，不能关闭主机密钥检查。

## 执行方式

按“本机状态 → SSH 登录 → 远端准备 → 配对 → 入空间 → 退出核验”六个阶段推进。一个阶段只执行一组有关联的命令，读到结果后再推进；遇到明确错误就处理该错误，已经确认的版本、端口和节点 ID 直接复用。

- **复用一个 SSH 会话。**用 `terminal_open` 打开本机持久 Shell，在其中登录 SSH。保存返回的 `sessionId`，远端全部命令用这个 ID 的 `input` 提交，`get_screen` 读取。完成任务前保持该连接。`terminal` 是执行完关闭的一次性进程，不能用它为每条远端命令重开 SSH。
- **一批命令一次提交。**系统检查放在同一批，gateway 启动与状态读取放在同一批；配对后的 `peers` 与 `space join` 放在同一批；入空间后的 `refresh`、`space show` 与 gateway 状态放在同一批。每批末尾输出独立一行 `OPERIT_STAGE_DONE`，看到该标记才提交下一批。只收集下一阶段需要的字段，长结果用远端 Python 解析成单行 JSON 后打印，避免截屏丢失关键字段。
- **在远端 Shell 组织脚本。**已登录 SSH 后，`input` 中的文本直接交给远端 Shell。多行 Python 或 Shell 用 heredoc 提交；不再套本机 PowerShell 引号、`ssh '长脚本'`、本地输出重定向或临时文件读回来。文本脚本可在此会话写入远端临时目录；二进制才另开一个 SCP/SFTP 传输进程，结束后回到原 SSH 会话。一次传完需要的文件，不逐个检查脚本反复 SCP。
- **使用确定的命令。**版本是 `<二进制> cli --json version`，启动是 `<二进制> gateway start`，状态是 `<二进制> gateway status --json`。不运行无参数二进制，它会启动 TUI；不使用 `--version` 猜测接口。配对命令按下文直接调用，只有出现未知命令错误时才查询对应帮助，不浏览源码推测 CLI。
- **沿用可用配置。**`0.0.0.0` 和 `::` 是合法监听地址；构造连接端点时换成服务器可达地址即可，不因此重绑端口或重启 gateway。需要改配置时，从读取的完整 JSON 修改目标字段，保留 `updatedAt` 等其他字段。
- **按结果结束。**`input` 返回“已发送”只表示写入终端，继续读到阶段标记；`terminal_open` 的 Shell 在退出 SSH 后仍存在，最终用 `close` 显式关闭本次创建的所有终端。工具参数报错时按已返回的定义更正一次，不连续猜名称或参数。

## 本机能力与 SSH

本机命令使用应用默认启用的内置平台编辑器包：调用 `use_package({"package_name":"operit_editor"})`，再通过 `operit_editor:operit_editor({"args":[...]})` 执行参数数组。它调用现有 `Tools.SoftwareSettings.exec(args)`，进入当前 Core 的共享命令处理器；不在手机终端另起 CLI 或另一份 Core。下文所有“本机 Core 命令”均通过这个工具执行。

1. 读取 `args: ["--json","host","show"]`、`["--json","link","space","show"]`、`["--json","link","space","topology"]` 和 `["--json","link","peers"]`。保存本机节点 ID、空间 ID、Core 版本；操作期间保持当前会话运行在本机。
2. 加载 `use_package({"package_name":"super_admin"})`，按返回的工具定义调用 `list_terminals`，选择可用的 `profileId`，再用 `terminal_open` 创建持久交互终端。`terminal` 用于执行后关闭的一次性脚本，不用它代替持久 Shell。所有工具参数名以当前定义为准；`package_proxy` 的 `timeout_ms` 是顶层等待预算，不放进工具参数。检查 `ssh`、`scp` 是否可用；手机的终端发行版缺少客户端时，通过该发行版的包管理器安装 OpenSSH 客户端。没有可用终端时报告具体缺少的运行时或配置，不自行改写用户的默认终端设置。
3. 在这个终端通过 `input` 输入 `ssh -p <端口> <用户>@<地址>`，使用同一会话的 `input` 响应密码提示，用 `get_screen` 读取屏幕确认已进入远端。`input` 使用 `sessionId`，`input` 文本配合 `control:"enter"` 原子提交一行；多行脚本使用完整文本及结尾换行。首次连接时先比较 SSH 显示的指纹与可信指纹，匹配后才输入 `yes`；没有可信指纹时询问用户。不得使用 `StrictHostKeyChecking=no`、`accept-new` 或批处理探测来绕过核对。SSH 地址、用户名、路径必须正确做 shell 转义，不能把用户输入直接当命令。网络或认证失败时报告真实错误，不反复试密码。

## 下载、安装与常驻

通过 SSH 在一批命令中检查服务器的系统、架构、当前用户、Python、现有 `operit2` 和已有 gateway。已有同版本安装直接复用；已有运行实例沿用其账户、配置目录和身份。升级已有实例或更改已有监听配置前说明影响并取得对应授权，不创建第二套身份或强制停止现有进程。

用户明确提供本地开发版做配对实验时，使用其指定产物和安装范围：通过 SCP/SFTP 一次传输，远端核对提供的 SHA-256，在同一 SSH 会话设置 `OPERIT=<实际绝对路径>`，后续使用 `"$OPERIT"`。单文件开发产物只测试直接运行 gateway，不冒充正式完整安装，也不重新下载正式 Release。这个路径必须来自本次明确授权。

Linux x86_64 / aarch64 新安装使用随 Skill 附带的 `scripts/download_cli.py`：

1. 用 `["--json","skill","show","server-connect"]` 获取真实 Skill 目录。通过 VFS 读取脚本，再通过已认证的 SSH 会话写入远端临时目录，或使用 `scp` 传送。VFS 路径不是本地 shell 原生路径，不直接传给 `scp`。脚本只使用 Python 3 标准库。
2. 在远端执行 `python3 <脚本> --version <本机Core版本> --output <新的暂存目录>/operit2`。脚本自动匹配服务器架构，从官方 `AAswordman/Operit2` 的同版本 Release 下载 CLI，按 GitHub Release API 记录的大小和 SHA-256 校验后只写出可执行文件。**不要使用 GitHub 的 latest 接口**，预览版可能不是 latest。脚本不会覆盖已有文件，也不会安装或启动服务。
3. 用 `<暂存目录>/operit2 cli --json version` 检查二进制。正式 `cli install --source <二进制>` 要求同目录具备该发行版的完整运行时；当前 Linux 安装器要求 `operit-linux-ui/`，而附带下载器仅提取可执行文件，因此缺该目录时如实报告安装阻塞，不能创建空目录冒充运行时。取得完整发行包后执行安装，使用返回的真实路径。缺少 Python、网络访问失败、对应 Release 尚未发布或缺少 CLI 资产、命令能力缺失、二进制依赖不满足时，说明阻塞点，不宣称安装成功，不下载其他版本代替。其他服务器系统按官方对应发布包处理，不运行 Linux 脚本。
4. 在同一 SSH 会话保存实际二进制路径 `OPERIT`，一次提交 `"$OPERIT" gateway start`、`"$OPERIT" gateway status --json`、`"$OPERIT" cli --json link host show`、`"$OPERIT" cli --json link space topology`、`"$OPERIT" cli --json link space show`。后续命令均使用这个账户和同一个配置环境。新安装需要固定端口时，用 `link host set <完整配置JSON>` 修改读取出的配置，只更改用户授权的监听地址、传输和端口策略。默认沿用可用 HTTP / WS 监听的实际端口。

新安装常驻 Core 应在 SSH 退出后继续运行。需要开机启动时，为本次安装创建 systemd 用户服务，`ExecStart` 使用真实安装路径和 `gateway run`，不同时运行两个 owner。启用 linger、系统服务或开放公网防火墙需要相应授权；不能自行关闭防火墙或暴露其他服务。能 SSH 登录不代表手机可以访问 Operit 监听端口，按真实网络与安全组条件处理。

## 自动配对

服务器入口支持域名和 IPv4/IPv6。用户提供已绑定的域名或 DDNS 域名时，SSH 和 Operit 连接都保留相应域名，不把 DNS 查询得到的当前 IP 写入配对记录。SSH 入口与 Operit 入口可以是不同域名、端口；按用户给出的映射使用，不能仅凭 SSH 可以连接就假定 Operit 端口也可访问。域名的 A/AAAA 记录需要由用户现有 DDNS 随公网地址变化更新；仅填写域名不会自动配置 DNS 服务商或 DDNS。

通过 SSH 读取远端 `operit2 cli --json link space topology`，核对服务器节点 ID，并从 `link host show` 获取实际监听端口。通过手机可达的服务器地址构造端点：HTTP 为 `http://<服务器地址>:<端口>/link`，WS 为 `ws://<服务器地址>:<端口>/link`，TCP 使用实际地址和端口；IPv6 地址加方括号。不要使用 `0.0.0.0`、`::` 或服务器的回环地址作为手机连接目标。

域名示例：`https://operit.example.com:443/link`、`ws://operit.example.com:37195/link`、`tcp://operit.example.com:37195`；IPv6 字面量示例：`tcp://[2001:db8::10]:37195`。域名本身不加方括号。HTTPS/WSS 必须有可用的 TLS 服务，不能只更换 scheme。反向代理的公网端口和路径应使用用户的真实配置，不能拿服务器内部监听端口替换它。监听地址与远端连接入口分开处理，监听使用服务器本地可绑定的地址，不能把动态域名填进监听配置当作公网绑定地址。

已配对服务器从 IP 切换到域名，或用户更新其动态 IP 时，本机执行 `["--json","link","endpoint-set","<服务器节点ID>","<新端点>"]`，保留原配对和空间身份，再执行 `link connect <服务器节点ID>` 核验。`endpoint-set` 成功只表示地址已保存；已经在线的连接继续使用原通道，后续新建连接使用域名并由 Host 解析当前 DNS。没有域名或 DDNS 的动态 IP 服务器需在地址改变后更新端点，不能承诺自动获知新公网 IP。对连接状态有疑问时读取实际节点状态，不以地址保存成功代替连通性证明。

已配对的目标先核对现有记录，不重复配对。新配对使用以下步骤：

1. 本机 Core 命令 `["--json","link","pair-start","<服务器节点ID>","<可达端点>"]` 返回 `pairingId` 与 `peerNodeId`，核对目标 ID。
2. 在已认证的 SSH 会话执行 `operit2 cli --json link prompts`，只读取本次 `pairingId` 且 `peerNodeId` 等于本机节点 ID 的记录。把其 `confirmationCode` 传给本机 `["--json","link","pair-finish","<pairingId>","<confirmationCode>"]`。无需用户抄验证码。
3. 本机执行 `["--json","link","connect","<服务器节点ID>"]`，建立这条配对的已认证常驻连接。下一批远端命令合并 `link peers` 与下节的 `link space join`，核对真实节点 ID 和配对记录。配对完成不等于这条通信连接已经就绪，必须先连接再让入站侧的服务器申请入空间。已有配对同样先执行此连接命令。配对失败时取消本次尚待确认的事务 `link pair-cancel <pairingId>`，保留错误信息；不删除其他配对、不盲目重复发起。

## 让服务器加入当前设备空间

方向必须是**服务器加入本机已有空间**，不能为了省事把手机迁入服务器的新空间。两端已经在同一空间时跳过申请。

1. SSH 执行 `operit2 cli --json link space join <本机节点ID>`，保存返回的 `requestId`、`assignmentVersion` 和 `reviewerDeviceId`。
2. 本机 `["--json","link","space","requests","incoming"]` 查询该申请，核对申请者为服务器节点、目标空间及审批版本。只有本机确为审批人且 `canApprove=true`，才调用 `["--json","link","space","approve","<requestId>","<assignmentVersion>"]`。用户要求安装并配对该服务器已包含对本次加入的同意。审批分配给其他设备时报告需要谁审批，不提升权限或修改角色绕过审批。
3. SSH 执行 `operit2 cli --json link space refresh <requestId>`。在有界等待内查询同一个申请，直到 JSON 中 `status=joined`；拒绝、取消、过期或超时立即报告对应状态，不创建重复申请。
4. 远端同一批命令读取 `link space show` 和 `gateway status --json`，本机 `link space show` 验证 `spaceId` 一致且包含两个节点；本机 `list_core_nodes` 验证服务器 `reachable=true`、`canExecute=true`。清理本次临时脚本，在原 SSH 会话输入 `exit`，看到本机 Shell 后调用 `super_admin:close({"sessionId":"<本次会话>"})`，同时关闭 SCP 使用的额外会话。最后再调用一次本机 `list_core_nodes`，确认所有 SSH 会话关闭后服务器仍可达，不重新登录 SSH 证明 SSH 已退出。需要时通过现有设备工具调用在服务器执行一个只读命令，返回实际节点 ID 作为可用性证据。

完成后报告服务器系统与架构、实际安装版本、常驻和开机启动状态、配对结果、空间加入与执行可用性。只报告实际通过的阶段；SSH 登录成功、下载成功、gateway 进程存在或配对成功都不能单独算作全部完成。移除本次临时脚本和安装暂存文件，保留正式安装、身份与用户配置。
