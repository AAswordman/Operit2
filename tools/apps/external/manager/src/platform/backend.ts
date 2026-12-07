import type { DesiredState, NodeReport } from '../shared/contracts.ts'
import { reportSchema } from '../shared/validation.ts'
import { command } from './command.ts'
import type { PlatformConfig } from './config.ts'

export interface Backend {
  report: NodeReport
  refresh(desired: DesiredState | undefined): Promise<void>
}

// Connect an existing enterprise management program using a versioned JSON protocol.
export class CommandBackend implements Backend {
  report: NodeReport
  config: Extract<PlatformConfig, { kind: 'command' }>
  manager: string
  agent: string

  // Bind one administrator-controlled executable to this deployment target.
  constructor(config: Extract<PlatformConfig, { kind: 'command' }>, manager: string, agent: string) {
    this.config = config
    this.manager = manager
    this.agent = agent
    this.report = { exports: [], containers: [], observations: {}, retired: [], versions: { agent, kernels: [] },
      platform: { kind: 'command', scope: config.scope, consoleUrl: config.consoleUrl, observed: 0, nodes: [], storagePolicies: ['persistent'] } }
  }

  // Exchange complete desired state and measured observations with the existing platform integration.
  async refresh(desired: DesiredState | undefined) {
    const value = await command(this.config.program, this.config.args, { protocol: 1, manager: this.manager,
      operation: desired === undefined ? 'inspect' : 'reconcile', desired }, this.config.timeoutSeconds * 1000)
    const report = reportSchema.parse(JSON.parse(value))
    if (report.platform.kind !== 'command') throw new Error('The management program must identify the command backend')
    this.report = { ...report, versions: { ...report.versions, agent: this.agent },
      platform: { ...report.platform, scope: this.config.scope, consoleUrl: this.config.consoleUrl } }
  }
}
