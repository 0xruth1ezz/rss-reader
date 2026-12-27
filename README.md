# NetNewsWire · Windows

[NetNewsWire](https://github.com/Ranchero-Software/NetNewsWire) 的非官方 Windows 移植，使用 Rust 重写阅读器逻辑和界面。应用采用 [longbridge/nsh](https://github.com/longbridge/nsh) 的 Win32、Direct2D 和 DirectWrite 后端。只提供本地订阅和 Feedly 两种来源。项目与 NetNewsWire、Feedly 官方均无隶属关系。

## 开始使用

支持 Windows 10 1809 及以上版本和 Windows 11，当前目标为 x64。Feedly 网页授权需要 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。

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

## Feedly 原生同步

**本仓库和便携包不含 Feedly 应用注册信息。** 未配置 OAuth 时，「登录 Feedly」会打开访问令牌输入框。配置了此应用的注册信息后才会打开 WebView2 授权窗口。0.3.0 已通过模拟测试，尚未用已注册的客户端验证真实授权和续期。

| 连接方式 | 到期处理 |
| --- | --- |
| WebView2 完成 OAuth 授权并获得刷新令牌 | 在当前运行期间自动续期 |
| OAuth 仅返回访问令牌 | 失效后需要重新登录 |
| 手动输入 Feedly 签发的 API 访问令牌 | 失效后需要提供新的令牌 |

### 使用阅读器

1. 点击侧栏「登录 Feedly」。授权模式下，在 Feedly 页面完成登录和授权后窗口自动关闭。手动模式下，在隐藏输入内容的字段里只填访问令牌，点击「连接并同步」。不要输入密码、Cookie、整个请求头或客户端密钥。
2. 原生客户端首先验证账户，然后读取订阅和文章，再提交该账户待同步的已读和星标更改。侧栏显示能否自动续期。点击「同步 Feedly」立即同步，点击「刷新」或按 Ctrl + R 同时刷新本地订阅。每 15 分钟自动刷新一次。
3. 添加 Feedly 订阅时请填写订阅源网址和文件夹。若文件夹不存在，客户端会尝试创建它。「从 Feedly 文件夹移除」会修改远端文件夹，确认后清除该源本地缓存。若仍有尚未提交的修改，客户端会保留缓存。
4. 「断开」或退出程序会丢弃内存中的令牌，重新启动后需再次连接。已下载文章和待同步操作保留在本地。切换账户前先提交需要保留的修改，再选择「清除 Feedly 缓存」。清除只影响本机 Feedly 资料库。
5. 没有可用授权时，可以选择「导入 OPML 到本地」。阅读器会直接从订阅源获取文章，已读和星标仅保存在本机。

每次最多请求 4 页，每页最多 25 篇。每篇正文最多取 96,000 字节，并保留完整的 UTF-8 字符。只导入能匹配订阅列表的文章。同一订阅在多个文件夹中时显示首个文件夹。在其他客户端取消订阅不会自动删除这里的旧缓存。

### 配置网页登录

使用为本阅读器注册并获准使用的 Feedly OAuth 客户端。启动程序前在本机设置以下进程环境变量。未注册的示例值不能用于真实登录。

| 变量 | 用途 |
| --- | --- |
| `FEEDLY_CLIENT_ID` | Feedly 为此应用签发的客户端 ID |
| `FEEDLY_REDIRECT_URI` | 与注册值一致的完整回调地址，使用规范化 URL，不含用户名、查询参数和片段 |
| `FEEDLY_CLIENT_SECRET` | 仅在服务方要求且允许本地使用时由私有运行环境提供。不要把密钥打包进桌面应用或提交到 Git |

支持 HTTPS 回调、带显式端口的 HTTP 回环地址（127.0.0.1 或 [::1]）及 `io.github.0xruth1ezz.rssreader:/oauth/feedly`。WebView2 仅用于授权。客户端核对回调地址和一次性 state，在导航前拦截授权码，关闭弹窗，再由 Rust 客户端换取访问令牌。授权请求使用 PKCE S256。具体客户端是否支持 PKCE 和嵌入式登录取决于服务方配置，部分身份提供商会阻止内嵌登录。

### 令牌与同步

- 授权使用 `https://cloud.feedly.com/v3/auth/auth` 和 `/v3/auth/token`，申请订阅权限。令牌交换和续期请求不携带 API Bearer 请求头。应用不读取浏览器 Cookie、网页 localStorage 或其他程序的凭据。
- 账户、订阅、文章和状态写入使用固定的 `https://api.feedly.com/v3/` 接口。Bearer 仅发往该 API，HTTP 客户端不跟随重定向。本地 RSS 下载使用独立的客户端。
- 若获得刷新令牌，每次请求前会检查有效期，提前量取 60 秒和有效期 20% 中的较小值。若服务端未给出有效期，则在明确返回 401 时尝试续期。没有后台常驻的续期定时器。
- 并发请求共享同一个会话。刷新令牌轮换后使用新值，响应未提供新值则沿用旧值。续期后核对身份，账户变化时中止。一次请求至多续期一次，收到明确的 401 才会重试原请求。403、限流、网络超时和服务器故障不会触发自动重发写入。
- 刷新授权失效时停止同步并提示重新登录。未确认的已读和星标修改保留在 SQLite 中。令牌只在本次进程中使用，不写入 SQLite 或日志。

## 数据位置

- SQLite 资料库位于 `%LOCALAPPDATA%\rss-reader\NetNewsWire\data\library.sqlite`。订阅链接和文章保存在本机，未单独加密。
- WebView2 使用 `%LOCALAPPDATA%\rss-reader\NetNewsWire\cache\SignIn` 下的独立环境。升级自 0.1 的用户可能仍有旧的 `%LOCALAPPDATA%\io.github.0xruth1ezz.rssreader\WebView2` 目录，当前版本不会读取或删除它。请勿分享这些目录，备份或清理前请完全关闭应用。

## 从源码构建

安装 [Rust 稳定版](https://rustup.rs/)（1.97 或更新版本）、Visual Studio 2022 或更新的 C++ 桌面开发工具和 Windows SDK。建议在 x64 Native Tools Command Prompt 或 Developer PowerShell 中使用 MSVC 工具链。

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\netnewswire-windows.exe
```

MSVC 版本静态链接 WebView2 Loader。使用 LLVM-MinGW 交叉编译的便携版依赖同目录下的 Microsoft x64 WebView2Loader.dll。两者都需要安装 WebView2 Runtime 才能打开 OAuth 登录窗口。

## 测试

```sh
cargo fmt --check
cargo test --locked
```

Rust 测试使用临时数据库、本机 HTTP 测试源和 nsh Headless 驱动。Feedly 使用内存中的模拟 HTTP 服务及虚构凭据，检查回调校验、授权码交换、Bearer 请求范围、续期、令牌轮换、并发、身份变化、失败重试和缓存保留。测试不会连接真实账户，也不会启动真实 WebView2。

## 实现与来源

- `src/ui.rs` 定义三栏视图、工具栏、原生正文和登录弹窗。
- `src/state.rs` 协调界面、异步网络操作、OPML 和刷新。
- `src/db.rs` 保存订阅、文章和待确认的状态更新。
- `src/local.rs` 处理订阅发现、解析、正文过滤和 OPML。
- `src/feedly/login.rs` 实现 Windows 登录控件和一次性授权码交接。
- `src/feedly/oauth.rs` 负责 OAuth 授权、PKCE 和令牌交换。
- `src/feedly/session.rs` 管理会话、过期检查、自动续期和有限重试。
- `src/feedly.rs` 实现原生 HTTP 客户端和同步。接口字段和标记语义参考 [NetNewsWire 的 Feedly 模块](https://github.com/Ranchero-Software/NetNewsWire/tree/main/Modules/Account/Sources/Account/Feedly)。原项目许可见 [LICENSE-NetNewsWire](LICENSE-NetNewsWire)。

当前实现覆盖核心阅读流程，尚未实现上游的全部功能。
