# Operit 企业管理平台

Operit 面板管理账号、工作空间、发现组授权、内核版本、实例生命周期、授权挂载和运行时长。平台连接器把运行要求交给企业已有的集群或设备管理系统，再把实际实例、所在机器和 Operit 链路上报给面板。

计算平台负责物理调度、资源配额、运行隔离和故障处理。存储平台负责卷供应、容量、挂载、快照和备份。管理员在原平台配置这些能力，Operit 使用对应的部署配置。

## 支持的接入方式

| 接入方式 | 使用场景 | 具体执行者 |
| --- | --- | --- |
| 内置 `kubernetes` | 企业已有 Kubernetes 集群及 CSI 存储 | 指定 context 和 namespace 中的 Deployment、PVC、Secret、NetworkPolicy |
| `command` 接口 | 企业现有虚拟化平台、NAS 应用管理系统、专用 Windows/macOS 设备管理程序 | 企业提供的管理程序，通过标准输入输出交换版本化 JSON |

Kubernetes 对接已经包含资源创建、更新、停止确认、内核探测和拓扑采集。使用 `command` 接入 Proxmox、VMware、NAS 厂商软件或原生设备时，需要为对应系统提供管理程序，并验证下文的生命周期契约。

例如，集群1和集群2各注册一个部署目标，各部署一个连接器，连接器运行在可以访问该平台管理接口的主机上。Mac Studio和小服务器通过自己的管理程序注册为专用部署目标。管理员手动配对需要共同分配的目标，在审批时明确选择它们。每个所选目标提供一个独立的 Operit 节点，集群内部的物理机器由集群调度。

面板和连接器使用 Node.js 24。连接器可在受该版本 Node.js 支持的 Windows、Linux、macOS 上原生运行。Windows 使用 PowerShell 和原生 `kubectl.exe`。Windows XP 等旧系统需要由其他受支持的管理主机对接其既有管理系统。内置 Kubernetes 部署配置运行 Linux Operit 镜像，需要集群已有的 Linux 工作节点。

## 1. 部署面板和中继

在本目录安装依赖并构建 React 前端。

```sh
npm ci
npm ci --prefix web
npm run build --prefix web
```

创建私有的 `panel.env`。使用自己的 HTTPS/WSS 域名，并为 `OPERIT_PANEL_SESSION` 生成至少32字节的随机值。`OPERIT_PANEL_STATE` 使用绝对路径。Linux/macOS 设置状态目录权限为 `0700`、配置文件权限为 `0600`，Windows 通过文件 ACL 仅允许服务账号及管理员访问。

```dotenv
OPERIT_PANEL_STATE=/srv/operit-panel
OPERIT_RELAY_URL=wss://relay.example.org
OPERIT_PANEL_SESSION=替换为随机会话签名密钥
OPERIT_PANEL_PORT=8080
OPERIT_IDLE_MINUTES=15
```

Windows 可以将状态目录写成 `C:/ProgramData/Operit/panel`。下面的命令在本目录运行，两个系统使用同一个 Node 入口。管理员密码从标准输入读取，长度为12至128个字符。

Linux/macOS 创建管理员并启动面板。

```bash
read -rsp 'Administrator password: ' administrator_password
printf '\n'
printf '%s' "$administrator_password" | node --env-file=panel.env src/control/main.ts add-admin admin
unset administrator_password
node --env-file=panel.env src/control/main.ts
```

Windows PowerShell 创建管理员并启动面板。

```powershell
$securePassword = Read-Host 'Administrator password' -AsSecureString
[System.Net.NetworkCredential]::new('', $securePassword).Password | node --env-file=panel.env src/control/main.ts add-admin admin
Remove-Variable securePassword
node --env-file=panel.env src/control/main.ts
```

面板监听 `127.0.0.1:8080`。企业的反向代理为它提供 HTTPS。打开 `https://panel.example.org/admin` 登录管理面板。

中继与面板需要访问同一个私有授权目录，以便账号审批、停用和发现组更换及时生效。使用仓库的 [Operit 中继](../relay/README.md)，为中继设置以下环境变量，并通过企业已有服务管理系统运行。

```dotenv
OPERIT_RELAY_GRANTS=/srv/operit-panel/grants
OPERIT_RELAY_BIND=127.0.0.1:37197
```

Windows 的授权目录相应使用 `C:/ProgramData/Operit/panel/grants`。中继入口 `/operit/relay/v3` 需要代理支持 WebSocket。以 Caddy 为例，代理配置为以下内容。

```caddyfile
panel.example.org {
    reverse_proxy 127.0.0.1:8080
}
relay.example.org {
    reverse_proxy 127.0.0.1:37197
}
```

当前控制面使用单实例 SQLite WAL 数据库。将状态目录、会话密钥和中继授权目录纳入企业备份。在线备份数据库使用 SQLite 备份接口。面板入口的访问限制、注册策略及登录限流可以由企业网关管理。

## 2. 注册并连接已有平台

管理员进入「部署目标 → 注册目标」，填写 `cluster-01` 这样的名称，保存仅展示一次的凭证。一个目标运行一个连接器，平台账号使用对应管理范围的权限。

复制 `deploy/manager.env.example` 为私有的 `manager.env`，填写以下配置。

```dotenv
OPERIT_PANEL_URL=https://panel.example.org
OPERIT_MANAGER_CREDENTIAL=面板签发的目标凭证
OPERIT_RELAY_URL=wss://relay.example.org
OPERIT_PLATFORM_CONFIG=/etc/operit-manager/platform.json
```

Windows 可以使用 `OPERIT_PLATFORM_CONFIG=C:/ProgramData/Operit/platform.json`。保管好配置文件和平台认证材料。平台权限留在连接器服务账号，实例取得自己的发现组授权。

### Kubernetes 集群

使用 Kubernetes 1.29或更高版本、支持 `ReadWriteOncePod` 的 CSI 存储及实际执行 NetworkPolicy 的网络插件。NAS 由现有 CSI/存储平台提供 StorageClass，持久卷的挂载、容量限制和节点间迁移由它实现。需要强隔离时，设置企业已有的 `runtimeClassName`。

集群管理员审核并应用 `deploy/kubernetes-access.yaml`。它创建 `operit` namespace、受限 Pod 安全策略及连接器的 namespaced RBAC。企业身份系统为连接器配置对应的 kubeconfig/context。连接器运行环境需要 Node.js 24 和与集群版本匹配的 `kubectl`。

```sh
kubectl --context enterprise-admin apply -f deploy/kubernetes-access.yaml
kubectl --context enterprise-cluster-1 --namespace operit auth can-i create deployments.apps
kubectl --context enterprise-cluster-1 --namespace operit auth can-i create pods/exec
```

复制 `deploy/platform.example.json` 为私有的 `platform.json`，逐项填写实际值。

| 配置 | 含义 |
| --- | --- |
| `context`、`namespace` | 已有平台的认证上下文及部署范围 |
| `versions` | 版本号到镜像 digest 的映射，使用企业可信制品库中的完整镜像 |
| `storage.className`、`storage.size` | 持久实例卷的 StorageClass 和申请容量 |
| `storage.ephemeralSize` | 临时实例数据目录的容量上限 |
| `resources` | 每个实例的 requests 和 limits，平台继续执行 namespace 配额及调度策略 |
| `nodeSelector`、`runtimeClassName` | 企业已有的设备选择和隔离运行时，可按部署目标划分不同运行配置 |
| `exports` | 面板可授权的名称到已有只读 PVC 的映射，例如 `{"documents":"team-documents"}` |
| `egress` | 中继和模型服务允许访问的实际 IPv4/IPv6 CIDR、TCP 端口 |
| `imagePullSecrets` | namespace 内已有的制品库认证 Secret 名称 |
| `observeNodes` | 是否查询集群节点，就绪状态和可分配资源会显示在面板中 |
| `consoleUrl` | 企业已有平台管理界面的 HTTPS 地址 |

示例镜像 digest 和 `192.0.2.10/32` 是占位值，需要替换。出口规则应允许实际中继和模型服务地址。DNS 规则使用 `kube-system` 中标记 `k8s-app=kube-dns` 的 DNS Pod，采用其他 DNS 架构时由集群管理员配置相应 NetworkPolicy。运行前应在目标集群验证实际网络隔离。

`resources` 支持平台的扩展资源名，例如设备插件提供的 `nvidia.com/gpu`。设备能力由已有平台的运行配置和设备插件提供。管理员在面板中逐个授权 `exports` 中发布的只读数据卷，实例通过 `/mnt/operit-host/<名称>` 访问。

`observeNodes=true` 需要集群管理员额外授权 `get/list nodes`，示例 Role 仅包含 namespaced 权限。物理机使用率、存储告警和配额管理可通过面板中的「打开平台管理系统」进入企业已有系统查看。

在连接器主机验证 context 后启动连接器。

```sh
node --env-file=manager.env src/platform/main.ts
```

PowerShell 使用相同命令。长期运行交给企业已有的服务管理或发布系统，工作目录设为本目录。`deploy/operit-manager.service` 和 `deploy/operit-panel.service` 提供 Linux 用户服务示例，其安装路径为 `~/.local/share/operit-manager/current`，配置路径为 `~/.config/operit-manager/`。

### 内核镜像的准备

`deploy/Containerfile` 和 `deploy/start-node.sh` 定义了内核镜像的运行约定。发布系统将适配工作节点架构的可信 `operit2` Linux CLI、`start-node.sh` 放入构建上下文，通过已有 OCI 构建工具构建并推送到企业制品库。把最终 digest 填入 `versions`。运行入口为 `operit2 gateway run --no-listen`，镜像需要提供 `gateway status`、`cli link prompts` 和 `cli link space topology` 命令。

内核以 UID/GID `10001` 运行，根文件系统只读，移除 capabilities，禁用权限提升及 ServiceAccount token 自动挂载。每个实例持有独立的数据目录和授权 Secret。实例的全部出入口受平台网络策略约束。

## 3. 审批和使用工作空间

1. 用户注册面板账号并申请工作空间。
2. 管理员在「部署目标 → 节点配对」手动配对需要共同分配的目标。
3. 管理员审批申请，明确选择部署目标，并为每个实例选择存储与聊天空闲回收策略。每个所选目标提供一个独立 Operit 节点。
4. 用户从所选目标共同发布的版本中选择内核版本，点击「启动工作空间」。面板向各平台提交运行要求，平台在现有资源、配额和调度约束下启动实例。等待期间可以查看平台原因，例如资源不足、PVC 未绑定或镜像拉取失败。
5. 用户领取中继地址、服务器访问令牌及发现组密钥，在 Operit 客户端配置中继，完成设备配对，并按 Operit 原有流程加入设备空间。配对确认码显示在用户面板。
6. 持久实例可以按审批时的策略自动回收计算资源。用户面板展示各实例的数据保留策略及累计内核就绪时长，多目标同时运行分别累计。

发现组提供发现与中继访问授权。设备身份、信任配对、设备空间成员资格按 Operit 自身流程建立。面板里的目标配对决定可以一起分配的部署范围。

## 4. 存储、回收和身份

| 策略 | 计算实例停止后 | 后续启动 |
| --- | --- | --- |
| `persistent` | 独立 PVC 保留完整实例目录，计算 Pod、Deployment、授权 Secret 和专属网络策略被回收 | 同一逻辑实例挂载原 PVC，继续使用自己的节点身份、配对、事务记录和用户数据 |
| `ephemeral` | `emptyDir` 随 Pod 删除，全部本地聊天、文件、节点身份和事务状态丢弃 | 创建新的实例数据和节点身份，需要重新完成配对和空间加入 |

`persistent` 的卷名由完整的管理器 ID 和工作空间 ID 确定，与物理工作节点无关。连接器使用 `ReadWriteOncePod` 和先停止再创建的更新流程，等待旧实例及其 Pod 退出后才启动替换实例。持久 PVC 独立于 Deployment 保留，示例连接器权限也包含了保留卷的边界。失联节点的强制清理需要平台管理员先确认原执行者已隔离，按存储平台规则处理独占挂载。

对于 NAS 集中存储，使用平台提供的远程持久卷，计算节点随实例释放其运行资源，本地缓存按存储平台策略回收。数据卷的快照、归档和删除由企业现有存储管理系统操作。

设备空间内每个 Operit 节点都具有自己的身份和事务记录。把实例 A 的完整卷恢复为 A 时，需要确保旧 A 已停止并完成独占切换。多个既有节点通过空间同步交换业务数据，各节点的完整实例卷分别保管。NAS 上的业务同步副本用于业务同步，完整实例恢复使用对应实例的完整卷及平台备份。

管理员为临时实例明确确认数据丢失，并关闭聊天空闲回收。此策略适用于可以丢弃全部本地状态的任务。平台故障导致临时 Pod 被替换时也适用相同的数据销毁语义。需要 NAS 恢复确认、归档后清理等企业流程时，由 `command` 管理程序执行完整流程，并在满足恢复条件后确认停止。

### 聊天空闲回收

管理员可以在审批时为持久实例启用聊天空闲回收，也可以在「工作空间 → 管理空间 → 回收策略」中调整。工作空间的所有实例均允许回收、持续上报聊天空闲达到 `OPERIT_IDLE_MINUTES` 后，面板发出停止请求。就绪状态、活动修订号和实际采样时间共同参与判断。过期、缺失或旧代观测会阻止自动回收。

此活动指标覆盖内核管理的聊天执行。后台常驻进程、持续浏览器操作、独立同步任务等需要常驻实例的工作负载，应在审批时关闭此策略。停止使用平台的正常终止流程，持久卷保留可恢复的本地状态。临时实例由用户或管理员明确停止。

停止请求带有独立确认票据。平台连接器确认旧运行实例已退出后才上报完成，面板随后允许再次启动和切换版本。连接器失联时，界面显示待确认状态。面板按真实采样时间累计就绪时长，重复观测、过期样本和断线间隔均不会额外累计。

## 5. 版本管理和更新

Operit 内核版本和管理器版本分别管理。

内核发布由企业制品系统完成。Kubernetes 的 `versions` 发布镜像 digest，`command` 发布对应平台的不可变制品标识。重启连接器加载配置后，面板展示版本目录。每个目标上相同版本号绑定的制品标识固定，替换制品需要发布新的版本号。

用户停止工作空间并等待所有平台确认，然后选择共同可用的新版本再启动。持久实例挂载原卷，降级前需要确认数据格式兼容并通过存储平台备份。多种内核版本可以同时服务不同工作空间。

面板和连接器的版本取自 `package.json`，管理员可以在目标详情查看实际连接器版本和面板配套版本。通过企业现有发布系统更新管理器程序、安装锁定依赖，更新面板时重新构建 `web/`，然后重启对应服务。保管好面板状态、目标凭证和平台配置。平台运行中的工作负载由原平台继续管理，连接器重新启动后重新采集并协调状态。

此实现替换了未发布的本机名额调度数据库。旧状态使用前先备份并审查，在新的 `OPERIT_PANEL_STATE` 目录初始化当前控制面，重新注册平台和审批工作空间。既有实例卷由其原存储系统保管，完整身份恢复需要管理员确认实例对应关系和独占使用。

## 6. 通过管理程序接入其他平台

连接器配置可以指定企业控制的原生可执行程序。程序路径使用绝对路径，参数以数组给出。程序通过标准输入接收一次 JSON 请求，通过标准输出返回一次 JSON 报告，诊断写标准错误，失败返回非零退出码。

```json
{
  "kind": "command",
  "scope": "studio-1 / enterprise-device-manager",
  "consoleUrl": "https://devices.example.org/studio-1",
  "program": "C:/Enterprise/OperitBridge/bridge.exe",
  "args": ["operit"],
  "timeoutSeconds": 60
}
```

检查请求采用以下结构，`manager` 是当前目标 ID。

```json
{"protocol":1,"manager":"000000000000000000000001","operation":"inspect"}
```

协调请求在 `operation` 使用 `reconcile`，并附加 `desired`。完整类型见 `src/shared/contracts.ts`，运行时协议校验见 `src/shared/validation.ts`。

```json
{
  "protocol": 1,
  "manager": "000000000000000000000001",
  "operation": "reconcile",
  "desired": {
    "workspaces": [{
      "id": "000000000000000000000002",
      "generation": 2,
      "version": "2.0.0-preview.50",
      "storage": "persistent",
      "exports": [],
      "grant": {
        "server": "wss://relay.example.org",
        "accessToken": "64位十六进制访问令牌",
        "discoveryToken": "64位十六进制发现组密钥"
      }
    }],
    "retire": []
  }
}
```

返回结构示例采用空实例盘点。

```json
{
  "exports": [],
  "versions": {"agent":"1.0.1","kernels":[{"version":"2.0.0-preview.50","artifact":"enterprise-template:immutable-release-50"}]},
  "platform": {"kind":"command","scope":"studio-1","observed":1796688000,"storagePolicies":["persistent"],"nodes":[]},
  "observations": {},
  "containers": [],
  "retired": []
}
```

管理程序需要满足以下契约。

- 以 `(manager, workspace)` 标识独立实例，重复协调具有幂等性。`generation` 变化时完成旧实例退出后再替换，保留持久实例的完整状态。通过平台 API 决定实际宿主机和资源。
- 在企业已有的隔离容器或虚拟机内运行用户的内核及工具，按平台配置实施资源限制、网络和挂载权限。用户的终端和文件操作范围限定在获授权的运行环境内。
- 对于没有运行要求的实例，只处理明确的 `retire` 请求。`inspect` 只采集现状。平台停止确认返回原始 `{workspace,ticket}`，确认信息持续保留到控制面撤下相应停止指令。
- 对持久状态实施平台支持的独占挂载和故障隔离。归档后清理方案在完整归档校验且可以恢复之后确认停止。临时实例执行已获批准的数据销毁语义。
- 将 `grant` 写入该实例私有配置，并使用 `OPERIT_MANAGED_RELAY_FILE` 指定文件。每个逻辑实例独立创建或恢复身份，已有平台认证材料仅由管理程序使用。
- 上报实际平台实例标识、宿主节点、卷标识、内核健康、Operit 设备身份和真实链路。`observed` 使用采集时的 Unix 秒，主机应同步时钟。`observations` 必须对应测量的 `generation`，`activity` 使用内核真实活动修订号。
- 把实际调度、配额、存储和运行错误写入 `message`。连接器心跳与平台操作并行，陈旧观测会在面板中标记过期。平台侧耗时任务可以在返回报告后继续，由后续协调报告进展。

## 7. 运维与检查

「实例运维」展示部署目标、平台实例、所在节点、数据卷、内核版本和健康状态。拓扑使用内核实际报告的设备身份和链路，两个端点的观测不一致会显示诊断。目标详情提供企业原管理系统的入口。

| 现象 | 检查内容 |
| --- | --- |
| 连接器离线 | 服务日志、Node 版本、目标凭证、面板 HTTPS 连接 |
| 连接器在线且平台观测过期 | 平台认证、API 可达性及管理程序运行状态 |
| 资源申请或启动中 | 实例 `message`、平台配额、节点资源、镜像拉取状态和 PVC 事件 |
| 停止等待确认 | 旧 Pod/虚拟机终止状态、存储独占挂载和平台故障隔离流程 |
| 内核就绪但发现不到设备 | 中继域名及出口策略、发现组授权、客户端配对及设备空间成员状态 |
| 内核版本不可选 | 各已分配目标的版本目录及其共同版本 |
| 本地数据持续增长 | 已分配卷的容量、平台存储配额、备份和保留策略 |

开发验证在本目录执行。

```sh
npm run check
npm run check --prefix web
npm test
```

回归测试覆盖面板认证后的真实 HTTP 入口、明确目标分配、平台停止确认、存储策略、版本制品不可变性、用量采样以及 Kubernetes 生命周期调用。目标平台上线时还需要验证真实 CSI、网络策略、故障隔离和内核运行情况。

| 目录 | 内容 |
| --- | --- |
| `src/control/` | 账号、授权、工作空间和应用生命周期控制 |
| `src/platform/` | Kubernetes 对接及企业管理程序连接器 |
| `src/shared/` | 共享协议及边界校验 |
| `web/` | React 管理面板和用户面板 |
| `deploy/` | 平台连接示例、RBAC、服务单元和内核镜像约定 |
| `tests/` | 管理器生命周期回归测试 |
