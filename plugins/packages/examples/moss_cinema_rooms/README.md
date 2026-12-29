# MOSS 一起看电影

把真实 [Open Watch Cinema](https://github.com/wynsyl1014/open-watch-cinema) 接到 Operit 的本机 MCP 注册表。设备通过既有 Space 发现提供端。手机无需安装 Node 或连接影院端口。

## 使用

1. 在提供端打开影院。在「片库」选择「导入影片」，选择后先试播，再点「确认可播放」和「开启房间」。首次进入会显示观影准备设置。尚未安装本地声音描述模型时，可以取消「准备声音描述」再保存。此项与播放器的音轨开关独立。
2. 在提供端的 MOSS 扩展中心启用「一起看电影」，本机服务选 `open-watch-cinema`。同一空间的查询端启用同一项，保留「本机不提供」。绑定一次即可，无需在两端互选任务设备。
3. 点击「检查设备」和「查询」。有多个提供端时，指定开房的设备。自动选择只使用一台可用设备，另一份片库的内容不会合并。若当前没有放映室，会收到已连接的空片库提示。
4. 在影院页面结束房间。再次查询会显示标题和上次进度。切换数据来源、关闭扩展及设备退出空间的规则见 [MOSS 扩展](../../../../docs/moss-extensions.md)。

## 权限与数据

- MOSS 连接器通过 `cinema_manage` 只提交 `{"action":"list_rooms"}`。适配层校验方法和全部参数，拒绝开关房间、扫描、发消息、写手记和远程播放控制。结果只显示当前放映和最近八场结束记录的片名、进度，不携带媒体 ID、会话 ID 或文件路径字段。
- 本地 MCP 目录保留原项目的 `open_watch_cinema_tick`。它遵循原项目的 AI 档案选择，可以向独立使用该工具的客户端提供已播放内容。MOSS 的跨设备房间查询不会调用它。该示例没有启动自动跟片、外部模型、Codex App Server 或 Watch Bridge。
- 选用本机服务即允许空间中有现有执行权限的成员经此扩展查询。提问时返回的片名和进度可能进入模型上下文及会话历史。关闭提供端的扩展开关可停止新的 MOSS 请求。要关闭本机 MCP，还需在设备的 MCP 管理页停用它。
- 影院 Web 只连接 `127.0.0.1` 上指定的单个端口。片库和放映记录保存在该节点。不要将本机管理页面映射到公网。房间查询不负责视频传输。

## 部署结构

测试版本为 [Open Watch Cinema af0e243b](https://github.com/wynsyl1014/open-watch-cinema/tree/af0e243b09df4e26b47b745fafddc1b0adfd6585) 和 [Node.js 24.24.0](https://nodejs.org/dist/v24.24.0/)。适配器引用原项目的 MCP 实现，使用时保留其 [MIT 授权与作者声明](https://github.com/wynsyl1014/open-watch-cinema/blob/af0e243b09df4e26b47b745fafddc1b0adfd6585/LICENSE) 及 Node 发行版许可证。此目录只包含 Operit 侧代码。转码、观影包和本地模型要求见原项目文档。

### 桌面

将本目录下的四个 `.mjs` 文件放在同一目录。例如在 Windows 导入这样的 MCP 配置，路径需与实际安装一致。

```json
{
  "mcpServers": {
    "open-watch-cinema": {
      "command": "D:/Operit2-Cinema/node/bin/node.exe",
      "args": ["D:/Operit2-Cinema/adapter/desktop.mjs", "--cinema", "D:/Operit2-Cinema/upstream", "--port", "4182"],
      "env": {"OPERIT_CINEMA_LIBRARY": "D:/Operit2-Cinema/local-data"},
      "disabled": false
    }
  }
}
```

`desktop.mjs` 使用独立 Worker 运行影院，避免 HTTP 服务的普通日志进入标准输出的 MCP 数据流。端口由当前 MCP 会话持有。不要在同一端口另启一份原版进程。关闭浏览器标签页不会结束放映，停止该服务后端口释放。重启时继续读取同一片库。

[prepare.mjs](prepare.mjs) 供桌面快捷入口使用。传入 `--cli`、`--profile` 和 `--port` 的值分别为当前安装的 CLI、用户已确认的桌面身份配置文件和本机影院端口。它通过应用已有的网关唤醒当前身份。服务就绪且返回影院健康信息后，桌面入口才打开浏览器。它不会创建身份或改写绑定。

### 独立影院

[server.mjs](server.mjs) 连接同机已在运行的影院。必须显式指定原项目根目录与回环端口。Linux 上可以用 [独立服务单元](deploy/operit-cinema.service) 管理影院进程。服务单元采用独立用户和数据目录，限制为回环网络，不需要修改 Operit 网关。

```sh
/opt/operit-cinema/node/bin/node /opt/operit-cinema/adapter/server.mjs --cinema /opt/operit-cinema/upstream --port 4182
```

将上述可执行文件和参数注册为 `open-watch-cinema` 后，通过现有的服务器 CLI 绑定。以下命令在提供端安装时使用。

```sh
operit2 cli extension moss configure open-watch-cinema on auto open-watch-cinema --yes
operit2 cli extension moss probe open-watch-cinema
operit2 cli extension moss query open-watch-cinema
```

## 验证

下列示例从仓库根目录执行。最后一个命令只在临时目录启动一份新的影院和两个回环节点，输入短片仅用于测试，退出后释放资源。

```powershell
$adapter = 'plugins/packages/examples/moss_cinema_rooms'
& $node --test "$adapter/tests/rooms.test.mjs"
& $node "$adapter/tests/desktop.live.mjs" $cinemaRoot
.\.venv\Scripts\python.exe -B -u tools/testing/moss_cinema_live.py $cli $node $cinemaRoot $testClip
```
