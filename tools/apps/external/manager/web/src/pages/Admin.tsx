import { ArrowRight, HardDrive, Network, Plus, Search } from 'lucide-react'
import { useState } from 'react'
import type { Allocation, Manager, Workspace } from '../../../src/shared/contracts'
import type { LiveData, Post } from '../api'
import { RuntimeStatus } from '../components/RuntimeStatus'
import { HostDetails, HostReportStatus, Usage, hostUsage, reportedAt } from './Host'
import { Empty, Field, PageTitle, Section, Status, Table, ViewAll, kernelStatus, workspaceStatus, type ModalSpec } from '../components/ui'

export type Actions = { post: Post; modal: (spec: ModalSpec) => void; notify: (message: string) => void }
type AdminProps = Actions & { data: LiveData; go: (section: string) => void }


// Render the administrator landing page with operational counts and direct entry points.
export function Overview({ data, go, ...actions }: AdminProps) {
  const online = (node: Manager) => node.seen >= data.expired
  const pending = data.workspaces.filter(item => item.state === 'pending')
  const active = data.workspaces.filter(item => item.execution === 'running')
  const queued = data.workspaces.filter(item => item.execution === 'queued').length
  const onlineNodes = data.managers.filter(online)
  const nodesOnline = onlineNodes.length
  const slots = onlineNodes.reduce((total, node) => total + node.slots, 0)
  const used = onlineNodes.reduce((total, node) => total + node.in_use, 0)
  const cards = [
    { name: '运行空间', amount: active.length, detail: `${queued} 个空间排队启动`, page: 'workspaces' },
    { name: '待审批', amount: pending.length, detail: '工作空间申请', page: 'workspaces/pending' },
    { name: '在线节点', amount: nodesOnline, detail: `共 ${data.managers.length} 台计算节点`, page: 'nodes' },
    { name: '在线内核名额', amount: slots, detail: `${used} 个已占用`, page: 'nodes' },
  ]
  return <>
    <PageTitle title="部署总览" description="查看运行容量、节点健康与待处理申请。" action={<button className="button primary" onClick={() => enroll(actions)}><Plus size={16} />注册节点</button>} />
    <div className="metrics">{cards.map(({ name, amount, detail, page }) => <button type="button" key={name} className="metric" onClick={() => go(page)}><div className="metric-head"><span>{name}</span><ArrowRight size={15} className="metric-arrow" /></div><strong>{amount}</strong><small>{detail}</small></button>)}</div>
    <div className="overview-grid">
      <Section title="计算容量" description="有近期心跳的节点及其名额占用。" action={<ViewAll onClick={() => go('nodes')}>查看节点</ViewAll>}>
        <div className="capacity-summary"><div><strong>{used} <span>/ {slots}</span></strong><span>已占用名额</span></div>
          <progress value={used} max={Math.max(1, slots)} aria-label="在线内核名额占用" /></div>
        {onlineNodes.length ? <div className="capacity-nodes">{onlineNodes.slice(0, 4).map(node => <div className="capacity-node" key={node.id}>
          <span>{node.name}</span><progress value={node.in_use} max={node.slots} aria-label={`${node.name} 名额占用`} /><small>{node.in_use} / {node.slots}</small>
        </div>)}</div> : <Empty>计算节点上线后将在这里显示容量。</Empty>}
      </Section>
      <Section title="待审批申请" description={`${pending.length} 个工作空间待处理`} action={<ViewAll onClick={() => go('workspaces/pending')} />}>
        {pending.length ? <div className="request-list">{pending.slice(0, 4).map(item => <div className="request-row" key={item.id}>
          <div><strong>{item.title}</strong><small>{item.owner}</small></div>
          <button className="button secondary small" onClick={() => approve(data, item, actions)}>审批</button>
        </div>)}</div> : <Empty>当前没有待审批的申请。</Empty>}
      </Section>
    </div>
    <Section title="最近工作空间" description="按申请顺序显示最近的工作空间。" action={<ViewAll onClick={() => go('workspaces')} />}>
      <Table headers={['名称', '所属用户', '部署节点', '审批状态', '运行状态']} empty="用户提交申请后会出现在这里。">{data.workspaces.slice(0, 5).map(item => <tr key={item.id}><td><strong>{item.title}</strong></td><td>{item.owner}</td><td>{data.allocations.filter(node => node.workspace === item.id).length} 台</td><td><Status tone={workspaceStatus[item.state][0]}>{workspaceStatus[item.state][1]}</Status></td><td>{item.state === 'active' && <RuntimeStatus workspace={item} />}</td></tr>)}</Table>
    </Section>
  </>
}

// Show the eligible placement nodes before the owner requests compute.
function ApproveFields({ data }: { data: LiveData }) {
  const nodes = data.managers
  const [selected, setSelected] = useState(nodes[0]?.id ?? '')
  const partners = new Set(data.pairings.flatMap(pair => pair.left_id === selected ? [pair.right_id] : pair.right_id === selected ? [pair.left_id] : []))
  const count = nodes.filter(node => selected === node.id || partners.has(node.id)).length
  return <><Field label="主节点"><select name="manager" value={selected} onChange={event => setSelected(event.target.value)} required>{!nodes.length && <option value="">尚未注册节点</option>}{nodes.map(node => <option key={node.id} value={node.id}>{node.name}</option>)}</select></Field><Field label="分配节点数" help={`主节点及手动配对节点共 ${count} 台。用户启动时再占用容量。`}><input type="number" name="count" key={selected} min={1} max={count} defaultValue={1} required /></Field></>
}

// Approve an application with a primary node and an explicit allocation count.
function approve(data: LiveData, item: Workspace, { modal, post, notify }: Actions) {
  modal({ title: '审批工作空间', description: `${item.owner} 申请的「${item.title}」`, submit: '批准工作空间', fields: <ApproveFields data={data} />,
    action: async fields => { await post('/workspace/approve', { id: item.id, manager: fields.get('manager'), count: Number(fields.get('count')) }); notify('已批准工作空间，用户可按需启动') } })
}

// Create a node enrollment and reveal its credential once after the request completes.
function enroll({ modal, post }: Actions) {
  modal({ title: '注册计算节点', description: '注册后，将签发凭证用于连接该节点上的 Operit 管理器。', submit: '注册并生成凭证',
    fields: <><Field label="节点名称" help="3–48 个英文字母、数字、点、下划线或连字符。"><input name="name" placeholder="compute-01" required pattern="[a-zA-Z0-9][a-zA-Z0-9_.\-]{2,47}" /></Field><Field label="内核容量"><input name="slots" type="number" min={1} max={32} defaultValue={4} required /></Field></>,
    action: async fields => {
      const { enrollment } = await post<{ enrollment: string }>('/managers/enroll', { name: fields.get('name'), slots: Number(fields.get('slots')) })
      modal({ title: '节点注册成功', description: '在 Linux 节点安装管理器，配置面板地址、中继地址和节点凭证，再启动服务。凭证只显示一次。', secrets: [
        { label: 'Linux 安装命令', value: 'bash install-agent.sh operit-manager-VERSION.tar.gz SHA256' },
        { label: '配置文件', value: '~/.config/operit-manager/manager.env' },
        { label: '节点凭证（OPERIT_MANAGER_CREDENTIAL）', value: enrollment },
        { label: '启动命令', value: 'systemctl --user enable --now operit-manager' },
      ] })
      return false
    } })
}

// Edit the read-only host directory grants of one allocated node.
function mounts(data: LiveData, workspace: Workspace, node: Allocation, { modal, post, notify }: Actions) {
  const available = data.exports.filter(entry => entry.manager === node.manager)
  const selected = data.enabled_exports.filter(entry => entry.workspace === workspace.id && entry.manager === node.manager).map(entry => entry.name)
  modal({ title: '管理宿主挂载', description: `${workspace.title} · ${node.name}。目录快照以只读方式挂载。保存后会重建该节点的内核。`, submit: '保存并重建',
    fields: available.length ? <fieldset className="checks"><legend>已发布目录</legend>{available.map(entry => <label key={entry.name}><input name="exports" type="checkbox" value={entry.name} defaultChecked={selected.includes(entry.name)} /><span><strong>{entry.name}</strong><small>/mnt/operit-host/{entry.name}</small></span></label>)}</fieldset> : <Empty>该节点尚未发布可挂载的目录。</Empty>,
    action: available.length || selected.length ? async fields => { await post('/workspace/exports', { id: workspace.id, manager: node.manager, exports: fields.getAll('exports') }); notify('挂载配置已保存') } : undefined })
}

// Confirm an operation that interrupts an existing workspace or account.
function confirm(actions: Actions, title: string, description: string, path: string, values: Record<string, unknown>, danger = true, submit = '确认') {
  actions.modal({ title, description, submit, danger, action: async () => { await actions.post(path, values); actions.notify('更改已保存') } })
}

// Render searchable workspace records and per-node management actions.
export function WorkspaceAdmin({ data, ...actions }: AdminProps) {
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState(location.hash === '#workspaces/pending' ? 'pending' : 'all')
  const [selected, setSelected] = useState<string>()
  const visible = data.workspaces.filter(item => (filter === 'all' || item.state === filter) && `${item.title} ${item.owner}`.toLowerCase().includes(query.trim().toLowerCase()))
  const active = data.workspaces.find(item => item.id === selected && item.state === 'active')
  const allocations = data.allocations.filter(item => item.workspace === selected)
  return <><PageTitle title="工作空间" description="审批申请、检查内核运行状态，并管理各节点的宿主挂载。" />
    <Section title="工作空间列表" description={`共 ${data.workspaces.length} 个工作空间`}>
      <div className="toolbar"><label className="search"><Search size={16} /><input placeholder="搜索空间或申请人" aria-label="搜索空间或申请人" value={query} onChange={event => setQuery(event.target.value)} /></label><select aria-label="按状态筛选" value={filter} onChange={event => setFilter(event.target.value)}><option value="all">所有状态</option>{Object.entries(workspaceStatus).map(([state, [, label]]) => <option key={state} value={state}>{label}</option>)}</select></div>
      <Table key={`${filter}:${query}`} headers={['名称', '所属用户', '审批状态', '运行状态', '操作']} empty="没有符合条件的工作空间。">{visible.map(item => <tr key={item.id} className={selected === item.id ? 'selected' : undefined}><td><strong>{item.title}</strong></td><td>{item.owner}</td><td><Status tone={workspaceStatus[item.state][0]}>{workspaceStatus[item.state][1]}</Status></td><td>{item.state === 'active' && <RuntimeStatus workspace={item} />}</td><td>{item.state === 'pending' ? <button className="button secondary small" onClick={() => approve(data, item, actions)}>审批</button> : item.state === 'active' ? <button className="button secondary small" aria-expanded={selected === item.id} onClick={() => setSelected(selected === item.id ? undefined : item.id)}>{selected === item.id ? '收起详情' : '管理空间'}</button> : '—'}</td></tr>)}</Table>
    </Section>
    {active && <Section title={active.title} description="分配与宿主挂载" action={<div className="row-actions">{(active.execution === 'queued' || active.execution === 'running') && <button className="button secondary" onClick={() => confirm(actions, '释放运行容量', '将取消排队或停止该工作空间的容器，数据卷会保留。', '/user/runtime/stop', { id: active.id }, true, '释放容量')}>释放容量</button>}<button className="button secondary red-text" onClick={() => confirm(actions, '撤销工作空间', '将停止所有内核并注销发现组访问。用户数据卷将保留。', '/workspace/revoke', { id: active.id }, true, '撤销访问')}>撤销访问</button></div>}>
      <Table headers={['节点', '内核状态', '挂载目录', '操作']} empty="该空间还没有计算节点。">{allocations.map(node => {
        const [tone, label] = node.seen < data.expired ? ['gray', '节点离线'] : active.execution === 'running' ? kernelStatus[node.status] : ['gray', '未运行']
        return <tr key={node.manager}><td className="strong">{node.name}</td><td><Status tone={tone}>{label}</Status></td><td>{data.enabled_exports.filter(entry => entry.workspace === active.id && entry.manager === node.manager).length} 个</td><td><div className="row-actions"><button className="button secondary small" onClick={() => mounts(data, active, node, actions)}><HardDrive size={14} />管理挂载</button><button className="button secondary small" onClick={() => confirm(actions, '重建内核', `将停止 ${node.name} 上的内核，再使用原数据卷启动。正在执行的任务会中断。`, '/workspace/rebuild', { id: active.id, manager: node.manager }, false, '重建内核')}>重建</button></div></td></tr>
      })}</Table>
    </Section>}
  </>
}

// Render node enrollment, capacity, and administrator-approved pairings.
export function Nodes({ data, nodeId, ...actions }: AdminProps & { nodeId?: string }) {
  const [query, setQuery] = useState('')
  const selected = data.managers.find(node => node.id === nodeId)
  const online = (node: Manager) => node.seen >= data.expired
  const { modal, post, notify } = actions
  // Open the two-node pairing form and persist the administrator's choice.
  function pair() {
    const options = data.managers.map(node => <option key={node.id} value={node.id}>{node.name}</option>)
    modal({ title: '配对计算节点', description: '审批时可将两台已配对的节点一起分配给同一工作空间。', submit: '建立配对', fields: <><Field label="节点一"><select name="left" defaultValue="" required><option value="" disabled>选择节点</option>{options}</select></Field><Field label="节点二"><select name="right" defaultValue="" required><option value="" disabled>选择节点</option>{options}</select></Field></>,
      action: async fields => { await post('/managers/pair', { left: fields.get('left'), right: fields.get('right') }); notify('节点已配对') } })
  }
  if (selected) return <HostDetails node={selected} data={data} {...actions} />
  if (nodeId) return <><PageTitle title="节点不可用" description="请从节点清单选择已注册的服务器。" /><a className="text-button" href="#nodes">返回计算节点</a></>
  const search = query.trim().toLowerCase()
  const visible = data.managers.filter(node => `${node.name} ${node.host?.hostname ?? ''}`.toLowerCase().includes(search))
  return <><PageTitle title="计算节点" description="集中查看各台服务器的在线状态、资源占用和容器容量。" action={<button className="button primary" onClick={() => enroll(actions)}><Plus size={16} />注册节点</button>} />
    <Section title="节点清单" description={`${data.managers.filter(online).length} / ${data.managers.length} 台管理器在线 · ${data.managers.filter(node => node.host && node.host.observed >= data.expired).length} 台宿主机有最新指标`}>
      <div className="toolbar"><label className="search"><Search size={16} /><input aria-label="搜索节点" placeholder="搜索节点或主机名" value={query} onChange={event => setQuery(event.target.value)} /></label></div>
      <Table key={search} headers={['节点', '管理器', 'CPU', '内存', 'Podman 存储', '内核名额', '资源上报']} empty="没有符合条件的节点。">{visible.map(node => {
        const metrics = node.host && node.host.observed >= data.expired ? hostUsage(node.host) : null
        return <tr key={node.id}>
          <td><a className="host-link" href={`#nodes/${node.id}`}>{node.name}</a>{node.host && node.host.hostname !== node.name && <small className="ops-sub">{node.host.hostname}</small>}</td>
          <td><Status tone={online(node) ? 'green' : 'gray'}>{online(node) ? '在线' : '离线'}</Status>{node.versions && <small className="ops-sub">v{node.versions.agent}</small>}</td>
          {['CPU', '内存', '存储'].map((label, index) => <td key={label}>{metrics ? <Usage label={`${node.name} ${label}使用率`} value={metrics[index]} /> : <span className="muted">—</span>}</td>)}
          <td><span className="capacity">{node.in_use} / {node.slots}</span></td>
          <td><HostReportStatus node={node} expired={data.expired} />{node.host && <small className="ops-sub">{reportedAt(node.host.observed)}</small>}</td>
        </tr>
      })}</Table>
    </Section>
    <Section title="节点配对" action={<button className="button secondary" onClick={pair} disabled={data.managers.length < 2}><Network size={16} />配对节点</button>}>
      <Table headers={['节点一', '节点二']} empty="尚未建立节点配对。">{data.pairings.map(item => <tr key={`${item.left_id}-${item.right_id}`}><td className="strong">{item.left_name}</td><td>{item.right_name}</td></tr>)}</Table>
    </Section>
  </>
}

// Render manageable member accounts and revoke access when disabling a member.
export function Accounts({ data, ...actions }: AdminProps) {
  return <><PageTitle title="用户管理" description="查看注册用户并管理工作空间访问权限。" /><Section title="成员列表" description={`共 ${data.accounts.length} 个用户账号`}><Table headers={['用户', '工作空间', '账号状态', '操作']} empty="还没有注册用户。">{data.accounts.map(user => <tr key={user.name}><td className="strong">{user.name}</td><td>{data.workspaces.filter(item => item.owner === user.name && item.state === 'active').length} 个已批准</td><td><Status tone={user.disabled ? 'gray' : 'green'}>{user.disabled ? '已停用' : '已启用'}</Status></td><td><button className={`button secondary small${user.disabled ? '' : ' red-text'}`} onClick={() => confirm(actions, user.disabled ? '启用账号' : '停用账号', user.disabled ? `恢复 ${user.name} 登录和申请工作空间的权限。` : `将结束 ${user.name} 的现有会话，撤销该账号的发现组访问并停止内核。`, `/admin/account/${user.disabled ? 'enable' : 'disable'}`, { name: user.name }, !user.disabled, user.disabled ? '启用账号' : '停用账号')}>{user.disabled ? '启用' : '停用'}</button></td></tr>)}</Table></Section></>
}
