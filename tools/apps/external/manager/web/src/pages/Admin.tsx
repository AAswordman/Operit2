import { HardDrive, Network, Plus, Search } from 'lucide-react'
import { useState } from 'react'
import type { Allocation, Manager, Workspace } from '../../../src/shared/contracts'
import type { LiveData, Post } from '../api'
import { RuntimeStatus } from '../components/RuntimeStatus'
import { HostDetails, reportedAt } from './Host'
import { duration } from './User'
import { Empty, Field, PageTitle, Section, Status, Table, ViewAll, kernelStatus, workspaceStatus, type ModalSpec } from '../components/ui'

export type Actions = { post: Post; modal: (spec: ModalSpec) => void; notify: (message: string) => void }
type AdminProps = Actions & { data: LiveData; go: (section: string) => void }


// Render the administrator landing page with operational counts and direct entry points.
export function Overview({ data, go, ...actions }: AdminProps) {
  const online = (node: Manager) => node.seen >= data.expired
  const pending = data.workspaces.filter(item => item.state === 'pending')
  const onlineNodes = data.managers.filter(online)
  const offline = data.managers.filter(node => !online(node))
  const used = onlineNodes.reduce((total, node) => total + node.in_use, 0)
  const active = data.workspaces.filter(item => item.state === 'active')
  const [filter, setFilter] = useState<Workspace['execution']>()
  const visible = active.filter(item => !filter || item.execution === filter)
  const labels = { running: '运行中', starting: '启动中', stopping: '停止中', idle: '未启动' }
  const counts = (Object.keys(labels) as Workspace['execution'][]).map(state => ({ state, count: active.filter(item => item.execution === state).length }))
  return <>
    <PageTitle title="部署总览" description={`${onlineNodes.length} / ${data.managers.length} 个目标在线 · 已申请 ${used} 个实例`} action={<button className="button primary" onClick={() => enroll(actions)}><Plus size={16} />注册目标</button>} />
    <div className="overview-grid">
      <div><Section title="工作空间运行情况" action={<ViewAll onClick={() => go('workspaces')}>管理空间</ViewAll>}>
        <div className="metrics">{counts.map(({ state, count }) => <button type="button" key={state} className={`metric ${state}`} aria-pressed={filter === state} onClick={() => setFilter(filter === state ? undefined : state)}>
          <span className="metric-head">{labels[state]}</span><strong>{count}</strong></button>)}</div>
        {active.length > 0 && <div className="distribution"><svg width="100%" height="16" viewBox={`0 0 ${active.length} 1`} preserveAspectRatio="none" aria-hidden="true">
          {counts.map(({ state, count }, index) => <rect key={state} className={state} x={counts.slice(0, index).reduce((total, item) => total + item.count, 0)} width={count} height={1} />)}
        </svg></div>}
        <div className="list-caption"><strong>{filter ? labels[filter] : '已批准的工作空间'} · {visible.length}</strong>{filter && <button className="text-button" onClick={() => setFilter(undefined)}>清除筛选</button>}</div>
        <Table key={filter} pageSize={8} headers={['工作空间', '所属用户', '运行状态', '累计用时']} empty={filter ? '没有符合筛选条件的工作空间。' : '批准申请后，可在这里查看工作空间的运行状态。'}>{visible.map(item => <tr key={item.id}>
          <td><a className="host-link" href={`#operations/${item.id}`}>{item.title}</a></td><td>{item.owner}</td><td><RuntimeStatus workspace={item} /></td><td>{duration(item.usageSeconds)}</td>
        </tr>)}</Table>
      </Section></div>
      <div><Section title={`待审批 · ${pending.length}`} action={<ViewAll onClick={() => go('workspaces/pending')} />}>
        {pending.length ? <div className="request-list">{pending.slice(0, 4).map(item => <div className="request-row" key={item.id}>
          <div><strong>{item.title}</strong><small>{item.owner}</small></div>
          <button className="button secondary small" onClick={() => approve(data, item, actions)}>审批</button>
        </div>)}</div> : <Empty>当前没有待审批的申请。</Empty>}
      </Section>
      <Section title="部署目标" description="实例占比仅统计在线目标" action={<ViewAll onClick={() => go('nodes')} />}>
        {data.managers.length ? <div className="capacity-nodes">{[...offline, ...onlineNodes.sort((left, right) => right.in_use - left.in_use)].slice(0, 4).map(node => <a className="capacity-node" key={node.id} href={`#nodes/${node.id}`}>
          <div><strong>{node.name}</strong><small>{node.platform?.scope}</small></div>
          {online(node) ? <><progress aria-label={`${node.name} 实例占比`} value={node.in_use} max={Math.max(1, used)} /><span>{node.in_use} 个实例</span></> : <Status tone="red">离线</Status>}
        </a>)}</div> : <Empty>注册部署目标并启动连接器后，即可查看实例分布。</Empty>}
      </Section></div>
    </div>
  </>
}

// Select the data-retention and idle policy of one explicitly chosen target.
function TargetPolicy({ node, primary = false }: { node: Manager; primary?: boolean }) {
  const policies = node.platform!.storagePolicies
  const [storage, setStorage] = useState(policies[0])
  return <div className="field"><label className="checks"><input type="checkbox" name="targets" value={node.id} defaultChecked={primary} disabled={primary} />{node.name}</label>
    {primary && <input type="hidden" name="targets" value={node.id} />}
    <Field label="实例数据"><select name={`storage-${node.id}`} value={storage} onChange={event => setStorage(event.target.value as typeof storage)}>
      {policies.map(policy => <option value={policy} key={policy}>{policy === 'persistent' ? '保留完整实例卷' : '停止后销毁全部实例数据'}</option>)}</select></Field>
    <label><input type="checkbox" name={`idle-${node.id}`} key={storage} defaultChecked={storage === 'persistent'} disabled={storage === 'ephemeral'} />允许聊天空闲回收计算实例</label>
  </div>
}

// Choose exact deployment targets from the administrator-approved pairings.
function ApproveFields({ data }: { data: LiveData }) {
  const nodes = data.managers.filter(node => node.platform)
  const [selected, setSelected] = useState(nodes[0]?.id ?? '')
  const partners = new Set(data.pairings.flatMap(pair => pair.left_id === selected ? [pair.right_id] : pair.right_id === selected ? [pair.left_id] : []))
  const primary = nodes.find(node => node.id === selected)
  return <><Field label="主部署目标"><select value={selected} onChange={event => setSelected(event.target.value)} required>{!nodes.length && <option value="">等待平台连接器上报</option>}{nodes.map(node => <option key={node.id} value={node.id}>{node.name}</option>)}</select></Field>
    {primary && <TargetPolicy key={primary.id} node={primary} primary />}
    {nodes.filter(node => partners.has(node.id)).map(node => <TargetPolicy key={`${selected}-${node.id}`} node={node} />)}
    <p>每个所选目标提供一个独立的 Operit 节点。集群内部的物理机器由平台分配。聊天空闲回收适用于可随时停止并保留卷的工作负载，后台常驻任务应关闭此项。</p>
    <label><input type="checkbox" name="acceptEphemeralLoss" />确认临时实例停止、故障重建时，其聊天、文件和节点身份会全部丢弃，后续启动需要重新配对。</label></>
}

// Approve an application with a primary node and an explicit allocation count.
function approve(data: LiveData, item: Workspace, { modal, post, notify }: Actions) {
  modal({ title: '审批工作空间', description: `${item.owner} 申请的「${item.title}」`, submit: '批准工作空间', fields: <ApproveFields data={data} />,
    action: async fields => { await post('/workspace/approve', { id: item.id,
      targets: fields.getAll('targets').map(manager => ({ manager, storage: fields.get(`storage-${manager}`), idleReclaim: fields.has(`idle-${manager}`) })),
      acceptEphemeralLoss: fields.has('acceptEphemeralLoss') }); notify('已批准工作空间，用户可按需启动') } })
}

// Create a node enrollment and reveal its credential once after the request completes.
function enroll({ modal, post }: Actions) {
  modal({ title: '注册部署目标', description: '一个目标对应企业现有集群、虚拟化平台，或受管理的专用设备。', submit: '注册并生成凭证',
    fields: <Field label="目标名称" help="3–48 个英文字母、数字、点、下划线或连字符。"><input name="name" placeholder="cluster-01" required pattern="[a-zA-Z0-9][a-zA-Z0-9_.\-]{2,47}" /></Field>,
    action: async fields => {
      const { enrollment } = await post<{ enrollment: string }>('/managers/enroll', { name: fields.get('name') })
      modal({ title: '部署目标已注册', description: '给此目标部署一个连接器，配置现有平台的访问方式。连接器可在支持 Node.js 24 的 Windows、Linux 或 macOS 上原生运行。凭证只显示一次。', secrets: [
        { label: '配置示例', value: 'deploy/manager.env.example 和 deploy/platform.example.json' },
        { label: '节点凭证（OPERIT_MANAGER_CREDENTIAL）', value: enrollment },
        { label: '启动命令', value: 'node --env-file=manager.env src/platform/main.ts' },
      ] })
      return false
    } })
}

// Edit the read-only host directory grants of one allocated node.
function mounts(data: LiveData, workspace: Workspace, node: Allocation, { modal, post, notify }: Actions) {
  const available = data.exports.filter(entry => entry.manager === node.manager)
  const selected = data.enabled_exports.filter(entry => entry.workspace === workspace.id && entry.manager === node.manager).map(entry => entry.name)
  modal({ title: '管理授权挂载', description: `${workspace.title} · ${node.name}。平台发布的数据卷以只读方式挂载。保存后会重建实例。${node.storage === 'ephemeral' ? '该临时实例的全部本地数据和节点身份会丢弃。' : ''}`, submit: '保存并重建', danger: node.storage === 'ephemeral',
    fields: available.length ? <fieldset className="checks"><legend>已发布目录</legend>{available.map(entry => <label key={entry.name}><input name="exports" type="checkbox" value={entry.name} defaultChecked={selected.includes(entry.name)} /><span><strong>{entry.name}</strong><small>/mnt/operit-host/{entry.name}</small></span></label>)}</fieldset> : <Empty>该节点尚未发布可挂载的目录。</Empty>,
    action: available.length || selected.length ? async fields => { await post('/workspace/exports', { id: workspace.id, manager: node.manager, exports: fields.getAll('exports') }); notify('挂载配置已保存') } : undefined })
}

// Adjust the idle policy without replacing the logical instance or changing its storage semantics.
function policy(node: Allocation, { modal, post, notify }: Actions) {
  modal({ title: '实例回收策略', description: '聊天空闲回收适用于可停止并保留卷的实例。常驻进程、独立同步和持续设备操作应关闭此项。', submit: '保存策略',
    fields: <label><input type="checkbox" name="idleReclaim" defaultChecked={node.idleReclaim} disabled={node.storage === 'ephemeral'} />允许聊天空闲回收计算实例</label>,
    action: async fields => { await post('/workspace/policy', { id: node.workspace, manager: node.manager, idleReclaim: fields.has('idleReclaim') }); notify('已更新回收策略') } })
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
    {active && <Section title={active.title} description="部署目标与授权挂载" action={<div className="row-actions">{(active.execution === 'starting' || active.execution === 'running') && <button className="button secondary" onClick={() => confirm(actions, '停止工作空间', '停止各平台上的实例。持久卷保留，临时实例的全部数据会销毁。', '/user/runtime/stop', { id: active.id }, true, '停止实例')}>停止实例</button>}<button className="button secondary red-text" onClick={() => confirm(actions, '撤销工作空间', '停止实例并撤销发现组访问。持久卷保留，临时实例的全部数据会销毁。', '/workspace/revoke', { id: active.id }, true, '撤销访问')}>撤销访问</button></div>}>
      <Table headers={['部署目标', '内核状态', '数据策略', '挂载目录', '操作']} empty="该空间还没有部署目标。">{allocations.map(node => {
        const executing = active.execution === 'starting' || active.execution === 'running'
        const [tone, label] = node.seen < data.expired ? ['gray', '连接器离线'] : !executing ? ['gray', '未运行']
          : node.status === 'ready' && node.observed < data.expired ? ['amber', '观测过期'] : kernelStatus[node.status]
        return <tr key={node.manager}>
          <td className="strong">{node.name}</td>
          <td><Status tone={tone}>{label}</Status>{node.message && <small className="ops-sub">{node.message}</small>}</td>
          <td>{node.storage === 'persistent' ? '保留完整实例卷' : '停止后销毁'}<small className="ops-sub">{node.idleReclaim ? '允许聊天空闲回收' : '手动停止'}</small></td>
          <td>{data.enabled_exports.filter(entry => entry.workspace === active.id && entry.manager === node.manager).length} 个</td>
          <td><div className="row-actions">
            <button className="button secondary small" onClick={() => policy(node, actions)}>回收策略</button>
            <button className="button secondary small" onClick={() => mounts(data, active, node, actions)}><HardDrive size={14} />管理挂载</button>
            <button className="button secondary small" onClick={() => confirm(actions, '重建内核', `${node.name} 上的任务会中断。${node.storage === 'persistent' ? '重新挂载原实例卷。' : '全部实例数据和节点身份会丢弃，需要重新配对。'}`, '/workspace/rebuild', { id: active.id, manager: node.manager }, node.storage === 'ephemeral', '重建内核')}>重建</button>
          </div></td>
        </tr>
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
  const visible = data.managers.filter(node => `${node.name} ${node.platform?.scope ?? ''}`.toLowerCase().includes(search))
  return <><PageTitle title="部署目标" description="接入企业现有的集群、虚拟化平台和专用设备管理系统。" action={<button className="button primary" onClick={() => enroll(actions)}><Plus size={16} />注册目标</button>} />
    <Section title="部署目标清单" description={`${data.managers.filter(online).length} / ${data.managers.length} 个连接器在线`}>
      <div className="toolbar"><label className="search"><Search size={16} /><input aria-label="搜索节点" placeholder="搜索节点或主机名" value={query} onChange={event => setQuery(event.target.value)} /></label></div>
      <Table key={search} headers={['部署目标', '连接器', '平台', '申请的实例', '最后心跳']} empty="没有符合条件的部署目标。">{visible.map(node => {
        return <tr key={node.id}>
          <td><a className="host-link" href={`#nodes/${node.id}`}>{node.name}</a><small className="ops-sub">{node.platform?.scope}</small></td>
          <td><Status tone={online(node) ? 'green' : 'gray'}>{online(node) ? '在线' : '离线'}</Status>{node.versions && <small className="ops-sub">v{node.versions.agent}</small>}</td>
          <td>{node.platform?.kind ?? '等待上报'}</td><td>{node.in_use}</td><td>{reportedAt(node.seen)}</td>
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
