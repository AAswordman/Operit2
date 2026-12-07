import { mkdtemp, rm } from 'node:fs/promises'
import { arch, tmpdir } from 'node:os'
import { join } from 'node:path'
import { z } from 'zod'
import { releaseVersion, tokenId, type KernelInstall, type KernelInstallResult } from '../shared/contracts.ts'
import { command, script } from './containers.ts'
import manifest from '../../package.json' with { type: 'json' }

export const agentVersion = manifest.version
export const installRequest = z.object({ version: z.string().max(64).regex(releaseVersion), sha256: z.string().regex(tokenId) })
const architectures = new Map([['x64', 'x86_64'], ['arm64', 'aarch64']])

// Read the locally installed immutable kernel image tags.
export async function installedKernels() {
  const list = await command('podman', ['images', '--filter', 'reference=localhost/operit-node:*', '--filter', 'label=app.operit.kernel', '--format', '{{.Tag}}'])
  return [...new Set(list.split('\n').filter(tag => tag.length <= 64 && releaseVersion.test(tag)))].sort()
}

// Check whether the operator explicitly installed the legacy local image.
export async function hasLocalKernel() {
  return (await command('podman', ['images', '--filter', 'reference=localhost/operit-node:local', '--format', '{{.Tag}}'])) === 'local'
}

// Resolve artifact downloads against the base URL configured by the host operator.
export function kernelRepository(value: string) {
  const url = new URL(value)
  if (url.protocol !== 'https:' || url.username || url.password || url.search || url.hash || !url.pathname.endsWith('/')) {
    throw new Error('OPERIT_KERNEL_REPOSITORY must be an HTTPS base URL ending in /')
  }
  if (!architectures.has(arch())) throw new Error('Unsupported Linux kernel architecture')
  return url
}

// Download and install the archive for this host without changing running containers.
export async function installKernel(repository: URL, request: KernelInstall): Promise<KernelInstallResult> {
  const folder = await mkdtemp(join(tmpdir(), 'operit-kernel-'))
  try {
    const filename = `operit2-cli-linux-${architectures.get(arch())!}-${request.version}.tar.gz`
    const archive = join(folder, filename)
    const url = new URL(filename, repository)
    await command('curl', ['--disable', '--fail', '--silent', '--show-error', '--proto', '=https', '--max-time', '600',
      '--max-filesize', '1073741824', '--output', archive, url.href], { timeout: 610000 })
    await command('bash', [script, 'install-kernel', request.version, archive, request.sha256], { timeout: 900000 })
    return { ...request, status: 'installed' }
  } catch (error) {
    console.error(`Kernel ${request.version} install failed:`, (error as Error).message)
    return { ...request, status: 'failed' }
  } finally { await rm(folder, { recursive: true, force: true }) }
}
