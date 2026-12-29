import assert from 'node:assert/strict';
import test from 'node:test';
import { host, plain, screen, toolRuntime, workerRuntime } from './runtime.mjs';

/** Finds a native action by its direct text or composed label. */
function button(page, text) {
  return page.nodes().find(node => ['Button', 'OutlinedButton', 'TextButton'].includes(node.type) && (node.props.text === text || [...node.children, ...Object.values(node.slots).flat()].some(child => child.props.text === text)));
}

/** Sends a controlled text edit through the actual compiled input callback. */
async function edit(page, label, value) {
  const node = page.nodes().find(node => node.type === 'TextField' && (node.props.label === label || node.props.key === label));
  assert.ok(node, `Missing field: ${label}`);
  await page.dispatch(node, 'onValueChange', value);
}

/** Looks up a registered provider or model row. */
function row(page, key) { return page.nodes().find(node => node.type === 'Row' && node.props.key === key); }

/** Opens model management from the composer. */
async function settings(page) { await page.dispatch(page.nodes().find(node => node.type === 'IconButton' && node.props.tooltip)); }

test('provider drafts and manual model IDs stay separate from the current chat default', async () => {
  const io = host([], { IMAGE_PROVIDER: 'openai', OPENAI_API_KEY: 'configured', OPENAI_IMAGE_MODEL: 'my-model' });
  const page = await screen(io, { 'viewport-width': 1080 });
  await settings(page);
  assert.equal(page.nodes().filter(node => node.type === 'Row' && node.props.key?.startsWith('provider-')).length, 9);
  await page.dispatch(button(page, '添加模型'));
  await edit(page, 'model-query', 'custom-openai-model');
  await page.dispatch(button(page, '添加此 ID'));
  await page.dispatch(row(page, 'provider-minimax'));
  assert.ok(row(page, 'model-image-01'));
  assert.ok(page.nodes().some(node => node.props.text?.includes('本地参考图会上传到 Beeimg')));
  await page.dispatch(row(page, 'provider-openai'));
  assert.ok(row(page, 'model-custom-openai-model'));
  await page.dispatch(button(page, '保存并使用'));
  assert.equal(io.environment.OPENAI_IMAGE_MODEL, 'my-model');
  assert.equal(page.nodes().find(node => node.type === 'DropdownMenu').props.text, 'custom-openai-model');
  const reopened = await screen(io);
  assert.equal(reopened.nodes().find(node => node.type === 'DropdownMenu').props.text, 'custom-openai-model');
  await reopened.dispatch(reopened.nodes().find(node => node.type === 'DropdownMenu'), 'onClick', 0);
  assert.equal(reopened.nodes().find(node => node.type === 'DropdownMenu').props.text, 'my-model');
  assert.equal(io.requests.length, 0);
  assert.equal(page.fixture.errors.length, 0);
});

test('fetch and search use the draft endpoint and require explicit save for chat', async () => {
  const io = host([{data:[{id:'vendor/a'}, {id:'vendor/b'}, {id:'vendor/b'}]}], {IMAGE_PROVIDER:'openai', OPENAI_API_KEY:'saved'});
  const page = await screen(io);
  await settings(page);
  await page.dispatch(row(page, 'provider-openrouter'));
  await edit(page, 'openrouter-endpoint', 'https://images.test/api/v1');
  await edit(page, 'openrouter-key', 'new-key');
  await page.dispatch(button(page, '添加模型'));
  await page.dispatch(button(page, '拉取模型'));
  assert.equal(io.requests[0].url, 'https://images.test/api/v1/images/models');
  assert.equal(io.requests[0].headers.Authorization, 'Bearer new-key');
  assert.equal(io.requests[0].method, 'GET');
  await edit(page, 'model-query', 'vendor/b');
  assert.equal(row(page, 'model-vendor/a'), undefined);
  await page.dispatch(row(page, 'model-vendor/b'));
  assert.equal(io.environment.IMAGE_PROVIDER, 'openai');
  await page.dispatch(button(page, '保存并设为默认'));
  assert.equal(io.environment.IMAGE_PROVIDER, 'openrouter');
  assert.equal(io.environment.OPENROUTER_IMAGE_MODEL, 'vendor/b');
  assert.equal(io.environment.OPENAI_API_KEY, 'saved');
  assert.equal(io.requests.length, 1);
});

test('workbench uses the real unified tool service and renders its saved VFS image', async () => {
  const io = host([{ data: [{ b64_json: 'aQ==' }] }], { OPENAI_API_KEY: 'configured' });
  const tools = await toolRuntime(io), calls = [];
  const page = await screen(io, {}, async (name, input) => {
    calls.push({ name, input: plain(input) });
    assert.equal(name, 'image_workbench:generate_image');
    return tools.generate_image(input);
  });
  await edit(page, 'prompt', 'a garden');
  await page.dispatch(button(page, '开始生图'));
  assert.equal(io.requests.length, 0);
  await (await workerRuntime(io)).runGenerationQueue();
  await page.settle();
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0].input, { provider: 'openai', prompt: 'a garden', model: 'gpt-image-2' });
  assert.ok(page.nodes().some(node => node.type === 'Image' && node.props.uri === io.writes[0].path));
  await page.dispatch(button(page, '复制结果引用'));
  assert.equal(io.clipboard[0], `![生成的图片](${io.writes[0].path})`);
  assert.equal(page.fixture.errors.length, 0);
});

test('settings write the unified namespace and generation failures remain visible without an image', async () => {
  const io = host([]), page = await screen(io, {}, async () => { throw new Error('service rejected this request'); });
  await page.dispatch(row(page, 'provider-openai'));
  const secret = page.nodes().find(node => node.type === 'TextField' && node.props.label === 'OpenAI API Key');
  assert.equal(secret.props.isPassword, true);
  await edit(page, 'OpenAI API Key', 'saved-key');
  await page.dispatch(button(page, '保存并设为默认'));
  assert.equal(io.environment.IMAGE_PROVIDER, 'openai');
  assert.equal(io.environment.OPENAI_API_KEY, 'saved-key');
  await edit(page, 'prompt', 'a garden');
  await page.dispatch(button(page, '开始生图'));
  assert.ok(page.nodes().some(node => node.props.text?.endsWith('service rejected this request')));
  assert.equal(page.nodes().some(node => node.type === 'Image' || node.type === 'Markdown'), false);
});

test('xAI video controls invoke the video tool and switching providers restores image mode', async () => {
  const io = host([], { XAI_API_KEY: 'configured', OPENAI_API_KEY: 'configured' }), calls = [];
  const page = await screen(io, {}, async (name, input) => { calls.push({ name, input: plain(input) }); throw new Error('video fixture'); });
  await page.dispatch(page.nodes().find(node => node.type === 'DropdownMenu'), 'onClick', 1);
  await page.dispatch(button(page, '生成视频'));
  await edit(page, 'prompt', 'a garden');
  await edit(page, '视频时长（秒）', '6');
  await page.dispatch(button(page, '开始生成视频'));
  assert.equal(calls[0].name, 'image_workbench:generate_video');
  assert.equal(calls[0].input.duration, 6);
  await page.dispatch(button(page, '生成图片'));
  await page.dispatch(page.nodes().find(node => node.type === 'DropdownMenu'), 'onClick', 0);
  assert.ok(button(page, '开始生图'));
  assert.equal(page.nodes().some(node => node.type === 'TextField' && node.props.label === '视频时长（秒）'), false);
});

test('workbench renders English labels when the host language is not Chinese', async () => {
  const io = host([], { OPENAI_API_KEY: 'configured' }), page = await screen(io, {}, undefined, 'en');
  assert.ok(page.nodes().some(node => node.props.text === 'Image Workbench'));
  await settings(page);
  for (const title of ['OpenAI', 'Qwen', 'Zhipu', 'xAI / Grok', 'MiniMax', 'Nano Banana', 'SiliconFlow', 'OpenRouter', 'Google Gemini']) assert.ok(page.nodes().some(node => node.props.text === title), title);
  await page.dispatch(row(page, 'provider-minimax'));
  assert.ok(page.nodes().some(node => node.props.text?.includes('Local reference images are uploaded to Beeimg')));
  await page.dispatch(button(page, 'Close'));
  await edit(page, 'prompt', 'a garden');
  await page.dispatch(button(page, 'More options'));
  assert.ok(page.nodes().some(node => node.type === 'DropdownMenu' && node.props.label === 'Quality'));
  assert.ok(button(page, 'Generate image'));
  assert.equal(page.fixture.errors.length, 0);
});
