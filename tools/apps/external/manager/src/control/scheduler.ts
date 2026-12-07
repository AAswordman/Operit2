import { now, requireValue } from './http.ts'
import { random } from './security.ts'
import type { Store } from './store.ts'
import type { Observation, RetireDirective, WorkspaceRun } from '../shared/contracts.ts'

export const offlineAfter = 45
const idleMinutes = Number(process.env.OPERIT_IDLE_MINUTES ?? 15)
if (!Number.isSafeInteger(idleMinutes * 60) || !Number.isInteger(idleMinutes) || idleMinutes < 1) {
  throw new Error('OPERIT_IDLE_MINUTES must be a positive integer')
}
export const idleSeconds = idleMinutes * 60

// Adopt the already-provisioned workspaces once when upgrading the prior control plane.
export function migrateRuns(store: Store) {
  store.transaction(() => {
    const version = store.get<{ user_version: number }>('PRAGMA user_version')!.user_version
    if (version !== 0) return
    const time = now()
    store.run(`INSERT INTO workspace_runs SELECT w.id, lower(hex(randomblob(12))), 'running', ?, NULL
      FROM workspaces w WHERE w.state='active' AND EXISTS (SELECT 1 FROM allocations a WHERE a.workspace=w.id)`, time)
    store.db.exec('PRAGMA user_version=1')
  })
}

// Accumulate independently observed ready time per node and track a continuous idle streak.
export function observeRun(store: Store, workspace: string, manager: string, observation: Observation, time: number) {
  const ready = observation.status === 'ready'
  const idle = ready && observation.activity?.busy === false ? time : null
  store.run(`INSERT INTO allocation_usage VALUES (?,?,?,?,?,?,?,0)
    ON CONFLICT(workspace,manager) DO UPDATE SET
      seconds=allocation_usage.seconds+CASE WHEN excluded.ready AND allocation_usage.ready
        AND excluded.generation=allocation_usage.generation AND excluded.observed-allocation_usage.observed BETWEEN 0 AND ?
        THEN excluded.observed-allocation_usage.observed ELSE 0 END,
      idle_since=CASE WHEN excluded.idle_since IS NOT NULL AND allocation_usage.idle_since IS NOT NULL AND excluded.revision=allocation_usage.revision
        AND excluded.generation=allocation_usage.generation AND excluded.observed-allocation_usage.observed BETWEEN 0 AND ?
        THEN allocation_usage.idle_since ELSE excluded.idle_since END,
      generation=excluded.generation, observed=excluded.observed, ready=excluded.ready, revision=excluded.revision`,
  workspace, manager, observation.generation, time, Number(ready), idle, observation.activity?.revision ?? null, offlineAfter, offlineAfter)
}

// Return outstanding stop directives for one node and match only acknowledged tickets.
export function acknowledgeStops(store: Store, manager: string, retired: RetireDirective[]) {
  for (const { workspace, ticket } of retired) {
    store.run(`DELETE FROM workspace_drains WHERE workspace=? AND manager=? AND EXISTS (
      SELECT 1 FROM workspace_runs WHERE workspace=? AND ticket=? AND state='stopping')`, workspace, manager, workspace, ticket)
  }
  store.run(`DELETE FROM workspace_runs WHERE state='stopping' AND NOT EXISTS (
    SELECT 1 FROM workspace_drains d WHERE d.workspace=workspace_runs.workspace)`)
}

// Return the stop instructions still owed by a given manager.
export function stopDirectives(store: Store, manager: string) {
  return store.all<RetireDirective>(`SELECT d.workspace,r.ticket FROM workspace_drains d
    JOIN workspace_runs r ON r.workspace=d.workspace WHERE d.manager=?`, manager)
}

// Cancel a queued launch or start reclaiming a running workspace on all its assigned nodes.
export function stopRun(store: Store, workspace: string, activeRun: Pick<WorkspaceRun, 'state'> | undefined) {
  if (activeRun?.state === 'queued') store.run('DELETE FROM workspace_runs WHERE workspace=?', workspace)
  if (activeRun?.state !== 'running') return
  store.run("UPDATE workspace_runs SET state='stopping', deadline=NULL WHERE workspace=?", workspace)
  store.run('INSERT INTO workspace_drains SELECT workspace,manager FROM allocations WHERE workspace=?', workspace)
  store.run("UPDATE allocations SET status='waiting' WHERE workspace=?", workspace)
  store.run('DELETE FROM pairing_prompts WHERE workspace=?', workspace)
}

// Reclaim workspaces whose assigned kernels all report sustained idle, then use available capacity.
export function dispatchRuns(store: Store, time = now()) {
  const { all, run } = store
  for (const entry of all<{ workspace: string }>(`SELECT r.workspace FROM workspace_runs r WHERE r.state='running' AND NOT EXISTS (
    SELECT 1 FROM allocations a LEFT JOIN allocation_usage u USING (workspace,manager) WHERE a.workspace=r.workspace
      AND (u.idle_since IS NULL OR u.generation<>a.generation OR u.observed<? OR u.idle_since>?))`, time - offlineAfter, time - idleSeconds)) {
    stopRun(store, entry.workspace, { state: 'running' })
  }
  const candidates = all<{ workspace: string; manager: string }>(`SELECT r.workspace,a.manager FROM workspace_runs r
    JOIN allocations a ON a.workspace=r.workspace LEFT JOIN workspace_kernel_versions k ON k.workspace=r.workspace
    WHERE r.state='queued' AND NOT EXISTS (
      SELECT 1 FROM allocations target LEFT JOIN node_versions node ON node.manager=target.manager
      WHERE target.workspace=r.workspace AND (
        (k.version IS NULL AND node.has_local=0) OR (k.version IS NOT NULL AND NOT EXISTS (
          SELECT 1 FROM node_kernel_versions installed WHERE installed.manager=target.manager AND installed.version=k.version))))
    ORDER BY r.rowid,a.manager`)
  if (!candidates.length) return
  const free = new Map(all<{ id: string; available: number }>('SELECT id,slots-in_use AS available FROM node_capacity WHERE seen>=?', time - offlineAfter).map(node => [node.id, node.available]))
  const workspaces = new Map<string, string[]>()
  for (const { workspace, manager } of candidates) {
    const nodes = workspaces.get(workspace) ?? []
    nodes.push(manager)
    workspaces.set(workspace, nodes)
  }
  const reserved = new Set<string>()
  for (const [workspace, nodes] of workspaces) {
    if (!nodes.every(node => free.has(node))) continue
    if (!nodes.every(node => free.get(node)! > 0 && !reserved.has(node))) {
      nodes.forEach(node => reserved.add(node))
      continue
    }
    for (const node of nodes) free.set(node, free.get(node)! - 1)
    run("UPDATE workspace_runs SET state='running' WHERE workspace=?", workspace)
    run("UPDATE allocations SET generation=generation+1,status='waiting' WHERE workspace=?", workspace)
  }
}

// Start or explicitly stop one workspace after the caller has checked ownership.
export function changeRun(store: Store, workspace: string, action: 'start' | 'stop') {
  const { get, run } = store
  const time = now()
  dispatchRuns(store, time)
  const active = get<WorkspaceRun>('SELECT state FROM workspace_runs WHERE workspace=?', workspace)
  switch (action) {
    case 'start':
      requireValue(active?.state !== 'stopping', 409, '容器正在回收，请稍后启动')
      if (!active) run("INSERT INTO workspace_runs VALUES (?,?,'queued',?,NULL)", workspace, random(12), time)
      break
    case 'stop':
      stopRun(store, workspace, active)
      break
  }
  dispatchRuns(store, time)
}
