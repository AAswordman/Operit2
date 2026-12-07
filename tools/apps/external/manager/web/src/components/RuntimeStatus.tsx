import type { Workspace } from '../../../src/shared/contracts'
import { Status } from './ui'

const labels = {
  idle: ['gray', '未启动'], starting: ['amber', '申请资源或启动中'], running: ['green', '运行中'], stopping: ['amber', '停止中'],
} as const

// Render the compute lifecycle separately from workspace approval and kernel health.
export function RuntimeStatus({ workspace }: { workspace: Workspace }) {
  const [tone, label] = labels[workspace.execution]
  return <Status tone={tone}>{label}</Status>
}
