import assert from 'node:assert/strict';
import test from 'node:test';
import { host, plain, completedTools as toolRuntime } from './runtime.mjs';

const keys = { GEMINI_API_KEY: 'google-secret', OPENROUTER_API_KEY: 'or-secret', SILICONFLOW_API_KEY: 'sf-secret', QWEN_IMAGE_MODEL: 'qwen-image-plus', OPENAI_API_KEY: 'openai-secret', DASHSCOPE_API_KEY: 'qwen-secret', ZHIPU_API_KEY: 'zhipu-secret', XAI_API_KEY: 'xai-secret', MINIMAX_API_KEY: 'minimax-secret', NANOBANANA_API_KEY: 'nano-secret' };

for (const [provider, responses] of [
  ['openai', [{ data: [{ b64_json: 'aW1hZ2U=' }] }]],
  ['qwen', [{ output: { task_id: 'qwen-job' } }, { output: { task_status: 'RUNNING' } }, { output: { task_status: 'SUCCEEDED', results: [{ url: 'https://images.test/qwen.png' }] } }]],
  ['zhipu', [{ data: [{ url: 'https://images.test/zhipu.png' }] }]],
  ['xai', [{ data: [{ url: 'https://images.test/xai.jpeg' }] }]],
  ['minimax', [{ base_resp: { status_code: 0 }, data: { image_base64: ['aW1hZ2U='] } }]],
  ['nanobanana', [{ code: 0, data: { id: 'nano-job' } }, { code: -22 }, { code: 0, data: { status: 'succeeded', results: [{ url: 'https://images.test/nano.png' }] } }]],
]) {
  test(`${provider} uses the unified public request and VFS asset response`, async () => {
    const io = host(structuredClone(responses), keys), tools = await toolRuntime(io);
    const output = plain(await tools.generate_image({ provider, prompt: '  a quiet garden  ' }));
    assert.equal(output.success, true);
    assert.equal(output.data.provider, provider);
    assert.equal(output.data.prompt, 'a quiet garden');
    assert.equal(output.data.kind, 'image');
    assert.equal(output.data.assets.length, 1);
    assert.equal(io.writes.length, 1);
    assert.match(output.data.assets[0].uri, new RegExp(`^/operitapp/data/plugin_data/space/com.operit.image_workbench/generations/${provider}/`));
    assert.deepEqual(JSON.parse([...io.files.values()][0]), output.data);
    assert.equal(output.data.markdown, `![生成的图片](${io.writes[0].path})`);
    assert.ok(!JSON.stringify(output).includes('-secret'));
    assert.ok(io.requests.every(request => request.headers.Authorization.endsWith('-secret')));
  });
}

test('count, dimensions and boolean controls map to service parameters and retain every output', async () => {
  const io = host([{ output: { task_id: 'batch' } }, { output: { task_status: 'SUCCEEDED', results: [{ url: 'https://images.test/1.png' }, { url: 'https://images.test/2.png' }] } }], keys);
  const output = await (await toolRuntime(io)).generate_image({ provider: 'qwen', prompt: 'garden', count: 2, size: '1024x1024', optimize_prompt: false, watermark: false, negative_prompt: 'text' });
  assert.deepEqual(io.requests[0].body.parameters, { n: 2, size: '1024*1024', prompt_extend: false, watermark: false, negative_prompt: 'text' });
  assert.equal(output.data.assets.length, 2);
  assert.equal(new Set(io.writes.map(file => file.path)).size, 2);
  const mini = host([{ data: { image_base64: ['aQ==', 'aQ=='] } }], keys);
  const result = await (await toolRuntime(mini)).generate_image({ provider: 'minimax', prompt: 'garden', size: '1024x768', count: 2, optimize_prompt: false, watermark: true });
  assert.equal(mini.requests[0].body.width, 1024);
  assert.equal(mini.requests[0].body.height, 768);
  assert.equal(mini.requests[0].body.prompt_optimizer, false);
  assert.equal(mini.requests[0].body.aigc_watermark, true);
  assert.equal(result.data.assets.length, 2);
});

test('reference inputs use the shared field and local uploads require an explicit credential', async () => {
  const env = { ...keys, BEEIMG_API_KEY: 'bee-key' };
  const io = host([{ data: { image_base64: ['aQ=='] } }], env);
  await (await toolRuntime(io)).generate_image({ provider: 'minimax', prompt: 'garden', reference_images: ['https://images.test/reference.png', '/selected/portrait.png'] });
  assert.equal(io.uploads[0].files[0].file_path, '/selected/portrait.png');
  assert.deepEqual(io.requests[0].body.subject_reference.map(item => item.image_file), ['https://images.test/reference.png', 'https://images.test/uploaded.png']);
  const missing = host([], keys), tools = await toolRuntime(missing);
  await assert.rejects(tools.generate_image({ provider: 'minimax', prompt: 'garden', reference_images: ['/selected/portrait.png'] }), /Beeimg/);
  assert.equal(missing.uploads.length, 0);
  assert.equal(missing.requests.length, 0);
});

test('capability validation rejects unsupported options before creating a paid generation', async () => {
  const io = host([], keys), tools = await toolRuntime(io);
  for (const input of [{ provider: 'openai', prompt: 'garden', count: 11 }, { provider: 'qwen', prompt: 'garden', count: 1.5 }, { provider: 'minimax', prompt: 'garden', size: '1024x1024', aspect_ratio: '1:1' }, { provider: 'nanobanana', prompt: 'garden', model: 'nano-banana', resolution: '4K' }]) await assert.rejects(tools.generate_image(input));
  assert.equal(io.requests.length, 0);
});

test('HTTP, malformed JSON, failed tasks and failed file writes propagate without another request', async () => {
  for (const response of [{ httpStatus: 401, error: 'bad credential' }, { raw: '{' }]) {
    const io = host([response], keys);
    await assert.rejects((await toolRuntime(io)).generate_image({ provider: 'openai', prompt: 'garden' }));
    assert.equal(io.requests.length, 1); assert.equal(io.writes.length, 0);
  }
  const failed = host([{ output: { task_id: 'failed' } }, { output: { task_status: 'FAILED' } }], keys);
  await assert.rejects((await toolRuntime(failed)).generate_image({ provider: 'qwen', prompt: 'garden' }), /失败/);
  assert.equal(failed.requests.length, 2);
  const disk = host([{ data: [{ b64_json: 'aQ==' }] }], keys);
  disk.tools.Files.writeBinary = async () => ({ successful: false, details: 'disk full' });
  await assert.rejects((await toolRuntime(disk)).generate_image({ provider: 'openai', prompt: 'garden' }), /disk full/);
});

test('only the selected credential is required and list_methods never returns credentials', async () => {
  const io = host([{ data: [{ b64_json: 'aQ==' }] }], { OPENAI_API_KEY: 'one-secret' });
  const tools = await toolRuntime(io), methods = plain(await tools.list_methods());
  assert.equal(methods.data.length, 9);
  assert.deepEqual(methods.data.filter(item => item.configured).map(item => item.id), ['openai']);
  assert.ok(!JSON.stringify(methods).includes('one-secret'));
  await tools.generate_image({ provider: 'openai', prompt: 'garden' });
  await assert.rejects(tools.generate_image({ provider: 'zhipu', prompt: 'garden' }), /API Key/);
});

test('compatible endpoint configuration produces one canonical URL and supports explicit URL image responses', async () => {
  for (const base of ['https://compatible.test', 'https://compatible.test/v1/', 'https://compatible.test/v1/images/generations']) {
    const io = host([{ data: [{ url: 'https://images.test/result.png' }] }], { ...keys, OPENAI_API_BASE_URL: base });
    await (await toolRuntime(io)).generate_image({ provider: 'openai', prompt: 'garden' });
    assert.equal(io.requests[0].url, 'https://compatible.test/v1/images/generations');
    assert.equal(io.writes[0].url, 'https://images.test/result.png');
  }
});

test('OpenAI responses containing both encodings save base64 without downloading the URL', async () => {
  const io = host([{ data: [{ b64_json: 'aW1hZ2U=', url: 'https://images.test/result.png', revised_prompt: 'a quiet garden' }] }], keys);
  const output = await (await toolRuntime(io)).generate_image({ provider: 'openai', prompt: 'garden' });
  assert.equal(output.success, true);
  assert.equal(output.data.assets.length, 1);
  assert.equal(io.requests.length, 1);
  assert.equal(io.writes.length, 1);
  assert.equal(io.writes[0].data, 'aW1hZ2U=');
  assert.equal(io.writes[0].url, undefined);
  assert.equal(output.data.assets[0].uri, io.writes[0].path);
});

test('OpenAI responses without either encoding fail before writing a file', async () => {
  for (const response of [{}, { data: [] }, { data: [null] }, { data: [{}] }, { data: [{ b64_json: '', url: '' }] }]) {
    const io = host([response], keys);
    await assert.rejects((await toolRuntime(io)).generate_image({ provider: 'openai', prompt: 'garden' }), /b64_json 或 url/);
    assert.equal(io.requests.length, 1);
    assert.equal(io.writes.length, 0);
  }
});

test('xAI video shares assets while keeping image references inside the service request', async () => {
  const io = host([{ request_id: 'video-job' }, { status: 'processing' }, { status: 'done', video: { url: 'https://images.test/output.mp4' } }], keys);
  const output = await (await toolRuntime(io)).generate_video({ provider: 'xai', prompt: 'garden', reference_image: '/selected/reference.png', duration: 6 });
  assert.equal(output.data.kind, 'video');
  assert.match(io.requests[0].body.image.url, /^data:image\/png;base64,/);
  assert.equal(io.requests[0].body.duration, 6);
  assert.equal(io.uploads.length, 0);
  assert.match(output.data.assets[0].uri, /\.mp4$/);
});


test('Gemini sends inline references directly and saves only final images', async () => {
  const io = host([{ candidates: [{ content: { parts: [{ thought: true, inlineData: { data: 'skip' } }, { inlineData: { mimeType: 'image/jpeg', data: 'aQ==' } }] } }] }], keys);
  await (await toolRuntime(io)).generate_image({ provider: 'gemini', prompt: 'garden', aspect_ratio: '3:2', resolution: '2K', reference_images: ['/a.png'] });
  const [req] = io.requests;
  assert.equal(req.url, 'https://generativelanguage.googleapis.com/v1beta/models/gemini-nano-banana-3:generateContent');
  assert.equal(req.headers['x-goog-api-key'], keys.GEMINI_API_KEY);
  assert.equal(req.headers.Authorization, undefined);
  assert.deepEqual(req.body.generationConfig, { responseModalities: ['IMAGE'], imageConfig: { aspectRatio: '3:2', imageSize: '2K' } });
  assert.equal(req.body.contents[0].parts[1].inlineData.mimeType, 'image/png');
  assert.equal(io.uploads.length, 0);
  assert.equal(io.writes.length, 1);
  assert.match(io.writes[0].path, /\.jpeg$/);
});

test('OpenRouter Images and SiliconFlow use their own request and result schemas', async () => {
  const router = host([{ data: [{ media_type: 'image/webp', b64_json: 'aQ==' }] }], keys);
  await (await toolRuntime(router)).generate_image({ provider: 'openrouter', prompt: 'garden', reference_images: ['/a.png'], aspect_ratio: '16:9' });
  assert.equal(router.requests[0].url, 'https://openrouter.ai/api/v1/images');
  assert.match(router.requests[0].body.input_references[0].image_url.url, /^data:image\/png;base64,/);
  assert.equal(router.requests[0].body.aspect_ratio, '16:9');
  assert.equal(router.uploads.length, 0);
  assert.match(router.writes[0].path, /\.webp$/);
  const sf = host([{ images: [{url:'https://example.org/1'}, {url:'https://example.org/2'}] }], keys);
  await (await toolRuntime(sf)).generate_image({ provider:'siliconflow', prompt:'garden', size:'1328x1328', count:2, seed:0 });
  assert.deepEqual(sf.requests[0].body, { model:'Qwen/Qwen-Image', prompt:'garden', image_size:'1328x1328', batch_size:2, seed:0 });
  assert.equal(sf.writes.length, 2);
});

test('Qwen 2 uses a synchronous multimodal request without polling', async () => {
  const io = host([{output:{choices:[{message:{content:[{image:'https://example.org/garden.png'}]}}]}}], {DASHSCOPE_API_KEY:'key'});
  await (await toolRuntime(io)).generate_image({ provider:'qwen', prompt:'garden', size:'2048x2048' });
  assert.equal(io.requests.length, 1);
  assert.match(io.requests[0].url, /multimodal-generation\/generation$/);
  assert.deepEqual(io.requests[0].body.input, {messages:[{role:'user', content:[{text:'garden'}]}]});
  assert.equal(io.requests[0].body.parameters.size, '2048*2048');
  assert.equal(io.writes.length, 1);
});

test('OpenAI and Grok Imagine retain batch results and send native quality options', async () => {
  for (const provider of ['openai','xai']) {
    const io = host([{data:[{url:'https://example.org/1'}, {url:'https://example.org/2'}]}], keys);
    await (await toolRuntime(io)).generate_image({ provider, prompt:'garden', count:2, quality:'medium', ...(provider==='xai' ? {aspect_ratio:'16:9',resolution:'2K'} : {}) });
    const body = io.requests[0].body;
    assert.equal(body.n, 2);
    assert.equal(body.quality, 'medium');
    if (provider === 'xai') { assert.equal(body.resolution, '2k'); assert.equal(body.aspect_ratio, '16:9'); }
    assert.equal(io.writes.length, 2);
  }
});
