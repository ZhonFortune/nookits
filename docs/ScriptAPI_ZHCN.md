# Nookits 脚本 API

[English](ScriptAPI.md) | 简体中文 · [返回首页](../README_ZHCN.md)

## 脚本入口

在托盘菜单选择 **打开脚本目录**，保存一个 `.js` 文件。菜单显示不带扩展名的文件名，最多支持两层子文件夹。脚本只需定义一个 `function (main) { … }` 或 `async function (main) { … }`，由 Nookits 调用。不要添加 `export` 或自行调用函数。

| 成员 | 说明 |
| --- | --- |
| `main.dataDir` | 用户主目录下 `.nookits` 的绝对路径。 |
| `main.scriptsDir` | 当前脚本所在文件夹的绝对路径，也是脚本的工作目录。 |
| `main.scriptPath` | 当前脚本文件的绝对路径。 |
| `main.require(id)` | 加载 Node.js 模块。相对路径以当前脚本文件为基准。 |
| `main.dialog(options)` | 在托盘旁打开置顶对话框，用 `await` 获取结果。 |
| `main.storage` | 读取和写入当前脚本的持久化 JSON 数据。 |
| `main.scheduler` | 注册、查看和移除当前脚本的后台调度。 |
| `main.trigger` | 后台运行时为 `{ id, handler, payload, scheduledAt }`；托盘启动时为 `undefined`。 |

请仅运行可信脚本。控制台输出和未捕获错误可在 `.nookits/runtime.log` 中查看。每次脚本运行限时 5 分钟，包括等待对话框操作的时间。

## 持久化存储

- `await main.storage.get(key)`：读取 JSON 值。键不存在时返回 `undefined`，与已保存的 `null` 区分。
- `await main.storage.set(key, value)`：原子替换该键的 JSON 值，保存成功后才返回。
- `await main.storage.update(key, updater)`：将当前值交给 `updater`，保存并返回新值。发生并发修改时可能重新调用 `updater`，不要在回调内做外部操作或写入存储。

存储键必须为 1–256 UTF-8 字节。值使用 JSON 表示，结构和版本由脚本自行定义。数据文件保留脚本的相对目录，并将 `.js` 替换为 `.json`，例如 `.nookits/scripts/demo/mock.js` 对应 `.nookits/data/demo/mock.json`。重命名或移动脚本不会自动迁移数据或注册。不要直接修改数据文件或在其中保存登录凭据。

## 后台调度

仅需手动运行的脚本仍可使用原有函数入口。需要注册后台任务时，把脚本写成包含 `run` 和 `handlers` 的对象。`run(main)` 从托盘运行；到期后宿主另起进程，只调用指定的 `handlers[name](main, payload)`。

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

| 触发规则 | 行为 |
| --- | --- |
| `{ type: 'once', at: '2027-01-01T01:00:00Z' }` | 在 RFC 3339 时间点尝试运行一次。到期时 Nookits 如未运行，会在下次启动后尝试；执行前即从注册表移除。 |
| `{ type: 'daily', time: '09:00:00', utcOffsetMinutes: 480 }` | 按指定的固定 UTC 偏移每天运行一次；偏移默认 `0`，不随夏令时调整。关闭应用期间错过的日程不补跑。 |
| `{ type: 'randomInterval', minMs: 60_000, maxMs: 120_000 }` | 注册时和每次执行结束后分别抽取下一次间隔，含上下限，允许 1 秒至 365 天。已计算的触发时间在重启后保持不变；中断的执行不重放。 |

`await main.scheduler.register({ id, handler, payload, rule })` 返回注册 ID；同一脚本的同一 ID 会覆盖原注册。ID 和入口名支持 1–80 个英文字母、数字、`.`、`_` 或 `-`；省略 `payload` 时为 `null`。`await main.scheduler.list()` 返回当前脚本的注册和 `nextRunAt`，等待随机任务结束时该字段为 `null`。`await main.scheduler.remove(id)` 移除自己的注册，找到并保存移除结果后返回 `true`，不存在时返回 `false`。

用户也可以从托盘 **后台任务** 菜单移除任意注册。移除后不再启动该注册的执行，但已启动的执行继续。同一脚本的手动和后台执行不重叠。Nookits 运行时才会触发任务，注册和下次触发时间保存在 `.nookits/cronThreads.json`，执行历史留在 `runtime.log`。请通过接口或托盘管理注册，不要直接编辑注册表。每次脚本 API 请求最多接受 1 MiB 的 JSON 参数。

## 对话框参数

| 参数 | 类型 | 说明 |
| --- | --- | --- |
| `title` | `string` | 必填，不能为空白，最多 120 个 Unicode 码点。 |
| `text` | `string` | 可选，显示纯文本并保留换行。 |
| `image` | `{ src: string, alt: string }` | 可选，指定图片与替代文本。使用 PNG、JPEG、GIF 或 WebP 的 Base64 数据 URL。 |
| `fields` | `Field[]` | 可选，最多 32 个内置表单字段。非空列表不能与 `html` 一起使用。 |
| `html` | `string` | 可选，自定义 HTML，不能为空白。可与 `text`、`image` 一起使用。 |

### 内置表单字段

| 属性 | 类型 | 说明 |
| --- | --- | --- |
| `name` | `string` | 必填，作为返回值的键。不能为空白，在 `fields` 内不能重复，最多 100 个 UTF-8 字节。 |
| `label` | `string` | 必填，显示在控件旁的非空白标签。 |
| `type` | `string` | 必填，可用 `text`、`textarea`、`number`、`password`、`checkbox` 或 `select`。 |
| `required` | `boolean` | 默认为 `false`。设为 `true` 后，控件须通过校验才能提交。 |
| `value` | `string` | 可选，初始值。复选框用 `'on'` 表示默认选中，下拉框填写与选项匹配的值。 |
| `choices` | `string[]` | `select` 必填，至少提供一个选项。 |

### 自定义 HTML

支持 `section`、`p`、`figure`、`img`、`label`、`input`、`textarea`、`select` 等元素和内联样式。对话框已提供表单容器和按钮。为需要返回值的控件设置 `name`，并将控件放入对应的 `label`。支持的 `input` 类型为 `text`、`email`、`number`、`password`、`checkbox` 和 `radio`。

自定义 HTML 不执行 JavaScript，也不加载远程内容。图片格式与 `image.src` 相同。不支持的元素和属性不会渲染。

### 返回值与限制

- `main.dialog(options)` 返回 `Promise<Record<string, string | string[]> | null>`。
- 确定后返回以控件名为键的对象。单个值为字符串，包括数字字段；同名多值为字符串数组。未选中的复选框和禁用的控件不返回。纯展示对话框确认后返回 `{}`。
- 点取消、按 `Esc` 或关闭窗口，均返回 `null`。
- Nookits 同时只允许打开一个脚本对话框，打开下一个前须等待当前对话框结束。参数无效或已有对话框打开时，Promise 会拒绝。
- 序列化参数最多 1 MiB（含图片），表单结果序列化为 JSON 后最多 64 KiB。

## 示例

### 保存便笺

```javascript
async function (main) {
  const result = await main.dialog({
    title: '保存便笺',
    fields: [{ name: 'note', label: '便笺', type: 'textarea', required: true }],
  });
  if (result === null) return;
  const fs = main.require('node:fs');
  const path = main.require('node:path');
  fs.writeFileSync(path.join(main.dataDir, 'note.txt'), result.note, 'utf8');
  await main.dialog({ title: '便笺已保存', text: '已保存为 note.txt。' });
}
```

### 图片展示与 HTML 表单

运行前，将名为 `preview.png` 的小尺寸 PNG 图片放到脚本所在的文件夹。

```javascript
async function (main) {
  const fs = main.require('node:fs');
  const path = main.require('node:path');
  const png = fs.readFileSync(path.join(main.scriptsDir, 'preview.png'), 'base64');
  const result = await main.dialog({
    title: '图片预览',
    image: { src: `data:image/png;base64,${png}`, alt: '预览图片' },
    html: `<section style="padding:12px">
      <label>图片说明 <input name="caption" type="text" required></label>
    </section>`,
  });
  if (result !== null) console.log(result.caption);
}
```

更多示例：[内置脚本](../assets/example)。
