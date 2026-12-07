import express, { type ErrorRequestHandler } from 'express'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'
import { origin } from '../shared/contracts.ts'
import { browserAuth } from './accounts.ts'
import { HttpError, type PanelResponse } from './http.ts'
import { openStore } from './store.ts'
import { migrateRuns } from './scheduler.ts'
import { nodeApi, workspaces } from './workspaces.ts'

const dist = fileURLToPath(new URL('../../web/dist/', import.meta.url))

// Serve the compiled console alongside its same-origin browser and node APIs.
export function createPanel(config: { state: string; relay: string; key: string; secure: boolean }) {
  const relay = origin(config.relay, 'wss:').origin
  if (config.key.length < 32) throw new Error('OPERIT_PANEL_SESSION must contain at least 32 characters')
  const store = openStore(config.state)
  migrateRuns(store)
  store.restoreGrants()
  const app = express()
  app.disable('x-powered-by')
  app.use((_req, res, next) => {
    res.set({
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
      'Referrer-Policy': 'no-referrer',
      'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; connect-src 'self'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
    })
    next()
  })
  app.use('/panel-assets', express.static(join(dist, 'panel-assets'), { maxAge: '1y', immutable: true, fallthrough: false }))
  nodeApi(app, store, relay)
  app.use(express.json({ limit: '64kb' }))
  browserAuth(app, store, config.key, config.secure)
  workspaces(app, store, relay)
  app.get('/', (_req, res: PanelResponse) => {
    const account = res.locals.account
    if (account) return res.redirect(account.admin ? '/admin' : '/user')
    res.sendFile(join(dist, 'index.html'))
  })
  app.get(['/admin', '/user'], (req, res: PanelResponse) => {
    const account = res.locals.account
    if (!account) return res.redirect('/')
    if (req.path === '/admin' && !account.admin) return res.redirect('/user')
    res.sendFile(join(dist, 'index.html'))
  })
  app.use((_req, _res, next) => next(new HttpError(404, '找不到该页面或接口')))

  // Send localized errors without exposing implementation details or secrets.
  const sendError: ErrorRequestHandler = (error, _req, res, _next) => {
    if (error instanceof HttpError) return res.status(error.status).json({ error: error.message })
    if (error.status >= 400 && error.status < 500) return res.status(error.status).json({ error: '无法处理该请求' })
    console.error(error)
    res.status(500).json({ error: '服务暂时无法完成该操作' })
  }
  app.use(sendError)
  return { app, store }
}
