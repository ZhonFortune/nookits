import { readFileSync } from 'node:fs';
import { createJiti } from 'jiti';
import { createRequire } from 'node:module';
import { createInterface } from 'node:readline';
import path from 'node:path';

const REQUEST_PREFIX = '\x1eNOOKITS_REQUEST ';
const MAX_REQUEST_BYTES = 1024 * 1024;
const MAX_UPDATE_ATTEMPTS = 32;
const pending = new Map();
let nextRequest = 0;
let input;
let dialogPending = false;

function closeInput() {
  const reader = input;
  input = undefined;
  if (reader) {
    reader.close();
    process.stdin.unref?.();
  }
}

function finishRequest(id, error, value) {
  const request = pending.get(id);
  if (!request) return;
  pending.delete(id);
  if (!pending.size) closeInput();
  if (error) request.reject(error);
  else request.resolve(value);
}

function openInput() {
  process.stdin.ref?.();
  const reader = createInterface({ input: process.stdin, terminal: false, crlfDelay: Infinity });
  input = reader;
  function fail(error) {
    if (input !== reader) return;
    for (const id of pending.keys()) finishRequest(id, error);
  }
  reader.on('error', fail);
  reader.on('close', () => fail(new Error('Nookits closed the script connection.')));
  reader.on('line', (line) => {
    try {
      const reply = JSON.parse(line);
      finishRequest(reply.id, reply.error ? new Error(reply.error) : undefined, reply.value);
    } catch (error) {
      fail(error);
    }
  });
}

async function request(method, params) {
  const payload = JSON.stringify(params);
  if (payload === undefined || Buffer.byteLength(payload) > MAX_REQUEST_BYTES) {
    throw new Error('Script requests must contain JSON parameters that fit within 1 MiB.');
  }
  const id = String(++nextRequest);
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    if (!input) openInput();
    process.stdout.write(`\n${REQUEST_PREFIX}{"id":"${id}","method":"${method}","params":${payload}}\n`, (error) => {
      if (error) finishRequest(id, error);
    });
  });
}

async function dialog(options) {
  if (dialogPending) throw new Error('Await the current script dialog before opening another.');
  dialogPending = true;
  try {
    return await request('dialog', options);
  } finally {
    dialogPending = false;
  }
}

const storage = Object.freeze({
  async get(key) {
    const result = await request('storage', { operation: 'get', key });
    return result.found ? result.value : undefined;
  },
  async set(key, value) {
    if (value === undefined) throw new TypeError('Storage values must be JSON values.');
    await request('storage', { operation: 'set', key, value });
  },
  async update(key, updater) {
    if (typeof updater !== 'function') throw new TypeError('Provide a storage updater function.');
    for (let attempt = 0; attempt < MAX_UPDATE_ATTEMPTS; attempt++) {
      const current = await request('storage', { operation: 'get', key });
      const value = await updater(current.found ? current.value : undefined);
      if (value === undefined) throw new TypeError('Storage values must be JSON values.');
      if (await request('storage', { operation: 'compareAndSet', key, value, revision: current.revision })) return value;
    }
    throw new Error('Storage changed too often. Try the update again.');
  },
});

async function run() {
  const [script, dataDir, mode] = process.argv.slice(2);
  if (!script || !dataDir || !path.isAbsolute(script) || !path.isAbsolute(dataDir)) {
    throw new Error('An absolute script path and data directory are required.');
  }
  const jiti = createJiti(script, { fsCache: false, moduleCache: false });
  const source = readFileSync(script, 'utf8').replace(/^\uFEFF/, '').trim().replace(/;\s*$/, '');
  const entry = jiti.evalModule(`module.exports = (${source}\n);`, {
    filename: script,
    forceTranspile: true,
  });
  const manual = typeof entry === 'function' ? entry : entry?.run;
  if (typeof manual !== 'function') throw new TypeError('The script must contain a function or define a run function.');
  const handlers = typeof entry === 'object' ? entry.handlers : undefined;
  const handlerFor = (name) => {
    if (typeof name !== 'string' || !handlers || !Object.hasOwn(handlers, name) || typeof handlers[name] !== 'function') {
      throw new TypeError('The script does not define this scheduled handler.');
    }
    return handlers[name];
  };
  const trigger = mode === 'scheduled' ? Object.freeze(await request('context', null)) : undefined;
  const scheduler = Object.freeze({
    async register(registration) {
      handlerFor(registration?.handler);
      return request('scheduleRegister', registration);
    },
    async list() {
      return request('scheduleList', null);
    },
    async remove(id) {
      return request('scheduleRemove', id);
    },
  });
  const main = Object.freeze({
    dataDir,
    scriptsDir: path.dirname(script),
    scriptPath: script,
    require: createRequire(script),
    dialog,
    storage,
    scheduler,
    trigger,
  });
  if (trigger) await handlerFor(trigger.handler)(main, trigger.payload);
  else await manual(main);
}

run().catch((error) => {
  console.error(error instanceof Error ? error.stack : String(error));
  process.exitCode = 1;
});
