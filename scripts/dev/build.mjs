import { execFileSync } from 'node:child_process';
import { randomInt } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const scripts = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const root = resolve(scripts, '..');
const tauri = join(root, 'src-tauri');
const target = join(tauri, 'target', 'dev-build');
const lastPatchPath = join(target, 'last-patch');
const require = createRequire(import.meta.url);

const config = JSON.parse(await readFile(join(tauri, 'tauri.conf.json'), 'utf8'));
const [major, minor, releasePatch] = config.version.split(/[.-]/, 3).map(Number);
const lastPatch = await readFile(lastPatchPath, 'utf8').catch((error) => {
  if (error.code !== 'ENOENT') throw error;
  return undefined;
});

let patch;
do {
  patch = randomInt(0x10000);
} while (patch === releasePatch || String(patch) === lastPatch);

const label = `${patch.toString(16).toUpperCase().padStart(4, '0')}-Dev`;
const installerVersion = `${major}.${minor}.${patch}`;
const override = {
  version: `${installerVersion}-${label}`,
  bundle: {
    windows: { allowDowngrades: true, wix: { version: installerVersion } },
  },
};

console.log(`Building ${label} (MSI ${installerVersion})`);
const options = { cwd: root, stdio: 'inherit' };
execFileSync(process.execPath, [join(scripts, 'prepare.mjs')], options);
execFileSync(process.execPath, [
  require.resolve('@tauri-apps/cli/tauri.js'),
  'build', '--bundles', 'msi', '--config', JSON.stringify(override),
], {
  ...options,
  env: { ...process.env, CARGO_TARGET_DIR: target, NOOKITS_DEV_VERSION: label },
});

await mkdir(target, { recursive: true });
await writeFile(lastPatchPath, String(patch));
