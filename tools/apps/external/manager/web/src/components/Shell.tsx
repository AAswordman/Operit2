import { ArrowLeftRight, ChevronRight, LogOut, Menu, RefreshCw, X } from 'lucide-react'
import { useEffect, useRef, type ReactNode } from 'react'
import type { Account } from '../../../src/shared/contracts'
import { Brand } from './ui'

export const adminNav = [
  { id: 'overview', label: '总览' }, { id: 'workspaces', label: '工作空间' },
  { id: 'nodes', label: '部署目标' }, { id: 'operations', label: '实例运维' },
  { id: 'accounts', label: '用户管理' },
]
export const userNav = [{ id: 'workspaces', label: '我的工作空间' }]
export const securityNav = { id: 'security', label: '账号安全' }

// Render section links as desktop tabs and as a list in the mobile dialog.
function Navigation({ admin, section, pending, go }: {
  admin: boolean; section: string; pending: number; go: (id: string) => void;
}) {
  const entries = admin ? adminNav : userNav
  return <nav className="navigation" aria-label="主导航">
    {[...entries, securityNav].map(({ id, label }) => <a key={id} href={`#${id}`} className="nav-item"
      aria-current={section === id ? 'page' : undefined} onClick={event => { event.preventDefault(); go(id) }}>
      <span>{label}</span>{id === 'workspaces' && admin && pending > 0 && <small aria-label={`${pending} 条待审批`}>{pending}</small>}
    </a>)}
  </nav>
}

// Lay out global actions, keyboard-accessible navigation, and the selected page.
export function Shell({ account, admin, section, go, pending, refresh, refreshing, updatedAt, logout, children }: {
  account: Account; admin: boolean; section: string; go: (section: string) => void; pending: number;
  refresh: () => void; refreshing: boolean; updatedAt: number; logout: () => void; children: ReactNode
}) {
  const drawer = useRef<HTMLDialogElement>(null)
  const main = useRef<HTMLElement>(null)
  const activeSection = section.split('/')[0]
  const title = [...(admin ? adminNav : userNav), securityNav].find(item => item.id === activeSection)?.label
  const consoleName = admin ? '管理控制台' : '用户控制台'

  useEffect(() => {
    const desktop = matchMedia('(min-width: 761px)')
    // Close the modal when the desktop tabs become available.
    function onResize() { if (desktop.matches) drawer.current?.close() }
    desktop.addEventListener('change', onResize)
    return () => desktop.removeEventListener('change', onResize)
  }, [])

  // Move focus to the new page once the navigation dialog is closed.
  function navigate(id: string) {
    drawer.current?.close()
    go(id)
    main.current?.focus({ preventScroll: true })
  }
  const nav = { admin, section: activeSection, pending, go: navigate }
  return <div className="shell">
    <a className="skip-link" href="#main-content" onClick={event => { event.preventDefault(); main.current?.focus() }}>跳至内容</a>
    <header className="global-bar">
      <button className="mobile-menu global-button" type="button" aria-label="展开导航" aria-haspopup="dialog" aria-controls="console-navigation" onClick={() => drawer.current?.showModal()}><Menu size={19} /></button>
      <a href={admin ? '/admin' : '/user'} className="home-link" aria-label="Operit 控制台首页"><Brand caption={consoleName} /></a>
      <div className="global-account">
        {account.admin && <a className="switch-console" href={admin ? '/user' : '/admin'} aria-label={admin ? '切换到用户面板' : '返回管理控制台'}>
          <ArrowLeftRight size={15} /><span>{admin ? '用户面板' : '管理控制台'}</span>
        </a>}
        <div><strong>{account.name}</strong><small>{account.admin ? '管理员' : '成员'}</small></div>
        <button type="button" className="global-button" title="退出登录" aria-label="退出登录" onClick={logout}><LogOut size={17} /></button>
      </div>
    </header>
    <dialog ref={drawer} id="console-navigation" className="navigation-drawer" aria-label="控制台导航">
      <div className="drawer-header"><strong>{consoleName}</strong><button type="button" aria-label="关闭导航" className="button quiet icon-only" onClick={() => drawer.current?.close()}><X size={19} /></button></div>
      <Navigation {...nav} />
    </dialog>
    <div className="main-area">
      <div className="context-bar"><div className="desktop-navigation"><Navigation {...nav} /></div>
        <div className="breadcrumb"><span>{consoleName}</span><ChevronRight size={13} /><strong>{title}</strong></div>
        <div className="refresh-group"><span className="last-updated">更新于 {new Date(updatedAt).toLocaleTimeString('zh-CN', { hour12: false })}</span>
          <button type="button" className="button secondary refresh" onClick={refresh} disabled={refreshing}><RefreshCw size={15} className={refreshing ? 'spin' : ''} /><span>{refreshing ? '刷新中' : '刷新'}</span></button>
        </div>
      </div>
      <main id="main-content" ref={main} tabIndex={-1}><div key={section} className="page-content">{children}</div></main>
    </div>
  </div>
}
