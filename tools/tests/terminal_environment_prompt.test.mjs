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
    metadata: { workspacePath: '/operitapp/workspaces/project', terminalPathMappings: [
      { profileId: 'bash', profileName: 'Project Bash', terminalType: 'bash', filePath: '.',
        terminalPath: { kind: 'resolved', available: true, path: '/data/work/project' } },
      { profileId: 'bash', profileName: 'Project Bash', terminalType: 'bash', filePath: '../datasets',
        terminalPath: { kind: 'resolved', available: true, path: '/data/storage/datasets' } },
      { profileId: 'ps7', profileName: 'PowerShell 7', terminalType: 'powershell', filePath: '../datasets',
        terminalPath: { kind: 'resolved', available: true, path: 'D:\\Datasets' } },
      { profileId: 'bash', profileName: 'Project Bash', terminalType: 'bash', filePath: 'core-tablet://operitapp/workspaces/tablet',
        terminalPath: { kind: 'remote_node', available: false, ownerNodeId: 'core-tablet' } },
    ] },
    systemPrompt: 'Coding instructions\n\nHost' } };
  const first = await main.onEnvironmentPrompt(event);
  assert.match(first.systemPrompt, /^Coding instructions\n\nHost\n\n终端环境（Core）：windows/);
  assert.match(first.systemPrompt, /默认：Project Bash \(profileId=bash, native\/bash, available=true\)/);
  assert.match(first.systemPrompt, /其他：PowerShell 7 \(profileId=ps7, native\/powershell, available=true\)/);
  assert.match(first.systemPrompt, /文件工具路径 `\.` → 终端路径 `\/data\/work\/project`/);
  assert.match(first.systemPrompt, /文件工具路径 `\.\.\/datasets` → 终端路径 `\/data\/storage\/datasets`/);
  assert.match(first.systemPrompt, /PowerShell 7（profileId=ps7），文件工具路径 `\.\.\/datasets` → 终端路径 `D:\\Datasets`/);
  assert.match(first.systemPrompt, /文件工具路径 `core-tablet:\/\/operitapp\/workspaces\/tablet` → 属于 Core 节点 core-tablet/);
  assert.match(first.systemPrompt, /切换配置时，给终端工具传入对应的 `profileId`/);
  assert.doesNotMatch(first.systemPrompt, /PRIVATE PATH/);
  assert.equal(first.preparedHistory, undefined);
  assert.equal(calls, 1);
  info = { platform: 'linux', terminal: 'native', terminalType: 'bash', defaultProfileId: 'linux-bash',
    profiles: [{ id: 'linux-bash', name: 'Linux Bash', terminal: 'native', terminalType: 'bash', available: true }] };
  event.eventPayload.useEnglish = true;
  event.eventPayload.metadata = { outputPath: '/operitapp/outputs/family', terminalPathMappings: [
    { profileId: 'linux-bash', profileName: 'Linux Bash', terminalType: 'bash', filePath: '.',
      terminalPath: { kind: 'resolved', available: true, path: '/home/user/.local/share/operit/output' } },
  ] };
  const second = await main.onEnvironmentPrompt(event);
  assert.match(second.systemPrompt, /^Coding instructions\n\nHost\n\nTerminal environment \(Core\): linux/);
  assert.match(second.systemPrompt, /Default: Linux Bash \(profileId=linux-bash, native\/bash, available=true\)/);
  assert.match(second.systemPrompt, /file-tool path `\.` → terminal path `\/home\/user\/\.local\/share\/operit\/output`/);
  assert.match(second.systemPrompt, /use that profile's terminal path with `cd`/);
  assert.doesNotMatch(second.systemPrompt, /PowerShell|Other:|\/operitapp\/workspaces/);
  assert.doesNotMatch(second.systemPrompt, /windows/);
  assert.equal(second.preparedHistory, undefined);
  assert.equal(event.eventPayload.systemPrompt, 'Coding instructions\n\nHost');
  event.eventPayload.promptFunctionType = 'MEMORY';
  assert.equal(await main.onEnvironmentPrompt(event), null);
  assert.equal(calls, 2);
});
