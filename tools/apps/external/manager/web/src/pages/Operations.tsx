import { useState } from 'react'
import { Network } from 'lucide-react'
import type { ContainerObservation, LinkObservation, NodeInventory } from '../../../src/shared/contracts'
import type { LiveData } from '../api'
import { Empty, Field, PageTitle, Section, Status, Table } from '../components/ui'
import type { Actions } from './Admin'

type Entry = ContainerObservation & { manager: string; name: string; fresh: boolean }
type Edge = { first: Entry; second: Entry; reports: { source: Entry; link: LinkObservation }[] }
const health = { ready: ['green', '内核就绪'], starting: ['amber', '启动中'], error: ['red', '内核异常'], stopped: ['gray', '已停止'] } as const
const reason = { reconcile: '容器调度或内核检查失败', gateway: '网关检查失败', topology: '拓扑采集失败', pairing: '配对状态采集失败' }
const linkStatus = { Online: ['green', '已连接'], Connecting: ['amber', '连接中'], Offline: ['red', '断开'], VersionMismatch: ['red', '协议不兼容'], Unknown: ['gray', '状态未知'] } as const

// Merge fresh observations of the same link by device identity within one workspace.
function observedLinks(entries: Entry[]) {
  const endpoints = new Map(entries.filter(entry => entry.fresh && entry.device).map(entry => [entry.device, entry]))
  const edges = new Map<string, Edge>()
  for (const source of endpoints.values()) {
    for (const link of source.links ?? []) {
      const target = endpoints.get(link.peer)
      if (!target || target === source) continue
      const [first, second] = source.manager < target.manager ? [source, target] : [target, source]
      const id = `${first.manager}-${second.manager}`
      const edge = edges.get(id) ?? { first, second, reports: [] }
      edge.reports.push({ source, link })
      edges.set(id, edge)
    }
  }
  return [...edges.values()]
}

// Display a discrepancy when the two kernels report different link states.
function edgeState(edge: Edge) {
  const [report] = edge.reports
  return edge.reports.every(item => item.link.state === report.link.state) ? linkStatus[report.link.state] : ['amber', '两端观测不一致']
}

// Display health from the latest inventory or mark stale host data explicitly.
function Health({ entry }: { entry: Entry }) {
  const [tone, label] = entry.fresh ? health[entry.kernel] : ['gray', '观测已过期']
  return <Status tone={tone}>{label}</Status>
}

// Plot directly observed links and let administrators inspect their endpoint containers.
function Graph({ entries, edges, chosen, pick }: { entries: Entry[]; edges: Edge[]; chosen?: string; pick: (manager: string) => void }) {
  const columns = Math.min(entries.length, 4)
  const width = columns * 200
  const points = new Map(entries.map((entry, index) => [entry.manager, { x: 100 + index % columns * 200, y: 60 + Math.floor(index / columns) * 115 }]))
  return <div className="topology-scroll"><svg className="topology" viewBox={`0 0 ${width} ${Math.ceil(entries.length / columns) * 115 + 10}`} width={width} role="group" aria-label="容器网络拓扑">
    {edges.map(edge => {
      const a = points.get(edge.first.manager)!, b = points.get(edge.second.manager)!
      const [tone, label] = edgeState(edge)
      const muted = chosen && chosen !== edge.first.manager && chosen !== edge.second.manager
      return <line key={`${edge.first.manager}-${edge.second.manager}`} className={`edge ${tone}${muted ? ' muted' : ''}`} x1={a.x} y1={a.y} x2={b.x} y2={b.y}><title>{edge.first.name} ↔ {edge.second.name} · {label}</title></line>
    })}
    {entries.map(entry => {
      const { x, y } = points.get(entry.manager)!
      const [tone, label] = entry.fresh ? health[entry.kernel] : ['gray', '观测已过期']
      return <g key={entry.manager} className={`graph-node ${chosen === entry.manager ? 'picked' : ''}`} tabIndex={0} role="button" aria-pressed={chosen === entry.manager} aria-label={`${entry.name} ${label}`} onClick={() => pick(entry.manager)} onKeyDown={event => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); pick(entry.manager) } }}>
        <rect x={x - 78} y={y - 31} width="156" height="62" rx="10" /><circle className={`graph-status ${tone}`} cx={x - 63} cy={y + 12} r="3.5" />
        <text x={x - 69} y={y - 7}>{entry.name.length > 17 ? `${entry.name.slice(0, 16)}…` : entry.name}</text><text className="graph-sub" x={x - 53} y={y + 16}>{label}</text>
      </g>
    })}
  </svg></div>
}

// Render current container inventory and per-workspace network diagnostics for administrators.
export function Operations({ data, post, modal, notify, workspaceId }: Actions & { data: LiveData; workspaceId?: string }) {
  const [workspace, setWorkspace] = useState(workspaceId ?? '')
  const [selected, setSelected] = useState<string>()
  const byManager = new Map<string, NodeInventory>(data.inventory.map(item => [item.manager, item]))
  const records = data.managers.flatMap(node => {
    const sample = byManager.get(node.id)
    return sample?.containers.map(item => ({ ...item, manager: node.id, name: node.name, fresh: sample.observed >= data.expired })) ?? []
  })
  const options = data.workspaces.filter(item => item.state === 'active' || records.some(entry => entry.workspace === item.id))
  const withLinks = records.find(entry => entry.fresh && entry.links?.length)
  const withInventory = options.find(item => records.some(entry => entry.workspace === item.id))
  const id = options.some(item => item.id === workspace) ? workspace : withLinks?.workspace ?? withInventory?.id ?? options[0]?.id
  const entries = records.filter(item => item.workspace === id)
  const edges = observedLinks(entries)
  const visibleEdges = edges.filter(edge => !selected || edge.first.manager === selected || edge.second.manager === selected)
  const online = records.filter(entry => entry.fresh && entry.state === 'running').length
  const issues = records.filter(entry => entry.fresh && (entry.kernel === 'error' || entry.kernel === 'stopped' || entry.diagnostic)).length
  const stale = data.managers.filter(node => (byManager.get(node.id)?.observed ?? 0) < data.expired).length

  // Toggle the selected topology endpoint and limit the connection details to that container.
  function pick(manager: string) { setSelected(selected === manager ? undefined : manager) }

  // Submit the existing generation-based rebuild action for a live allocation.
  function rebuild(entry: Entry) {
    modal({ title: '重建内核', description: `将重新创建 ${entry.name} 上的容器并继续使用原数据卷。运行中的任务会中断。`, submit: '重建内核', action: async () => {
      await post('/workspace/rebuild', { id: entry.workspace, manager: entry.manager }); notify('已请求重建内核')
    } })
  }

  return <><PageTitle title="容器运维" description="查看节点上报的 Podman 容器、内核健康和 Operit 连接。" />
    <div className="ops-counts"><div><strong>{online}</strong><span>运行中的容器</span></div><div><strong>{issues}</strong><span>需排查的容器</span></div><div><strong>{stale}</strong><span>缺少近期观测的节点</span></div></div>
    <Section title="工作空间拓扑" description="选择容器查看其连接状态、探测延迟与诊断。" action={options.length > 0 && <label className="ops-filter"><span>工作空间</span><select aria-label="拓扑工作空间" value={id} onChange={event => { setWorkspace(event.target.value); setSelected(undefined) }}>{options.map(item => <option key={item.id} value={item.id}>{item.title}</option>)}</select></label>}>
      {entries.length ? <><Graph entries={entries} edges={edges} chosen={selected} pick={pick} /><div className="topology-caption"><Network size={16} />{selected && !visibleEdges.length ? '当前容器没有可显示的链路观测。' : edges.length ? <>观测到 {edges.length} 条容器间连接<span>实线 · 已连接</span><span>虚线 · 等待、异常或未知</span></> : '当前没有观测到容器间连接。'}</div></> : <Empty>该工作空间尚无容器上报。</Empty>}
      {visibleEdges.length > 0 && <Table headers={['容器间链路', '连接状态', '观测延迟', '诊断']} empty="未观测到连接。">{visibleEdges.map(edge => {
        const [tone, status] = edgeState(edge)
        return <tr key={`${edge.first.manager}-${edge.second.manager}`}><td className="strong">{edge.first.name} ↔ {edge.second.name}</td><td><Status tone={tone}>{status}</Status></td><td>{edge.reports.map(({ source, link }) => <div key={source.manager}>{source.name} · {link.roundTripMs === null ? '无样本' : `${link.roundTripMs} ms`}</div>)}</td><td>{edge.reports.map(({ source, link }) => <div key={source.manager}>{source.name} · {link.state === 'Online' ? '连接已建立' : link.reason}</div>)}</td></tr>
      })}</Table>}
    </Section>
    <Section title="工作空间容器" description="Podman 状态与内核状态分别上报。">
      <Table headers={['计算节点', '容器 ID', 'Operit 版本', 'Podman', '内核健康', '启动时间', '操作']} empty="当前没有容器。">{entries.map(entry => <tr className={selected === entry.manager ? 'selected' : undefined} key={entry.container}><td><a className="host-link" href={`#nodes/${entry.manager}`}>{entry.name}</a></td><td><code>{entry.container}</code><small className="ops-sub">第 {entry.generation} 代</small></td><td>{entry.version ?? '本地镜像'}</td><td>{entry.state}</td><td><Health entry={entry} />{entry.diagnostic && <small className="ops-sub">{reason[entry.diagnostic]}</small>}</td><td>{entry.startedAt.startsWith('0001-') ? '尚未启动' : new Date(entry.startedAt).toLocaleString('zh-CN')}</td><td>{data.allocations.some(item => item.workspace === entry.workspace && item.manager === entry.manager) && options.find(item => item.id === entry.workspace)?.state === 'active' && <button className="button secondary small" onClick={() => rebuild(entry)}>重建</button>}</td></tr>)}</Table>
    </Section>
    <Section title="节点容器盘点"><Table headers={['节点', '实际容器', '运行', '预留容量', '最后观测']} empty="尚未注册节点。">{data.managers.map(node => {
      const sample = byManager.get(node.id)
      const fresh = sample && sample.observed >= data.expired
      return <tr key={node.id}><td><a className="host-link" href={`#nodes/${node.id}`}>{node.name}</a></td><td>{sample?.containers.length ?? '—'}</td><td>{sample?.containers.filter(entry => entry.state === 'running').length ?? '—'}</td><td>{node.slots}</td><td>{sample ? <div>{new Date(sample.observed * 1000).toLocaleString('zh-CN')} <Status tone={fresh ? 'green' : 'gray'}>{fresh ? '已上报' : '已过期'}</Status></div> : <Status tone="gray">等待上报</Status>}</td></tr>
    })}</Table></Section>
  </>
}
