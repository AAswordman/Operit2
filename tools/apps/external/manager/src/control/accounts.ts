import { createHmac } from 'node:crypto'
import type { Router, RequestHandler } from 'express'
import { z } from 'zod'
import { body, authorize, now, requireValue, type Session, type PanelResponse, type Context } from './http.ts'
import { accountName, equal, passwordHash, random, validPassword, verifyPassword } from './security.ts'
import type { Store } from './store.ts'

const cookieName = 'operit_session'
const duration = 3600
const password = z.string().refine(validPassword)
type StoredAccount = { name: string; password: string; admin: number }

// Install server-side browser sessions, CSRF checks and account actions.
export function browserAuth(router: Router, store: Store, key: string, secure: boolean) {
  const { get, run, transaction } = store
  const options = { httpOnly: true, secure, sameSite: 'lax' as const, path: '/' }

  // Look up a random cookie through an HMAC so its raw value stays out of the database.
  function sessionId(raw: string) { return createHmac('sha256', key).update(raw).digest('hex') }

  // Rotate the browser session and issue a fresh CSRF token.
  function establish(res: PanelResponse, account: string | null) {
    const raw = random(32)
    const session = { id: sessionId(raw), csrf: random(24), expires: now() + duration, account }
    transaction(() => {
      if (res.locals.session) run('DELETE FROM panel_sessions WHERE id=?', res.locals.session.id)
      run('DELETE FROM panel_sessions WHERE expires<=?', now())
      run('INSERT INTO panel_sessions VALUES (?,?,?,?)', session.id, session.csrf, session.account, session.expires)
    })
    res.cookie(cookieName, raw, { ...options, maxAge: duration * 1000 })
    res.locals.session = session
  }

  // Read the authenticated account without leaking password hashes into the response context.
  const session: RequestHandler<never, unknown, unknown, unknown, Context> = (req, res, next) => {
    const raw = /(?:^|;\s*)operit_session=([0-9a-f]{64})(?:;|$)/.exec(req.headers.cookie ?? '')?.[1]
    if (raw) res.locals.session = get<Session>('SELECT * FROM panel_sessions WHERE id=? AND expires>?', sessionId(raw), now())
    if (res.locals.session?.account) {
      const account = activeAccount(res.locals.session.account)
      if (account) res.locals.account = { name: account.name, admin: Boolean(account.admin) }
    }
    if (req.path === '/api/panel' && !res.locals.session) establish(res, null)
    if (req.method === 'POST') {
      const token = req.get('x-csrf-token')
      requireValue(token && res.locals.session && equal(token, res.locals.session.csrf), 403, '会话校验失败，请刷新页面后重试')
    }
    next()
  }
  router.use(session as RequestHandler)

  // Load an account that is currently allowed to sign in.
  function activeAccount(name: string) {
    return get<StoredAccount>('SELECT * FROM accounts WHERE name=? AND name NOT IN (SELECT name FROM disabled_accounts)', name)
  }

  router.post('/account/logout', (_req, res: PanelResponse) => {
    run('DELETE FROM panel_sessions WHERE id=?', res.locals.session!.id)
    res.clearCookie(cookieName, options).json({ redirect: '/' })
  })

  router.post('/account/password', async (req, res: PanelResponse) => {
    const { name } = authorize(res)
    const data = body(req, z.object({ password, replacement: password }), '密码须为 12–128 个字符')
    const current = activeAccount(name)!
    requireValue(await verifyPassword(data.password, current.password), 401, '当前密码不正确')
    const hashed = await passwordHash(data.replacement)
    transaction(() => {
      requireValue(activeAccount(name)?.password === current.password, 409, '账号状态已变化，请重新登录')
      run('UPDATE accounts SET password=? WHERE name=?', hashed, name)
      run('DELETE FROM panel_sessions WHERE account=?', name)
    })
    res.clearCookie(cookieName, options).json({ redirect: '/' })
  })

  router.post('/account/:action', async (req, res: PanelResponse) => {
    const action = req.params.action
    requireValue(action === 'register' || action === 'login', 404, '找不到该操作')
    const data = body(req, z.object({ name: z.string().regex(accountName), password }), '账号须为 3–48 个英文字母、数字、点、下划线或连字符。密码须为 12–128 个字符。')
    if (action === 'register') {
      const hashed = await passwordHash(data.password)
      const result = run('INSERT INTO accounts VALUES (?,?,0) ON CONFLICT(name) DO NOTHING', data.name, hashed)
      requireValue(result.changes, 409, '此账号已注册')
    } else {
      const current = activeAccount(data.name)
      const expected = current?.password ?? 'scrypt:32768:8:1$invalid-account$'
      const valid = await verifyPassword(data.password, expected)
      requireValue(valid && activeAccount(data.name)?.password === expected, 401, '账号或密码错误')
    }
    establish(res, data.name)
    res.json({ redirect: '/' })
  })
}
