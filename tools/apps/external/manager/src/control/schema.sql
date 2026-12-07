CREATE TABLE IF NOT EXISTS accounts (name TEXT PRIMARY KEY, password TEXT NOT NULL, admin INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS managers (id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL,
    token_hash TEXT NOT NULL, slots INTEGER NOT NULL, seen INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS pairs (left_id TEXT, right_id TEXT, PRIMARY KEY (left_id, right_id));
CREATE TABLE IF NOT EXISTS workspaces (id TEXT PRIMARY KEY, owner TEXT NOT NULL REFERENCES accounts(name),
    title TEXT NOT NULL, state TEXT NOT NULL, token TEXT NOT NULL, discovery TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS allocations (workspace TEXT REFERENCES workspaces(id), manager TEXT REFERENCES managers(id),
    generation INTEGER NOT NULL DEFAULT 1, status TEXT NOT NULL DEFAULT 'waiting',
    PRIMARY KEY (workspace, manager));
CREATE TABLE IF NOT EXISTS pairing_prompts (workspace TEXT, manager TEXT, code TEXT, name TEXT,
    PRIMARY KEY (workspace, manager, code), FOREIGN KEY (workspace, manager) REFERENCES allocations(workspace, manager));
CREATE TABLE IF NOT EXISTS disabled_accounts (name TEXT PRIMARY KEY REFERENCES accounts(name));
CREATE TABLE IF NOT EXISTS login_epochs (name TEXT PRIMARY KEY REFERENCES accounts(name), epoch TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS host_exports (manager TEXT REFERENCES managers(id), name TEXT, PRIMARY KEY (manager, name));
CREATE TABLE IF NOT EXISTS export_grants (workspace TEXT, manager TEXT, name TEXT,
    PRIMARY KEY (workspace, manager, name), FOREIGN KEY (workspace, manager) REFERENCES allocations(workspace, manager));
CREATE TABLE IF NOT EXISTS panel_sessions (id TEXT PRIMARY KEY, csrf TEXT NOT NULL, account TEXT REFERENCES accounts(name), expires INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS panel_sessions_expiry ON panel_sessions(expires);
CREATE INDEX IF NOT EXISTS panel_sessions_account ON panel_sessions(account);
CREATE TABLE IF NOT EXISTS node_inventory (
    manager TEXT PRIMARY KEY REFERENCES managers(id), observed INTEGER NOT NULL, containers TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS node_host_metrics (
    manager TEXT PRIMARY KEY REFERENCES managers(id), observed INTEGER NOT NULL, metrics TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS allocations_manager ON allocations(manager, workspace);
CREATE TABLE IF NOT EXISTS workspace_runs (
    workspace TEXT PRIMARY KEY REFERENCES workspaces(id), ticket TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'stopping')),
    requested INTEGER NOT NULL, deadline INTEGER);
CREATE TABLE IF NOT EXISTS workspace_drains (
    workspace TEXT REFERENCES workspace_runs(workspace) ON DELETE CASCADE,
    manager TEXT REFERENCES managers(id), PRIMARY KEY (workspace, manager));
CREATE INDEX IF NOT EXISTS workspace_drains_manager ON workspace_drains(manager);
CREATE TABLE IF NOT EXISTS allocation_usage (
    workspace TEXT, manager TEXT, generation INTEGER NOT NULL, observed INTEGER NOT NULL,
    ready INTEGER NOT NULL, idle_since INTEGER, revision TEXT, seconds INTEGER NOT NULL,
    PRIMARY KEY (workspace, manager), FOREIGN KEY (workspace, manager) REFERENCES allocations(workspace, manager));
CREATE VIEW IF NOT EXISTS node_capacity AS SELECT m.id,m.name,m.slots,m.seen,
    (SELECT COUNT(*) FROM allocations a JOIN workspace_runs r ON r.workspace=a.workspace
      WHERE a.manager=m.id AND r.state='running') +
    (SELECT COUNT(*) FROM workspace_drains d WHERE d.manager=m.id) AS in_use FROM managers m;
CREATE TABLE IF NOT EXISTS node_versions (
    manager TEXT PRIMARY KEY REFERENCES managers(id), agent TEXT NOT NULL, can_install INTEGER NOT NULL, has_local INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS node_kernel_versions (
    manager TEXT REFERENCES managers(id), version TEXT NOT NULL, PRIMARY KEY (manager,version));
CREATE TABLE IF NOT EXISTS workspace_kernel_versions (
    workspace TEXT PRIMARY KEY REFERENCES workspaces(id), version TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS node_kernel_installs (
    manager TEXT PRIMARY KEY REFERENCES managers(id), version TEXT NOT NULL, sha256 TEXT NOT NULL, status TEXT NOT NULL);
