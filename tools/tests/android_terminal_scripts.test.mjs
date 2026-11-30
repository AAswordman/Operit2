import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const root = new URL('../../', import.meta.url);
const scripts = ['terminal_chroot.sh', 'system_shell_init.sh'];

/** Exercises the actual Cargo build guard against valid and invalid checkout bytes. */
test('Android build accepts LF scripts and rejects CR in either embedded shell script', () => {
  const directory = mkdtempSync(join(tmpdir(), 'operit-terminal-scripts-'));
  try {
    const executable = join(directory, process.platform === 'win32' ? 'check.exe' : 'check');
    const compiled = spawnSync('rustc', [
      fileURLToPath(new URL('hosts/android/build.rs', root)),
      '--edition=2021', '-Awarnings', '-o', executable,
    ], { encoding: 'utf8' });
    assert.equal(compiled.status, 0, compiled.error?.message ?? compiled.stderr);
    mkdirSync(join(directory, 'src'));
    for (const script of scripts) {
      const bytes = readFileSync(new URL(`hosts/android/src/${script}`, root));
      assert.equal(bytes.includes(13), false, `${script} must use LF in the actual checkout`);
      writeFileSync(join(directory, 'src', script), bytes);
    }
    const valid = spawnSync(executable, [], { cwd: directory, encoding: 'utf8' });
    assert.equal(valid.status, 0, valid.error?.message ?? valid.stderr);
    for (const script of scripts) {
      const path = join(directory, 'src', script);
      const original = readFileSync(path, 'utf8');
      for (const invalid of [original.replaceAll('\n', '\r\n'), original + '\r']) {
        writeFileSync(path, invalid);
        const rejected = spawnSync(executable, [], { cwd: directory, encoding: 'utf8' });
        assert.equal(rejected.error, undefined);
        assert.notEqual(rejected.status, 0);
        assert.ok(rejected.stderr.includes(`src/${script}: embedded Android shell scripts must use LF`));
      }
      writeFileSync(path, original);
    }
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
