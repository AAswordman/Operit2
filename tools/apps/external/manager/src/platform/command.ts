import { execFile } from 'node:child_process'

// Invoke a fixed executable directly and carry credentials only through standard input.
export function command(program: string, args: string[], input?: unknown, timeout = 30000): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = execFile(program, args, { timeout, windowsHide: true, maxBuffer: 16 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) reject(new Error(`${program} failed (${error.code}): ${stderr.replace(/[0-9a-f]{64}/g, '[redacted]').slice(0, 800)}`))
      else resolve(stdout.trim())
    })
    child.stdin!.on('error', reject)
    child.stdin!.end(input === undefined ? undefined : JSON.stringify(input))
  })
}
