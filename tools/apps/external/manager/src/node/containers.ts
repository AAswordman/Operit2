import { execFile } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'
import { existsSync } from 'node:fs'
import { rm } from 'node:fs/promises'
import { z } from 'zod'
import { exportName, origin, releaseVersion, tokenId, workspaceId, type NodeReport, type Observation } from '../shared/contracts.ts'
import { snapshotExports } from './exports.ts'

export const script = fileURLToPath(new URL('../../deploy/operit-manager.sh', import.meta.url))
const prefix = 'operit-node-'
export const generationLabel = 'app.operit.generation'
const desired = z.object({ workspaces: z.array(z.object({
  id: z.string().regex(workspaceId), generation: z.number().int().min(1).max(999999999), version: z.string().max(64).regex(releaseVersion).optional(),
  exports: z.array(z.string().regex(exportName)).max(32), grant: z.object({
    server: z.string(), accessToken: z.string().regex(tokenId), discoveryToken: z.string().regex(tokenId),
  }),
})) })
type Container = { Config: { Labels: Record<string, string> }; State: { Running: boolean } }
type KernelPrompt = { displayName: string; confirmationCode: string }
type GatewayStatus = { running: boolean; status?: { startedAt: number; managedActivity?: { busy: boolean; revision: number } } }

// Run a fixed executable with bounded output and execution time.
export function command(program: string, args: string[], options: { input?: string; env?: NodeJS.ProcessEnv; timeout?: number } = {}) {
  return new Promise<string>((resolve, reject) => {
    const child = execFile(program, args, { timeout: options.timeout ?? 45000, killSignal: 'SIGKILL', maxBuffer: 1024 * 1024, env: options.env },
      (error, stdout) => error ? reject(new Error(`${program} ${args[0]} failed`, { cause: error.code })) : resolve(stdout.trim()))
    child.stdin?.on('error', reject)
    child.stdin?.end(options.input)
  })
}

// Identify containers owned by this manager through exact labels and workspace IDs.
export async function containers() {
  const listing = await command('podman', ['ps', '-a', '--filter', 'label=app.operit.managed=true', '--format', '{{.Names}}'])
  return new Map(listing.split('\n').filter(name => name.startsWith(prefix) && workspaceId.test(name.slice(prefix.length)))
    .map(name => [name.slice(prefix.length), name]))
}

// Stop an obsolete allocation before reusing its persistent workspace volume.
async function retire(node: string, oldGeneration: string, running: boolean) {
  if (running) await command('podman', ['stop', node])
  await command('podman', ['rm', node])
  await command('podman', ['secret', 'rm', `${node}-${oldGeneration}`])
}

// Apply desired allocations and observe the resulting kernel generation and pairing state.
export async function reconcile(payload: unknown, relay: URL, snapshots: string, exportRoot?: string): Promise<NodeReport['observations']> {
  const assignments = desired.parse(payload).workspaces
  for (const { grant } of assignments) {
    if (origin(grant.server, 'wss:').origin !== relay.origin) throw new Error('Assignment relay differs from the approved relay')
  }
  const expected = new Map(assignments.map(item => [item.id, item]))
  const existing = await containers()
  const observations: Record<string, Observation> = {}
  for (const [id, node] of existing) {
    const target = expected.get(id)
    try {
      if (target?.version) await command('podman', ['image', 'exists', `localhost/operit-node:${target.version}`])
      const [container] = JSON.parse(await command('podman', ['inspect', node])) as Container[]
      const previous = container.Config.Labels[generationLabel]
      if (!/^[1-9][0-9]{0,8}$/.test(previous)) throw new Error('Invalid container generation label')
      const snapshot = join(snapshots, `${id}-${previous}`)
      if (target?.generation !== Number(previous) || (target.exports.length && !existsSync(snapshot))) {
        await retire(node, previous, container.State.Running)
        existing.delete(id)
        await rm(snapshot, { recursive: true, force: true })
      } else if (!container.State.Running) await command('podman', ['start', node])
    } catch (error) {
      if (target) observations[id] = { generation: target.generation, status: 'error' }
      console.error(`Workspace ${id}:`, (error as Error).message)
    }
  }
  for (const item of assignments) {
    const { id, generation, grant, exports } = item
    if (observations[id]) continue
    try {
      const node = `${prefix}${id}`
      if (!existing.has(id)) {
        const env = { ...process.env }
        if (exports.length) {
          if (!exportRoot) throw new Error('Host exports are not configured')
          const snapshot = join(snapshots, `${id}-${generation}`)
          if (!existsSync(snapshot)) await snapshotExports(exportRoot, exports, snapshot)
          env.OPERIT_HOST_EXPORT_SNAPSHOT = snapshot
        }
        await command('bash', [script, 'provision', id, String(generation), ...(item.version ? [item.version] : [])], { input: JSON.stringify(grant), env })
      }
      const { running, status } = JSON.parse(await command('podman', ['exec', node, 'operit2', 'gateway', 'status', '--json'])) as GatewayStatus
      if (!running || !status) {
        observations[id] = { generation, status: 'starting' }
        continue
      }
      const prompts = JSON.parse(await command('podman', ['exec', node, 'operit2', 'cli', 'link', 'prompts', '--json'])) as KernelPrompt[]
      const { startedAt, managedActivity } = status
      observations[id] = { generation, status: 'ready', ...(managedActivity && { activity: { busy: managedActivity.busy, revision: `${startedAt}/${managedActivity.revision}` } }),
        prompts: prompts.slice(0, 8).map(prompt => ({ name: prompt.displayName, code: prompt.confirmationCode })) }
    } catch (error) {
      observations[id] = { generation, status: 'error' }
      console.error(`Workspace ${id}:`, (error as Error).message)
    }
  }
  return observations
}
