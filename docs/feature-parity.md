# APICat feature parity checklist

**English** | [简体中文](feature-parity.zh-CN.md)

> Baseline: official Bruno 2.x (`D:\DOWNLOAD\Compressed\bruno-main`, snapshot 2026-12, `packages/bruno-app`)
> Current implementation: Rust workspace 0.1.75 (2026-12-29: proxy environment variables and the system proxy — `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY` (either case) plus the Windows system proxy now reach WebSocket connections too, through a CONNECT tunnel, matching what the HTTP client already picked up on its own; the HTTP client cache is keyed on that proxy environment, so toggling the system proxy works without a restart; optional TLS verification — a global "Verify TLS certificates" switch in Preferences, off by default so intranet self-signed certificates stay accepted, decides for requests without their own `verifyTls` and applies to HTTP and WebSocket alike; previously the build always skipped verification; earlier, 0.1.74, 2026-12-21: focus-driven keyboard — the code editor consumes keys only while it holds the keyboard focus, so editing the request name, the URL, a rename dialog or any other input no longer edits the request body in step (the editor read the raw global key state and applied the same presses to the code); closing the find bar hands the keyboard back to the editor; earlier, 0.1.73, 2026-12-20: UI fixes found in review — context menus (request tabs, sidebar rows, the + button, environment rows) are now declared every frame as cpui requires, so they open and stay open; the collection/folder settings dialog actually opens (the dialog key was never opened), and bare checkboxes no longer sit on the same line as their title or the previous inline widget; earlier, 0.1.72, 2026-12-20: the release pipeline zips the exe as `APICat-<tag>-windows-x64.zip` holding one top-level folder with the same name, so artifacts and release attachments carry the version and architecture; earlier, 0.1.71, 2026-12-20: internal naming renamed to APICat — the crates are now `apicat-core` / `apicat-gui` with the app struct, built-in theme ids (old `bruno-` ids still resolve through a legacy alias), OpenAPI export extension fields `x-apicat-*`, script-runtime internals and test fixtures all following, while official-format references keep their bruno names; the executable now embeds a VERSIONINFO resource generated from the workspace version, so file properties identify the build; earlier, 0.1.70, 2026-12-20: the HTTP/2 mode raises the receive windows to 4 MB per stream and 8 MB per connection, as the official Bruno did, so large downloads are no longer throttled by flow control; earlier, 0.1.69, 2026-12-20: layout-stability fixes — the status bar no longer shows a sending note, so nothing beside it shifts, and a send keeps the previous response and its tabs on screen with a "Sending..." note in the header instead of flashing the empty state, clearing the folds only when the new run lands; earlier, 0.1.68, 2026-12-19: full performance pass — the HTTP client, its TLS context and connection pool are cached per connection settings instead of rebuilt per send, with the timeline probe run once per send and the timeout applied per request; the sidebar renders the collection by reference and collects actions instead of deep-cloning the whole tree every frame; the code editor caches lines, highlight spans, wrapped layout and indentation per document and stores undo as byte-range diffs; the response body is formatted, highlighted, folded and line-filtered once per response into a shared cache and the finished run is shared through an Arc; the SSE parser scans incrementally instead of rescanning its buffer; cyclic variables no longer recurse to stack overflow and variable resolution touches only values that still hold a placeholder; assertion regexes compile once per pattern; the timeline probe no longer repeats per auth retry leg; `next_seq` reads the seq without a full parse, `.bru` files parse once instead of twice, and startup sorts lowercase each name once; global search, theme loading and the bulk editor run once per change instead of per frame; per-frame clones in the response and WebSocket panes removed; earlier: aligned API table headers with their inputs, prevented long method labels from wrapping in the sidebar, and supplied a square taskbar icon; earlier: widened the cat logo in the title bar and Windows icon; GitHub Actions builds and releases Windows x64 only; fixed the nested-repository Git test fixture; restored the original default light/dark palette, title-bar brand style and row `⋮` menu buttons after a visual review overturned the 0.1.59 WCAG palette tweak; fixed Git staging when the collection sits in a subfolder of a larger repository; made response-body fold markers clickable; the demo collection now covers the full httpbin endpoint suite; earlier: UI review P2 polish: editor current-line highlight, indent guides and hanging wrap indent, stable Send/Save labels, wider response filter, CPUI icons for check marks and log arrows, larger 32px status bar targets, `.bru` maxRedirects round-trip; earlier: UI review fixes: complete i18n coverage, occurrence-based find bar with Enter/Esc, cleaner status bar and placeholders, hidden `.bruno`, grouped menus, adaptive tabs; earlier: docs split into English default + Chinese copies, GitHub Actions tests/builds/publishes a release on `v*` tags, Git dialog list/jump fixes; earlier: title/status bar layout, interface zoom, code font, floating find bar, emoji cat logo; the day before: customizable shortcuts, auto save, body validation, self-drawn code editor, Git enhancements (changed files/diff/fetch, no branch management); product name APICat, `%APPDATA%` data-directory auto-migration; HTTPS usable but certificate and hostname checks ignored; size about 25 MB; settings and global environments are TOML files beside the executable)
> Legend: ✅ aligned　🟡 usable but behind official　❌ not implemented　⚪ commercial/out of scope
> Complexity: S ≈ within a day　M ≈ 1–3 days　L ≈ a week or more (single-developer estimate, incl. tests)

## 1. Desktop framework and UI

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Frameless window + custom title bar | ✅ | ✅ frameless custom title bar: left ☰ app menu + collection dropdown (open/create, recent collection switching and active collection actions), center 🐱 emoji and title (emoji font used as the logo, no image), right preferences / theme / history / window buttons; the old collection toolbar is folded into the title bar and status bar | ✅ | — |
| Multi-request tab bar | ✅ | ✅ multi-open, dirty-marker close confirmation, right-click Close/Close others/Close all, pin (closing a pinned tab is skipped), Ctrl+Shift+[ / Ctrl+Shift+] switching, ">>" overflow menu when the strip overflows | ✅ | S |
| Request/response layout (side-by-side/stacked, collapsible) | ✅ | ✅ switchable side-by-side or stacked (Preferences + status bar button), split ratio draggable | ✅ | S |
| Left collection sidebar (tree, search, collapse) | ✅ | ✅ | ✅ | — |
| Collection/request drag reorder and move | ✅ | ✅ drag into folder / back to root / reorder within a level / insert before or after a request | ✅ | — |
| Multi-select and batch operations | ✅ | none | ❌ | M |
| Context menus (collection/folder/request/tab) | ✅ | ✅ complete (open/run/clone/copy/paste/rename/copy URL/show in folder/settings/delete) + row `⋮` menu (stays open once opened, does not close when the pointer leaves) | ✅ | — |
| Status bar (environment, zoom, notifications) | ✅ | ✅ environment picker at left; right side: variables sidebar / runner / Git buttons, request count, layout toggle, interface zoom (− percentage +, clicking the percentage returns to 100%), version; notifications appear as status text + bottom-right toast | ✅ | — |
| Command palette (Ctrl+K) | ✅ | not implemented by request (Ctrl+K is bound to global search) | ❌ | — |
| Keyboard shortcut system | ✅ | ✅ 18 customizable actions (official sections: tabs / sidebar / requests / collections and environments / search / others), default keys follow official Windows; preferences page records new bindings, detects conflicts, per-row and reset-all; saved in settings.toml; Ctrl+F (editor find) and Ctrl+Tab± are fixed keys | ✅ | — |
| Themes (light/dark/system + accent) | ✅ | ✅ 22 built-in + custom theme files + VS Code theme import + fade on switch | ✅ | — |
| Font, font size, interface zoom | ✅ | 🟡 font size slider 12–16px; interface zoom 80%–150% (applies immediately, saved in settings.toml, status bar − percentage +); code font dropdown lists installed monospace fonts; CPUI loads fonts only at startup, so changes take effect after restart; no UI font family picker | 🟡 | S |
| Toast notifications | ✅ | ✅ bottom-right notifications (green success / red error, auto-dismiss), alongside the status bar | ✅ | — |
| Welcome page / recent collections | ✅ | ✅ | ✅ | — |
| Preferences page | ✅ | ✅ General (language / startup / clear history), Themes, Display, Key bindings, About (five tabs) | ✅ | — |
| Multi-language i18n | ✅ | ✅ English / Simplified Chinese / Traditional Chinese / follow system, switching applies immediately | ✅ | — |
| Auto update | ✅ | none | ❌ | L |
| Telemetry/privacy toggle | ✅ | no telemetry and no toggle UI | 🟡 | S |
| Developer tools (Console/Network/Terminal/Performance) | ✅ Devtools | none (script console logs show in the response Tests panel) | ❌ | M |

## 2. Protocols and request types

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| HTTP/1.1 | ✅ | ✅ reqwest | ✅ | — |
| HTTP/2 | ✅ | ✅ collection settings picker auto / HTTP/1.1 / HTTP/2, compatible with official `http.version`; supports h2c and TLS | ✅ | — |
| GraphQL (query + variables) | ✅ | ❌ removed by request; legacy `.bru` files are still read (body opens empty), YAML graphql items are skipped | ❌ | — |
| GraphQL schema introspection / docs browser | ✅ | ❌ removed together with GraphQL | ❌ | — |
| gRPC (unary + streaming + proto) | ✅ | none (explicitly out of scope by request) | ❌ | — |
| WebSocket | ✅ | ✅ `meta type: ws` / YAML `type: websocket`; connect/disconnect, main Send auto-connects and sends the selected message (`selected` persisted), variable interpolation, message log, saved messages & Prettify, Headers/Auth/Settings (handshake timeout 0 = no timeout, keep-alive), response Messages/Headers tabs (101 and handshake headers), close codes (1000 / peer code) and error-level events, multi-value subprotocol merging; skipped by batch Runner and Postman/OpenAPI export (as official) | 🟡 | M |
| SSE / EventSource | ✅ | ✅ auto-detects `text/event-stream`, Events tab live stream | ✅ | — |
| SOAP / WSDL | ✅ imports and sends | none | ❌ | L |

## 3. Request editor

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Method + URL + send | ✅ | ✅ | ✅ | — |
| Query params table | ✅ | ✅ | ✅ | — |
| Path params table | ✅ | ✅ (`:name` substitution) | ✅ | — |
| Headers table | ✅ | ✅ | ✅ | — |
| Body in 8 modes (official 9 minus GraphQL) | ✅ | ✅ all | ✅ | — |
| Table bulk editing (BulkEditor) | ✅ | ✅ Params/Headers plain-text bulk editing mode | ✅ | — |
| Form / multipart / file body | ✅ | 🟡 multipart table has Key / Value / Content-Type / Description columns: a file is written as `@file(path)` in the value (multiple with `|` separated), type goes in the Content-Type column; File / Binary tables take path and type directly. No file picker chips | 🟡 | M |
| Body formatting/validation | ✅ | ✅ JSON multi-line Prettify, XML formatting (same-name elements grouped on one line, the rest wrapped by indent) + live syntax validation (JSON reports line and column, XML reports tag-nesting errors), errors shown in red below the editor | ✅ | — |
| Auth tab | ✅ | ✅ 12 modes (including inherit) | ✅ | — |
| Vars separate tab | ✅ | ✅ separate Vars tab: Pre Request and Post Response tables | ✅ | — |
| Script tab (pre/post) | ✅ | ✅ Pre Request / Post Response sub-tabs in one Script tab | ✅ | — |
| Assert separate tab | ✅ | ✅ separate Assert tab | ✅ | — |
| Tests tab | ✅ | ✅ | ✅ | — |
| Docs tab | ✅ | ✅ Markdown render/edit toggle | ✅ | — |
| Response examples (ResponseExample) | ✅ 2.x | ✅ response bookmark saves the request/response pair as an example in the official format (`.bru` `example {}` block / YAML `examples:` array); Examples tab lists them, Try (sends as a transient request), delete. Official also has a standalone example editing tab and sidebar sub-row; ours is a list tab inside the request | 🟡 | — |
| Transient requests (unpersisted, send first then save) | ✅ 2.x Transient | ✅ tab bar `+` creates one (temp directory `Untitled N`), Ctrl+S picks a folder to persist it, closing deletes the temp file; an example's Try reuses this path | ✅ | — |
| App tab (2.0 app preview) | ✅ | none | ❌ | L |
| Settings tab | ✅ | ✅ timeout/redirect/TLS/URL encode + tags chips | ✅ | — |
| Request tags / tag filtering | ✅ | ✅ Settings chips (Enter adds / X removes / comma batch paste), collection & folder tags cascade (`.bru` `meta.tags` / YAML `info.tags`); Runner dialog Include/Exclude filters (official semantics); sidebar filtering by tags is not done by official either | ✅ | — |
| Request-level proxy / client certificate | ✅ | 🟡 collection-level ✅ (Network tab), no request-level fields | 🟡 | M |
| Code editor (completion/folding/find) | ✅ CodeMirror | 🟡 self-drawn editor (Winc-style wrap table): syntax highlighting, line numbers, soft wrap, caret/selection/click alignment, Ctrl+F floating find bar (top right, does not squeeze the code), Ctrl+Z/Y undo/redo, Ctrl+A/C/X/V, double-click word / triple-click line; no completion | 🟡 | S |
| Request clone/rename/delete | ✅ | ✅ both requests and folders | ✅ | — |
| Send / cancel / timeout | ✅ | 🟡 Runner can cancel; the single-request cancel button was removed by request; timeouts are supported | 🟡 | S |
| Cookie management | ✅ | 🟡 persisted per collection, collection settings Network tab view/clear | 🟡 | S |

## 4. Authentication

| Mode | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Inherit / None / Basic / Bearer / API Key | ✅ | ✅ | ✅ | — |
| Digest | ✅ | ✅ 401 challenge retry | ✅ | — |
| NTLM | ✅ | ✅ NTLMv2 three-way handshake | ✅ | — |
| OAuth 1.0 | ✅ | ✅ HMAC-SHA1/SHA-256/PLAINTEXT; field keys use the official `.bru` snake_case spelling, legacy camelCase normalizes on read | ✅ | — |
| OAuth 2.0 (authorization code / client credentials / implicit / password) | ✅ | 🟡 client credentials / password grants; token cache key includes client_secret, refetches when credentials change | 🟡 | L |
| AWS Signature v4 / WSSE / Akamai EdgeGrid | ✅ | ✅ | ✅ | — |
| Collection/folder-level auth + inheritance | ✅ | ✅ editable in the settings UI, core resolves inheritance | ✅ | — |
| OAuth2 token cache/refresh | ✅ | 🟡 in-process cache (`expires_in`), no refresh token | 🟡 | M |
| Client certificates | ✅ | ✅ collection-level PFX / PKCS#8 PEM selected by domain; server certificate and hostname verification always ignored (intranet self-signed works directly) | 🟡 | — |

## 5. Response viewing

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Status code / time / size | ✅ | ✅ | ✅ | — |
| Response body display (line numbers + highlight + format switch) | ✅ | ✅ JSON/HTML/XML/JavaScript/YAML/Raw/Hex/Base64, source view; YAML auto-detects `text/yaml` etc. Content-Types | ✅ | — |
| In-response search/filter | ✅ | ✅ line filter + match count | ✅ | — |
| Copy / download response | ✅ | ✅ copy + save-dialog download | ✅ | — |
| JSON/XML folding | ✅ | ✅ response folding in the official style: ▾/▸ marker right of the line number, folded line keeps the source with `↤N↦` (member count for JSON objects/arrays) or `↔` placeholder, clicking the marker or placeholder expands; JSON by brackets, XML/HTML by tags (skips comments/CDATA/attribute quotes, void elements), YAML by indentation; the editing area does not fold | ✅ | — |
| Preview formats (HTML/image/PDF rendering) | ✅ | cancelled by request, source view only | ❌ | — |
| Response Headers table | ✅ | ✅ | ✅ | — |
| Timeline (DNS/TCP/TLS/TTFB breakdown) | ✅ | ✅ Timeline tab: method/URL/status/total time/size + sent headers/body + phase timings (DNS resolution, TCP connect measured by a pre-send probe, waiting for response incl. TLS handshake and TTFB, content download as body-read time; each send opens a new connection, so the probe is the real connection cost) | ✅ | — |
| Tests / Assert results and logs | ✅ | ✅ | ✅ | — |
| Sent request preview | ✅ | ✅ | ✅ | — |
| Response Cookies view | ✅ | ✅ response Cookies tab: lists each set-cookie name, value and attributes (Path/Expires etc.); collection settings also has cookie-jar management | ✅ | S |
| Response tab structure | ✅ | ✅ Response/Headers/Cookies/Timeline/Tests, with Events added for streams — matches official; source-only view by request | ✅ | S |

## 6. Variables, scripts and tests

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Environment variables | ✅ | ✅ editor (Variables table) | ✅ | — |
| Secret variables | ✅ | ✅ Secrets page add/edit (values masked + eye toggle), core parses/writes `vars:secret` (`~` = disabled, compatible with official); global environments also support secrets | ✅ | S |
| Collection/folder variables | ✅ | ✅ settings dialog Vars page (pre/post); variables sidebar edits directly | ✅ | — |
| Variables sidebar (cross-scope view/edit) | ✅ 2.x VariablesSidebar | ✅ toolbar button docks a panel on the right: runtime/request/each folder/environment/collection/global/process env grouped by precedence, inline edits write back; "Used in request" view grouped by actual resolution + one-click define for undefined references (official allows resizing and jumping to the definition; here resizable, no jump) | 🟡 | — |
| Cell "Set as Variable" | ✅ 2.x | ✅ Params/Headers row `{{}}` button: target scope dropdown (request/folder/collection/environment/global), secret optional, auto-replaces with `{{name}}`; official supports editor selection right-click and script-API replacement, here it is the whole cell value | 🟡 | — |
| Runtime variables `bru.setVar/getVar` | ✅ | ✅ persist across requests in the session (sidebar can view/edit/delete) | ✅ | — |
| Pre/post scripts, Tests, assertions | ✅ | ✅ | ✅ | — |
| `expect` assertion API | ✅ Chai subset | 🟡 basic subset | 🟡 | S |
| `console` logging | ✅ | ✅ | ✅ | — |
| `require` local modules / npm packages | ✅ | ❌ explicitly throws unsupported | ❌ | L |
| Prompt variables `{{?name}}` | ✅ | ✅ dialog before send (cancel keeps request unsent, blank becomes empty, no persistence), highest precedence, scripts resolve via interpolation; collection runner skips with a note (as official). Official cancel rejects and CLI skips directly; semantics equivalent | ✅ | — |
| `.env` file loading | ✅ | ✅ collection-root `.env*` files load into `{{process.env.X}}` and scripts' `process.env` on open; environment editor lists/creates files; variables sidebar shows them read-only | ✅ | S |
| Global environments | ✅ | ✅ app-level named environments + active entry (`global-environments.toml` beside the exe), environment selector switch, manage dialog add/delete/rename and edit variables/secrets; interpolation has the lowest precedence (official order), applies to both runner and single sends; scripts `getGlobalEnvVar/setGlobalEnvVar/deleteGlobalEnvVar/getAllGlobalEnvVars/hasGlobalEnvVar/getGlobalEnvName` read/write and persist (official `extends` inheritance and colour marks not done) | 🟡 | — |
| Script sandbox/timeout/permissions | ✅ | 🟡 dedicated thread and stack limit, no timeout, no sandbox-mode option | 🟡 | M |
| JS sandbox mode setting (safe/standard/developer) | ✅ 2.x SecuritySettings | none | ❌ | S |
| Cookie jar | ✅ | ✅ per collection (`.bruno/cookies.json`) | ✅ | — |

## 7. Collections, folders and environment management

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Open/new collection | ✅ | ✅ `.bru` and OpenCollection YAML both, **new defaults to YAML** (uncheck to use `.bru`) | ✅ | — |
| Collection tree | ✅ | ✅ | ✅ | — |
| New folder/request | ✅ | ✅ | ✅ | — |
| Rename/delete/clone | ✅ | ✅ both requests and folders, delete has a confirmation dialog | ✅ | — |
| Drag reorder / cross-folder move | ✅ | ✅ | ✅ | — |
| Context menu | ✅ | ✅ | ✅ | — |
| Collection settings (Overview/Auth/Headers/Vars/Script/Tests/Proxy/Cert/Protobuf/Docs) | ✅ | 🟡 Overview/Headers/Auth/Vars/Script/Tests/Docs/Network (proxy/cert/cookie/HTTP version combined); no Protobuf section | 🟡 | S |
| Folder settings | ✅ | ✅ shared with collection (Overview/Headers/Auth/Vars/Script/Tests/Docs), Network is collection-only | ✅ | — |
| Collection search/filter | ✅ | ✅ sidebar instant filter + global search modal (searches name/URL/headers/body across requests, click opens) | ✅ | — |
| Environment select/edit | ✅ | ✅ | ✅ | — |
| Open in terminal | ✅ | none (built-in terminal removed by request) | ❌ | — |
| Global environments | ✅ | ✅ see the global environments row under Variables, scripts and tests (app-level multi-env, selector and manage dialog) | ✅ | — |
| Environment secrets/encrypted storage | ✅ | none | ❌ | M |
| Multi-collection/local workspace (ManageWorkspace rename/delete) | ✅ 2.x | 🟡 one active collection at a time; collection menu opens/creates and switches recent collections; unsaved requests can be saved, discarded or kept before switching; no workspace grouping | 🟡 | M |
| OpenCollection YAML format | ✅ | ✅ reads/writes, preserves unmodeled fields | ✅ | — |
| Collection format migration (.bru ↔ YAML) | ✅ | not done by request | ❌ | — |
| `bruno.json` metadata editing | ✅ | ✅ collection settings Overview: name editable; format (bruno.json / opencollection.yml), version, type shown in place | ✅ | S |
| Collection-level headers/auth/scripts | ✅ | ✅ editable in the settings UI | ✅ | — |
| Generate collection docs | ✅ | ✅ every entry (collection/folder/request) has both Markdown and HTML export: Markdown contains base URL, parameter table (Name/Type/Required/Example/Description), auth section (secrets masked), request body and JSON fields table, response examples summary and response body, cURL example; HTML is a single-file Swagger UI page with embedded swagger-ui-dist 5.36.0 and OpenAPI 3 spec (works offline, deepLinking, Try it out; base URL resolved from the active environment at export; multiple operations with the same path and method each get their own entry) | ✅ | — |

## 8. GUI runner

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Run collection/folder | ✅ | ✅ context menu runs directly, per-request status / failure count / duration summary | ✅ | — |
| Run configuration (environment/iterations/delay/data file) | ✅ | ✅ dialog before running: environment dropdown, iteration count, inter-request delay, CSV/JSON data file picker | ✅ | M |
| Result tree / filter / single-request rerun | ✅ | ✅ filter by name or passed / failed / skipped; each result can rerun alone (same environment, replaces that row and recalculates counts; requests with `{{?prompt}}` variables are directed to the request pane); data-driven runs stay flat by iteration, reruns do not carry a data row | 🟡 | M |
| Stop/cancel run | ✅ | ✅ Cancel button | ✅ | — |
| CSV/JSON data-driven iterations | ✅ | ✅ CSV (quotes/escapes/BOM) or JSON array, each row injects variables for one round; total rounds = iterations × data rows (official uses row count once a data file is picked; here the two are orthogonal) | ✅ | M |
| Sequential/parallel execution | ✅ | ✅ sequential | 🟡 | M |

## 9. CLI (`bru`)

Removed by request: no standalone CLI binary (the workspace has only `apicat-core` + `apicat-gui`). `apicat-core` keeps JSON/JUnit report generation and `RunOptions` (delay/bail/insecure/timeout) for the Runner and tests to reuse.

## 10. Import, export and sharing

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Import Postman collection | ✅ | ✅ file import as a YAML collection (scripts/pre-request flow not converted); request examples, API Key auth and disabled rows imported too (GraphQL bodies skipped) | 🟡 | S |
| Import Postman environment | ✅ | ✅ file imported into the current collection's `environments/`, `type: secret` becomes a secret variable | ✅ | S |
| Import OpenAPI / Swagger | ✅ | ✅ local file or HTTP/HTTPS URL (downloaded in background, HTTPS ignores certificate checks), OpenAPI 3 and Swagger 2 (`host`/`basePath`/`schemes`, `in: body`/`formData`); local `#/components` `$ref` resolved automatically; URL import creates a new collection beside the current one | ✅ | S |
| Import Insomnia | ✅ | ✅ v4 resource tree and v5 collection tree, folders/requests/query & path params/headers/bodies/Basic/Bearer auth; environment data flattened by dots and merged with sub-environments; `+json`/`+xml` and multipart file fields imported too (scripts not converted) | 🟡 | M |
| Import WSDL | ✅ | none | ❌ | L |
| Import Bruno collection ZIP / workspace | ✅ | none | ❌ | M |
| Export collection (Postman/OpenAPI) | ✅ | ✅ Postman v2.1 (requests/folders/vars/Basic, Bearer, API Key/bodies/multipart files/examples incl. example request bodies) and OpenAPI 3 YAML (servers, params, all body types, auth, example responses; disabled rows use `x-apicat-disabled`, multi-host uses operation `servers`, duplicate method/path uses `x-apicat-variants`) | 🟡 | M |
| Share collection (ShareCollection) | ✅ 2.x | none | ❌ | S |
| Generate HTML documentation site | ✅ | ✅ single-file Swagger UI: embedded swagger-ui-dist 5.36.0 JS/CSS and the whole OpenAPI 3 spec, no external resources, works offline; deepLinking anchors, Try it out (base URL from the current environment), parameter type column, request body field table, response examples dropdown grouped by status; operations sharing a path and method each stand alone | ✅ | — |

## 11. Git integration

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Init/status/stage/commit | ✅ | ✅ system git, runs on a background thread | ✅ | — |
| Pull / push | ✅ | ✅ background execution, ahead/behind display; plus Fetch (fetches remote state without touching the worktree, refreshes ahead/behind when done) | ✅ | — |
| Branch switching | ✅ | not done by request (panel only shows the current branch and ↑↓ counts) | ❌ | — |
| Visual diff | ✅ | ✅ clicking a changed file expands its diff (added/removed lines coloured) | ✅ | S |
| Per-file stage/unstage/discard | ✅ | ✅ independent Stage / Unstage / Discard per row (discard asks confirmation; untracked files do not offer Discard) | ✅ | S |
| Conflict resolution | ✅ | 🟡 detects unresolved conflicts and lists conflict files, does not auto-resolve | 🟡 | L |
| Git credential management | ✅ | none (relies on system git credentials) | ❌ | M |
| .gitignore handling | ✅ | ✅ new collections (including import-created ones) get the official default `.gitignore` (`# Secrets` / `.env*` / `node_modules` / `.DS_Store` / `Thumbs.db`), existing files are left untouched | ✅ | S |

## 12. Mock, AI and commercial features

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Local Mock Server (routes/CRUD/delay) | ✅ | none | ❌ | L |
| AI assistant (chat sidebar) / AI test and doc generation | ✅ 2.x | none | ❌ | L |
| OpenAPI spec sync (ApiSpec panel) | ✅ 2.x | none | ❌ | L |
| App preview (turn a request into an app UI) | ✅ 2.x | none | ❌ | L |
| Workspace/team/SSO/key management/audit | ⚪ commercial | — | ⚪ | — |

## Suggested delivery batches

Delivered: UI skeleton (layout/multi-tab/themes/status bar/context menus/preferences/i18n), collection management (drag/clone/rename/settings/global search), the authentication family, basic Runner, Postman and OpenAPI import, Markdown export, Git basics (status/commit/pull/push), SSE. GraphQL was removed by request (0.1.31).

| Batch | Content | Value | Estimate |
|---|---|---|---|
| ~~R1~~ | ✅ all delivered: secret variable editing, `.env` loading, in-editor find, Toast (0.1.22); JSON folding (0.1.33); Timeline breakdown | daily feel | — |
| ~~R2~~ | ✅ mostly delivered (0.1.23): global environments (with script API and official precedence), variables sidebar, Set as Variable, prompt variables; remaining: JS sandbox setting (safe mode option) | align variable experience with official 2.x | — |
| ~~R3~~ | ✅ all delivered (since 0.1.22): run configuration dialog, CSV/JSON data-driven runs; result filtering and single-request rerun | test workflow loop | — |
| ~~R4~~ | ✅ delivered (0.1.24): response examples (`.bru` example blocks + browse/Try/delete), transient requests, tags chips, Runner tag filter; remaining: official example editing tab and sidebar sub-row | align with official 2.x interactions | — |
| ~~R5~~ | ✅ mostly delivered (0.1.26): Postman environments, OpenAPI URL, Insomnia v4/v5, Postman/OpenAPI export, single-file Swagger UI docs (since 0.1.45); remaining: share collection, Bruno ZIP/workspace import | ecosystem and migration | — |
| ~~R6~~ | 🟡 mostly delivered (0.1.33–0.1.34): per-file diff, per-file stage/unstage/discard, conflict detection warning, Fetch; branch management not done by request; remaining: conflict auto-resolution and credential management | version-control workflow | — |
| R7 | 🟡 collection switcher delivered: recent collections, open/create actions and unsaved-change protection; workspace grouping/management remains | multi-collection workflow | — |
| ~~R8~~ | ✅ delivered: WebSocket requests (connect/disconnect, message log, saved messages, doc export; Runner skips per official behaviour) | protocol coverage | — |
| Long term | Mock Server, AI, OpenAPI sync, App preview, Devtools | advanced capabilities | long term |
