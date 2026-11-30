# TUI 无头管理面板

没有 Flutter 客户端的 Linux 服务器可以直接用 TUI 完成模型配置、配对、入网和扩展管理。
管理入口统一为一个可操作面板，斜杠命令只负责打开对应页签，不再把长输出堆到状态栏。

## 入口

| 命令 | 打开的页签 |
| --- | --- |
| `/status` | 状态：身份、nodeId、设备名、Space、监听地址、模型、审批模式、待处理请求、包加载异常、日志路径 |
| `/package` | 工具包：已加载、可加载、加载失败 |
| `/plugin` | ToolPkg 插件：已加载、可加载、加载失败 |
| `/skill` | 技能：已安装、可加载、扫描错误 |
| `/mcp` | MCP 服务器 |
| `/log` | 运行日志尾部（最多 500 行） |
| `/network identities` | Space 身份（自定义角色） |

`Tab` / `Shift+Tab` 在页签间切换。`Esc` 关闭面板；详情、确认和输入框各有独立按键。

## 面板操作

状态和日志页签使用上下键滚动；`/log` 额外支持 `x` 清空日志。

工具包、插件、技能和 MCP：

- `Enter`：加载可加载项，或查看已加载项详情
- `e`：启用/禁用（工具包、插件、MCP）；身份页签中编辑自定义角色
- `d`：删除（破坏性操作需要再按 `Y` 确认）
- `i`：输入本地文件路径并导入（工具包、插件）
- `s` / `k`：启动/停止 MCP 服务器
- `r`：重新加载当前页签

工具包和插件面板会同时显示加载失败项（`!` 标记）。删除失败项会调用
`package delete-issue`，不需要先把它加载成可用包。

可加载项按管理归属拆分：脚本包（`.js`）只出现在工具包页签，ToolPkg 容器（`.toolpkg`）
只出现在插件页签。加载后它们各自留在原页签，不会出现"加载成功但条目消失"。

Space 身份：

- `n`：新建自定义角色
- `e`：编辑名称和能力（能力用逗号分隔的短名，或直接使用协议名）
- `d`：删除自定义角色；内置 `admin`、`user`、`relay`、`edge` 只读
- `Enter`：查看角色的能力明细

## 设备名

服务器默认显示为 `linux-client(cli)-x86_64`。用下面的命令改成可识别的名字：

```text
/network name home-server
```

名称写入本机链接身份并持久化，重启后仍然保留；Space 中的 nodeId 不变。

## 后台 gateway

Windows、Linux 和 macOS 都可以用 gateway 保持 Core、Space 同步和监听常驻：

```bash
operit2 gateway run                    # 前台运行，适合 systemd
operit2 gateway start                  # 派生后台进程并等待就绪
operit2 gateway restart                # 停止现有实例（如有）并重新启动
operit2 gateway status [--json]
operit2 gateway stop [--json]
```

- `operit2 daemon ...` 保留为弃用别名，行为与 `operit2 gateway ...` 完全一致，仅额外输出迁移提示。
- `run` 支持 `--no-listen` 和 `--link-listen <http|ws|tcp|serial|bluetooth>[,<transport>...]`；显式传输会写入本机监听配置，下一次启动继续使用。
- 同一 identity 只允许一个 Core owner：gateway、`link listen`、`link session` 与持续运行的 `link qr` 互斥，第二个会直接报错并给出现有 pid。支持路由的短命 `operit2 cli` 命令以及 Link 管理命令在这个 owner 中通过本机控制通道执行（Windows 命名管道，Unix domain socket）。Link 的空间申请、审批、配对和解除配对共享常驻 Core 的实时状态。
- `shell`、`chat shell` 与 `operit2 tui` 自动启动并附着到 gateway，连接失败会明确报错。TUI 退出只断开客户端；gateway 继续服务。意外断线后，TUI 用原始监听和入网参数重新连接；手动 `gateway stop` 会暂停自动重启，直到再次启动 gateway。订阅使用同一个缓冲读取器处理确认帧、首个快照和后续增量，空闲订阅不会被定时重开。
- TUI 的语言偏好、聊天与图片附件通过生成代理读取和写入 gateway；配对提示和空间申请由后台监视器更新，重连时重新订阅。空间诊断在 owner 内执行。TUI 本机 Host 只负责前端能力，包括系统语言和应用更新下载。
- 需要当前进程宿主的命令（例如 `model codex-login`、`export/import/backup`、`market`、`update`）仍使用显式本地 Core；`web`、`identity` 等本机命令直接执行。短命 Core 使用按进程隔离的 plugin SDK IPC 实例，且不接管持久化同步 worker。
- 状态文件在 `<runtime identity>/daemon/status.json`，分离运行的 stdout/stderr 在 `<runtime identity>/logs/daemon.out`（路径沿用历史 `daemon` 命名，保证与仍在运行的旧版实例互通）。控制通道按身份隔离：Windows 为 `\\.\pipe\operit2-<identityId>-control`，Unix 为 `$XDG_RUNTIME_DIR/operit2/identities/<identityId>/control.sock`；目录和 socket 仅允许当前运行用户访问。客户端请求必须携带自身 identityId，owner 会拒绝缺失或不匹配的请求。
- `operit2 gateway stop` 可停止 gateway 或 Link 常驻监听；gateway 在关闭订阅前先保存手动停止标记，附着的 TUI 随后暂停自动重启。

Windows PowerShell 示例（`operit2.exe` 所在目录）：

```powershell
.\operit2.exe gateway start
.\operit2.exe gateway status --json
.\operit2.exe cli chat list
.\operit2.exe gateway stop
```

`gateway start` 启动的 Windows 进程不创建控制台窗口，可以在关闭启动它的终端后继续运行。`gateway run` 则保持前台运行，可以用 Ctrl+C 停止。Windows 同样执行 identity 单实例约束：同一 identity 的 TUI 附着到其 gateway，不同 identity 使用各自的命名管道。此命令不会注册 Windows 服务或开机启动。

systemd 示例：

```ini
[Unit]
Description=Operit2 Core gateway
After=network-online.target

[Service]
Type=simple
ExecStart=/home/you/.local/bin/operit2 gateway run
Restart=on-failure
KillSignal=SIGTERM
TimeoutStopSec=20

[Install]
WantedBy=default.target
```

## 使用限制与日志

- Link 管理命令通过控制通道使用现有 owner；`link listen`、`link session` 和持续运行的 `link qr` 需要独占 owner，不能和 gateway 同时启动。
- Market/GitHub 登录仍是 loopback 回调，无头服务器需要端口转发；Codex 已有 device-code 流程可参照。
- 日志保留策略：`operit.log`/`toolpkg.log` 单文件上限 4 MiB（超限淘汰最早一半并留标记行），`daemon.out` 在 gateway 启动时裁剪到 4 MiB 内（保留最新 1 MiB）。

复制文本使用显式剪贴板路由：`OPERIT_TUI_CLIPBOARD=platform` 调用本机剪贴板，`terminal` 输出 OSC 52。未指定时，SSH 会话选择终端路由，其他会话选择本机路由；所选路由失败会报告原始错误。裸终端或 tmux 会话可显式选择 `terminal`，终端需启用 OSC 52。

gateway 的控制协议和 identity 生命周期在 `apps/cli/src/gateway.rs`（`operit2 daemon ...` 的弃用别名也由它承接），平台选择集中在 `apps/cli/src/host.rs`。Windows 实现在 `hosts/windows/src/daemon.rs`；Linux 和 macOS 从各自 host 入口引用 `hosts/unix/daemon.rs`。`hosts/common/operit-host-native-common/src/DaemonHost.rs` 只定义共享字节流接口，不包含平台选择、传输实现或进程操作。

平台传输测试直接引用上述生产实现，可单独运行：

```sh
cargo test --manifest-path hosts/tests/daemon-fixture/Cargo.toml --lib daemon::
```
