import type { Manager } from '../../../src/shared/contracts'
import type { LiveData } from '../api'
import { Empty, PageTitle, Section, Status, Table, kernelStatus } from '../components/ui'
import type { Actions } from './Admin'

// Format measured timestamps in the administrator's locale.
export function reportedAt(value: number) { return value ? new Date(value * 1000).toLocaleString('zh-CN') : '尚未上报' }

// Inspect platform resources and link application instances to their original infrastructure.
export function HostDetails({ node, data, modal }: { node: Manager; data: LiveData } & Actions) {
  const { platform, versions } = node
  const inventory = data.inventory.find(item => item.manager === node.id)
  const workspaces = new Map(data.workspaces.map(item => [item.id, item]))
  return <><a className="text-button host-back" href="#nodes">返回部署目标</a>
    <PageTitle title={node.name} description="查看部署平台、发布版本和 Operit 实例。" action={platform?.consoleUrl && <a className="button secondary" href={platform.consoleUrl} target="_blank" rel="noreferrer">打开平台管理系统</a>} />
    <Section title="平台连接">
      <dl className="host-facts"><div><dt>平台</dt><dd>{platform?.kind ?? '等待上报'}</dd></div><div><dt>管理范围</dt><dd>{platform?.scope ?? '等待上报'}</dd></div>
        <div><dt>连接器</dt><dd><Status tone={node.seen >= data.expired ? 'green' : 'gray'}>{node.seen >= data.expired ? '在线' : '离线'}</Status></dd></div>
        <div><dt>最后心跳</dt><dd>{reportedAt(node.seen)}</dd></div><div><dt>存储策略</dt><dd>{platform?.storagePolicies.map(policy => policy === 'persistent' ? '持久实例卷' : '临时实例').join('、')}</dd></div>
        <div><dt>平台最近观测</dt><dd>{reportedAt(platform?.observed ?? 0)}</dd></div>
        <div><dt>授权挂载</dt><dd>{data.exports.filter(entry => entry.manager === node.id).map(entry => entry.name).join('、') || '—'}</dd></div>
      </dl>
    </Section>
    <Section title="平台节点" description="显示平台上报的就绪状态与可分配资源。资源使用率、存储配额和告警可在原管理系统中查看。">
      <Table headers={['节点', '状态', '可分配 CPU', '可分配内存']} empty="平台连接未启用节点查询，或尚无节点上报。">{platform?.nodes.map(host => <tr key={host.name}><td>{host.name}</td><td><Status tone={platform.observed < data.expired ? 'gray' : host.ready ? 'green' : 'amber'}>{platform.observed < data.expired ? '观测过期' : host.ready ? '就绪' : '未就绪'}</Status></td><td>{host.cpu}</td><td>{host.memory}</td></tr>) ?? []}</Table>
    </Section>
    <Section title="版本管理" description={`连接器 ${versions?.agent ?? '等待上报'} · 面板 ${data.managerVersion}`} action={<button className="button secondary" onClick={() => modal({ title: '更新连接器', description: '通过企业现有的服务或发布系统更新连接器部署，保留目标凭证和平台配置。一个部署目标运行一个连接器。', secrets: [{ label: '配套版本', value: data.managerVersion ?? '' }, { label: '启动入口', value: 'node --env-file=manager.env src/platform/main.ts' }] })}>连接器部署信息</button>}>
      <Table headers={['Operit 版本', '平台制品']} empty="在平台配置中发布内核版本后会出现在这里。">{versions?.kernels.map(release => <tr key={release.version}><td>{release.version}</td><td><code>{release.artifact}</code></td></tr>) ?? []}</Table>
      <p className="surface-note">版本制品由企业发布系统构建和分发。配置中发布新版本并重启连接器后，用户可以选择该版本。</p>
    </Section>
    <Section title="托管实例" description={inventory ? `最近盘点 ${reportedAt(inventory.observed)}` : '等待实例盘点'}>
      <Table headers={['工作空间', '平台实例', '所在节点', '数据卷', 'Operit 版本', '平台状态', '内核状态', '操作']} empty="当前没有实例记录。">{inventory?.containers.map(instance => <tr key={instance.container}>
        <td>{workspaces.get(instance.workspace)?.title ?? instance.workspace}</td><td><code>{instance.container}</code></td><td>{instance.node ?? '等待调度'}</td><td>{instance.volume ?? '临时数据'}</td><td>{instance.version}</td><td>{instance.state}</td>
        <td><Status tone={instance.observed < data.expired ? 'gray' : instance.kernel === 'stopped' ? 'gray' : kernelStatus[instance.kernel][0]}>{instance.observed < data.expired ? '观测过期' : instance.kernel === 'stopped' ? '已停止' : kernelStatus[instance.kernel][1]}</Status></td>
        <td><a className="text-button" href={`#operations/${instance.workspace}`}>查看拓扑</a></td></tr>) ?? []}</Table>
      {!platform && <Empty>等待连接器接入企业管理平台。</Empty>}
    </Section>
  </>
}
