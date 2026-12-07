import { now, requireValue } from './http.ts'
import { random } from './security.ts'
import type { Store } from './store.ts'
import type { RetireDirective, WorkspaceRun } from '../shared/contracts.ts'

export const offlineAfter = 45
const sessionMinutes = Number(process.env.OPERIT_SESSION_MINUTES ?? 120)
if (!Number.isSafeInteger(sessionMinutes * 60) || !Number.isInteger(sessionMinutes) || sessionMinutes < 1) {
  throw new Error('OPERIT_SESSION_MINUTES must be a positive integer')
}
export const sessionSeconds = sessionMinutes * 60

// Adopt the already-provisioned workspaces once when upgrading the prior control plane.
export function migrateRuns(store: Store) {
  store.transaction(() => {
    const version = store.get<{ user_version: number }>('PRAGMA user_version')!.user_version
    if (version !== 0) return
    const time = now()
    store.run(`INSERT INTO workspace_runs SELECT w.id, lower(hex(randomblob(12))), 'running', ?, ?
      FROM workspaces w WHERE w.state='active' AND EXISTS (SELECT 1 FROM allocations a WHERE a.workspace=w.id)`, time, time + sessionSeconds)
    store.db.exec('PRAGMA user_version=1')
  })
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

// Expire sessions and schedule the oldest eligible workspaces as an atomic operation.
export function dispatchRuns(store: Store, time = now()) {
  const { all, run } = store
  for (const entry of all<{ workspace: string }>("SELECT workspace FROM workspace_runs WHERE state='running' AND deadline<=?", time)) {
    stopRun(store, entry.workspace, { state: 'running' })
  }
  const candidates = all<{ workspace: string; manager: string }>(`SELECT r.workspace,a.manager FROM workspace_runs r
    JOIN allocations a ON a.workspace=r.workspace WHERE r.state='queued' ORDER BY r.rowid,a.manager`)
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
    run("UPDATE workspace_runs SET state='running', deadline=? WHERE workspace=?", time + sessionSeconds, workspace)
    run("UPDATE allocations SET generation=generation+1,status='waiting' WHERE workspace=?", workspace)
  }
}

// Start, extend or stop one workspace after the caller has checked ownership.
export function changeRun(store: Store, workspace: string, action: string) {
  const { get, run } = store
  const time = now()
  dispatchRuns(store, time)
  const active = get<WorkspaceRun>('SELECT state, requested, deadline FROM workspace_runs WHERE workspace=?', workspace)
  switch (action) {
    case 'start':
      requireValue(active?.state !== 'stopping', 409, '容器正在回收，请稍后启动')
      if (!active) run("INSERT INTO workspace_runs VALUES (?,?,'queued',?,NULL)", workspace, random(12), time)
      break
    case 'stop':
      stopRun(store, workspace, active)
      break
    case 'extend':
      requireValue(active?.state === 'running', 409, '该工作空间当前没有可延长的运行时段')
      const demand = get(`SELECT 1 FROM allocations own JOIN allocations other ON other.manager=own.manager
        JOIN workspace_runs r ON r.workspace=other.workspace WHERE own.workspace=? AND r.state='queued' LIMIT 1`, workspace)
      requireValue(!demand, 409, '同一节点有工作空间排队，请在到期释放后重新申请启动')
      run('UPDATE workspace_runs SET deadline=? WHERE workspace=?', time + sessionSeconds, workspace)
      break
  }
  dispatchRuns(store, time)
}
