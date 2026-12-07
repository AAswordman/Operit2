CREATE TABLE accounts (name TEXT PRIMARY KEY, password TEXT NOT NULL, admin INTEGER NOT NULL);
CREATE TABLE managers (id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL, token_hash TEXT NOT NULL, seen INTEGER NOT NULL DEFAULT 0);
CREATE TABLE pairs (left_id TEXT REFERENCES managers(id), right_id TEXT REFERENCES managers(id), PRIMARY KEY (left_id, right_id));
CREATE TABLE workspaces (id TEXT PRIMARY KEY, owner TEXT NOT NULL REFERENCES accounts(name), title TEXT NOT NULL,
    state TEXT NOT NULL, token TEXT NOT NULL, discovery TEXT NOT NULL);
CREATE TABLE allocations (workspace TEXT REFERENCES workspaces(id), manager TEXT REFERENCES managers(id),
    generation INTEGER NOT NULL DEFAULT 1, status TEXT NOT NULL DEFAULT 'waiting', message TEXT NOT NULL DEFAULT '',
    storage TEXT NOT NULL CHECK(storage IN ('persistent','ephemeral')), idle_reclaim INTEGER NOT NULL,
    PRIMARY KEY (workspace, manager));
CREATE TABLE pairing_prompts (workspace TEXT, manager TEXT, code TEXT, name TEXT,
    PRIMARY KEY (workspace, manager, code), FOREIGN KEY (workspace, manager) REFERENCES allocations(workspace, manager));
CREATE TABLE disabled_accounts (name TEXT PRIMARY KEY REFERENCES accounts(name));
CREATE TABLE host_exports (manager TEXT REFERENCES managers(id), name TEXT, PRIMARY KEY (manager, name));
CREATE TABLE export_grants (workspace TEXT, manager TEXT, name TEXT,
    PRIMARY KEY (workspace, manager, name), FOREIGN KEY (workspace, manager) REFERENCES allocations(workspace, manager));
CREATE TABLE panel_sessions (id TEXT PRIMARY KEY, csrf TEXT NOT NULL, account TEXT REFERENCES accounts(name), expires INTEGER NOT NULL);
CREATE INDEX panel_sessions_expiry ON panel_sessions(expires);
CREATE INDEX panel_sessions_account ON panel_sessions(account);
CREATE TABLE node_inventory (manager TEXT PRIMARY KEY REFERENCES managers(id), observed INTEGER NOT NULL, containers TEXT NOT NULL);
CREATE TABLE node_platforms (manager TEXT PRIMARY KEY REFERENCES managers(id), report TEXT NOT NULL);
CREATE INDEX allocations_manager ON allocations(manager, workspace);
CREATE TABLE workspace_runs (workspace TEXT PRIMARY KEY REFERENCES workspaces(id), ticket TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('starting', 'running', 'stopping')), requested INTEGER NOT NULL);
CREATE TABLE workspace_drains (workspace TEXT REFERENCES workspace_runs(workspace) ON DELETE CASCADE,
    manager TEXT REFERENCES managers(id), PRIMARY KEY (workspace, manager));
CREATE INDEX workspace_drains_manager ON workspace_drains(manager);
CREATE TABLE allocation_usage (workspace TEXT, manager TEXT, generation INTEGER NOT NULL, observed INTEGER NOT NULL,
    ready INTEGER NOT NULL, idle_since INTEGER, revision TEXT, seconds INTEGER NOT NULL,
    PRIMARY KEY (workspace, manager), FOREIGN KEY (workspace, manager) REFERENCES allocations(workspace, manager));
CREATE TABLE node_versions (manager TEXT PRIMARY KEY REFERENCES managers(id), agent TEXT NOT NULL);
CREATE TABLE kernel_artifacts (manager TEXT REFERENCES managers(id), version TEXT NOT NULL, artifact TEXT NOT NULL,
    PRIMARY KEY (manager,version));
CREATE TABLE node_kernel_versions (manager TEXT, version TEXT,
    PRIMARY KEY (manager,version), FOREIGN KEY (manager,version) REFERENCES kernel_artifacts(manager,version));
CREATE TABLE workspace_kernel_versions (workspace TEXT PRIMARY KEY REFERENCES workspaces(id), version TEXT NOT NULL);
PRAGMA user_version=2;
