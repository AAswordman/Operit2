import { z } from 'zod'
import { workspaceId, type HostMetrics, type Manager, type NodeInventory } from '../shared/contracts.ts'
import type { Store } from './store.ts'
import { kernelVersion, nodeVersions } from './versions.ts'

const device = z.string().min(1).max(128)
const link = z.object({ peer: device, state: z.enum(['Online', 'Connecting', 'Offline', 'VersionMismatch', 'Unknown']),
  reason: z.string().max(160), roundTripMs: z.number().int().nonnegative().nullable() })
export const inventorySchema = z.array(z.object({
  workspace: z.string().regex(workspaceId), container: z.string().regex(/^[0-9a-f]{12}$/),
  generation: z.number().int().positive(), state: z.string().max(32), startedAt: z.string().max(40),
  kernel: z.enum(['ready', 'starting', 'error', 'stopped']),
  diagnostic: z.enum(['reconcile', 'gateway', 'topology', 'pairing']).optional(), device: device.optional(),
  links: z.array(link).max(128).optional(), version: kernelVersion.optional(),
})).max(128)

const bytes = z.number().int().nonnegative()
const resource = z.object({ total: bytes.positive(), used: bytes, available: bytes })
  .refine(({ total, used, available }) => used + available <= total)
const load = z.number().nonnegative()
export const hostMetricsSchema = z.object({
  hostname: z.string().min(1).max(253), kernel: z.string().min(1).max(128), architecture: z.string().min(1).max(24),
  uptime: bytes, cpuCount: bytes.positive(), cpuPercent: z.number().min(0).max(100).nullable(),
  load: z.tuple([load, load, load]), memory: resource, storage: resource,
}) satisfies z.ZodType<HostMetrics>

// Include host health with the registered node and its scheduler capacity.
export function managersWithHostMetrics(store: Store): Manager[] {
  const versions = nodeVersions(store)
  return store.all<Omit<Manager, 'host' | 'versions'> & { observed: number | null; metrics: string | null }>(`
    SELECT n.*, h.observed, h.metrics FROM node_capacity n
    LEFT JOIN node_host_metrics h ON h.manager=n.id ORDER BY n.name`)
    .map(({ observed, metrics, ...manager }) => ({
      ...manager, host: metrics === null ? null : { ...JSON.parse(metrics) as HostMetrics, observed: observed! }, versions: versions.get(manager.id) ?? null,
    }))
}

// Read the latest independent host inventory for the operations page.
export function nodeInventory(store: Store): NodeInventory[] {
  return store.all<{ manager: string; observed: number; containers: string }>('SELECT * FROM node_inventory')
    .map(row => ({ ...row, containers: JSON.parse(row.containers) as NodeInventory['containers'] }))
}
