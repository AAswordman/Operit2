import { Activity, ArrowLeftRight, ChevronRight, Layers, LayoutDashboard, LogOut, Menu, RefreshCw, Search, Server, ShieldCheck, Users, X } from 'lucide-react'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import type { LiveData } from '../api'
import { Brand } from './ui'

export const admin = location.pathname === '/admin'
export const nav = [
  ...admin ? [{ id: 'overview', label: '部署总览', icon: LayoutDashboard }] : [],
  { id: 'workspaces', label: admin ? '工作空间' : '我的工作空间', icon: Layers },
  ...admin ? [{ id: 'nodes', label: '部署目标', icon: Server }, { id: 'operations', label: '实例运维', icon: Activity },
    { id: 'accounts', label: '用户管理', icon: Users }] : [],
  { id: 'security', label: '账号安全', icon: ShieldCheck },
]

// Lay out global actions, keyboard-accessible navigation, and the selected page.
export function Shell({ data, section, refresh, refreshing, updatedAt, logout, children }: {
  data: LiveData; section: string;
  refresh: () => void; refreshing: boolean; updatedAt: number; logout: () => void; children: ReactNode
}) {
  const drawer = useRef<HTMLDialogElement>(null)
  const main = useRef<HTMLElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState('')
  const { account, managers, workspaces } = data
  const pending = workspaces.filter(item => item.state === 'pending').length
  const keyword = query.trim().toLowerCase()
  const links = keyword ? [...nav, ...managers.map(node => ({ id: `nodes/${node.id}`, label: node.name, icon: Server })),
    ...workspaces.filter(item => admin && item.state === 'active').map(item => ({ id: `operations/${item.id}`, label: item.title, icon: Layers }))]
    .filter(link => link.label.toLowerCase().includes(keyword)).slice(0, 12) : nav
  const activeSection = section.split('/')[0]
  const title = nav.find(item => item.id === activeSection)?.label
  const consoleName = admin ? '管理控制台' : '用户控制台'

  useEffect(() => {
    const desktop = matchMedia('(min-width: 961px)')
    // Release modal focus when the sidebar becomes available.
    function onResize() { if (desktop.matches) drawer.current?.close() }
    // Focus quick search without stealing input from modal forms.
    function shortcut(event: KeyboardEvent) {
      if (desktop.matches && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k' && !document.querySelector('dialog[open]')) {
        event.preventDefault(); search.current?.select()
      }
    }
    desktop.addEventListener('change', onResize); window.addEventListener('keydown', shortcut)
    return () => { desktop.removeEventListener('change', onResize); window.removeEventListener('keydown', shortcut) }
  }, [])

  // Move focus to the new page once the navigation dialog is closed.
  function navigate() {
    setQuery('')
    drawer.current?.close()
    main.current?.focus({ preventScroll: true })
  }
  const navigation = <nav className="navigation" aria-label="主导航">
    {links.map(({ id, label, icon: Icon }) => <a key={id} href={`#${id}`} className="nav-item" aria-current={activeSection === id ? 'page' : undefined} onClick={navigate}>
      <Icon size={16} /><span>{label}</span>{id === 'workspaces' && admin && pending > 0 && <small aria-label={`${pending} 条待审批`}>{pending}</small>}
    </a>)}{!links.length && <p className="surface-note">没有匹配的结果</p>}
  </nav>
  return <div className="shell">
    <a className="skip-link" href="#main-content" onClick={event => { event.preventDefault(); main.current?.focus() }}>跳至内容</a>
    <aside><a href={admin ? '/admin' : '/user'} aria-label="Operit 控制台首页"><Brand caption="企业版" /></a>
      {admin && <label className="quick-search"><Search size={14} /><input type="search" ref={search} aria-label="搜索页面、部署目标或已批准的工作空间" placeholder="快速搜索" value={query} onChange={event => setQuery(event.target.value)} onKeyDown={event => { if (event.key === 'Enter' && links.length) { location.hash = links[0].id; navigate() } }} />{!query && <kbd>Ctrl K</kbd>}</label>}
      {navigation}</aside>
    <dialog ref={drawer} id="console-navigation" className="navigation-drawer" aria-label="控制台导航">
      <div className="drawer-header"><Brand caption={consoleName} /><button type="button" aria-label="关闭导航" className="button quiet icon-only" onClick={() => drawer.current?.close()}><X size={19} /></button></div>
      {navigation}
    </dialog>
    <div className="main-area"><header className="global-bar">
      <button className="mobile-menu global-button" type="button" aria-label="展开导航" aria-haspopup="dialog" aria-controls="console-navigation" onClick={() => { setQuery(''); drawer.current?.showModal() }}><Menu size={19} /></button>
      <div className="breadcrumb"><span>{consoleName}</span><ChevronRight size={14} /><strong>{title}</strong></div>
      <div className="global-account">
        <span className="last-updated">更新于 {new Date(updatedAt).toLocaleTimeString('zh-CN', { hour12: false })}</span>
        <button type="button" className="global-button" onClick={refresh} disabled={refreshing} title="刷新" aria-label="刷新"><RefreshCw size={16} className={refreshing ? 'spin' : ''} /></button>
        {account.admin && <a className="switch-console" href={admin ? '/user' : '/admin'} aria-label={admin ? '切换到用户面板' : '返回管理控制台'}>
          <ArrowLeftRight size={15} /><span>{admin ? '用户面板' : '管理控制台'}</span>
        </a>}
        <strong>{account.name}</strong>
        <button type="button" className="global-button" title="退出登录" aria-label="退出登录" onClick={logout}><LogOut size={17} /></button>
      </div>
    </header>
      <main id="main-content" ref={main} tabIndex={-1}><div key={section} className="page-content">{children}</div></main>
    </div>
  </div>
}
