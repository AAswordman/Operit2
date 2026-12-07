import { z } from 'zod'
import { releaseVersion, tokenId, type NodeVersions, type VersionReport } from '../shared/contracts.ts'
import type { Store } from './store.ts'

export const kernelVersion = z.string().max(64).regex(releaseVersion)
export const kernelInstall = z.object({ version: kernelVersion, sha256: z.string().regex(tokenId) })
export const versionReport = z.object({ agent: kernelVersion, kernels: z.array(kernelVersion).max(128), canInstall: z.boolean(), hasLocal: z.boolean(),
  result: kernelInstall.extend({ status: z.enum(['installed', 'failed']) }).optional(),
}) satisfies z.ZodType<VersionReport>

// List explicit kernel versions installed on all assigned nodes.
export function availableVersions(store: Store, workspace: string) {
  return store.all<{ version: string }>(`SELECT k.version FROM allocations a JOIN node_kernel_versions k ON k.manager=a.manager
    WHERE a.workspace=? GROUP BY k.version HAVING COUNT(*)=(SELECT COUNT(*) FROM allocations WHERE workspace=?)
    ORDER BY k.version`, workspace, workspace).map(row => row.version)
}

// Require a pinned version when an assigned node has no legacy local image.
export function needsVersion(store: Store, workspace: string) {
  return Boolean(store.get(`SELECT 1 FROM allocations a JOIN node_versions n ON n.manager=a.manager WHERE a.workspace=? AND n.has_local=0 LIMIT 1`, workspace))
}

// Record the latest image inventory and acknowledge only the matching install request.
export function saveVersions(store: Store, manager: string, report: VersionReport) {
  const { run } = store
  run(`INSERT INTO node_versions VALUES (?,?,?,?) ON CONFLICT(manager)
    DO UPDATE SET agent=excluded.agent,can_install=excluded.can_install,has_local=excluded.has_local`, manager, report.agent, Number(report.canInstall), Number(report.hasLocal))
  run('DELETE FROM node_kernel_versions WHERE manager=?', manager)
  for (const version of new Set(report.kernels)) run('INSERT INTO node_kernel_versions VALUES (?,?)', manager, version)
  if (report.result) {
    const { version, sha256, status } = report.result
    run("UPDATE node_kernel_installs SET status=? WHERE manager=? AND version=? AND sha256=? AND status='pending'", status, manager, version, sha256)
  }
}

// Join the installed versions and last install result for the operator's node view.
export function nodeVersions(store: Store) {
  const versions = new Map<string, NodeVersions>()
  for (const row of store.all<{ manager: string; agent: string; can_install: number }>('SELECT * FROM node_versions')) {
    versions.set(row.manager, { agent: row.agent, canInstall: Boolean(row.can_install), kernels: [], install: null })
  }
  for (const row of store.all<{ manager: string; version: string }>('SELECT * FROM node_kernel_versions ORDER BY version')) versions.get(row.manager)?.kernels.push(row.version)
  for (const { manager, ...install } of store.all<NonNullable<NodeVersions['install']> & { manager: string }>('SELECT * FROM node_kernel_installs')) {
    const node = versions.get(manager)
    if (node) node.install = install
  }
  return versions
}
