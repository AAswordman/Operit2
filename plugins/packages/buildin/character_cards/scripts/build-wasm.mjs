import { execFile } from "node:child_process";
import { copyFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);
const root = new URL("../", import.meta.url);

/** Builds the image codec into the plugin's declared resource directory. */
async function buildAvatar() {
  const target = new URL("../../../../target/character-avatar/", root);
  await run("cargo", ["build", "--release", "--locked", "--target", "wasm32-unknown-unknown",
    "--manifest-path", "vendor/avatar/Cargo.toml", "--target-dir", fileURLToPath(target)], { cwd: root });
  await copyFile(new URL("wasm32-unknown-unknown/release/avatar.wasm", target), new URL("resources/avatar.wasm", root));
}

/** Builds the independent plugin-owned modules before their resources are packaged. */
export async function buildWasm() {
  const repository = new URL("../../../../../", import.meta.url);
  const python = fileURLToPath(new URL(process.platform === "win32" ? ".venv/Scripts/python.exe" : ".venv/bin/python", repository));
  await Promise.all([buildAvatar(), run(python, [fileURLToPath(new URL("vendor/usearch/build.py", root))])]);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await buildWasm();
