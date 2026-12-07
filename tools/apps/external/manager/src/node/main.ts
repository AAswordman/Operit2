import { mkdir, realpath } from 'node:fs/promises'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { nodeCredential, origin, type NodeReport } from '../shared/contracts.ts'
import { command, reconcile } from './containers.ts'
import { startEgress } from './egress.ts'
import { exportNames } from './exports.ts'
import { observeContainers } from './inventory.ts'
import { reportHostMetrics } from './hostMetrics.ts'

// Read one required environment value from the node's private configuration.
function setting(name: string) {
  const value = process.env[name]
  if (!value) throw new Error(`Set ${name}`)
  return value
}

process.umask(0o077)
const endpoint = new URL('/api/manager', origin(setting('OPERIT_PANEL_URL'), 'https:'))
const relay = origin(setting('OPERIT_RELAY_URL'), 'wss:')
const credential = setting('OPERIT_MANAGER_CREDENTIAL')
if (!nodeCredential.test(credential)) throw new Error('Invalid node credential')
const [podmanMode, graphRoot] = (await command('podman', ['info', '--format', '{{.Host.Security.Rootless}}/{{.Host.CgroupsVersion}}|{{.Store.GraphRoot}}'])).split('|')
if (podmanMode !== 'true/v2' || !graphRoot) {
  throw new Error('Operit requires rootless Podman with cgroup v2')
}
const runtime = setting('XDG_RUNTIME_DIR')
const socketDirectory = join(runtime, 'operit-egress')
const snapshots = join(runtime, 'operit-host-snapshots')
const exportRoot = process.env.OPERIT_HOST_EXPORTS ? await realpath(process.env.OPERIT_HOST_EXPORTS) : undefined
await Promise.all([mkdir(socketDirectory, { recursive: true }), mkdir(snapshots, { recursive: true })])
const models = (process.env.OPERIT_MODEL_ORIGINS ?? '').match(/\S+/g) ?? []
if (models.length > 16) throw new Error('Configure at most 16 HTTPS model origins')
await startEgress(socketDirectory, [relay, ...models.map(url => origin(url, 'https:'))])
const headers = { Authorization: `Bearer ${credential}`, 'Content-Type': 'application/json' }
void reportHostMetrics(new URL('/api/manager/host', endpoint), headers, graphRoot)
let observations: NodeReport['observations'] = {}
let inventory: NodeReport['containers']
let retired: NodeReport['retired']
while (true) {
  try {
    const report: NodeReport = { observations, exports: await exportNames(exportRoot), containers: inventory, retired }
    const response = await fetch(endpoint, { method: 'POST', headers, body: JSON.stringify(report), redirect: 'error', signal: AbortSignal.timeout(10000) })
    if (!response.ok) { await response.body?.cancel(); throw new Error(`Panel returned HTTP ${response.status}`) }
    inventory = undefined
    retired = undefined
    const desired = await response.json() as { retire: NonNullable<NodeReport['retired']> }
    observations = await reconcile(desired, relay, snapshots, exportRoot)
    inventory = await observeContainers(observations)
    const existing = new Set(inventory.map(container => container.workspace))
    retired = desired.retire.filter(entry => !existing.has(entry.workspace))
  } catch (error) {
    console.error('Reconciliation failed:', (error as Error).message)
  }
  await delay(10000)
}
