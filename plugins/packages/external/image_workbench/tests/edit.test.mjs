import assert from 'node:assert/strict';
import test from 'node:test';
import { inflateSync } from 'node:zlib';
import { host, screen, completedTools as toolRuntime, toolRuntime as submitTools, workerRuntime } from './runtime.mjs';

const env = { OPENAI_API_KEY: 'test-key', OPENAI_IMAGE_MODEL: 'studio', IMAGE_PROVIDER: 'openai' };
const response = { data: [{ b64_json: 'aQ==' }] };

/** Locates a native control by its caption. */
function caption(page, text) { return page.nodes().find(node => node.props.text === text); }

/** Reads the alpha plane independently of the plugin encoder. */
function maskPixels(base64) {
  const buffer = Buffer.from(base64, 'base64'), chunks = [];
  assert.equal(buffer.toString('hex', 0, 8), '89504e470d0a1a0a');
  const width = buffer.readUInt32BE(16), height = buffer.readUInt32BE(20);
  assert.equal(buffer[25], 4);
  for (let index = 8; index < buffer.length;) {
    const length = buffer.readUInt32BE(index);
    if (buffer.toString('ascii', index + 4, index + 8) === 'IDAT') chunks.push(buffer.subarray(index + 8, index + 8 + length));
    index += 12 + length;
  }
  const pixels = inflateSync(Buffer.concat(chunks));
  assert.equal(pixels.length, (width * 2 + 1) * height);
  return { width, height, alpha: (column, row) => pixels[row * (2 * width + 1) + column * 2 + 2] };
}

test('saved service and model apply to generation and direct edits without third-party uploads', async () => {
  const io = host([response, response, response], { ...env, OPENAI_API_BASE_URL: 'https://images.test/api/v1/images/generations/' });
  const tools = await toolRuntime(io);
  const original = await tools.generate_image({ prompt: 'sea' });
  assert.deepEqual(io.requests[0].body, { model: 'studio', prompt: 'sea' });
  const image = original.data.assets[0].uri, mask = '/operitapp/mask.png';
  const edited = await tools.edit_image({ image, mask, prompt: 'boat', size: '1024x1024' });
  assert.notEqual(edited.data.assets[0].uri, image);
  assert.equal(edited.data.source, image);
  assert.equal(io.uploads[0].url, 'https://images.test/api/v1/images/edits');
  assert.equal(io.uploads[0].headers.Authorization, 'Bearer test-key');
  assert.deepEqual(io.uploads[0].form_data, { model: 'studio', prompt: 'boat', size: '1024x1024' });
  assert.deepEqual(io.uploads[0].files.map(file => [file.field_name, file.file_path]), [['image', image], ['mask', mask]]);
  await tools.edit_image({ image, prompt: 'night' });
  assert.equal(io.uploads[1].files.length, 1);
  assert.equal(io.files.size, 3);
  const page = await screen(io);
  await page.dispatch(caption(page, '作品库'));
  assert.equal(page.nodes().filter(node => node.type === 'Image').length, 3);
  assert.equal(io.requests.length, 1);
});

test('invalid inputs and failed multipart requests never create a gallery version', async () => {
  const io = host([{ httpStatus: 400 }], env), tools = await toolRuntime(io);
  for (const image of ['', 'https://elsewhere.test/input.png', '/a.txt']) await assert.rejects(tools.edit_image({ image, prompt: 'test' }));
  await assert.rejects(tools.edit_image({ image: '/input.png', mask: '/mask.jpg', prompt: 'test' }));
  assert.equal(io.uploads.length, 0);
  await assert.rejects(tools.edit_image({ image: '/input.png', prompt: 'test' }), /400/);
  assert.equal(io.uploads.length, 1);
  assert.equal(io.files.size, 0);
});

test('live XML state becomes a clickable result; multiple lassos map through letterboxing into a real PNG and the owning chat', async () => {
  const io = host([response], env);
  const submitted = await (await submitTools(io)).generate_image({ prompt: 'garden' });
  const page = await screen(io, { chatId: 'original-chat', taskId: submitted.data.id }, undefined, 'zh-CN', 'chat');
  io.tick(1200000); await page.settle();
  assert.ok(caption(page, '96%'));
  assert.ok(caption(page, '正在绘制'));
  assert.equal(io.requests.length, 0);
  await (await workerRuntime(io)).runGenerationQueue();
  await page.settle();
  assert.equal(io.timers.size, 0);
  const image = page.nodes().find(node => node.type === 'Image');
  assert.ok(caption(page, '点击图片圈选修改'));
  const tap = image.props.modifier.__modifierOps.find(operation => operation.name === 'clickable').args[0];
  await page.dispatch({ props: { onClick: tap } });
  const canvas = () => page.nodes().find(node => node.type === 'Canvas');
  await page.dispatch(canvas(), 'onSizeChanged', { width: 320, height: 320 });
  /** Dispatches the same drag lifecycle as the native gesture region. */
  async function lasso(left, top) {
    const props = canvas().props.modifier.__modifierOps[0].args[0];
    await page.dispatch({ props }, 'onDragStart', { x: left, y: top });
    for (const [horizontal, vertical] of [[40, 0], [40, 40], [0, 40]]) await page.dispatch({ props }, 'onDrag', { x: left + horizontal, y: top + vertical });
    await page.dispatch({ props }, 'onDragEnd');
  }
  await lasso(0, 10);
  assert.equal(canvas().props.commands.length, 0);
  await lasso(20, 80); await lasso(80, 90);
  await page.dispatch(caption(page, '撤销'));
  await lasso(140, 150);
  await page.dispatch(page.nodes().find(node => node.props.label === '想怎么改？'), 'onValueChange', '添加一条船');
  await page.dispatch(caption(page, '发给 AI 修改 · 已圈选 2 处'));
  assert.equal(io.messages.length, 1);
  const sent = io.messages[0];
  assert.equal(sent.chatId, 'original-chat');
  assert.equal(sent.input.text, '添加一条船');
  assert.deepEqual(sent.input.attachments.map(file => file.vfsPath), [io.writes[0].path, io.writes[1].path]);
  assert.match(sent.input.attachments[0].content, /image_workbench:edit_image/);
  assert.match(sent.input.attachments[1].content, /mask/);
  const mask = maskPixels(io.writes[1].data);
  assert.deepEqual([mask.width, mask.height], [320, 180]);
  assert.deepEqual([mask.alpha(30, 20), mask.alpha(90, 30), mask.alpha(150, 90), mask.alpha(319, 179)], [0, 255, 0, 255]);
  assert.equal(io.uploads.length, 0);
  assert.equal(page.fixture.errors.length, 0);
});

test('blocked chat submission preserves the edit draft and the original without enqueueing another request', async () => {
  const io = host([response], env), tools = await submitTools(io);
  const job = (await tools.generate_image({ prompt: 'garden' })).data;
  await (await workerRuntime(io)).runGenerationQueue();
  const page = await screen(io, { chatId: 'original-chat', taskId: job.id }, undefined, 'zh-CN', 'chat');
  const image = page.nodes().find(node => node.type === 'Image');
  await page.dispatch({ props: { onClick: image.props.modifier.__modifierOps.find(operation => operation.name === 'clickable').args[0] } });
  await page.dispatch(page.nodes().find(node => node.props.label === '想怎么改？'), 'onValueChange', '添加一条船');
  io.tools.Chat.sendMessage = async () => ({ outcome: { type: 'blocked', message: '当前对话正在处理中' } });
  await page.dispatch(caption(page, '发给 AI 修改 · 整张图'));
  assert.ok(page.nodes().some(node => node.props.text?.endsWith('当前对话正在处理中')));
  assert.equal(page.nodes().find(node => node.props.label === '想怎么改？').props.value, '添加一条船');
  assert.equal(page.nodes().filter(node => node.type === 'Dialog').length, 1);
  assert.equal(io.requests.length, 1);
  assert.equal(io.uploads.length, 0);
});
