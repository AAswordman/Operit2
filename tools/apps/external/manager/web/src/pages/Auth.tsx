import { Eye, EyeOff } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import type { Post } from '../api'
import { Brand, Field } from '../components/ui'

// Render the shared sign-in and registration entry point.
export function Auth({ post }: { post: Post }) {
  const [registration, setRegistration] = useState(false)
  const [showPassword, setShowPassword] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')

  // Submit the form and navigate after the server establishes a session.
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const fields = Object.fromEntries(new FormData(event.currentTarget))
    setPending(true)
    setError('')
    try {
      const { redirect } = await post<{ redirect: string }>(`/account/${registration ? 'register' : 'login'}`, fields)
      location.assign(redirect)
    } catch (problem) { setError((problem as Error).message); setPending(false) }
  }
  return <div className="auth">
    <header className="auth-header"><Brand caption="部署控制台" /></header>
    <main className="auth-main"><div className="auth-card" key={String(registration)}>
      <h1>{registration ? '创建账号' : '登录控制台'}</h1>
      <p>{registration ? '注册后可提交工作空间申请。' : '输入你的 Operit 部署账号。'}</p>
      <form onSubmit={submit} aria-busy={pending}>
        <Field label="账号"><input name="name" autoComplete="username" required minLength={3} maxLength={48} /></Field>
        <div className="password-field">
          <Field label="密码" help={registration ? '12–128 个字符。' : undefined}><input type={showPassword ? 'text' : 'password'} name="password" autoComplete={registration ? 'new-password' : 'current-password'} minLength={12} maxLength={128} required /></Field>
          <button className="button quiet icon-only password-toggle" type="button" aria-label={showPassword ? '隐藏密码' : '显示密码'} onClick={() => setShowPassword(!showPassword)}>{showPassword ? <EyeOff size={18} /> : <Eye size={18} />}</button>
        </div>
        {error && <div className="error" role="alert">{error}</div>}
        <button className="button primary" disabled={pending}>{pending ? '处理中…' : registration ? '注册' : '登录'}</button>
      </form>
      <div className="auth-switch">{registration ? '已经有账号？' : '还没有账号？'}<button type="button" className="text-button" disabled={pending} onClick={() => { setRegistration(!registration); setError(''); setShowPassword(false) }}>{registration ? '返回登录' : '注册账号'}</button></div>
    </div></main>
  </div>
}
