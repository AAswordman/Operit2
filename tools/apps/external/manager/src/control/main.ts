import { readFileSync } from 'node:fs'
import { createPanel } from './panel.ts'
import { openStore } from './store.ts'
import { accountName, passwordHash, validPassword } from './security.ts'

// Read a required deployment setting from the service environment.
function setting(name: string) {
  const value = process.env[name]
  if (!value) throw new Error(`Set ${name}`)
  return value
}

process.umask(0o077)
const state = setting('OPERIT_PANEL_STATE')
if (process.argv[2] === 'add-admin') {
  const name = process.argv[3] ?? ''
  const password = readFileSync(0, 'utf8').replace(/\r?\n$/, '')
  if (!accountName.test(name) || !validPassword(password)) throw new Error('Supply a valid account name and a password of 12–128 characters on stdin')
  const store = openStore(state)
  store.run('INSERT INTO accounts VALUES (?,?,1)', name, await passwordHash(password))
  store.db.close()
} else {
  const { app, store } = createPanel({ state, relay: setting('OPERIT_RELAY_URL'), key: setting('OPERIT_PANEL_SESSION'), secure: true })
  readFileSync(new URL('../../web/dist/index.html', import.meta.url))
  const host = '127.0.0.1'
  const port = Number(process.env.OPERIT_PANEL_PORT ?? 8080)
  const server = app.listen(port, host, () => console.info(`Operit console listening on ${host}:${port}`))
  // Close the control plane and its database when systemd stops the service.
  function shutdown() { server.close(() => store.db.close()) }
  process.once('SIGTERM', shutdown)
  process.once('SIGINT', shutdown)
}
