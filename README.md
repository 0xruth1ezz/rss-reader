# NetNewsWire · Windows

[NetNewsWire](https://github.com/Ranchero-Software/NetNewsWire) 的非官方 Windows 移植，界面使用 nsh TSX 编写，阅读器逻辑使用 Rust 实现。应用采用 [longbridge/nsh](https://github.com/longbridge/nsh) 的 Win32、Direct2D 和 DirectWrite 后端。只提供本地订阅和 Feedly 两种来源。项目与 NetNewsWire、Feedly 官方均无隶属关系。

## 开始使用

支持 Windows 10 1809 及以上版本和 Windows 11，当前目标为 x64。Feedly 网页阅读和 OAuth 登录需要 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。

1. 将便携包完整解压，运行 `netnewswire-windows.exe`。若包内有 `WebView2Loader.dll`，请将它留在程序旁。
2. 点击侧栏顶部的「＋」或空白页的「添加订阅」，输入 RSS、Atom、JSON Feed 或支持自动发现的网站地址。可以输入文件夹名称，或稍后在文章列表上方编辑。
3. 用「导入 OPML」批量添加本地订阅。导入会请求文件中的订阅网址，请使用可信的 OPML。导出保存本地订阅和文件夹，不包含文章、阅读状态或 Feedly 数据。
4. 用文件夹左边的箭头展开或收起订阅，重启后保留展开状态。点击文件夹名称查看整组文章。列表顶部可切换「全部」「仅未读」「已读」，也可以按来源、标题和正文搜索。「全部已读」只影响当前列表，执行前显示数量并要求确认。
5. 拖动左边的分隔线调整订阅栏和列表，拖动右边的分隔线调整列表和正文。也可以点击「设置栏宽」，选中任意一栏，输入精确宽度后点击「应用栏宽」。应用会记住栏宽，窗口放大时多出的空间留给正文。点击底部「恢复栏宽」可返回默认布局。

点击关闭按钮会将阅读器隐藏到 Windows 系统托盘，后台刷新继续运行。单击托盘图标、右键选择「打开 NetNewsWire」或重新运行程序，即可回到原窗口。要完全退出，请右键单击托盘图标，选择「退出 NetNewsWire」。

订阅和文章使用同一组本地生成的来源首字图标，不向网站请求图标。浅色与深色模式跟随系统。正文按原文排版。

本地订阅在启动时刷新，运行期间每 15 分钟自动刷新。支持 HTTP 条件请求和离线缓存。单次下载上限为 8 MiB，每个订阅源单次最多处理 1,000 条。取消订阅会移除该源在本机的全部文章，包括星标文章。

文章在 nsh 的原生 TextView 中排版，保留常用标题、列表、引用、代码和链接。阅读器不执行文章脚本，不加载远程图片。可用「原文 ↗」在系统浏览器中阅读完整网页。

| 快捷键 | 操作 |
| --- | --- |
| Ctrl + N | 添加本地订阅 |
| Ctrl + R | 刷新本地订阅和已连接的 Feedly 账户 |
| Ctrl + Shift + L | 设置栏宽 |
| Alt + ↑ / ↓ | 上一篇 / 下一篇 |

## Feedly 网页阅读（实验功能）

从侧栏选择「登录 Feedly」，在 WebView2 中确认是 Feedly 官网后登录。网页自行处理密码、验证码和登录会话。无需配置 OAuth，也无需输入访问令牌。若第三方身份提供商拒绝嵌入式登录，可能无法完成验证。

1. 收到匹配的账户和订阅数据后，登录面板会自动隐藏，阅读器会在需要时让同一网页打开 All。订阅、文章、搜索和正文均使用原生界面。WebView2 会在后台保留网页。完全退出后再次启动，应用会在后台重新打开这个浏览器配置，向 Feedly 核实账户和订阅。恢复期间可以继续阅读缓存。0.5.0 和更早版本使用临时会话，升级后需要先登录一次。
2. 点击「刷新」或按 Ctrl + R 让网页载入 All。每 15 分钟也会尝试刷新。只接收网页实际加载、能与个人订阅匹配的文章，不保证完整历史记录。网页可能使用缓存、限制后台加载或变更接口。
3. 阅读 Feedly 文章会自动标为已读。手动切换已读或未读、将当前列表全部标为已读、添加或移除星标（Feedly 的「稍后读」）都会尝试写回同一 Feedly 账户。网页端提交后会再次查询结果。网络中断或服务器未确认时，变更保留在 SQLite 中，可点击「重试同步」。重启并重新验证账户后会继续处理。只对本机已载入的文章执行「全部已读」。
4. 点击 Feedly 旁的「…」选择「添加 Feedly 订阅」，填写 RSS 或 Atom 地址和文件夹。文件夹不存在时会尝试创建。选中单个 Feedly 订阅后，可以在列表上方选择「从 Feedly 文件夹移除」。这两种操作需要在线完成，失败后请先刷新核对，再决定是否重新提交。左上角的「＋」仍用于本地订阅。
5. **从旧版本升级**　旧版的网页标记不会自动上传。在「…」下选择「同步旧标记」并确认，可用旧版本机标记更新 Feedly 对应文章。此入口只在存在旧标记时显示。在新版主动修改某一标记时会以这次操作为准。
6. 需要验证或没有文章时，点「重新登录」或「…」中的「打开网页」检查登录，然后点「重新载入」或在官网选择 All。若已登录却仍卡在登录面板，可直接使用顶部的「重新载入」。程序不读取 Cookie、令牌、网页存储或请求头，也无法保证网站会自动续期。
7. 「断开」或「断开连接」会忘记本机网页配置，并请求 WebView2 删除该配置或清理浏览数据。再次连接会使用全新的配置。此操作不影响其他浏览器和设备的登录。文章和待同步标记继续保存在 SQLite 中。切换账号前请先确认旧账户是否有要保留的标记和待同步操作，再按需使用「清除 Feedly 缓存」。

**验证范围**　已用模拟网页服务和 nsh Headless 测试，尚未在 Windows 上用真实 Feedly 会话验证。网页同步依赖 Feedly 网页版的内部服务，网站更新可能导致读取或写入失败。请勿分享网页存储、网络抓包、密码或令牌。

### WebView2 数据与同步范围

读取订阅时只接收官方阅读器页面加载的数据。WebView2 的响应事件按 HTTPS 主机、方法、路径、状态码和 JSON 类型筛选，只处理 `api.feedly.com` 或 `cloud.feedly.com` 的 GET `/v3/profile`（仅账户 ID）、`/v3/collections` 和 `/v3/streams/contents`。每个响应上限 8 MiB，每批最多接收 100 篇文章。业务字段筛选与正文清理在后台线程完成。网页无法通过消息或宿主对象调用原生代码。

写入时，WebView2 仅在 Feedly 阅读器页面中执行随程序打包的固定函数。它核对页面和账户，通过网页已有的服务提交阅读标记、「稍后读」或个人文件夹订阅操作，再查询文章或文件夹确认结果。原生客户端轮询本次操作的状态码。网页模式不提取 Cookie、令牌或请求头。新页面、其他账户和已过期操作的确认不能清除当前队列。

## Feedly API 同步

需要原生双向同步时选择「API 登录」。本仓库和便携包不含 Feedly 应用注册信息。未配置 OAuth 时可以手动输入已有的 API 访问令牌。已注册的 OAuth 客户端可使用独立的 WebView2 授权窗口。此授权流程和续期仅通过模拟测试。

| 连接方式 | 到期处理 |
| --- | --- |
| WebView2 完成 OAuth 授权并获得刷新令牌 | 在当前运行期间自动续期 |
| OAuth 仅返回访问令牌 | 失效后需要重新登录 |
| 手动输入 Feedly 签发的 API 访问令牌 | 失效后需要提供新的令牌 |

### 使用阅读器

1. 点击侧栏「API 登录」。授权模式下，在 Feedly 页面完成登录和授权后窗口自动关闭。手动模式下，在隐藏输入内容的字段里只填访问令牌，点击「连接并同步」。不要输入密码、Cookie、整个请求头或客户端密钥。
2. 原生客户端首先验证账户，然后读取订阅和文章，再提交该账户待同步的已读和星标更改。阅读、标记和星标操作会自动尝试提交。也可点击「…」中的「同步 Feedly」立即同步，点击「刷新」或按 Ctrl + R 同时刷新本地订阅。每 15 分钟自动刷新一次。
3. 添加 Feedly 订阅时请填写订阅源网址和文件夹。若文件夹不存在，客户端会尝试创建它。「从 Feedly 文件夹移除」会修改远端文件夹，确认后清除该源本地缓存。若仍有尚未提交的修改，客户端会保留缓存。
4. 「断开」或退出程序会丢弃内存中的令牌，重新启动后需再次连接。已下载文章和待同步操作保留在本地。切换账户前先提交需要保留的修改，再选择「清除 Feedly 缓存」。清除只影响本机 Feedly 资料库。
5. 没有可用授权时，可以选择「导入 OPML 到本地」。阅读器会直接从订阅源获取文章，已读和星标仅保存在本机。

每次最多请求 4 页，每页最多 25 篇。每篇正文最多取 96,000 字节，并保留完整的 UTF-8 字符。只导入能匹配订阅列表的文章。同一订阅在多个文件夹中时显示首个文件夹。在其他客户端取消订阅不会自动删除这里的旧缓存。

### 配置 OAuth 授权

使用为本阅读器注册并获准使用的 Feedly OAuth 客户端。启动程序前在本机设置以下进程环境变量。未注册的示例值不能用于真实登录。

| 变量 | 用途 |
| --- | --- |
| `FEEDLY_CLIENT_ID` | Feedly 为此应用签发的客户端 ID |
| `FEEDLY_REDIRECT_URI` | 与注册值一致的完整回调地址，使用规范化 URL，不含用户名、查询参数和片段 |
| `FEEDLY_CLIENT_SECRET` | 仅在服务方要求且允许本地使用时由私有运行环境提供。不要把密钥打包进桌面应用或提交到 Git |

支持 HTTPS 回调、带显式端口的 HTTP 回环地址（127.0.0.1 或 [::1]）及 `io.github.0xruth1ezz.rssreader:/oauth/feedly`。在此模式中 WebView2 仅用于授权。客户端核对回调地址和一次性 state，在导航前拦截授权码，关闭弹窗，再由 Rust 客户端换取访问令牌。授权请求使用 PKCE S256。具体客户端是否支持 PKCE 和嵌入式登录取决于服务方配置，部分身份提供商会阻止内嵌登录。

### 令牌与同步

- 授权使用 `https://cloud.feedly.com/v3/auth/auth` 和 `/v3/auth/token`，申请订阅权限。令牌交换和续期请求不携带 API Bearer 请求头。应用不读取浏览器 Cookie、网页 localStorage 或其他程序的凭据。
- 账户、订阅、文章和状态写入使用固定的 `https://api.feedly.com/v3/` 接口。Bearer 仅发往该 API，HTTP 客户端不跟随重定向。本地 RSS 下载使用独立的客户端。
- 若获得刷新令牌，每次请求前会检查有效期，提前量取 60 秒和有效期 20% 中的较小值。若服务端未给出有效期，则在明确返回 401 时尝试续期。没有后台常驻的续期定时器。
- 并发请求共享同一个会话。刷新令牌轮换后使用新值，响应未提供新值则沿用旧值。续期后核对身份，账户变化时中止。一次请求至多续期一次，收到明确的 401 才会重试原请求。403、限流、网络超时和服务器故障不会触发自动重发写入。
- 刷新授权失效时停止同步并提示重新登录。未确认的已读和星标修改保留在 SQLite 中。令牌只在本次进程中使用，不写入 SQLite 或日志。

## 数据位置

- SQLite 资料库位于 `%LOCALAPPDATA%\rss-reader\NetNewsWire\data\library.sqlite`。订阅链接和文章保存在本机，未单独加密。
- 网页阅读使用独立的 WebView2 数据目录 `%LOCALAPPDATA%\rss-reader\NetNewsWire\data\FeedlyWeb`。浏览器会在这里管理网站的 Cookie 和本地存储，阅读器只在资料库记录关联的随机配置名。登录是否持续有效由 Feedly 决定。请勿分享或同步此目录。共用 Windows 账户时，请在离开前断开连接。
- OAuth 授权仍使用 InPrivate 模式和 `%LOCALAPPDATA%\rss-reader\NetNewsWire\cache\SignIn` 下的独立环境。升级自 0.1 的用户可能仍有旧的 `%LOCALAPPDATA%\io.github.0xruth1ezz.rssreader\WebView2` 目录，当前版本不会读取或删除它。请勿分享这些目录，备份或清理前请完全关闭应用。

## 从源码构建

安装 [Rust 稳定版](https://rustup.rs/)（1.97 或更新版本）、Visual Studio 2022 或更新的 C++ 桌面开发工具、Windows SDK 和 [LLVM](https://releases.llvm.org/)（QuickJS 的 bindgen 需要 libclang，可将 `LIBCLANG_PATH` 指向 LLVM 的 `bin` 目录）。建议在 x64 Native Tools Command Prompt 或 Developer PowerShell 中使用 MSVC 工具链。

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\netnewswire-windows.exe
```

MSVC 版本静态链接 WebView2 Loader。使用 LLVM-MinGW 交叉编译的便携版依赖同目录下的 Microsoft x64 WebView2Loader.dll。两者都需要安装 WebView2 Runtime 才能使用网页阅读或 OAuth 登录。

构建脚本使用与运行时版本一致的 nsh-bundler 打包 `ui/App.tsx` 及其依赖。便携包内已嵌入界面，运行时无需 Node.js。开发时如需补全和独立类型检查，可以生成声明并使用 TypeScript 5.9 检查。

```powershell
$env:NSH_TYPES = "1"
cargo test --locked --no-run
npx --yes --package=typescript@5.9.3 tsc -p ui
```

## 测试

```sh
cargo fmt --check
cargo test --locked
node --test tests/feedly-web.mjs
```

Rust 测试使用临时数据库、本机 HTTP 测试源和 nsh Headless 驱动。Feedly 使用内存中的模拟 HTTP 服务及虚构凭据，检查回调校验、授权码交换、Bearer 请求范围、续期、令牌轮换、并发、身份变化、失败重试和缓存保留。桌面测试覆盖关闭到托盘、单击和菜单恢复，以及显式退出。网页模式另测使用同一资料库重启界面引擎、断开后不恢复旧配置、响应筛选、乱序到达、账户切换、隐藏后接收数据、失效提示、重新登录、旧标记迁移和写入确认。Node.js 测试使用内存中的模拟网页服务检查提交与回读。测试不会连接真实账户，也不会启动真实 WebView2。

## 实现与来源

- `ui/App.tsx` 定义窗口和可调三栏布局。`ui/Sidebar.tsx`、`ui/Reading.tsx`、`ui/Dialogs.tsx` 和 `ui/Controls.tsx` 定义界面组件。`ui/theme.tsx` 管理浅色与深色主题。
- `ui/store.tsx` 与 `src/ui.rs` 连接 TSX 视图和 Rust 状态。仅内置的应用界面可以使用此接口，Feedly 网页没有访问权限。
- `src/state.rs` 协调界面、异步网络操作、OPML 和刷新。`src/state/writes.rs` 处理待同步操作和确认，`src/feedly/write.js` 在 WebView2 的网页上下文内执行。
- `src/db.rs` 保存订阅、文章和待确认的状态更新。
- `src/local.rs` 处理订阅发现、解析、正文过滤和 OPML。
- `src/feedly/login.rs` 实现独立的网页阅读配置、临时 OAuth 控件和授权码交接。
- `src/feedly/login/reader.rs` 接收官网响应，`src/feedly/web.rs` 校验数据、关联账户并提取文章。
- `src/feedly/oauth.rs` 负责 OAuth 授权、PKCE 和令牌交换。
- `src/feedly/session.rs` 管理会话、过期检查、自动续期和有限重试。
- `src/feedly.rs` 实现原生 HTTP 客户端和同步。接口字段和标记语义参考 [NetNewsWire 的 Feedly 模块](https://github.com/Ranchero-Software/NetNewsWire/tree/main/Modules/Account/Sources/Account/Feedly)。原项目许可见 [LICENSE-NetNewsWire](LICENSE-NetNewsWire)。

当前实现覆盖核心阅读流程，尚未实现上游的全部功能。
