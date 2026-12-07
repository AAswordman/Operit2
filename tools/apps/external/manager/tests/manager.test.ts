import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'
import { once } from 'node:events'
import { test, type TestContext } from 'node:test'
import { createPanel } from '../src/control/panel.ts'
import { passwordHash, digest } from '../src/control/security.ts'
import { changeRun, dispatchRuns, idleSeconds, observeRun } from '../src/control/scheduler.ts'
import { openStore } from '../src/control/store.ts'
import { CommandBackend } from '../src/platform/backend.ts'
import { KubernetesBackend, resources, instanceName } from '../src/platform/kubernetes.ts'
import { platformConfig, type KubernetesConfig } from '../src/platform/config.ts'
import { now } from '../src/control/http.ts'
import type { Assignment, DesiredState, NodeReport, StoragePolicy } from '../src/shared/contracts.ts'

const relay = 'wss://relay.example.org'
const artifact = `registry.example.org/operit@sha256:${'a'.repeat(64)}`
const release = '2.0.0-preview.50'
const manager = '1'.repeat(24)
const workspace = '2'.repeat(24)

// Create a private temporary state directory and verify its cleanup target.
function temporary(t: TestContext, close: () => void | Promise<void> = () => {}) {
  const path = mkdtempSync(join(tmpdir(), 'operit-manager-test-'))
  t.after(async () => {
    await close()
    assert.match(relative(tmpdir(), path), /^operit-manager-test-[^\\/]+$/)
    rmSync(path, { recursive: true })
  })
  return path
}

// Start the real HTTP panel with independent cookie-bearing clients.
async function panel(t: TestContext) {
  const state = temporary(t, async () => { await server[Symbol.asyncDispose](); store.db.close() })
  const { app, store } = createPanel({ state, relay, key: 's'.repeat(32), secure: false })
  store.run('INSERT INTO accounts VALUES (?,?,1)', 'admin', await passwordHash('test-password-admin'))
  const server = app.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`

  // Keep one browser's session and CSRF token through its normal entry points.
  async function client() {
    let cookie = '', csrf = ''
    // Perform one authenticated browser request without bypassing the route middleware.
    async function request(path: string, data?: unknown) {
      const response = await fetch(`${url}${path}`, { method: data === undefined ? 'GET' : 'POST',
        headers: { Cookie: cookie, 'x-csrf-token': csrf, 'Content-Type': 'application/json' },
        ...(data === undefined ? {} : { body: JSON.stringify(data) }) })
      const setCookie = response.headers.get('set-cookie')
      if (setCookie) cookie = setCookie.split(';')[0]
      const value = await response.json()
      if (value.csrf) csrf = value.csrf
      return { status: response.status, value }
    }
    await request('/api/panel')
    return request
  }
  const admin = await client()
  assert.equal((await admin('/account/login', { name: 'admin', password: 'test-password-admin' })).status, 200)
  await admin('/api/panel?view=admin')
  const user = await client()
  assert.equal((await user('/account/register', { name: 'member', password: 'test-password-member' })).status, 200)
  await user('/api/panel')

  // Enroll a deployment target through the administrator route.
  async function enroll(name: string) {
    const response = await admin('/managers/enroll', { name })
    assert.equal(response.status, 200)
    const credential = response.value.enrollment as string
    return { id: credential.split('.')[0], credential }
  }
  // Exchange measured platform state using its issued credential.
  async function report(credential: string, changes: Partial<NodeReport> = {}) {
    const response = await fetch(`${url}/api/manager`, { method: 'POST', headers: { Authorization: `Bearer ${credential}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ exports: [], observations: {}, containers: [], retired: [],
        versions: { agent: '1.0.1', kernels: [{ version: release, artifact }] },
        platform: { kind: 'kubernetes', scope: 'existing-cluster', observed: now(), storagePolicies: ['persistent', 'ephemeral'], nodes: [] }, ...changes }) })
    return { status: response.status, value: await response.json() }
  }
  // Submit a workspace application through the member route.
  async function request() {
    assert.equal((await user('/workspace/request', { title: 'Work' })).status, 200)
    return store.get<{ id: string }>('SELECT id FROM workspaces ORDER BY rowid DESC')!.id
  }
  return { store, admin, user, enroll, report, request }
}

// Verify explicit targets, manual pairing, version pinning, and stop confirmations over real HTTP.
test('platform allocation uses exact approved targets and waits for the matching termination ticket', async t => {
  const p = await panel(t)
  const first = await p.enroll('cluster-01'), second = await p.enroll('cluster-02')
  await p.report(first.credential)
  await p.report(second.credential)
  const id = await p.request()
  const targets = [first, second].map(node => ({ manager: node.id, storage: 'persistent', idleReclaim: true }))
  assert.equal((await p.admin('/workspace/approve', { id, targets, acceptEphemeralLoss: false })).status, 409)
  assert.equal(p.store.all('SELECT * FROM allocations').length, 0)
  assert.equal((await p.admin('/managers/pair', { left: first.id, right: second.id })).status, 200)
  assert.equal((await p.admin('/workspace/approve', { id, targets, acceptEphemeralLoss: false })).status, 200)
  assert.equal((await p.user('/user/runtime/start', { id })).status, 409)
  await p.report(second.credential, { versions: { agent: '1.0.1', kernels: [] } })
  assert.equal((await p.user('/user/runtime/version', { id, version: release })).status, 409)
  await p.report(second.credential)
  assert.equal((await p.user('/user/runtime/version', { id, version: release })).status, 200)
  assert.equal((await p.user('/user/runtime/start', { id })).status, 200)
  const desired = (await p.report(first.credential)).value as DesiredState
  assert.deepEqual(desired.workspaces.map(item => item.id), [id])
  assert.equal(desired.workspaces[0].storage, 'persistent')
  const expiredSample = { generation: desired.workspaces[0].generation, observed: now() - 60, status: 'ready' as const, message: '' }
  await p.report(first.credential, { observations: { [id]: expiredSample } })
  assert.equal(p.store.get<{ status: string }>('SELECT status FROM allocations WHERE workspace=? AND manager=?', id, first.id)!.status, 'waiting')
  assert.equal((await p.user('/user/runtime/version', { id, version: release })).status, 409)
  assert.equal((await p.user('/user/runtime/stop', { id })).status, 200)
  assert.equal((await p.user('/user/runtime/start', { id })).status, 409)
  const directive = (await p.report(first.credential)).value.retire[0]
  await p.report(first.credential, { retired: [{ workspace: id, ticket: 'f'.repeat(24) }] })
  assert.equal(p.store.all('SELECT * FROM workspace_drains').length, 2)
  await p.report(first.credential, { retired: [directive] })
  assert.equal(p.store.all('SELECT * FROM workspace_drains').length, 1)
  await p.report(second.credential, { retired: [directive] })
  assert.equal(p.store.all('SELECT * FROM workspace_runs').length, 0)
  assert.equal((await p.user('/user/runtime/start', { id })).status, 200)
  const restarted = (await p.report(first.credential)).value.workspaces[0]
  assert.ok(restarted.generation > desired.workspaces[0].generation)
})

// Check data-loss approval, exact target selection, and immutable platform artifacts.
test('temporary data loss requires explicit approval and release identities are immutable', async t => {
  const p = await panel(t)
  const first = await p.enroll('cluster-01'), second = await p.enroll('cluster-02')
  await p.report(first.credential)
  await p.report(second.credential)
  await p.admin('/managers/pair', { left: first.id, right: second.id })
  const id = await p.request()
  const targets = [{ manager: second.id, storage: 'ephemeral', idleReclaim: true }]
  assert.equal((await p.admin('/workspace/approve', { id, targets, acceptEphemeralLoss: false })).status, 400)
  assert.equal((await p.admin('/workspace/approve', { id, targets, acceptEphemeralLoss: true })).status, 400)
  targets[0].idleReclaim = false
  assert.equal((await p.admin('/workspace/approve', { id, targets, acceptEphemeralLoss: true })).status, 200)
  assert.deepEqual(p.store.all<{ manager: string }>('SELECT manager FROM allocations').map(row => row.manager), [second.id])
  assert.equal((await p.admin('/workspace/policy', { id, manager: second.id, idleReclaim: true })).status, 400)
  assert.equal((await p.admin('/workspace/policy', { id, manager: second.id, idleReclaim: false })).status, 200)
  const changed = await p.report(second.credential, { versions: { agent: '1.0.1', kernels: [{ version: release, artifact: 'changed-artifact' }] } })
  assert.equal(changed.status, 409)
  assert.equal(p.store.get<{ artifact: string }>('SELECT artifact FROM kernel_artifacts WHERE manager=?', second.id)!.artifact, artifact)
})

// Exercise more than the former per-machine quota through the user and connector routes.
test('the platform receives all requested instances without a local slot scheduler', async t => {
  const p = await panel(t)
  const target = await p.enroll('existing-cluster')
  await p.report(target.credential)
  for (let index = 0; index < 40; index++) {
    const id = await p.request()
    assert.equal((await p.admin('/workspace/approve', { id, targets: [{ manager: target.id, storage: 'persistent', idleReclaim: true }], acceptEphemeralLoss: false })).status, 200)
    await p.user('/user/runtime/version', { id, version: release })
    assert.equal((await p.user('/user/runtime/start', { id })).status, 200)
  }
  const result = await p.report(target.credential)
  assert.equal(result.value.workspaces.length, 40)
  assert.ok(p.store.all<{ state: string }>('SELECT state FROM workspace_runs').every(row => row.state === 'starting'))
})

// Seed a normal logical instance for sampling and policy tests.
function seed(store: ReturnType<typeof openStore>, storage: StoragePolicy = 'persistent', idleReclaim = true) {
  store.run("INSERT INTO accounts VALUES ('member','unused',0)")
  store.run('INSERT INTO managers(id,name,token_hash,seen) VALUES (?,?,?,?)', manager, 'cluster-01', digest('manager', 'unused'), now())
  store.run("INSERT INTO workspaces VALUES (?,'member','Work','active',?,?)", workspace, 'a'.repeat(64), 'b'.repeat(64))
  store.run('INSERT INTO allocations(workspace,manager,storage,idle_reclaim) VALUES (?,?,?,?)', workspace, manager, storage, Number(idleReclaim))
  changeRun(store, workspace, 'start')
}

// Verify idempotent usage, observation age, idle opt-out, and generation isolation.
test('usage samples never double count and only approved fresh persistent instances auto-stop', t => {
  const store = openStore(temporary(t, () => store.db.close()))
  seed(store)
  const time = now(), generation = 2
  const sample = { generation, observed: time, status: 'ready' as const, message: '', activity: { busy: false, revision: 'boot/1' } }
  observeRun(store, workspace, manager, sample, time)
  observeRun(store, workspace, manager, sample, time + 10)
  observeRun(store, workspace, manager, sample, time + 10)
  assert.equal(observeRun(store, workspace, manager, sample, time + 5), false)
  assert.equal(store.get<{ seconds: number }>('SELECT seconds FROM allocation_usage')!.seconds, 10)
  store.run("UPDATE allocations SET status='ready'")
  store.run('UPDATE allocation_usage SET idle_since=?,observed=?', time - idleSeconds, time)
  dispatchRuns(store, time)
  assert.equal(store.get<{ state: string }>('SELECT state FROM workspace_runs')!.state, 'stopping')
})

// Verify that stale observations and nonreclaimable policies never trigger automatic deletion.
test('stale, temporary, and opted-out instances remain outside automatic reclamation', t => {
  for (const [storage, enabled] of [['persistent', false], ['ephemeral', false], ['persistent', true]] as const) {
    const store = openStore(temporary(t))
    seed(store, storage, enabled)
    const time = now()
    observeRun(store, workspace, manager, { generation: 2, observed: time, status: 'ready', message: '', activity: { busy: false, revision: 'boot/1' } }, time)
    store.run("UPDATE allocations SET status='ready'")
    store.run('UPDATE allocation_usage SET idle_since=?,observed=?', time - idleSeconds, storage === 'persistent' && enabled ? time - 60 : time)
    dispatchRuns(store, time)
    assert.notEqual(store.get<{ state: string }>('SELECT state FROM workspace_runs')!.state, 'stopping')
    store.db.close()
  }
})

// Read the deployable configuration example through the production schema.
function configuration(): KubernetesConfig {
  return platformConfig.parse({ kind: 'kubernetes', scope: 'cluster-1/operit', context: 'existing', namespace: 'operit',
    versions: { [release]: artifact }, storage: { className: 'enterprise-csi', size: '5Gi', ephemeralSize: '5Gi' },
    resources: { requests: { cpu: '500m', memory: '512Mi' }, limits: { cpu: '2', memory: '1Gi', 'ephemeral-storage': '6Gi' } },
    exports: { documents: 'existing-documents' }, egress: [{ cidr: '192.0.2.10/32', port: 443 }], nodeSelector: {}, imagePullSecrets: [], observeNodes: false,
  }) as KubernetesConfig
}

// Generate one explicitly versioned runtime assignment.
function assignment(storage: StoragePolicy = 'persistent'): Assignment {
  return { id: workspace, generation: 2, version: release, storage, exports: ['documents'],
    grant: { server: relay, accessToken: 'a'.repeat(64), discoveryToken: 'b'.repeat(64) } }
}

// Simulate platform resources while executing the real reconciliation and manifest logic.
class Cluster extends KubernetesBackend {
  objects = new Map<string, any>()
  events: string[] = []
  rejectPolicy = false
  orphan = false

  // Return API objects and record mutations instead of invoking a real cluster.
  override async kubectl(args: string[], input?: unknown) {
    if (args[0] === 'get' && args.includes('-l')) {
      if (args[1] === 'pods') return JSON.stringify({ items: this.orphan ? [{ metadata: { name: 'old', uid: 'old', labels: { 'operit.workspace': workspace } } }] : [] })
      return JSON.stringify({ items: [...this.objects].filter(([key]) => key.startsWith('Deployment/')).map(([, value]) => value) })
    }
    if (args[0] === 'get') return JSON.stringify({ items: [...this.objects.values()] })
    if (args[0] === 'delete') {
      for (const key of args.slice(1).filter(value => !value.startsWith('--'))) {
        this.events.push(`delete ${key}`)
        const kind = { deployment: 'Deployment', secret: 'Secret', networkpolicy: 'NetworkPolicy' }[key.split('/')[0]]
        this.objects.delete(`${kind}/${key.split('/')[1]}`)
      }
      return ''
    }
    if (args[0] === 'apply') {
      const object = input as any
      this.events.push(`apply ${object.kind}`)
      if (object.kind === 'NetworkPolicy' && this.rejectPolicy) throw new Error('Network policy rejected')
      this.objects.set(`${object.kind}/${object.metadata.name}`, object)
      return ''
    }
    throw new Error(`Unexpected kubectl call ${args.join(' ')}`)
  }
}

// Check independent identity volumes, security ordering, retained storage, and idempotency.
test('Kubernetes uses isolated platform volumes and never deletes them during stop or replacement', async () => {
  const config = configuration()
  const cluster = new Cluster(config, manager, '1.0.1')
  const desired = { workspaces: [assignment()], retire: [] }
  await cluster.refresh(desired)
  assert.equal(cluster.events[0], 'apply NetworkPolicy')
  assert.equal(cluster.events.at(-1), 'apply Deployment')
  const volume = cluster.objects.get(`PersistentVolumeClaim/${instanceName(manager, workspace)}`)
  assert.deepEqual(volume.spec.accessModes, ['ReadWriteOncePod'])
  assert.equal(volume.metadata.ownerReferences, undefined)
  const workload = cluster.objects.get(`Deployment/${instanceName(manager, workspace)}`)
  assert.equal(workload.spec.replicas, 1)
  assert.equal(workload.spec.template.spec.automountServiceAccountToken, false)
  assert.equal(workload.spec.template.spec.containers[0].securityContext.readOnlyRootFilesystem, true)
  assert.ok(workload.spec.template.spec.volumes.every((value: { hostPath?: unknown }) => value.hostPath === undefined))
  const count = cluster.events.length
  await cluster.refresh(desired)
  assert.equal(cluster.events.length, count)
  desired.workspaces[0].generation++
  await cluster.refresh(desired)
  assert.ok(cluster.events.some(item => item.startsWith('delete deployment/')))
  assert.equal(cluster.objects.get(`PersistentVolumeClaim/${instanceName(manager, workspace)}`).metadata.name, volume.metadata.name)
  const directive = { workspace, ticket: 'c'.repeat(24) }
  await cluster.refresh({ workspaces: [], retire: [directive] })
  assert.deepEqual(cluster.report.retired, [directive])
  assert.ok(cluster.objects.has(`PersistentVolumeClaim/${instanceName(manager, workspace)}`))
  assert.ok(!cluster.events.some(item => item.startsWith('delete pvc/')))
  const ephemeral = resources(config, manager, assignment('ephemeral')).resources as any[]
  assert.ok(!ephemeral.some(item => item.kind === 'PersistentVolumeClaim'))
})

// Reject partial security setup and refuse replacement while an orphaned old pod exists.
test('Kubernetes does not launch before network policy succeeds or while the old instance remains', async () => {
  const cluster = new Cluster(configuration(), manager, '1.0.1')
  cluster.rejectPolicy = true
  await cluster.refresh({ workspaces: [assignment()], retire: [] })
  assert.deepEqual(cluster.events, ['apply NetworkPolicy'])
  assert.equal(cluster.report.observations[workspace].status, 'error')
  cluster.rejectPolicy = false
  cluster.orphan = true
  await assert.rejects(cluster.stop(instanceName(manager, workspace)), /still terminating/)
  assert.equal(cluster.report.retired.length, 0)
  const foreign = new Cluster(configuration(), manager, '1.0.1')
  const name = instanceName(manager, workspace)
  foreign.objects.set(`PersistentVolumeClaim/${name}`, { metadata: { name, labels: { 'app.kubernetes.io/managed-by': 'another-product' } } })
  await foreign.refresh({ workspaces: [assignment()], retire: [] })
  assert.match(foreign.report.observations[workspace].message, /another owner/)
  assert.deepEqual(foreign.events, [])
})

// Execute an actual enterprise bridge process using the versioned stdin/stdout contract.
test('command backend exchanges structured state with a native program', async t => {
  const directory = temporary(t)
  const script = join(directory, 'bridge.mjs')
  writeFileSync(script, `import { readFileSync } from 'node:fs';
const request = JSON.parse(readFileSync(0, 'utf8'));
if (request.protocol !== 1 || request.manager !== '${manager}') process.exit(2);
console.log(JSON.stringify({exports:[],versions:{agent:'1.0.0',kernels:[]},platform:{kind:'command',scope:'bridge',observed:Math.floor(Date.now()/1000),storagePolicies:['persistent'],nodes:[]},observations:{},containers:[],retired:request.desired?.retire ?? []}));`)
  const bridge = new CommandBackend({ kind: 'command', scope: 'enterprise-platform', program: process.execPath, args: [script], timeoutSeconds: 10 }, manager, '1.0.1')
  await bridge.refresh(undefined)
  assert.equal(bridge.report.platform.scope, 'enterprise-platform')
  assert.equal(bridge.report.versions.agent, '1.0.1')
  const directive = { workspace, ticket: 'e'.repeat(24) }
  await bridge.refresh({ workspaces: [], retire: [directive] })
  assert.deepEqual(bridge.report.retired, [directive])
})
