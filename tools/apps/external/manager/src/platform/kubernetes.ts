import { createHash } from 'node:crypto'
import type { Assignment, ContainerObservation, DesiredState, LinkState, NodeReport, Observation, PlatformNode } from '../shared/contracts.ts'
import type { Backend } from './backend.ts'
import { command } from './command.ts'
import type { KubernetesConfig } from './config.ts'

type Metadata = { name: string; uid: string; labels: Record<string, string>; annotations?: Record<string, string>; deletionTimestamp?: string }
type Deployment = { metadata: Metadata; status?: { conditions?: { type: string; status: string; reason: string; message: string }[] } }
type Pod = { metadata: Metadata; spec: { nodeName?: string }; status: { phase: string; startTime?: string;
  conditions?: { type: string; status: string; reason?: string; message?: string }[];
  containerStatuses?: { ready: boolean; state: { waiting?: { reason: string; message?: string }; terminated?: { reason: string } } }[] } }
type Gateway = { running: boolean; status?: { startedAt: number; managedActivity?: { busy: boolean; revision: number } } }
const owner = 'app.kubernetes.io/managed-by'
const managerLabel = 'operit.manager'
const workspaceLabel = 'operit.workspace'
const generationLabel = 'operit.generation'
const storageLabel = 'operit.storage'

// Generate names unique to the logical instance and independent of physical placement.
export function instanceName(manager: string, workspace: string) { return `operit-${manager}-${workspace}` }

// Build namespaced resources using the cluster's scheduler, CSI storage, and security controls.
export function resources(config: KubernetesConfig, manager: string, assignment: Assignment) {
  const name = instanceName(manager, assignment.id)
  const image = config.versions[assignment.version]
  if (!image) throw new Error(`Release ${assignment.version} is not published on this platform`)
  const labels = { [owner]: 'operit', [managerLabel]: manager, [workspaceLabel]: assignment.id }
  const metadata = { name, namespace: config.namespace, labels }
  const mountNames = new Set(assignment.exports)
  for (const mount of mountNames) if (!config.exports[mount]) throw new Error(`Mount ${mount} is not published on this platform`)
  const podSpec = {
    automountServiceAccountToken: false, enableServiceLinks: false, terminationGracePeriodSeconds: 60,
    nodeSelector: { ...config.nodeSelector, 'kubernetes.io/os': 'linux' },
    ...(config.runtimeClassName && { runtimeClassName: config.runtimeClassName }),
    imagePullSecrets: config.imagePullSecrets.map(name => ({ name })),
    securityContext: { runAsNonRoot: true, runAsUser: 10001, runAsGroup: 10001, fsGroup: 10001,
      seccompProfile: { type: 'RuntimeDefault' } },
    containers: [{ name: 'operit', image, imagePullPolicy: 'IfNotPresent',
      securityContext: { allowPrivilegeEscalation: false, readOnlyRootFilesystem: true, capabilities: { drop: ['ALL'] } },
      resources: config.resources,
      env: [{ name: 'HOME', value: '/var/lib/operit' }, { name: 'OPERIT_MANAGED_RELAY_FILE', value: '/run/operit-relay/grant.json' }],
      volumeMounts: [{ name: 'data', mountPath: '/var/lib/operit' }, { name: 'relay', mountPath: '/run/operit-relay', readOnly: true },
        { name: 'tmp', mountPath: '/tmp' }, { name: 'run', mountPath: '/run/operit' },
        ...[...mountNames].map(mount => ({ name: `export-${mount}`, mountPath: `/mnt/operit-host/${mount}`, readOnly: true }))],
    }],
    volumes: [{ name: 'data', ...(assignment.storage === 'persistent' ? { persistentVolumeClaim: { claimName: name } }
      : { emptyDir: { sizeLimit: config.storage.ephemeralSize } }) },
    { name: 'relay', secret: { secretName: name, defaultMode: 0o440 } },
    { name: 'tmp', emptyDir: { sizeLimit: '128Mi' } }, { name: 'run', emptyDir: { sizeLimit: '16Mi' } },
    ...[...mountNames].map(mount => ({ name: `export-${mount}`, persistentVolumeClaim: { claimName: config.exports[mount], readOnly: true } }))],
  }
  const revision = createHash('sha256').update(JSON.stringify({ podSpec, generation: assignment.generation, grant: assignment.grant })).digest('hex')
  const result: object[] = []
  if (assignment.storage === 'persistent') result.push({ apiVersion: 'v1', kind: 'PersistentVolumeClaim', metadata,
    spec: { accessModes: ['ReadWriteOncePod'], storageClassName: config.storage.className, resources: { requests: { storage: config.storage.size } } } })
  result.push({ apiVersion: 'networking.k8s.io/v1', kind: 'NetworkPolicy', metadata,
    spec: { podSelector: { matchLabels: labels }, policyTypes: ['Ingress', 'Egress'], ingress: [], egress: [
      { to: [{ namespaceSelector: { matchLabels: { 'kubernetes.io/metadata.name': 'kube-system' } }, podSelector: { matchLabels: { 'k8s-app': 'kube-dns' } } }],
        ports: [{ protocol: 'UDP', port: 53 }, { protocol: 'TCP', port: 53 }] },
      ...config.egress.map(({ cidr, port }) => ({ to: [{ ipBlock: { cidr } }], ports: [{ protocol: 'TCP', port }] })),
    ] } },
  { apiVersion: 'v1', kind: 'Secret', metadata, type: 'Opaque', data: { 'grant.json': Buffer.from(JSON.stringify(assignment.grant)).toString('base64') } },
  { apiVersion: 'apps/v1', kind: 'Deployment', metadata: { ...metadata, annotations: { 'operit.revision': revision } },
    spec: { replicas: 1, revisionHistoryLimit: 0, strategy: { type: 'Recreate' }, selector: { matchLabels: labels },
      template: { metadata: { labels: { ...labels, [generationLabel]: String(assignment.generation), [storageLabel]: assignment.storage },
        annotations: { 'operit.version': assignment.version, 'operit.revision': revision } }, spec: podSpec } } })
  return { name, revision, resources: result }
}

// Limit simultaneous API and gateway operations without limiting the number of users.
async function parallel<T>(values: T[], operation: (value: T) => Promise<void>) {
  let next = 0
  // Consume the shared queue from one asynchronous worker.
  async function worker() { while (next < values.length) await operation(values[next++]) }
  await Promise.all(Array.from({ length: Math.min(8, values.length) }, worker))
}

// Manage Operit application resources through an existing Kubernetes context.
export class KubernetesBackend implements Backend {
  report: NodeReport
  config: KubernetesConfig
  manager: string
  errors: Record<string, Observation> = {}

  // Bind this connector to a namespace and an independently versioned application catalog.
  constructor(config: KubernetesConfig, manager: string, agent: string) {
    this.config = config
    this.manager = manager
    this.report = { exports: Object.keys(config.exports), containers: [], observations: {}, retired: [],
      versions: { agent, kernels: Object.entries(config.versions).map(([version, artifact]) => ({ version, artifact })) },
      platform: { kind: 'kubernetes', scope: config.scope, consoleUrl: config.consoleUrl, observed: 0, nodes: [], storagePolicies: ['persistent', 'ephemeral'] } }
  }

  // Address only the explicitly configured kubectl context and namespace.
  async kubectl(args: string[], input?: unknown, timeout = 30000) {
    return command('kubectl', ['--context', this.config.context, '--namespace', this.config.namespace, ...args], input, timeout)
  }

  // Read resources by the complete ownership labels of this connector.
  async list<T>(kind: string): Promise<T[]> {
    const result = await this.kubectl(['get', kind, '-l', `${owner}=operit,${managerLabel}=${this.manager}`, '-o', 'json'])
    return (JSON.parse(result) as { items: T[] }).items
  }

  // Confirm that all existing named resources belong to the expected logical instance.
  async checkOwnership(name: string) {
    const result = JSON.parse(await this.kubectl(['get', `deployment/${name}`, `secret/${name}`, `pvc/${name}`, `networkpolicy/${name}`, '--ignore-not-found', '-o', 'json'])) as { items: { metadata: Metadata }[] }
    if (result.items.some(item => item.metadata.labels?.[managerLabel] !== this.manager || item.metadata.labels?.[owner] !== 'operit')) {
      throw new Error(`Resource ${name} belongs to another owner`)
    }
  }

  // Wait for workload removal before releasing credentials while retaining the independent PVC.
  async stop(name: string) {
    await this.checkOwnership(name)
    await this.kubectl(['delete', `deployment/${name}`, '--ignore-not-found', '--cascade=foreground', '--wait=true', '--timeout=60s'], undefined, 65000)
    const pods = await this.list<Pod>('pods')
    if (pods.some(pod => instanceName(this.manager, pod.metadata.labels[workspaceLabel]) === name)) throw new Error('The original instance is still terminating')
    await this.kubectl(['delete', `secret/${name}`, `networkpolicy/${name}`, '--ignore-not-found', '--wait=true'])
  }

  // Apply full desired state while acknowledging only completed platform terminations.
  async refresh(desired: DesiredState | undefined) {
    this.report.retired = this.report.retired.filter(entry => desired?.retire.some(target => target.workspace === entry.workspace && target.ticket === entry.ticket))
    if (desired) {
      const deployments = new Map((await this.list<Deployment>('deployments')).map(item => [item.metadata.name, item]))
      const previousPods = await this.list<Pod>('pods')
      await parallel(desired.retire, async directive => {
        try {
          await this.stop(instanceName(this.manager, directive.workspace))
          if (!this.report.retired.some(entry => entry.workspace === directive.workspace && entry.ticket === directive.ticket)) this.report.retired.push(directive)
          delete this.errors[directive.workspace]
        } catch (error) { console.error(`Stop ${directive.workspace}:`, (error as Error).message) }
      })
      await parallel(desired.workspaces, async assignment => {
        try {
          const target = resources(this.config, this.manager, assignment)
          const existing = deployments.get(target.name)
          if (existing?.metadata.annotations?.['operit.revision'] !== target.revision) {
            await this.checkOwnership(target.name)
            if (existing || previousPods.some(pod => pod.metadata.labels[workspaceLabel] === assignment.id)) await this.stop(target.name)
            const policy = target.resources.find(item => (item as { kind: string }).kind === 'NetworkPolicy')!
            await this.kubectl(['apply', '--server-side', '--field-manager=operit-manager', '-f', '-'], policy)
            for (const resource of target.resources.filter(item => item !== policy)) {
              await this.kubectl(['apply', '--server-side', '--field-manager=operit-manager', '-f', '-'], resource)
            }
          }
          delete this.errors[assignment.id]
        } catch (error) {
          this.errors[assignment.id] = { generation: assignment.generation, observed: Math.floor(Date.now() / 1000), status: 'error', message: (error as Error).message.slice(0, 1024) }
        }
      })
    }
    const pods = await this.list<Pod>('pods')
    const present = new Set(pods.map(pod => pod.metadata.uid))
    this.report.containers = this.report.containers.filter(item => present.has(item.container))
    const observations: Record<string, Observation> = { ...this.errors }
    await parallel(pods, async pod => {
      const result = await this.inspect(pod)
      this.report.containers = [...this.report.containers.filter(item => item.container !== result.inventory.container), result.inventory]
      const id = result.inventory.workspace
      if (!this.errors[id]) observations[id] = result.observation
      this.report.observations = { ...observations }
    })
    this.report.observations = observations
    if (this.config.observeNodes) {
      const nodes = JSON.parse(await this.kubectl(['get', 'nodes', '-o', 'json'])) as { items: { metadata: { name: string }; status: {
        allocatable: { cpu: string; memory: string }; conditions: { type: string; status: string }[] } }[] }
      this.report.platform.nodes = nodes.items.map(node => ({ name: node.metadata.name,
        ready: node.status.conditions.some(item => item.type === 'Ready' && item.status === 'True'),
        cpu: node.status.allocatable.cpu, memory: node.status.allocatable.memory } satisfies PlatformNode))
    }
    this.report.platform.observed = Math.floor(Date.now() / 1000)
  }

  // Execute a gateway query inside the measured pod without exposing an application network port.
  async query<T>(pod: string, args: string[]): Promise<T> {
    return JSON.parse(await this.kubectl(['exec', pod, '-c', 'operit', '--', 'operit2', ...args], undefined, 15000)) as T
  }

  // Measure the platform state and independently probe the embedded Operit gateway and links.
  async inspect(pod: Pod) {
    const labels = pod.metadata.labels
    const generation = Number(labels[generationLabel])
    const workspace = labels[workspaceLabel]
    const waiting = pod.status.containerStatuses?.find(item => item.state.waiting)?.state.waiting
    const condition = pod.status.conditions?.find(item => item.status === 'False')
    const inventory: ContainerObservation = { workspace, generation, container: pod.metadata.uid,
      observed: Math.floor(Date.now() / 1000), state: pod.metadata.deletionTimestamp ? 'Terminating' : pod.status.phase,
      startedAt: pod.status.startTime ?? '', kernel: 'starting', version: pod.metadata.annotations!['operit.version'],
      node: pod.spec.nodeName, storage: labels[storageLabel] as Assignment['storage'],
      ...(labels[storageLabel] === 'persistent' && { volume: instanceName(this.manager, workspace) }),
      message: (waiting?.message ?? condition?.message ?? waiting?.reason ?? '').slice(0, 1024) }
    const observation: Observation = { generation, observed: inventory.observed, status: 'starting', message: inventory.message }
    if (pod.status.phase === 'Failed') { inventory.kernel = 'error'; observation.status = 'error' }
    if (pod.status.phase === 'Running' && !pod.metadata.deletionTimestamp) {
      try {
        const gateway = await this.query<Gateway>(pod.metadata.name, ['gateway', 'status', '--json'])
        if (gateway.running && gateway.status) {
          inventory.kernel = 'ready'
          observation.status = 'ready'
          const activity = gateway.status.managedActivity
          if (activity) observation.activity = { busy: activity.busy, revision: `${gateway.status.startedAt}/${activity.revision}` }
          const prompts = await this.query<{ displayName: string; confirmationCode: string }[]>(pod.metadata.name, ['cli', 'link', 'prompts', '--json'])
          observation.prompts = prompts.map(item => ({ name: item.displayName, code: item.confirmationCode }))
          const topology = await this.query<{ currentDeviceId: string; connections: {
            firstDeviceId: string; secondDeviceId: string; status: LinkState | 'Announced'; reason: string; roundTripMs: number | null
          }[] }>(pod.metadata.name, ['cli', 'link', 'space', 'topology', '--json'])
          inventory.device = topology.currentDeviceId
          inventory.links = topology.connections.flatMap(item => {
            const peer = item.firstDeviceId === inventory.device ? item.secondDeviceId : item.secondDeviceId === inventory.device ? item.firstDeviceId : undefined
            return peer && item.status !== 'Announced' ? [{ peer, state: item.status, reason: item.reason.slice(0, 160), roundTripMs: item.roundTripMs }] : []
          })
        }
      } catch (error) {
        inventory.diagnostic = inventory.kernel === 'ready' ? 'topology' : 'gateway'
        observation.message = inventory.message = (error as Error).message.slice(0, 1024)
        if (inventory.kernel !== 'ready') observation.status = inventory.kernel = 'error'
      }
    }
    inventory.observed = observation.observed = Math.floor(Date.now() / 1000)
    return { inventory, observation }
  }
}
