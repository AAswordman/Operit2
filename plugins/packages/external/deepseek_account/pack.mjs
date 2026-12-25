import { build } from 'esbuild';
import { zipSync } from 'fflate';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const root = new URL('./', import.meta.url);
const { outputFiles: [main] } = await build({
  absWorkingDir: fileURLToPath(root), entryPoints: ['src/main.ts'], bundle: true,
  write: false, platform: 'browser', format: 'cjs', target: 'es2020',
});
const files = { 'dist/main.js': main.contents };
for (const name of ['manifest.json', 'README.md', 'src/main.ts']) {
  files[name] = await readFile(new URL(name, root));
}
await mkdir(new URL('dist/', root), { recursive: true });
await writeFile(new URL('dist/deepseek_account.toolpkg', root), zipSync(files, { mtime: new Date(1980, 0, 1) }));
