# APICat

[English](README.md) | **简体中文**

APICat 是一个用 Rust 编写的 API 客户端，兼容 [Bruno](https://www.usebruno.com/) 的 `.bru` 与 OpenCollection YAML 文件：包含一个核心引擎，以及一个基于 [CPUI](https://crates.io/crates/cpui) 的即时模式桌面应用 `APICat`。集合仍然只是磁盘上的纯文本文件，可以像代码一样用 Git 管理。

---

## 功能特性

- **官方风格的桌面界面**：无边框标题栏、集合侧栏、多请求标签页、请求在左/响应在右的布局、状态栏，以及亮/暗/跟随系统主题与自定义主题。
- **`.bru` 与 OpenCollection YAML**：读取和写回请求、文件夹、集合、环境变量与集合配置；打开目录时自动识别 `bruno.json` 或 `opencollection.yml`，新建集合可选择 YAML 格式。
- **YAML 为主力格式**：新建集合默认使用 OpenCollection YAML；请求/文件夹的 tags、响应示例、环境、默认请求配置等均按官方 filestore 的 YAML 语义读写，已知命令与字段原样保留。
- **HTTP 请求**：GET / POST / PUT / PATCH / DELETE / OPTIONS / HEAD / TRACE / CONNECT，支持查询参数、路径参数、请求头和多种请求体。地址栏对齐官方 QueryUrl：方法 + URL 带边框输入组、官方方法配色、纯文本发送按钮、"+ 自定义" 行内方法编辑（Enter/失焦提交，Esc 取消）、Generate Code/Save 操作；粘贴 `curl ...` 命令会把方法、URL、请求头、请求体和认证导入当前请求。
- **请求体**：JSON、文本、XML、SPARQL、`x-www-form-urlencoded`、`multipart/form-data`、单文件上传；multipart 与 File/Binary 支持系统文件选择器、文件 chip 和拖放文件到请求体区域。
- **鉴权**：Basic、Bearer Token、API Key（Header 或查询参数）、Digest（401 质询）、OAuth 1.0（HMAC-SHA1/SHA-256/SHA-512、RSA-SHA1/SHA-256/SHA-512，支持 PKCS#8/PKCS#1 PEM 或 `@file(路径)` 私钥、PLAINTEXT）、OAuth 2.0（客户端凭证与密码授权，支持令牌/刷新请求附加参数、刷新令牌、`id_token` 来源与 `expires_in` 缓存；授权码/隐式授权的字段可编辑并可往返读写，但交互式授权流程未执行）、NTLMv2、AWS Signature v4、WSSE、Akamai EdgeGrid，并支持从文件夹/集合继承。
- **变量**：递归解析 `{{变量}}`，支持全局环境、集合、文件夹、环境、请求和运行时变量，以及 `process.env` 与官方 `{{$...}}` 模拟数据变量（时间戳、UUID、人物/公司/金融/网络/系统/lorem 等）、对象点/方括号嵌套路径、JSON 请求体与 WebSocket JSON 消息里动态变量值的转义；集合根目录的 `.env*` 文件在打开集合时自动读入 `{{process.env.NAME}}` 与脚本的 `process.env`。
- **Prompt 变量 `{{?名称}}`**：发送时弹窗逐项询问值（取消则本次不发送），值不落盘、每次发送重新询问；集合运行器中含 prompt 变量的请求按官方做法跳过并标注。
- **全局环境**：应用级多套命名全局环境，环境选择器下方切换激活项，「管理全局环境」对话框可新建/重命名/删除并编辑变量与密钥；脚本提供 `bru.getGlobalEnvVar` 系列读写并自动落盘。
- **变量侧栏**：工具栏 `{{}}` 按钮在请求区右侧停靠「变量」面板，按优先级从高到低分组展示运行时/请求/文件夹/环境/集合/全局/进程环境变量，值可直接编辑并写回对应文件；「请求中使用的变量」视图把每个 `{{引用}}` 归入它实际解析到的分组，未定义的引用可一键「设为变量」。
- **设为变量**：Params/Headers 表格每行的 `{{}}` 按钮把单元格值保存为变量，目标范围（请求/各文件夹/集合/环境/全局环境）下拉选择，可选密钥存储，并自动把原值替换为 `{{变量名}}` 引用。
- **响应示例**：响应区书签按钮把当前请求/响应对保存为示例，写入请求的官方格式（`.bru` 为 `example {}` 块，OpenCollection YAML 为 `examples:` 数组，含 URL、方法、查询/路径参数、请求头、请求体与状态码/响应头/响应体）；侧栏请求行可展开示例子行（点击打开该请求的 Examples 标签），列出示例并可 Try（以临时请求发送）或删除。
- **临时请求**：标签栏 `+` 新建不落盘的临时请求（`Untitled N`，存于应用临时目录）；`Ctrl+S` 时选择目标文件夹保存到集合，关闭标签即丢弃临时文件；示例的 Try 也走这条通道。
- **请求标签（tags）**：Settings 页的标签编辑为胶囊 chips（回车添加、X 移除，支持逗号分隔批量粘贴），集合/文件夹的 tags（`.bru` 的 `meta.tags`、YAML 的 `info.tags`）会级联到请求；Runner 运行对话框新增 Include/Exclude 标签筛选（包含需命中至少一个、排除命中即剔除，与官方一致）。
- **批量编辑**：Params 与 Headers 可切换为纯文本批量编辑，每行一个 `name:value`；行首 `//` 表示禁用行。
- **脚本与测试**：使用纯 Rust 的 [Boa](https://crates.io/crates/boa_engine) 引擎运行 Bruno 预请求脚本、后置脚本和测试；提供 `bru`、`req`、`res`、`expect`、`test`、`console`。
- **断言**：在 `.bru` 中用简洁语法做状态码、响应体字段、响应头等校验。
- **可视化文档编辑**：请求 Docs 标签直接以渲染后的 Markdown 编辑（标题、粗体/斜体/删除线、链接、列表与任务框、引用、语法高亮代码块、表格），带格式工具栏与撤销/重做；所有修改实时写回存储的 Markdown，右上角可在富文本与 Markdown 源码之间切换。集合/文件夹设置中的文档同样支持可视化编辑，集合菜单可把整棵树的文档导出为 Markdown 文件。
- **侧栏树与搜索**：文件夹按名称再按 seq、请求按 seq 排序，对齐官方 Bruno；空集合与展开的空文件夹提供 "+ Add request" 菜单（HTTP/WebSocket），带示例的请求可展开示例子行，点击折叠的集合/文件夹行会展开，打开或激活请求会自动展开其祖先文件夹。搜索框位于标题下方，打开自动聚焦，带匹配计数与请求名称高亮，匹配请求名称/URL（文件夹仅通过命中的后代请求显示）。请求和文件夹可以拖入任意文件夹或拖回集合根节点，同层拖动可调整顺序；点击集合或文件夹行打开设置，箭头按钮负责折叠；右键菜单采用官方文案（New Request、New Folder、Run、Clone、Copy、Paste、Rename、Reveal in File Explorer、Settings、Delete），集合菜单仍保留部分 APICat 导入导出项。侧栏宽度可拖拽调整，行尾的 `⋮` 操作按钮（含集合根行）在鼠标悬浮该行时出现。
- **偏好设置**：General 按官方分组（Requests：带 Beta 标记的 HTTP 版本与请求超时；Certificates：SSL/TLS 证书校验开关，默认关闭以兼容内网自签证书；Cookies & Authorization：自动保存/发送 Cookie 开关；Auto Save：启用开关与延迟），其后是 APICat 自有语言/启动/历史分组；另有 Themes、Display（Font Size / Interface Zoom / Code Editor Font）、Keybindings、About 标签；保存在可执行文件旁的 `settings.toml`（旧版 `%APPDATA%` 中的 JSON 设置会在首次启动时自动迁移）。
- **集合运行器**：运行集合或文件夹前先在对话框中选择环境、迭代次数、请求间延迟和可选的 CSV/JSON 数据文件（每行注入一组变量，总轮数为迭代次数 × 数据行数）；按运行目标记住上次配置，并可在对话框内保存/加载/删除命名预设；Runner 标签页汇总通过/失败/跳过与耗时，提供官方风格 "Filter by:" All / Passed / Failed / Skipped 计数筛选，数据驱动时按迭代编号显示，运行中可随时取消（"Cancel Execution"），结束后 "Run Again" 重复原配置，并可通过「导出报告」保存 JUnit XML、JSON 或 HTML 报告。
- **右下角 Toast 通知**：保存、复制、导入等操作的反馈同时以右下角浮动通知显示（成功绿色、错误红色），几秒后自动消失。
- **全局搜索**：`Ctrl+K` 或侧栏搜索按钮，跨请求搜索名称、URL、查询参数、请求头、请求体、变量和文档，点击结果直接打开对应请求。
- **集合切换器**：标题栏集合菜单可打开或新建集合，也可在最近集合之间切换；切换前会提示保存或放弃未保存的请求更改。
- **快捷键**：23 个可自定义动作（标签、侧栏、请求、集合与环境、搜索、Git、其它七个分区）。非 Git 动作默认键与官方 Windows 版一致（`mod` 在 macOS 上对应 Command）；Git 分区参考 PyCharm 默认键位：更新项目 `Ctrl+T`（拉取）、显示提交窗口 `Alt+0`（macOS 为 `⌘0`）、推送 `Ctrl+Shift+K`、显示 Git 窗口 `Alt+9`（macOS 为 `⌘9`），获取默认未绑定。`Ctrl+K` 仍保留为全局搜索，因此提交窗口使用 `Alt+0` 而非 PyCharm 的 `Ctrl+K` 提交。快捷键标签按平台显示（Windows/Linux 为 `Ctrl+S`，macOS 为 `⌘S`）；偏好设置的“快捷键”页可点击录入新组合，冲突时提示占用方，支持行级与全部重置，改键保存在 `settings.toml`。
- **代码编辑器**：自绘编辑区（同 Winc 的做法）——语法高亮、行号、长行软折行，光标/选区/点击与字形精确对齐；支持 Ctrl+Z / Ctrl+Y 撤销重做、Ctrl+A/C/X/V、上下键跨折行段移动；`Ctrl+F` 在编辑器右上角弹出悬浮查找条（匹配计数、上一个/下一个、当前匹配高亮并自动滚动到视野）而不挤压编辑区；双击选词、三击选行。
- **响应高亮与格式切换**：JSON/XML/HTML/JavaScript 响应语法高亮，格式列表对齐官方 JSON/HTML/XML/JavaScript/Raw/Hex/Base64；按需求只保留源码视图，不再提供渲染预览。
- **响应过滤**：右下角悬浮漏斗点击后在正文上方原地展开且不挤压正文；JSON 响应使用 JSONPath（匹配值输出为带缩进的 JSON 数组，官方占位符 `$.store.books..author`），XML 响应使用 XPath 1.0（官方占位符 `/store/books//author`）；关闭时清空并折叠，非法过滤表达式回退为完整响应。
- **响应字段提取**：JSON/XML 响应工具栏的「响应字段」按钮打开字段面板，可搜索并选择字段、复制路径、一键添加 Assert 行（`res.body...` 或 `res.xpath(...)`）或提取为响应后变量（`$res.body...` / `$res.xpath(...)`）。XML 的 `res.xpath(...)` 断言与变量由 XPath 1.0 引擎求值并保留数字/布尔类型。
- **Cookie 管理器**：状态栏 Cookies 按钮打开管理器，可按域名搜索、添加/编辑/删除 Cookie、按域名或全部清空（均有确认），显示 Secure/HttpOnly 标记；脚本提供官方 `bru.cookies`（含 `jar()`）读写集合同一个 Cookie 罐。
- **响应体折叠**：JSON 与 JavaScript 按括号折叠（链接显示对象或数组的成员数），XML/HTML 按匹配标签折叠（跳过引号、注释和 CDATA，空元素不展开）；折叠行保留源码（`"headers": {↤6↦},`、`<div>↔</div>`），点标记或链接都能展开。
- **请求体格式化与校验**：Prettify 格式化 JSON（多行美化）与 XML（同名元素合到一行）；实时校验以红字在编辑区下方提示 JSON 行列错误与 XML 标签嵌套错误。
- **环境管理**：新建、重命名、删除环境并编辑其变量；Secrets 页可增删改密钥变量（值默认圆点掩码，眼睛按钮切换明文），密钥值用 Windows DPAPI 加密保存在应用自己的存储中、环境文件里只留名字；环境编辑器还列出并可创建 `.env` 文件。
- **导入与导出**：Postman v2.1 集合、Postman 环境、Insomnia v4/v5、HAR 1.2 抓包与 OpenAPI 3 / Swagger 2（本地文件或 URL）导入为 YAML 集合；集合可导出为 Postman v2.1、OpenAPI 3 YAML 或单文件 Swagger UI 文档（内嵌 swagger-ui-dist，离线可用）。
- **Git**：查看变更文件并逐文件暂存/撤销暂存/丢弃（丢弃需确认）、点击文件查看带增删行着色的 diff、获取/拉取/推送、顶部提示未解决的冲突文件、后台任务运行时在 Close 旁显示处理中提示；不管理分支，面板只显示当前分支。
- **三语界面**：简体中文 / 繁體中文 / English（默认跟随系统，偏好设置可切换）。
- **本地优先**：无需账号、无需云端；历史和最近集合仅保存在本机用户目录。
- **可选 TLS 校验**：证书链与主机名校验由偏好设置中的「SSL/TLS Certificate Verification」开关决定（默认关闭，内网自签名证书可直接使用），请求自带 `verifyTls` 时以请求为准；客户端证书支持 PFX 与 PKCS#8 PEM（按域名选择）。HTTP/2 支持 h2c 与 TLS。

## 项目结构

| 路径 | 说明 |
| --- | --- |
| `crates/apicat-core` | 核心库：`.bru` / OpenCollection YAML 解析与写入、集合加载、变量、HTTP、脚本、运行器、主题、历史 |
| `crates/apicat-gui` | CPUI 桌面应用，二进制名 `apicat`（发布为 `APICat.exe`） |
| `examples/demo-collection` | 可直接打开的示例集合，内置 httpbin.org 全套测试（需要联网） |

## 环境要求

- Rust **1.89+**（CPUI 的最低支持版本；本项目在 Rust 1.100 上构建验证）。
- 支持的发布目标：Windows 10/11（x86_64、x86、ARM64）、Linux（x86_64、x86、ARM64）与 macOS（Intel x86_64、Apple Silicon ARM64）。
- macOS 发布包仅支持 64 位；macOS 已不再支持 32 位应用。
- Linux 构建需要 OpenSSL、fontconfig 与 X11/Wayland 开发包（`pkg-config libssl-dev libfontconfig1-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libxkbcommon-dev libwayland-dev`，32 位对应包见 CI 配置）；生成的二进制在运行时链接系统 OpenSSL。
- 示例集合会访问 `https://httpbin.org`。

## 构建

```bat
.\build-windows.bat          :: 构建（实时显示每个编译信息）
.\build-windows.bat -v       :: 额外显示每条 rustc 命令
```

脚本默认按宿主三元组直接构建（本机即 `x86_64-pc-windows-msvc`），也可以传一个目标三元组显式指定。产物统一复制到 `dist\APICat.exe`，不再保留 `target\x86_64-pc-windows-msvc` 目录。

或手动构建：

```powershell
cargo build --release -p apicat-gui
Copy-Item target\release\apicat.exe dist\APICat.exe -Force
```

产物：`dist\APICat.exe`（桌面应用，Windows x64）。

开发时也可以直接：

```powershell
cargo run -p apicat-gui -- examples\demo-collection
```

GitHub Actions 会在 Windows、Linux 和 macOS 上运行测试；推送 `v*` 标签后，构建并发布各 OS/架构目标：

| 平台 | 架构 | 压缩包 |
| --- | --- | --- |
| Windows | x86_64 / x86 / ARM64 | `.zip` |
| Linux | x86_64 / x86 / ARM64 | `.tar.gz` |
| macOS | x86_64 / ARM64 | `.zip` |

## 桌面应用

不带参数启动会显示欢迎页，可以打开一个集合文件夹，或从最近集合列表中选择。文件夹必须包含 `bruno.json` 或 `opencollection.yml`（两种格式会自动识别）；新建集合默认使用 YAML（OpenCollection）格式，取消勾选则创建 `.bru` 集合。

- 左侧集合树选择请求：文件夹/请求按官方顺序排列，点击折叠的集合或文件夹行会展开（同时打开其设置），带示例的请求展开后显示示例子行，打开或点击请求标签会自动展开祖先文件夹；标题栏搜索按钮在标题下方打开搜索框，按请求名称/URL 过滤并显示实时匹配计数。请求/文件夹可拖入文件夹或拖回根节点，同层拖动调整顺序；悬浮显示的 `⋮` 与右键菜单采用官方文案（New Request、New Folder、Run、Clone、Copy、Paste、Rename、Reveal in File Explorer、Settings、Delete）。侧栏与主区之间可拖动分隔条调整宽度。
- 多标签页：每个请求一个标签，带未保存标记；右键菜单 New Request / Clone Request / Revert Changes / Close / Close Others / Close to the Left / Close to the Right / Close Saved / Close All，`Ctrl+Tab` 切换，`+` 新建临时请求，标签放不下时用 `>>` 溢出菜单。
- 方法 + URL 栏（占位符 "Enter URL or paste a cURL request"；仅在有未保存更改时可 Save；URL 为空点 Generate Code 提示 "URL is required"）；在 URL 输入框按 Enter 或点 **Send** 发送；`</>` 按钮打开 **Generate Code**。
- 请求标签页按官方顺序：Params、Body、Headers、Auth、Vars、Script、Assert、Tests、Docs、Settings（仅当请求已有示例时在 Settings 后追加 Examples 标签）。没有启用查询参数且设置了请求体模式时默认打开 Body，否则打开 Params；Script 标签在没有 Pre Request 脚本时默认打开 Post Response。WebSocket 请求使用 Message、Headers、Auth、Settings、Docs。
- 响应标签页：Response / Headers（带计数）/ Timeline / Tests（带计数）；SSE 事件显示在 Response 标签内。标签行右侧还有格式选择、状态码（1xx/2xx 绿色、其余红色）、`Nms`/`N.NNs` 耗时、`512B`/`1.00KB` 大小，以及复制 / 保存示例 / 下载 / 清空响应按钮。
- 响应历史（APICat 在官方 Bruno 之外的扩展）：History 标签位于 Tests 之后，为每个请求保留最近 20 次响应，存于集合内 `.bruno/response-history.json`（单条正文超过 128 KB 截断）；列表显示本地时间、状态与耗时，选中一条显示该次响应正文，选中两条显示行级 unified diff（`@@` 分块、`-`/`+` 行、新增/删除行数）。Runner 运行与临时请求不记录历史。
- Params 与 Headers 提供 **Bulk Edit**（纯文本，每行一个 `name:value`）；Body 页提供 JSON/XML 的 **Prettify**，语法错误在编辑区下方红字提示。Headers 页提供官方 **Show Additional Headers (N)** 开关：请求头表上方显示集合/文件夹继承头与运行时默认头（User-Agent、Accept、Accept-Encoding、Connection、Host，含 HTTP/2 说明），取消勾选默认头会写入 `omitHeaders`；Path 参数名只读。
- 请求 **Settings** 与官方标签页对齐：11px 弱化说明、Tags（34px 输入框位于 26px 带边框 chip 上方，chip 含标签图标与移除按钮）、URL 编码 / 自动跟随重定向 / 重定向时转发 Authorization 开关行，以及行内布局的最大重定向（96×34px，留空 = 0）与超时（毫秒，96×34px，继承时禁用输入框并以占位显示继承值；带 Override + 信息图标提示 / Inherit 链接，Override 恢复继承超时并聚焦输入框，0 表示不超时），整体限制在 600px 宽字段列表内。WebSocket Settings 采用全宽两列网格，左侧标签 + Help 提示，右侧全宽输入框，仅包含 Timeout 与 Keep Alive Interval。
- 集合设置使用官方标签顺序 **Overview / Headers / Vars / Auth / Script / Tests / Settings**；文件夹设置默认打开 **Headers**，标签为 **Headers / Script / Test / Vars / Auth / Docs / Settings**。Settings 页包含 HTTP/HTTPS/SOCKS4/SOCKS5 代理（Basic 认证、bypass 列表）、客户端证书（PFX 或 PKCS#8 PEM，按域名选择）、Cookie 与 HTTP 版本选择（Inherit（显示应用值）/ Auto / HTTP/1.1 / HTTP/2，写入官方 `requestSettings.http.httpVersion`）；文件夹 Settings 编辑 Tags。
- 认证标签页与官方对齐：紧凑的强调色模式下拉采用官方顺序与文案（AWS Sig v4、Basic Auth、Bearer Token、Digest Auth、NTLM Auth、OAuth 1.0、OAuth 2.0、WSSE Auth、API Key、Akamai EdgeGrid、Inherit、No Auth），输入行最宽 400px，API Key Add To 与 OAuth2 布局选择器为紧凑下拉；密码类字段默认以圆点掩码并提供眼睛按钮切换明文。EdgeGrid 标签带信息提示，Base URL 未设置时回退显示请求 URL。Inherit 显示来源行与只读继承字段，点击模式标签可打开文件夹/集合认证设置。OAuth 2.0 提供四种授权类型面板（带图标的分区标题、各授权字段顺序、Token ID、刷新 URL、自动获取/刷新且无刷新 URL 时禁用自动刷新、胶囊式 Additional Parameters 页签与网格表）；OAuth 1.0 提供 Configuration / Signature / Advanced 分区、RSA 算法、可折叠 Advanced 与 Upload File（保存相对集合的 `@file(路径)` 文件 chip）。所有认证字段支持 `{{变量}}` 引用，发送时从集合变量、环境变量或系统环境变量解析。
- 生成代码对话框以右侧面板打开，窗口更大，列出与官方 httpsnippet 一致的目标/客户端共 39 项（Shell-curl 置顶，其后为 C、Clojure、Crystal、C#-httpclient/restsharp、Go、HTTP、Java-asynchttp/nethttp/okhttp/unirest、JavaScript-axios/fetch/jquery/xhr、Kotlin、Node-axios/fetch/native/request/unirest、Objective-C、OCaml、PHP-curl/guzzle/http1/http2、PowerShell-restmethod/webrequest、Python-python3/requests、R、Ruby-faraday/native、Rust、Shell-httpie/wget、Swift），按语言族语法高亮，multipart 正文自行生成 boundary。
- 偏好设置以右侧大面板打开，顶部为 General / Themes / Display / Keybindings / About 标签；关于页包含版本、功能清单、仓库、许可与构建信息。
- 启动时自动恢复上次打开的集合，无需每次手动选择。
- 响应为 `text/event-stream` 时自动按 SSE 流式解析：事件实时显示在 Response 标签内，长连接可在请求设置里把超时设为 0（不超时）。
- 其他响应正文在下载过程中增量显示在 Response 标签（每 8KB 或 100ms 一批，只保留最新若干行）；下载完成后由高亮后的最终响应替换预览；取消会中断下载，读超时保留已收正文并标记截断。
- WebSocket 请求：新建时选 **WebSocket**（或文件夹菜单 **新建 WebSocket**）；URL 栏的图标按钮 Connect / Close Connection 管连接，**发送**（或 `Ctrl+Enter`）发送当前选中的保存消息（未连接时先自动连接，与官方一致）。Message 页管理保存的消息（名称/类型 JSON/XML/TEXT 归在 Raw 分组下/内容，Add Message 与 Prettify All），右侧是 消息（带计数）/请求头（带计数）/Timeline 标签：消息日志（发送/接收/信息/错误，含时间与字节数、关闭码）、握手状态与耗时，请求头标签以 Name/Value 表显示握手响应头。Headers 与官方 WebSocket Auth 菜单工作方式同 HTTP（Basic / Bearer / API Key / OAuth 2.0 / Inherit / No Auth；OAuth 2.0 显示官方暂不支持提示且不发送认证），多个 `Sec-WebSocket-Protocol` 请求头行会合并，Settings 提供 Timeout（毫秒，未设置继承偏好设置；0=不超时）与 Keep Alive Interval。`.bru` 使用官方的 `meta type: ws` + `ws { }` + 多个 `body:ws { }` 消息块（content 恒为 `'''` 块，缺省 type 按 text 显示），YAML 集合用 `info.type: websocket` + `websocket` 块；批量 Runner 与 Postman/OpenAPI 导出按官方行为跳过 WebSocket 请求。
- 文档导出：集合、文件夹与单个请求都能导出 Markdown 或 HTML。Markdown 含 Base URL、每个请求的方法与文档、参数表（名称/类型/是否必填/示例/说明）、认证小节（密钥打码）、请求体与 JSON 字段表、保存的响应示例以及一段可直接复制的 cURL（认证值留占位符）；HTML 是内嵌 swagger-ui-dist 与 OpenAPI 3 spec 的单文件 Swagger UI 页面（离线可用、支持锚点定位与 Try it out，base URL 按当前环境解析）。集合菜单、文件夹菜单与侧栏请求菜单分别提供 **导出文档… / 导出 HTML 文档…**（请求菜单为 **导出为 Markdown… / 导出为 HTML…**）。
- 标题栏：左侧是应用菜单和集合下拉（打开/新建集合、切换最近集合、新建请求/文件夹、集合设置、导入导出、运行集合等，位置同官方的工作区下拉），中间是 🐱 emoji（直接用 emoji 字体当 logo）和标题，右侧是偏好设置（`Ctrl+,`）、主题切换、历史与请求/响应布局切换（左右/上下）；没有单独的集合工具栏。侧栏标题栏采用官方 "Collections" 标题与 Search requests / Create collection / Open or Import collection / More actions 按钮。
- 偏好设置：General Settings（Requests / Certificates / Cookies & Authorization / Auto Save 分组，下方为 Application）、Themes、Display（Font Size / Interface Zoom / Code Editor Font）、Keybindings 与 About，以右侧面板打开，标签横向排列。
- 状态栏：采用官方侧栏底色并带顶部细线；左端为环境下拉、变量侧栏 / Cookie / 运行器按钮与临时状态文字；右端为 Git 按钮、请求数、分隔线与版本号。界面缩放位于偏好设置 → Display（80%–150%）；请求/响应布局切换位于标题栏。代码字体在下次启动时生效。
- 快捷键（Windows/Linux 为 `Ctrl`，macOS 为 `⌘`）：`Ctrl+S` 保存、`Ctrl+N` 新建请求、`Ctrl+Enter` 发送、`Ctrl+W` 关闭标签、`Ctrl+Tab` / `Ctrl+Shift+Tab` 切换标签、`Ctrl+K` 全局搜索、`Ctrl+T` 更新 Git（拉取）、`Ctrl+Shift+K` 推送、`Alt+0` 提交窗口、`Alt+9` Git 窗口、`Ctrl+,` 偏好设置（`Alt+0` / `Alt+9` 在 macOS 为 `⌘0` / `⌘9`）；完整清单与改键见偏好设置的「快捷键」页。
- Git 面板：显示变更文件，逐个暂存/撤销暂存/丢弃（丢弃需确认）、点击文件查看该文件的 diff（增删行着色），获取 / 拉取 / 推送，冲突文件会在顶部提示；后台任务运行时在 Close 旁显示处理中提示且不改变弹窗高度；分支管理不在这里做，面板只显示当前分支。
- 发送请求在后台线程执行，UI 不会卡住；结果会写入本地历史。

## 自定义主题

主题文件是 JSON，放在 `%APPDATA%\APICat\themes\`：

```json
{
  "name": "My Theme",
  "base": "apicat-dark",
  "dark": true,
  "colors": {
    "frame": "#17101F",
    "accent": "#A78BFA"
  }
}
```

- `base` 指向内置主题（`apicat-light` / `apicat-dark`），未列出的颜色继承基础主题。
- 可用颜色键：`frame`、`card`、`panel`、`text`、`textMuted`、`border`、`borderStrong`、`accent`、`selection`、`success`、`error`、`warning`，支持 `#RGB` 与 `#RRGGBB`。
- 在偏好设置中可以一键新建主题文件（写出全部颜色，改哪行改哪个色），或直接导入 VS Code 配色主题（`.json`，自动跟随 `include` 链并合成透明色）。
- 保存后通过偏好设置重新选择即可生效；文件位置可用「Copy folder path」复制。

历史与主题位于：

```text
%APPDATA%\APICat\history.json
%APPDATA%\APICat\themes\
```

应用设置与全局环境跟可执行文件放在一起，使用 TOML：

```text
<APICat.exe 所在目录>\settings.toml
<APICat.exe 所在目录>\global-environments.toml
```

旧版本的 `%APPDATA%\bruno-rust` 目录会在首次启动时整体迁移为 `%APPDATA%\APICat`；其中的 `settings.json` 与 `global-environments.json` 随后迁移为 TOML。

> 程序目录需要可写；如果放在只读位置（例如 Program Files），设置与全局环境会自动改存到 `%APPDATA%\APICat\settings.toml` 与 `global-environments.toml`。

## `.bru` 支持范围

已支持的主要段落：

- `meta`（`name`、`type`、`seq`、`tags`）
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options`（`url`、`body`、`auth`）
- `params:query`、`params:path`、`headers`
- `body:json`、`body:text`、`body:xml`、`body:sparql`（`body:graphql` 系列仅旧文件兼容读取，GraphQL 请求已不再支持）
- `body:form-urlencoded`、`body:multipart-form`、`body:file`
- `auth:basic`、`auth:bearer`、`auth:apikey`、`auth:digest`、`auth:oauth1`、`auth:oauth2`、`auth:ntlm`、`auth:awsv4`、`auth:wsse`、`auth:akamai-edgegrid`、`auth:none`、`auth:inherit`
- `auth:oauth2:additional_params:*` 段（授权、access token、refresh token 请求的 headers/queryparams/body；在 OpenCollection YAML 中也以 `additionalParameters` 往返）
- `vars:pre-request`、`vars:post-response`
- `script:pre-request`、`script:post-response`、`tests`、`docs`
- `assert` / `asserts`
- `settings`（`timeout`、`keepAliveInterval`、`maxRedirects`、`followRedirects`、`verifyTls`、`encodeUrl`）
- `example {}` 示例块（`name`、`description`、`request` 的 url/method/mode/params/headers/body，`response` 的 status/headers/body）
- `meta.tags` 列表（请求与文件夹/集合，文件夹 tags 级联到请求）
- 环境文件中的 `vars` 与 `vars:secret`
- 集合/文件夹的 `bruno.json` 与 `folder.bru` 默认配置

列表行支持 `~` 前缀（禁用）和 `@` 前缀（本地变量），文本块支持 Bruno 的三引号多行语法，并按公共缩进自动去缩进。

## OpenCollection YAML 支持范围

以 `opencollection.yml`（或 `opencollection.yaml`）为集合根的目录按 YAML 格式加载，保存时也写回 YAML（新建请求/文件夹/环境同样使用 `.yml`）：

- `info`（`name`、`type`、`seq`、`tags`）
- `http` 块：`method`、`url`、`headers`、`params`（`query` / `path`）、`body`、`auth`
- 请求体：`json`、`text`、`xml`、`sparql`、`form-urlencoded`、`multipart-form`、`file`
- `runtime`：`variables`（含 `number` / `boolean` / `object` 类型值）、`scripts`（`before-request` / `after-response` / `tests`）、`assertions`、`actions`
- `settings`（含 `maxRedirects`）、`docs`、`info.description` 等字段
- `info.tags`（请求/文件夹标签，文件夹级联到请求）
- `examples`：请求/响应对示例数组（`request` 的 url/method/params/headers/body 与 `response` 的 status/statusText/headers/body{type,data}）
- `folder.yml` 中的文件夹默认请求头/认证/变量/脚本/测试与文档
- `environments/*.yml` 中的变量、类型值与 `secret` 变量
- 集合 `config`：代理、客户端证书与 `extensions.bruno.http.version`

保存采用“在原文档上合并”的方式：本应用没有建模的字段（例如 `app`、`extensions`、未知的 `settings` 项）会原样保留。gRPC 按需求明确不做；WebSocket 请求项（`info.type: websocket` + `websocket` 块）会出现在树中并可连接收发；script / app 请求项仍不执行、不会出现在树中。

新建集合默认使用 OpenCollection YAML；`.bru` 集合仍按自身格式打开、运行与保存。

## 变量优先级

从低到高（与官方一致）：

```text
全局环境 < 集合默认值 < 环境变量 < 文件夹默认值 < 请求变量 < 运行时变量（脚本捕获、响应提取）< Prompt 变量
```

变量值会递归展开，最多迭代若干轮以解析 `{{a}}` 中引用 `{{b}}` 的情况。未解析的变量会保留原样，便于发现拼写错误。

内置变量包括 `{{$timestamp}}`、`{{$isoTimestamp}}`、`{{$randomUUID}}`、`{{$randomInt}}` 等，并支持 Bruno 的 `{{process.env.NAME}}` 写法。

## 断言语法

在 `assert` 段中每行一个校验：

```bru
assert {
  res.status: eq 200
  res.body.id: eq 1
  res.body.title: contains Bruno
  res.headers.content-type: contains json
}
```

支持的运算符（与官方 Bruno 一致的 28 个）：

| 运算符 | 说明 |
| --- | --- |
| `eq`（默认） | 严格相等；省略运算符或无法识别时也按 `eq` 处理 |
| `neq` | 不相等 |
| `gt` / `lt` / `gte` / `lte` | 数值比较（仅数字值可比较） |
| `in` / `notIn` | 属于 / 不属于逗号分隔列表（支持 `[a, b]` 写法） |
| `contains` / `notContains` | 包含 / 不包含（字符串为子串，数组为成员） |
| `length` | 字符串长度、数组元素数或对象键数 |
| `matches` / `notMatches` | 正则匹配（允许 `/…/` 包裹写法） |
| `startsWith` / `endsWith` | 前缀 / 后缀 |
| `between` | 数值闭区间，`min, max` |
| `isEmpty` / `isNotEmpty` | 空字符串 / 空数组 / 空对象 / null 为空 |
| `isNull` / `isUndefined` / `isDefined` | 值为 null / 路径不存在 / 路径存在 |
| `isTruthy` / `isFalsy` | 严格等于布尔 `true` / `false` |
| `isJson` / `isNumber` / `isString` / `isBoolean` / `isArray` | 类型检查 |

遗留写法 `not contains` 仍可读取，保存时统一为官方的 `notContains`。官方引擎没有的扩展：`res.size` 为解码后的响应体字节数（非 Content-Length）。

可读取的响应值：`res.status`、`res.statusText`、`res.responseTime`、`res.size`、`res.url`、`res.body`、`res.body.<路径>`（支持官方风格的 `items[0].id`、负下标 `items[-1]` 与 `a["b.c"]` 写法）、`res.headers.<名称>`。也接受带 `$` 前缀和 `response.` 前缀的写法。断言在 post-response 脚本与后置变量捕获之后执行（与官方一致），因此脚本里 `bru.setVar` 的变量可在断言值中使用；文件夹与集合级断言按顺序追加合并（官方未执行文件夹断言，这是 APICat 的扩展）。

## 脚本与测试

脚本在独立的 32 MB 栈线程中由 Boa 执行（避免 Windows 主线程栈溢出）。可用 API：

- `req`：`method`、`url`、`headers`、`body`，以及 `getUrl/setUrl`、`getMethod/setMethod`、`getHeader/setHeader/removeHeader`、`getHeaders`、`getBody/setBody`。
- `res`：`status`、`statusText`、`body`、`headers`、`responseTime`、`size`，以及 `getStatus`、`getStatusText`、`getBody`、`getHeader`、`getHeaders`、`getResponseTime`、`getSize`。
- `bru`：`setVar`、`getVar`、`deleteVar`、`setEnvVar`、`getEnvVar`、`deleteEnvVar`、`getGlobalEnvVar`、`setGlobalEnvVar`、`deleteGlobalEnvVar`、`getAllGlobalEnvVars`、`hasGlobalEnvVar`、`getGlobalEnvName`、`cwd`、`setNextRequest`、`runner.stopExecution` / `runner.skipRequest`，以及 `bru.sendRequest`（`await bru.sendRequest({ url, method, headers, data, params, timeout, validateStatus })`，返回 axios 风格响应，支持回调形式）。
- `expect`：`to.equal/equals/eql`、`include/contain`、`match`、`property`、`lengthOf`、`above/below/atLeast/atMost`、`a/an`、`true/false/null/undefined/ok/empty`，以及 `.not` 取反。
- `test(name, fn)` / `it(name, fn)` 与 `console.log/info/warn/error`。

脚本在 async 函数内执行，因此前置脚本、post-response 脚本与测试脚本的顶层都可以使用 `await`。

示例：

```js
test("returns a todo", function () {
  expect(res.getStatus()).to.equal(200);
  expect(res.getBody().id).to.equal(1);
  expect(res.getBody().title).to.be.a("string");
});

bru.setVar("todoId", res.getBody().id);
```

`bru.sendRequest` 发出独立请求，沿用集合代理、客户端证书与应用 TLS 策略；不使用集合 Cookie 罐，不插值 `{{变量}}`（需先调用 `bru.interpolate`），非 2xx 状态会 reject，除非 `validateStatus` 接受：

```js
const login = await bru.sendRequest({
  method: "POST",
  url: bru.interpolate("{{base}}/login"),
  data: { user: bru.getEnvVar("user") }
});
bru.setVar("token", login.data.token);
```

注意：这是内嵌的轻量运行时，不支持 `require()`、Node.js 内置模块或完整的 Chai 生态。请使用上面列出的 `expect` 子集。

## 测试

```powershell
cargo test --workspace
```

核心集成测试会在本机启动一个临时 TCP HTTP 服务器，不依赖外部网络。

## 已知限制

- OAuth 2.0 仅支持客户端凭证与密码授权，授权码 / 隐式流程尚未实现。
- 代理与客户端证书为集合级配置（请求级覆盖尚未实现）；客户端证书支持 PFX 与 PKCS#8 PEM；Cookie 罐按集合持久化在 `.bruno/cookies.json`。
- 脚本运行时不加载 Node 模块。在集合运行器中，`bru.setNextRequest(name)` 会跳转到匹配请求，`bru.setNextRequest(null)` 会结束本轮运行。
- `.bru` 解析器覆盖常用语法，但并非 Bruno 上游全部边缘语法的逐字节复刻。

## 许可证

MIT，见 [LICENSE](LICENSE)。
