import { readFile, statfs } from 'node:fs/promises'
import { arch, cpus, hostname, loadavg, release, uptime } from 'node:os'
import { setTimeout as delay } from 'node:timers/promises'
import type { HostMetrics } from '../shared/contracts.ts'

// Sample Linux host resources from the node agent's namespace and Podman storage filesystem.
export function hostSampler(graphRoot: string) {
  const kernel = release()
  let previous: { idle: number; total: number } | undefined
  // Compare CPU counters across samples and measure available memory and disk space.
  return async function sampleHost(): Promise<HostMetrics> {
    const [meminfo, fs] = await Promise.all([readFile('/proc/meminfo', 'utf8'), statfs(graphRoot)])
    const memoryTotal = Number(/^MemTotal:\s+(\d+) kB$/m.exec(meminfo)?.[1]) * 1024
    const memoryAvailable = Number(/^MemAvailable:\s+(\d+) kB$/m.exec(meminfo)?.[1]) * 1024
    if (!Number.isFinite(memoryTotal) || !Number.isFinite(memoryAvailable)) throw new Error('Invalid Linux memory counters')

    const cpu = cpus()
    const current = cpu.reduce(({ idle, total }, { times }) => ({
      idle: idle + times.idle, total: total + times.user + times.nice + times.sys + times.idle + times.irq,
    }), { idle: 0, total: 0 })
    const cpuPercent = previous && current.total > previous.total && current.idle >= previous.idle
      ? Math.round(100 * Math.max(0, 1 - (current.idle - previous.idle) / (current.total - previous.total)))
      : null
    previous = current
    const [oneMinute, fiveMinutes, fifteenMinutes] = loadavg()
    return {
      hostname: hostname(), kernel, architecture: arch(), uptime: Math.floor(uptime()),
      cpuCount: cpu.length, cpuPercent, load: [oneMinute, fiveMinutes, fifteenMinutes],
      memory: { total: memoryTotal, used: memoryTotal - memoryAvailable, available: memoryAvailable },
      storage: { total: fs.blocks * fs.bsize, used: (fs.blocks - fs.bfree) * fs.bsize, available: fs.bavail * fs.bsize },
    }
  }
}

// Report host health independently of workload reconciliation and container inspection.
export async function reportHostMetrics(endpoint: URL, headers: Record<string, string>, graphRoot: string) {
  const sample = hostSampler(graphRoot)
  while (true) {
    try {
      const response = await fetch(endpoint, { method: 'POST', headers, body: JSON.stringify(await sample()), redirect: 'error', signal: AbortSignal.timeout(10000) })
      await response.body?.cancel()
      if (!response.ok) throw new Error(`Panel returned HTTP ${response.status}`)
    } catch (error) {
      console.error('Host metrics report failed:', (error as Error).message)
    }
    await delay(10000)
  }
}
