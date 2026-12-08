# Bruno for Rust

**中文** | [English](#english)

一个用 Rust 重写的 [Bruno](https://www.usebruno.com/) API 客户端：一个兼容 `.bru` 文件的核心引擎、一个命令行运行器 `bru`，以及一个基于 [CPUI](https://crates.io/crates/cpui) 的即时模式桌面应用 `bruno`。集合仍然只是磁盘上的纯文本文件，可以像代码一样用 Git 管理。

A Rust reimplementation of the [Bruno](https://www.usebruno.com/) API client: a `.bru`-compatible core engine, a CLI runner named `bru`, and an immediate-mode desktop app named `bruno` built with [CPUI](https://crates.io/crates/cpui). Collections stay plain text on disk and version cleanly with Git.

---

## 中文

### 功能特性

- **`.bru` 格式**：读取和写回请求、文件夹、集合、环境变量和 `bruno.json`。
- **HTTP 请求**：GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS 等，支持查询参数、路径参数、请求头和多种请求体。
- **请求体**：JSON、文本、XML、SPARQL、GraphQL（含 variables）、`x-www-form-urlencoded`、`multipart/form-data`、单文件上传。
- **鉴权**：Basic、Bearer Token、API Key（Header 或查询参数），以及从文件夹/集合继承的鉴权配置。
- **变量**：递归解析 `{{变量}}`，支持集合、文件夹、环境、请求、CLI 覆盖和运行时变量，以及 `process.env` 和常用内置函数。
- **脚本与测试**：使用纯 Rust 的 [Boa](https://crates.io/crates/boa_engine) 引擎运行 Bruno 预请求脚本、后置脚本和测试；提供 `bru`、`req`、`res`、`expect`、`test`、`console`。
- **断言**：在 `.bru` 中用简洁语法做状态码、响应体字段、响应头等校验。
- **运行器**：递归或非递归运行集合/文件夹/单个请求，支持失败即停、延迟、超时、仅跑带测试的请求。
- **报告**：JSON 与 JUnit XML；Bruno 兼容的退出码。
- **桌面应用**：集合树、请求编辑器、环境切换与编辑、发送请求、响应查看、历史记录、最近打开的集合。
- **本地优先**：无需账号、无需云端；历史和最近集合仅保存在本机用户目录。

### 项目结构

| 路径 | 说明 |
| --- | --- |
| `crates/bruno-core` | 核心库：`.bru` 解析/写入、集合加载、变量、HTTP、脚本、运行器、历史、报告 |
| `crates/bruno-cli` | 命令行工具，二进制名 `bru` |
| `crates/bruno-gui` | CPUI 桌面应用，二进制名 `bruno` |
| `examples/demo-collection` | 可直接打开的示例集合（使用 JSONPlaceholder，需要联网） |

### 环境要求

- Rust **1.89+**（CPUI 的最低支持版本；本项目在 Rust 1.100 上构建验证）。
- Windows 10/11 是主要开发和验证平台。核心库与 CLI 使用跨平台依赖，但桌面应用只在 Windows 上做过冒烟测试。
- 示例集合会访问 `https://jsonplaceholder.typicode.com`。

### 构建

```powershell
cargo build --release
```

产物：

- `target\release\bru.exe` — CLI
- `target\release\bruno.exe` — 桌面应用

开发时也可以直接：

```powershell
cargo run -p bruno-cli -- --help
cargo run -p bruno-gui -- examples\demo-collection
```

### 桌面应用

```powershell
cargo run -p bruno-gui -- examples\demo-collection
```

不带参数启动会显示欢迎页，可以打开一个集合文件夹，或从最近集合列表中选择。文件夹必须包含 `bruno.json`。

主要操作：

- 左侧集合树选择请求；顶部下拉框切换环境。
- 方法 + URL 栏；在 URL 输入框按 Enter 或点 **Send** 发送。
- 请求标签页：Params、Headers、Body、Auth、Scripts、Tests、Docs、Settings。
- 响应标签页：Body、Headers、Tests、Request（实际发送的 URL、请求头和请求体）。
- **File** 菜单：打开/新建集合、新建请求/文件夹、保存、退出。
- **View** 菜单：历史记录、环境变量编辑。
- 快捷键：`Ctrl+S` 保存当前请求，`Ctrl+N` 新建请求。
- 发送请求在后台线程执行，UI 不会卡住；结果会写入本地历史。

历史与最近集合位于：

```text
%APPDATA%\bruno-rust\history.json
```

### 命令行

```powershell
bru --help
bru list examples\demo-collection
bru info examples\demo-collection
bru run examples\demo-collection -r --env Local
bru history --limit 10
```

#### `bru run`

```text
Usage: bru run [OPTIONS] [PATH]

Arguments:
  [PATH]  Collection, folder or request file (defaults to the current directory)

Options:
  -r                           Walk into subfolders
      --env <NAME>             Environment name from the collection's environments folder
      --env-var <NAME=VALUE>   Override one environment variable (repeatable)
  -o, --output <FILE>          Write the report to this file
  -f, --format <FORMAT>        Report format: json or junit [default: json]
      --reporter-json <FILE>   Write a JSON report to this file
      --reporter-junit <FILE>  Write a JUnit report to this file
      --insecure               Allow insecure TLS connections
      --tests-only             Only run requests that have tests or assertions
      --bail                   Stop after the first failed request
      --delay <MS>             Milliseconds to wait between requests [default: 0]
      --timeout <MS>           Request timeout in milliseconds
```

**递归规则**（与 Bruno CLI 对齐）：

- 不传 `PATH` 时，默认运行当前目录所属集合的全部请求。
- 显式传入集合根目录且不加 `-r` 时，只运行根目录下的请求，不进入子文件夹。
- 显式传入文件夹且不加 `-r` 时，只运行该文件夹的直接子请求。
- 需要遍历子文件夹时加 `-r`。

示例：

```powershell
# 运行整个集合（递归），使用 Local 环境
bru run examples\demo-collection -r --env Local

# 只运行带测试/断言的请求，并写出两份报告
bru run examples\demo-collection -r --env Local --tests-only `
  --reporter-json out\results.json --reporter-junit out\results.xml

# 覆盖环境变量
bru run examples\demo-collection -r --env Local --env-var "host=https://example.com"

# 失败即停，请求间隔 200ms
bru run examples\demo-collection -r --bail --delay 200
```

报告输出目录必须已经存在（不会自动创建），否则以退出码 2 结束。

#### 退出码

| 退出码 | 含义 |
| --- | --- |
| 0 | 全部运行成功 |
| 1 | 请求或测试/断言失败 |
| 2 | 报告输出目录不存在 |
| 4 | 路径不在 Bruno 集合内 |
| 5 | 输入路径不存在 |
| 6 | 指定的环境不存在 |
| 8 | `--env-var` 格式错误 |
| 9 | 报告格式不是 `json` 或 `junit` |
| 255 | 其他错误 |

#### 其他命令

- `bru list [PATH]`：以树形列出集合中的请求。
- `bru info [PATH]`：显示集合名称、根目录、请求数、环境列表。
- `bru init [PATH] -n NAME`：新建一个包含 `bruno.json`、`collection.bru` 和 `environments/` 的集合。
- `bru history [--collection PATH] [-l LIMIT]`：查看最近运行记录（保存在用户数据目录）。

### `.bru` 支持范围

已支持的主要段落：

- `meta`（`name`、`type`、`seq`、`tags`）
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options`（`url`、`body`、`auth`）
- `params:query`、`params:path`、`headers`
- `body:json`、`body:text`、`body:xml`、`body:sparql`、`body:graphql`、`body:graphql:vars`
- `body:form-urlencoded`、`body:multipart-form`、`body:file`
- `auth:basic`、`auth:bearer`、`auth:apikey`、`auth:none`、`auth:inherit`
- `vars:pre-request`、`vars:post-response`
- `script:pre-request`、`script:post-response`、`tests`、`docs`
- `assert` / `asserts`
- `settings`（`timeout`、`followRedirects`、`verifyTls`、`encodeUrl`）
- 环境文件中的 `vars` 与 `vars:secret`
- 集合/文件夹的 `bruno.json` 与 `folder.bru` 默认配置

列表行支持 `~` 前缀（禁用）和 `@` 前缀（本地变量），文本块支持 Bruno 的三引号多行语法，并按公共缩进自动去缩进。

### 变量优先级

从低到高：

```text
集合默认值 < 文件夹默认值 < 环境变量 < 请求变量
          < CLI --env-var 覆盖 < 运行时变量（脚本捕获、响应提取）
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
- `bru`：`setVar`、`getVar`、`deleteVar`、`setEnvVar`、`getEnvVar`、`deleteEnvVar`、`cwd`、`bru.runner.stopExecution()`、`bru.runner.skipRequest()`。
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

- 尚未实现 Digest、OAuth 2.0、AWS 签名、代理、Cookie 罐和客户端证书。
- 脚本运行时不加载 Node 模块；`bru.setNextRequest` 目前只是记录，运行器还不会跳转。
- 桌面应用尚未内置集合运行器和导入功能（Bruno/Postman/OpenAPI），批量运行请使用 CLI。
- 图形界面以 Windows 为主要目标；其他平台的构建和文件对话框行为未验证。
- `.bru` 解析器覆盖常用语法，但并非 Bruno 上游全部边缘语法的逐字节复刻。

### 许可证

MIT，见 [LICENSE](LICENSE)。

---

## English

### Highlights

- **`.bru` format**: reads and writes requests, folders, collections, environments and `bruno.json`.
- **HTTP**: GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS with query params, path params, headers and many body types.
- **Bodies**: JSON, text, XML, SPARQL, GraphQL (with variables), `x-www-form-urlencoded`, `multipart/form-data` and raw file upload.
- **Auth**: Basic, Bearer and API Key (header or query), with inheritance from folders and the collection.
- **Variables**: recursive `{{var}}` interpolation across collection, folders, environments, requests, CLI overrides and runtime values, plus `process.env` and built-ins.
- **Scripts and tests**: Bruno pre-request scripts, post-response scripts and tests run in the pure-Rust [Boa](https://crates.io/crates/boa_engine) engine, exposing `bru`, `req`, `res`, `expect`, `test` and `console`.
- **Assertions**: concise checks for status, response body fields, headers and more.
- **Runner**: recursive or non-recursive collection/folder/request runs, bail, delay, timeout and tests-only mode.
- **Reports**: JSON and JUnit XML with Bruno-compatible exit codes.
- **Desktop app**: collection tree, request editor, environment switching/editing, send, response viewer, history and recent collections.
- **Local-first**: no account or cloud; history lives only on your machine.

### Layout

| Path | Purpose |
| --- | --- |
| `crates/bruno-core` | Core library: `.bru` parser/writer, collection loading, variables, HTTP, scripts, runner, history, reports |
| `crates/bruno-cli` | CLI tool, binary `bru` |
| `crates/bruno-gui` | CPUI desktop app, binary `bruno` |
| `examples/demo-collection` | Ready-to-open demo collection (uses JSONPlaceholder; needs internet) |

### Requirements

- Rust **1.89+** (CPUI's MSRV; verified with Rust 1.100).
- Windows 10/11 is the primary development and verification platform. The core and CLI use cross-platform crates, but the desktop app has only been smoke-tested on Windows.
- The demo collection calls `https://jsonplaceholder.typicode.com`.

### Build

```powershell
cargo build --release
```

Outputs:

- `target\release\bru.exe` — CLI
- `target\release\bruno.exe` — desktop app

During development:

```powershell
cargo run -p bruno-cli -- --help
cargo run -p bruno-gui -- examples\demo-collection
```

### Desktop app

```powershell
cargo run -p bruno-gui -- examples\demo-collection
```

Starting without an argument shows a welcome page with an open button and recent collections. A collection folder must contain `bruno.json`.

- Pick a request in the left tree; switch environments in the top bar.
- Method + URL bar; press Enter in the URL field or click **Send**.
- Request tabs: Params, Headers, Body, Auth, Scripts, Tests, Docs, Settings.
- Response tabs: Body, Headers, Tests, Request (the actual URL, headers and body sent).
- **File** menu: open/create collection, create request/folder, save, quit.
- **View** menu: history and environment editor.
- Shortcuts: `Ctrl+S` saves the current request, `Ctrl+N` creates a request.
- Sends run on a background thread and repaint when finished; results are recorded in local history.

History and recent collections:

```text
%APPDATA%\bruno-rust\history.json
```

### CLI

```powershell
bru --help
bru list examples\demo-collection
bru info examples\demo-collection
bru run examples\demo-collection -r --env Local
bru history --limit 10
```

#### `bru run`

```text
Usage: bru run [OPTIONS] [PATH]

Arguments:
  [PATH]  Collection, folder or request file (defaults to the current directory)

Options:
  -r                           Walk into subfolders
      --env <NAME>             Environment name from the collection's environments folder
      --env-var <NAME=VALUE>   Override one environment variable (repeatable)
  -o, --output <FILE>          Write the report to this file
  -f, --format <FORMAT>        Report format: json or junit [default: json]
      --reporter-json <FILE>   Write a JSON report to this file
      --reporter-junit <FILE>  Write a JUnit report to this file
      --insecure               Allow insecure TLS connections
      --tests-only             Only run requests that have tests or assertions
      --bail                   Stop after the first failed request
      --delay <MS>             Milliseconds to wait between requests [default: 0]
      --timeout <MS>           Request timeout in milliseconds
```

**Recursion rules** (matching the Bruno CLI):

- With no `PATH`, run the whole collection containing the current directory.
- An explicit collection root without `-r` runs only root-level requests.
- An explicit folder without `-r` runs only its direct child requests.
- Pass `-r` to walk into subfolders.

Examples:

```powershell
# Whole collection, recursive, Local environment
bru run examples\demo-collection -r --env Local

# Only requests with tests/assertions, writing both report formats
bru run examples\demo-collection -r --env Local --tests-only `
  --reporter-json out\results.json --reporter-junit out\results.xml

# Override an environment variable
bru run examples\demo-collection -r --env Local --env-var "host=https://example.com"

# Stop on first failure, wait 200 ms between requests
bru run examples\demo-collection -r --bail --delay 200
```

Report directories must already exist (they are not created automatically), otherwise the process exits with code 2.

#### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | All runs passed |
| 1 | A request or test/assertion failed |
| 2 | Report output directory does not exist |
| 4 | Path is not inside a Bruno collection |
| 5 | Input path does not exist |
| 6 | Requested environment does not exist |
| 8 | Malformed `--env-var` value |
| 9 | Report format is not `json` or `junit` |
| 255 | Other error |

#### Other commands

- `bru list [PATH]` — print the collection tree.
- `bru info [PATH]` — collection name, root, request count and environments.
- `bru init [PATH] -n NAME` — create a collection with `bruno.json`, `collection.bru` and `environments/`.
- `bru history [--collection PATH] [-l LIMIT]` — recent runs stored in the user data directory.

### `.bru` coverage

Supported sections:

- `meta` (`name`, `type`, `seq`, `tags`)
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options` (`url`, `body`, `auth`)
- `params:query`, `params:path`, `headers`
- `body:json`, `body:text`, `body:xml`, `body:sparql`, `body:graphql`, `body:graphql:vars`
- `body:form-urlencoded`, `body:multipart-form`, `body:file`
- `auth:basic`, `auth:bearer`, `auth:apikey`, `auth:none`, `auth:inherit`
- `vars:pre-request`, `vars:post-response`
- `script:pre-request`, `script:post-response`, `tests`, `docs`
- `assert` / `asserts`
- `settings` (`timeout`, `followRedirects`, `verifyTls`, `encodeUrl`)
- Environment `vars` and `vars:secret`
- Collection/folder defaults in `bruno.json` and `folder.bru`

List rows support `~` (disabled) and `@` (local) prefixes. Text blocks support Bruno's triple-quote multiline syntax and are dedented by their common indentation.

### Variable precedence

Low to high:

```text
collection defaults < folder defaults < environment < request
                    < CLI --env-var overrides < runtime values (scripts, response capture)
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
- `bru`: `setVar`, `getVar`, `deleteVar`, `setEnvVar`, `getEnvVar`, `deleteEnvVar`, `cwd`, `bru.runner.stopExecution()`, `bru.runner.skipRequest()`.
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

- Digest, OAuth 2.0, AWS signing, proxies, cookie jars and client certificates are not implemented.
- The script runtime cannot load Node modules; `bru.setNextRequest` is recorded but the runner does not jump yet.
- The desktop app has no built-in collection runner or importers (Bruno/Postman/OpenAPI); use the CLI for batch runs.
- The GUI targets Windows first; other platforms and native file dialogs are unverified.
- The `.bru` parser covers common syntax but is not a byte-for-byte clone of every upstream edge case.

### License

MIT, see [LICENSE](LICENSE).