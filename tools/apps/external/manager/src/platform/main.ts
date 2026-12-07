import { setTimeout as delay } from 'node:timers/promises'
import { nodeCredential, origin, type DesiredState } from '../shared/contracts.ts'
import { CommandBackend, type Backend } from './backend.ts'
import { loadConfig } from './config.ts'
import { desiredSchema } from '../shared/validation.ts'
import { KubernetesBackend } from './kubernetes.ts'
import manifest from '../../package.json' with { type: 'json' }

// Read a required setting from the connector's private service environment.
function setting(name: string) {
  const value = process.env[name]
  if (!value) throw new Error(`Set ${name}`)
  return value
}

process.umask(0o077)
const endpoint = new URL('/api/manager', origin(setting('OPERIT_PANEL_URL'), 'https:'))
const credential = setting('OPERIT_MANAGER_CREDENTIAL')
const match = nodeCredential.exec(credential)
if (!match) throw new Error('Invalid manager credential')
const manager = match[1]
const relay = origin(setting('OPERIT_RELAY_URL'), 'wss:').origin
const config = loadConfig(setting('OPERIT_PLATFORM_CONFIG'))
const backend: Backend = config.kind === 'kubernetes' ? new KubernetesBackend(config, manager, manifest.version) : new CommandBackend(config, manager, manifest.version)
let desired: DesiredState | undefined
let stopped = false

// Keep platform reconciliation independent of heartbeat latency and the number of instances.
async function reconcile() {
  while (!stopped) {
    try { await backend.refresh(desired) }
    catch (error) { console.error('Platform refresh failed:', (error as Error).message) }
    await delay(10000)
  }
}

// Stop requesting changes while allowing an in-flight platform operation to finish.
function shutdown() { stopped = true }
process.once('SIGINT', shutdown)
process.once('SIGTERM', shutdown)
await backend.refresh(undefined)
const reconciliation = reconcile()
console.info(`Operit platform connector ${manifest.version}: ${config.kind} ${config.scope}`)
while (!stopped) {
  try {
    const response = await fetch(endpoint, { method: 'POST', headers: { Authorization: `Bearer ${credential}`, 'Content-Type': 'application/json' },
      body: JSON.stringify(backend.report), redirect: 'error', signal: AbortSignal.timeout(10000) })
    if (!response.ok) {
      const result = await response.json() as { error: string }
      throw new Error(`Panel returned HTTP ${response.status}: ${result.error}`)
    }
    const next = desiredSchema.parse(await response.json())
    if (next.workspaces.some(item => origin(item.grant.server, 'wss:').origin !== relay)) throw new Error('Assignment relay differs from the approved relay')
    desired = next
  } catch (error) { desired = undefined; console.error('Panel exchange failed:', (error as Error).message) }
  await delay(10000)
}
await reconciliation
