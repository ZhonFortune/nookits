# Nookits - 轻量脚本工具

![Nookits](assets/banner.png)

<br>[English](README.md) | 简体中文<br>

Nookits 是一款常驻 Windows 系统托盘的轻量脚本工具。把常用 JavaScript 脚本放进文件夹，就能从托盘菜单一键运行，方便处理生成密码、整理文件等日常任务。

- 无需安装任何运行环境，直接运行脚本。
- 本地使用，数据保存在自己的电脑上。
- 从托盘菜单直接运行脚本。
- 添加、重命名或删除脚本后，菜单自动更新。
- 支持多语言和开机启动。

## 示例默认脚本

| 样例                      | 功能                                               |
| ------------------------- | -------------------------------------------------- |
| Gen 64Bit Token           | 生成 64 个字符的大小写字母与数字密钥，复制到剪贴板 |
| Gen 16Bit Random Password | 生成 16 个字符的大小写字母密码，复制到剪贴板       |

## 添加自己的脚本

打开脚本目录，新建一个 `.js` 文件，以自己希望在菜单中看到的名称命名，例如 `记录时间.js`：

```javascript
function (main) {
  const fs = main.require('node:fs');
  const path = main.require('node:path');
  fs.writeFileSync(
    path.join(main.dataDir, 'time.txt'),
    new Date().toLocaleString(),
    'utf8',
  );
}
```

保存后，托盘菜单会出现 **记录时间**。点击运行，即可在 `.nookits/` 中生成 `time.txt`。

脚本使用 `function (main) { }` 作为入口，也支持 `async function (main) { }`。`main.dataDir` 是应用数据目录，`main.scriptsDir` 是脚本目录，`main.require()` 用于加载模块。更多示例见 [assets/example](assets/example)。

脚本修改后，下次运行即生效。删除脚本即可从菜单中移除，后续启动会保留这些修改。请仅运行可信脚本；运行失败时，可查看 `.nookits/runtime.log`。

## 打开脚本对话框

使用 `await main.dialog(options)` 在托盘旁打开对话框。将任一示例保存为脚本目录中的 `.js` 文件，再从托盘菜单运行。

**内置表单**

```javascript
async function (main) {
  const result = await main.dialog({
    title: '保存便笺',
    text: '输入要保存的内容。',
    fields: [{ name: 'note', label: '便笺', type: 'textarea', required: true }],
  });
  if (result === null) return;
  const fs = main.require('node:fs');
  const path = main.require('node:path');
  fs.writeFileSync(path.join(main.dataDir, 'note.txt'), result.note, 'utf8');
}
```

**自定义 HTML**

```javascript
async function (main) {
  const result = await main.dialog({
    title: '选择问候语',
    html: `<section style="display:grid; gap:12px">
      <p>选择要使用的问候语。</p>
      <label>问候语 <select name="greeting">
        <option>你好</option><option>欢迎</option>
      </select></label>
    </section>`,
  });
  if (result !== null) console.log(result.greeting);
}
```

- 设置 `title`，可选 `text` 和 `image: { src, alt }`。图片使用 PNG、JPEG、GIF 或 WebP 的 Base64 数据 URL，自定义 HTML 中的图片也使用此格式。
- 使用 `fields` 配置 `text`、`textarea`、`number`、`password`、`checkbox` 和 `select` 控件。`select` 的 `choices` 为字符串数组；默认值用字符串 `value`，复选框用 `'on'` 表示默认选中。
- 使用 `html` 代替 `fields`，可自定义布局、内联样式和命名控件。HTML 不运行 JavaScript，也不加载远程内容。
- 确定后返回按字段名组织的数据：单个值为字符串，同名多值为字符串数组，未选中的复选框不返回。取消或关闭窗口返回 `null`。一次只打开一个对话框。

## 本地开发

```powershell
npm install
npm run dev
```

## 许可证

本项目采用 [MIT 许可证](LICENSE.md)。
