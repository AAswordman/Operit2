import type { HostMetrics, Manager, ResourceUsage } from '../../../src/shared/contracts'
import type { LiveData } from '../api'
import { Empty, Field, PageTitle, Section, Status, Table, kernelStatus } from '../components/ui'
import type { Actions } from './Admin'

// Format a byte count using binary storage units.
function capacity(bytes: number) {
  if (bytes >= 2 ** 40) return `${(bytes / 2 ** 40).toFixed(1)} TiB`
  if (bytes >= 2 ** 30) return `${(bytes / 2 ** 30).toFixed(1)} GiB`
  return `${Math.round(bytes / 2 ** 20)} MiB`
}

// Calculate rounded resource usage without classifying small values as full.
function percentage({ used, total }: ResourceUsage) { return Math.floor(100 * used / total) }

// Format timestamps from the control plane using the operator's locale.
export function reportedAt(value: number) { return value ? new Date(value * 1000).toLocaleString('zh-CN') : '尚未上报' }

// Distinguish live host metrics from missing or stale reports.
export function HostReportStatus({ node, expired }: { node: Manager; expired: number }) {
  if (!node.host) return <Status tone="gray">等待指标</Status>
  return node.host.observed >= expired ? <Status tone="green">采集正常</Status> : <Status tone="amber">采集过期</Status>
}

// Render a compact resource meter with a distinct high-usage state.
export function Usage({ value, label }: { value: number | null; label: string }) {
  if (value === null) return <span className="muted">采样中</span>
  return <div className={`host-meter${value >= 90 ? ' high' : ''}`}>
    <progress max={100} value={value} aria-label={label} /><span>{value}%</span>
  </div>
}

// Show host resource values in the fleet list with three consistent units.
export function hostUsage(host: HostMetrics) {
  return [host.cpuPercent, percentage(host.memory), percentage(host.storage)] as const
}

// Inspect one physical node and link each managed workload back to its container topology.
export function HostDetails({ node, data, modal, post, notify }: { node: Manager; data: LiveData } & Actions) {
  const { host, versions } = node
  const inventory = data.inventory.find(item => item.manager === node.id)
  const workspaces = new Map(data.workspaces.map(item => [item.id, item]))
  // Queue an immutable kernel image for this node's configured artifact repository.
  function install() {
    modal({ title: '安装 Operit 版本', description: `在 ${node.name} 安装指定版本。工作空间下次启动时可以选择已安装版本。`, submit: '开始安装',
      fields: <><Field label="内核版本"><input name="version" required maxLength={64} placeholder="2.0.0-preview.50" /></Field>
        <Field label="归档 SHA-256" help="填写该节点架构对应的 Linux CLI 完整归档校验值。"><input name="sha256" required pattern="[0-9a-fA-F]{64}" /></Field></>,
      action: async fields => {
        await post('/managers/install-kernel', { manager: node.id, version: String(fields.get('version')).trim(), sha256: String(fields.get('sha256')).trim().toLowerCase() })
        notify('已提交内核安装任务')
      } })
  }
  // Show the host command for upgrading the independently versioned manager service.
  function updateManager() {
    modal({ title: '安装或更新节点管理器', description: `当前面板配套的管理器版本为 ${data.managerVersion}。将发行包和安装脚本上传到 ${node.name} 后执行命令。`,
      secrets: [
        { label: 'Linux 更新命令', value: `bash install-agent.sh operit-manager-${data.managerVersion}.tar.gz SHA256` },
      ] })
  }
  return <>
    <a className="text-button host-back" href="#nodes">返回计算节点</a>
    <PageTitle title={node.name} description="查看服务器资源、节点连接和运行在这台机器上的容器。" />
    <Section title="节点资源" description={host && host.observed < data.expired ? '下方显示最后一次上报的快照。' : '磁盘指标来自 Podman 存储所在的文件系统。'} action={<HostReportStatus node={node} expired={data.expired} />}>
      {host ? <div className="host-resources">
        <div><h3>CPU</h3><Usage value={host.cpuPercent} label={`${node.name} CPU 使用率`} /><small>{host.cpuCount} 个逻辑核心 · 1 / 5 / 15 分钟负载 {host.load.map(value => value.toFixed(2)).join(' / ')}</small></div>
        {([{ name: '内存', resource: host.memory }, { name: 'Podman 存储', resource: host.storage }]).map(({ name, resource }) => <div key={name}>
          <h3>{name}</h3><Usage value={percentage(resource)} label={`${node.name} ${name}使用率`} />
          <small>{capacity(resource.used)} / {capacity(resource.total)} 已用 · {capacity(resource.available)} 可用</small>
        </div>)}
      </div> : <Empty>节点管理器首次上报后会显示资源指标。</Empty>}
      <dl className="host-facts">
        {host && <><div><dt>主机名</dt><dd>{host.hostname}</dd></div><div><dt>内核与架构</dt><dd>{host.kernel} · {host.architecture}</dd></div>
          <div><dt>运行时长</dt><dd>{Math.floor(host.uptime / 86400)} 天 {Math.floor(host.uptime % 86400 / 3600)} 小时</dd></div></>}
        <div><dt>管理器</dt><dd><Status tone={node.seen >= data.expired ? 'green' : 'gray'}>{node.seen >= data.expired ? '在线' : '离线'}</Status></dd></div>
        <div><dt>管理器心跳</dt><dd>{reportedAt(node.seen)}</dd></div>
        <div><dt>资源最后上报</dt><dd>{reportedAt(host?.observed ?? 0)}</dd></div>
        <div><dt>发布目录</dt><dd>{data.exports.filter(entry => entry.manager === node.id).map(entry => entry.name).join('、') || '—'}</dd></div>
      </dl>
    </Section>
    <Section title="版本管理" description={`节点管理器 ${versions?.agent ?? '等待上报'}`} action={<div className="row-actions">
      {data.managerVersion && <button className="button secondary" onClick={updateManager}>管理器更新命令</button>}
      {versions?.canInstall && <button className="button primary" disabled={versions.install?.status === 'pending'} onClick={install}>安装内核版本</button>}
    </div>}>
      <dl className="host-facts">
        <div><dt>已安装内核</dt><dd>{versions?.kernels.join('、') || '尚未上报版本镜像'}</dd></div>
        <div><dt>制品库</dt><dd>{versions?.canInstall ? '已配置' : '请在节点配置 OPERIT_KERNEL_REPOSITORY'}</dd></div>
        {versions?.install && <div><dt>最近安装 · {versions.install.version}</dt><dd>
          {versions.install.status === 'pending' ? <Status tone="amber">等待节点完成</Status> : versions.install.status === 'installed' ? <Status tone="green">已安装</Status> : <Status tone="red">安装失败</Status>}
        </dd></div>}
      </dl>
    </Section>
    <Section title="托管容器" description={inventory ? `最后上报 ${reportedAt(inventory.observed)}` : '等待容器盘点'}
      action={inventory && inventory.observed < data.expired ? <Status tone="amber">盘点过期</Status> : undefined}>
      <Table headers={['工作空间', '容器 ID', 'Operit 版本', 'Podman 状态', '内核状态', '操作']} empty="当前没有容器记录。">
        {inventory?.containers.map(container => <tr key={container.container}>
          <td><strong>{workspaces.get(container.workspace)?.title ?? container.workspace}</strong></td><td><code>{container.container}</code></td>
          <td>{container.version ?? '本地镜像'}</td><td>{container.state}</td><td><Status tone={container.kernel === 'stopped' ? 'gray' : kernelStatus[container.kernel][0]}>{container.kernel === 'stopped' ? '已停止' : kernelStatus[container.kernel][1]}</Status></td>
          <td><a className="text-button" href={`#operations/${container.workspace}`}>查看拓扑</a></td>
        </tr>) ?? []}
      </Table>
    </Section>
  </>
}
