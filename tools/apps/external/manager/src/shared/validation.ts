import { z } from 'zod'
import { exportName, releaseVersion, tokenId, workspaceId, type NodeReport } from './contracts.ts'

export const id = z.string().regex(workspaceId)
export const kernelVersion = z.string().max(64).regex(releaseVersion)
export const exportsList = z.array(z.string().regex(exportName))
export const versionReport = z.object({ agent: kernelVersion, kernels: z.array(z.object({ version: kernelVersion, artifact: z.string().min(1).max(512) })) })
const device = z.string().min(1).max(128)
const link = z.object({ peer: device, state: z.enum(['Online', 'Connecting', 'Offline', 'VersionMismatch', 'Unknown']),
  reason: z.string().max(160), roundTripMs: z.number().nonnegative().nullable() })
export const observationSchema = z.object({ generation: z.number().int().positive(), observed: z.number().int().nonnegative(),
  status: z.enum(['ready', 'starting', 'error']), message: z.string().max(1024),
  activity: z.object({ busy: z.boolean(), revision: z.string().max(48) }).optional(),
  prompts: z.array(z.object({ name: z.string(), code: z.string().regex(/^\d{6}$/) })).optional(),
})
export const inventorySchema = z.array(z.object({ workspace: id, container: z.string().min(1).max(253),
  generation: z.number().int().positive(), state: z.string().max(64), startedAt: z.string().max(40), kernel: z.enum(['ready', 'starting', 'error', 'stopped']),
  diagnostic: z.enum(['reconcile', 'gateway', 'topology', 'pairing']).optional(), device: device.optional(), links: z.array(link).optional(),
  version: kernelVersion, node: z.string().max(253).optional(), storage: z.enum(['persistent', 'ephemeral']), volume: z.string().max(253).optional(),
  message: z.string().max(1024), observed: z.number().int().nonnegative(),
}))
export const platformSchema = z.object({ kind: z.enum(['kubernetes', 'command']), scope: z.string().min(1).max(253),
  observed: z.number().int().nonnegative(),
  consoleUrl: z.url().startsWith('https://').optional(), storagePolicies: z.array(z.enum(['persistent', 'ephemeral'])).min(1),
  nodes: z.array(z.object({ name: z.string().max(253), ready: z.boolean(), cpu: z.string().max(64), memory: z.string().max(64) })),
})
export const reportSchema = z.object({ exports: exportsList, observations: z.record(id, observationSchema), containers: inventorySchema,
  retired: z.array(z.object({ workspace: id, ticket: id })), versions: versionReport, platform: platformSchema,
}) satisfies z.ZodType<NodeReport>
export const desiredSchema = z.object({ workspaces: z.array(z.object({ id, generation: z.number().int().positive(), version: kernelVersion,
  storage: z.enum(['persistent', 'ephemeral']), exports: exportsList, grant: z.object({ server: z.url(),
    accessToken: z.string().regex(tokenId), discoveryToken: z.string().regex(tokenId) }),
})), retire: z.array(z.object({ workspace: id, ticket: id })) })
