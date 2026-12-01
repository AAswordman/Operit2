import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

/** Runs the production Bonjour lifecycle against a deterministic DNS-SD daemon substitute. */
test('Apple discovery recovers queries while preserving subscriptions and real errors', () => {
  const directory = mkdtempSync(join(tmpdir(), 'operit-bonjour-recovery-'));
  try {
    const executable = join(directory, process.platform === 'win32' ? 'recovery.exe' : 'recovery');
    const compiled = spawnSync('rustc', [
      fileURLToPath(new URL('fixtures/apple_service_discovery_recovery.rs', import.meta.url)),
      '--test', '--edition=2021', '-Awarnings', '-o', executable,
    ], { encoding: 'utf8', timeout: 60_000 });
    assert.equal(compiled.status, 0, compiled.error?.message ?? compiled.stderr);
    const result = spawnSync(executable, ['--test-threads=1'], {
      encoding: 'utf8', timeout: 30_000,
    });
    assert.equal(result.status, 0, result.error?.message ?? result.stdout + result.stderr);
  } finally {
    assert.equal(dirname(directory), resolve(tmpdir()));
    rmSync(directory, { recursive: true, force: true });
  }
});
