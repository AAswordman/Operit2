import { DatabaseSync, type SQLInputValue } from 'node:sqlite'
import { mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { digest, random } from './security.ts'
import { tokenId, type Workspace } from '../shared/contracts.ts'

export type StoredWorkspace = Workspace & { token: string; discovery: string }

// Open the control plane database and its private relay authorization directory.
export function openStore(state: string) {
  mkdirSync(state, { recursive: true, mode: 0o700 })
  const grants = join(state, 'grants')
  mkdirSync(grants, { recursive: true, mode: 0o700 })
  if (process.platform !== 'win32' && [state, grants].some(path => statSync(path).mode & 0o077)) {
    throw new Error('Panel state and grants directories must be private (0700)')
  }
  const db = new DatabaseSync(join(state, 'panel.sqlite3'), { timeout: 5000 })
  db.exec('PRAGMA journal_mode=WAL')
  db.exec(readFileSync(new URL('./schema.sql', import.meta.url), 'utf8'))

  // Read a single typed row at a SQL query boundary.
  function get<T>(sql: string, ...args: SQLInputValue[]) { return db.prepare(sql).get(...args) as T | undefined }
  // Read a typed result set at a SQL query boundary.
  function all<T>(sql: string, ...args: SQLInputValue[]) { return db.prepare(sql).all(...args) as T[] }
  // Execute a parameterized mutation with the current connection.
  function run(sql: string, ...args: SQLInputValue[]) { return db.prepare(sql).run(...args) }
  // Serialize SQLite mutations and roll back an incomplete update.
  function transaction<T>(operation: () => T) {
    db.exec('BEGIN IMMEDIATE')
    try {
      const result = operation()
      db.exec('COMMIT')
      return result
    } catch (error) {
      db.exec('ROLLBACK')
      throw error
    }
  }
  // Remove the old relay grant before changing its database authorization.
  function removeGrant(workspace: StoredWorkspace) {
    rmSync(join(grants, digest('discovery-group', workspace.discovery)), { force: true })
  }
  // Atomically publish the relay's digest after committing the workspace change.
  function publishGrant(workspace: StoredWorkspace) {
    const temporary = join(grants, `.${random(16)}`)
    writeFileSync(temporary, digest('workspace-access', workspace.token), { mode: 0o600, flag: 'wx' })
    renameSync(temporary, join(grants, digest('discovery-group', workspace.discovery)))
  }
  // Reconstruct the authorization directory after a stop or an interrupted update.
  function restoreGrants() {
    transaction(() => {
      const active = all<StoredWorkspace>("SELECT * FROM workspaces WHERE state='active'")
      const expected = new Set(active.map(item => digest('discovery-group', item.discovery)))
      for (const name of readdirSync(grants)) {
        if ((tokenId.test(name) && !expected.has(name)) || /^\.[0-9a-f]{16,64}$/.test(name)) {
          rmSync(join(grants, name))
        }
      }
      active.forEach(publishGrant)
    })
  }
  return { db, get, all, run, transaction, restoreGrants, removeGrant, publishGrant }
}

export type Store = ReturnType<typeof openStore>
