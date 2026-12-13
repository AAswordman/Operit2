import { useState } from 'react'
import { ArrowRight, Plus } from 'lucide-react'
import type { Discovery, Workspace } from '../../../src/shared/contracts'
import type { LiveData } from '../api'
import { Empty, Field, PageTitle, Section, Status, Table, kernelStatus, workspaceStatus } from '../components/ui'
import type { Actions } from './Admin'
import { RuntimeStatus } from '../components/RuntimeStatus'

// Present the user's existing Operit discovery group and relay settings.
async function reveal(item: Workspace, rotate: boolean, { post, modal }: Actions): Promise<false> {
  const data = await post<Discovery>(`/user/discovery/${rotate ? 'rotate' : 'claim'}`, { id: item.id })
  modal({ title: rotate ? '发现组已更换' : '领取发现组', description: `${data.title} · 在 Operit 的连接设置中填写以下三项，然后发起设备配对。`, secrets: [
    { label: '中继器地址', value: data.server }, { label: '服务器访问令牌', value: data.token }, { label: '发现组密钥', value: data.discovery },
  ] })
  return false
}

// Format sampled kernel uptime for the account and each workspace.
export function duration(seconds: number) {
  if (seconds < 60) return `${seconds} 秒`
  const minutes = Math.floor(seconds / 60)
  return minutes < 60 ? `${minutes} 分钟` : `${Math.floor(minutes / 60)} 小时 ${minutes % 60} 分钟`
}

// Expose on-demand compute and queue controls to the workspace owner.
function RuntimeControls({ item, data, post, modal, notify }: Actions & { item: Workspace; data: LiveData }) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const { execution } = item
  const allocations = data.allocations.filter(node => node.workspace === item.id)
  const temporary = allocations.some(node => node.storage === 'ephemeral')
  const autoStop = allocations.length > 0 && allocations.every(node => node.idleReclaim && node.storage === 'persistent')
  const details = {
    idle: '启动时向所选部署平台申请资源。',
    starting: '平台正在调度或启动实例，具体进度显示在下方设备中。',
    running: autoStop ? `所有内核连续聊天空闲 ${duration(data.idleSeconds)}后回收计算实例并保留完整数据卷。` : '当前工作空间由用户或管理员停止。',
    stopping: '正在等待平台确认停止，并按各实例的数据策略处理存储。',
  }
  // Execute a runtime action and show the result in the owning workspace.
  async function change(action: 'start' | 'stop') {
    setBusy(true)
    setError('')
    try { await post(`/user/runtime/${action}`, { id: item.id }) }
    catch (problem) { setError((problem as Error).message) }
    finally { setBusy(false) }
  }
  // Ask before reclaiming a running workspace because this interrupts active tasks.
  function stop() {
    modal({ title: '停止工作空间', description: `正在执行的任务会中断。${temporary ? '临时实例的全部聊天、文件和节点身份会销毁，下次启动需要重新配对。' : '重新启动时挂载原有完整数据卷。'}`, submit: '停止实例', danger: true,
      action: async () => { await post('/user/runtime/stop', { id: item.id }); notify('已请求停止工作空间') } })
  }
  // Pin a published release while every platform has confirmed the workspace is stopped.
  function chooseVersion() {
    modal({ title: '选择 Operit 版本', description: '下次启动时，所有部署目标使用此版本。持久实例挂载原卷，降级前请管理员确认数据格式兼容并备份。', submit: '保存版本',
      fields: <Field label="Operit 内核版本"><select name="version" defaultValue={item.kernelVersion ?? ''} required>
        <option value="" disabled>选择版本</option>{item.availableVersions.map(version => <option key={version}>{version}</option>)}
      </select></Field>, action: async fields => {
        await post('/user/runtime/version', { id: item.id, version: fields.get('version') }); notify('已保存内核版本')
      } })
  }
  const versionReady = item.kernelVersion ? item.availableVersions.includes(item.kernelVersion) : !item.requiresVersion
  return <><div className="access-bar runtime-bar"><div><div className="runtime-heading"><strong>运行状态</strong><RuntimeStatus workspace={item} /></div><p>{details[execution]}</p></div>
    {execution === 'idle' && <button className="button primary" disabled={busy || !versionReady} onClick={() => void change('start')}>{busy ? '提交中…' : '启动工作空间'}</button>}
    {execution === 'starting' && <button className="button secondary" onClick={stop}>停止申请</button>}
    {execution === 'running' && <button className="button secondary" onClick={stop}>立即停止</button>}
  </div><div className="access-bar runtime-bar"><div><strong>Operit 版本</strong><p>{item.kernelVersion ?? (item.requiresVersion ? '请选择版本' : '未固定版本')}{item.kernelVersion && !versionReady && ' · 部分节点缺少该版本'}</p>
    {item.requiresVersion && !item.availableVersions.length && <p>请联系管理员在所有部署目标发布相同版本。</p>}
    {execution !== 'idle' && <p>工作空间空闲时可以切换版本。</p>}</div>
    {item.availableVersions.length > 0 && <button className="button secondary" disabled={execution !== 'idle'} onClick={chooseVersion}>选择版本</button>}
  </div>{temporary && <p role="note">此空间包含临时实例，停止、重建或平台故障替换时，其全部数据和节点身份会丢弃。</p>}{error && <div className="error" role="alert">{error}</div>}</>
}

// Render the workspace application, device access and pairing confirmations.
export function UserWorkspaces({ data, ...actions }: Actions & { data: LiveData }) {
  const { post, modal, notify } = actions
  // Submit a new workspace application to the administrator.
  function request() {
    modal({ title: '申请工作空间', description: '管理员审批后，你可以按需启动工作空间并领取发现组。', submit: '提交申请',
      fields: <Field label="工作空间名称"><input name="title" placeholder="例如：日常办公" required maxLength={80} /></Field>,
      action: async fields => { await post('/workspace/request', { title: fields.get('title') }); notify('工作空间申请已提交') } })
  }
  const ordered = [...data.workspaces.filter(item => item.state === 'active'), ...data.workspaces.filter(item => item.state !== 'active')]
  const usage = ordered.reduce((seconds, item) => seconds + item.usageSeconds, 0)
  return <><PageTitle title="我的工作空间" description="在 Operit 客户端连接管理员分配的计算节点。" action={<button className="button primary" onClick={request}><Plus size={16} />申请工作空间</button>} />
    {ordered.length > 0 && <Section title="用量统计" description="按节点累计内核就绪的时长。多台节点同时运行时分别计入。">
      <div className="capacity-summary"><div><strong>{duration(usage)}</strong><span>累计运行时长</span></div></div>
      <Table headers={['工作空间', '累计运行时长']} empty="暂无用量">{ordered.map(item => <tr key={item.id}><td>{item.title}</td><td>{duration(item.usageSeconds)}</td></tr>)}</Table>
    </Section>}
    {!data.workspaces.length && <Section title="工作空间"><Empty>还没有工作空间。提交申请开始使用。</Empty></Section>}
    {ordered.map(item => {
      const active = item.state === 'active'
      return <Section key={item.id} title={item.title} action={<Status tone={workspaceStatus[item.state][0]}>{workspaceStatus[item.state][1]}</Status>}>
        {active ? <div className="workspace-body"><RuntimeControls item={item} data={data} {...actions} /><div className="access-bar"><div><strong>发现组连接</strong><p>领取中继地址、访问令牌和发现组密钥。</p></div><button className="button primary" onClick={() => modal({ title: '领取发现组', description: '发现组密钥和访问令牌用于从 Operit 客户端连接此工作空间。', submit: '显示连接信息', action: () => reveal(item, false, actions) })}>领取发现组<ArrowRight size={15} /></button><button className="button secondary" onClick={() => modal({ title: '更换发现组', description: '旧发现组立即失效，各实例按数据策略重建。临时实例的数据和节点身份会销毁，需要重新配对。请更新客户端中的发现组密钥。', submit: '更换发现组', danger: true, action: () => reveal(item, true, actions) })}>更换发现组</button></div>
        <h3>分配设备</h3><div className="devices">{data.allocations.filter(node => node.workspace === item.id).map(node => {
          const executing = item.execution === 'starting' || item.execution === 'running'
          const [tone, label] = node.seen < data.expired ? ['gray', '连接器离线'] : !executing ? ['gray', '未运行'] : node.status === 'ready' && node.observed < data.expired ? ['amber', '观测过期'] : kernelStatus[node.status]
          const prompts = data.prompts.filter(prompt => prompt.workspace === item.id && prompt.manager === node.manager)
          return <div className="device" key={node.manager}><div className="device-head"><strong>{node.name}</strong><Status tone={tone}>{label}</Status></div><small>{node.storage === 'persistent' ? '持久实例卷' : '临时实例 · 停止后销毁数据'}</small>{node.message && <p>{node.message}</p>}{prompts.map(prompt => <div className="prompt" key={prompt.code}><span>{prompt.name} 的配对确认码</span><code>{prompt.code}</code></div>)}</div>
        })}</div></div> : <Empty>{item.state === 'pending' ? '等待管理员审批并分配计算节点。' : '此工作空间的访问已撤销。'}</Empty>}
      </Section>
    })}
  </>
}

// Render the password change form for either console role.
export function AccountSecurity({ data, post, modal }: Actions & { data: LiveData }) {
  // Confirm the current password and sign out all sessions after changing it.
  function change() {
    modal({ title: '修改密码', description: '保存后，已登录的设备需要使用新密码重新登录。', submit: '保存新密码', fields: <><Field label="当前密码"><input type="password" name="password" autoComplete="current-password" required /></Field><Field label="新密码" help="12–128 个字符。"><input type="password" name="replacement" autoComplete="new-password" minLength={12} maxLength={128} required /></Field></>, action: async fields => {
      await post('/account/password', { password: fields.get('password'), replacement: fields.get('replacement') }); location.assign('/')
    } })
  }
  return <><PageTitle title="账号安全" description="管理你的登录密码。" /><Section title="登录账号"><div className="access-bar security-row"><div><strong>{data.account.name}</strong><p>{data.account.admin ? '管理员' : '成员'}</p></div><button className="button secondary" onClick={change}>修改密码</button></div></Section></>
}
