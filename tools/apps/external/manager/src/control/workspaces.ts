import { json, type Request, type Router } from 'express'
import { z } from 'zod'
import type { PanelData, Workspace, Allocation, Pair, HostExport, ExportGrant, WorkspacePrompt } from '../shared/contracts.ts'
import { exportName, nodeCredential, workspaceId, type KernelInstall } from '../shared/contracts.ts'
import { authorize, body, HttpError, now, requireValue, type PanelResponse } from './http.ts'
import { digest, equal, random } from './security.ts'
import { hostMetricsSchema, inventorySchema, managersWithHostMetrics, nodeInventory } from './inventory.ts'
import type { StoredWorkspace, Store } from './store.ts'
import { acknowledgeStops, changeRun, dispatchRuns, idleSeconds, observeRun, offlineAfter, stopDirectives, stopRun } from './scheduler.ts'
import type { WorkspaceRun } from '../shared/contracts.ts'
import { availableVersions, kernelInstall, kernelVersion, needsVersion, saveVersions, versionReport } from './versions.ts'
import manifest from '../../package.json' with { type: 'json' }

const id = z.string().regex(workspaceId)
const exportsList = z.array(z.string().regex(exportName)).max(32)


// Reset an allocation's observation whenever its desired generation changes.
function regenerate(store: Store, workspace: string, manager?: string) {
  const filter = manager ? 'workspace=? AND manager=?' : 'workspace=?'
  const args = manager ? [workspace, manager] : [workspace]
  const updated = store.run(`UPDATE allocations SET generation=generation+1, status='waiting' WHERE ${filter}`, ...args)
  requireValue(updated.changes, 404, '找不到该内核分配')
  store.run(`DELETE FROM pairing_prompts WHERE ${filter}`, ...args)
}

// Revoke a workspace's relay access and clear its pending pairing confirmations.
function revoke(store: Store, workspace: StoredWorkspace) {
  stopRun(store, workspace.id, store.get<WorkspaceRun>('SELECT state FROM workspace_runs WHERE workspace=?', workspace.id))
  store.removeGrant(workspace)
  store.run("UPDATE workspaces SET state='revoked' WHERE id=?", workspace.id)
  store.run('DELETE FROM pairing_prompts WHERE workspace=?', workspace.id)
}

// Register the browser routes for workspaces, approvals and node administration.
export function workspaces(router: Router, store: Store, relay: string) {
  const { all, get, run, transaction, publishGrant } = store
  router.get('/api/panel', (req, res: PanelResponse) => {
    const csrf = res.locals.session!.csrf
    const account = res.locals.account
    if (!account) return res.json({ csrf, account: null } satisfies PanelData)
    const admin = req.query.view === 'admin'
    authorize(res, admin)
    transaction(() => dispatchRuns(store))
    const filter = admin ? '' : 'WHERE w.owner=?'
    const args = admin ? [] : [account.name]
    res.json({
      csrf, account, expired: now() - offlineAfter, idleSeconds, ...(admin && { managerVersion: manifest.version }),
      inventory: admin ? nodeInventory(store) : [],
      workspaces: all<Omit<Workspace, 'availableVersions' | 'requiresVersion'>>(`SELECT w.id,w.owner,w.title,w.state,coalesce(r.state,'idle') AS execution,
        coalesce((SELECT sum(seconds) FROM allocation_usage WHERE workspace=w.id),0) AS usageSeconds,
        k.version AS kernelVersion FROM workspaces w LEFT JOIN workspace_kernel_versions k ON k.workspace=w.id
        LEFT JOIN workspace_runs r ON r.workspace=w.id ${filter} ORDER BY w.rowid DESC`, ...args)
        .map(item => ({ ...item, availableVersions: !admin && item.state === 'active' ? availableVersions(store, item.id) : [],
          requiresVersion: !admin && item.state === 'active' && needsVersion(store, item.id) })),
      allocations: all<Allocation>(`SELECT a.*, m.name, m.seen FROM allocations a JOIN managers m ON m.id=a.manager
        JOIN workspaces w ON w.id=a.workspace ${filter} ORDER BY m.name`, ...args),
      prompts: admin ? [] : all<WorkspacePrompt>(`SELECT p.* FROM pairing_prompts p JOIN workspaces w ON w.id=p.workspace
        WHERE w.owner=? AND w.state='active' ORDER BY p.manager,p.name`, account.name),
      managers: admin ? managersWithHostMetrics(store) : [],
      pairings: admin ? all<Pair>(`SELECT p.*, l.name AS left_name, r.name AS right_name FROM pairs p
        JOIN managers l ON l.id=p.left_id JOIN managers r ON r.id=p.right_id ORDER BY l.name,r.name`) : [],
      accounts: admin ? all<{ name: string; disabled: number }>(`SELECT name, name IN (SELECT name FROM disabled_accounts) AS disabled
        FROM accounts WHERE admin=0 ORDER BY name`) : [],
      exports: admin ? all<HostExport>('SELECT * FROM host_exports ORDER BY name') : [],
      enabled_exports: all<ExportGrant>(`SELECT e.* FROM export_grants e JOIN workspaces w ON w.id=e.workspace ${filter} ORDER BY e.name`, ...args),
    } satisfies PanelData)
  })

  router.post('/workspace/request', (req, res: PanelResponse) => {
    const account = authorize(res)
    const { title } = body(req, z.object({ title: z.string().trim().min(1).max(80) }), '请输入 1–80 个字符的工作空间名称')
    run("INSERT INTO workspaces VALUES (?, ?, ?, 'pending', ?, ?)", random(12), account.name, title, random(32), random(32))
    res.json({ ok: true })
  })

  router.post('/workspace/approve', (req, res: PanelResponse) => {
    authorize(res, true)
    const data = body(req, z.object({ id, manager: id, count: z.number().int().positive() }))
    const workspace = transaction(() => {
      const item = get<StoredWorkspace>("SELECT * FROM workspaces WHERE id=? AND state='pending'", data.id)
      requireValue(item, 409, '该申请已处理')
      requireValue(!get('SELECT 1 FROM disabled_accounts WHERE name=?', item.owner), 409, '申请账号已停用')
      const nodes = all<{ id: string }>(`SELECT m.id FROM managers m WHERE (m.id=? OR EXISTS (SELECT 1 FROM pairs WHERE
          (left_id=? AND right_id=m.id) OR (right_id=? AND left_id=m.id)))
        ORDER BY m.id<>?, m.id`, data.manager, data.manager, data.manager, data.manager)
      requireValue(nodes[0]?.id === data.manager && nodes.length >= data.count, 409, '所选主节点和配对节点数量不足')
      for (const node of nodes.slice(0, data.count)) run('INSERT INTO allocations (workspace,manager) VALUES (?,?)', item.id, node.id)
      run("UPDATE workspaces SET state='active' WHERE id=?", item.id)
      return item
    })
    publishGrant(workspace)
    res.json({ ok: true })
  })

  router.post('/workspace/revoke', (req, res: PanelResponse) => {
    authorize(res, true)
    const data = body(req, z.object({ id }))
    transaction(() => {
      const item = get<StoredWorkspace>("SELECT * FROM workspaces WHERE id=? AND state='active'", data.id)
      requireValue(item, 409, '工作空间已停止服务')
      revoke(store, item)
    })
    res.json({ ok: true })
  })

  router.post('/workspace/:action', (req, res: PanelResponse) => {
    authorize(res, true)
    const action = req.params.action
    const data = body(req, z.object({ id, manager: id, exports: exportsList.optional() }))
    transaction(() => {
      requireValue(get("SELECT 1 FROM workspaces WHERE id=? AND state='active'", data.id), 409, '工作空间已停止服务')
      regenerate(store, data.id, data.manager)
      if (action === 'exports') {
        const selected = new Set(data.exports)
        const available = new Set(all<{ name: string }>('SELECT name FROM host_exports WHERE manager=?', data.manager).map(row => row.name))
        requireValue(data.exports && [...selected].every(name => available.has(name)), 400, '请选择该节点当前发布的目录')
        run('DELETE FROM export_grants WHERE workspace=? AND manager=?', data.id, data.manager)
        for (const name of selected) run('INSERT INTO export_grants VALUES (?,?,?)', data.id, data.manager, name)
      } else requireValue(action === 'rebuild', 404, '找不到该操作')
    })
    res.json({ ok: true })
  })

  router.post('/user/runtime/version', (req, res: PanelResponse) => {
    const account = authorize(res)
    const data = body(req, z.object({ id, version: kernelVersion }))
    transaction(() => {
      requireValue(get("SELECT 1 FROM workspaces WHERE id=? AND owner=? AND state='active'", data.id, account.name), 404, '找不到可用的工作空间')
      requireValue(!get('SELECT 1 FROM workspace_runs WHERE workspace=?', data.id), 409, '停止运行并等待容器回收后可切换版本')
      requireValue(availableVersions(store, data.id).includes(data.version), 409, '分配的节点尚未全部安装该版本')
      run('INSERT INTO workspace_kernel_versions VALUES (?,?) ON CONFLICT(workspace) DO UPDATE SET version=excluded.version', data.id, data.version)
    })
    res.json({ ok: true })
  })

  router.post('/user/runtime/:action', (req, res: PanelResponse) => {
    const account = authorize(res)
    const { id: workspace } = body(req, z.object({ id }))
    const action = req.params.action
    requireValue(action === 'start' || action === 'stop', 404, '找不到该操作')
    transaction(() => {
      const item = get<StoredWorkspace>("SELECT * FROM workspaces WHERE id=? AND state='active'", workspace)
      requireValue(item && (item.owner === account.name || (account.admin && action === 'stop')), 404, '找不到可用的工作空间')
      if (action === 'start') {
        const selected = get<{ version: string }>('SELECT version FROM workspace_kernel_versions WHERE workspace=?', workspace)
        const versions = availableVersions(store, workspace)
        requireValue(selected ? versions.includes(selected.version) : !needsVersion(store, workspace), 409, '请先选择分配节点均已安装的 Operit 版本')
      }
      changeRun(store, workspace, action)
    })
    res.json({ ok: true })
  })

  router.post('/user/discovery/:action', (req, res: PanelResponse) => {
    const account = authorize(res)
    const { id: workspace } = body(req, z.object({ id }))
    const rotated = req.params.action === 'rotate'
    requireValue(rotated || req.params.action === 'claim', 404, '找不到该操作')
    const item = transaction(() => {
      const found = get<StoredWorkspace>("SELECT * FROM workspaces WHERE id=? AND owner=? AND state='active'", workspace, account.name)
      requireValue(found, 404, '找不到可用的工作空间')
      if (rotated) {
        store.removeGrant(found)
        found.discovery = random(32)
        run('UPDATE workspaces SET discovery=? WHERE id=?', found.discovery, found.id)
        regenerate(store, found.id)
      }
      return found
    })
    if (rotated) publishGrant(item)
    res.json({ title: item.title, server: relay, token: item.token, discovery: item.discovery, rotated })
  })

  router.post('/admin/account/:action', (req, res: PanelResponse) => {
    authorize(res, true)
    const { name } = body(req, z.object({ name: z.string() }))
    transaction(() => {
      requireValue(get('SELECT 1 FROM accounts WHERE name=? AND admin=0', name), 404, '找不到该用户')
      switch (req.params.action) {
        case 'disable':
          run('INSERT OR IGNORE INTO disabled_accounts VALUES (?)', name)
          run('DELETE FROM panel_sessions WHERE account=?', name)
          for (const item of all<StoredWorkspace>("SELECT * FROM workspaces WHERE owner=? AND state='active'", name)) revoke(store, item)
          break
        case 'enable':
          run('DELETE FROM disabled_accounts WHERE name=?', name)
          break
        default: throw new HttpError(404, '找不到该操作')
      }
    })
    res.json({ ok: true })
  })

  router.post('/managers/enroll', (req, res: PanelResponse) => {
    authorize(res, true)
    const { name, slots } = body(req, z.object({
      name: z.string().trim().regex(/^[a-zA-Z0-9][a-zA-Z0-9_.-]{2,47}$/), slots: z.number().int().min(1).max(32),
    }), '请输入有效的节点名称及 1–32 个内核名额')
    const identifier = random(12), token = random(32)
    const result = run('INSERT INTO managers (id,name,token_hash,slots) VALUES (?,?,?,?) ON CONFLICT(name) DO NOTHING',
      identifier, name, digest('manager', token), slots)
    requireValue(result.changes, 409, '该节点名称已存在')
    res.json({ enrollment: `${identifier}.${token}` })
  })

  router.post('/managers/pair', (req, res: PanelResponse) => {
    authorize(res, true)
    const data = body(req, z.object({ left: id, right: id }))
    const [left, right] = [data.left, data.right].sort()
    requireValue(get<{ count: number }>('SELECT COUNT(*) AS count FROM managers WHERE id IN (?,?)', left, right)?.count === 2, 400, '请选择两个不同的已注册节点')
    run('INSERT OR IGNORE INTO pairs VALUES (?,?)', left, right)
    res.json({ ok: true })
  })

  router.post('/managers/install-kernel', (req, res: PanelResponse) => {
    authorize(res, true)
    const { manager, version, sha256 } = body(req, kernelInstall.extend({ manager: id }))
    requireValue(get('SELECT 1 FROM node_versions WHERE manager=? AND can_install=1', manager), 409, '该节点未配置内核制品库')
    const result = run(`INSERT INTO node_kernel_installs VALUES (?,?,?,'pending') ON CONFLICT(manager) DO UPDATE
      SET version=excluded.version,sha256=excluded.sha256,status='pending' WHERE node_kernel_installs.status<>'pending'`, manager, version, sha256)
    requireValue(result.changes, 409, '该节点已有安装任务')
    res.json({ ok: true })
  })
}

// Exchange observed and desired workload state over the existing authenticated node protocol.
export function nodeApi(router: Router, store: Store, relay: string) {
  const { get, all, run, transaction } = store
  const prompt = z.object({ name: z.string(), code: z.string().regex(/^\d{6}$/) })
  const observation = z.object({ generation: z.number().int(), status: z.enum(['ready', 'starting', 'error']),
    activity: z.object({ busy: z.boolean(), revision: z.string().max(48) }).optional(), prompts: z.array(prompt).max(8).optional() })
  // Authenticate both reporting paths using the registered node credential.
  function authenticate(req: Request) {
    const authorization = req.headers.authorization?.split(' ')
    const match = authorization?.[0] === 'Bearer' && nodeCredential.exec(authorization[1] ?? '')
    requireValue(match, 401, '节点凭证无效')
    const [, manager, token] = match
    const saved = get<{ token_hash: string }>('SELECT token_hash FROM managers WHERE id=?', manager)
    requireValue(saved && equal(saved.token_hash, digest('manager', token)), 401, '节点凭证无效')
    return manager
  }

  router.post('/api/manager/host', json({ limit: '4kb' }), (req, res) => {
    const manager = authenticate(req)
    const metrics = body(req, hostMetricsSchema)
    run(`INSERT INTO node_host_metrics VALUES (?,?,?) ON CONFLICT(manager)
        DO UPDATE SET observed=excluded.observed,metrics=excluded.metrics`, manager, now(), JSON.stringify(metrics))
    res.sendStatus(204)
  })

  router.post('/api/manager', json({ limit: '4mb' }), (req, res) => {
    const manager = authenticate(req)
    const report = body(req, z.object({ exports: exportsList, observations: z.record(id, observation), containers: inventorySchema.optional(),
      retired: z.array(z.object({ workspace: id, ticket: id })).max(128).optional(), versions: versionReport.optional() }))
    res.json(transaction(() => {
      const observed = now()
      requireValue(report.versions || !get(`SELECT 1 FROM allocations a JOIN workspace_kernel_versions k ON k.workspace=a.workspace
        JOIN workspaces w ON w.id=a.workspace WHERE a.manager=? AND w.state='active' LIMIT 1`, manager), 409,
        '该节点需要升级管理器后才能处理固定内核版本的工作空间')
      run('UPDATE managers SET seen=? WHERE id=?', observed, manager)
      if (report.versions) saveVersions(store, manager, report.versions)
      acknowledgeStops(store, manager, report.retired ?? [])
      if (report.containers) run(`INSERT INTO node_inventory VALUES (?,?,?) ON CONFLICT(manager)
        DO UPDATE SET observed=excluded.observed,containers=excluded.containers`, manager, observed, JSON.stringify(report.containers))
      run('DELETE FROM host_exports WHERE manager=?', manager)
      for (const name of new Set(report.exports)) run('INSERT INTO host_exports VALUES (?,?)', manager, name)
      const withdrawn = 'manager=? AND name NOT IN (SELECT name FROM host_exports WHERE manager=?)'
      run(`UPDATE allocations SET generation=generation+1,status='waiting' WHERE manager=? AND workspace IN
        (SELECT workspace FROM export_grants WHERE ${withdrawn})`, manager, manager, manager)
      run(`DELETE FROM export_grants WHERE ${withdrawn}`, manager, manager)
      run('DELETE FROM pairing_prompts WHERE manager=?', manager)
      const assigned = `FROM allocations a JOIN workspaces w ON w.id=a.workspace JOIN workspace_runs r ON r.workspace=w.id
        WHERE a.manager=? AND w.state='active' AND r.state='running'`
      for (const item of all<{ id: string; generation: number }>(`SELECT w.id,a.generation ${assigned}`, manager)) {
        const sample = report.observations[item.id]
        if (sample?.generation === item.generation) {
          observeRun(store, item.id, manager, sample, observed)
          run('UPDATE allocations SET status=? WHERE workspace=? AND manager=?', sample.status, item.id, manager)
          for (const entry of sample.prompts ?? []) run('INSERT OR IGNORE INTO pairing_prompts VALUES (?,?,?,?)', item.id, manager, entry.code, entry.name.slice(0, 160))
        }
      }
      dispatchRuns(store, observed)
      const workspaces = all<StoredWorkspace & { generation: number }>(`SELECT w.*,a.generation ${assigned}`, manager).map(item => {
        const version = get<{ version: string }>('SELECT version FROM workspace_kernel_versions WHERE workspace=?', item.id)?.version
        return { id: item.id, generation: item.generation, ...(version && { version }),
          exports: all<{ name: string }>('SELECT name FROM export_grants WHERE workspace=? AND manager=? ORDER BY name', item.id, manager).map(row => row.name),
          grant: { server: relay, accessToken: item.token, discoveryToken: item.discovery } }
      })
      const install = report.versions?.canInstall && get<KernelInstall>("SELECT version,sha256 FROM node_kernel_installs WHERE manager=? AND status='pending'", manager)
      return { workspaces, retire: stopDirectives(store, manager), ...(install && { install }) }
    }))
  })
}
