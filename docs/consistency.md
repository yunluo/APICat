# 与官方 Bruno 的一致性核对（2.0.0）

对照基准：`packages/bruno-lang` v2 语法测试样例（`fixtures/request.bru`、`settings-all-options.bru`、`custom-method.bru`、`fixtures/collection.bru`）。
核对方式：`crates/bruno-core/tests/consistency_official.rs` 直接解析官方样例文件并逐字段断言（路径可用环境变量 `OFFICIAL_BRUNO_HOME` 指向任意官方仓库检出）。

## 核对后已对齐

| 项 | 结果 |
|---|---|
| meta（name/type/seq/tags） | ✅ |
| 方法段选择器 + `auth:`/`body:` 子键 | ✅ |
| query/path/header 表（含 `~` 禁用、引号键、冒号键、`{braces}` 键） | ✅ |
| **多 auth 段共存**（basic/bearer/digest/wsse/awsv4/oauth2 + `auth { mode }` 选择器） | ✅ 已修复：未激活段保留在 `extra_auth`，写回不再丢失 |
| `body:file` 的 `@file(path) @contentType(...)` 注解 | ✅（原样保留在 value 中，运行器解析） |
| `vars:pre-request / post-response`（`~` 禁用、`@` 本地） | ✅ |
| `assert` 段 | ✅ |
| `script / tests / docs` 文本块与三引号多行 | ✅ |
| `settings` 段：`timeout`、`followRedirects`、`verifyTls`、`encodeUrl`、**`maxRedirects`** | ✅ 已补 `maxRedirects`（并应用于 reqwest 重定向策略） |
| **`@description("...")` 行注解** | ✅ 已修复：不再被误解析为变量 |
| 自定义方法（`http { method: FETCH }`） | ✅ |
| 集合级 `collection.bru`（headers/auth 选择器/vars/scripts） | ✅ |
| 写回（round-trip）后再次解析字段一致 | ✅ |

## 已知的剩余差异

- **响应示例（`examples` 段，2.0 新增）**：解析时忽略、写回时丢弃。需要在模型中保留原文才能零损耗。
- **v1 旧格式**（`body(type=json)` 平铺语法）：不支持，官方 2.0 亦以 v2 为主。
- **多个 auth 段的激活规则**：无 `auth:` 选择器时我们激活第一个块（上游行为待进一步确认）。
- 变量行的 `@description` 注解在写回时不保留（解析时丢弃）。
