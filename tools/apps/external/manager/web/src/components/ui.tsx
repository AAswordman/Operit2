import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { ArrowUpRight, Check, ChevronLeft, ChevronRight, CircleAlert, Copy, X } from 'lucide-react'
import type { Secret } from '../api'
import logo from '../../favicon.png?no-inline'

export type ModalSpec = {
  title: string; description?: string; submit?: string; danger?: boolean;
  fields?: ReactNode; secrets?: Secret[]; action?: (fields: FormData) => Promise<void | false>
}

// Render the shared Operit product identity and the current console name.
export function Brand({ caption }: { caption: string }) {
  return <div className="brand"><img src={logo} alt="" width="24" height="24" /><div><strong>Operit</strong><span>{caption}</span></div></div>
}

// Render a status label with both a text label and a visible indicator.
export function Status({ tone, children }: { tone: string; children: ReactNode }) {
  return <span className={`status ${tone}`}><span />{children}</span>
}

export const workspaceStatus = {
  pending: ['amber', '待审批'], active: ['green', '已批准'], revoked: ['gray', '已撤销'],
} as const
export const kernelStatus = {
  waiting: ['gray', '等待调度'], starting: ['amber', '启动中'], ready: ['green', '运行中'], error: ['red', '启动异常'],
} as const

// Render the section heading and its primary action.
export function PageTitle({ title, description, action }: { title: string; description: string; action?: ReactNode }) {
  return <div className="page-title"><div><h1>{title}</h1><p>{description}</p></div>{action}</div>
}

// Render a tagged content section with a consistent heading and action layout.
export function Section({ title, description, action, children }: { title: string; description?: string; action?: ReactNode; children: ReactNode }) {
  return <section className="surface"><div className="surface-header"><div><h2>{title}</h2>{description && <p>{description}</p>}</div>{action}</div>{children}</section>
}

// Render an actionable empty table or content state.
export function Empty({ children }: { children: ReactNode }) { return <div className="empty">{children}</div> }

// Render the full set of tabular records with a local horizontal scroll on narrow screens.
export function Table({ headers, children, empty, pageSize = 15 }: { headers: string[]; children: ReactNode[]; empty: string; pageSize?: number }) {
  const [page, setPage] = useState(0)
  const last = Math.max(0, Math.ceil(children.length / pageSize) - 1)
  const current = Math.min(page, last)
  const start = current * pageSize
  const end = Math.min(start + pageSize, children.length)
  if (!children.length) return <Empty>{empty}</Empty>
  return <><div className="table-scroll"><table><thead><tr>{headers.map(heading => <th key={heading} scope="col">{heading}</th>)}</tr></thead><tbody>{children.slice(start, end)}</tbody></table></div>
    {last > 0 && <div className="pagination"><span role="status">第 {start + 1}–{end} 条，共 {children.length} 条</span><div>
      <button type="button" className="button secondary icon-only" aria-label="上一页" disabled={current === 0} onClick={() => setPage(current - 1)}><ChevronLeft size={17} /></button>
      <span>{current + 1} / {last + 1}</span>
      <button type="button" className="button secondary icon-only" aria-label="下一页" disabled={current === last} onClick={() => setPage(current + 1)}><ChevronRight size={17} /></button>
    </div></div>}
  </>
}

// Render a labeled form input or select with optional help text.
export function Field({ label, help, children }: { label: string; help?: string; children: ReactNode }) {
  return <div className="field"><label className="field-control"><span>{label}</span>{children}</label>{help && <small>{help}</small>}</div>
}

// Render a compact navigation action between overview sections.
export function ViewAll({ onClick, children = '查看全部' }: { onClick: () => void; children?: ReactNode }) {
  return <button type="button" className="text-button" onClick={onClick}>{children}<ArrowUpRight size={14} /></button>
}

// Display credentials only inside a dialog and provide a deliberate clipboard action.
function CopyField({ label, value }: Secret) {
  const [message, setMessage] = useState('')
  // Copy the revealed value from this local browser interaction.
  async function copy() {
    try { await navigator.clipboard.writeText(value); setMessage('已复制') } catch { setMessage('请选中文本复制') }
  }
  return <div className="field"><span>{label}</span><div className="copy-field"><input aria-label={label} readOnly value={value} onFocus={event => event.target.select()} /><button type="button" className="button quiet icon-only" aria-label={`复制${label}`} onClick={copy}>{message === '已复制' ? <Check size={16} /> : <Copy size={16} />}</button></div>{message && <small role="status">{message}</small>}</div>
}

// Use the native modal dialog for focus containment, dismissal and keyboard navigation.
export function Modal({ spec, close }: { spec: ModalSpec; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  useEffect(() => { dialog.current?.showModal() }, [])

  // Close the native dialog before removing it so focus returns to the invoking control.
  function dismiss() {
    dialog.current?.close()
    close()
  }

  // Submit the dialog once and keep it open when the API reports an error.
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!spec.action || busy) return
    const fields = new FormData(event.currentTarget)
    setBusy(true)
    setError('')
    try { if (await spec.action(fields) !== false) dismiss() } catch (problem) { setError((problem as Error).message) } finally { setBusy(false) }
  }
  return <dialog ref={dialog} aria-labelledby="modal-title" aria-describedby={spec.description ? 'modal-description' : undefined} onCancel={event => { event.preventDefault(); if (!busy) dismiss() }}>
    <div className="modal-header"><div><h2 id="modal-title">{spec.title}</h2>{spec.description && <p id="modal-description">{spec.description}</p>}</div><button type="button" aria-label="关闭" className="button quiet icon-only" disabled={busy} onClick={dismiss}><X size={18} /></button></div>
    <form onSubmit={submit}><div className="modal-content">{spec.fields}{spec.secrets?.map(secret => <CopyField key={secret.label} {...secret} />)}{error && <div className="error" role="alert"><CircleAlert size={16} />{error}</div>}</div>
      <footer className="modal-footer"><button type="button" className="button secondary" disabled={busy} onClick={dismiss}>{spec.action ? '取消' : '完成'}</button>{spec.action && <button className={`button ${spec.danger ? 'danger' : 'primary'}`} disabled={busy}>{busy ? '处理中…' : spec.submit}</button>}</footer>
    </form>
  </dialog>
}
