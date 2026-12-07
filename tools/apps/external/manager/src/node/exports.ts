import { constants } from 'node:fs'
import { mkdir, mkdtemp, open, readdir, rename, rm, type FileHandle } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { Transform } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { createWriteStream } from 'node:fs'
import { exportName } from '../shared/contracts.ts'

const directory = constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW
const file = constants.O_RDONLY | constants.O_NONBLOCK | constants.O_NOFOLLOW
const maxEntries = 10000
const maxBytes = 256 * 1024 * 1024

// Anchor child paths to the already-open directory on Linux.
function descriptor(handle: FileHandle) { return `/proc/self/fd/${handle.fd}` }

// Publish names only for the node administrator's opted-in directories.
export async function exportNames(root?: string) {
  if (!root) return []
  const handle = await open(root, directory)
  try {
    return (await readdir(descriptor(handle), { withFileTypes: true }))
      .filter(entry => entry.isDirectory() && exportName.test(entry.name)).map(entry => entry.name).sort()
  } finally { await handle.close() }
}

// Copy a bounded tree of regular files without following links or exposing IPC endpoints.
async function copyDirectory(handle: FileHandle, target: string, budget: { entries: number; bytes: number }, depth: number) {
  if (depth > 32) throw new Error('Host export directory is too deep')
  await mkdir(target)
  for (const entry of await readdir(descriptor(handle), { withFileTypes: true })) {
    if (--budget.entries < 0) throw new Error('Host exports exceed the file count limit')
    const src = join(descriptor(handle), entry.name)
    const dst = join(target, entry.name)
    if (!entry.isDirectory() && !entry.isFile()) throw new Error('Host export must contain only files and directories')
    const child = await open(src, entry.isDirectory() ? directory : file)
    try {
      if (entry.isDirectory()) await copyDirectory(child, dst, budget, depth + 1)
      else {
        if (!(await child.stat()).isFile()) throw new Error('Host export must contain regular files')
        const limit = new Transform({
          // Count bytes as they are read, including growth during a copy.
          transform(chunk: Buffer, _encoding, done) {
            budget.bytes -= chunk.length
            if (budget.bytes < 0) done(new Error('Host exports exceed 256 MiB'))
            else done(null, chunk)
          },
        })
        await pipeline(child.createReadStream({ autoClose: false }), limit, createWriteStream(dst, { flags: 'wx' }))
      }
    } finally { await child.close() }
  }
}

// Publish a complete read-only mount tree after all requested exports have been copied.
export async function snapshotExports(root: string, names: string[], target: string) {
  const parent = await open(root, directory)
  const budget = { entries: maxEntries, bytes: maxBytes }
  try {
    const temporary = await mkdtemp(join(dirname(target), '.snapshot-'))
    try {
      for (const name of new Set(names)) {
        const handle = await open(join(descriptor(parent), name), directory)
        try { await copyDirectory(handle, join(temporary, name), budget, 0) } finally { await handle.close() }
      }
      await rename(temporary, target)
    } finally { await rm(temporary, { recursive: true, force: true }) }
  } finally { await parent.close() }
}
