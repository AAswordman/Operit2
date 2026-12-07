import type { Manager, NodeInventory, PlatformReport } from '../shared/contracts.ts'
import type { Store } from './store.ts'
import { nodeVersions } from './versions.ts'

// Read application counts and platform observations without scheduling physical resources.
export function managersWithPlatforms(store: Store): Manager[] {
  const versions = nodeVersions(store)
  return store.all<Omit<Manager, 'platform' | 'versions'> & { report: string | null }>(`
    SELECT m.id,m.name,m.seen,p.report,(SELECT COUNT(*) FROM allocations a JOIN workspace_runs r ON r.workspace=a.workspace
      WHERE a.manager=m.id) AS in_use FROM managers m LEFT JOIN node_platforms p ON p.manager=m.id ORDER BY m.name`)
    .map(({ report, ...manager }) => ({ ...manager, platform: report === null ? null : JSON.parse(report) as PlatformReport,
      versions: versions.get(manager.id) ?? null }))
}

// Read the latest instance inventory reported by the platform connectors.
export function nodeInventory(store: Store): NodeInventory[] {
  return store.all<{ manager: string; observed: number; containers: string }>('SELECT * FROM node_inventory')
    .map(row => ({ ...row, containers: JSON.parse(row.containers) as NodeInventory['containers'] }))
}
