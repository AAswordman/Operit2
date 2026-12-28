import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import test from 'node:test';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const require = createRequire(path.join(root, 'plugins/packages/buildin/workflow/package.json'));
const ts = require('typescript');
const guideDirectory = 'plugins/docs/package_builder/';
const skillDirectory = 'plugins/skills/buildin/PackageBuilder/';
const promptPath = 'apps/flutter/app/lib/ui/features/packages/market/PluginCreationIntent.dart';
const editorPath = 'plugins/packages/buildin/operit_editor.ts';
const documents = [
  guideDirectory + 'PLUGIN_CREATION_WORKFLOW.md',
  guideDirectory + 'SCRIPT_DEV_GUIDE.md',
  guideDirectory + 'TOOLPKG_FORMAT_GUIDE.md',
  skillDirectory + 'SKILL.md',
];

/** Reads one current repository source as UTF-8. */
function source(relative) {
  return readFileSync(path.join(root, relative), 'utf8').replace(/\r\n/g, '\n');
}

/** Loads the real editor source without stale built assets or platform services. */
function editor(exec = async () => { throw new Error('Unexpected editor host call'); }) {
  const context = vm.createContext({ exports: {}, Tools: { SoftwareSettings: { exec } } });
  const result = ts.transpileModule(source(editorPath), {
    compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS },
    reportDiagnostics: true,
    fileName: editorPath,
  });
  assert.deepEqual(result.diagnostics, []);
  vm.runInContext(result.outputText, context);
  return context.exports;
}

/** Runs documented editor inputs and captures the arguments sent to the SDK. */
async function commands(text) {
  const calls = [];
  const { operit_editor } = editor(async args => { calls.push(Array.from(args)); });
  for (const [line] of text.matchAll(/^\{"args":.*\}$/gmu)) {
    await operit_editor(JSON.parse(line));
  }
  return calls;
}

/** Confirms every include stays in the plugin tree and names an existing resource. */
test('Operit 插件开发套件 bundles the current workflow and types', () => {
  const includes = JSON.parse(source(skillDirectory + 'skill.include.json')).includes;
  const workflow = includes.filter(include => include.target === 'references/PLUGIN_CREATION_WORKFLOW.md');
  assert.equal(workflow.length, 1);
  for (const include of includes) {
    const resolved = path.resolve(root, skillDirectory, include.source);
    const relative = path.relative(path.join(root, 'plugins'), resolved);
    assert.equal(path.isAbsolute(relative), false);
    assert.doesNotMatch(relative, /^\.\.(?:[\\/]|$)/u);
    assert.equal(existsSync(resolved), true, include.source);
  }
  assert.match(source(skillDirectory + 'SKILL.md'), /references\/PLUGIN_CREATION_WORKFLOW\.md/u);
});

/** Prevents installation/update from traversing and materializing every plugin archive. */
test('Operit 插件开发套件 references live VFS installations without bundled package examples', () => {
  const includes = JSON.parse(source(skillDirectory + 'skill.include.json')).includes;
  assert.deepEqual(includes.map(include => include.target), [
    'references/PLUGIN_CREATION_WORKFLOW.md', 'references/SCRIPT_DEV_GUIDE.md',
    'references/TOOLPKG_FORMAT_GUIDE.md', 'types',
  ]);
  for (const file of documents) {
    const text = source(file);
    for (const vfsPath of ['/operitapp/data/extensions/device/packages/',
      '/operitapp/data/extensions/space/packages/', '/operitapp/data/cache/toolpkg/']) {
      assert.ok(text.includes(vfsPath), `${file}: ${vfsPath}`);
    }
    assert.doesNotMatch(text, /examples\/packages\//u, file);
  }
});

/** Prevents the authoring materials from reintroducing removed execution routes. */
test('authoring instructions contain no obsolete scripts, source paths, or fixed mobile directory', () => {
  const obsolete = /execute_js\.(?:bat|sh)|run_sandbox_script\.(?:bat|sh)|debug_toolpkg\.(?:py|bat|sh)|debug_run_sandbox_script|sync_example_packages\.py|app\/src\/main|Android\/data\/com\.ai\.assistance\.operit|AAswordman\/Operit\.git|\/sdcard\/Download|手机下载\/Operit|JAVA_BRIDGE_INTERFACE\.md|examples\/(?:quick_start|various_search|various_output|windows_control|template_try|time\.ts)/u;
  for (const file of [...documents, promptPath, editorPath]) {
    assert.doesNotMatch(source(file), obsolete, file);
  }
});

/** Checks that linked documentation can be read from the installed reference directory. */
test('authoring reference links resolve to bundled local documents', () => {
  for (const file of documents.slice(0, 3)) {
    for (const match of source(file).matchAll(/\]\((\.\/[^)#]+)(?:#[^)]*)?\)/gu)) {
      assert.equal(existsSync(path.resolve(root, path.dirname(file), match[1])), true, `${file}: ${match[1]}`);
    }
  }

});

/** Ensures AI sees an executable command contract instead of a decorative query. */
test('operit_editor declares required args and no query parameter', () => {
  const metadata = JSON.parse(/\/\* METADATA\s*([\s\S]*?)\*\//u.exec(source(editorPath))[1]);
  assert.equal(metadata.name, 'operit_editor');
  assert.equal(metadata.tools.length, 1);
  assert.equal(metadata.tools[0].name, 'operit_editor');
  assert.deepEqual(metadata.tools[0].parameters.map(({ name, type, required }) => ({ name, type, required })),
    [{ name: 'args', type: 'string', required: true }]);
  assert.match(metadata.tools[0].description.zh, /package list/u);
  assert.match(metadata.tools[0].description.zh, /用户确认/u);
});

/** Exercises reads and writes against the exact host SDK entry point used in production. */
test('operit_editor executes commands once and returns the actual host output', async () => {
  const calls = [];
  const exports = editor(async args => {
    calls.push(Array.from(args));
    return `host-output:${JSON.stringify(args)}`;
  });
  assert.deepEqual(Object.keys(exports).sort(), ['main', 'operit_editor']);
  assert.equal(exports.main, exports.operit_editor);
  assert.deepEqual(calls, [], 'module loading must not execute any commands');
  const commands = [
    [], ['package', 'list'], ['package', 'enable', 'sample'],
    ['skill', 'show', 'PackageBuilder'], ['mcp', 'disable', 'sample'],
    ['model', 'function-set', 'chat', 'provider-id', 'model-id'],
    ['prefs', 'thinking', 'on'], ['log', 'package'], ['workspace', 'list'],
  ];
  for (const args of commands) {
    assert.equal(await exports.operit_editor({ args: args.join(' ') }), `host-output:${JSON.stringify(args)}`);
  }
  assert.deepEqual(calls, commands);
});

/** Preserves JSON payloads, whitespace, quotes, Unicode, and paths as separate arguments. */
test('operit_editor preserves quoted arguments and JSON in a command string', async () => {
  const calls = [];
  const exports = editor(async args => { calls.push(Array.from(args)); return ''; });
  const args = ['package', 'exec', 'sample:hello_world', JSON.stringify({
    name: '世界', text: '  a \"quoted\" line\n第二行  ', path: 'C:\\Users\\test folder\\main.ts',
  })];
  await exports.operit_editor({ args: `package exec sample:hello_world '${args[3]}'` });
  await exports.main({ args: `package exec sample:hello_world ${JSON.stringify(args[3])}` });
  await exports.main({ args: String.raw`  package  import "C:\My Packages\sample.js"  ` });
  await exports.main({ args: `chat send -- '  hello world  ' ""` });
  assert.deepEqual(calls, [args, args,
    ['package', 'import', String.raw`C:\My Packages\sample.js`],
    ['chat', 'send', '--', '  hello world  ', ''],
  ]);
});

/** Rejects misleading legacy input and malformed arguments before reaching the host. */
test('operit_editor rejects query and invalid args without executing anything', async () => {
  const calls = [];
  const exports = editor(async args => { calls.push(args); return 'must not run'; });
  const inputs = [
    undefined, null, [], 'package list', {}, { query: '启用插件' },
    { query: '启用插件', args: 'package list' },
    { args: undefined }, { args: null }, { args: 1 }, { args: true },
    { args: ['package', 'list'] }, { args: '["package","list"]' },
    { args: `package import 'unterminated` }, { args: 'package show "unterminated' },
  ];
  for (const params of inputs) {
    await assert.rejects(exports.operit_editor(params), /operit_editor:/u);
  }
  assert.deepEqual(calls, []);
});

/** Neither host failures nor diagnostic output may become fabricated success responses. */
test('operit_editor preserves executor failure and never retries or falls back to a guide', async () => {
  for (const message of ['permission denied', 'Core command executor is not configured.', 'package not found']) {
    const failure = new Error(message);
    let calls = 0;
    const exports = editor(async () => { calls++; throw failure; });
    await assert.rejects(exports.operit_editor({ args: 'package list' }), error => error === failure);
    assert.equal(calls, 1);
  }
  const output = 'stderr: command failed\nstdout: diagnostic details';
  assert.equal(await editor(async () => output).operit_editor({ args: '' }), output);
});

/** Checks documented editor command arity against the current core command surface. */
test('editor command examples include current required arguments', async () => {
  const listed = await commands(source(guideDirectory + 'PLUGIN_CREATION_WORKFLOW.md'));
  const arity = new Map([
    ['package.help', 2], ['package.dir', 2], ['package.import', 3], ['package.delete', 3],
    ['package.list', 2], ['package.more', 2], ['package.load', 3], ['package.show', 3],
    ['package.enable', 3], ['package.disable', 3], ['package.use', 3], ['package.exec', 4],
    ['skill', 1], ['skill.dir', 2], ['skill.list', 2], ['skill.show', 3], ['skill.delete', 3], ['skill.load', 3], ['skill.visible', 4], ['skill.errors', 2],
    ['mcp.dir', 2], ['mcp.list', 2], ['mcp.show', 3], ['mcp.enable', 3], ['mcp.disable', 3], ['mcp.start', 3], ['mcp.tools', 3],
    ['model.list', 2], ['model.show', 3], ['model.function-list', 2], ['model.function-show', 3], ['model.function-set', 5],
    ['prefs.show', 2], ['prefs.thinking', 3], ['prefs.stream', 3], ['prefs.media-history', 4], ['prefs.mcp-timeout', 3],
    ['log.show', 2], ['log.package', 2], ['log.path', 2], ['log.clear', 2],
    ['tool', 1], ['tool.list', 3], ['tool.show', 3], ['tool.exec', 4],
    ['workspace', 1], ['workspace.list', 2], ['workspace.commands', 3], ['workspace.run', 4], ['workspace.create', 3], ['workspace.bind', 4],
  ]);
  assert.ok(listed.length > 10);
  for (const args of listed) {
    if (args.length === 0) continue; // Empty input requests the command help.
    const key = args.slice(0, 2).join('.');
    assert.equal(args.length, arity.get(key), JSON.stringify(args));
    const rust = source(`core/crates/command/core/src/commands/${args[0]}.rs`);
    if (args.length > 1 && args[1] !== 'help') {
      assert.match(rust, new RegExp(`"${args[1]}"`, 'u'), JSON.stringify(args));
    }
  }
});

/** Verifies workflow commands are explicit installation operations, not shell snippets. */
test('workflow documents installation, observed state, authorized replacement, and skill refresh', async () => {
  const text = source(guideDirectory + 'PLUGIN_CREATION_WORKFLOW.md');
  const listed = await commands(text);
  for (const expected of [
    ['package', 'import', '<artifact_host_path>'],
    ['package', 'enable', '<package_id>'],
    ['package', 'exec', '<runtime_package_name>:<tool_name>', '{}'],
    ['skill', 'delete', 'PackageBuilder'],
    ['skill', 'load', 'PackageBuilder'],
    ['skill', 'visible', 'PackageBuilder', 'true'],
  ]) {
    assert.ok(listed.some(actual => JSON.stringify(actual) === JSON.stringify(expected)), JSON.stringify(expected));
  }
  assert.match(text, /启用后重新读取.*真实.*enabled/u);
  assert.match(text, /直接调用.*package import.*不先卸载/u);
  assert.match(text, /获得用户确认后执行/u);
  assert.match(text, /不会自动覆盖它的附件/u);
  assert.match(text, /manifest 必须位于 ZIP 根目录/u);
  assert.match(source('plugins/types/v201/files.d.ts'), /function zip\(source: string, destination: string, include_root_directory\?: boolean\)/u);
  assert.match(text, /Tools\.Files\.zip\(sourceVfsPath, artifactVfsPath, false\)/u);
});

/** Checks each embedded command example contains a valid escaped JSON tool payload. */
test('first-script execution example preserves its declared name and JSON parameters', async () => {
  const text = source(guideDirectory + 'SCRIPT_DEV_GUIDE.md');
  const exec = (await commands(text)).filter(args => args[0] === 'package' && args[1] === 'exec');
  assert.deepEqual(exec, [['package', 'exec', 'MyNewScript:hello_world', '{"name":"世界"}']]);
  assert.deepEqual(JSON.parse(exec[0][3]), { name: '世界' });
  assert.match(text, /"name": "MyNewScript"/u);
  assert.match(text, /"typeRoots": \["\.\.\/types"\]/u);
  assert.match(text, /"include": \["src\/\*\*\/\*\.ts", "\.\.\/types\/v201\/\*\*\/\*\.d\.ts"\]/u);
});

/** Prevents setup from reporting success before reading the actual package state. */
test('creator setup verifies the editor state instead of interpreting status text', () => {
  const text = source('apps/flutter/app/lib/ui/features/packages/screens/QuickPluginCreatorSetupSupport.dart');
  assert.match(text, /\.enablePackage\(packageName: 'operit_editor'\);[\s\S]*\.isPackageEnabled\(packageName: 'operit_editor'\);[\s\S]*if \(!editorEnabled\) \{[\s\S]*throw StateError\([\s\S]*success: true/u);
  assert.doesNotMatch(text, /\.contains\(/u);
  const dialog = source('apps/flutter/app/lib/ui/features/packages/dialogs/QuickPluginCreatorDialog.dart');
  assert.match(dialog, /发送草稿后才开始开发/u);
  assert.match(dialog, /不会自动生成、安装或发布插件/u);
  assert.match(dialog, /准备并前往聊天/u);
});

/** Type-checks the first-script example against the documented config and real bundled types. */
test('first-script TypeScript example passes the documented strict configuration', () => {
  const text = source(guideDirectory + 'SCRIPT_DEV_GUIDE.md');
  const configurations = Array.from(text.matchAll(/```json\n([\s\S]*?)\n```/gu));
  const config = JSON.parse(configurations[1][1]);
  const projectDirectory = path.join(root, 'plugins/__package_builder_type_contract__');
  const virtualFile = path.join(projectDirectory, 'src/my_new_script.ts');
  const chapter = text.slice(text.indexOf('### 步骤 3: 编写主体逻辑'));
  const example = /```typescript\n([\s\S]*?)\n```/u.exec(chapter)[1];
  const converted = ts.convertCompilerOptionsFromJson(config.compilerOptions, projectDirectory);
  assert.deepEqual(converted.errors, []);
  const options = { ...converted.options, noEmit: true };
  const host = ts.createCompilerHost(options);
  const originalGetSourceFile = host.getSourceFile.bind(host);
  /** Supplies only the in-memory example while loading all real declarations normally. */
  host.getSourceFile = (fileName, languageVersion, onError, shouldCreateNewSourceFile) => {
    if (path.resolve(fileName) === virtualFile) {
      return ts.createSourceFile(fileName, example, languageVersion, true);
    }
    return originalGetSourceFile(fileName, languageVersion, onError, shouldCreateNewSourceFile);
  };
  const program = ts.createProgram([virtualFile, path.join(root, 'plugins/types/v201/index.d.ts')], options, host);
  const diagnostics = ts.getPreEmitDiagnostics(program);
  assert.deepEqual(diagnostics.map(diagnostic => ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n')), []);
});

/** Type-checks the actual executable editor against the bundled host SDK declarations. */
test('operit_editor passes strict TypeScript checking with the real SDK types', () => {
  const program = ts.createProgram([path.join(root, editorPath)], {
    target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS,
    strict: true, skipLibCheck: true, noEmit: true, types: [],
  });
  const diagnostics = ts.getPreEmitDiagnostics(program);
  assert.deepEqual(diagnostics.map(diagnostic => ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n')), []);
});

/** Checks both WebView contracts can be used with the matching UI factory. */
test('generated WebView types preserve the 2.0.0 and 2.0.1 contracts', () => {
  const options = {target: ts.ScriptTarget.ES2020, strict: true, skipLibCheck: true, noEmit: true, types: []};
  for (const [directory, completion, state] of [
    ['v200', 'void', 'ComposeWebViewState | null | undefined'],
    ['v201', 'Promise<void>', 'Promise<ComposeWebViewState | null | undefined>'],
  ]) {
    const virtualFile = path.join(root, 'plugins/types', directory, '__webview_contract_test__.ts');
    const example = `
      import type { ComposeDslContext, ComposeWebViewState } from './compose-dsl';
      declare const context: ComposeDslContext;
      const controller = context.createWebViewController('web');
      const result: ${completion} = controller.reload();
      const state: ${state} = controller.getState();
      const writes: (${directory === 'v201' ? 'Promise<void>' : 'Promise<void> | void'})[] = [
        context.setEnv('name', 'value'), context.setEnvs({name: 'value'}),
        context.navigate('settings'), context.showToast('done'),
      ];
      context.UI.WebView({ controller });
    `;
    const host = ts.createCompilerHost(options);
    const getSourceFile = host.getSourceFile.bind(host);
    host.getSourceFile = (fileName, languageVersion, ...args) => path.resolve(fileName) === virtualFile
      ? ts.createSourceFile(fileName, example, languageVersion, true)
      : getSourceFile(fileName, languageVersion, ...args);
    const program = ts.createProgram([virtualFile], options, host);
    assert.deepEqual(ts.getPreEmitDiagnostics(program).map(diagnostic => ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n')), [], directory);
  }
});

/** Keeps API support and platform scope explicit in every author-facing entry point. */
test('creation materials distinguish v2 portability from incomplete Android-oriented v1 compatibility', async () => {
  for (const file of documents) {
    const text = source(file);
    assert.match(text, /Operit2 的 ToolPkg API 支持版本为 `2\.0\.0` 和 `2\.0\.1`/u, file);
    assert.match(text, /对 `1\.0\.0` 和 `1\.0\.1` 的加载支持并不完整/u, file);
    assert.match(text, /Operit1 完整支持 ToolPkg API `1\.0\.0` 和 `1\.0\.1`/u, file);
    assert.match(text, /主要面向 Android，是旧版 API 形式/u, file);
    assert.match(text, /"api_version": "2\.0\.1"/u, file);
    assert.match(text, /基本所有公共接口.*跨平台兼容/u, file);
    assert.match(text, /平台特异接口.*其他平台/u, file);
  }
  for (const text of [source(promptPath)]) {
    assert.match(text, /显式声明 api_version 为 2\.0\.1/u);
    assert.match(text, /1\.0\.0 和 1\.0\.1 的加载支持并不完整/u);
    assert.match(text, /Operit1 完整支持 1\.0\.0 和 1\.0\.1/u);
    assert.match(text, /主要面向 Android，是旧版 API 形式/u);
    assert.match(text, /平台特异接口.*其他平台/u);
  }
  const manifest = /```json\n([\s\S]*?)\n```/u.exec(source(guideDirectory + 'TOOLPKG_FORMAT_GUIDE.md'));
  const parsed = JSON.parse(manifest[1]);
  assert.equal(parsed.schema_version, 1);
  assert.equal(parsed.api_version, '2.0.1');
  assert.notEqual(parsed.version, parsed.api_version);
  assert.match(source(guideDirectory + 'TOOLPKG_FORMAT_GUIDE.md'), /\| `api_version` \| string \|/u);
  assert.match(source('plugins/docs/V1_COMPATIBILITY.md'), /loading compatibility[\s\S]*is incomplete/u);
});
