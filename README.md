# NetNewsWire · Windows

[NetNewsWire](https://github.com/Ranchero-Software/NetNewsWire) 的非官方 Windows 移植，使用 Rust 重写阅读器逻辑和界面。应用采用 [longbridge/nsh](https://github.com/longbridge/nsh) 的 Win32、Direct2D 和 DirectWrite 后端。只提供本地订阅和 Feedly 两种来源。项目与 NetNewsWire、Feedly 官方均无隶属关系。

## 开始使用

支持 Windows 10 1809 及以上版本和 Windows 11，当前目标为 x64。Feedly 还需要 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。

1. 将便携包完整解压，运行 `netnewswire-windows.exe`。若包内有 `WebView2Loader.dll`，请将它留在程序旁。
2. 选择「添加订阅」，输入 RSS、Atom、JSON Feed 或支持自动发现的网站地址。可以输入文件夹名称，或稍后在文章列表上方编辑。
3. 用「导入 OPML」批量添加本地订阅。导入会请求文件中的订阅网址，请使用可信的 OPML。导出保存本地订阅和文件夹，不包含文章、阅读状态或 Feedly 数据。
4. 从侧栏选择「今天」「未读」「星标」、账户、文件夹或单个订阅。搜索作用于当前列表的来源、标题和正文。「全部已读」只影响当前列表，执行前显示数量并要求确认。

本地订阅在启动时刷新，阅读器打开时每 15 分钟自动刷新。支持 HTTP 条件请求和离线缓存。单次下载上限为 8 MiB，每个订阅源单次最多处理 1,000 条。取消订阅会移除该源在本机的全部文章，包括星标文章。

文章在 nsh 的原生 TextView 中排版，保留常用标题、列表、引用、代码和链接。阅读器不执行文章脚本，不加载远程图片。可用「原文 ↗」在系统浏览器中阅读完整网页。

| 快捷键 | 操作 |
| --- | --- |
| Ctrl + N | 添加本地订阅 |
| Ctrl + R | 刷新本地订阅 |
| Alt + ↑ / ↓ | 上一篇 / 下一篇 |

## Feedly 网页会话（实验性）

从「登录 / 同步 Feedly」打开 nsh WebView2。在 Feedly 完成登录，确认顶部显示 `https://feedly.com` 后点击「同步到阅读器」。再次点击同步会提交本机待同步的已读、未读、星标与取消星标操作。订阅的增删在 Feedly 网页内进行。

- WebView2 自行保存和发送 Cookie。仅在用户发起同步时，应用在 Feedly 顶层页面内通过同源请求访问 profile、collections、streams/contents 和 markers。程序不提取 Cookie、密码、浏览器令牌或其他客户端的密钥。
- 同步依赖 Feedly 接受网页会话，未获官方 API 兼容性保证。部分登录提供方会限制嵌入式浏览器。若返回 401、403、登录页或其他不兼容响应，应用会报告错误。登录成功不代表接口接受 Cookie，此时仍可在 Feedly 网页中阅读，也可将自行导出的 OPML 导入本地。
- 每次同步最多请求 10 页，每页请求最近 10 篇文章，每篇最多读取 24,000 个 UTF-16 代码单元的正文。只导入能匹配订阅列表的文章。同一源属于多个文件夹时显示第一个文件夹。远端取消订阅不会删除本地已缓存的旧数据。
- 本机只关联一个 Feedly 账户。切换账号前先同步需要保留的更改，在网页中退出，再选择「清除本地缓存」。该操作会丢弃本地 Feedly 文章与待同步操作，不会删除本地订阅，也不会注销网页会话。
- 真实账户登录、Cookie 授权及在线读写仍需在 Windows 验证。模拟测试只覆盖会话边界、请求格式和本地同步逻辑。

## 数据位置

- SQLite 资料库位于 `%LOCALAPPDATA%\rss-reader\NetNewsWire\data\library.sqlite`。订阅链接和文章保存在本机，未单独加密。
- WebView2 独立配置目录位于 `%LOCALAPPDATA%\io.github.0xruth1ezz.rssreader\WebView2`。请勿分享该目录。完全关闭应用之后再备份或移除本地数据。

## 从源码构建

安装 [Rust 稳定版](https://rustup.rs/)（1.97 或更新版本）、Visual Studio 2022 或更新的 C++ 桌面开发工具和 Windows SDK。建议在 x64 Native Tools Command Prompt 或 Developer PowerShell 中使用 MSVC 工具链。

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\netnewswire-windows.exe
```

MSVC 版本由 nsh 静态链接 WebView2 Loader。使用 LLVM-MinGW 交叉编译的便携版依赖同目录下的 Microsoft x64 WebView2Loader.dll。两者都需要安装 WebView2 Runtime 才能访问 Feedly。

## 测试

```sh
cargo fmt --check
cargo test --locked
node --test tests/feedly.test.mjs
```

Rust 测试使用临时数据库、本机 HTTP 测试源和 nsh Headless 驱动。JavaScript 测试使用 Node.js 22 或更新版本的内置测试框架及模拟响应，无需真实 Feedly 账户。Node.js 仅用于测试。

## 实现与来源

- `src/ui.rs` 定义三栏视图、工具栏、原生正文和 WebView2 宿主。
- `src/state.rs` 协调界面、异步网络操作、OPML 和刷新。
- `src/db.rs` 保存订阅、文章和待确认的状态更新。
- `src/local.rs` 处理订阅发现、解析、正文过滤和 OPML。
- `src/feedly.rs` 与 `src/feedly.js` 实现会话内同步。接口字段和标记语义参考 [NetNewsWire 的 Feedly 模块](https://github.com/Ranchero-Software/NetNewsWire/tree/main/Modules/Account/Sources/Account/Feedly)。原项目许可见 [LICENSE-NetNewsWire](LICENSE-NetNewsWire)。

当前实现覆盖核心阅读流程，尚未实现上游的全部功能。
