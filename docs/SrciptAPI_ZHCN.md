# Nookits 脚本 API

[English](SrciptAPI.md) | 简体中文 · [返回首页](../README_ZHCN.md)

## 脚本入口

在托盘菜单选择 **打开脚本目录**，保存一个 `.js` 文件。菜单显示不带扩展名的文件名，最多支持两层子文件夹。脚本只需定义一个 `function (main) { … }` 或 `async function (main) { … }`，由 Nookits 调用。不要添加 `export` 或自行调用函数。

| 成员 | 说明 |
| --- | --- |
| `main.dataDir` | 用户主目录下 `.nookits` 的绝对路径。 |
| `main.scriptsDir` | 当前脚本所在文件夹的绝对路径，也是脚本的工作目录。 |
| `main.scriptPath` | 当前脚本文件的绝对路径。 |
| `main.require(id)` | 加载 Node.js 模块。相对路径以当前脚本文件为基准。 |
| `main.dialog(options)` | 在托盘旁打开对话框，用 `await` 获取结果。 |

请仅运行可信脚本。控制台输出和未捕获错误可在 `.nookits/runtime.log` 中查看。每次脚本运行限时 5 分钟，包括等待对话框操作的时间。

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
