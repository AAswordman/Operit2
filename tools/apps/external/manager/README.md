# Operit 企业部署

管理面板和中继在控制节点运行。每台 Linux 计算节点通过 rootless Podman 启动内核，每个获批工作空间在该节点使用一个容器和一个独立的持久卷。

## 目录布局

- `src/control/` 存放 Node.js 控制面、身份认证、SQLite 和中继授权。
- `src/node/` 存放节点管理器、容器调度、出站转发与只读快照。
- `src/shared/` 存放接口类型及协议常量。
- `web/` 存放 React 控制台。`web/dist/` 是部署产物。
- `deploy/` 存放 systemd 单元、Podman 镜像和运维脚本。

## 运行边界

- 容器使用独立的 PID、用户和网络命名空间，以 UID 10001 运行。容器根文件系统只读，移除了 Linux capabilities，禁用权限提升。容器可写空间只有自己的数据卷和受限的临时文件系统。宿主目录、块设备、容器管理套接字和宿主 D-Bus 都留在容器外。
- 每个内核限制为 2 CPU、1 GiB 内存和 256 个进程。容器网络仅有回环接口。管理器通过一组只读挂载的 Unix 套接字转发到指定的 WSS 中继和 HTTPS 模型服务，拒绝解析到本机、私网和保留地址的出站连接。工作空间卷的总容量和磁盘配额由部署节点的文件系统管理。
- 每个工作空间分配独立的中继凭证及发现组。设备之间仍使用 Operit 的配对确认。托管中继使用 WSS 转发，撤销工作空间会让中继拒绝新连接并关闭现有转发。
- 容器重建时沿用原卷中的工作区、会话、设备身份和中继接收密钥。客户端通过原逻辑设备重新连接。进程内的命令、模型输出和打开的网络流会中断。整个节点下线时，工作空间留在原节点，恢复该节点或备份后再恢复服务。

## 安装控制面板和中继

使用可信证书为面板和中继配置两个域名。反向代理将面板转发到 `127.0.0.1:8080`，将中继转发到 `127.0.0.1:37197`，保留 `/operit/relay/v3` 的 WebSocket 升级。生产代理应对登录和注册限流。面板和中继以独立于 Podman 工作节点的服务身份运行，并共享私有的中继授权目录。

在仓库根目录构建中继，随后在控制节点部署该可执行文件。

```sh
RUSTFLAGS=-Awarnings cargo build --release --locked --manifest-path tools/apps/external/relay/Cargo.toml
```

控制节点使用受支持的 Node.js 24 LTS。将 `tools/apps/external/manager` 部署到服务账号的 `~/.local/share/operit-manager`，在该目录安装依赖并构建 React 页面。

```sh
npm ci --omit=dev
npm ci --prefix web
npm run build --prefix web
export OPERIT_PANEL_STATE="$HOME/.local/state/operit-panel"
```

首个管理员由服务账号在本机创建。命令从标准输入读取密码，服务保存 scrypt 哈希。

```bash
read -rsp 'Administrator password: ' admin_password
printf '\n'
printf '%s' "$admin_password" | npm run add-admin -- admin
unset admin_password
```

将 `deploy/operit-panel.service` 安装到 `~/.config/systemd/user/`，并以 `0600` 权限保存 `~/.config/operit-manager/panel.env`。使用 `openssl rand -hex 32` 生成持久的会话密钥。

```dotenv
OPERIT_PANEL_STATE=/home/operit/.local/state/operit-panel
OPERIT_RELAY_URL=wss://relay.example.org
OPERIT_PANEL_SESSION=<会话密钥>
OPERIT_PANEL_PORT=8080
OPERIT_SESSION_MINUTES=120
```

执行 `systemctl --user daemon-reload` 和 `systemctl --user enable --now operit-panel`。反向代理通过 HTTPS 提供面板，浏览器会话保存在 SQLite 中。升级既有部署时沿用原面板状态目录，用户使用原账号重新登录。备份运行中的 SQLite 数据库时使用 SQLite 的备份功能。

面板首次初始化会创建授权目录。在中继服务环境中设置 `OPERIT_RELAY_GRANTS` 和监听地址，再启动 `operit-relay`。

```sh
export OPERIT_RELAY_GRANTS="$HOME/.local/state/operit-panel/grants"
export OPERIT_RELAY_BIND=127.0.0.1:37197
operit-relay
```

在后台部署时，由服务管理器管理这两个进程并设置开机启动。将面板数据库、服务配置和中继授权目录纳入控制节点备份。

## 注册计算节点

节点需要 Node.js 24 LTS、util-linux 的 `flock` 和支持 cgroup v2 的 rootless Podman。用独立服务账号运行管理器。先从本变更构建相应架构的 CLI，使用 Debian 12 兼容的 Linux CLI 归档构建内核镜像。归档的 `operit2` 必须位于根目录。

```sh
bash tools/apps/external/manager/deploy/operit-manager.sh build /path/to/operit2-cli-linux.tar.gz
```

在面板注册该管理器和它的容量，保存只展示一次的管理器凭证。将 `src/node/`、`src/shared/`、`deploy/`、`package.json` 和 `package-lock.json` 按原目录结构安装到 `~/.local/share/operit-manager/`，进入该目录并执行 `npm ci --omit=dev`。在 `~/.config/operit-manager/manager.env` 中以 `0600` 权限保存以下变量，让 `/api/manager` 的连接通过有效 HTTPS 证书验证。`OPERIT_MODEL_ORIGINS` 可列出最多 16 个 HTTPS 模型服务，以空格分隔。修改出站地址后重启管理器和重建受影响的容器。

```dotenv
OPERIT_PANEL_URL=https://panel.example.org
OPERIT_MANAGER_CREDENTIAL=<面板生成的管理器凭证>
OPERIT_RELAY_URL=wss://relay.example.org
OPERIT_MODEL_ORIGINS=https://api.openai.com
# Optional directory containing the read-only directories published by this node.
OPERIT_HOST_EXPORTS=/srv/operit/exports
```

将 `deploy/operit-manager.service` 安装到 `~/.config/systemd/user/`。使用 `systemctl --user daemon-reload` 和 `systemctl --user enable --now operit-manager` 启动服务。需要脱离登录运行时，由节点管理员启用该服务账号的 linger。

## 审批、连接和恢复

1. 用户登录 `/user` 并申请工作空间。管理员在 `/admin` 手动配对管理器后，选择主节点和要分配的节点数量。面板保存主节点及其明确配对的部署节点，并在用户启动时检查这些节点的在线状态及空余容量。管理员可以停用用户并撤销其工作空间访问。
2. 用户按需启动工作空间。容量不足时排队，节点确认释放名额后自动调度。节点领取分配并启动容器。用户在面板领取发现组，在 Operit 原有连接设置中填写中继器地址、服务器访问令牌和发现组密钥。用户发起设备配对后，刷新面板查看目标节点的六位确认码。更换发现组会撤销旧组并重建运行中的内核。重建完成后，在已连接的客户端更新发现组密钥即可使用原设备身份。
3. 管理员可以对单个分配重建内核。管理器先移除旧容器，再用新镜像及原卷启动内核。撤销访问会停止所有分配，并留存卷以便管理员归档。

节点管理员可在 `OPERIT_HOST_EXPORTS` 下放置经审核的目录。面板管理员在具体工作空间和节点下勾选需要的目录，再应用挂载。管理器将所选目录的常规文件快照只读挂载到 `/mnt/operit-host/<名称>`。每个工作空间的挂载合计最多 256 MiB、10,000 个条目，仅接受普通文件和目录。取消勾选或从节点撤下目录都会触发重建。重新应用挂载可刷新快照。

卷保存用户的会话、配置、设备配对和工作区。管理员可在计划维护时暂停管理器，正常停止目标容器，再导出卷。备份含用户资料和凭证，按普通文件归档之后应存入独立的受控备份系统。恢复前停止同一工作空间的旧实例，防止两个内核同时使用同一设备身份。`restore` 只接受目标节点上尚不存在的卷。

```sh
systemctl --user stop operit-manager
bash deploy/operit-manager.sh stop <workspace-id>
bash deploy/operit-manager.sh backup <workspace-id> /private/backups/workspace.tar
# 将备份导入已重新分配原工作空间且尚未创建卷的节点。
bash deploy/operit-manager.sh restore <workspace-id> /private/backups/workspace.tar
```

本地离线隔离可用 `bash deploy/operit-manager.sh create <name>`、`status <name>` 和 `cli <name> …` 检查。该模式使用无网络容器。


## 容器运维

管理员在「容器运维」查看每个节点实际运行的受管容器数量、内核健康、容器代次和最后上报时间。选择工作空间可查看内核直接观测的 Operit 连接及往返延迟。节点超过 45 秒没有上报时，保留最后一次容器状态并标记为过期，过期链路会从拓扑中移除。内核可以直接从运维页重建，继续使用原数据卷。

「计算节点」显示各服务器的 CPU、内存和 Podman 存储占用。点击节点可查看主机名、内核、运行时长、管理器心跳及托管容器。容器的节点名和工作空间拓扑在两个页面之间互相链接。节点管理器约每 10 秒单独上报一次宿主机指标，控制面仅保留最新快照，超过 45 秒标记为过期。磁盘指标取自 Podman 数据目录所在的文件系统。

## 并发容量和工作空间回收

批准工作空间会保留用户的部署配置及节点分配。容器只在运行时段内占用名额。每个节点的内核名额由管理员按 CPU、内存和磁盘能力设置，注册用户数量独立于内核名额。增加节点并调整审批分配可以增加并发容量。

用户可启动、取消排队、停止和延长运行。运行时段默认 120 分钟，可通过 `OPERIT_SESSION_MINUTES` 调整。相同节点有排队请求时，当前时段到期后释放容量再参与排队。需要多台节点的工作空间在所需节点都有空余容量时统一调度。每台节点确认容器已移除后，控制面才释放该节点的名额。

到期或停止会中断正在执行的任务。后续启动时在原分配节点使用原数据卷、设备身份和发现组。控制面与节点失联期间，容器回收等待链路恢复。升级时先更新控制面，再更新节点代理。上一版本已分配的空间会获得一个初始运行时段。
