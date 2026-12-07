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

// Accumulate independently observed ready time per node and track a continuous idle streak.
export function observeRun(store: Store, workspace: string, manager: string, observation: Observation, time: number) {
  const previous = store.get<{ generation: number; observed: number }>('SELECT generation,observed FROM allocation_usage WHERE workspace=? AND manager=?', workspace, manager)
  if (previous?.generation === observation.generation && previous.observed > time) return false
  if (previous?.generation === observation.generation && previous.observed === time) return true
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
  return true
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

// Request termination on every target and wait for its platform acknowledgement.
export function stopRun(store: Store, workspace: string, activeRun: Pick<WorkspaceRun, 'state'> | undefined) {
  if (!activeRun || activeRun.state === 'stopping') return
  store.run("UPDATE workspace_runs SET state='stopping' WHERE workspace=?", workspace)
  store.run('INSERT INTO workspace_drains SELECT workspace,manager FROM allocations WHERE workspace=?', workspace)
  store.run("UPDATE allocations SET status='waiting' WHERE workspace=?", workspace)
  store.run('DELETE FROM pairing_prompts WHERE workspace=?', workspace)
}

// Observe application readiness and apply the explicitly approved persistent-data idle policy.
export function dispatchRuns(store: Store, time = now()) {
  const { all, run } = store
  run(`UPDATE workspace_runs SET state=CASE WHEN EXISTS (
    SELECT 1 FROM allocations a LEFT JOIN managers m ON m.id=a.manager LEFT JOIN allocation_usage u USING(workspace,manager)
    WHERE a.workspace=workspace_runs.workspace AND (a.status<>'ready' OR m.seen<? OR u.observed IS NULL OR u.observed<?
      OR u.generation<>a.generation)) THEN 'starting' ELSE 'running' END WHERE state<>'stopping'`, time - offlineAfter, time - offlineAfter)
  for (const entry of all<{ workspace: string }>(`SELECT r.workspace FROM workspace_runs r WHERE r.state='running' AND NOT EXISTS (
    SELECT 1 FROM allocations a LEFT JOIN allocation_usage u USING (workspace,manager) WHERE a.workspace=r.workspace
      AND (a.storage<>'persistent' OR a.idle_reclaim=0 OR u.idle_since IS NULL OR u.generation<>a.generation
        OR u.observed<? OR u.idle_since>?))`, time - offlineAfter, time - idleSeconds)) {
    stopRun(store, entry.workspace, { state: 'running' })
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
      if (!active) {
        run("INSERT INTO workspace_runs VALUES (?,?,'starting',?)", workspace, random(12), time)
        run("UPDATE allocations SET generation=generation+1,status='waiting',message='' WHERE workspace=?", workspace)
      }
      break
    case 'stop':
      stopRun(store, workspace, active)
      break
  }
  dispatchRuns(store, time)
}
