export type Account = { name: string; admin: boolean }
export type WorkspaceRun = { state: 'queued' | 'running' | 'stopping' }
export type RetireDirective = { workspace: string; ticket: string }
export type Workspace = { id: string; owner: string; title: string; state: 'pending' | 'active' | 'revoked'; execution: WorkspaceRun['state'] | 'idle'; usageSeconds: number; kernelVersion: string | null; availableVersions: string[]; requiresVersion: boolean }
export type ResourceUsage = { total: number; used: number; available: number }
export type HostMetrics = {
  hostname: string; kernel: string; architecture: string; uptime: number;
  cpuCount: number; cpuPercent: number | null; load: [number, number, number];
  memory: ResourceUsage; storage: ResourceUsage
}
export type HostObservation = HostMetrics & { observed: number }
export type KernelInstall = { version: string; sha256: string }
export type KernelInstallResult = KernelInstall & { status: 'installed' | 'failed' }
export type VersionReport = { agent: string; kernels: string[]; hasLocal: boolean; canInstall: boolean; result?: KernelInstallResult }
export type NodeVersions = Omit<VersionReport, 'result' | 'hasLocal'> & { install: (KernelInstall & { status: 'pending' | KernelInstallResult['status'] }) | null }
export type Manager = { id: string; name: string; slots: number; seen: number; in_use: number; host: HostObservation | null; versions: NodeVersions | null }
export type Allocation = { workspace: string; manager: string; generation: number; status: 'waiting' | 'starting' | 'ready' | 'error'; name: string; seen: number }
export type Pair = { left_id: string; right_id: string; left_name: string; right_name: string }
export type HostExport = { manager: string; name: string }
export type ExportGrant = HostExport & { workspace: string }
export type PairingPrompt = { name: string; code: string }
export type WorkspacePrompt = PairingPrompt & { workspace: string; manager: string }
export type PanelData = { csrf: string; account: null } | {
  csrf: string; account: Account; expired: number; workspaces: Workspace[]; allocations: Allocation[];
  managers: Manager[]; prompts: WorkspacePrompt[]; pairings: Pair[]; accounts: { name: string; disabled: number }[];
  exports: HostExport[]; enabled_exports: ExportGrant[]; inventory: NodeInventory[]; idleSeconds: number; managerVersion?: string
}
export type Discovery = { title: string; server: string; token: string; discovery: string; rotated: boolean }
export type RelayGrant = { server: string; accessToken: string; discoveryToken: string }
export type Assignment = { id: string; generation: number; exports: string[]; grant: RelayGrant }
export type Observation = { generation: number; status: 'ready' | 'starting' | 'error'; activity?: { busy: boolean; revision: string }; prompts?: PairingPrompt[] }
export type NodeReport = { exports: string[]; observations: Record<string, Observation>; containers?: ContainerObservation[]; retired?: RetireDirective[]; versions?: VersionReport }
export const workspaceId = /^[0-9a-f]{24}$/
export const tokenId = /^[0-9a-f]{64}$/
export const releaseVersion = /^\d+\.\d+\.\d+(?:-[0-9a-z]+(?:[.-][0-9a-z]+)*)?$/
export const exportName = /^[a-z][a-z0-9-]{0,31}$/
export const nodeCredential = /^([0-9a-f]{24})\.([0-9a-f]{64})$/

// Parse the fixed origins accepted by the control plane and node agent.
export function origin(value: string, protocol: 'https:' | 'wss:') {
  const url = new URL(value)
  if (url.protocol !== protocol || url.href !== `${url.origin}/`) throw new Error(`Expected a ${protocol}// origin`)
  return url
}

export type LinkState = 'Online' | 'Connecting' | 'Offline' | 'VersionMismatch' | 'Unknown'
export type LinkObservation = { peer: string; state: LinkState; reason: string; roundTripMs: number | null }
export type ContainerObservation = {
  workspace: string; container: string; generation: number; state: string; startedAt: string;
  kernel: 'ready' | 'starting' | 'error' | 'stopped'; diagnostic?: 'reconcile' | 'gateway' | 'topology' | 'pairing';
  device?: string; links?: LinkObservation[]
  version?: string
}
export type NodeInventory = { manager: string; observed: number; containers: ContainerObservation[] }
