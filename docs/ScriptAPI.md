# Nookits Script API

English | [简体中文](ScriptAPI_ZHCN.md) · [Home](../README.md)

## Script Entry Point

Choose **Open scripts folder** from the tray menu and save a `.js` file there. Its filename without the extension becomes the menu label. You can organize scripts into up to two levels of subfolders. Write a single `function (main) { … }` or `async function (main) { … }`; Nookits calls it for you. Do not add `export` or call the function yourself.

| Member | Description |
| --- | --- |
| `main.dataDir` | Absolute path to `.nookits` in your home directory. |
| `main.scriptsDir` | Absolute path to this script's parent folder, also its working directory. |
| `main.scriptPath` | Absolute path to this script file. |
| `main.require(id)` | Loads Node.js modules. Relative paths resolve from this script file. |
| `main.dialog(options)` | Opens an always-on-top dialog next to the tray. Await it to receive the result. |
| `main.storage` | Reads and writes persistent JSON data for the current script. |
| `main.scheduler` | Registers, lists, and removes schedules for the current script. |
| `main.trigger` | `{ id, handler, payload, scheduledAt }` in scheduled runs; `undefined` in tray runs. |

Only run scripts you trust. Console output and uncaught errors appear in `.nookits/runtime.log`. Each script has five minutes to finish, including time spent waiting for a dialog.

## Persistent Storage

- `await main.storage.get(key)` returns the stored JSON value, or `undefined` for a missing key. A stored `null` is returned as `null`.
- `await main.storage.set(key, value)` atomically replaces the value and resolves after saving it.
- `await main.storage.update(key, updater)` passes the current value to `updater`, stores its result, and returns the new value. Concurrent writes can cause the updater to run again. Do not perform external actions or write to storage in an updater.

Keys must be 1–256 UTF-8 bytes. The script defines the JSON structure and its migrations. Data files mirror the script's relative path with `.json` in place of `.js`: `.nookits/scripts/demo/mock.js` uses `.nookits/data/demo/mock.json`. Moving or renaming the script does not migrate its data or schedules. Do not edit the data files directly or store login credentials there.

## Background Scheduling

Manual-only scripts can keep their original function entry point. To register background work, use an object with `run` and `handlers`. The tray calls `run(main)`. When a registration is due, Nookits starts a separate process and calls only the named `handlers[name](main, payload)`.

```javascript
({
  async run(main) {
    await main.scheduler.register({
      id: 'sample',
      handler: 'record',
      payload: { key: 'runs' },
      rule: { type: 'randomInterval', minMs: 60_000, maxMs: 120_000 },
    });
  },
  handlers: {
    async record(main, { key }) {
      await main.storage.update(key, (count) => (count ?? 0) + 1);
    },
  },
})
```

| Rule | Behavior |
| --- | --- |
| `{ type: 'once', at: '2027-01-01T01:00:00Z' }` | Attempts one run at an RFC 3339 timestamp. If Nookits was closed, it attempts the run after startup. The registration is removed before launch. |
| `{ type: 'daily', time: '09:00:00', utcOffsetMinutes: 480 }` | Runs daily at a fixed UTC offset, defaulting to `0`; it does not follow daylight saving time. Runs missed while Nookits was closed are skipped. |
| `{ type: 'randomInterval', minMs: 60_000, maxMs: 120_000 }` | Samples once at registration and once after each execution finishes. Bounds are inclusive, from one second through 365 days. Persisted due times survive restarts, but interrupted executions are not replayed. |

`await main.scheduler.register({ id, handler, payload, rule })` returns the ID and replaces any registration with the same ID for that script. IDs and handler names accept 1–80 ASCII letters, digits, `.`, `_`, or `-`; omitted `payload` defaults to `null`. `await main.scheduler.list()` returns the current script's registrations with `nextRunAt`, which is `null` while a random-interval execution is in progress. `await main.scheduler.remove(id)` returns `true` after removing and saving an existing registration, or `false` if it does not exist.

Users can also remove any registration in the tray's **Background tasks** menu. Removing a registration prevents future launches but does not stop an active execution. Manual and scheduled executions of the same script do not overlap. Schedules trigger only while Nookits runs. Active registrations are saved in `.nookits/cronThreads.json`; execution history stays in `runtime.log`. Manage registrations through the API or tray rather than editing the file. Each script API request accepts up to 1 MiB of JSON parameters.

## Dialog Options

| Option | Type | Description |
| --- | --- | --- |
| `title` | `string` | Required non-blank title, up to 120 Unicode code points. |
| `text` | `string` | Optional plain text. Line breaks are preserved. |
| `image` | `{ src: string, alt: string }` | Optional image with alternative text. Use a PNG, JPEG, GIF, or WebP Base64 data URL. |
| `fields` | `Field[]` | Optional built-in form, up to 32 fields. Do not combine a non-empty list with `html`. |
| `html` | `string` | Optional non-blank custom HTML. Can be combined with `text` and `image`. |

### Built-In Fields

| Property | Type | Description |
| --- | --- | --- |
| `name` | `string` | Required result key: non-blank, unique within `fields`, and up to 100 UTF-8 bytes. |
| `label` | `string` | Required non-blank label. |
| `type` | `string` | Required: `text`, `textarea`, `number`, `password`, `checkbox`, or `select`. |
| `required` | `boolean` | Defaults to `false`. Set to `true` to require a valid value before confirmation. |
| `value` | `string` | Optional initial value. Use `'on'` to precheck a checkbox or a matching choice for a select. |
| `choices` | `string[]` | Required for `select`; provide at least one choice. |

### Custom HTML

Use elements such as `section`, `p`, `figure`, `img`, `label`, `input`, `textarea`, and `select`, with inline styles as needed. The dialog supplies the form and buttons. Give each submitted control a `name` and wrap it in its `label`. Supported `input` types are `text`, `email`, `number`, `password`, `checkbox`, and `radio`.

Custom HTML does not execute JavaScript or load remote content. Images use the same data URL formats as `image.src`. The dialog omits unsupported elements and attributes.

### Results and Limits

- `main.dialog(options)` returns a `Promise<Record<string, string | string[]> | null>`.
- Confirmation returns an object keyed by control name. Single values are strings, including numbers; repeated names produce arrays of strings. Unchecked checkboxes and disabled controls are omitted. A display-only dialog returns `{}` when confirmed.
- Cancel, `Esc`, or closing the window returns `null`.
- Only one dialog can be open across Nookits. Await it before opening another. Invalid options or an already open dialog reject the Promise.
- Serialized options are limited to 1 MiB, including images. Submitted values are limited to 64 KiB as JSON.

## Examples

### Save a Note

```javascript
async function (main) {
  const result = await main.dialog({
    title: 'Save a note',
    fields: [{ name: 'note', label: 'Note', type: 'textarea', required: true }],
  });
  if (result === null) return;
  const fs = main.require('node:fs');
  const path = main.require('node:path');
  fs.writeFileSync(path.join(main.dataDir, 'note.txt'), result.note, 'utf8');
  await main.dialog({ title: 'Note saved', text: 'Saved as note.txt.' });
}
```

### Show an Image with an HTML Form

Put a small PNG named `preview.png` next to this script before running it.

```javascript
async function (main) {
  const fs = main.require('node:fs');
  const path = main.require('node:path');
  const png = fs.readFileSync(path.join(main.scriptsDir, 'preview.png'), 'base64');
  const result = await main.dialog({
    title: 'Image preview',
    image: { src: `data:image/png;base64,${png}`, alt: 'Preview image' },
    html: `<section style="padding:12px">
      <label>Caption <input name="caption" type="text" required></label>
    </section>`,
  });
  if (result !== null) console.log(result.caption);
}
```

More examples: [Included scripts](../assets/example).
