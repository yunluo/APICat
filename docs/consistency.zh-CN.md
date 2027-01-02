# 与官方 Bruno 的一致性核对（2.0.0）

[English](consistency.md) | **简体中文**

对照基准：`packages/bruno-lang` v2 语法测试样例（`fixtures/request.bru`、`settings-all-options.bru`、`custom-method.bru`、`fixtures/collection.bru`）。
核对方式：`crates/apicat-core/tests/consistency_official.rs` 直接解析官方样例文件并逐字段断言（路径可用环境变量 `OFFICIAL_BRUNO_HOME` 指向任意官方仓库检出）。

## 核对后已对齐

| 项 | 结果 |
|---|---|
| meta（name/type/seq/tags） | ✅ |
| 方法段选择器 + `auth:`/`body:` 子键 | ✅ |
| query/path/header 表（含 `~` 禁用、引号键、冒号键、`{braces}` 键） | ✅ |
| **多 auth 段共存**（basic/bearer/digest/wsse/awsv4/oauth2 + `auth { mode }` 选择器） | ✅ 已修复：未激活段保留在 `extra_auth`，写回不再丢失 |
| `auth:oauth2:additional_params:*` 段（auth/access_token/refresh 请求的 headers/queryparams/body） | ✅ 解析为额外 auth 段（保留启用态与 `~`），OAuth2 令牌/刷新请求会插值并发送；OpenCollection YAML `auth.additionalParameters.{authorizationRequest,accessTokenRequest,refreshTokenRequest}` 与同一组段双向往返 |
| OAuth1 `private_key` 的 `@file(path)` / 内联 PEM | ✅ `.bru` 的 `@file(...)` 保留为文件文本，发送时按集合根解析相对路径；编辑器的 Upload File 写入相对集合的 `@file(path)`（不额外写入 `privateKeyType`）；YAML `privateKey: { type, value }` 归一为 `.bru` 的 `private_key` / `privateKeyType` 并写回；RSA-SHA1/256/512 使用 PKCS#8 或 PKCS#1 PEM |
| OAuth1 认证字段键（`placement`、`callback_url`、`include_body_hash`） | ✅ 已修复：统一为官方规范键（`placement`、`callback_url`、`include_body_hash`）；旧 camelCase、`add_params_to` 与 `queryparams` 值读取时归一并以官方键写回；YAML `callbackUrl` / `includeBodyHash` / `placement` 与同一组键双向往返 |
| `body:file` 的 `@file(path) @contentType(...)` 注解 | ✅（value 内注解；multipart 行尾的 `@contentType(...)` 读成该行的 content-type，写回时补上；`@file(a\|b)` 多文件、多行值 `''' ... ''' @contentType(...)` 均支持；相对路径按集合根解析） |
| `vars:pre-request / post-response`（`~` 禁用、`@` 本地） | ✅ |
| `assert` 段 | ✅ |
| `script / tests / docs` 文本块与三引号多行 | ✅ |
| `settings` 段：`timeout`（`inherit` / 0 / 毫秒）、`followRedirects`、`forwardAuthorizationHeader`、`maxRedirects`、`encodeUrl`、`omitHeaders`、`keepAliveInterval`、`verifyTls`（扩展） | ✅ 官方默认值：存在 settings 段时总是显式产出 `timeout`（默认 0）与 `encodeUrl`（默认 false）；布尔字段按严格 `"true"` 读取；`maxRedirects` 按数字截断（移除旧 50 上限）并应用；`omitHeaders` 列表可解析/写回；OpenCollection YAML 设置（`encodeUrl`、`followRedirects`、`maxRedirects`、`forwardAuthorizationHeader`、`omitHeaders`、`timeout` 数字/inherit）采用官方默认值（encodeUrl/follow/forward 默认 true，maxRedirects 默认 5） |
| **`@description("...")` 行注解** | ✅ 已修复：不再被误解析为变量；query/headers/vars/assert 各行写回时都会带出 |
| 自定义方法（`http { method: FETCH }`） | ✅ |
| 集合级 `collection.bru`（headers/auth 选择器/vars/scripts） | ✅ |
| `example {}` 块（2.0 新增） | ✅ 请求/响应、状态、头、体均解析并写回 |
| 写回（round-trip）后再次解析字段一致 | ✅ |

### 跨平台兼容性检查（2027-01-01）

对照官方：`bruno-app/src/utils/common/path.js`（`path.win32` / `path.posix` 选择与跨平台 `posixify` 说明）。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 相对路径比较 | Windows 路径忽略大小写，POSIX 路径区分大小写 | `fsutil::relative_path` 仅在 Windows 折叠大小写；不同根目录时返回原始绝对路径（不带 `\\?\` verbatim 前缀）；存在的路径先 canonicalize，回归测试比较不存在的路径，因此在默认大小写不敏感的 macOS 卷上同样可运行 | ✅ |
| 请求内存储的文件路径 | 部分字段（OAuth1 私钥、multipart 文件、客户端证书）保留平台原生分隔符；官方路径工具注明跨平台配置宜用 POSIX `/` | `fsutil::resolve_relative_path` 按集合根解析 `@file(...)`、OAuth1 私钥与客户端证书；macOS/Linux 上字面路径不存在且含 `\` 时改用 `/` 重试；OAuth1 私钥 chip 对两种分隔符都只显示末段文件名 | ✅ |
| 32 位整数运算 | — | NTLM target-info 偏移使用 `checked_add`；VS Code 主题大小先按 `u64` 比较再收窄到 `usize`；文件夹 `seq` 转换饱和处理而非截断 | ✅ |
| 非 Windows 构建卫生 | — | Windows 专用导入/分支均按 cfg 隔离；WebSocket 代理的可变警告与构建脚本 `PathBuf` 导入在非 Windows 下不再产生警告 | ✅ |

## 已知的剩余差异

- **v1 旧格式**（`body(type=json)` 平铺语法）：不支持，官方 2.0 亦以 v2 为主。
- **多个 auth 段的激活规则**：无 `auth:` 选择器时我们激活第一个块（上游行为待进一步确认）。

## 功能批次核对记录

### 请求 / 认证 / 脚本 / 格式对齐检查（2027-01-01）

对照官方源码：请求运行时（`bruno-electron/src/ipc/network/{prepare-request,interpolate-vars,index,ws-event-handlers}.js`）、认证辅助（`bruno-requests/src/auth`、`bruno-electron/src/utils/{oauth2,collection}.js`）、YAML 转换（`bruno-filestore/src/formats/yml/common/auth-oauth2.ts`、`bruno-lang/v2/src/{bruToJson,jsonToBru}.js`）、脚本运行时（`bruno-js/src/{bru,bruno-request,bruno-response,cookie-list}.js`）、代码生成（`bruno-common/src/generate-code/har/index.ts`、`snippet-generator.js`）。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 请求设置 / 重定向 / 默认请求头 | maxRedirects 默认 5、followRedirects=false→0、超限返回最后一个 3xx、301/302/303→GET（保留 HEAD/307/308）、跨域移除 `x-amz-*` 与 Authorization（除非 forwardAuthorizationHeader）、默认 UA/Accept/Accept-Encoding/Connection、omitHeaders | 一致；手动重定向循环，默认头在认证签名前加入并受 omitHeaders / 脚本 deleteHeader 抑制；补充 brotli 解码以支持官方 `br` 编码 | ✅ |
| URL 构建 | WHATWG 显式协议判断、无协议走 http、encodeUrl 路径解码再编码 / 查询内容无关、整段与 OData 路径参数原始值替换、API Key query `URLSearchParams.set` | 一致；查询表不再重复追加，仅在 URL 无查询时回退使用 | ✅ |
| 认证 | Digest MD5 字段顺序、WSSE 十六进制 nonce + base64(十六进制 SHA1)、EdgeGrid EG1 规范签名、AWS V4 profile ini 回退、OAuth1 HMAC/PLAINTEXT/RSA + `@file` 私钥 + body hash、OAuth2 客户端/密码令牌、附加参数、刷新、credentialsId 缓存、id_token 来源、autoFetch/autoRefresh 回退 | 一致；OAuth2 授权码/隐式交互流程与 PKCE 仅解析/保留/界面具备，未执行；OAuth2 令牌仅进程内缓存 | 🟡 |
| 插值 / 脚本 | 前置脚本看到未插值原始占位符、环境/全局/运行时优先级、后置脚本前先跑 `$res.*` 变量、断言先于 tests、`res` 可调用 + Buffer/Uint8Array 数据、JSON 模拟值转义、执行模式、runner 控制（含 `setNextRequest(null)`）、`bru.cookies`（官方 CookieList/jar 接口、host-only/Secure/expires 匹配、`{ name }` 别名、回调形式） | 上述已对齐；缺 `bru.sendRequest`、`bru.runRequest`、`getTestResults`/`getAssertionResults`、OAuth2 凭据变量、`req.onFail`、`Buffer`、`require`；`bru.cookies` 为同步实现（不排空 Promise/job） | 🟡 |
| WebSocket / SSE | 子协议合并、握手超时继承、保活 ping、官方认证菜单；SSE 支持 BOM/孤立 CR/跨块 CRLF | 已对齐；WebSocket OAuth2 不获取令牌（与官方界面提示一致）；非事件流响应正文在下载过程中增量派发到界面（每 8KB 或 100ms 一批，多字节安全），SSE 保持事件派发 | 🟡 |
| 代码生成 | 查询表为主、URL 查询回退，URL 查询替换而非追加 | 已对齐；按官方 httpsnippet 的 20 个目标/客户端渲染已解析请求（认证、查询、文本/表单/多文件/二进制正文与 multipart boundary） | ✅ |
| YAML 认证往返 | OAuth2 嵌套 credentials/resourceOwner/tokenConfig/settings/additionalParameters、OAuth1 privateKey 映射 | 双向已对齐并有测试 | ✅ |

### GraphQL Schema 内省（2026-12-09，0.1.31 已移除）

> GraphQL 支持已按需求在 0.1.31 移除；此表仅作历史存档。

对照官方源码：`bruno-electron/src/ipc/network/prepare-gql-introspection-request.js`、`RequestPane/GraphQLRequestPane`、`GraphQLSchemaActions`。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 内省请求 | POST + `Content-Type: application/json`，body 只有 `{ query }` | 同（曾多送 operationName/variables，已修正） | ✅ 已对齐 |
| Accept 头 | `Accept: application/json` | 同（已补） | ✅ 已对齐 |
| 认证头 | `setAuthHeaders` 重放认证 | 复用已发送请求的头（内含认证结果，Digest/NTLM 已协商完成） | ✅ 等价 |
| 端点 | 变量插值后的 endpoint | `run.url`（插值后） | ✅ 等价 |
| 内省查询 | `getIntrospectionQuery()`（graphql.js 完整版） | 标准精简版（不含废弃字段细节） | 🟡 功能等价 |
| UI | Docs 面板 + QueryBuilder（CodeMirror，可点击字段插入查询） | 响应区 **Schema** 标签页：Query/Mutation/Subscription 分节 + 类型列表 + 过滤搜索 | 🟡 功能对应（无编辑器增强） |
| Schema 加载时机 | 发送后自动 | 发送成功后自动 | ✅ 一致 |

### 全局搜索（2026-12-09）

对照官方源码：`GlobalSearchModal/index.js`、`searchUtils.js`、`constants.js`。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 多词查询 | 每个词都需命中同一字段（AND） | 同（逐字段 AND） | ✅ 一致 |
| 搜索字段 | 名称、URL、集合名、路径 | 名称、URL、查询参数、请求头、请求体、变量、文档 | 🟡 方向不同：我们字段更全，官方含集合名/路径匹配 |
| 大小写 | 不敏感 | 不敏感 | ✅ 一致 |
| UI | 弹窗：输入框 + 结果列表 + 点击打开请求 | 同（方法徽标 + 字段标签 + 匹配行片段） | ✅ 对应 |
| 入口 | 快捷键 + 图标 | `Ctrl+K`（可改键）+ 侧栏搜索按钮 | ✅ 对应 |

### 环境管理（2026-12-09）

对照官方源码：`WorkspaceHome` 的 Environments 标签、`Environments` 组件、`EnvironmentVariablesTable`。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 创建/重命名/删除 | 工作区 Environments 页 | 环境对话框：新建（名称输入）+ 重命名 + 删除 | ✅ 功能对齐（位置不同：官方在工作区页，我们在环境对话框） |
| 变量编辑 | EnvironmentVariablesTable | 对话框内 KV 编辑器（已有） | ✅ 功能对齐 |
| `.env` 文件区 | `.ENV FILES` 列表 | 环境编辑器底部列出集合根 `.env*` 文件并可新建 `.env`；文件内容自动读入 `{{process.env.NAME}}` 与脚本 `process.env` | ✅ 已实现（编辑文件内容使用外部编辑器） |

### 响应高亮与格式（2026-12-09）

对照官方：ResponsePane 的 CodeMirror 高亮与 Raw/Preview 切换。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 语法高亮 | CodeMirror 模式（JSON/XML/HTML 全量） | 自研轻量分词器（JSON、Markup、JavaScript），主题色适配 | 🟡 功能对应，规则较简 |
| 开关 | Raw/Preview 切换 | 格式选择器（JSON/XML/HTML/JavaScript/YAML/Raw/Hex/Base64） | ✅ 对应（仅源码视图） |
| 图片预览 | ResponsePane 支持 image | 按需求取消：image/audio/video/pdf/zip/octet-stream 默认以 Base64 源码显示 | ❌ 按需求不做 |
| HTML 渲染 | 预览用 iframe | 无 webview，不支持 | ❌ |
| 响应过滤 | `QueryResultFilter`：JSON 用 `jsonpath-plus` 执行 JSONPath（`Filter with JSONPath`、`$.store.books..author`），匹配值格式化为 JSON 数组；XML/XPath 文案存在（`Filter with XPath`、`/store/books//author`）但当前源码仅对 JSON 启用过滤 | JSON 用 `jsonpath_lib2` 执行 JSONPath（2 空格缩进 JSON 数组，非法路径回退完整正文）；XML 用 `xpath`/`roxmltree` 执行 XPath 1.0（格式化匹配节点、`name="value"` 属性、文本与标量值，非法文档/表达式回退）；文档中的命名空间声明绑定为 XPath 前缀，默认命名空间按文档顺序生成 `d0`、`d1`… 前缀用于 XPath 与生成的 `res.xpath(...)` 路径；右下角悬浮控件对 JSON 与 XML 均启用 | ✅ JSON 对齐；XML XPath 按官方文案启用（支持命名空间路径） |

### 可视化文档编辑器（2027-01-02）

对照官方 `components/Documentation/DocsEditor`（TipTap + `tiptap-markdown`）及其 `editorMarkdownParse`/`editorMarkdownSerialize`，实现位于 `crates/apicat-gui/src/{markdown,docs_editor}.rs`。

| 项 | 官方 | 我们 | 结果 |
|---|---|---|---|
| 存储格式 | Docs 字符串始终是 Markdown，富文本编辑后序列化写回 | 相同：从存储的 Markdown 解析可见模型，每次修改经 `MarkdownDoc::to_markdown` 序列化写回 | ✅ 格式对齐 |
| 块语法 | 标题、段落、无序/有序/任务列表、引用、围栏代码、带对齐的 GFM 表格、分隔线、原始 HTML 块 | 相同的常用块；原始 HTML 块原样保留且只读 | 🟡 原始 HTML 不可编辑 |
| 内联语法 | 粗体、斜体、删除线、行内代码、链接、图片、转义 | 相同标记；图片保留 `![alt](url)` 往返，但视觉上按链接样式显示 alt 文本 | 🟡 图片不显示为图片 |
| 规范化序列化 | 无序列表统一 `-`；任务统一 `[ ]`/`[x]`；表格竖线转义；代码含围栏时加长围栏；软换行保持空格（`breaks: false`） | 相同的规范化选择；有序编号保留；粗斜体写为 `**_text_**`；段首块标记转义；表格单元格外（代码 span 外）的 `|` 转义；支持反斜杠转义解析 | ✅ 往返测试覆盖 |
| 表格编辑 | TipTap 表格节点 + 工具栏表格菜单 | 可直接编辑单元格；工具栏表格菜单支持增删行列与删除表格；保留 Markdown 表格对齐列 | 🟡 无列宽拖拽/对齐 UI |
| 多行粘贴 | TipTap 将 Markdown 解析为块 | 富文本中多行粘贴按空格合并；代码块中保留换行 | 🟡 粘贴处理较简 |
