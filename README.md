# APICat

**中文** | [English](#english)

APICat 是一个用 Rust 编写的 API 客户端，兼容 [Bruno](https://www.usebruno.com/) 的 `.bru` 与 OpenCollection YAML 文件：包含一个核心引擎，以及一个基于 [CPUI](https://crates.io/crates/cpui) 的即时模式桌面应用 `APICat`。集合仍然只是磁盘上的纯文本文件，可以像代码一样用 Git 管理。

APICat is a Rust API client compatible with [Bruno](https://www.usebruno.com/)'s `.bru` and OpenCollection YAML files: a core engine plus an immediate-mode desktop app named `APICat` built with [CPUI](https://crates.io/crates/cpui). Collections stay plain text on disk and version cleanly with Git.

---

## 中文

### 功能特性

- **官方风格的桌面界面**：无边框标题栏、集合侧栏、多请求标签页、请求在左/响应在右的布局、状态栏，以及亮/暗/跟随系统主题与自定义主题。
- **`.bru` 与 OpenCollection YAML**：读取和写回请求、文件夹、集合、环境变量与集合配置；打开目录时自动识别 `bruno.json` 或 `opencollection.yml`，新建集合可选择 YAML 格式。
- **HTTP 请求**：GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS 等，支持查询参数、路径参数、请求头和多种请求体。
- **请求体**：JSON、文本、XML、SPARQL、`x-www-form-urlencoded`、`multipart/form-data`、单文件上传。
- **鉴权**：Basic、Bearer Token、API Key（Header 或查询参数），以及从文件夹/集合继承的鉴权配置。
- **变量**：递归解析 `{{变量}}`，支持全局环境、集合、文件夹、环境、请求和运行时变量，以及 `process.env` 和常用内置函数；集合根目录的 `.env*` 文件在打开集合时自动读入 `{{process.env.NAME}}` 与脚本的 `process.env`。
- **Prompt 变量 `{{?名称}}`**：发送时弹窗逐项询问值（取消则本次不发送），值不落盘、每次发送重新询问；优先级最高，集合运行器中含 prompt 变量的请求按官方做法跳过并标注。
- **全局环境**：应用级多套命名全局环境，环境选择器下方切换激活项，「管理全局环境」对话框可新建/重命名/删除并编辑变量与密钥；脚本提供 `bru.getGlobalEnvVar` 系列读写并自动落盘。
- **变量侧栏**：工具栏 `{{}}` 按钮在请求区右侧停靠「变量」面板，按优先级从高到低分组展示运行时/请求/文件夹/环境/集合/全局/进程环境变量，值可直接编辑并写回对应文件；「请求中使用的变量」视图把每个 `{{引用}}` 归入它实际解析到的分组，未定义的引用可一键「设为变量」。
- **设为变量**：Params/Headers 表格每行的 `{{}}` 按钮把单元格值保存为变量，目标范围（请求/各文件夹/集合/环境/全局环境）下拉选择，可选密钥存储，并自动把原值替换为 `{{变量名}}` 引用。
- **响应示例**：响应区书签按钮把当前请求/响应对保存为示例，写入请求的官方格式（`.bru` 为 `example {}` 块，OpenCollection YAML 为 `examples:` 数组，含 URL、方法、查询/路径参数、请求头、请求体与状态码/响应头/响应体）；请求面板新增 Examples 标签列出示例，可 Try（以临时请求发送）或删除。
- **临时请求**：标签栏 `+` 新建不落盘的临时请求（`Untitled N`，存于应用临时目录）；`Ctrl+S` 时选择目标文件夹保存到集合，关闭标签即丢弃临时文件；示例的 Try 也走这条通道。
- **请求标签（tags）**：Settings 页的标签编辑为胶囊 chips（回车添加、X 移除，支持逗号分隔批量粘贴），集合/文件夹的 tags（`.bru` 的 `meta.tags`、YAML 的 `info.tags`）会级联到请求；Runner 运行对话框新增 Include/Exclude 标签筛选（包含需命中至少一个、排除命中即剔除，与官方一致）。
- **YAML 为主力格式**：新建集合默认使用 OpenCollection YAML；请求/文件夹的 tags、响应示例、环境、默认请求配置等均按官方 filestore 的 YAML 语义读写，已知命令与字段原样保留。
- **环境密钥变量**：环境编辑器的 Secrets 页可增删改密钥变量，值默认以圆点掩码显示、表头眼睛按钮切换明文；保存为官方的 `vars:secret` 格式（`~` 前缀表示禁用）。
- **代码编辑器查找**：`Ctrl+F` 在获得焦点的代码编辑器（Body/Script/Tests/Docs）右上角弹出悬浮查找条，不挤压编辑区：匹配计数、上一个/下一个导航，当前匹配行高亮并自动滚动到视野。
- **代码编辑器**：自绘编辑区（同 Winc 的做法）——语法高亮、行号、长行软折行，光标/选区/点击与字形精确对齐；支持 Ctrl+Z / Ctrl+Y 撤销重做、Ctrl+A/C/X/V、上下键跨折行段移动。
- **脚本与测试**：使用纯 Rust 的 [Boa](https://crates.io/crates/boa_engine) 引擎运行 Bruno 预请求脚本、后置脚本和测试；提供 `bru`、`req`、`res`、`expect`、`test`、`console`。
- **断言**：在 `.bru` 中用简洁语法做状态码、响应体字段、响应头等校验。
- **Markdown 文档预览**：请求 Docs 标签默认渲染 Markdown（标题、列表、任务框、引用、代码高亮、表格、链接），右上角的 **编辑/预览** 按钮在原版相同的位置切换源码；集合/文件夹设置中的文档也支持预览。集合菜单可把整棵树的文档导出为 Markdown 文件。
- **侧栏拖拽与右键菜单**：请求和文件夹可以拖入任意文件夹或拖回集合根节点，同层拖动可调整顺序；右键菜单与官方对齐，提供打开、运行、克隆、复制/粘贴、重命名、复制 URL、在文件夹中显示、设置与删除。侧栏宽度可拖拽调整，行尾的 `⋮` 操作按钮在鼠标悬浮该行时出现。
- **偏好设置**：外观与主题、正文字号、默认布局、自动保存（可选开关与延时）、历史管理等，保存在可执行文件旁的 `settings.toml`（旧版 `%APPDATA%` 中的 JSON 设置会在首次启动时自动迁移）。
- **集合运行器**：运行集合或文件夹前先在对话框中选择环境、迭代次数、请求间延迟和可选的 CSV/JSON 数据文件（每行注入一组变量，总轮数为迭代次数 × 数据行数）；Runner 标签页汇总通过/失败/跳过与耗时，数据驱动时按迭代编号显示，运行中可随时取消，"Run again" 重复原配置。
- **右下角 Toast 通知**：保存、复制、导入等操作的反馈同时以右下角浮动通知显示（成功绿色、错误红色），几秒后自动消失。
- **全局搜索**：`Ctrl+K` 或侧栏搜索按钮，跨请求搜索名称、URL、查询参数、请求头、请求体和文档，点击结果直接打开对应请求。
- **快捷键**：18 个可自定义动作（标签、侧栏、请求、集合与环境、搜索、其它六个分区），默认键与官方 Windows 版一致；偏好设置的“快捷键”页可点击录入新组合，冲突时提示占用方，支持行级与全部重置，改键保存在 `settings.toml`。
- **响应高亮与格式切换**：JSON/XML/HTML/JavaScript 响应语法高亮，JSON/XML/HTML/JavaScript/YAML/Raw/Hex/Base64 格式可切换；按需求只保留源码视图，不再提供渲染预览。响应体可按 JSON 括号、XML/HTML 标签或 YAML 缩进折叠（行号右侧 ▾/▸）。
- **环境管理**：环境对话框中新建、重命名、删除环境并直接编辑其变量。
- **导入与导出**：Postman v2.1 集合、Postman 环境、Insomnia v4/v5 与 OpenAPI 3 / Swagger 2（本地文件或 URL）导入为 YAML 集合；集合可导出为 Postman v2.1、OpenAPI 3 YAML 或单文件 Swagger UI 文档（内嵌 swagger-ui-dist，离线可用）。
- **Git**：查看变更文件、暂存、提交、获取（fetch）、拉取、推送（调用系统 git 客户端）。
- **三语界面**：简体中文 / 繁體中文 / English（默认跟随系统，偏好设置可切换）。
- **本地优先**：无需账号、无需云端；历史和最近集合仅保存在本机用户目录。
- **HTTPS 忽略证书校验**：内网自签名证书或主机名不匹配的 HTTPS 请求可直接发送（不校验证书链与主机名）；客户端证书支持 PFX 与 PKCS#8 PEM（按域名选择）。HTTP/2 支持 h2c 与 TLS。

### 项目结构

| 路径 | 说明 |
| --- | --- |
| `crates/bruno-core` | 核心库：`.bru` / OpenCollection YAML 解析与写入、集合加载、变量、HTTP、脚本、运行器、主题、历史 |
| `crates/bruno-gui` | CPUI 桌面应用，二进制名 `apicat`（发布为 `APICat.exe`） |
| `examples/demo-collection` | 可直接打开的示例集合（使用 JSONPlaceholder，需要联网） |

### 环境要求

- Rust **1.89+**（CPUI 的最低支持版本；本项目在 Rust 1.100 上构建验证）。
- Windows 10/11 是唯一的目标平台。
- 示例集合会访问 `https://jsonplaceholder.typicode.com`。

### 构建

```bat
.\build-windows.bat          :: 构建（实时显示每个编译信息）
.\build-windows.bat -v       :: 额外显示每条 rustc 命令
```

脚本默认按宿主三元组直接构建（本机即 `x86_64-pc-windows-msvc`），也可以传一个目标三元组显式指定。产物统一复制到 `dist\APICat.exe`，不再保留 `target\x86_64-pc-windows-msvc` 目录。

或手动构建：

```powershell
cargo build --release -p bruno-gui
Copy-Item target\release\apicat.exe dist\APICat.exe -Force
```

产物：`dist\APICat.exe`（桌面应用，Windows x64）。

开发时也可以直接：

```powershell
cargo run -p bruno-gui -- examples\demo-collection
```

### 桌面应用

不带参数启动会显示欢迎页，可以打开一个集合文件夹，或从最近集合列表中选择。文件夹必须包含 `bruno.json` 或 `opencollection.yml`（两种格式会自动识别）；新建集合默认使用 YAML（OpenCollection）格式，取消勾选则创建 `.bru` 集合。

主要操作：

- 左侧集合树选择请求：请求/文件夹可拖入文件夹或拖回根节点，同层拖动调整顺序；右键菜单（或悬浮行显示的 `⋮`）提供新建、运行、克隆、复制/粘贴、重命名、复制 URL、在文件夹中显示、设置与删除。侧栏与主区之间可拖动分隔条调整宽度。
- 多标签页：每个请求一个标签，带未保存标记，可关闭/关闭其他/全部关闭。
- 方法 + URL 栏；在 URL 输入框按 Enter 或点 **Send** 发送。
- 请求标签页：Params、Body、Headers、Auth、Docs、Examples、Vars、Script、Assert、Tests、Settings、History。
- 响应标签页：Response（复制/下载/按行过滤）、Headers、Timeline、Tests。
- 集合设置新增 **网络** 标签：HTTP/HTTPS/SOCKS4/SOCKS5 代理（Basic 认证、bypass 列表）、客户端证书（PFX 或 PKCS#8 PEM，按域名选择）、Cookie 查看与清除，以及 HTTP 版本选择（自动 / HTTP/1.1 / HTTP/2，对应官方 `bruno.json` 的 `http.version` 字段）。服务端证书与主机名校验始终忽略。
- 认证标签页与官方对齐：模式下拉 + 左标签/右输入的两列布局；密码类字段默认掩码（`•••`），行尾的眼睛按钮可切换明文显示。所有认证字段支持 `{{变量}}` 引用，发送时从集合变量、环境变量或系统环境变量解析。
- 生成代码对话框以右侧面板打开，窗口更大，按目标语言语法高亮（JavaScript 系、Python/Ruby、Shell/PHP）。
- 偏好设置以右侧大面板打开，各分区（通用/主题/显示/快捷键/关于）沿左侧竖向排列；关于页包含版本、功能清单、仓库、许可与构建信息。
- 启动时自动恢复上次打开的集合，无需每次手动选择。
- 响应为 `text/event-stream` 时自动按 SSE 流式解析：事件实时出现在 **Events** 标签页，长连接可在请求设置里把超时设为 0（不超时）。
- WebSocket 请求：新建时选 **WebSocket**（或文件夹菜单 **新建 WebSocket**）；URL 栏的 **连接/断开** 管连接，**发送**（或 `Ctrl+Enter`）发送当前选中的保存消息（未连接时先自动连接，与官方一致），Message 页每条消息也有独立发送。Message 页管理保存的消息（名称/类型/内容，点击即选中，另有 Prettify），右侧是 消息/请求头 两个标签：消息日志（发送/接收/信息/错误，含时间与字节数、关闭码）与一次性发送框，请求头标签显示握手的 101 状态与响应头。Headers/Auth 与 HTTP 请求一致，Settings 提供握手超时与保活间隔。`.bru` 使用官方的 `meta type: ws` + `ws { }` + 多个 `body:ws { }` 消息块（content 恒为 `'''` 块，缺省 type 按 text 显示），YAML 集合用 `info.type: websocket` + `websocket` 块；批量 Runner 与 Postman/OpenAPI 导出按官方行为跳过 WebSocket 请求。
- 发送在后台线程执行，发送期间界面仍可操作；结果返回后自动写入响应区与本地历史。
- 标题栏：左侧是应用菜单和集合下拉（新建请求/文件夹、集合设置、导入导出、运行集合等，位置同官方的工作区下拉），中间是 🐱 emoji（直接用 emoji 字体当 logo）和标题，右侧是偏好设置（`Ctrl+,`）、主题切换、历史；没有单独的集合工具栏。
- 文档导出：集合、文件夹与单个请求都能导出 Markdown 或 HTML。Markdown 含 Base URL、每个请求的方法与文档、参数表（名称/类型/是否必填/示例/说明）、认证小节（密钥打码）、请求体与 JSON 字段表、保存的响应示例以及一段可直接复制的 cURL（认证值留占位符）；HTML 是内嵌 swagger-ui-dist 与 OpenAPI 3 spec 的单文件 Swagger UI 页面（离线可用、支持锚点定位与 Try it out，base URL 按当前环境解析）。集合菜单、文件夹菜单与侧栏请求菜单分别提供 **导出文档… / 导出 HTML 文档…**（请求菜单为 **导出为 Markdown… / 导出为 HTML…**）。
- 偏好设置：外观（跟随系统/浅色/深色）、浅色与深色主题选择、新建主题文件、导入 VS Code 配色、正文字号、界面缩放、代码字体、默认布局、自动保存、清空历史、快捷键编辑，以右侧面板打开，分区沿左侧竖向排列。
- 状态栏：左端是环境下拉；右端依次是变量侧栏 / 运行器 / Git 按钮、请求状态、请求数、布局切换（左右/上下）、界面缩放（− 百分比 +，点百分比回到 100%）与版本号。代码字体在下次启动时生效。
- 快捷键：`Ctrl+S` 保存、`Ctrl+N` 新建请求、`Ctrl+Enter` 发送、`Ctrl+W` 关闭标签、`Ctrl+Tab` / `Ctrl+Shift+Tab` 切换标签、`Ctrl+K` 全局搜索、`Ctrl+,` 偏好设置；完整清单与改键见偏好设置的「快捷键」页。
- Git 面板：显示变更文件，逐个暂存/撤销暂存/丢弃（丢弃需确认）、点击文件查看该文件的 diff（增删行着色），获取 / 拉取 / 推送，冲突文件会在顶部提示；分支管理不在这里做，面板只显示当前分支。
- 发送请求在后台线程执行，UI 不会卡住；结果会写入本地历史。

### 自定义主题

主题文件是 JSON，放在 `%APPDATA%\APICat\themes\`：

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

### `.bru` 支持范围

已支持的主要段落：

- `meta`（`name`、`type`、`seq`、`tags`）
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options`（`url`、`body`、`auth`）
- `params:query`、`params:path`、`headers`
- `body:json`、`body:text`、`body:xml`、`body:sparql`（`body:graphql` 系列仅旧文件兼容读取，GraphQL 请求已不再支持）
- `body:form-urlencoded`、`body:multipart-form`、`body:file`
- `auth:basic`、`auth:bearer`、`auth:apikey`、`auth:digest`、`auth:oauth1`、`auth:oauth2`、`auth:ntlm`、`auth:awsv4`、`auth:wsse`、`auth:akamai-edgegrid`、`auth:none`、`auth:inherit`
- `vars:pre-request`、`vars:post-response`
- `script:pre-request`、`script:post-response`、`tests`、`docs`
- `assert` / `asserts`
- `settings`（`timeout`、`followRedirects`、`verifyTls`、`encodeUrl`）
- `example {}` 示例块（`name`、`description`、`request` 的 url/method/mode/params/headers/body，`response` 的 status/headers/body）
- `meta.tags` 列表（请求与文件夹/集合，文件夹 tags 级联到请求）
- 环境文件中的 `vars` 与 `vars:secret`
- 集合/文件夹的 `bruno.json` 与 `folder.bru` 默认配置

列表行支持 `~` 前缀（禁用）和 `@` 前缀（本地变量），文本块支持 Bruno 的三引号多行语法，并按公共缩进自动去缩进。

### OpenCollection YAML 支持范围

以 `opencollection.yml`（或 `opencollection.yaml`）为集合根的目录按 YAML 格式加载，保存时也写回 YAML（新建请求/文件夹/环境同样使用 `.yml`）：

- `info`（`name`、`type`、`seq`、`tags`）
- `http` 块：`method`、`url`、`headers`、`params`（`query` / `path`）、`body`、`auth`
- 请求体：`json`、`text`、`xml`、`sparql`、`form-urlencoded`、`multipart-form`、`file`
- `runtime`：`variables`（含 `number` / `boolean` / `object` 类型值）、`scripts`（`before-request` / `after-response` / `tests`）、`assertions`、`actions`
- `settings`、`docs`、`info.description` 等字段
- `info.tags`（请求/文件夹标签，文件夹级联到请求）
- `examples`：请求/响应对示例数组（`request` 的 url/method/params/headers/body 与 `response` 的 status/statusText/headers/body{type,data}）
- `folder.yml` 中的文件夹默认请求头/认证/变量/脚本/测试与文档
- `environments/*.yml` 中的变量、类型值与 `secret` 变量
- 集合 `config`：代理、客户端证书与 `extensions.bruno.http.version`

保存采用“在原文档上合并”的方式：本应用没有建模的字段（例如 `app`、`extensions`、未知的 `settings` 项）会原样保留。gRPC 按需求明确不做；WebSocket 请求项（`info.type: websocket` + `websocket` 块）会出现在树中并可连接收发；script / app 请求项仍不执行、不会出现在树中。

### 变量优先级

从低到高（与官方一致）：

```text
全局环境 < 集合默认值 < 环境变量 < 文件夹默认值 < 请求变量 < 运行时变量（脚本捕获、响应提取）< Prompt 变量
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

### 脚本与测试

脚本在独立的 32 MB 栈线程中由 Boa 执行（避免 Windows 主线程栈溢出）。可用 API：

- `req`：`method`、`url`、`headers`、`body`，以及 `getUrl/setUrl`、`getMethod/setMethod`、`getHeader/setHeader/removeHeader`、`getBody/setBody`。
- `res`：`status`、`statusText`、`body`、`headers`、`responseTime`、`size`，以及 `getStatus`、`getBody`、`getHeader`、`getHeaders`、`getResponseTime`、`getSize`。
- `bru`：`setVar`、`getVar`、`deleteVar`、`setEnvVar`、`getEnvVar`、`deleteEnvVar`、`getGlobalEnvVar`、`setGlobalEnvVar`、`deleteGlobalEnvVar`、`getAllGlobalEnvVars`、`hasGlobalEnvVar`、`getGlobalEnvName`、`cwd`。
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
- 代理与客户端证书为集合级配置（请求级覆盖尚未实现）；客户端证书支持 PFX 与 PKCS#8 PEM；Cookie 罐按集合持久化在 `.bruno/cookies.json`。
- 脚本运行时不加载 Node 模块；`bru.setNextRequest` 目前只是记录，运行器还不会跳转。
- `.bru` 解析器覆盖常用语法，但并非 Bruno 上游全部边缘语法的逐字节复刻。

### 许可证

MIT，见 [LICENSE](LICENSE)。

---

## English

### Highlights

- **Official-style desktop UI**: frameless title bar, collection sidebar, multi-tab requests, request-beside-response layout, status bar, and light/dark/system themes with custom theme support.
- **`.bru` and OpenCollection YAML**: reads and writes requests, folders, collections, environments and collection config; a directory is recognized by `bruno.json` or `opencollection.yml`, and new collections can be created in YAML.
- **HTTP**: GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS with query params, path params, headers and many body types.
- **Bodies**: JSON, text, XML, SPARQL, `x-www-form-urlencoded`, `multipart/form-data` and raw file upload.
- **Auth**: Basic, Bearer, API Key (header or query), Digest (401 challenge), OAuth 1.0 (HMAC-SHA1/SHA-256/PLAINTEXT), OAuth 2.0 (client credentials and password grants, cached tokens), NTLMv2, AWS Signature v4, WSSE and Akamai EdgeGrid, with inheritance from folders and the collection.
- **Variables**: recursive `{{var}}` interpolation across global environments, collection, folders, environments, requests and runtime values, plus `process.env` and built-ins.
- **Prompt variables `{{?name}}`**: the app asks for their values in a dialog on every send (cancel keeps the request unsent); values never persist, and the collection runner skips such requests with a note, as the official app does.
- **Global environments**: app-wide named environments with one active entry, switched in the environment selector and managed (create/rename/delete, variables and secrets) in their own dialog; scripts read and write them via the `bru.getGlobalEnvVar` family and writes persist.
- **Variables sidebar**: the toolbar `{{}}` button docks a variables panel right of the request pane, grouped runtime / request / folders / environment / collection / global / process env from highest precedence down; values edit in place back to their file, and the "Used in request" view places every `{{reference}}` in the scope that resolves it, with one-click "Set as variable" for the undefined ones.
- **Set as variable**: the `{{}}` button on every Params/Headers row saves the cell's value as a variable — target scope dropdown (request / each folder / collection / environment / global), optional secret storage, and the source value becomes a `{{name}}` reference.
- **Response examples**: the response pane's bookmark button saves the current request/response pair as an example, written into the request's `.bru` file as the official `example {}` blocks (URL, method, params, headers and body, with status, headers and body of the response). An Examples tab lists them with Try (sends as a transient request) and Delete.
- **Transient requests**: the tab bar's `+` opens an unsaved request (`Untitled N`, kept in the app's temp directory); `Ctrl+S` asks for a target folder to save it into the collection, and closing the tab discards the temp file. An example's Try reuses this path.
- **Request tags**: the Settings tab edits tags as chips (Enter adds, X removes, pasted comma lists split); folder and collection meta tags cascade into requests. The runner dialog gains Include/Exclude tag filters (include needs at least one match, any exclude match drops the request, as in the official runner).
- **Scripts and tests**: Bruno pre-request scripts, post-response scripts and tests run in the pure-Rust [Boa](https://crates.io/crates/boa_engine) engine, exposing `bru`, `req`, `res`, `expect`, `test` and `console`.
- **Assertions**: concise checks for status, response body fields, headers and more.
- **Markdown docs preview**: the request Docs tab renders Markdown by default (headings, lists, task boxes, quotes, highlighted code, tables, links); the **Edit/Preview** toggle sits at the top right, where the official app puts it. Collection and folder docs in settings preview the same way, and the collection menu exports the whole tree's docs as one Markdown file.
- **Sidebar drag and drop**: requests and folders drag into any folder or back to the collection root, and drag within a level to reorder. The context menu matches official Bruno: open, run, clone, copy/paste, rename, copy URL, show in folder, settings and delete. The sidebar width drags on a divider, and a row's `⋮` button appears while the pointer rests on it.
- **Preferences**: appearance and themes, text size, default layout, automatic saving (an optional switch with a delay) and history management, persisted in `settings.toml` next to the executable (older JSON preferences in `%APPDATA%` migrate on first start).
- **Collection runner**: run the collection or a folder in a Runner tab with per-request results; a running batch can be cancelled, and the requests that never started are listed as skipped.
- **Global search**: `Ctrl+K` or the sidebar search button searches every request's name, URL, query parameters, headers, body and docs; click a result to open the request.
- **Keyboard shortcuts**: 18 customizable actions in six sections (tabs, sidebar, requests, collections and environments, search, others), defaulting to the official Windows bindings. The preferences page records a new combination when you click one, refuses a combination another action already uses, and restores defaults per action or all at once.
- **Code editor**: the code areas paint themselves, the way Winc does — syntax highlighting, line numbers and soft wrapping, with the caret, the selection and clicks sitting on the glyphs. Ctrl+Z / Ctrl+Y undo and redo, Ctrl+A/C/X/V, and the up/down keys move across wrapped rows.
- **Response highlighting and formats**: JSON/XML/HTML/JavaScript responses are syntax highlighted, with JSON/XML/HTML/JavaScript/YAML/Raw/Hex/Base64 formats. Only the source view remains; rendered previews were intentionally removed.
- **Response body folding**: the blocks of a response body fold as they do in the official app. JSON folds by brackets (a link shows how many members an object or array holds), XML/HTML by matching tags (quotes, comments and CDATA are stepped over, and void elements open nothing), and YAML by indentation; a folded block keeps its line (`"headers": {↤6↦},`, `<div>↔</div>`, `server: ↔`). The marker and the link both unfold it.
- **Environment management**: create, rename and delete environments and edit their variables in the environments dialog.
- **Import and export**: Postman v2.1 collections, Postman environments, Insomnia v4/v5 and OpenAPI 3 / Swagger 2 (local file or URL) import as YAML collections; a collection exports to Postman v2.1, OpenAPI 3 YAML or a single-file Swagger UI page (swagger-ui-dist embedded, works offline).
- **Git**: changed files, stage, commit, fetch, pull and push via the system git client.
- **Three languages**: 简体中文 / 繁體中文 / English (follows the system by default; switch in Preferences).
- **Local-first**: no account or cloud; history lives only on your machine.
- **HTTPS ignores certificate validation**: intranet requests with self-signed certificates or hostname mismatches work directly (certificate chain and hostname are not verified); client certificates support PFX and PKCS#8 PEM, selected by domain. HTTP/2 works over TLS and cleartext h2c.

### Layout

| Path | Purpose |
| --- | --- |
| `crates/bruno-core` | Core library: `.bru` / OpenCollection YAML parser and writer, collection loading, variables, HTTP, scripts, runner, themes, history |
| `crates/bruno-gui` | CPUI desktop app, binary `apicat` (released as `APICat.exe`) |
| `examples/demo-collection` | Ready-to-open demo collection (uses JSONPlaceholder; needs internet) |

### Requirements

- Rust **1.89+** (CPUI's MSRV; verified with Rust 1.100).
- Windows 10/11 is the only target platform.
- The demo collection calls `https://jsonplaceholder.typicode.com`.

### Build

```bat
.\build-windows.bat
```

or manually:

```powershell
cargo build --release -p bruno-gui
```

Output: `dist\APICat.exe` (desktop app, Windows x64).

During development:

```powershell
cargo run -p bruno-gui -- examples\demo-collection
```

### Desktop app

Starting without an argument shows a welcome page with an open button and recent collections. A collection folder must contain `bruno.json` or `opencollection.yml` (the format is detected automatically); new collections default to OpenCollection YAML, and clearing the checkbox creates a `.bru` collection instead.

- Pick a request in the left tree (right-click for new request/folder, collapse and expand).
- Multi-tab: one tab per request, dirty markers, close / close others / close all.
- Method + URL bar; press Enter in the URL field or click **Send**.
- Request tabs: Params, Body, Headers, Auth, Docs, Examples, Vars, Script, Assert, Tests, Settings, History.
- Response tabs: Response (copy / download / line filter), Headers, Cookies, Timeline, Tests.
- Collection settings include a **Network** tab: HTTP/HTTPS/SOCKS4/SOCKS5 proxies (Basic auth and bypass list), client certificates (PFX or PKCS#8 PEM, selected by domain), cookie inspection and clearing, and an HTTP version picker (auto / HTTP/1.1 / HTTP/2, matching the official `bruno.json` `http.version` field). Server certificate and hostname verification are always skipped.
- Responses with `text/event-stream` are parsed as an SSE stream: events show up live in an **Events** tab, and long-lived streams can set the request timeout to 0 (no timeout).
- WebSocket requests: create one with the **WebSocket** type (or **New WebSocket** in a folder menu). **Connect / Disconnect** in the URL bar manages the socket, and **Send** (or `Ctrl+Enter`) sends the selected saved message, connecting first when needed, as the official app does; each message also has its own Send. The Message tab manages saved messages (name, type, content; clicking one selects it; Prettify formats them all). The right pane has Messages and Headers tabs: the log (sent / received / info / error, with time, byte counts and close codes) plus a one-off composer, and the handshake's 101 status with its response headers. Headers and Auth work as for HTTP requests, and Settings holds the handshake timeout and keep-alive interval. `.bru` files use the official `meta type: ws` with a `ws { }` block and one `body:ws { }` per message (content always a `'''` block; a missing type shows as text); YAML collections use `info.type: websocket` with a `websocket` block. Collection runs and Postman/OpenAPI exports skip WebSocket requests, as the official app does.
- Docs export: collections, folders and single requests all export as Markdown or HTML. Markdown carries the base URL, each request's method and docs, parameter tables (name/type/required/example/description), an authentication section (secrets masked), the request body with its JSON fields, the saved response examples and a ready-to-run cURL (authentication values stay placeholders); HTML is a single-file Swagger UI page embedding swagger-ui-dist and the OpenAPI 3 document (works offline, deep links, Try it out, base URL resolved from the active environment). The collection menu, the folder menu and the sidebar request menu offer **Export documentation… / Export HTML documentation…** (the request menu says **Export as Markdown… / Export as HTML…**).
- Title bar: the app menu and the collection dropdown on the left (new request / folder, collection settings, import and export, run the collection; where the official title bar has the workspace dropdown), the logo and the name in the center, and preferences (`Ctrl+,`), theme toggle and history on the right. There is no separate collection toolbar.
- Preferences: appearance (system/light/dark), light and dark theme pickers, new theme file, VS Code theme import, text size, interface zoom, code font, default layout, automatic saving, clear history, key bindings editor, in a side panel with the sections listed down the left.
- Status bar: the environment picker on the left; on the right the variables sidebar / runner / Git buttons, the request status and count, the layout toggle (side-by-side / stacked), the interface zoom (− percentage +; the percentage returns to 100%) and the version. The code font takes effect at the next start.
- Shortcuts: `Ctrl+S` save, `Ctrl+N` new request, `Ctrl+Enter` send, `Ctrl+W` close tab, `Ctrl+Tab` / `Ctrl+Shift+Tab` switch tabs, `Ctrl+K` global search, `Ctrl+,` preferences. The preferences page lists them all and lets you rebind them.
- Git panel: the changed files with per-file stage / unstage / discard (discard asks first), a diff of the clicked file with the added and removed lines in colour, fetch / pull / push, and a warning listing the files with unresolved conflicts. Branches are not managed here; the panel only shows the current one.
- Sends run on a background thread and repaint when finished; results are recorded in local history.

### Custom themes

Theme files are JSON in `%APPDATA%\APICat\themes\`:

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

History and themes:

```text
%APPDATA%\APICat\history.json
%APPDATA%\APICat\themes\
```

App preferences and global environments sit next to the executable, in TOML:

```text
<folder containing APICat.exe>\settings.toml
<folder containing APICat.exe>\global-environments.toml
```

Older `%APPDATA%\bruno-rust` folders are moved to `%APPDATA%\APICat` on first start; their `settings.json` and `global-environments.json` are then migrated to TOML.

> The program folder must be writable; from a read-only location such as Program Files, settings and global environments fall back to `%APPDATA%\APICat\settings.toml` and `global-environments.toml`.

### `.bru` coverage

Supported sections:

- `meta` (`name`, `type`, `seq`, `tags`)
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options` (`url`, `body`, `auth`)
- `params:query`, `params:path`, `headers`
- `body:json`, `body:text`, `body:xml`, `body:sparql` (`body:graphql` sections are still read for legacy files; GraphQL requests are no longer supported)
- `body:form-urlencoded`, `body:multipart-form`, `body:file`
- `auth:basic`, `auth:bearer`, `auth:apikey`, `auth:digest`, `auth:oauth1`, `auth:oauth2`, `auth:ntlm`, `auth:awsv4`, `auth:wsse`, `auth:akamai-edgegrid`, `auth:none`, `auth:inherit`
- `vars:pre-request`, `vars:post-response`
- `script:pre-request`, `script:post-response`, `tests`, `docs`
- `assert` / `asserts`
- `settings` (`timeout`, `followRedirects`, `verifyTls`, `encodeUrl`)
- `example {}` blocks (`name`, `description`, the `request` url/method/mode/params/headers/body and the `response` status/headers/body)
- `meta.tags` lists on requests and folders/collections; folder tags cascade into requests
- Environment `vars` and `vars:secret`
- Collection/folder defaults in `bruno.json` and `folder.bru`

List rows support `~` (disabled) and `@` (local) prefixes. Text blocks support Bruno's triple-quote multiline syntax and are dedented by their common indentation.

### OpenCollection YAML coverage

A directory rooted at `opencollection.yml` (or `.yaml`) loads as a YAML collection, and saves stay in YAML (new requests, folders and environments are created as `.yml`):

- `info` (`name`, `type`, `seq`, `tags`)
- `http` blocks: `method`, `url`, `headers`, `params` (`query` / `path`), `body`, `auth`
- Bodies: `json`, `text`, `xml`, `sparql`, `form-urlencoded`, `multipart-form`, `file`
- `runtime`: `variables` (including typed `number` / `boolean` / `object` values), `scripts` (`before-request` / `after-response` / `tests`), `assertions`, `actions`
- `settings`, `docs`, `info.description` and other item fields
- `info.tags` on requests and folders (folder tags cascade into requests)
- `examples`: request/response example arrays (`request` url/method/params/headers/body and `response` status/statusText/headers/body{type,data})
- Folder defaults in `folder.yml`: headers, auth, variables, scripts, tests and docs
- `environments/*.yml`: variables, typed values and `secret` variables
- Collection `config`: proxy, client certificates and `extensions.bruno.http.version`

Saving merges into the original document, so fields this app does not model (`app`, `extensions`, unknown `settings` entries) survive a round trip. gRPC is explicitly out of scope. WebSocket items (`info.type: websocket` with a `websocket` block) appear in the tree and connect from the request pane; script and app items are still not executed and do not appear in the tree.

New collections are created as OpenCollection YAML by default; `.bru` collections still open, run and save in their own format.

### Variable precedence

Low to high (matching the official app):

```text
global environment < collection defaults < environment < folder defaults < request < runtime values (scripts, response capture) < prompt variables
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

Operators (the same 28 as official Bruno):

| Operator | Meaning |
| --- | --- |
| `eq` (default) | Strict equality; an omitted or unknown operator also means `eq` |
| `neq` | Not equal |
| `gt` / `lt` / `gte` / `lte` | Numeric comparison (numbers only) |
| `in` / `notIn` | Member of a comma-separated list (`[a, b]` also accepted) |
| `contains` / `notContains` | Substring on strings, member on arrays |
| `length` | String length, array item count or object key count |
| `matches` / `notMatches` | Regular expression (`/…/` wrapping accepted) |
| `startsWith` / `endsWith` | Prefix / suffix |
| `between` | Inclusive numeric range, `min, max` |
| `isEmpty` / `isNotEmpty` | Empty string / array / object / null |
| `isNull` / `isUndefined` / `isDefined` | Value is null / path missing / path present |
| `isTruthy` / `isFalsy` | Strictly the boolean `true` / `false` |
| `isJson` / `isNumber` / `isString` / `isBoolean` / `isArray` | Type checks |

The legacy `not contains` spelling still reads back; saving normalizes to the official `notContains`. One extension over the official engine: `res.size` is the decoded body byte count (not Content-Length).

Readable values: `res.status`, `res.statusText`, `res.responseTime`, `res.size`, `res.url`, `res.body`, `res.body.<path>` (official-style `items[0].id`, negative `items[-1]` and `a["b.c"]` paths work), `res.headers.<name>`. A leading `$` and the `response.` prefix are also accepted. Assertions run after post-response scripts and captured variables (matching the official order), so variables set via `bru.setVar` are visible; collection- and folder-level asserts merge by append (official Bruno does not execute folder asserts — an APICat extension).

### Scripts and tests

Scripts run in Boa on a dedicated 32 MB-stack thread (the Windows main thread's default stack is too small for some scripts). Available APIs:

- `req`: `method`, `url`, `headers`, `body`, plus `getUrl/setUrl`, `getMethod/setMethod`, `getHeader/setHeader/removeHeader`, `getBody/setBody`.
- `res`: `status`, `statusText`, `body`, `headers`, `responseTime`, `size`, plus `getStatus`, `getBody`, `getHeader`, `getHeaders`, `getResponseTime`, `getSize`.
- `bru`: `setVar`, `getVar`, `deleteVar`, `setEnvVar`, `getEnvVar`, `deleteEnvVar`, `getGlobalEnvVar`, `setGlobalEnvVar`, `deleteGlobalEnvVar`, `getAllGlobalEnvVars`, `hasGlobalEnvVar`, `getGlobalEnvName`, `cwd`.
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
- The `.bru` parser covers common syntax but is not a byte-for-byte clone of every upstream edge case.

### License

MIT, see [LICENSE](LICENSE).