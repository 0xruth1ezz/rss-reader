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
| Ctrl + R | 刷新本地订阅和已连接的 Feedly 账户 |
| Alt + ↑ / ↓ | 上一篇 / 下一篇 |

## Feedly 原生同步（实验性）

**已知限制**　仅凭网页登录状态无法验证 Feedly API 身份。使用登录标记单独请求 `/v3/profile` 时，接口返回 HTTP 401 并要求授权令牌。当前版本只尝试使用会话 Cookie，未提供 OAuth 授权流程，不能保证双向同步可用。

如果登录窗口提示缺少 API 授权，可选「导入 OPML 到本地」，或在侧栏选择「导入 OPML」，打开自己从 Feedly 导出的 OPML 文件。导入后，应用会直接从订阅源获取文章，已读和星标保存在本机。

WebView2 只用于登录。订阅列表、文章和操作按钮都在 nsh 三栏界面中。后续 HTTP 请求由 Rust 客户端发出，不需要打开网页或运行网页同步脚本。

1. 在侧栏选择「登录 Feedly」，在独立的 InPrivate 窗口中完成登录。确认顶部显示 `https://feedly.com` 后，点击「登录完成，允许同步」。选择「取消」会关闭窗口，应用不会接收会话。
2. 阅读器检查当前登录窗口是否有可用的会话 Cookie。若只有登录标记、设备、统计或人机验证数据，阅读器会在窗口中说明原因。若取得可用会话，窗口会关闭，原生客户端尝试验证账户。验证成功后才会下载订阅与文章并提交该账户的待同步操作。
3. 连接期间，点击「同步 Feedly」可立即同步。点击「刷新」或按 Ctrl + R 会同时刷新本地订阅。阅读器每 15 分钟自动刷新。离线时对已读和星标的修改保留在本机，待下次成功同步时提交。
4. 用「添加 Feedly 订阅」填写订阅源网址与文件夹名称。若找不到对应文件夹，应用会尝试在 Feedly 创建它。选中订阅后可用「从 Feedly 文件夹移除」。确认移除会修改远端文件夹并清除该源的本地缓存，仍有未提交的修改时会保留缓存。
5. 「断开」会丢弃本机临时会话，保留已下载的文章和待同步操作。退出程序后再次连接需要重新登录。切换账户前，先同步需要保留的操作，再选择「清除 Feedly 缓存」。清除操作只删除本机 Feedly 缓存和待同步更改，不改变远端账户和本地 RSS 订阅。

尚未通过 Windows 实机的端到端同步验证。部分身份提供商会限制嵌入式登录。遇到 401、403、跳转、登录页或账户不匹配时，客户端停止同步并提示原因，保留本地数据。此版本不包含 Feedly 客户端密钥，也不会更改账户权限。

- 登录控件仅在用户确认后检查当前应用独立窗口中适用于 `https://feedly.com/v3/` 的 Secure Cookie。已知的统计、设备和人机验证 Cookie 会被排除。客户端仅在内存中保存会话，只访问上述 API 路径，不跟随重定向。不会读取系统浏览器的配置、密码或第三方登录站点的 Cookie。本地 RSS 请求使用独立的 HTTP 客户端。
- 每次请求最近 4 页，每页最多 25 篇。每篇正文取前 96,000 字节并保留完整的 UTF-8 字符。只导入能匹配订阅列表的文章。同一订阅在多个文件夹中时显示首个文件夹。在其他客户端取消订阅不会自动删除此处的旧缓存。

## 数据位置

- SQLite 资料库位于 `%LOCALAPPDATA%\rss-reader\NetNewsWire\data\library.sqlite`。订阅链接和文章保存在本机，未单独加密。
- WebView2 使用 `%LOCALAPPDATA%\rss-reader\NetNewsWire\cache\SignIn` 下的独立环境。升级自 0.1 的用户可能仍有旧的 `%LOCALAPPDATA%\io.github.0xruth1ezz.rssreader\WebView2` 目录，0.2 不会读取或删除它。请勿分享这些目录，备份或清理前请完全关闭应用。

## 从源码构建

安装 [Rust 稳定版](https://rustup.rs/)（1.97 或更新版本）、Visual Studio 2022 或更新的 C++ 桌面开发工具和 Windows SDK。建议在 x64 Native Tools Command Prompt 或 Developer PowerShell 中使用 MSVC 工具链。

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\netnewswire-windows.exe
```

MSVC 版本静态链接 WebView2 Loader。使用 LLVM-MinGW 交叉编译的便携版依赖同目录下的 Microsoft x64 WebView2Loader.dll。两者都需要安装 WebView2 Runtime 才能访问 Feedly。

## 测试

```sh
cargo fmt --check
cargo test --locked
```

Rust 测试使用临时数据库、本机 HTTP 测试源和 nsh Headless 驱动。Feedly 测试使用虚构的 Cookie 和内存中的 HTTP 响应，检查请求范围、分页、订阅变更、标记提交、会话失效和缓存保留。测试不会连接真实账户。

## 实现与来源

- `src/ui.rs` 定义三栏视图、工具栏、原生正文和登录弹窗。
- `src/state.rs` 协调界面、异步网络操作、OPML 和刷新。
- `src/db.rs` 保存订阅、文章和待确认的状态更新。
- `src/local.rs` 处理订阅发现、解析、正文过滤和 OPML。
- `src/feedly/login.rs` 实现 Windows 登录控件和临时会话交接。
- `src/feedly.rs` 实现原生 HTTP 客户端和同步。接口字段和标记语义参考 [NetNewsWire 的 Feedly 模块](https://github.com/Ranchero-Software/NetNewsWire/tree/main/Modules/Account/Sources/Account/Feedly)。原项目许可见 [LICENSE-NetNewsWire](LICENSE-NetNewsWire)。

当前实现覆盖核心阅读流程，尚未实现上游的全部功能。
