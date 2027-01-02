# Consistency check against official Bruno (2.0.0)

**English** | [简体中文](consistency.zh-CN.md)

Baseline: `packages/bruno-lang` v2 syntax fixtures (`fixtures/request.bru`, `settings-all-options.bru`, `custom-method.bru`, `fixtures/collection.bru`).
Method: `crates/apicat-core/tests/consistency_official.rs` parses the official fixture files directly and asserts field by field (`OFFICIAL_BRUNO_HOME` can point at any official checkout).

## Aligned after checking

| Item | Result |
|---|---|
| meta (name/type/seq/tags) | ✅ |
| method section selectors + `auth:` / `body:` sub-keys | ✅ |
| query/path/header tables (`~` disabled, quoted keys, colon keys, `{braces}` keys) | ✅ |
| **multiple auth sections** (basic/bearer/digest/wsse/awsv4/oauth2 + `auth { mode }` selector) | ✅ fixed: inactive sections stay in `extra_auth` and survive writing |
| `auth:oauth2:additional_params:*` sections (headers/queryparams/body for auth/access_token/refresh requests) | ✅ parsed as extra auth sections (`enabled` rows, `~` preserved), interpolated and sent on OAuth2 token/refresh requests; OpenCollection YAML `auth.additionalParameters.{authorizationRequest,accessTokenRequest,refreshTokenRequest}` round-trips to/from the same sections |
| OAuth1 `private_key` `@file(path)` / inline PEM | ✅ `.bru` `@file(...)` kept as wire text and resolved relative to the collection root at send time; the editor's Upload File stores a collection-relative `@file(path)` (no extra `privateKeyType` wire key); YAML `privateKey: { type, value }` normalizes to `.bru` `private_key` / `privateKeyType` and back; RSA-SHA1/256/512 use PKCS#8 or PKCS#1 PEM |
| OAuth1 auth keys (`placement`, `callback_url`, `include_body_hash`) | ✅ fixed: canonical official keys (`placement`, `callback_url`, `include_body_hash`); legacy camelCase, `add_params_to` and `queryparams` values normalize on read and write back as official; YAML `callbackUrl` / `includeBodyHash` / `placement` round-trip to the same keys |
| `body:file` `@file(path) @contentType(...)` annotations | ✅ (annotations in the value; a trailing `@contentType(...)` on a multipart row is read as that row's content type and written back; multi-file `@file(a\|b)` and multiline `''' ... ''' @contentType(...)` values work; relative paths resolve against the collection root) |
| `vars:pre-request / post-response` (`~` disabled, `@` local) | ✅ |
| `assert` section | ✅ |
| `script / tests / docs` text blocks and triple-quote multiline | ✅ |
| `settings`: `timeout` (`inherit` / 0 / ms), `followRedirects`, `forwardAuthorizationHeader`, `maxRedirects`, `encodeUrl`, `omitHeaders`, `keepAliveInterval`, `verifyTls` (extension) | ✅ official defaults: a settings block always yields explicit `timeout` (default 0) and `encodeUrl` (default false); boolean fields read strict `"true"`; `maxRedirects` is numeric-truncated without the old 50 cap and applied; `omitHeaders` list parses/writes; OpenCollection YAML settings (`encodeUrl`, `followRedirects`, `maxRedirects`, `forwardAuthorizationHeader`, `omitHeaders`, `timeout` number/inherit) follow official defaults (encodeUrl/follow/forward true, maxRedirects 5) |
| `@description("...")` row annotation | ✅ fixed: no longer parsed as a variable; written back on query/header/var/assert rows |
| custom methods (`http { method: FETCH }`) | ✅ |
| collection-level `collection.bru` (headers / auth selector / vars / scripts) | ✅ |
| `example {}` blocks (new in 2.0) | ✅ request/response, status, headers and body parsed and written back |
| round-trip (write then parse again) | ✅ |

### Cross-platform compatibility pass (2027-01-01)

Reference: official `bruno-app/src/utils/common/path.js` (`path.win32` / `path.posix` selection and the cross-platform `posixify` notes).

| Item | Official | Ours | Result |
|---|---|---|---|
| Relative path comparison | Windows paths compare case-insensitively, POSIX paths case-sensitively | `fsutil::relative_path` folds case only on Windows and returns the original target when roots differ (no `\\?\` verbatim prefix); existing paths are canonicalized first, and the regression test compares missing paths so it runs on the default case-insensitive macOS volume too | ✅ |
| Stored request file paths | Some fields (OAuth1 key, multipart file, client certificates) keep native separators; Bruno's path utility notes POSIX `/` for cross-platform config files | `fsutil::resolve_relative_path` resolves `@file(...)`, OAuth1 keys and client certificates against the collection root; on macOS/Linux a missing literal path with `\` retries with `/` separators; OAuth1 key chips show the last segment for either separator | ✅ |
| 32-bit arithmetic | — | NTLM target-info offset uses `checked_add`; VS Code theme size is compared as `u64` before narrowing to `usize`; folder `seq` conversion saturates instead of truncating | ✅ |
| Non-Windows build hygiene | — | Windows-only imports/branches are cfg-gated; the WebSocket proxy mutability warnings and build-script `PathBuf` import no longer fire off Windows | ✅ |

## Known remaining differences

- **v1 old format** (`body(type=json)` flat syntax): not supported; official 2.0 also treats v2 as primary.
- **Activation rule for multiple auth sections**: without an `auth:` selector we activate the first block (upstream behaviour still to be confirmed).

## Feature batch records

### Request/auth/script/format parity pass (2027-01-01)

Reference: official 2.0.0 request runtime (`bruno-electron/src/ipc/network/{prepare-request,interpolate-vars,index,ws-event-handlers}.js`), auth helpers (`bruno-requests/src/auth`, `bruno-electron/src/utils/{oauth2,collection}.js`), YAML converters (`bruno-filestore/src/formats/yml/common/auth-oauth2.ts`, `bruno-lang/v2/src/{bruToJson,jsonToBru}.js`), script runtime (`bruno-js/src/{bru,bruno-request,bruno-response,cookie-list}.js`), codegen (`bruno-common/src/generate-code/har/index.ts`, `snippet-generator.js`).

| Item | Official | Ours | Result |
|---|---|---|---|
| request settings / redirects / default headers | maxRedirects default 5, followRedirects=false → 0, over-limit returns last 3xx, 301/302/303→GET keeping HEAD/307/308, cross-origin strips `x-amz-*` and Authorization unless forwardAuthorizationHeader, default UA/Accept/Accept-Encoding/Connection, omitHeaders | same, manual redirect loop, defaults added before auth signing and suppressed by omitHeaders / script deleteHeader; brotli decoding added for the official `br` encoding | ✅ |
| URL building | explicit-scheme WHATWG check, schemeless over http, encodeUrl path decode+encode / content-blind query, full-segment + OData path params with raw substitution, API key query `URLSearchParams.set` | same; query table no longer appended twice and only used as fallback when the URL has no query | ✅ |
| auth | Digest MD5 field order, WSSE hex nonce + base64(hex SHA1), EdgeGrid EG1 canonical signing, AWS V4 profile ini fallback, OAuth1 HMAC/PLAINTEXT/RSA + `@file` keys + body hash, OAuth2 client/password tokens, additional params, refresh, credentialsId cache, token source id_token, autoFetch/autoRefresh fallback | aligned; OAuth2 authorization_code/implicit interactive grants and PKCE are parsed/preserved/UI-present but not executed; OAuth2 tokens stay in process memory | 🟡 |
| interpolation / scripts | pre-request scripts run on raw placeholders, env/global/runtime ordering, post-response `$res.*` vars before script, assertions before tests, `res` callable + Buffer/Uint8Array data, JSON mock escaping, execution mode, runner controls incl. `setNextRequest(null)`, `bru.cookies` (official CookieList/jar surface, host-only/Secure/expires matching, `{ name }` alias, callbacks) | aligned for those; missing `bru.sendRequest`, `bru.runRequest`, `getTestResults`/`getAssertionResults`, OAuth2 credential vars, `req.onFail`, `Buffer`, `require`; `bru.cookies` is synchronous (no Promise/job draining) | 🟡 |
| WebSocket / SSE | subprotocol join, handshake timeout inheritance, keep-alive ping, official auth menu; SSE BOM/lone CR/split CRLF parser | aligned; WebSocket OAuth2 token fetch is not run (matching the official UI notice); non-SSE response bodies are dispatched to the UI while downloading (8 KB or 100 ms batches, multibyte-safe), SSE keeps its event dispatch | 🟡 |
| codegen | query table primary with URL query fallback, URL query replaced not appended | aligned; 20 httpsnippet targets/clients rendered from the resolved request (auth, query, text/form/multipart/binary bodies, multipart boundary) | ✅ |
| YAML auth round-trip | OAuth2 nested credentials/resourceOwner/tokenConfig/settings/additionalParameters, OAuth1 privateKey mapping | aligned and tested for both directions | ✅ |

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
| response filter | `QueryResultFilter`: JSONPath over JSON via `jsonpath-plus` (`Filter with JSONPath`, `$.store.books..author`), matched values pretty-printed as a JSON array; XML/XPath copy exists (`Filter with XPath`, `/store/books//author`) but the current source gates the filter to JSON only | JSONPath over JSON via `jsonpath_lib2` (pretty-printed JSON array, fallback to the full body on invalid paths); XPath 1.0 over XML via `xpath`/`roxmltree` (formatted matched nodes, `name="value"` attributes, text and scalar values, fallback on invalid document/expression); document namespace declarations are bound to prefixes, default namespaces get synthetic `d0`, `d1`, ... prefixes for XPath and generated `res.xpath(...)` paths; floating bottom-right control enabled for JSON and XML | ✅ aligned for JSON; XML XPath enabled using the official copy (with namespace-aware paths) |

### Visual Docs editor (2027-01-02)

Compared with official `components/Documentation/DocsEditor` (TipTap + `tiptap-markdown`) and its `editorMarkdownParse`/`editorMarkdownSerialize` helpers; implementation in `crates/apicat-gui/src/{markdown,docs_editor}.rs`.

| Item | Official | Ours | Result |
|---|---|---|---|
| storage format | Docs string stays Markdown; rich text edits are serialized back | same: the visible model is parsed from the stored Markdown and every edit serializes back through `MarkdownDoc::to_markdown` | ✅ aligned in format |
| block syntax | headings, paragraphs, bullet/ordered/task lists, blockquotes, fenced code, GFM tables with alignment, horizontal rules, raw HTML blocks | same common blocks; raw HTML blocks are kept verbatim and read-only | 🟡 raw HTML not editable |
| inline syntax | bold, italic, strikethrough, inline code, links, images, escapes | same marks; images keep `![alt](url)` round-trip but render as link-styled alt text | 🟡 images not shown as pictures |
| canonical serialization | bullet marker normalized to `-`; tasks normalized to `[ ]`/`[x]`; table pipes escaped; code fence lengthened when content contains fences; soft breaks stay spaces (`breaks: false`) | same canonical choices; ordered list numbers preserved; bold+italic written `**_text_**`; paragraph-leading block markers escaped; table cells escape `|` outside code spans; backslash escapes parsed | ✅ round-trip tested |
| table edits | TipTap table node + toolbar table menu | editable cells; toolbar table menu adds/deletes rows and columns and deletes the table; markdown table alignment columns preserved | 🟡 no column resize/alignment UI |
| multiline paste | Markdown parsed into blocks by TipTap | multiline paste into rich text joins lines with spaces; multiline paste into a code block keeps newlines | 🟡 simpler paste handling |
