# 与官方 Bruno 的一致性核对（2.0.0）

[English](consistency.md) | **简体中文**

对照基准：`packages/bruno-lang` v2 语法测试样例（`fixtures/request.bru`、`settings-all-options.bru`、`custom-method.bru`、`fixtures/collection.bru`）。
核对方式：`crates/bruno-core/tests/consistency_official.rs` 直接解析官方样例文件并逐字段断言（路径可用环境变量 `OFFICIAL_BRUNO_HOME` 指向任意官方仓库检出）。

## 核对后已对齐

| 项 | 结果 |
|---|---|
| meta（name/type/seq/tags） | ✅ |
| 方法段选择器 + `auth:`/`body:` 子键 | ✅ |
| query/path/header 表（含 `~` 禁用、引号键、冒号键、`{braces}` 键） | ✅ |
| **多 auth 段共存**（basic/bearer/digest/wsse/awsv4/oauth2 + `auth { mode }` 选择器） | ✅ 已修复：未激活段保留在 `extra_auth`，写回不再丢失 |
| `body:file` 的 `@file(path) @contentType(...)` 注解 | ✅（value 内注解；multipart 行尾的 `@contentType(...)` 读成该行的 content-type，写回时补上；`@file(a\|b)` 多文件、多行值 `''' ... ''' @contentType(...)` 均支持；相对路径按集合根解析） |
| `vars:pre-request / post-response`（`~` 禁用、`@` 本地） | ✅ |
| `assert` 段 | ✅ |
| `script / tests / docs` 文本块与三引号多行 | ✅ |
| `settings` 段：`timeout`、`followRedirects`、`verifyTls`、`encodeUrl`、`maxRedirects` | ✅ 已补 `maxRedirects`（并应用于 reqwest 重定向策略）；`timeout: 0` 按官方语义保留为“不超时” |
| **`@description("...")` 行注解** | ✅ 已修复：不再被误解析为变量；query/headers/vars/assert 各行写回时都会带出 |
| 自定义方法（`http { method: FETCH }`） | ✅ |
| 集合级 `collection.bru`（headers/auth 选择器/vars/scripts） | ✅ |
| `example {}` 块（2.0 新增） | ✅ 请求/响应、状态、头、体均解析并写回 |
| 写回（round-trip）后再次解析字段一致 | ✅ |

## 已知的剩余差异

- **v1 旧格式**（`body(type=json)` 平铺语法）：不支持，官方 2.0 亦以 v2 为主。
- **多个 auth 段的激活规则**：无 `auth:` 选择器时我们激活第一个块（上游行为待进一步确认）。
- **`.bru` 文件的 `maxRedirects` 写回**：该字段可解析并生效，但 `.bru` 写回暂未输出（YAML 集合会写回）。

## 功能批次核对记录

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
| 行过滤 | 无此功能 | 保留（按行匹配计数） | ➕ 我们额外 |
