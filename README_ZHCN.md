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

在托盘菜单选择 **打开脚本目录**，将示例保存为 `你好.js`，再从托盘菜单点击 **你好**。

```javascript
async function (main) {
  await main.dialog({ title: '你好', text: '这是你的第一个 Nookits 脚本。' });
}
```

表单、图片、自定义 HTML 和更多示例见[脚本 API](docs/ScriptAPI_ZHCN.md)。

## 本地开发

```powershell
npm install
npm run dev
```

## 许可证

本项目采用 [MIT 许可证](LICENSE.md)。
