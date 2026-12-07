import { releaseVersion, type ContainerObservation, type LinkState, type Observation } from '../shared/contracts.ts'
import { command, containers, generationLabel } from './containers.ts'

type Inspect = {
  Name: string; Id: string; Config: { Labels: Record<string, string> };
  State: { Status: string; Running: boolean; StartedAt: string }
}
type Topology = { currentDeviceId: string; connections: {
  firstDeviceId: string; secondDeviceId: string; status: LinkState | 'Announced'; reason: string; roundTripMs: number | null
}[] }

// Report real Podman containers and monitor direct links observed by each embedded kernel.
export async function observeContainers(observations: Record<string, Observation>): Promise<ContainerObservation[]> {
  const names = await containers()
  if (!names.size) return []
  const records = JSON.parse(await command('podman', ['inspect', ...names.values()])) as Inspect[]
  const workspaces = new Map([...names].map(([workspace, node]) => [node, workspace]))
  // Probe each live kernel through its existing gateway and read only locally observed links.
  async function inspect(entry: Inspect): Promise<ContainerObservation> {
    const name = entry.Name.replace(/^\//, '')
    const workspace = workspaces.get(name)!
    const generation = Number(entry.Config.Labels[generationLabel])
    const observation = observations[workspace]
    const version = entry.Config.Labels['app.operit.kernel']
    const result: ContainerObservation = { workspace, generation, container: entry.Id.slice(0, 12), state: entry.State.Status,
      startedAt: entry.State.StartedAt, kernel: entry.State.Running ? 'starting' : 'stopped',
      ...(version && version.length <= 64 && releaseVersion.test(version) && { version }) }
    if (!entry.State.Running) return result
    if (observation?.status === 'error') return { ...result, kernel: 'error', diagnostic: 'reconcile' }
    if (observation?.status !== 'ready') return result
    result.kernel = 'ready'
    try {
      const topology = JSON.parse(await command('podman', ['exec', name, 'operit2', 'cli', 'link', 'space', 'topology', '--json'], { timeout: 15000 })) as Topology
      result.device = topology.currentDeviceId
      result.links = topology.connections.flatMap(({ firstDeviceId, secondDeviceId, status, roundTripMs, reason }) => {
        const peer = firstDeviceId === result.device ? secondDeviceId : secondDeviceId === result.device ? firstDeviceId : undefined
        return peer && status !== 'Announced' ? [{ peer, state: status, reason: reason.slice(0, 160), roundTripMs }] : []
      }).slice(0, 128)
    } catch (error) {
      result.diagnostic = 'topology'
      console.error(`Container ${result.container}:`, (error as Error).message)
    }
    return result
  }
  const inventory: ContainerObservation[] = []
  for (let offset = 0; offset < records.length; offset += 8) inventory.push(...await Promise.all(records.slice(offset, offset + 8).map(inspect)))
  return inventory
}
