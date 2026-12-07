import type { Workspace } from '../../../src/shared/contracts'
import { Status } from './ui'

const labels = {
  idle: ['gray', '未启动'], queued: ['amber', '排队中'], running: ['green', '已分配容量'], stopping: ['amber', '回收中'],
} as const

// Render the compute lifecycle separately from workspace approval and kernel health.
export function RuntimeStatus({ workspace }: { workspace: Workspace }) {
  const [tone, label] = labels[workspace.execution]
  return <Status tone={tone}>{label}</Status>
}
