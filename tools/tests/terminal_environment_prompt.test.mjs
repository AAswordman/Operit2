import assert from 'node:assert/strict';
import test from 'node:test';
import vm from 'node:vm';
import { loadSuperAdmin } from './fixtures/super_admin_runtime.mjs';

test('terminal context follows the current Host and selected profiles without exposing scripts or device identifiers', async () => {
  let calls = 0;
  let info = { platform: 'windows', terminal: 'native', terminalType: 'powershell', defaultProfileId: 'bash',
    profiles: [
      { id: 'ps7', name: 'PowerShell 7', terminal: 'native', terminalType: 'powershell', available: true, executable: 'PRIVATE PATH' },
      { id: 'bash', name: 'Project Bash', terminal: 'native', terminalType: 'bash', available: true },
    ] };
  const context = vm.createContext({ Tools: { System: { terminal: {
    async info() {
      calls++;
      return info;
    },
  } } } });
  const { main } = loadSuperAdmin(context);
  const event = { eventPayload: { stage: 'after_compose_system_prompt', promptFunctionType: 'CHAT',
    metadata: { workspacePath: '/operitapp/workspaces/project' },
    systemPrompt: 'Coding instructions\n\nHost' } };
  event.eventPayload.toolsEnabled = false;
  assert.equal(await main.onEnvironmentPrompt(event), null);
  assert.equal(calls, 0);
  event.eventPayload.toolsEnabled = true;
  const first = await main.onEnvironmentPrompt(event);
  assert.match(first.systemPrompt, /^Coding instructions\n\nHost\n\n终端：windows · Project Bash .*profileId=bash/);
  assert.match(first.systemPrompt, /`cwd`.*启动前解析.*命令和脚本里不要照抄 VFS 路径.*`\.\/文件名`.*`pwd`.*`pathlib\.Path\.cwd\(\)`/);
  assert.doesNotMatch(first.systemPrompt, /PRIVATE PATH|PowerShell|operitapp|终端目录映射/);
  assert.equal(first.preparedHistory, undefined);
  assert.equal(calls, 1);
  info = { platform: 'linux', terminal: 'native', terminalType: 'bash', defaultProfileId: 'linux-bash',
    profiles: [{ id: 'linux-bash', name: 'Linux Bash', terminal: 'native', terminalType: 'bash', available: true }] };
  event.eventPayload.useEnglish = true;
  event.eventPayload.metadata = { outputPath: '/operitapp/outputs/family' };
  const second = await main.onEnvironmentPrompt(event);
  assert.match(second.systemPrompt, /^Coding instructions\n\nHost\n\nTerminal: linux · Linux Bash .*profileId=linux-bash/);
  assert.match(second.systemPrompt, /`cwd`.*before launch.*Never copy VFS paths into commands or scripts.*`\.\/file.txt`.*`pwd`.*`pathlib\.Path\.cwd\(\)`/);
  assert.doesNotMatch(second.systemPrompt, /PowerShell|Other:|\/operitapp\/workspaces/);
  assert.doesNotMatch(second.systemPrompt, /windows/);
  assert.equal(second.preparedHistory, undefined);
  assert.equal(event.eventPayload.systemPrompt, 'Coding instructions\n\nHost');
  event.eventPayload.promptFunctionType = 'MEMORY';
  assert.equal(await main.onEnvironmentPrompt(event), null);
  assert.equal(calls, 2);
});


test('Android chroot prompt explains the real mount boundary and Android shell profile', async () => {
  const context = vm.createContext({ Tools: { System: { terminal: {
    async info() {
      return { platform: 'android', terminal: 'profile:chroot', terminalType: 'bash', defaultProfileId: 'chroot',
        profiles: [{ id: 'chroot', name: 'Android CHroot Linux Bash', terminal: 'chroot', terminalType: 'bash', available: true }] };
    },
  } } } });
  const { main } = loadSuperAdmin(context);
  const result = await main.onEnvironmentPrompt({ eventPayload: {
    stage: 'after_compose_system_prompt', promptFunctionType: 'CHAT', systemPrompt: 'Host', useEnglish: true,
  } });
  assert.match(result.systemPrompt, /real Linux chroot and never nests PRoot/);
  assert.match(result.systemPrompt, /\/android-host\//);
  assert.match(result.systemPrompt, /Android `shell\.sh` scripts.*full-access chroot/);
  assert.match(result.systemPrompt, /only selected workspace directories/);
  assert.match(result.systemPrompt, /private chroot home/);
  assert.match(result.systemPrompt, /android-system/);
});
