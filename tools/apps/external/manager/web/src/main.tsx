import { createRoot } from 'react-dom/client'
import { useCallback, useEffect, useRef, useState } from 'react'
import { CheckCircle2, CircleAlert, X } from 'lucide-react'
import '@fontsource-variable/inter'
import type { PanelData } from '../../src/shared/contracts'
import { api, type Post } from './api'
import { Modal, type ModalSpec } from './components/ui'
import { Shell, adminNav, securityNav, userNav } from './components/Shell'
import { Accounts, Nodes, Overview, WorkspaceAdmin } from './pages/Admin'
import { AccountSecurity, UserWorkspaces } from './pages/User'
import { Auth } from './pages/Auth'
import { Operations } from './pages/Operations'
import './styles.css'

const admin = location.pathname === '/admin'
const nav = admin ? adminNav : userNav
const panelApi = `/api/panel${admin ? '?view=admin' : ''}`

// Resolve a shareable console subsection from the current URL.
function currentSection() {
  const section = location.hash.slice(1)
  const detail = /^(?:nodes|operations)\/[a-f0-9]{24}$/.test(section)
  return [...nav, securityNav].some(item => item.id === section) || (admin && (section === 'workspaces/pending' || detail)) ? section : nav[0].id
}

// Load session data, route between console pages, and coordinate authenticated mutations.
function App() {
  const [data, setData] = useState<PanelData>()
  const [section, setSection] = useState(currentSection)
  const [notice, notify] = useState('')
  const [failure, setFailure] = useState('')
  const [refreshing, setRefreshing] = useState(false)
  const [updatedAt, setUpdatedAt] = useState(0)
  const [dialog, setDialog] = useState<{ id: number; spec: ModalSpec }>()
  const serial = useRef(0)
  const refreshId = useRef(0)

  // Refresh with last-request ordering so previous heartbeats cannot overwrite a new mutation.
  const refresh = useCallback(async (manual = false) => {
    const id = ++refreshId.current
    if (manual) setRefreshing(true)
    try {
      const updated = await api<PanelData>(panelApi)
      if (id !== refreshId.current) return
      if (!updated.account && location.pathname !== '/') { location.assign('/'); return }
      setData(updated); setUpdatedAt(Date.now()); setFailure('')
    } catch (problem) {
      if (id === refreshId.current) setFailure((problem as Error).message)
    } finally { if (id === refreshId.current) setRefreshing(false) }
  }, [])

  useEffect(() => {
    void refresh()
    const controller = new AbortController()
    window.addEventListener('hashchange', () => { setSection(currentSection()); window.scrollTo(0, 0) }, { signal: controller.signal })
    const poll = location.pathname === '/' ? undefined : window.setInterval(() => { if (!document.hidden) void refresh() }, 12000)
    return () => { controller.abort(); window.clearInterval(poll) }
  }, [refresh])

  // Change the visible section while preserving browser back and forward navigation.
  function go(next: string) { location.hash = next; setSection(next); window.scrollTo(0, 0) }

  // Send the current session's CSRF token and refresh the operational view after a mutation.
  const post: Post = async <T,>(path: string, values: Record<string, unknown>) => {
    const result = await api<T>(path, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': data!.csrf }, body: JSON.stringify(values) })
    if (!path.startsWith('/account/')) void refresh()
    return result
  }

  // Open a new dialog instance with fresh form state.
  function modal(spec: ModalSpec) { setDialog({ id: ++serial.current, spec }) }

  if (!data) return <div className="initial" role={failure ? 'alert' : 'status'}><span>{failure || '正在加载控制台…'}</span>{failure && <button className="button primary" onClick={() => void refresh(true)}>重试</button>}</div>
  if (!data.account) return <Auth post={post} />
  const props = { data, post, modal, notify, go }
  const [page, detail] = section.split('/')
  const content = page === 'security' ? <AccountSecurity {...props} /> : admin ? {
    overview: <Overview {...props} />, workspaces: <WorkspaceAdmin {...props} />, nodes: <Nodes {...props} nodeId={detail} />,
    operations: <Operations {...props} workspaceId={detail} />, accounts: <Accounts {...props} />,
  }[page] : <UserWorkspaces {...props} />
  return <><Shell account={data.account} admin={admin} section={section} go={go} pending={data.workspaces.filter(item => item.state === 'pending').length} refreshing={refreshing} updatedAt={updatedAt} refresh={() => void refresh(true)} logout={() => modal({ title: '退出登录', submit: '退出', action: async () => { await post('/account/logout', {}); location.assign('/') } })}>
    {failure && <div className="error" role="alert"><CircleAlert size={16} />{failure}</div>}{content}
  </Shell>{dialog && <Modal key={dialog.id} spec={dialog.spec} close={() => setDialog(current => current?.id === dialog.id ? undefined : current)} />}
  {notice && <div className="toast" role="status"><CheckCircle2 size={18} />{notice}<button className="button secondary icon-only" aria-label="关闭通知" onClick={() => notify('')}><X size={15} /></button></div>}</>
}

createRoot(document.getElementById('root')!).render(<App />)
