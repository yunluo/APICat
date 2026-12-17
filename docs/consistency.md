# Consistency check against official Bruno (2.0.0)

**English** | [简体中文](consistency.zh-CN.md)

Baseline: `packages/bruno-lang` v2 syntax fixtures (`fixtures/request.bru`, `settings-all-options.bru`, `custom-method.bru`, `fixtures/collection.bru`).
Method: `crates/bruno-core/tests/consistency_official.rs` parses the official fixture files directly and asserts field by field (`OFFICIAL_BRUNO_HOME` can point at any official checkout).

## Aligned after checking

| Item | Result |
|---|---|
| meta (name/type/seq/tags) | ✅ |
| method section selectors + `auth:` / `body:` sub-keys | ✅ |
| query/path/header tables (`~` disabled, quoted keys, colon keys, `{braces}` keys) | ✅ |
| **multiple auth sections** (basic/bearer/digest/wsse/awsv4/oauth2 + `auth { mode }` selector) | ✅ fixed: inactive sections stay in `extra_auth` and survive writing |
| `body:file` `@file(path) @contentType(...)` annotations | ✅ (annotations in the value; a trailing `@contentType(...)` on a multipart row is read as that row's content type and written back; multi-file `@file(a\|b)` and multiline `''' ... ''' @contentType(...)` values work; relative paths resolve against the collection root) |
| `vars:pre-request / post-response` (`~` disabled, `@` local) | ✅ |
| `assert` section | ✅ |
| `script / tests / docs` text blocks and triple-quote multiline | ✅ |
| `settings`: `timeout`, `followRedirects`, `verifyTls`, `encodeUrl`, `maxRedirects` | ✅ `maxRedirects` is parsed and applied to the reqwest redirect policy; `timeout: 0` keeps "no timeout" as in the official semantics |
| `@description("...")` row annotation | ✅ fixed: no longer parsed as a variable; written back on query/header/var/assert rows |
| custom methods (`http { method: FETCH }`) | ✅ |
| collection-level `collection.bru` (headers / auth selector / vars / scripts) | ✅ |
| `example {}` blocks (new in 2.0) | ✅ request/response, status, headers and body parsed and written back |
| round-trip (write then parse again) | ✅ |

## Known remaining differences

- **v1 old format** (`body(type=json)` flat syntax): not supported; official 2.0 also treats v2 as primary.
- **Activation rule for multiple auth sections**: without an `auth:` selector we activate the first block (upstream behaviour still to be confirmed).
- **`maxRedirects` round-trip in `.bru` files**: the setting is parsed and applied, but the `.bru` writer does not emit it yet (YAML collections do write it back).

## Feature batch records

### GraphQL schema introspection (2026-12-09, removed in 0.1.31)

> GraphQL support was removed by request in 0.1.31; this table is kept as history only.

Reference: official `bruno-electron/src/ipc/network/prepare-gql-introspection-request.js`, `RequestPane/GraphQLRequestPane`, `GraphQLSchemaActions`.

| Item | Official | Ours | Result |
|---|---|---|---|
| introspection request | POST + `Content-Type: application/json`, body only `{ query }` | same (previously also sent operationName/variables, fixed) | ✅ aligned |
| Accept header | `Accept: application/json` | same | ✅ aligned |
| auth headers | `setAuthHeaders` replays auth | reuses the sent request's headers (already contains auth; Digest/NTLM negotiated) | ✅ equivalent |
| endpoint | interpolated endpoint | `run.url` (interpolated) | ✅ equivalent |
| introspection query | `getIntrospectionQuery()` (full graphql.js) | trimmed standard version (no deprecated detail fields) | 🟡 functionally equivalent |
| UI | Docs pane + QueryBuilder (CodeMirror, clickable fields insert queries) | Response **Schema** tab: Query/Mutation/Subscription sections + type list + filter | 🟡 functionally corresponding (no editor enhancements) |
| schema load timing | automatic after send | automatic after a successful send | ✅ same |

### Global search (2026-12-09)

Reference: official `GlobalSearchModal/index.js`, `searchUtils.js`, `constants.js`.

| Item | Official | Ours | Result |
|---|---|---|---|
| multi-term query | every term must hit the same request (AND) | same (per-field AND) | ✅ aligned |
| searched fields | name, URL, collection name, path | name, URL, query params, headers, body, vars, docs | 🟡 different emphasis: ours covers more fields; official also matches collection name/path |
| case sensitivity | insensitive | insensitive | ✅ aligned |
| UI | modal: input + result list + click to open | same (method badge + field label + matching line snippet) | ✅ corresponding |
| entry point | shortcut + icon | `Ctrl+K` (rebindable) + sidebar search button | ✅ corresponding |

### Environment management (2026-12-09)

Reference: official `WorkspaceHome` Environments tab, `Environments` component, `EnvironmentVariablesTable`.

| Item | Official | Ours | Result |
|---|---|---|---|
| create/rename/delete | workspace Environments page | environments dialog: new (name input) + rename + delete | ✅ aligned in function (different location) |
| variable editing | EnvironmentVariablesTable | KV editor in the dialog (existing) | ✅ aligned in function |
| `.env` files block | `.ENV FILES` list | environment editor footer lists `.env*` files in the collection root and can create `.env`; files load into `{{process.env.NAME}}` and scripts' `process.env` | ✅ implemented (editing the file content is done in an external editor) |

### Response highlighting and formats (2026-12-09)

Reference: official ResponsePane's CodeMirror highlighting and Raw/Preview switch.

| Item | Official | Ours | Result |
|---|---|---|---|
| syntax highlighting | CodeMirror modes (full JSON/XML/HTML) | self-written lightweight tokenizer (JSON, markup, JavaScript) with theme colours | 🟡 functionally corresponding, simpler rules |
| switch | Raw/Preview toggle | format picker (JSON/XML/HTML/JavaScript/YAML/Raw/Hex/Base64) | ✅ corresponding (source view only) |
| image preview | ResponsePane renders images | removed by request: image/audio/video/pdf/zip/octet-stream default to the Base64 source view | ❌ by request |
| HTML rendering | iframe preview | no webview, unsupported | ❌ |
| line filter | not in official | kept (matches per line) | ➕ our extra |
