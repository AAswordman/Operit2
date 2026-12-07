import { json, type Request, type Router } from 'express'
import { z } from 'zod'
import type { PanelData, Workspace, Allocation, Pair, HostExport, ExportGrant, WorkspacePrompt } from '../shared/contracts.ts'
import { nodeCredential, type DesiredState, type PlatformReport } from '../shared/contracts.ts'
import { authorize, body, HttpError, now, requireValue, type PanelResponse } from './http.ts'
import { digest, equal, random } from './security.ts'
import { managersWithPlatforms, nodeInventory } from './inventory.ts'
import type { StoredWorkspace, Store } from './store.ts'
import { acknowledgeStops, changeRun, dispatchRuns, idleSeconds, observeRun, offlineAfter, stopDirectives, stopRun } from './scheduler.ts'
import type { WorkspaceRun } from '../shared/contracts.ts'
import { availableVersions, saveVersions } from './versions.ts'
import { id, exportsList, kernelVersion, reportSchema } from '../shared/validation.ts'
import manifest from '../../package.json' with { type: 'json' }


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
          requiresVersion: true })),
      allocations: all<Allocation>(`SELECT a.*,a.idle_reclaim AS idleReclaim, m.name, m.seen,coalesce(u.observed,0) AS observed
        FROM allocations a JOIN managers m ON m.id=a.manager LEFT JOIN allocation_usage u USING(workspace,manager)
        JOIN workspaces w ON w.id=a.workspace ${filter} ORDER BY m.name`, ...args).map(row => ({ ...row, idleReclaim: Boolean(row.idleReclaim) })),
      prompts: admin ? [] : all<WorkspacePrompt>(`SELECT p.* FROM pairing_prompts p JOIN workspaces w ON w.id=p.workspace
        WHERE w.owner=? AND w.state='active' ORDER BY p.manager,p.name`, account.name),
      managers: admin ? managersWithPlatforms(store) : [],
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
    const data = body(req, z.object({ id, targets: z.array(z.object({ manager: id,
      storage: z.enum(['persistent', 'ephemeral']), idleReclaim: z.boolean() })).min(1), acceptEphemeralLoss: z.boolean() }))
    const workspace = transaction(() => {
      const item = get<StoredWorkspace>("SELECT * FROM workspaces WHERE id=? AND state='pending'", data.id)
      requireValue(item, 409, '该申请已处理')
      requireValue(!get('SELECT 1 FROM disabled_accounts WHERE name=?', item.owner), 409, '申请账号已停用')
      requireValue(new Set(data.targets.map(target => target.manager)).size === data.targets.length, 400, '部署目标重复')
      const primary = data.targets[0].manager
      for (const target of data.targets) {
        const platform = get<{ report: string }>('SELECT report FROM node_platforms WHERE manager=?', target.manager)
        requireValue(platform && (JSON.parse(platform.report) as PlatformReport).storagePolicies.includes(target.storage), 409, '部署目标未发布所选存储策略')
        requireValue(target.manager === primary || get(`SELECT 1 FROM pairs WHERE
          (left_id=? AND right_id=?) OR (left_id=? AND right_id=?)`, primary, target.manager, target.manager, primary), 409, '请先手动配对所选部署目标')
        requireValue(target.storage !== 'ephemeral' || (data.acceptEphemeralLoss && !target.idleReclaim), 400, '临时实例需要确认数据销毁，且应关闭聊天空闲回收')
        run('INSERT INTO allocations (workspace,manager,storage,idle_reclaim) VALUES (?,?,?,?)', item.id, target.manager, target.storage, Number(target.idleReclaim))
      }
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

  router.post('/workspace/policy', (req, res: PanelResponse) => {
    authorize(res, true)
    const data = body(req, z.object({ id, manager: id, idleReclaim: z.boolean() }))
    transaction(() => {
      const allocation = get<{ storage: string }>(`SELECT a.storage FROM allocations a JOIN workspaces w ON w.id=a.workspace
        WHERE a.workspace=? AND a.manager=? AND w.state='active'`, data.id, data.manager)
      requireValue(allocation, 404, '找不到可用的实例分配')
      requireValue(!data.idleReclaim || allocation.storage === 'persistent', 400, '临时实例需要明确停止')
      run('UPDATE allocations SET idle_reclaim=? WHERE workspace=? AND manager=?', Number(data.idleReclaim), data.id, data.manager)
      run('UPDATE allocation_usage SET idle_since=NULL WHERE workspace=? AND manager=?', data.id, data.manager)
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
      requireValue(availableVersions(store, data.id).includes(data.version), 409, '所选部署目标尚未全部发布该版本')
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
        requireValue(selected && versions.includes(selected.version), 409, '请先选择所有部署目标均已发布的 Operit 版本')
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
    const { name } = body(req, z.object({
      name: z.string().trim().regex(/^[a-zA-Z0-9][a-zA-Z0-9_.-]{2,47}$/),
    }), '请输入有效的部署目标名称')
    const identifier = random(12), token = random(32)
    const result = run('INSERT INTO managers (id,name,token_hash) VALUES (?,?,?) ON CONFLICT(name) DO NOTHING',
      identifier, name, digest('manager', token))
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

}

// Exchange observed and desired workload state over the existing authenticated node protocol.
export function nodeApi(router: Router, store: Store, relay: string) {
  const { get, all, run, transaction } = store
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

  router.post('/api/manager', json({ limit: '4mb' }), (req, res) => {
    const manager = authenticate(req)
    const report = body(req, reportSchema)
    res.json(transaction(() => {
      const observed = now()
      run('UPDATE managers SET seen=? WHERE id=?', observed, manager)
      saveVersions(store, manager, report.versions)
      run('INSERT INTO node_platforms VALUES (?,?) ON CONFLICT(manager) DO UPDATE SET report=excluded.report', manager, JSON.stringify(report.platform))
      acknowledgeStops(store, manager, report.retired)
      run(`INSERT INTO node_inventory VALUES (?,?,?) ON CONFLICT(manager)
        DO UPDATE SET observed=excluded.observed,containers=excluded.containers`, manager, report.platform.observed, JSON.stringify(report.containers))
      run('DELETE FROM host_exports WHERE manager=?', manager)
      for (const name of new Set(report.exports)) run('INSERT INTO host_exports VALUES (?,?)', manager, name)
      const withdrawn = 'manager=? AND name NOT IN (SELECT name FROM host_exports WHERE manager=?)'
      run(`UPDATE allocations SET generation=generation+1,status='waiting' WHERE manager=? AND workspace IN
        (SELECT workspace FROM export_grants WHERE ${withdrawn})`, manager, manager, manager)
      run(`DELETE FROM export_grants WHERE ${withdrawn}`, manager, manager)
      run('DELETE FROM pairing_prompts WHERE manager=?', manager)
      const assigned = `FROM allocations a JOIN workspaces w ON w.id=a.workspace JOIN workspace_runs r ON r.workspace=w.id
        WHERE a.manager=? AND w.state='active' AND r.state<>'stopping'`
      for (const item of all<{ id: string; generation: number }>(`SELECT w.id,a.generation ${assigned}`, manager)) {
        const sample = report.observations[item.id]
        if (sample?.generation === item.generation && sample.observed >= observed - offlineAfter && sample.observed <= observed + 5) {
          if (!observeRun(store, item.id, manager, sample, Math.min(sample.observed, observed))) continue
          run('UPDATE allocations SET status=?,message=? WHERE workspace=? AND manager=?', sample.status, sample.message, item.id, manager)
          for (const entry of sample.prompts ?? []) run('INSERT OR IGNORE INTO pairing_prompts VALUES (?,?,?,?)', item.id, manager, entry.code, entry.name.slice(0, 160))
        }
      }
      dispatchRuns(store, observed)
      const workspaces = all<StoredWorkspace & { generation: number; storage: 'persistent' | 'ephemeral' }>(`SELECT w.*,a.generation,a.storage ${assigned}`, manager).map(item => {
        const version = get<{ version: string }>('SELECT version FROM workspace_kernel_versions WHERE workspace=?', item.id)!.version
        return { id: item.id, generation: item.generation, version, storage: item.storage,
          exports: all<{ name: string }>('SELECT name FROM export_grants WHERE workspace=? AND manager=? ORDER BY name', item.id, manager).map(row => row.name),
          grant: { server: relay, accessToken: item.token, discoveryToken: item.discovery } }
      })
      return { workspaces, retire: stopDirectives(store, manager) } satisfies DesiredState
    }))
  })
}
