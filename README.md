# Bruno for Rust

**中文** | [English](#english)

一个用 Rust 重写的 [Bruno](https://www.usebruno.com/) API 客户端：一个兼容 `.bru` 与 OpenCollection YAML 文件的核心引擎，以及一个基于 [CPUI](https://crates.io/crates/cpui) 的即时模式桌面应用 `bruno`。集合仍然只是磁盘上的纯文本文件，可以像代码一样用 Git 管理。

A Rust reimplementation of the [Bruno](https://www.usebruno.com/) API client: a core engine compatible with `.bru` and OpenCollection YAML files, and an immediate-mode desktop app named `bruno` built with [CPUI](https://crates.io/crates/cpui). Collections stay plain text on disk and version cleanly with Git.

---

## 中文

### 功能特性

- **官方风格的桌面界面**：无边框标题栏、集合侧栏、多请求标签页、请求在左/响应在右的布局、状态栏，以及亮/暗/跟随系统主题与自定义主题。
- **`.bru` 与 OpenCollection YAML**：读取和写回请求、文件夹、集合、环境变量与集合配置；打开目录时自动识别 `bruno.json` 或 `opencollection.yml`，新建集合可选择 YAML 格式。
- **HTTP 请求**：GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS 等，支持查询参数、路径参数、请求头和多种请求体。
- **请求体**：JSON、文本、XML、SPARQL、GraphQL（含 variables）、`x-www-form-urlencoded`、`multipart/form-data`、单文件上传。
- **GraphQL Schema 内省**：发送成功后自动向同一端点发送内省查询，响应区 **Schema** 标签页可按类型/字段过滤浏览 Query/Mutation/Subscription 及全部类型。
- **鉴权**：Basic、Bearer Token、API Key（Header 或查询参数），以及从文件夹/集合继承的鉴权配置。
- **变量**：递归解析 `{{变量}}`，支持集合、文件夹、环境、请求和运行时变量，以及 `process.env` 和常用内置函数。
- **脚本与测试**：使用纯 Rust 的 [Boa](https://crates.io/crates/boa_engine) 引擎运行 Bruno 预请求脚本、后置脚本和测试；提供 `bru`、`req`、`res`、`expect`、`test`、`console`。
- **断言**：在 `.bru` 中用简洁语法做状态码、响应体字段、响应头等校验。
- **Markdown 文档预览**：请求 Docs 标签默认渲染 Markdown（标题、列表、任务框、引用、代码高亮、表格、链接），右上角的 **编辑/预览** 按钮在原版相同的位置切换源码；集合/文件夹设置中的文档也支持预览。集合菜单可把整棵树的文档导出为 Markdown 文件。
- **侧栏拖拽与右键菜单**：请求和文件夹可以拖入任意文件夹或拖回集合根节点，同层拖动可调整顺序；右键菜单与官方对齐，提供打开、运行、克隆、复制/粘贴、重命名、复制 URL、在文件夹中显示、在终端中打开、设置与删除。
- **内置终端**：`Ctrl+T` 或工具栏终端按钮打开命令面板，在当前集合目录执行命令，`cd` 会保留；默认使用 `pwsh`，未安装时自动回退到 Windows PowerShell / `cmd.exe`，可在偏好设置中填写自定义 shell 或完整命令行。
- **偏好设置**：外观与主题、正文字号、默认布局、终端 shell、历史管理等，持久化到本机用户目录。
- **集合运行器**：在 Runner 标签页中运行整个集合或文件夹，查看通过/失败/跳过与耗时；运行中可随时取消，剩余请求会标记为跳过。
- **全局搜索**：`Ctrl+Shift+F` 或侧栏搜索按钮，跨请求搜索名称、URL、查询参数、请求头、请求体、GraphQL 变量和文档，点击结果直接打开对应请求。
- **响应高亮与格式切换**：JSON/XML/HTML/JavaScript 响应语法高亮，JSON/XML/HTML/JavaScript/Raw/Hex/Base64 格式可切换；按需求只保留源码视图，不再提供渲染预览。
- **环境管理**：环境对话框中新建、重命名、删除环境并直接编辑其变量。
- **导入**：Postman v2.1 与 OpenAPI 3（JSON/YAML）一键导入为 `.bru` 集合。
- **Git**：查看分支与变更文件、暂存、提交、拉取、推送（调用系统 git 客户端）。
- **三语界面**：简体中文 / 繁體中文 / English（默认跟随系统，偏好设置可切换）。
- **本地优先**：无需账号、无需云端；历史和最近集合仅保存在本机用户目录。

### 项目结构

| 路径 | 说明 |
| --- | --- |
| `crates/bruno-core` | 核心库：`.bru` / OpenCollection YAML 解析与写入、集合加载、变量、HTTP、脚本、运行器、主题、历史 |
| `crates/bruno-gui` | CPUI 桌面应用，二进制名 `bruno` |
| `examples/demo-collection` | 可直接打开的示例集合（使用 JSONPlaceholder，需要联网） |

### 环境要求

- Rust **1.89+**（CPUI 的最低支持版本；本项目在 Rust 1.100 上构建验证）。
- Windows 10/11 是唯一的目标平台。
- 示例集合会访问 `https://jsonplaceholder.typicode.com`。

### 构建

```powershell
.\build-windows.ps1
```

或使用不依赖 PowerShell 的批处理脚本：

```bat
.\build-windows.bat          :: 构建（实时显示每个编译信息）
.\build-windows.bat -v       :: 额外显示每条 rustc 命令
.\build-windows.bat -v x86_64-pc-windows-msvc   :: 指定目标
```

或手动构建：

```powershell
cargo build --release -p bruno-gui
```

产物：`dist\bruno.exe`（桌面应用，Windows x64）。

开发时也可以直接：

```powershell
cargo run -p bruno-gui -- examples\demo-collection
```

### 桌面应用

不带参数启动会显示欢迎页，可以打开一个集合文件夹，或从最近集合列表中选择。文件夹必须包含 `bruno.json` 或 `opencollection.yml`（两种格式会自动识别）；新建集合时可在对话框中勾选 YAML（OpenCollection）格式。

主要操作：

- 左侧集合树选择请求：请求/文件夹可拖入文件夹或拖回根节点，同层拖动调整顺序；右键菜单（或行尾 `⋮`）提供新建、运行、克隆、复制/粘贴、重命名、复制 URL、在文件夹中显示、在终端中打开、设置与删除。
- 多标签页：每个请求一个标签，带未保存标记，可关闭/关闭其他/全部关闭。
- 方法 + URL 栏；在 URL 输入框按 Enter 或点 **Send** 发送。
- 请求标签页（与官方一致）：Params、Body、Headers、Auth、Vars、Script、Assert、Tests、Docs、App、Settings。
- 响应标签页：Response（复制/下载/按行过滤）、Headers、Timeline、Tests。
- 集合设置新增 **网络** 标签：HTTP/HTTPS/SOCKS4/SOCKS5 代理（Basic 认证、bypass 列表）、客户端证书（PEM 证书+私钥或 PFX/PKCS#12）、Cookie 查看与清除，以及 HTTP 版本选择（自动 / HTTP/1.1 / HTTP/2，对应官方 `bruno.json` 的 `http.version` 字段）。
- 响应为 `text/event-stream` 时自动按 SSE 流式解析：事件实时出现在 **Events** 标签页，长连接可在请求设置里把超时设为 0（不超时）。
- 发送在后台线程执行，发送期间界面仍可操作；结果返回后自动写入响应区与本地历史。
- 标题栏：工作区菜单、偏好设置（`Ctrl+,`）、主题切换、历史。
- 内置终端：`Ctrl+T` 或集合工具栏的终端按钮打开，命令在集合目录执行并可 `cd`；偏好设置中的 **Shell** 默认 `pwsh`，可填写其他程序或完整命令行。集合菜单/侧栏更多菜单中的 **在终端中打开** 会把终端切到集合目录。
- 文档导出：集合菜单或侧栏更多菜单中的 **导出文档…** 按“集合 → 文件夹 → 请求”生成包含请求方法、URL 与 Markdown 文档的 `.md` 文件。
- 偏好设置：外观（跟随系统/浅色/深色）、浅色与深色主题选择、新建主题文件、导入 VS Code 配色、正文字号、默认布局、终端 shell、清空历史、快捷键一览。
- 状态栏：请求状态、环境、请求数、布局切换（左右/上下）、版本号。
- 快捷键：`Ctrl+S` 保存、`Ctrl+N` 新建请求、`Ctrl+Enter` 发送、`Ctrl+W` 关闭标签、`Ctrl+Tab` / `Ctrl+Shift+Tab` 切换标签、`Ctrl+T` 打开终端、`Ctrl+,` 偏好设置。
- 发送请求在后台线程执行，UI 不会卡住；结果会写入本地历史。

### 自定义主题

主题文件是 JSON，放在 `%APPDATA%\bruno-rust\themes\`：

```json
{
  "name": "My Theme",
  "base": "bruno-dark",
  "dark": true,
  "colors": {
    "frame": "#17101F",
    "accent": "#A78BFA"
  }
}
```

- `base` 指向内置主题（`bruno-light` / `bruno-dark`），未列出的颜色继承基础主题。
- 可用颜色键：`frame`、`card`、`panel`、`text`、`textMuted`、`border`、`borderStrong`、`accent`、`selection`、`success`、`error`、`warning`，支持 `#RGB` 与 `#RRGGBB`。
- 在偏好设置中可以一键新建主题文件（写出全部颜色，改哪行改哪个色），或直接导入 VS Code 配色主题（`.json`，自动跟随 `include` 链并合成透明色）。
- 保存后通过偏好设置重新选择即可生效；文件位置可用「Copy folder path」复制。

历史、最近集合与设置位于：

```text
%APPDATA%\bruno-rust\history.json
%APPDATA%\bruno-rust\settings.json
%APPDATA%\bruno-rust\themes\
```

### `.bru` 支持范围

已支持的主要段落：

- `meta`（`name`、`type`、`seq`、`tags`）
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options`（`url`、`body`、`auth`）
- `params:query`、`params:path`、`headers`
- `body:json`、`body:text`、`body:xml`、`body:sparql`、`body:graphql`、`body:graphql:vars`
- `body:form-urlencoded`、`body:multipart-form`、`body:file`
- `auth:basic`、`auth:bearer`、`auth:apikey`、`auth:digest`、`auth:oauth1`、`auth:oauth2`、`auth:ntlm`、`auth:awsv4`、`auth:wsse`、`auth:akamai-edgegrid`、`auth:none`、`auth:inherit`
- `vars:pre-request`、`vars:post-response`
- `script:pre-request`、`script:post-response`、`tests`、`docs`
- `assert` / `asserts`
- `settings`（`timeout`、`followRedirects`、`verifyTls`、`encodeUrl`）
- 环境文件中的 `vars` 与 `vars:secret`
- 集合/文件夹的 `bruno.json` 与 `folder.bru` 默认配置

列表行支持 `~` 前缀（禁用）和 `@` 前缀（本地变量），文本块支持 Bruno 的三引号多行语法，并按公共缩进自动去缩进。

### OpenCollection YAML 支持范围

以 `opencollection.yml`（或 `opencollection.yaml`）为集合根的目录按 YAML 格式加载，保存时也写回 YAML（新建请求/文件夹/环境同样使用 `.yml`）：

- `info`（`name`、`type`、`seq`、`tags`）
- `http` / `graphql` 块：`method`、`url`、`headers`、`params`（`query` / `path`）、`body`、`auth`
- 请求体：`json`、`text`、`xml`、`sparql`、`form-urlencoded`、`multipart-form`、`file`；GraphQL 的 `query` 与 `variables`
- `runtime`：`variables`（含 `number` / `boolean` / `object` 类型值）、`scripts`（`before-request` / `after-response` / `tests`）、`assertions`、`actions`
- `settings`、`docs`、`info.description` 等字段
- `folder.yml` 中的文件夹默认请求头/认证/变量/脚本/测试与文档
- `environments/*.yml` 中的变量、类型值与 `secret` 变量
- 集合 `config`：代理、客户端证书与 `extensions.bruno.http.version`

保存采用“在原文档上合并”的方式：本应用没有建模的字段（例如 `examples`、`app`、`extensions`、未知的 `settings` 项）会原样保留。官方的 gRPC / WebSocket / script / app 请求项暂不执行，也不会出现在树中。

### 变量优先级

从低到高：

```text
集合默认值 < 文件夹默认值 < 环境变量 < 请求变量 < 运行时变量（脚本捕获、响应提取）
```

变量值会递归展开，最多迭代若干轮以解析 `{{a}}` 中引用 `{{b}}` 的情况。未解析的变量会保留原样，便于发现拼写错误。

内置变量包括 `{{$timestamp}}`、`{{$isoTimestamp}}`、`{{$randomUUID}}`、`{{$randomInt}}` 等，并支持 Bruno 的 `{{process.env.NAME}}` 写法。

### 断言语法

在 `assert` 段中每行一个校验：

```bru
assert {
  res.status: eq 200
  res.body.id: eq 1
  res.body.title: contains Bruno
  res.headers.content-type: contains json
}
```

支持的运算符：

| 运算符 | 说明 |
| --- | --- |
| `eq`（默认） | 字符串相等；省略运算符时也按 `eq` 处理 |
| `neq` | 不相等 |
| `contains` | 包含子串 |
| `not contains` | 不包含子串 |
| `gt` / `lt` / `gte` / `lte` | 数值比较 |

可读取的响应值：`res.status`、`res.statusText`、`res.responseTime`、`res.size`、`res.body`、`res.body.<路径>`、`res.headers.<名称>`。也接受带 `$` 前缀和 `response.` 前缀的写法。

### 脚本与测试

脚本在独立的 32 MB 栈线程中由 Boa 执行（避免 Windows 主线程栈溢出）。可用 API：

- `req`：`method`、`url`、`headers`、`body`，以及 `getUrl/setUrl`、`getMethod/setMethod`、`getHeader/setHeader/removeHeader`、`getBody/setBody`。
- `res`：`status`、`statusText`、`body`、`headers`、`responseTime`、`size`，以及 `getStatus`、`getBody`、`getHeader`、`getHeaders`、`getResponseTime`、`getSize`。
- `bru`：`setVar`、`getVar`、`deleteVar`、`setEnvVar`、`getEnvVar`、`deleteEnvVar`、`cwd`。
- `expect`：`to.equal/equals/eql`、`include/contain`、`match`、`property`、`lengthOf`、`above/below/atLeast/atMost`、`a/an`、`true/false/null/undefined/ok/empty`，以及 `.not` 取反。
- `test(name, fn)` / `it(name, fn)` 与 `console.log/info/warn/error`。

示例：

```js
test("returns a todo", function () {
  expect(res.getStatus()).to.equal(200);
  expect(res.getBody().id).to.equal(1);
  expect(res.getBody().title).to.be.a("string");
});

bru.setVar("todoId", res.getBody().id);
```

注意：这是内嵌的轻量运行时，不支持 `require()`、Node.js 内置模块或完整的 Chai 生态。请使用上面列出的 `expect` 子集。

### 测试

```powershell
cargo test --workspace
```

核心集成测试会在本机启动一个临时 TCP HTTP 服务器，不依赖外部网络。

### 已知限制

- OAuth 2.0 仅支持客户端凭证与密码授权，授权码 / 隐式流程尚未实现。
- 代理与客户端证书为集合级配置（请求级覆盖尚未实现）；Cookie 罐按集合持久化在 `.bruno/cookies.json`。
- 脚本运行时不加载 Node 模块；`bru.setNextRequest` 目前只是记录，运行器还不会跳转。
- 内置终端按命令启动 shell，命令之间的环境变量不会保留（`cd` 目录会保留，并支持 `Ctrl+T` 重新打开）。
- `.bru` 解析器覆盖常用语法，但并非 Bruno 上游全部边缘语法的逐字节复刻。

### 许可证

MIT，见 [LICENSE](LICENSE)。

---

## English

### Highlights

- **Official-style desktop UI**: frameless title bar, collection sidebar, multi-tab requests, request-beside-response layout, status bar, and light/dark/system themes with custom theme support.
- **`.bru` and OpenCollection YAML**: reads and writes requests, folders, collections, environments and collection config; a directory is recognized by `bruno.json` or `opencollection.yml`, and new collections can be created in YAML.
- **HTTP**: GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS with query params, path params, headers and many body types.
- **Bodies**: JSON, text, XML, SPARQL, GraphQL (with variables), `x-www-form-urlencoded`, `multipart/form-data` and raw file upload.
- **GraphQL schema introspection**: after a successful send, the introspection query goes to the same endpoint, and the **Schema** tab in the response pane browses Query/Mutation/Subscription and every type with a filter.
- **Auth**: Basic, Bearer, API Key (header or query), Digest (401 challenge), OAuth 1.0 (HMAC-SHA1/SHA-256/PLAINTEXT), OAuth 2.0 (client credentials and password grants, cached tokens), NTLMv2, AWS Signature v4, WSSE and Akamai EdgeGrid, with inheritance from folders and the collection.
- **Variables**: recursive `{{var}}` interpolation across collection, folders, environments, requests and runtime values, plus `process.env` and built-ins.
- **Scripts and tests**: Bruno pre-request scripts, post-response scripts and tests run in the pure-Rust [Boa](https://crates.io/crates/boa_engine) engine, exposing `bru`, `req`, `res`, `expect`, `test` and `console`.
- **Assertions**: concise checks for status, response body fields, headers and more.
- **Markdown docs preview**: the request Docs tab renders Markdown by default (headings, lists, task boxes, quotes, highlighted code, tables, links); the **Edit/Preview** toggle sits at the top right, where the official app puts it. Collection and folder docs in settings preview the same way, and the collection menu exports the whole tree's docs as one Markdown file.
- **Sidebar drag and drop**: requests and folders drag into any folder or back to the collection root, and drag within a level to reorder. The context menu matches official Bruno: open, run, clone, copy/paste, rename, copy URL, show in folder, open in terminal, settings and delete.
- **Built-in terminal**: `Ctrl+T` or the toolbar terminal button opens a command panel in the collection folder; `cd` persists. It defaults to `pwsh`, falls back to Windows PowerShell / `cmd.exe`, and accepts a custom shell or full command line in Preferences.
- **Preferences**: appearance and themes, text size, default layout, terminal shell and history management, persisted locally.
- **Collection runner**: run the collection or a folder in a Runner tab with per-request results; a running batch can be cancelled, and the requests that never started are listed as skipped.
- **Global search**: `Ctrl+Shift+F` or the sidebar search button searches every request's name, URL, query parameters, headers, body, GraphQL variables and docs; click a result to open the request.
- **Response highlighting and formats**: JSON/XML/HTML/JavaScript responses are syntax highlighted, with JSON/XML/HTML/JavaScript/Raw/Hex/Base64 formats. Only the source view remains; rendered previews were intentionally removed.
- **Environment management**: create, rename and delete environments and edit their variables in the environments dialog.
- **Import**: Postman v2.1 and OpenAPI 3 (JSON/YAML) become `.bru` collections in one click.
- **Git**: branch, changed files, stage, commit, pull and push via the system git client.
- **Three languages**: 简体中文 / 繁體中文 / English (follows the system by default; switch in Preferences).
- **Local-first**: no account or cloud; history lives only on your machine.

### Layout

| Path | Purpose |
| --- | --- |
| `crates/bruno-core` | Core library: `.bru` / OpenCollection YAML parser and writer, collection loading, variables, HTTP, scripts, runner, themes, history |
| `crates/bruno-gui` | CPUI desktop app, binary `bruno` |
| `examples/demo-collection` | Ready-to-open demo collection (uses JSONPlaceholder; needs internet) |

### Requirements

- Rust **1.89+** (CPUI's MSRV; verified with Rust 1.100).
- Windows 10/11 is the only target platform.
- The demo collection calls `https://jsonplaceholder.typicode.com`.

### Build

```powershell
.\build-windows.ps1
```

or manually:

```powershell
cargo build --release -p bruno-gui
```

Output: `dist\bruno.exe` (desktop app, Windows x64).

During development:

```powershell
cargo run -p bruno-gui -- examples\demo-collection
```

### Desktop app

Starting without an argument shows a welcome page with an open button and recent collections. A collection folder must contain `bruno.json` or `opencollection.yml` (the format is detected automatically); the new-collection dialog can create either format.

- Pick a request in the left tree (right-click for new request/folder, collapse and expand).
- Multi-tab: one tab per request, dirty markers, close / close others / close all.
- Method + URL bar; press Enter in the URL field or click **Send**.
- Request tabs (matching official Bruno): Params, Body, Headers, Auth, Vars, Script, Assert, Tests, Docs, App, Settings.
- Response tabs: Response (copy / download / line filter), Headers, Timeline, Tests.
- Collection settings include a **Network** tab: HTTP/HTTPS/SOCKS4/SOCKS5 proxies (Basic auth and bypass list), client certificates (PEM certificate + key or PFX/PKCS#12), cookie inspection and clearing, and an HTTP version picker (auto / HTTP/1.1 / HTTP/2, matching the official `bruno.json` `http.version` field).
- Responses with `text/event-stream` are parsed as an SSE stream: events show up live in an **Events** tab, and long-lived streams can set the request timeout to 0 (no timeout).
- Built-in terminal: `Ctrl+T` or the collection toolbar's terminal button opens a command panel in the collection folder; `cd` persists. **Shell** in Preferences defaults to `pwsh` and accepts another program or full command line. **Open in terminal** in the collection menus switches the terminal to the collection folder.
- Docs export: **Export documentation…** in the collection menu or sidebar More menu writes a `.md` file with the collection, folder headings and each request's method, URL and Markdown docs.
- Title bar: workspace menu, preferences (`Ctrl+,`), theme toggle, history.
- Preferences: appearance (system/light/dark), light and dark theme pickers, new theme file, VS Code theme import, text size, default layout, terminal shell, clear history, key bindings list.
- Status bar: request status, environment, request count, layout toggle (side-by-side / stacked), version.
- Shortcuts: `Ctrl+S` save, `Ctrl+N` new request, `Ctrl+Enter` send, `Ctrl+W` close tab, `Ctrl+Tab` / `Ctrl+Shift+Tab` switch tabs, `Ctrl+T` open the terminal, `Ctrl+,` preferences.
- Sends run on a background thread and repaint when finished; results are recorded in local history.

### Custom themes

Theme files are JSON in `%APPDATA%\bruno-rust\themes\`:

```json
{
  "name": "My Theme",
  "base": "bruno-dark",
  "dark": true,
  "colors": {
    "frame": "#17101F",
    "accent": "#A78BFA"
  }
}
```

- `base` refers to a built-in theme (`bruno-light` / `bruno-dark`); colors you omit are inherited.
- Color keys: `frame`, `card`, `panel`, `text`, `textMuted`, `border`, `borderStrong`, `accent`, `selection`, `success`, `error`, `warning`; `#RGB` and `#RRGGBB` are accepted.
- Preferences can create a theme file for you (every color written out, edit one line to change one color) or import a VS Code color theme (`.json`, following `include` chains and compositing alpha).
- Pick the theme in Preferences to apply it; use "Copy folder path" to locate the folder.

History, recent collections and settings:

```text
%APPDATA%\bruno-rust\history.json
%APPDATA%\bruno-rust\settings.json
%APPDATA%\bruno-rust\themes\
```

### `.bru` coverage

Supported sections:

- `meta` (`name`, `type`, `seq`, `tags`)
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options` (`url`, `body`, `auth`)
- `params:query`, `params:path`, `headers`
- `body:json`, `body:text`, `body:xml`, `body:sparql`, `body:graphql`, `body:graphql:vars`
- `body:form-urlencoded`, `body:multipart-form`, `body:file`
- `auth:basic`, `auth:bearer`, `auth:apikey`, `auth:digest`, `auth:oauth1`, `auth:oauth2`, `auth:ntlm`, `auth:awsv4`, `auth:wsse`, `auth:akamai-edgegrid`, `auth:none`, `auth:inherit`
- `vars:pre-request`, `vars:post-response`
- `script:pre-request`, `script:post-response`, `tests`, `docs`
- `assert` / `asserts`
- `settings` (`timeout`, `followRedirects`, `verifyTls`, `encodeUrl`)
- Environment `vars` and `vars:secret`
- Collection/folder defaults in `bruno.json` and `folder.bru`

List rows support `~` (disabled) and `@` (local) prefixes. Text blocks support Bruno's triple-quote multiline syntax and are dedented by their common indentation.

### OpenCollection YAML coverage

A directory rooted at `opencollection.yml` (or `.yaml`) loads as a YAML collection, and saves stay in YAML (new requests, folders and environments are created as `.yml`):

- `info` (`name`, `type`, `seq`, `tags`)
- `http` / `graphql` blocks: `method`, `url`, `headers`, `params` (`query` / `path`), `body`, `auth`
- Bodies: `json`, `text`, `xml`, `sparql`, `form-urlencoded`, `multipart-form`, `file`; GraphQL `query` and `variables`
- `runtime`: `variables` (including typed `number` / `boolean` / `object` values), `scripts` (`before-request` / `after-response` / `tests`), `assertions`, `actions`
- `settings`, `docs`, `info.description` and other item fields
- Folder defaults in `folder.yml`: headers, auth, variables, scripts, tests and docs
- `environments/*.yml`: variables, typed values and `secret` variables
- Collection `config`: proxy, client certificates and `extensions.bruno.http.version`

Saving merges into the original document, so fields this app does not model (`examples`, `app`, `extensions`, unknown `settings` entries) survive a round trip. Official gRPC / WebSocket / script / app items are not executed and do not appear in the tree.

### Variable precedence

Low to high:

```text
collection defaults < folder defaults < environment < request < runtime values (scripts, response capture)
```

Values are interpolated recursively over several passes so `{{a}}` can reference `{{b}}`. Unknown variables are left intact, which makes typos easy to spot.

Built-ins include `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomUUID}}`, `{{$randomInt}}`, and `{{process.env.NAME}}` is supported.

### Assertions

One check per line in an `assert` block:

```bru
assert {
  res.status: eq 200
  res.body.id: eq 1
  res.body.title: contains Bruno
  res.headers.content-type: contains json
}
```

Operators:

| Operator | Meaning |
| --- | --- |
| `eq` (default) | String equality; omitting the operator also means `eq` |
| `neq` | Not equal |
| `contains` | Contains a substring |
| `not contains` | Does not contain a substring |
| `gt` / `lt` / `gte` / `lte` | Numeric comparison |

Readable values: `res.status`, `res.statusText`, `res.responseTime`, `res.size`, `res.body`, `res.body.<path>`, `res.headers.<name>`. A leading `$` and the `response.` prefix are also accepted.

### Scripts and tests

Scripts run in Boa on a dedicated 32 MB-stack thread (the Windows main thread's default stack is too small for some scripts). Available APIs:

- `req`: `method`, `url`, `headers`, `body`, plus `getUrl/setUrl`, `getMethod/setMethod`, `getHeader/setHeader/removeHeader`, `getBody/setBody`.
- `res`: `status`, `statusText`, `body`, `headers`, `responseTime`, `size`, plus `getStatus`, `getBody`, `getHeader`, `getHeaders`, `getResponseTime`, `getSize`.
- `bru`: `setVar`, `getVar`, `deleteVar`, `setEnvVar`, `getEnvVar`, `deleteEnvVar`, `cwd`.
- `expect`: `to.equal/equals/eql`, `include/contain`, `match`, `property`, `lengthOf`, `above/below/atLeast/atMost`, `a/an`, `true/false/null/undefined/ok/empty`, and `.not`.
- `test(name, fn)` / `it(name, fn)` and `console.log/info/warn/error`.

Example:

```js
test("returns a todo", function () {
  expect(res.getStatus()).to.equal(200);
  expect(res.getBody().id).to.equal(1);
  expect(res.getBody().title).to.be.a("string");
});

bru.setVar("todoId", res.getBody().id);
```

Note: this is a lightweight embedded runtime. It does not support `require()`, Node.js built-ins or the full Chai ecosystem; use the `expect` subset listed above.

### Tests

```powershell
cargo test --workspace
```

The core integration tests start a local TCP HTTP server and do not need external network access.

### Known limitations

- OAuth 2.0 supports client credentials and password grants, not authorization code or implicit flows.
- Proxies and client certificates are configured per collection (request-level overrides are not implemented); the cookie jar is persisted per collection in `.bruno/cookies.json`.
- The script runtime cannot load Node modules; `bru.setNextRequest` is recorded but the runner does not jump yet.
- The built-in terminal starts a shell per command, so environment variables do not persist between commands (`cd` does, and `Ctrl+T` reopens the panel).
- The `.bru` parser covers common syntax but is not a byte-for-byte clone of every upstream edge case.

### License

MIT, see [LICENSE](LICENSE).