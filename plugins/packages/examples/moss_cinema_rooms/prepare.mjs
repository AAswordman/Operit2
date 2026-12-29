// Wake the existing Operit gateway for the confirmed desktop identity. This
// command neither edits its MCP registration nor creates a new Space.
import { execFile } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { isAbsolute } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { parseArgs, promisify } from 'node:util';

const run = promisify(execFile);
const { values } = parseArgs({
  options: { cli: { type: 'string' }, profile: { type: 'string' }, port: { type: 'string' } },
});

async function prepare({ cli, profile, port }) {
  if (!cli || !profile || !isAbsolute(cli) || !isAbsolute(profile) ||
      !/^[1-9][0-9]{0,4}$/.test(port) || Number(port) > 65535) {
    throw new Error('请指定 Operit 客户端、当前身份配置文件及本机影院端口。');
  }
  const { confirmed, runtimeRoot, workspaceRoot, activeIdentityId, identities } =
    JSON.parse(await readFile(profile, 'utf8'));
  if (confirmed !== true || !isAbsolute(runtimeRoot) || !isAbsolute(workspaceRoot) ||
      !identities.some(row => row.id === activeIdentityId)) {
    throw new Error('请先打开 Operit 完成本机身份设置。');
  }
  const env = { ...process.env, OPERIT_GATEWAY_PROFILE: JSON.stringify({
    runtimeRoot, workspaceRoot, activeIdentityId,
    identities: [{id: activeIdentityId, name: activeIdentityId, createdAt: 1}],
  }) };
  const command = async args => (await run(cli, args, {
    windowsHide: true, timeout: 90000, encoding: 'utf8', env,
  })).stdout;
  // Use the same saved listener choices as the Operit desktop app.
  await command(['gateway', 'start', '--activate-current']);
  const status = JSON.parse(await command(['cli','--json','extension','moss','inspect']));
  const item = status.connectors.find(row => row.id === 'open-watch-cinema');
  if (!item?.enabled || item.server !== 'open-watch-cinema') {
    throw new Error('当前身份未绑定本机影院。请在 MOSS 扩展中心检查「一起看电影」的本机服务。');
  }
  const health = new URL(`http://127.0.0.1:${port}/api/health`);
  const deadline = Date.now() + 45000;
  while (Date.now() < deadline) {
    const result = JSON.parse(await command(['cli','--json','mcp','show','open-watch-cinema']));
    if (result.runtime.lastError) throw new Error('影院服务启动失败，请检查本机端口和 MCP 日志。');
    if (result.runtime.ready) {
      const res = await fetch(health, { redirect: 'error', signal: AbortSignal.timeout(3000) });
      if (res.ok && res.headers.get('x-open-watch-cinema') === 'open-watch-cinema' &&
          (await res.json()).ok === true) return;
      throw new Error('此端口没有运行兼容的 Open Watch Cinema。');
    }
    await delay(500);
  }
  throw new Error('等待影院启动超时。请在 Operit 检查 MCP 运行状态。');
}

try {
  await prepare(values);
  console.log('影院已就绪。');
} catch (error) {
  if (error.code === 'ENOENT') console.error('没有找到 Operit 程序或身份文件，请检查安装位置。');
  else if (error.cmd) console.error('Operit 网关未能启动影院。请打开 Operit 检查当前身份和 MCP 设置。');
  else console.error(error.message);
  process.exitCode = 1;
}
