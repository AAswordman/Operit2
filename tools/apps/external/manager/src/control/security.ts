import { createHash, randomBytes, scrypt, timingSafeEqual } from 'node:crypto'
const parameters = { N: 32768, r: 8, p: 1, maxmem: 64 * 1024 * 1024 }
export const accountName = /^[a-zA-Z0-9][a-zA-Z0-9_.-]{2,47}$/

// Generate an opaque credential with the requested entropy.
export function random(bytes: number) { return randomBytes(bytes).toString('hex') }

// Hash a credential in the relay protocol's domain.
export function digest(domain: string, value: string) {
  return createHash('sha256').update(`${domain}\0${value}`).digest('hex')
}

// Compare equal-length credential buffers in constant time.
export function equal(left: string, right: string) {
  const a = Buffer.from(left), b = Buffer.from(right)
  return a.length === b.length && timingSafeEqual(a, b)
}

// Check panel password length in Unicode code points.
export function validPassword(value: string) {
  const length = [...value].length
  return length >= 12 && length <= 128
}

// Derive the password hash using the existing Werkzeug-compatible scrypt format.
export async function passwordHash(password: string, salt = random(16)) {
  const hash = await new Promise<Buffer>((resolve, reject) => {
    scrypt(password, salt, 64, parameters, (error, result) => error ? reject(error) : resolve(result))
  })
  return `scrypt:32768:8:1$${salt}$${hash.toString('hex')}`
}

// Verify stored hashes, including accounts created by the previous panel.
export async function verifyPassword(password: string, stored: string) {
  const [method, salt] = stored.split('$')
  return method === 'scrypt:32768:8:1' && equal(stored, await passwordHash(password, salt))
}
