import { lookup } from 'node:dns/promises'
import { connect, createServer, type Socket } from 'node:net'
import { rm } from 'node:fs/promises'
import { join } from 'node:path'
import ipaddr from 'ipaddr.js'

// Reject private, special-use, and IPv4-mapped addresses before opening a tunnel.
function publicAddress(address: string) {
  const ip = ipaddr.parse(address)
  if (ip.range() !== 'unicast') return false
  if (ip.kind() === 'ipv4') return !ip.match(ipaddr.IPv4.parse('192.0.0.0'), 24)
  return ip.match(ipaddr.IPv6.parse('2000::'), 3) && !ip.match(ipaddr.IPv6.parse('2001::'), 23) && !ip.match(ipaddr.IPv6.parse('3fff::'), 20)
}

// Forward opaque TLS bytes to a pinned public DNS answer for a configured origin.
async function tunnel(local: Socket, hostname: string, port: number) {
  local.on('error', () => local.destroy())
  local.setTimeout(120000, () => local.destroy())
  try {
    const addresses = await lookup(hostname, { all: true })
    const safe = addresses.filter(entry => publicAddress(entry.address))
    if (!safe.length || local.destroyed) { local.destroy(); return }
    const remote = connect({ host: safe[0].address, port, family: safe[0].family, allowHalfOpen: true })
    remote.setTimeout(10000, () => remote.destroy())
    remote.on('connect', () => remote.setTimeout(120000))
    remote.on('error', () => remote.destroy())
    remote.on('close', () => local.destroy())
    local.on('close', () => remote.destroy())
    local.pipe(remote).pipe(local)
  } catch { local.destroy() }
}

// Bind private Unix sockets for only the configured relay and model origins.
export async function startEgress(directory: string, origins: URL[]) {
  const routes = new Map<string, { ip: string; port: number }>()
  for (const url of origins) {
    const host = url.hostname, port = Number(url.port || 443)
    if (!/^(?=.{1,253}$)(?:[a-z0-9-]+\.)+[a-z0-9-]+$/.test(host) || ipaddr.isValid(host) || !port) throw new Error('Egress requires a public DNS hostname and a TLS port')
    const route = routes.get(host)
    if (route && route.port !== port) throw new Error('Each approved hostname must have one port')
    if (!route) routes.set(host, { ip: `127.0.0.${routes.size + 2}`, port })
  }
  let active = 0
  for (const [host, { ip, port }] of routes) {
    const path = join(directory, `${ip}-${port}.sock`)
    await rm(path, { force: true })
    const server = createServer({ allowHalfOpen: true, pauseOnConnect: true }, socket => {
      if (active >= 256) { socket.destroy(); return }
      active++
      socket.once('close', () => { active-- })
      void tunnel(socket, host, port)
    })
    await new Promise<void>((resolve, reject) => server.once('error', reject).listen(path, resolve))
  }
  process.env.OPERIT_EGRESS_DIRECTORY = directory
  process.env.OPERIT_EGRESS_HOSTS = Array.from(routes, ([host, { ip }]) => `${host}:${ip}`).join(' ')
  process.env.OPERIT_EGRESS_ROUTES = Array.from(routes.values(), ({ ip, port }) => `${ip}:${port}`).join(' ')
}
