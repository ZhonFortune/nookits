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
| `main.dialog(options)` | Opens a dialog next to the tray. Await it to receive the result. |

Only run scripts you trust. Console output and uncaught errors appear in `.nookits/runtime.log`. Each script has five minutes to finish, including time spent waiting for a dialog.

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
