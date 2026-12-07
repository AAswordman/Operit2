import { readFileSync } from 'node:fs'
import { isAbsolute } from 'node:path'
import { z } from 'zod'
import { exportName, releaseVersion } from '../shared/contracts.ts'

const quantity = z.string().min(1)
const resourceName = z.string().max(63).regex(/^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/)
const common = {
  scope: z.string().min(1).max(253), consoleUrl: z.url().startsWith('https://').optional(),
}
const kubernetes = z.object({ kind: z.literal('kubernetes'), ...common,
  context: z.string().min(1), namespace: resourceName,
  versions: z.record(z.string().max(64).regex(releaseVersion), z.string().regex(/^[a-zA-Z0-9][a-zA-Z0-9._:/-]*@sha256:[0-9a-f]{64}$/)),
  storage: z.object({ className: z.string().min(1), size: quantity, ephemeralSize: quantity }),
  resources: z.object({ requests: z.object({ cpu: quantity, memory: quantity }).catchall(quantity), limits: z.object({ cpu: quantity, memory: quantity, 'ephemeral-storage': quantity }).catchall(quantity) }),
  exports: z.record(z.string().regex(exportName), z.string().min(1)),
  egress: z.array(z.object({ cidr: z.union([z.cidrv4(), z.cidrv6()]), port: z.number().int().min(1).max(65535) })).min(1),
  nodeSelector: z.record(z.string(), z.string()), runtimeClassName: resourceName.optional(),
  imagePullSecrets: z.array(resourceName), observeNodes: z.boolean(),
})
const command = z.object({ kind: z.literal('command'), ...common,
  program: z.string().refine(isAbsolute, 'Use an absolute executable path'), args: z.array(z.string()), timeoutSeconds: z.number().int().positive(),
})
export const platformConfig = z.discriminatedUnion('kind', [kubernetes, command])
export type PlatformConfig = z.infer<typeof platformConfig>
export type KubernetesConfig = z.infer<typeof kubernetes>

// Load the administrator-owned platform connection and application deployment profile.
export function loadConfig(path: string) { return platformConfig.parse(JSON.parse(readFileSync(path, 'utf8'))) }
