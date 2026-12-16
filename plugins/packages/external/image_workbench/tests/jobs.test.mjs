import assert from 'node:assert/strict';
import test from 'node:test';
import { host, screen, toolRuntime, workerRuntime } from './runtime.mjs';

const env = { OPENAI_API_KEY: 'test-key', IMAGE_PROVIDER: 'openai' };
const response = { data: [{ b64_json: 'aQ==' }] };

test('submission returns durable XML before HTTP and bounded waits never resubmit work', async () => {
  const io = host([response], env), tools = await toolRuntime(io);
  const ticket = (await tools.generate_image({ prompt: 'lake', size: '1536x1024' })).data;
  assert.equal(ticket.status, 'queued');
  assert.equal(ticket.ratio, 1.5);
  assert.equal(ticket.xml, `<image-workbench id="${ticket.id}"></image-workbench>`);
  assert.equal(io.requests.length, 0);
  const waiting = (await tools.wait_generation({ id: ticket.id, timeout_ms: 1000 })).data;
  assert.equal(waiting.id, ticket.id);
  assert.equal(waiting.status, 'queued');
  assert.equal(io.requests.length, 0);
  await (await workerRuntime(io)).runGenerationQueue();
  for (let count = 0; count < 3; count++) {
    const completed = (await tools.wait_generation({ id: ticket.id, timeout_ms: 0 })).data;
    assert.equal(completed.status, 'completed');
    assert.equal(completed.result.prompt, 'lake');
    assert.equal(completed.xml, ticket.xml);
  }
  assert.equal(io.requests.length, 1);
});

test('overlapping native workers cannot double-charge and disposal does not own task lifetime', async () => {
  const io = host([response], env), tools = await toolRuntime(io);
  const job = (await tools.generate_image({ prompt: 'lake' })).data;
  const page = await screen(io, { chatId: 'chat', taskId: job.id }, undefined, 'zh-CN', 'chat');
  const first = await workerRuntime(io), second = await workerRuntime(io);
  const outcomes = await Promise.allSettled([first.runGenerationQueue(), second.runGenerationQueue()]);
  assert.ok(outcomes.some(outcome => outcome.status === 'fulfilled'));
  assert.equal(io.requests.length, 1);
  await page.settle();
  assert.ok(page.nodes().some(node => node.type === 'Image'));
  assert.equal(io.timers.size, 0);
  await first.runGenerationQueue();
  assert.equal(io.requests.length, 1);
});

test('provider failure is a terminal job state and refreshing XML does not retry it', async () => {
  const io = host([{ httpStatus: 503 }], env), tools = await toolRuntime(io), worker = await workerRuntime(io);
  const job = (await tools.generate_image({ prompt: 'lake' })).data;
  await worker.runGenerationQueue();
  const status = (await tools.get_generation({ id: job.id })).data;
  assert.equal(status.status, 'failed');
  assert.match(status.error, /503/);
  const page = await screen(io, { chatId: 'chat', taskId: job.id }, undefined, 'zh-CN', 'chat');
  await page.dispatch(page.nodes().find(node => node.props.text === '刷新'));
  assert.ok(page.nodes().some(node => node.props.text?.includes('503')));
  await worker.runGenerationQueue();
  assert.equal(io.requests.length, 1);
  assert.equal(io.files.size, 0);
});

test('interrupted local claims fail explicitly without replaying a paid request', async () => {
  const io = host([], env), tools = await toolRuntime(io), worker = await workerRuntime(io);
  const job = (await tools.generate_image({ prompt: 'lake' })).data;
  const database = await io.storage.open({ path: '/operitapp/data/plugin_data/local/com.operit.image_workbench/generation-queue.sqlite' });
  const queued = await database.collection('queue').get(job.id);
  await database.collection('worker').put('active', queued.value);
  await database.collection('queue').remove(job.id);
  await worker.recoverGeneration();
  assert.equal((await tools.get_generation({ id: job.id })).data.status, 'failed');
  await worker.runGenerationQueue();
  assert.equal(io.requests.length, 0);
});

test('an explicit wait observes completion while the independent worker is running', async () => {
  const io = host([response], env), tools = await toolRuntime(io), worker = await workerRuntime(io);
  const job = (await tools.generate_image({ prompt: 'lake' })).data;
  let started = false;
  const sleep = io.tools.System.sleep;
  io.tools.System.sleep = async duration => {
    if (!started) { started = true; await worker.runGenerationQueue(); }
    await sleep(duration);
  };
  const completed = (await tools.wait_generation({ id: job.id, timeout_ms: 5000 })).data;
  assert.equal(completed.status, 'completed');
  assert.equal(io.requests.length, 1);
  for (const timeout_ms of [-1, 0.5, 120001, '1']) await assert.rejects(tools.wait_generation({ id: job.id, timeout_ms }));
  await assert.rejects(tools.get_generation({ id: '../secret' }));
});

test('the night sky keeps its centered estimate and gives way to the image in the same frame', async () => {
  for (const size of ['1536x1024', '1024x1536', '1024x1024', '1792x768']) {
    const io = host([response], env), tools = await toolRuntime(io);
    const job = (await tools.generate_image({ prompt: 'lake', size })).data;
    const page = await screen(io, { chatId: 'chat', taskId: job.id }, undefined, 'zh-CN', 'chat');
    const thumbnail = page.nodes().find(node => node.props.key === 'image-loading-thumbnail').props;
    const geometry = thumbnail.modifier.__modifierOps;
    assert.deepEqual(JSON.parse(JSON.stringify(geometry.map(item => item.args))), [[0, 240], [0, 140], [job.ratio], [{ cornerRadius: 8 }]]);
    assert.equal(thumbnail.contentAlignment, 'center');
    const sky = () => page.nodes().find(node => node.type === 'Svg')?.props.source;
    const stars = () => page.nodes().find(node => node.type === 'Canvas')?.props.commands;
    const background = sky(), initial = stars();
    const [, width, height] = background.match(/viewBox="0 0 ([\d.]+) ([\d.]+)"/);
    assert.ok(Math.abs(width / height - job.ratio) < 1e-6);
    assert.ok(initial.length > 0);
    io.tick(41000); await page.settle();
    assert.equal(sky(), background);
    assert.notDeepEqual(stars(), initial);
    assert.ok(page.nodes().some(node => node.props.text === '61%'));
    assert.ok(page.nodes().some(node => node.props.message === '预计 61%'));
    assert.ok(page.nodes().some(node => node.props.text === '正在绘制'));
    await (await workerRuntime(io)).runGenerationQueue(); await page.settle();
    assert.equal(page.nodes().some(node => node.props.key === 'image-loading-thumbnail'), false);
    const rendered = page.nodes().filter(node => node.type === 'Image');
    assert.equal(rendered.length, 1);
    assert.equal(rendered[0].props.fillMaxWidth, undefined);
    assert.equal(rendered[0].props.fillMaxSize, undefined);
    const operations = rendered[0].props.modifier.__modifierOps;
    assert.deepEqual(operations.slice(0, -1), geometry);
    assert.equal(rendered[0].props.contentScale, 'crop');
    assert.equal(io.timers.size, 0);
    assert.equal(stars(), undefined);
    assert.equal(sky(), undefined);
    assert.equal(page.nodes().some(node => node.type === 'Surface' || node.type === 'Markdown'), false);
  }
});

test('unsized edits reserve source geometry and explicit sizes override it without inspecting the image', async () => {
  const io = host([], env), tools = await toolRuntime(io);
  const edit = { image: '/landscape.png', prompt: 'lake' };
  assert.equal((await tools.edit_image(edit)).data.ratio, 320 / 180);
  io.globals.Jimp.read = async () => { throw new Error('unexpected decode'); };
  assert.equal((await tools.edit_image({ ...edit, size: '1024x1536' })).data.ratio, 2 / 3);
  assert.equal(io.uploads.length, 0);
});

test('aspect-only tasks render their ratio from the first observed frame', async () => {
  const io = host([], { MINIMAX_API_KEY: 'configured' }), tools = await toolRuntime(io);
  const request = { provider: 'minimax', prompt: 'lake', aspect_ratio: '16:9' };
  const job = (await tools.generate_image(request)).data;
  assert.equal(job.ratio, 16 / 9);
  const page = await screen(io, { chatId: 'chat', taskId: job.id }, undefined, 'zh-CN', 'chat');
  const loading = page.nodes().find(node => node.props.key === 'image-loading-thumbnail');
  assert.equal(loading.props.modifier.__modifierOps.find(op => op.name === 'aspectRatio').args[0], 16 / 9);
  await assert.rejects(tools.generate_image({ ...request, aspect_ratio: '16:9:1' }));
});
