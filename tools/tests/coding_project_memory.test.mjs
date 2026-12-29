import assert from 'node:assert/strict';
import test from 'node:test';
import { createDiskHarness } from '../../plugins/packages/buildin/character_cards/tests/disk-files.mjs';
import { loadModule } from '../../plugins/packages/buildin/character_cards/tests/runtime.mjs';

// Execute the real finalize hooks and tool wrappers against disk-backed plugin storage.
async function project(t) {
  const disk = await createDiskHarness(t);
  const state = { memoryEnabled: true, bindings: {}, jobs: [], prompt: '' };
  const handlers = new Map();
  let chat = 'first';
  const globals = {
    ...disk.globals,
    getChatId: () => chat,
    PluginConfig: { async use() { return state; }, async flush() {} },
    ToolPkg: { ...disk.globals.ToolPkg, ipc: {
      on(name, handler) { handlers.set(name, handler); },
      call(name, args) { return handlers.get(name)(args); },
    }},
  };
  function restart() {
    const main = loadModule('../coding_suite/src/main.ts', globals);
    const tools = loadModule('../coding_suite/src/tools.ts', globals);
    async function send(rawInput, { id = 'first', path = disk.directory, system = 'base', history = [], estimate = false } = {}) {
      chat = id;
      const eventPayload = { stage: 'before_send_to_model', promptFunctionType: 'CHAT', chatId: id,
        metadata: {workspacePath: path}, rawInput, preparedHistory: [{kind:'SYSTEM', content:system}, ...history] };
      const result = await (estimate ? main.onCodingEstimate : main.onCodingBinding)({eventPayload});
      return result?.preparedHistory[0].content ?? system;
    }
    return { send, tools };
  }
  const session = restart();
  await session.send('开始');
  return { ...session, state, restart, disk };
}

const build = {title:'一键打包', category:'构建', kind:'workflow', when_to_use:'生成 APK 时',
  summary:'使用项目脚本', content:'在 Android 原生 Shell 用 Root 权限执行 sh 编译.sh，不能在 chroot 中执行。'};

test('build environment and script survive compaction, restart, chat changes and edits', async t => {
  const { tools, restart, state } = await project(t);
  const saved = await tools.write_memory(build);
  assert.equal(saved.action, 'created');
  const next = restart();
  const request = await next.send('编译', {id:'second'});
  assert.match(request, /Android 原生 Shell 用 Root 权限执行 sh 编译.sh/);
  assert.match(request, /不能在 chroot 中执行/);
  assert.equal(await next.send('编译', {estimate:true}), request);
  assert.doesNotMatch(await next.send('修改设置页'), /sh 编译.sh/);
  assert.equal((await next.tools.search_memory({query:'build'})).items[0].id, saved.id);
  const edit = {id:saved.id, expected_version:1, content:'Android Shell Root 下执行 sh release.sh'};
  const changed = await next.tools.write_memory(edit);
  assert.equal(changed.version, 2);
  assert.equal((await next.tools.write_memory({...edit, expected_version:2})).action, 'unchanged');
  await assert.rejects(next.tools.write_memory(edit), /VERSION_CONFLICT/);
  const refreshed = await next.send('打包', {system:request});
  assert.doesNotMatch(refreshed, /sh 编译.sh/);
  assert.match(refreshed, /sh release.sh/);
  assert.equal(refreshed.match(/<coding_project_memory_index>/g).length, 1);
  assert.doesNotMatch(await next.send('编译', {id:'elsewhere',path:'/other'}), /release.sh/);
  await next.send('编译');
  assert.equal((await next.tools.read_memory({id:saved.id})).whenToUse, build.when_to_use);
  await next.tools.delete_memory({id:saved.id, expected_version:2});
  assert.doesNotMatch(await next.send('编译', {system:refreshed}), /release.sh/);
  state.memoryEnabled = false;
  assert.equal(await next.send('编译', {system:refreshed}), 'base');
});

test('one-off edits stay out, credential references are recalled without storing token values', async t => {
  const { tools, send } = await project(t);
  const change = {title:'调整图标',kind:'preference',category:'界面',when_to_use:'修改界面时',content:'把镜像往右对齐'};
  assert.equal((await tools.write_memory(change)).action, 'skipped');
  const auth = {title:'GitHub 鉴权',category:'发布',kind:'fact',when_to_use:'推送代码时',summary:'凭据位置',content:'从环境变量 GH_TOKEN 读取，不输出内容。'};
  await assert.rejects(tools.write_memory({...auth,content:'ghp_'+'a'.repeat(36)}), /密钥/);
  assert.equal((await tools.write_memory(auth)).action, 'created');
  assert.equal((await tools.write_memory(auth)).action, 'duplicate');
  await tools.write_memory({title:'字体规则',content:'FontChoice.default',category:'界面',kind:'decision',importance:1,when_to_use:'调整字体时'});
  const system = await send('推送到 GitHub');
  assert.match(system, /GH_TOKEN/);
  assert.doesNotMatch(system, /右对齐|FontChoice/);
  assert.match(await send('继续任务',{history:[{kind:'SUMMARY',content:'待推送到 GitHub'}]}), /GH_TOKEN/);
  assert.doesNotMatch(await send('优化图片显示'), /GH_TOKEN|FontChoice/);
});

test('older records with generic metadata still surface native build instructions', async t => {
  const { tools, send, disk } = await project(t);
  const old = await tools.write_memory(build);
  const db = await disk.storage.objects.open({path:disk.directory+'/coding-memory.sqlite'});
  const owner = 'workspace:' + encodeURIComponent(disk.directory);
  const changes = [];
  for (const [collection,key] of [['coding_memories',owner+'/'+old.id],['coding_memory_indexes',owner]]) {
    const row = await db.collection(collection).get(key);
    const entry = row.value.record ?? row.value.items[0];
    delete entry.whenToUse;
    Object.assign(entry, {category:'项目', title:'执行约定', summary:'已确认'});
    changes.push({op:'put',collection,key,expectedVersion:row.version,value:row.value});
  }
  await db.commit(changes);
  assert.match(await send('构建'), /Android 原生 Shell 用 Root/);
});

test('project facts follow the task and clear when the conversation loses its workspace', async t => {
  const { tools, send } = await project(t);
  const fact = {title:'字体配置',category:'代码/设置',kind:'fact',when_to_use:'修改字体选项时',
    summary:'偏好设置入口',content:'入口位于 FontChoice.kt 的 defaultFont 函数'};
  await tools.write_memory(fact);
  const system = await send('修改字体选项');
  assert.match(system, /defaultFont/);
  assert.doesNotMatch(system, /chroot|Root|Android Shell/);
  assert.doesNotMatch(await send('修复滚动',{system}), /defaultFont/);
  assert.equal(await send('修改字体选项',{system,path:null}), 'base');
});
