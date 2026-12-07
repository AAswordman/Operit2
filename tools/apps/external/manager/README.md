# Operit 企业版使用指南

首次使用按第 1–4 节走一遍。已有控制面板时，从[接入计算节点](#2-接入计算节点)开始。普通用户可以直接看[启动和连接工作空间](#4-启动和连接工作空间)。

| 在哪里操作 | 要做什么 |
| --- | --- |
| Linux 控制节点 | 运行管理面板和中继，管理账号、节点和工作空间。 |
| Linux 计算节点 | 运行节点管理器，通过 rootless Podman 按需启动 Operit。 |
| 用户电脑 | 在浏览器里申请并启动工作空间，在 Operit 客户端加入发现组。 |

## 1. 部署管理面板和中继

以下示例使用 `https://panel.example.org` 访问面板，使用 `wss://relay.example.org` 连接中继。请换成自己的域名并配置受信任的 TLS 证书。面板和中继在同一台 Linux 主机用同一个服务账号运行，以便中继读取面板生成的授权文件。计算节点使用自己的服务账号。

### 安装面板并创建管理员

控制节点需要 Node.js 24 LTS（systemd 单元使用 `/usr/bin/node`）、npm 和 OpenSSL。以控制节点服务账号在仓库根目录执行下方命令。

```bash
source_dir="$PWD/tools/apps/external/manager"
app_dir="$HOME/.local/share/operit-manager"
config_dir="$HOME/.config/operit-manager"
install -d "$app_dir" "$HOME/.config/systemd/user"
install -d -m 0700 "$config_dir"
tar -C "$source_dir" --exclude=node_modules --exclude=dist -cf - src web deploy package.json package-lock.json \
  | tar -C "$app_dir" -xf -
cd "$app_dir"
npm ci --omit=dev
npm ci --prefix web
npm run build --prefix web
```

首次部署时生成配置。修改 `OPERIT_RELAY_URL` 后再启动服务。后续更新沿用同一个 `panel.env` 和状态目录。

```bash
export OPERIT_PANEL_STATE="$HOME/.local/state/operit-panel"
(umask 077; cat > "$config_dir/panel.env" <<EOF
OPERIT_PANEL_STATE=$OPERIT_PANEL_STATE
OPERIT_RELAY_URL=wss://relay.example.org
OPERIT_PANEL_SESSION=$(openssl rand -hex 32)
OPERIT_PANEL_PORT=8080
OPERIT_IDLE_MINUTES=15
EOF
)

read -rsp 'Administrator password (12-128 characters): ' admin_password
printf '\n'
printf '%s' "$admin_password" | npm run add-admin -- admin
unset admin_password

install -m 0644 deploy/operit-panel.service "$HOME/.config/systemd/user/"
systemctl --user daemon-reload
systemctl --user enable --now operit-panel
```

### 启动中继并配置 HTTPS

在控制节点的仓库根目录使用下方命令构建并安装中继。

```bash
RUSTFLAGS=-Awarnings cargo build --release --locked --target-dir tools/apps/external/relay/target \
  --manifest-path tools/apps/external/relay/Cargo.toml
install -Dm0755 tools/apps/external/relay/target/release/operit-relay \
  "$HOME/.local/bin/operit-relay"
```

面板首次初始化会创建 `grants` 目录。以同一服务账号运行下方命令启动中继。

```bash
OPERIT_RELAY_GRANTS="$HOME/.local/state/operit-panel/grants" \
OPERIT_RELAY_BIND=127.0.0.1:37197 \
"$HOME/.local/bin/operit-relay"
```

这条命令在前台运行。长期部署时交给服务管理器常驻，使用相同的环境变量。为长期运行的用户服务启用系统的 linger 功能。

反向代理转发面板和中继，并保留中继 `/operit/relay/v3` 的 WebSocket 升级。使用 Caddy 时，最小配置如下。生产环境可在代理层为登录和注册配置限流。

```caddyfile
panel.example.org {
    reverse_proxy 127.0.0.1:8080
}
relay.example.org {
    reverse_proxy 127.0.0.1:37197
}
```

打开 `https://panel.example.org/admin`，用刚创建的 `admin` 登录。管理面板状态和授权目录权限应为 `0700`。

## 2. 接入计算节点

管理员进入「计算节点 → 注册节点」，填写节点名和并发内核名额，保存仅展示一次的节点凭证。名额控制这台机器同时运行的 Operit 容器数，账号可以独立注册。

把管理器归档、SHA-256 文件和安装脚本复制到服务器。以管理器 `1.0.1` 为例，发布者在仓库根目录执行下方命令生成这三个文件。

```bash
mkdir -p "$HOME/operit-agent-release"
bash tools/apps/external/manager/deploy/package-agent.sh "$HOME/operit-agent-release"
```

计算节点需要 Linux、systemd、Node.js 24 LTS（`/usr/bin/node`）、npm、`flock`、curl、GNU tar 和支持 cgroup v2 的 rootless Podman。虚拟机里的 Linux 使用相同的步骤。Windows XP 及其他仅有 Windows 原生环境的服务器无法运行当前节点管理器。用运行管理器的 Linux 服务账号执行下方命令确认运行环境。

```bash
node --version
podman info --format '{{.Host.Security.Rootless}}/{{.Host.CgroupsVersion}}'
```

Podman 应输出 `true/v2`。以下安装命令都在发行包和脚本所在目录执行。

### Linux 服务器

```bash
release='operit-manager-1.0.1.tar.gz'
read -r checksum _ < "$release.sha256"
bash install-agent.sh "$release" "$checksum"
```

### 配置并启动管理器

安装程序已创建权限为 `0600` 的 `~/.config/operit-manager/manager.env`。编辑该文件，填入面板地址、中继地址和注册时取得的凭证。

```dotenv
OPERIT_PANEL_URL=https://panel.example.org
OPERIT_MANAGER_CREDENTIAL=在这里填入面板发放的节点凭证
OPERIT_RELAY_URL=wss://relay.example.org
OPERIT_KERNEL_REPOSITORY=https://artifacts.example.org/operit/
# OPERIT_MODEL_ORIGINS=https://api.openai.com
# OPERIT_HOST_EXPORTS=/srv/operit/exports
```

设置 `OPERIT_KERNEL_REPOSITORY` 后可以从面板安装内核。地址用 `https://` 并以 `/` 结尾。`OPERIT_MODEL_ORIGINS` 可配置模型服务的 HTTPS 源，多个地址用空格分隔。

```bash
systemctl --user enable --now operit-manager
systemctl --user status operit-manager
```

在面板确认该节点显示在线并上报管理器版本。需要在同一个工作空间分配多台节点时，先到「计算节点 → 配对节点」由管理员建立配对。

## 3. 安装首个 Operit 内核版本

管理器归档安装的是节点服务。内核另外使用适配节点架构、兼容 Debian 12 的完整 Linux CLI 归档。空闲回收需要内核支持活动上报。仍在使用旧内核的工作空间可在面板手动释放容量。

1. 发布者准备含 `operit2 gateway managed-version` 的构建，归档根目录需有 `operit2`。将归档上传到 `OPERIT_KERNEL_REPOSITORY` 指向的 HTTPS 目录。文件名使用 `operit2-cli-linux-x86_64-<版本>.tar.gz` 或 `operit2-cli-linux-aarch64-<版本>.tar.gz`。同一版本的不同构建可用 `2.0.0-preview.50-build.64` 这样的独立版本名。
2. 对该架构的完整归档执行 `sha256sum <归档文件>`。进入「计算节点 → 节点详情 → 安装内核版本」，输入文件名中的版本号和对应的 SHA-256，点击「开始安装」。
3. 等节点详情显示「已安装」。为多节点工作空间提供同一版本时，在所有分配节点上安装该版本。节点按本机架构选择归档，同一个版本在不同架构上的归档分别校验。

节点校验完整归档的 SHA-256 和二进制上报的版本，随后安装独立的 Podman 镜像。公开预览里的增量补丁和更新清单要先还原成符合上述要求的完整归档。节点无法访问制品库时，可以把完整归档复制到节点并用下方命令安装，管理器会在向面板上报时带上已安装版本。

```bash
cd "$HOME/.local/share/operit-manager/current"
bash deploy/operit-manager.sh install-kernel VERSION /path/to/operit2-cli-linux.tar.gz SHA256
```

## 4. 启动和连接工作空间

1. **用户申请。** 打开面板注册账号，进入「我的工作空间 → 申请工作空间」。
2. **管理员审批。** 打开「工作空间」，找到待审批的申请，点击「审批」，选择主节点和分配节点数。多节点分配使用主节点与已手动配对的节点。
3. **用户启动。** 回到「我的工作空间」，点击「选择版本」并保存，然后点击「启动工作空间」。可选版本是所有分配节点共同安装的版本。节点满载或离线时，可在这里查看排队状态。等设备显示「运行中」再连接。
4. **连接客户端。** 点击「领取发现组」，把中继器地址、服务器访问令牌和发现组密钥填入 Operit 客户端的中继连接设置。发起设备配对后，返回用户面板，在对应节点下查看六位确认码并完成配对。
5. **自动释放容量。** 分配的所有内核持续上报空闲达到 15 分钟后，系统回收该工作空间的容器。对话执行和短时间内完成的对话都会刷新空闲计时。控制面板通过 `OPERIT_IDLE_MINUTES` 配置时长。容器确认回收后，空出的名额交给排队中的工作空间。下次启动继续使用原数据卷、设备身份和发现组。

「用量统计」展示账号合计和每个工作空间的累计运行时长。从升级后的节点上报开始统计，只累计同一代内核连续上报就绪的时间。多台节点同时运行时分别计入。

「更换发现组」会撤销旧组，并重建正在运行的内核。已连接的客户端需更新发现组密钥。

## 5. 更新内核或管理器

| 要更新什么 | 去哪里做 | 生效范围 |
| --- | --- | --- |
| Operit 内核 | 发布新归档并按第 3 节安装到目标节点。用户停止工作空间，等回收完成后在「选择版本」切换，再重新启动。 | 用户选择的工作空间使用新版。各版本镜像可以并存。 |
| 节点管理器 | 管理员在节点详情查看当前管理器版本和「管理器更新命令」。将新归档、校验文件和脚本放到目标服务器，按第 2 节运行对应安装命令。 | 更新节点服务并保留凭证、配置及容器卷。服务重启时中继和模型代理通道可能短暂断开。 |
| 控制面板 | 备份面板数据库和配置，更新部署目录中的源码，重新安装依赖、构建 `web/`，再重启 `operit-panel`。 | 更新控制服务和前端。配套升级时先更新控制面，再更换各节点的管理器。 |

重新选择旧内核也会使用原数据卷。切换到较旧版本前，应先备份并确认数据格式兼容。相同版本名已安装时只接受相同 SHA-256 的归档。

## 6. 运维和故障排查

| 现象或操作 | 检查位置 |
| --- | --- |
| 节点离线 | 在节点运行 `journalctl --user -u operit-manager -n 50`，检查服务账号、节点凭证、面板 HTTPS 地址和证书。 |
| 安装内核失败 | 检查节点是否能访问 HTTPS 制品库、归档名称及架构、SHA-256，以及归档里的 `operit2 gateway managed-version` 输出。 |
| 启动仍在排队 | 查看分配节点的在线状态、空余名额和选定版本。旧容器确认移除后才会释放名额。 |
| 有容器但客户端连不上 | 从「容器运维」打开工作空间拓扑，分别检查 Podman 状态、内核健康和两端链路报告。再核对中继域名、WebSocket 代理和客户端的发现组。 |
| 查看服务器资源 | 「计算节点 → 节点详情」显示 CPU、内存、Podman 存储、心跳和托管容器。宿主机指标独立上报，超过 45 秒会标记为过期。 |

管理员可以从容器运维重建单个内核。重建时保留原卷并中断运行中的任务。撤销工作空间会停止所有分配、撤销发现组访问并保留数据卷。节点失联期间，回收等待节点重连。单机故障后的数据恢复依赖原节点或备份。

### 宿主目录挂载

节点管理员在 `OPERIT_HOST_EXPORTS` 指定的目录中放入经审核的子目录。面板管理员进入「工作空间 → 管理空间」，在对应节点上点击「管理挂载」保存。内核在 `/mnt/operit-host/<名称>` 读取快照。每个工作空间的挂载合计最多 256 MiB、10,000 个条目，只接受普通文件和目录。保存、撤下权限或在节点撤下目录会重建相应容器，重新应用挂载会刷新快照。

### 备份和恢复

控制节点备份 `panel.env`、面板 SQLite 数据库和中继授权目录。在线复制 SQLite 时使用 SQLite 的备份功能。工作空间卷含会话、配置、设备配对和工作区，归档后存入受控备份系统。

维护时以节点服务账号暂停管理器。若目标容器正在运行，先正常停止它，再按下方步骤导出数据卷。

```bash
cd "$HOME/.local/share/operit-manager/current"
systemctl --user stop operit-manager
# 仅在目标容器正在运行时执行下一行。
bash deploy/operit-manager.sh stop WORKSPACE_ID
bash deploy/operit-manager.sh backup WORKSPACE_ID /private/backups/workspace.tar
systemctl --user start operit-manager
```

恢复前确保原实例已停止。目标节点由管理员分配原工作空间，且对应的卷尚未创建；暂停目标节点的管理器后运行 `bash deploy/operit-manager.sh restore WORKSPACE_ID /private/backups/workspace.tar`，再启动服务。

## 容器隔离与源码目录

内核使用独立的 PID、用户及网络命名空间，以 UID `10001` 运行。根文件系统只读，容器移除 Linux capabilities 并禁用权限提升。每个容器限制为 2 CPU、1 GiB 内存和 256 个进程，数据卷磁盘配额由部署节点的文件系统管理。节点管理器通过 Unix 套接字向已配置的 WSS 中继和 HTTPS 模型服务转发流量。

| 目录 | 内容 |
| --- | --- |
| `src/control/` | Node.js 控制面、认证、SQLite、调度与中继授权。 |
| `src/node/` | 节点管理器、容器调度、版本安装和宿主资源上报。 |
| `src/shared/` | 控制面与节点的协议类型。 |
| `web/` | React 控制台，构建产物位于 `web/dist/`。 |
| `deploy/` | systemd 单元、Podman 镜像及安装脚本。 |
