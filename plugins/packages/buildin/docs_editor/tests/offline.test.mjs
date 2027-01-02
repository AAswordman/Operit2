import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { test } from 'node:test';
import { createContext, runInContext, runInNewContext } from 'node:vm';
import { readSdkScript, wrapComposeScript } from '../../../../tools/compose_scripts.mjs';
import { composeStreamFixture } from '../../../../../tools/tests/support/compose_stream_fixture.mjs';
import { unzipSync, strFromU8 } from 'fflate';

const dependencies = process.env.OFFICE_TEST_NODE_MODULES;
const require = dependencies ? createRequire(join(dependencies, 'office-test.cjs')) : null;
const root = new URL('../dist/web/', import.meta.url);
const files = new Map([['/', ['index.html', 'text/html']], ['/app.js', ['app.js', 'application/javascript']], ['/app.css', ['app.css', 'text/css']], ['/pdfium.wasm', ['pdfium.wasm', 'application/wasm']]]);
/** Resolves exactly the format-specific resource served by the editor bridge. */
function asset(name, format) { return name.replace(/^app\./, `${format}.`); }
const CryptoJS = { binary: {
  md5: encoded => createHash('md5').update(Buffer.from(encoded, 'base64')).digest('hex'),
  randomHex: length => randomBytes(length).toString('hex'),
} };
const routeSource = await readFile(new URL('../../../../../core/crates/plugin/sdk/src/js_sdk/toolpkg_route_runtime.js', import.meta.url), 'utf8');
const paragraph = 'Replace this exact sentence.';

async function fixtures() {
  const { Document, Packer, Paragraph, Header, Footer, ImageRun, TextRun, HeadingLevel, PageBreak } = require('docx');
  const PptxGen = require('pptxgenjs');
  const { PDFDocument } = require('pdf-lib');
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aM1sAAAAASUVORK5CYII=', 'base64');
  const word = new Document({ sections: [{
    headers: { default: new Header({ children: [new Paragraph('Test header')] }) },
    footers: { default: new Footer({ children: [new Paragraph('Test footer')] }) },
    children: [new Paragraph({ text: 'Test title', heading: HeadingLevel.HEADING_1 }),
      new Paragraph({ children: [new TextRun({ text: paragraph, bold: true })] }),
      new Paragraph({ children: [new ImageRun({ type: 'png', data: png, transformation: { width: 20, height: 20 } })] }),
      ...Array.from({ length: 39 }, (_, index) =>
        new Paragraph({ children: [new PageBreak(), new TextRun(`Fixture page ${index + 2}.`)] }))],
  }] });
  const deck = new PptxGen();
  deck.addSlide().addText('Slide body', { x: 1, y: 1, w: 4, h: 1 });
  const pdf = await PDFDocument.create();
  const pdfPage = pdf.addPage();
  pdfPage.drawText('PDF body', { x: 60, y: 700 });
  pdf.getForm().createTextField('reviewer').addToPage(pdfPage, { x: 60, y: 650, width: 200, height: 26 });
  return { docx: await Packer.toBuffer(word), pptx: Buffer.from(await deck.write({ outputType: 'arraybuffer' })), pdf: Buffer.from(await pdf.save()) };
}

test('bundled Office tool metadata and registered resources', async () => {
  const archive = unzipSync(await readFile(new URL('../dist/docs_editor.toolpkg', import.meta.url)));
  const manifest = JSON.parse(strFromU8(archive['manifest.json']));
  for (const resource of manifest.resources) assert.ok(archive[resource.path]?.length, resource.key);
  const metadata = strFromU8(archive['dist/tools.js']).match(/\/\* METADATA\s*([\s\S]*?)\*\//);
  const tools = JSON.parse(metadata[1]);
  assert.equal(tools.enabled_by_default, true);
  assert.deepEqual(tools.tools.map(t => t.name), ['list', 'read', 'replace', 'edit', 'script', 'save']);
  const load = (file, globals = {}) => {
    const module = { exports: {} };
    runInNewContext(strFromU8(archive[file]), { module, ...globals });
    return module.exports;
  };
  const command = load('dist/tools.js', {
    getChatId: () => 'chat',
    ToolPkg: { ipc: { call: (channel, request) => structuredClone({ channel, request }) } },
  }).script({ id: 'document', revision: 0, code: 'return 1;' });
  assert.deepEqual(command, { channel: 'office.registry', request: {
    kind: 'command', chatId: 'chat', id: 'document', command: { kind: 'script', revision: 0, script: 'return 1;' },
  } });
  const screen = load('dist/screen.ui.js');
  const navigation = [];
  let compose, intercept, registry;
  const main = load('dist/main.js', {
    require: path => {
      assert.equal(path, './screen.ui.js');
      return screen;
    },
    ToolPkg: {
      ipc: {
        on(name, handler) { if (name === 'office.registry') registry = handler; },
        call: (name, request) => { assert.equal(name, 'office.registry'); return registry(request); },
      }, route: () => method => method,
      registerSystemPromptComposeHook: hook => { compose = hook.function; },
      registerToolLifecycleHook: hook => { intercept = hook.function; },
      registerUiRoute: route => assert.equal(route.screen, screen.default),
      registerNavigationEntry: entry => navigation.push(entry),
    },
  });
  assert.equal(typeof screen.default, 'function');
  assert.equal(main.registerToolPkg(), true);
  const prompt = chatId => compose({ eventPayload: { stage: 'after_compose_system_prompt', promptFunctionType: 'CHAT', systemPrompt: 'Base', chatId } });
  assert.equal(await prompt('chat'), null);
  const info = { chatId: 'chat', id: 'office-1', name: 'report.docx', path: '/workspace/report.docx', relativePath: 'report.docx', format: 'docx' };
  await registry({ kind: 'register', info }, { callerContextKey: 'editor' });
  const { systemPrompt } = await prompt('chat');
  assert.match(systemPrompt, /Base[\s\S]*office-1[\s\S]*office:read[\s\S]*selection[\s\S]*office:replace/);
  assert.equal(await prompt('different'), null);
  const tryTool = (toolName, path, chatId = 'chat') => intercept({ eventName: 'tool_call_intercept',
    eventPayload: { toolName, parameters: { path }, runtimeContext: { chatId } } });
  assert.equal((await tryTool('write_file', './report.docx')).action, 'block');
  assert.match((await tryTool('edit_file', info.path)).reason, /office-1/);
  assert.equal(await tryTool('write_file', '/other/report.docx'), undefined);
  assert.equal(await tryTool('write_file', info.path, 'different'), undefined);
  assert.equal(await tryTool('read_file', info.path), undefined);
  await registry({ kind: 'unregister', id: info.id }, { callerContextKey: 'editor' });
  assert.equal(await tryTool('write_file', info.path), undefined);
  assert.deepEqual(navigation.map(entry => entry.surface), ['workspace_file', 'toolbox', 'chat_attachments', 'workspace']);
  assert.equal(navigation[0].params.weight, 300);
  assert.equal(navigation[0].params.maxBytes, 256 * 1024 * 1024);
  assert.deepEqual([...navigation[0].params.extensions], ['docx', 'pptx', 'pdf']);
});

test('the chat picker browses remote storage and the tab saves only on its owner', async () => {
  const source = await readFile(new URL('../dist/screen.ui.js', import.meta.url), 'utf8');
  const owner = 'core-pc://virtual/report.DOCX';
  const transfers = [], copies = new Map([[owner, 'AQ==']]);
  const remote = {
    list: async path => ({ entries: path === '/' ? [{ name: 'virtual', isDirectory: true }] : [
      { name: 'report.DOCX', isDirectory: false, size: 1 }, { name: 'notes.txt', isDirectory: false, size: 1 },
    ] }),
  };
  const Tools = {
    device(id) { assert.equal(id, 'core-pc'); return { Files: remote }; },
    Files: {
      async info(address) {
        assert.equal(address, owner);
        return { exists: true, size: 1, fileType: 'file' };
      },
      async copy(source, destination) {
        assert.ok(copies.has(source));
        transfers.push([source, destination]);
        copies.set(destination, copies.get(source));
        return { successful: true };
      },
      async range(path) {
        assert.match(path, /^\/temp\/clean_on_exit\/office-[^/]+\.docx$/);
        return { totalSize: 1, contentBase64: copies.get(path) };
      },
      async writeBinary(path, data) {
        assert.match(path, /-save\.docx$/);
        copies.set(path, data);
        return { successful: true };
      },
    },
  };
  const context = createContext({ module: { exports: {} }, getLang: () => 'en', Tools,
    toolCall: async name => {
      assert.equal(name, 'list_core_nodes');
      return JSON.stringify({ currentNodeId: 'core-phone', nodes: [
        { nodeId: 'core-pc', displayName: 'Laptop', reachable: true },
        { nodeId: 'core-off', displayName: 'Offline', reachable: false },
      ] });
    },
  });
  runInContext(readSdkScript('ToolPkgComposeDslBridge.rs'), context);
  runInContext(wrapComposeScript(source), context);
  const fixture = composeStreamFixture(context);
  fixture.adapt();
  /** Flushes the asynchronous listing, then reads the published UI actions. */
  async function rows() {
    await new Promise(resolve => setImmediate(resolve));
    await context.__operit_render_compose_dsl({ executionContextKey: 'picker' });
    return fixture.latest.tree.children.find(node => node.type === 'LazyColumn').children;
  }
  /** Selects a real rendered storage row. */
  const click = node => context.__operit_dispatch_compose_dsl_action({ actionId: node.props.onClick.__actionId });
  await context.__operit_render_compose_dsl({ executionContextKey: 'picker', theme: { brightness: 'light', colors: {} }, state: { chatId: 'chat-a', presentation: { requestId: 'r' } } });
  const devices = await rows();
  assert.equal(devices.find(row => row.props.key === 'core-off').props.onClick?.__actionId, undefined);
  await click(devices.find(row => row.props.key === 'core-pc'));
  await click((await rows()).find(row => row.props.key === '/virtual'));
  const files = await rows();
  assert.equal(files.length, 1);
  const [navigation] = (await click(files[0])).navigationCommands;
  const input = navigation.args;
  assert.equal(input.chatId, 'chat-a');
  assert.equal(input.path, owner);
  assert.equal(input.workspaceTabId, JSON.stringify(['chat-a', input.path]));
  const location = { address: owner, remote: true, identity: owner };
  const host = await officeBridge(input, Tools, undefined, undefined, location);
  assert.equal((await host.bootstrap()).info.format, 'docx');
  assert.equal(await host.readPart([0]), 'AQ==');
  host.beginSave([4]); await host.appendSave(['Ag==']);
  assert.equal(await host.commitSave(), true);
  const temp = transfers[0][1];
  assert.deepEqual(transfers, [[owner, temp], [owner, temp], [temp.replace('.docx', '-save.docx'), owner]]);
  assert.equal(copies.get(owner), 'Ag==');
  copies.set(owner, 'Aw==');
  host.beginSave([4]); await host.appendSave(['BA==']);
  await assert.rejects(host.commitSave(), /changed outside/);
  assert.equal(copies.get(owner), 'Aw==');
  assert.equal(transfers.length, 4);
  const second = await officeBridge(input, Tools, undefined, undefined, location);
  await second.bootstrap();
  assert.notEqual(transfers.at(-1)[1], temp);
});

/** Captures the actual Office bridge for a selected document. */
async function officeBridge(input, Tools, saveFile, device, location = { address: input.path, remote: false, identity: input.path }) {
  const module = { exports: {} };
  let host;
  runInNewContext(await readFile(new URL('../dist/screen.ui.js', import.meta.url), 'utf8'), {
    module, getLang: () => 'en', Tools, CryptoJS,
    toolCall: (name, args) => {
      if (name === '__fs_resolve') {
        assert.equal(args.path, input.path);
        return location;
      }
      if (name === '__fs_read_chunk') return Tools.Files.range(args.source_path, args.offset, args.length);
      assert.equal(name, 'list_core_nodes');
      return device.list(name);
    },
    OPERIT_CLEAN_ON_EXIT_DIR: '/temp/clean_on_exit',
    ToolPkg: { ipc: device?.ipc ?? { on() {} }, readResource: async () => '/asset' },
  });
  const initialize = module.exports.default({
    useState: (key, value) => [key === 'input' ? input : value, () => {}], saveFile,
    useRef: (_, current) => ({ current }), useEffect(_, setup) { if (device) device.close = setup(); },
    reportError: reason => { throw reason; },
    createWebViewController: () => ({ removeJavascriptInterface: async () => {}, evaluateJavascript: device?.evaluate, addJavascriptInterface(_, methods) { host = methods; } }),
    UI: { Box: props => props.onLoad, Text() {} },
  });
  await initialize();
  return host;
}

test('picker imports export through Save As and cancellation never overwrites the temporary file', async () => {
  const input = { path: '/temp/report.pdf', name: 'report.pdf', saveAs: true };
  const host = await officeBridge(input, { Files: {
    info: async () => ({ exists: true, size: 1, fileType: 'file' }),
  } }, async options => {
    assert.equal(options.suggestedName, 'report.pdf');
    assert.equal(options.mimeType, 'application/pdf');
    assert.equal(options.contentBase64, 'Ag==');
    return { cancelled: true };
  });
  await host.bootstrap();
  host.beginSave([4]); await host.appendSave(['Ag==']);
  assert.equal(await host.commitSave(), false);
});

test('Office refuses oversized files before opening and before overwriting', async () => {
  let size = 400 * 1024 * 1024;
  let reads = 0;
  const host = await officeBridge({ path: '/workspace/a.docx', name: 'a.docx' }, { Files: {
    info: async () => ({ size, exists: true, fileType: 'file' }),
    range: async () => { reads++; return { totalSize: size, contentBase64: 'AQ==' }; },
    writeBinary: async () => ({ successful: true }),
  } });
  await assert.rejects(host.bootstrap(), /256 MiB/);
  assert.equal(reads, 0);
  size = 1;
  await host.bootstrap();
  await host.readPart([0]);
  host.beginSave([4]);
  await host.appendSave(['Ag==']);
  size = 256 * 1024 * 1024 + 1;
  await assert.rejects(host.commitSave(), /256 MiB/);
  assert.equal(reads, 1);
});

test('Office bridge ignores empty quotes and returns the exact selected text', async () => {
  const { quote } = await officeBridge({ path: '/workspace/test.docx', name: 'test.docx' }, { Files: {} });
  assert.equal(quote(), null);
  assert.equal(quote([' \r\n\t']), null);
  const text = '  Selected <text> & punctuation.\nNext line  ';
  assert.deepEqual({ ...quote([text]) }, { workspaceFileAction: 'quote', text });
  assert.deepEqual({ ...quote([text, 'quote-1']) }, { workspaceFileAction: 'quote', text });
  assert.equal(quote([text, 'quote-1']), null, 'a retried request cannot create a second attachment');
  assert.deepEqual({ ...quote([text, 'quote-2']) }, { workspaceFileAction: 'quote', text }, 'an explicit new quote is allowed');
});

test('offline DOCX, PPTX and PDF editor/tool round trips', { skip: !require && 'Set OFFICE_TEST_NODE_MODULES to the bundled workspace dependencies', timeout: 100000 }, async () => {
  const data = await fixtures();
  const { chromium, webkit } = require('playwright');
  const browser = await (process.env.OFFICE_WEBKIT ? webkit : chromium).launch({ executablePath: process.env.OFFICE_CHROME });
  let selected;
  const server = createServer(async (request, response) => {
    const file = files.get(request.url);
    if (!file) return response.writeHead(404).end();
    response.writeHead(200, { 'Content-Type': file[1] }).end(await readFile(new URL(asset(file[0], selected), root)));
  });
  try {
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    const origin = `http://127.0.0.1:${server.address().port}`;
    for (const [format, file] of Object.entries(data)) {
      selected = format;
      const page = await browser.newPage({ viewport: { width: 900, height: 760 } });
      const external = [];
      const errors = [];
      let stored = null;
      await page.route('**/*', route => {
        const url = route.request().url();
        if (url.startsWith(`${origin}/`) || url.startsWith(`blob:${origin}/`)) return route.continue();
        external.push(url);
        return route.abort();
      });
      page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
      page.on('pageerror', error => errors.push(String(error)));
      await page.exposeFunction('writeOfficeTestFile', encoded => { stored = Buffer.from(encoded, 'base64'); });
      await page.addInitScript(({ format, data }) => {
        let buffer = '';
        window.OfficeHost = {
          bootstrap: async () => ({ info: { format, id: 'test', path: `/test.${format}`, name: `test.${format}` }, locale: 'en', length: data.length,
            byteLength: Math.floor(data.length * 3 / 4) - (data.endsWith('==') ? 2 : data.endsWith('=') ? 1 : 0), chunkSize: 1024 }),
          readPart: async offset => data.slice(offset, offset + 1024),
          editorReady: async () => true,
          dirty: async () => true,
          quote: async (quote, requestId) => {
            window.officeQuoteCount = (window.officeQuoteCount ?? 0) + 1;
            window.lastOfficeQuote = quote;
            if (typeof requestId !== 'string') throw new Error('Quote request must have an identity');
          },
          beginSave: async () => { buffer = ''; return true; },
          appendSave: async chunk => { buffer += chunk; return true; },
          commitSave: async () => { await window.writeOfficeTestFile(buffer); return true; },
        };
      }, { format, data: file.toString('base64') });
      await page.goto(origin);
      try {
        await page.waitForFunction(() => window.OfficeEditor || !document.getElementById('error').hidden, null, { timeout: 25000 });
        assert.equal(await page.locator('#error').textContent(), '', `${format}: ${errors.join('\n')}`);
      } catch (error) {
        throw new Error(`${format} did not start: ${errors.join('\n')}`, { cause: error });
      }
      let sequence = 0;
      const command = async (request, expectedFailure = false) => {
        const key = String(++sequence);
        assert.equal(await page.evaluate(({ key, request }) => window.OfficeEditor.submit(key, request), { key, request }), true);
        const handle = await page.waitForFunction(key => window.OfficeEditor.result(key) || false, key, { timeout: 15000 });
        const reply = JSON.parse(await handle.jsonValue());
        assert.equal(reply.ok, !expectedFailure, `${format}: ${JSON.stringify(reply)}\n${errors.join('\n')}`);
        return reply.ok ? reply.value : reply.error;
      };
      const first = await command({ kind: 'read' });
      await testZoom(page, format);
      const quote = page.getByRole('button', { name: 'Quote selection in chat' });
      await testEmptyQuote(page, quote, format);
      if (!process.env.OFFICE_WEBKIT && format !== 'pdf') await testTouchZoom(page, format);
      if (!process.env.OFFICE_WEBKIT && format === 'docx') {
        await page.setViewportSize({ width: 402, height: 820 });
        await page.locator('#editor').evaluate(root => root.dispatchEvent(new KeyboardEvent('keydown', {
          key: '0', ctrlKey: true, bubbles: true, cancelable: true,
        })));
        await page.waitForFunction(() => document.querySelector('.superdoc-page').getBoundingClientRect().width < 380);
        await testTouchZoom(page, format);
        await page.setViewportSize({ width: 900, height: 760 });
      }
      assert.equal((await command({ kind: 'read' })).revision, first.revision, `${format}: zoom does not edit the document`);
      let edit;
      if (format === 'docx') {
        assert.match(first.data.text, /Replace this exact sentence/);
        assert.match((await command({ kind: 'read', section: 'headers' })).data.text, /Test header[\s\S]*Test footer/);
        const image = (await command({ kind: 'read', section: 'images' })).data.images[0];
        assert.ok(image.bytes > 0);
        assert.ok((await command({ kind: 'read', section: `image:${image.entry}` })).data.text.length > 0);
        edit = { op: 'replace', expected: paragraph, text: 'Updated live by the Office tool.' };
      } else if (format === 'pptx') {
        const shapes = JSON.parse((await command({ kind: 'read', section: 'shapes:0' })).data.text);
        const ref = shapes[0].shape;
        assert.ok(ref?.slide && Number.isInteger(ref.shapeId));
        edit = { op: 'pptx', name: 'setShapeText', input: { shape: ref, value: 'Updated slide' } };
      } else {
        assert.equal(first.data.pages, 1);
        assert.match((await command({ kind: 'read', section: 'page:1' })).data.text, /PDF body/);
        edit = { op: 'note', text: 'Office test note', page: 1 };
      }
      const changed = await command({ kind: 'edit', change: edit, revision: first.revision });
      assert.ok(changed.revision > first.revision);
      assert.match(await command({ kind: 'edit', change: edit, revision: first.revision }, true), /Stale/);
      let saveRevision = changed.revision;
      if (format === 'docx') {
        assert.match((await command({ kind: 'read' })).data.text, /Updated live by the Office tool/);
        const visible = page.getByText('Updated live by the Office tool.', { exact: true }).first();
        await visible.waitFor();
        assert.ok(await page.locator('.superdoc-page').count() >= 2, 'DOCX preserves pagination');
        await visible.click();
        await page.keyboard.press('Home');
        await page.keyboard.press('Shift+End');
        await page.evaluate(() => {
          const quote = document.querySelector('#quote');
          quote.click();
          quote.dispatchEvent(new MouseEvent('click', { bubbles: true }));
        });
        await page.waitForFunction(() => window.lastOfficeQuote === 'Updated live by the Office tool.');
        assert.equal(await page.evaluate(() => window.officeQuoteCount), 1, 'one click attaches one selection');
        assert.equal(await page.getByText('No text selected', { exact: true }).isVisible(), false);
        const formatted = await command({ kind: 'edit', revision: changed.revision, change: {
          op: 'format', expected: 'Updated live by the Office tool.', italic: true,
        } });
        assert.ok(formatted.revision > changed.revision);
        await visible.click();
        await page.keyboard.press('End');
        await page.keyboard.insertText(' Manually edited.');
        await page.waitForFunction(() => document.querySelector('#editor').innerText.includes('Manually edited.'));
        const manual = await command({ kind: 'read' });
        assert.match(manual.data.text, /Manually edited\./);
        assert.ok(await page.locator('.superdoc-page').count() < 20, 'Word mounts a page window');
        assert.equal(await page.locator('.superdoc-page[data-page-index="39"]').count(), 0);
        const scripted = await command({ kind: 'script', revision: manual.revision, script: `
          const match = await doc.query.match({ select: { type: 'text', pattern: 'Fixture page 40.', caseSensitive: true }, require: 'exactlyOne' });
          const replaced = await doc.replace({ target: match.items[0].target, text: 'Edited far page.' }, { expectedRevision: match.evaluatedRevision });
          if (!replaced.success) throw new Error(JSON.stringify(replaced));
          const created = await doc.create.paragraph({ at: { kind: 'documentEnd' }, text: 'Added by the script.' });
          if (!created.success) throw new Error(JSON.stringify(created));
          return { changes: 2 };
        ` });
        assert.deepEqual(scripted.data, { changes: 2 });
        assert.ok(scripted.revision > manual.revision);
        assert.equal(stored, null, 'live script keeps edits in the open document');
        await page.locator('#editor').evaluate(root => { root.scrollTop = root.scrollHeight; });
        await page.locator('.superdoc-page').getByText('Edited far page.', { exact: true }).waitFor();
        await page.locator('.superdoc-page').getByText('Added by the script.', { exact: true }).waitFor();
        assert.ok(await page.locator('.superdoc-page').count() < 20, 'distant pages stay virtualized');
        await command({ kind: 'script', revision: manual.revision, script: 'return 1;' }, true);
        const inspected = await command({ kind: 'script', revision: scripted.revision, script: `
          const { operations } = await doc.capabilities.get();
          return operations['query.match'].available;
        ` });
        assert.equal(inspected.data, true);
        assert.equal(inspected.revision, scripted.revision);
        saveRevision = scripted.revision;
      }
      if (format === 'pdf') {
        const field = page.getByRole('textbox', { name: 'reviewer', exact: true });
        await field.click({ timeout: 5000 });
        await field.pressSequentially('Offline reviewer');
        await page.locator('#status').click();
        const filled = await command({ kind: 'read' });
        assert.ok(filled.revision > changed.revision, 'PDF form input changes the working copy');
        saveRevision = filled.revision;
      }
      const saved = await command({ kind: 'save', revision: saveRevision });
      assert.equal(saved.dirty, false);
      assert.ok(stored?.length > 0);
      if (format === 'docx') {
        const xml = strFromU8(unzipSync(stored)['word/document.xml']);
        assert.match(xml, /Updated live by the Office tool/);
        assert.match(xml, /Manually edited/);
        assert.match(xml, /Edited far page/);
        assert.match(xml, /Added by the script/);
        assert.match(xml, /<w:i(?:\s|\/|>)/);
      }
      if (format === 'pptx') assert.match(strFromU8(unzipSync(stored)['ppt/slides/slide1.xml']), /Updated slide/);
      if (format === 'pdf') {
        const { PDFArray, PDFDict, PDFDocument, PDFName } = require('pdf-lib');
        const pdf = await PDFDocument.load(stored);
        assert.equal(pdf.getForm().getTextField('reviewer').getText(), 'Offline reviewer');
        const notes = pdf.getPage(0).node.lookup(PDFName.of('Annots'), PDFArray);
        const note = Array.from({ length: notes.size() }, (_, index) => notes.lookup(index, PDFDict))
          .find(annotation => annotation.get(PDFName.of('Subtype')) === PDFName.of('Text'));
        assert.equal(note?.get(PDFName.of('Contents')).decodeText(), 'Office test note');
      }
      assert.deepEqual(external, [], `${format} made an external request`);
      await page.close();
    }
  } finally {
    await browser.close();
    server.close();
  }
});

test('Office reads 200 MiB documents in bounded ranges and reports incomplete reads', async () => {
  let size = 200 * 1024 * 1024;
  let fail = false;
  let position = 0;
  const host = await officeBridge({ path: '/workspace/large.docx', name: 'large.docx' }, { Files: {
    info: async () => ({ exists: true, fileType: 'file', size }),
    range: async (_, offset, length) => {
      if (fail) return { details: 'File not found' };
      assert.equal(offset, position);
      assert.ok(length <= 512 * 1024);
      position += length;
      return { totalSize: size, contentBase64: Buffer.alloc(length).toString('base64') };
    },
  } });
  const info = await host.bootstrap();
  assert.equal(info.byteLength, size);
  for (let offset = 0; offset < info.length; offset += info.chunkSize) await host.readPart([offset]);
  assert.equal(position, size);
  fail = true;
  await assert.rejects(host.readPart([0]), /Could not read large.docx: File not found/);
  size = 0;
  await assert.rejects(host.bootstrap(), /document is empty/);
});

/** Checks fit, scrolling and existing desktop zoom inputs against the live editor. */
async function testZoom(page, format) {
  // Read each editor's visible native zoom control, including shadow DOM controls.
  const control = format === 'docx' ? page.locator('[aria-label="Zoom"] .sd-button-label')
    : format === 'pptx' ? page.getByRole('slider', { name: 'Zoom percentage' })
    : page.getByRole('textbox', { name: 'Set zoom' });
  await control.waitFor();
  assert.equal(await page.locator('#zoom').count(), 0, 'no duplicate plugin zoom bar');
  assert.equal(await control.count(), 1, `${format} has one native zoom control`);
  const percent = () => control.evaluate(node => Number.parseFloat(node.getAttribute('aria-valuetext') ?? node.value ?? node.textContent));
  async function until(predicate) {
    const deadline = Date.now() + 5000;
    while (Date.now() < deadline) {
      if (predicate(await percent())) return;
      await page.waitForTimeout(25);
    }
    assert.ok(predicate(await percent()), `${format}: unexpected native zoom ${await percent()}`);
  }
  await until(value => value > 0);
  if (format === 'docx') {
    await page.setViewportSize({ width: 520, height: 760 });
    await page.waitForFunction(() => {
      const viewport = document.querySelector('#editor').getBoundingClientRect();
      const paper = document.querySelector('.superdoc-page').getBoundingClientRect();
      return paper.width <= viewport.width;
    });
    const viewport = await page.locator('#editor').boundingBox();
    const paper = await page.locator('.superdoc-page').first().boundingBox();
    assert.ok(paper.x >= viewport.x + 8 && paper.x + paper.width <= viewport.x + viewport.width - 8, 'fit width leaves gutters on both sides');
    assert.ok(Math.abs(paper.x + paper.width / 2 - viewport.x - viewport.width / 2) < 2, 'Word page is centered');
    assert.ok(paper.y >= viewport.y + 8, 'Word page has space above it');
    assert.deepEqual(await page.locator('.superdoc-page').first().evaluate(page => {
      const owners = [];
      for (let ancestor = page.parentElement; ancestor; ancestor = ancestor.parentElement) {
        if (['scroll', 'auto'].includes(getComputedStyle(ancestor).overflowY)) owners.push(ancestor.id);
      }
      return owners;
    }), ['', 'editor'], 'the pane owns scrolling outside the page painter');
    await page.setViewportSize({ width: 900, height: 760 });
    await control.waitFor();
  }
  const editor = await page.locator('#editor').boundingBox();
  await page.mouse.move(editor.x + editor.width / 2, editor.y + editor.height / 2);
  const initial = await percent();
  await page.keyboard.down('Control');
  await page.mouse.wheel(0, -60);
  await page.keyboard.up('Control');
  await until(value => value > initial);
  const enlarged = await percent();
  await page.mouse.wheel(0, 60);
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await percent(), enlarged, 'ordinary scrolling does not zoom');
  await page.evaluate(() => {
    const root = document.querySelector('#editor');
    for (let i = 0; i < 60; i++) root.dispatchEvent(new WheelEvent('wheel', {
      deltaY: -0.1, ctrlKey: true, bubbles: true, cancelable: true,
    }));
  });
  await until(value => value > enlarged);
  const beforePinch = await percent();
  await page.evaluate(() => {
    const root = document.querySelector('#editor');
    for (const [type, scale] of [['gesturestart', 1], ['gesturechange', 0.75], ['gestureend', 0.75]]) {
      const event = new Event(type, { bubbles: true, cancelable: true });
      Object.defineProperty(event, 'scale', { value: scale });
      root.dispatchEvent(event);
    }
  });
  await until(value => value < beforePinch);
  await page.locator('#editor').evaluate(root => root.dispatchEvent(new KeyboardEvent('keydown', {
    key: '0', ctrlKey: true, bubbles: true, cancelable: true,
  })));
  await until(value => value > 0);
  await page.setViewportSize({ width: 900, height: 760 });
}

/** Sends Chromium touch input with two touches landing on separate page descendants. */
async function testTouchZoom(page, format) {
  const session = await page.context().newCDPSession(page);
  const control = format === 'docx' ? page.locator('.presentation-editor__pages')
    : page.getByRole('slider', { name: 'Zoom percentage' });
  const percent = () => control.evaluate((node, format) => format === 'docx'
    ? new DOMMatrix(getComputedStyle(node).transform).a * 100
    : Number.parseFloat(node.getAttribute('aria-valuetext')), format);
  const surface = page.locator('#editor');
  const paper = page.locator('.superdoc-page').first();
  const viewport = await surface.boundingBox();
  const midpoint = format === 'docx'
    ? { x: Math.round(viewport.x + viewport.width * 0.58), y: Math.round(viewport.y + 180) }
    : { x: Math.round(viewport.x + viewport.width * 0.64), y: Math.round(viewport.y + viewport.height / 2) };
  const left = offset => ({ id: 1, x: midpoint.x - offset, y: midpoint.y - offset });
  const right = offset => ({ id: 2, x: midpoint.x + offset, y: midpoint.y + offset });
  const touch = (type, touchPoints) => session.send('Input.dispatchTouchEvent', { type, touchPoints });
  try {
    await session.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
    if (format === 'docx') {
      await page.evaluate(() => {
        document.activeElement.blur();
        window.editFocusCount = 0;
        document.addEventListener('focusin', event => {
          if (event.target.isContentEditable) window.editFocusCount++;
        }, true);
      });
    }
    const initial = await percent();
    const before = format === 'docx' ? await paper.boundingBox() : null;
    await touch('touchStart', [left(30)]);
    await touch('touchStart', [left(30), right(30)]);
    await touch('touchMove', [left(42), right(42)]);
    await touch('touchMove', [left(54), right(54)]);
    await touch('touchEnd', []);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const enlarged = await percent();
    assert.ok(enlarged > initial, `${format} zooms in response to touch (${initial} → ${enlarged})`);
    if (before) {
      assert.equal(await page.evaluate(() => window.editFocusCount), 0, 'pinch never focuses the Word input');
      const after = await paper.boundingBox();
      const scale = after.width / before.width;
      const drift = {
        x: after.x + (midpoint.x - before.x) * scale - midpoint.x,
        y: after.y + (midpoint.y - before.y) * scale - midpoint.y,
      };
      assert.ok(Math.abs(drift.x) < 4 && Math.abs(drift.y) < 4, `Word pinch point drifted by ${JSON.stringify(drift)}`);
      assert.ok(await surface.evaluate(editor => editor.scrollWidth > editor.clientWidth), 'zoomed Word page can scroll horizontally');
    }
    await touch('touchStart', [left(54)]);
    await touch('touchStart', [left(54), right(54)]);
    await touch('touchMove', [left(30), right(30)]);
    await touch('touchEnd', []);
    assert.ok(await percent() < enlarged, `${format} can pinch back out`);
    if (format === 'docx' && viewport.width < 500) {
      await surface.evaluate(root => { root.scrollTop = 0; });
      const text = page.locator('.superdoc-page').getByText(paragraph, { exact: true }).first();
      await text.scrollIntoViewIfNeeded();
      const box = await text.boundingBox();
      const point = { id: 1, x: box.x + box.width / 2, y: box.y + box.height / 2 };
      const top = await surface.evaluate(root => root.scrollTop);
      await touch('touchStart', [point]);
      for (const dy of [5, 24, 42]) await touch('touchMove', [{ ...point, y: point.y - dy }]);
      await touch('touchEnd', []);
      await page.waitForFunction(top => document.getElementById('editor').scrollTop > top, top, { timeout: 2000 });
      assert.equal(await page.evaluate(() => window.editFocusCount), 0, 'scroll never focuses the Word input');
      await surface.evaluate(root => { root.scrollTop = 0; });
      await touch('touchStart', [point]);
      await touch('touchEnd', []);
      assert.ok(await page.evaluate(() => document.activeElement.isContentEditable), 'a deliberate tap enables editing');
    }
  } finally {
    await session.send('Emulation.setTouchEmulationEnabled', { enabled: false });
    await session.detach();
  }
}

async function testEmptyQuote(page, quote, format) {
  await quote.click();
  try {
    await page.getByText('No text selected', { exact: true }).waitFor({ timeout: 2000 });
  } catch (error) {
    const state = await page.evaluate(() => ({
      status: document.querySelector('#status').textContent,
      error: document.querySelector('#error').textContent,
      quote: window.lastOfficeQuote,
    }));
    throw new Error(`${format}: missing empty-selection notice (${JSON.stringify(state)})`, { cause: error });
  }
  assert.equal(await page.evaluate(() => window.lastOfficeQuote), undefined, format);
  assert.equal(await page.locator('#error').isVisible(), false, format);
}

const nodes = ['desktop', 'phone'].map((nodeId, i) => ({ nodeId, userName: i ? 'Bo' : 'Ada', displayName: nodeId, reachable: true, canExecute: true }));

/** Runs the packaged main script and SDK decorator on each device with an in-memory Link. */
async function officeRuntimes(deliver) {
  const runtimes = new Map();
  const main = await readFile(new URL('../dist/main.js', import.meta.url), 'utf8');
  for (const { nodeId } of nodes) {
    const handlers = new Map();
    const ipc = {
      on: (key, fn) => handlers.set(key, fn),
      call: async (key, payload, options) => {
        assert.equal(options.targetContextKey, nodeId);
        return deliver(nodeId, key, structuredClone(payload));
      },
    };
    const context = createContext({ module: { exports: {} }, require: () => ({}), ToolPkg: { ipc }, CryptoJS,
      __operitNativeAsyncMethodKind: () => 'function',
      __operitInvokeHostAsync: (fn, args) => fn(...args),
      __operitNativeCallCoreRoute: async (entry, methodName, args) => {
        assert.equal(entry, 'callToolPkgOnNode');
        const target = runtimes.get(args.targetNodeId);
        return structuredClone(await target.context.__operitInvokeToolPkgRouteLocal({ op: 'call', methodName, ...structuredClone(args) }));
      },
    });
    runInContext(routeSource + '\n__operitInstallToolPkgRouteApi();', context);
    runInContext(main, context);
    runtimes.set(nodeId, { handlers, context });
  }
  return runtimes;
}

test('Office refuses a failed host lookup and grants only one save after reconnection', async t => {
  const runtimes = await officeRuntimes(() => true);
  const roster = nodes.map(node => node.nodeId);
  /** Sends an IPC request from one document tab. */
  const rooms = (node, request) => runtimes.get(node).handlers.get('office.rooms')(request, { callerContextKey: node });
  /** Opens the same file on the selected device. */
  const open = node => rooms(node, { kind: 'open', member: { node, session: node }, key: 'file', version: 'v1', nodes: roster });
  /** Requests a save lease against the same revision. */
  const save = node => rooms(node, { kind: 'send', session: node, frame: { type: 'save', version: 'v1' }, nodes: roster });
  assert.equal((await open('desktop')).length, 0);
  t.mock.method(runtimes.get('desktop').context, '__operitInvokeToolPkgRouteLocal', async request => {
    assert.match(request.methodName, /\.locate$/);
    throw new Error('lookup interrupted');
  }, { times: 1 });
  await assert.rejects(open('phone'), /lookup interrupted/);
  assert.deepEqual(structuredClone(await open('phone')), [{ node: 'desktop', session: 'desktop' }]);
  const grants = await Promise.all(roster.map(save));
  assert.equal(grants.filter(Boolean).length, 1);
});

test('Office join timeout stops heartbeats and leaves the room', { timeout: 5000 }, async () => {
  const events = [];
  const runtimes = await officeRuntimes((_node, _key, event) => events.push(event));
  const device = {
    list: async () => JSON.stringify({ currentNodeId: 'phone', nodes }),
    ipc: {
      on: () => () => {},
      /** Keeps the first editor silent so the phone never receives its initial state. */
      async call(key, request) {
        if (request.kind === 'open') await runtimes.get('desktop').handlers.get(key)(
          { ...request, member: { node: 'desktop', session: 'first' } }, { callerContextKey: 'desktop' });
        return runtimes.get('phone').handlers.get(key)(request, { callerContextKey: 'phone' });
      },
    },
  };
  const bridge = await officeBridge({ name: 'a.docx', path: '/virtual/a.docx' }, {}, undefined, device);
  const host = { connect: (...args) => bridge.connect(args), disconnect: bridge.disconnect, send: frame => bridge.send([frame]) };
  const { build } = await import('esbuild');
  const { outputFiles } = await build({ entryPoints: ['web/collaboration.ts'], bundle: true, write: false, globalName: 'session' });
  const window = new EventTarget();
  const intervals = new Set();
  const { collaborate } = runInNewContext(outputFiles[0].text + '\nsession', {
    window, crypto, TextEncoder, TextDecoder, document: { querySelector: () => ({ parentElement: {} }) },
    setTimeout: fn => queueMicrotask(fn), clearTimeout,
    setInterval: fn => { intervals.add(fn); return fn; }, clearInterval: fn => intervals.delete(fn),
  });
  await assert.rejects(collaborate(host, { id: 'second' }, 'file', new Uint8Array([1]), 4, {}, () => false, () => {}, assert.fail), /Timed out joining/);
  assert.equal(intervals.size, 0);
  assert.equal(window.OfficePeer, undefined);
  assert.deepEqual(events.map(event => event.type), ['joined', 'left']);
  assert.equal(events[1].session, events[0].peer.session);
});

/** Opens two actual editors and their packaged bridges with the device channel supplied in memory. */
for (const format of ['docx', 'pptx', 'pdf']) test(`shared ${format} joins on open and exchanges edits and identities`, { skip: !require, timeout: 55000 }, async () => {
  const browser = await require('playwright').chromium.launch({ executablePath: process.env.OFFICE_CHROME });
  const clients = new Map();
  const errors = [];
  const path = `${format === 'docx' ? '/virtual' : '/operitapp/workspaces/demo'}/report.${format}`;
  let stored = (await fixtures())[format].toString('base64');
  let held;
  let locked = false;
  const runtimes = await officeRuntimes((nodeId, key, payload) => {
    if (key === 'office.editor') return clients.get(nodeId).editor(payload);
    /** Delivers the frame once the simulated Link releases it. */
    const deliver = () => clients.get(nodeId).peer(payload);
    if (held && payload.type === 'data') { held.push(deliver); return true; }
    return deliver();
  });
  /** Runs the packaged WebView bridge and connects its IPC to the matching Office instance. */
  async function open(node) {
    const page = await browser.newPage({ viewport: node === 'phone' ? { width: 390, height: 810 } : { width: 1200, height: 840 } });
    page.setDefaultTimeout(9000);
    page.on('pageerror', error => errors.push(String(error)));
    page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text().slice(0, 250)); });
    const remote = node === 'phone' && format === 'docx';
    const temporary = new Map();
    const Files = {
      info: async () => ({ size: Buffer.from(stored, 'base64').length, fileType: 'file', exists: true }),
      range: async (name, offset, length) => {
        const data = Buffer.from(name === path ? stored : temporary.get(name), 'base64');
        return { totalSize: data.length, contentBase64: data.subarray(offset, offset + length).toString('base64') };
      },
      writeBinary: async (name, data, append) => { temporary.set(name, (append ? temporary.get(name) : '') + data); return { successful: true }; },
      copy: async (source, destination) => {
        if (locked && destination === path) return { successful: false, details: 'File in use' };
        if (source.startsWith('desktop:/')) temporary.set(destination, stored); else stored = temporary.get(source);
        return { successful: true };
      },
    };
    const client = { list: async () => JSON.stringify({ currentNodeId: node, nodes }), evaluate: code => page.evaluate(code), ipc: {
      on: (key, fn) => { if (key === 'office.peer') client.peer = fn; if (key === 'office.editor') client.editor = fn; return () => {}; },
      call: async (key, payload) => runtimes.get(node).handlers.get(key)(structuredClone(payload), { callerContextKey: node }),
    } };
    clients.set(node, client);
    const module = { exports: {} };
    runInNewContext(await readFile(new URL('../dist/tools.js', import.meta.url), 'utf8'), {
      module, getChatId: () => node, ToolPkg: { ipc: client.ipc },
    });
    client.tools = module.exports;
    const address = remote ? `desktop:/${path}` : path;
    const identity = format === 'docx' ? `desktop:/${path}` : path;
    const host = await officeBridge({ name: `report.${format}`, path: address, chatId: node },
      { Files, System: { sleep: ms => new Promise(resolve => setTimeout(resolve, ms)) } }, undefined, client, { address, remote, identity });
    await page.exposeFunction('officeCall', (name, args) => host[name](args));
    await page.addInitScript(() => { window.OfficeHost = new Proxy({}, { get: (_, key) => (...args) => window.officeCall(key, args) }); });
    await page.route('https://office.operit.local/**', route => route.fulfill({ path: `dist/web/${asset(new URL(route.request().url()).pathname.slice(1) || 'index.html', format)}` }));
    await page.goto('https://office.operit.local/');
    await page.waitForFunction(() => document.querySelector('#loading').hidden || document.querySelector('#error').textContent, undefined, { timeout: 16000 });
    assert.equal(await page.locator('#error').textContent(), '');
    return page;
  }
  /** Uses the editor's public command surface with a fresh revision. */
  async function run(page, command) {
    assert.equal(await page.evaluate(command => window.OfficeEditor.submit('test', command), command), true);
    const reply = JSON.parse(await (await page.waitForFunction(() => window.OfficeEditor.result('test') || false)).jsonValue());
    assert.equal(reply.ok, true, reply.error);
    return reply.value;
  }
  try {
    const a = await open('desktop');
    if (format === 'docx') await run(a, { kind: 'edit', revision: 0, change: { op: 'replace', expected: paragraph, text: 'Already edited' } });
    const b = await open('phone');
    for (const page of [a, b]) {
      assert.equal(await page.locator('#document-bar').count(), 0);
      const toolbar = format === 'docx' ? '#toolbar' : format === 'pdf' ? '[data-epdf-i="main-toolbar"]' : '.topbar.compact';
      const bar = await page.locator(toolbar).boundingBox();
      for (const action of ['#quote', '#save']) {
        const box = await page.locator(action).boundingBox();
        assert.ok(box && box.x >= 0 && box.x + box.width <= page.viewportSize().width, `${format} ${action} fits`);
        const middle = box.y + box.height / 2;
        assert.ok(middle >= bar.y && middle <= bar.y + bar.height, `${format} ${action} shares the native toolbar`);
      }
    }
    assert.match(await b.locator('#participants').textContent(), /Ada · desktop/);
    if (format === 'docx') {
      const line = page => page.getByText('Already edited', { exact: true }).first();
      await line(b).click();
      await b.keyboard.press('End');
      await a.locator('.presentation-editor__remote-label').filter({ hasText: 'Bo' }).first().waitFor();
      await line(a).click();
      await a.keyboard.press('Home');
      held = [];
      await Promise.all([a.keyboard.insertText('Alpha '), b.keyboard.insertText(' Beta')]);
      const delivery = held;
      held = undefined;
      delivery.forEach(send => send());
      for (const page of [a, b]) {
        await page.getByText('Alpha Already edited Beta', { exact: true }).first().waitFor();
        assert.match((await run(page, { kind: 'read' })).data.text, /Alpha Already edited Beta/);
      }
      const tools = clients.get('desktop').tools;
      const [{ id }] = await tools.list();
      /** Reads a tracked range through the packaged chat tools. */
      const selectLine = async text => {
        await a.locator('.superdoc-page').getByText(text, { exact: true }).first().click();
        await a.keyboard.press('Home');
        await a.keyboard.press('Shift+End');
        const { data } = await tools.read({ id, section: 'selection' });
        assert.equal(data.text, text);
        assert.ok(data.selection, JSON.stringify(data));
        return data.selection;
      };
      const original = stored;
      const selection = await selectLine('Alpha Already edited Beta');
      await a.locator('.superdoc-page').getByText('Test title', { exact: true }).first().click();
      await a.keyboard.press('End');
      await a.keyboard.insertText(' A');
      const edited = await tools.replace({ id, selection, text: 'Updated together' });
      assert.equal(edited.dirty, true);
      for (const page of [a, b]) {
        const line = page.locator('.superdoc-page').getByText('Updated together', { exact: true }).first();
        await line.waitFor();
        const range = page.locator('.office-ai-range').first();
        await range.waitFor();
        assert.match(await range.textContent(), page === a ? /^AI$/ : /^AI · Ada/);
        const mark = await range.boundingBox(), target = await line.boundingBox();
        assert.ok(Math.abs(mark.x - target.x) < 4 && Math.abs(mark.width - target.width) < 5 &&
          mark.y < target.y + target.height && mark.y + mark.height > target.y,
          `AI highlight ${JSON.stringify(mark)} should cover ${JSON.stringify(target)}`);
      }
      await a.keyboard.insertText('B');
      assert.match((await tools.read({ id })).data.text, /Test title AB/);
      assert.equal(stored, original, 'live AI edits do not write the file');
      const stale = await selectLine('Updated together');
      await a.keyboard.insertText('Manual replacement');
      await assert.rejects(tools.replace({ id, selection: stale, text: 'Do not overwrite' }), /changed|Stale/);
      const manual = await tools.read({ id });
      assert.match(manual.data.text, /Manual replacement/);
      const scripted = await tools.script({ id, revision: manual.revision, code: `
        const match = await doc.query.match({ select: { type: 'text', pattern: 'Test title AB', caseSensitive: true }, require: 'exactlyOne' });
        return (await doc.replace({ target: match.items[0].target, text: 'Edited heading' })).success;
      ` });
      assert.equal(scripted.data, true);
      await b.locator('.superdoc-page').getByText('Edited heading', { exact: true }).first().waitFor();
      await b.locator('.office-ai-range').filter({ hasText: 'AI · Ada' }).waitFor();
      const far = await tools.replace({ id, revision: scripted.revision, expected: 'Fixture page 40.', text: 'Reviewed on page forty.' });
      const jump = a.getByRole('button', { name: 'Show AI edit' });
      await jump.waitFor();
      assert.equal(await a.locator('#editor').evaluate(root => root.scrollTop), 0, 'the AI did not scroll away from the user');
      await jump.click();
      await a.locator('.superdoc-page').getByText('Reviewed on page forty.', { exact: true }).first().waitFor();
      await a.locator('.office-ai-range').first().waitFor();
      locked = true;
      await assert.rejects(tools.save({ id, revision: far.revision }), /File in use/);
      assert.match(await a.locator('#error').textContent(), /File in use/);
      assert.equal((await tools.read({ id })).dirty, true);
      assert.equal(stored, original);
      locked = false;
    } else if (format === 'pptx') {
      const shapes = await run(a, { kind: 'read', section: 'shapes:0' });
      const shape = JSON.parse(shapes.data.text)[0].shape;
      await run(a, { kind: 'edit', revision: shapes.revision, change: { op: 'pptx', name: 'setShapeText', input: { shape, value: 'Shared slide' } } });
      await b.locator('#status').filter({ hasText: 'Unsaved' }).waitFor();
      assert.match((await run(b, { kind: 'read', section: 'shapes:0' })).data.text, /Shared slide/);
      await b.locator('.stage').hover();
      await a.locator('.office-pointer').filter({ hasText: 'Bo' }).first().waitFor();
    } else {
      await run(a, { kind: 'edit', revision: 0, change: { op: 'note', page: 1, text: 'Shared note' } });
      const field = a.getByRole('textbox', { name: 'reviewer' });
      await field.click();
      await field.pressSequentially('Ada');
      await a.locator('#status').click();
      await b.waitForFunction(() => [...document.querySelector('#editor').firstElementChild.shadowRoot.querySelectorAll('input,textarea')].some(field => field.value === 'Ada'), undefined, { timeout: 8000 });
      await b.getByRole('textbox', { name: 'reviewer' }).hover();
      await a.locator('.office-pointer').filter({ hasText: 'Bo' }).first().waitFor();
    }
    if (format !== 'docx') {
      await a.locator('.office-ai-range').filter({ hasText: /^AI$/ }).waitFor();
      await b.locator('.office-ai-range').filter({ hasText: 'AI · Ada' }).waitFor();
    }
    const before = await run(b, { kind: 'read' });
    assert.ok(before.dirty);
    await b.locator('#save').click();
    await a.waitForFunction(() => document.querySelector('#status').textContent === 'Saved');
    if (format === 'docx') {
      assert.equal(await a.locator('#error').isVisible(), false);
      assert.match(strFromU8(unzipSync(Buffer.from(stored, 'base64'))['word/document.xml']), /Reviewed on page forty/);
    }
    if (format === 'pdf') {
      const { PDFDocument, PDFName } = require('pdf-lib');
      const pdf = await PDFDocument.load(Buffer.from(stored, 'base64'));
      const notes = pdf.getPage(0).node.Annots().asArray().map(ref => pdf.context.lookup(ref));
      assert.ok(notes.some(note => note.get(PDFName.of('Contents'))?.decodeText() === 'Shared note'));
    }
    await clients.get('phone').close();
    await a.waitForFunction(() => !document.querySelector('#participants').textContent);
    assert.equal(await a.locator('.office-pointer,.presentation-editor__remote-label').count(), 0);
  } catch (reason) {
    for (const page of browser.contexts().flatMap(ctx => ctx.pages())) errors.push(await page.locator('#error').textContent());
    throw new Error(errors.join('\n'), { cause: reason });
  } finally { await browser.close(); }
});
