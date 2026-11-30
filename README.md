# Nookits - Your scripts, one click away.

![Nookits](assets/banner.png)

<br>English | [简体中文](README_ZHCN.md)<br>

Nookits is a lightweight script tool that lives in the Windows system tray. Drop your JavaScript files into a folder and run them from the tray menu to handle everyday tasks such as generating passwords or organizing files.

- Run scripts without installing a separate runtime.
- Keep your data locally on your own computer.
- Launch scripts directly from the tray menu.
- See menu updates automatically when scripts are added, renamed, or removed.
- Choose your language and enable launch at login.

## Included Scripts

| Script                    | What it does                                                                                                                |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Gen 64Bit Token           | Generates a 64-character token containing uppercase letters, lowercase letters, and digits, then copies it to the clipboard |
| Gen 16Bit Random Password | Generates a 16-character password containing uppercase and lowercase letters, then copies it to the clipboard               |

## Add Your Own Scripts

In the tray menu, choose **Open scripts folder**. Save this example as `Hello.js`, then choose **Hello** in the tray menu.

```javascript
async function (main) {
  await main.dialog({ title: 'Hello', text: 'Your first Nookits script.' });
}
```

For forms, images, custom HTML, and more examples, see the [Script API](docs/SrciptAPI.md).

## Local Development

```powershell
npm install
npm run dev
```

## License

This project is licensed under the [MIT License](LICENSE.md).
