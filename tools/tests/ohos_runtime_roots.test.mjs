import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, readFileSync, unlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';

test('native root admission remains atomic across concurrent channels and failed creation', () => {
  const source = readFileSync(new URL('../../apps/flutter/app/ohos/entry/src/main/cpp/operit_runtime_ohos.cpp', import.meta.url), 'utf8');
  const start = source.indexOf('/// Admits only one immutable pair of roots');
  const end = source.indexOf('/// Owns blocking platform work', start);
  assert.ok(start >= 0 && end > start);
  assert.match(source, /g_runtime_roots\.Admit\(work->root, work->workspace_root\)/);
  const executable = join(tmpdir(), `operit-ohos-roots-${randomUUID()}${process.platform === 'win32' ? '.exe' : ''}`);
  const program = `
#include <atomic>
#include <cassert>
#include <memory>
#include <string>
#include <thread>
#include <vector>
${source.slice(start, end)}
int main() {
  RuntimeRootsDomain profile;
  assert(profile.Admit("/r/identities/identity-a", "/w/identities/identity-a"));
  assert(profile.Admit("/r/identities/identity-b", "/w/identities/identity-b"));
  assert(!profile.Admit("/different/identities/identity-b", "/w/identities/identity-b"));
  RuntimeRootsDomain failed;
  assert(failed.Admit("runtime-a", "workspace-a"));
  assert(failed.Admit("runtime-a", "workspace-a"));
  assert(!failed.Admit("runtime-b", "workspace-a"));
  assert(!failed.Admit("runtime-a", "workspace-b"));
  for (int round = 0; round < 30; ++round) {
    RuntimeRootsDomain domain;
    std::atomic<unsigned> accepted{0};
    std::vector<std::thread> channels;
    for (int i = 0; i < 16; ++i) {
      channels.emplace_back([&domain, &accepted, i]() {
        const bool first = i % 2 == 0;
        if (domain.Admit(first ? "runtime-a" : "runtime-b", "workspace")) {
          accepted.fetch_or(first ? 1u : 2u);
        }
      });
    }
    for (auto& channel : channels) channel.join();
    assert(accepted == 1 || accepted == 2);
  }
}
`;
  try {
    const compile = spawnSync(process.env.CXX || 'g++', ['-std=c++17', '-pthread', '-x', 'c++', '-', '-o', executable], { input: program, encoding: 'utf8' });
    assert.equal(compile.status, 0, compile.error?.message || compile.stderr);
    const run = spawnSync(executable, [], { encoding: 'utf8' });
    assert.equal(run.status, 0, run.error?.message || run.stderr);
  } finally {
    if (existsSync(executable)) unlinkSync(executable);
  }
});
