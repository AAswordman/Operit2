import { readFile, readdir, writeFile } from "node:fs/promises";
import { zipSync } from "fflate";

const manifest = JSON.parse(await readFile("manifest.json", "utf8"));
const files = { "manifest.json": await readFile("manifest.json") };
for (const resource of manifest.resources) files[resource.path] = await readFile(resource.path);
if (manifest.public_api !== "src/api.ts") throw new Error("Workflow public_api must identify src/api.ts");
files[manifest.public_api] = await readFile(manifest.public_api);

// Only ship modules owned by current sources, even when dist contains stale output.
for (const file of await readdir("src", { recursive: true })) {
  if (!file.endsWith(".ts")) continue;
  const path = "dist/" + file.replaceAll("\\", "/").replace(/\.ts$/, ".js");
  files[path] = await readFile(path);
}
await writeFile("dist/workflow.toolpkg", zipSync(files, { mtime: new Date(1980, 0, 1) }));
