import type { NodeVersions, VersionReport } from '../shared/contracts.ts'
import { requireValue } from './http.ts'
import type { Store } from './store.ts'

// List releases published by every selected deployment platform.
export function availableVersions(store: Store, workspace: string) {
  return store.all<{ version: string }>(`SELECT k.version FROM allocations a JOIN node_kernel_versions k ON k.manager=a.manager
    WHERE a.workspace=? GROUP BY k.version HAVING COUNT(*)=(SELECT COUNT(*) FROM allocations WHERE workspace=?)
    ORDER BY k.version`, workspace, workspace).map(row => row.version)
}

// Record immutable release identities separately from the currently published catalog.
export function saveVersions(store: Store, manager: string, report: VersionReport) {
  store.run('INSERT INTO node_versions VALUES (?,?) ON CONFLICT(manager) DO UPDATE SET agent=excluded.agent', manager, report.agent)
  store.run('DELETE FROM node_kernel_versions WHERE manager=?', manager)
  for (const { version, artifact } of report.kernels) {
    const saved = store.get<{ artifact: string }>('SELECT artifact FROM kernel_artifacts WHERE manager=? AND version=?', manager, version)
    requireValue(!saved || saved.artifact === artifact, 409, '同一版本的制品不可更换，请发布新版本号')
    store.run('INSERT OR IGNORE INTO kernel_artifacts VALUES (?,?,?)', manager, version, artifact)
    store.run('INSERT OR IGNORE INTO node_kernel_versions VALUES (?,?)', manager, version)
  }
}

// Expose connector versions and platform release catalogs to administrators.
export function nodeVersions(store: Store) {
  const versions = new Map<string, NodeVersions>()
  for (const row of store.all<{ manager: string; agent: string }>('SELECT * FROM node_versions')) {
    versions.set(row.manager, { agent: row.agent, kernels: store.all(`SELECT version,artifact FROM kernel_artifacts
      JOIN node_kernel_versions USING(manager,version) WHERE manager=? ORDER BY version`, row.manager) })
  }
  return versions
}
