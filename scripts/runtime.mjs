import { readFileSync } from 'node:fs';
import { createJiti } from 'jiti';
import { createRequire } from 'node:module';
import { createInterface } from 'node:readline';
import path from 'node:path';

const DIALOG_PREFIX = '\x1eNOOKITS_DIALOG ';
const MAX_DIALOG_REQUEST_BYTES = 1024 * 1024;
let dialogPending = false;

async function dialog(options) {
  if (dialogPending) throw new Error('Await the current script dialog before opening another.');
  const payload = JSON.stringify(options);
  if (!payload || Buffer.byteLength(payload) > MAX_DIALOG_REQUEST_BYTES) {
    throw new Error('Dialog options are required and must fit within 1 MiB.');
  }

  dialogPending = true;
  const input = createInterface({ input: process.stdin, terminal: false, crlfDelay: Infinity });
  try {
    const response = await new Promise((resolve, reject) => {
      input.once('line', resolve);
      input.once('error', reject);
      input.once('close', () => reject(new Error('Nookits closed the dialog connection.')));
      process.stdout.write(`\n${DIALOG_PREFIX}${payload}\n`, (error) => {
        if (error) reject(error);
      });
    });
    const reply = JSON.parse(response);
    if (reply.error) throw new Error(reply.error);
    return reply.value;
  } finally {
    input.close();
    dialogPending = false;
  }
}

async function run() {
  const [script, dataDir] = process.argv.slice(2);
  if (!script || !dataDir || !path.isAbsolute(script) || !path.isAbsolute(dataDir)) {
    throw new Error('An absolute script path and data directory are required.');
  }
  const jiti = createJiti(script, { fsCache: false, moduleCache: false });
  const source = readFileSync(script, 'utf8').replace(/^\uFEFF/, '').trim().replace(/;\s*$/, '');
  const entry = jiti.evalModule(`module.exports = (${source}\n);`, { filename: script });
  if (typeof entry !== 'function') throw new TypeError('The script must contain a function.');
  await entry(Object.freeze({
    dataDir,
    scriptsDir: path.dirname(script),
    scriptPath: script,
    require: createRequire(script),
    dialog,
  }));
}

run().catch((error) => {
  console.error(error instanceof Error ? error.stack : String(error));
  process.exitCode = 1;
});
