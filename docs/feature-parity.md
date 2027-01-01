# APICat feature parity checklist

**English** | [简体中文](feature-parity.zh-CN.md)

> Baseline: official Bruno 2.x (`D:\Python_Work\ref\bruno`, snapshot 2026-12, `packages/bruno-app`)
> Current implementation: Rust workspace 0.1.79 (2027-01-01: status bar rebalance — environment picker, variables sidebar / runner / Git buttons and the transient status text on the left; request count, divider and version on the right; earlier, 0.1.78, 2027-01-01: status bar and secondary dialogs — removed the status-bar zoom controls (zoom stays in Preferences → Display) and moved the request/response layout toggle to the title bar like official AppTitleBar; the status bar uses the official sidebar background, top hairline, 16px padding and version divider; the Send button matches the 32px URL bar group height (66px minimum width); the New Request dialog drops its fixed 240px minimum height gap, joins method and URL into one 32px bordered control and uses a text-link Options action; modal footers get the official 32px content-to-footer gap and ghost Cancel/Close buttons; Preferences General/Display follow the official SettingsGroup/SettingsField rhythm with bounded scrolling for General and Keybindings; the Collection Settings docs preview is sized to keep the dialog in the window; earlier, 0.1.77, 2027-01-01: left sidebar tree alignment — folders sort by name then sequence slot and requests by sequence like the official tree builder, search sits below the header with autofocus, live request match count, request name/URL matching with highlighted name matches and search-only collapse state reset when the query changes, clicking collection/folder rows expands and opens settings, opening or activating a tab reveals ancestor folders, the "+ Add request" empty-state menu (HTTP/WebSocket) creates and opens Untitled requests, request example sub-rows open the Examples pane, and sidebar/row colours, request method column width, item indent offset and 220–600px resize bounds follow the official values; URL bar and request/response panes — official QueryUrl/WsQueryUrl frame with a bordered 32px URL group, caret-less method selector in the official light/dark method palette, "+ Add Custom" inline method editor (Enter/blur commits, Esc cancels), cURL paste import in place, URL trimming, text-only small Send button, WebSocket connected strip, a response pane width fix so the Send button, response placeholder and right-side controls stay on screen, official pane padding and base background, EditableTable grid styling for Params/Headers/Vars/Path/Assert/form tables with text-link Bulk Edit, response body without a bordered card, response headers grid table with striped odd rows, official 12px status/time/size styling, 150px placeholder and the same frame for the WebSocket response pane; earlier, 0.1.76, 2027-01-01: official request settings (redirect limit / forward Authorization on redirect / omit headers / URL encoding), manual HTTP redirects, schemeless URLs and encodeUrl, OAuth 1.0 RSA signatures and private-key files, OAuth2 additional token/refresh parameters, refresh tokens and id_token source, WebSocket subprotocol merging / timeout inheritance / official auth menu, cookie store/send preferences, Show Additional Headers and omitHeaders UI, OAuth2 grant/additional-parameter UI, JSON body and WebSocket dynamic-value escaping, script req/res/execution-mode/setNextRequest fixes, codegen query sync, OpenCollection YAML OAuth2 additional parameters and OAuth1 private-key round-trip; UI walkthrough fixes: assertion operands written as quoted strings match the official evaluator, script `req.setHeader` ignores undefined/null values, global search refreshes while typing, saving an environment drops the blank placeholder row and deleting asks for confirmation, renaming a request updates its open tab, the tab menu's Close saves unsaved changes silently while ×/Ctrl+W still ask, Close Others/Left/Right/All ask about every unsaved tab one by one, clicking the last active request tab returns from Environments/Runner, a blank query row no longer dirties GET requests or drops the URL query, the variables sidebar uses the right sidebar width, and the demo collection scripts use `bru.getEnvVar` and quoted string assertions; earlier, 0.1.75, 2026-12-29: proxy environment variables and the system proxy — `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY` (either case) plus the Windows system proxy now reach WebSocket connections too, through a CONNECT tunnel, matching what the HTTP client already picked up on its own; the HTTP client cache is keyed on that proxy environment, so toggling the system proxy works without a restart; optional TLS verification — a global "Verify TLS certificates" switch in Preferences, off by default so intranet self-signed certificates stay accepted, decides for requests without their own `verifyTls` and applies to HTTP and WebSocket alike; previously the build always skipped verification; earlier, 0.1.74, 2026-12-21: focus-driven keyboard — the code editor consumes keys only while it holds the keyboard focus, so editing the request name, the URL, a rename dialog or any other input no longer edits the request body in step (the editor read the raw global key state and applied the same presses to the code); closing the find bar hands the keyboard back to the editor; earlier, 0.1.73, 2026-12-20: UI fixes found in review — context menus (request tabs, sidebar rows, the + button, environment rows) are now declared every frame as cpui requires, so they open and stay open; the collection/folder settings dialog actually opens (the dialog key was never opened), and bare checkboxes no longer sit on the same line as their title or the previous inline widget; earlier, 0.1.72, 2026-12-20: the release pipeline zips the exe as `APICat-<tag>-windows-x64.zip` holding one top-level folder with the same name, so artifacts and release attachments carry the version and architecture; earlier, 0.1.71, 2026-12-20: internal naming renamed to APICat — the crates are now `apicat-core` / `apicat-gui` with the app struct, built-in theme ids (old `bruno-` ids still resolve through a legacy alias), OpenAPI export extension fields `x-apicat-*`, script-runtime internals and test fixtures all following, while official-format references keep their bruno names; the executable now embeds a VERSIONINFO resource generated from the workspace version, so file properties identify the build; earlier, 0.1.70, 2026-12-20: the HTTP/2 mode raises the receive windows to 4 MB per stream and 8 MB per connection, as the official Bruno did, so large downloads are no longer throttled by flow control; earlier, 0.1.69, 2026-12-20: layout-stability fixes — the status bar no longer shows a sending note, so nothing beside it shifts, and a send keeps the previous response and its tabs on screen with a "Sending..." note in the header instead of flashing the empty state, clearing the folds only when the new run lands; earlier, 0.1.68, 2026-12-19: full performance pass — the HTTP client, its TLS context and connection pool are cached per connection settings instead of rebuilt per send, with the timeline probe run once per send and the timeout applied per request; the sidebar renders the collection by reference and collects actions instead of deep-cloning the whole tree every frame; the code editor caches lines, highlight spans, wrapped layout and indentation per document and stores undo as byte-range diffs; the response body is formatted, highlighted, folded and line-filtered once per response into a shared cache and the finished run is shared through an Arc; the SSE parser scans incrementally instead of rescanning its buffer; cyclic variables no longer recurse to stack overflow and variable resolution touches only values that still hold a placeholder; assertion regexes compile once per pattern; the timeline probe no longer repeats per auth retry leg; `next_seq` reads the seq without a full parse, `.bru` files parse once instead of twice, and startup sorts lowercase each name once; global search, theme loading and the bulk editor run once per change instead of per frame; per-frame clones in the response and WebSocket panes removed; earlier: aligned API table headers with their inputs, prevented long method labels from wrapping in the sidebar, and supplied a square taskbar icon; earlier: widened the cat logo in the title bar and Windows icon; GitHub Actions builds and releases Windows x64 only; fixed the nested-repository Git test fixture; restored the original default light/dark palette, title-bar brand style and row `⋮` menu buttons after a visual review overturned the 0.1.59 WCAG palette tweak; fixed Git staging when the collection sits in a subfolder of a larger repository; made response-body fold markers clickable; the demo collection now covers the full httpbin endpoint suite; earlier: UI review P2 polish: editor current-line highlight, indent guides and hanging wrap indent, stable Send/Save labels, wider response filter, CPUI icons for check marks and log arrows, larger 32px status bar targets, `.bru` maxRedirects round-trip; earlier: UI review fixes: complete i18n coverage, occurrence-based find bar with Enter/Esc, cleaner status bar and placeholders, hidden `.bruno`, grouped menus, adaptive tabs; earlier: docs split into English default + Chinese copies, GitHub Actions tests/builds/publishes a release on `v*` tags, Git dialog list/jump fixes; earlier: title/status bar layout, interface zoom, code font, floating find bar, emoji cat logo; the day before: customizable shortcuts, auto save, body validation, self-drawn code editor, Git enhancements (changed files/diff/fetch, no branch management); product name APICat, `%APPDATA%` data-directory auto-migration; HTTPS usable but certificate and hostname checks ignored; size about 25 MB; settings and global environments are TOML files beside the executable)
> Legend: ✅ aligned　🟡 usable but behind official　❌ not implemented　⚪ commercial/out of scope
> Complexity: S ≈ within a day　M ≈ 1–3 days　L ≈ a week or more (single-developer estimate, incl. tests)

## 1. Desktop framework and UI

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Frameless window + custom title bar | ✅ | ✅ frameless custom title bar: left ☰ app menu + collection dropdown (open/create, recent collection switching and active collection actions), center 🐱 emoji and title (emoji font used as the logo, no image), right preferences / theme / history / request-response layout toggle / window buttons (the layout toggle matches the official AppTitleBar placement); the old collection toolbar is folded into the title bar and status bar | ✅ | — |
| Multi-request tab bar | ✅ | ✅ multi-open, dirty-marker close confirmation, right-click New Request / Clone Request / Revert Changes / Close / Close Others / Close to the Left / Close to the Right / Close Saved / Close All (official labels/order; menu Close saves unsaved changes silently while ×/Ctrl+W ask, and Close Others/Left/Right/All ask about every unsaved tab one by one), Ctrl+Shift+[ / Ctrl+Shift+] switching, `+` creates a transient request, ">>" overflow menu when the strip overflows; preview-tab italic/double-click-to-pin and middle-click close not implemented | 🟡 | S |
| Request/response layout (side-by-side/stacked, collapsible) | ✅ | ✅ switchable side-by-side or stacked (Preferences + title-bar toggle button), split ratio draggable | ✅ | S |
| Left collection sidebar (tree, search, collapse) | ✅ | ✅ tree ordering follows the official builder (folders sorted by name then the sequence slot, requests by sequence with a missing value as 1); empty collections and expanded empty folders show the "+ Add request" menu (HTTP/WebSocket; GraphQL/gRPC intentionally omitted) creating `Untitled`/`UntitledN`; requests with examples have the expand chevron and indented example sub-rows; clicking a collapsed collection/folder expands it, active-tab clicks and opened requests reveal ancestors; search sits below the header with autofocus, "Search requests..." placeholder, clear button, match count and highlighted names, matching request names/URLs only (folders only via descendant requests) with separate search collapse state reset on query changes; collection row gains the hover `⋮` menu; residual gaps: drag hover line/inside indicators, multi-select/bulk actions and the example row menu/editor | 🟡 | — |
| Collection/request drag reorder and move | ✅ | ✅ drag into folder / back to root / reorder within a level / insert before or after a request | ✅ | — |
| Multi-select and batch operations | ✅ | none | ❌ | M |
| Context menus (collection/folder/request/tab) | ✅ | ✅ collection/folder/request/tab menus with official labels (New Request, New Folder, Run, Clone, Copy, Paste, Rename, Reveal in File Explorer, Settings, Delete) + row `⋮` menu (stays open once opened), now also on the collection row; clicking a collapsed collection or folder row expands it (the collection also opens settings, folder opens folder settings) and the chevron toggles collapse; extra APICat import/export actions remain in the collection menu | 🟡 | — |
| Status bar (environment, zoom, notifications) | ✅ | ✅ official sidebar background with a top hairline and divider before the version; left side: environment picker, variables sidebar / runner / Git buttons and the transient status text; right side: request count and version; notifications appear as status text + bottom-right toast; the status-bar layout toggle and zoom controls were removed (layout toggle in the title bar, interface zoom in Preferences → Display) | ✅ | — |
| Command palette (Ctrl+K) | ✅ | not implemented by request (Ctrl+K is bound to global search) | ❌ | — |
| Keyboard shortcut system | ✅ | ✅ 18 customizable actions (official sections: tabs / sidebar / requests / collections and environments / search / others), default keys follow official Windows; preferences page records new bindings, detects conflicts, per-row and reset-all; saved in settings.toml; Ctrl+F (editor find) and Ctrl+Tab± are fixed keys | ✅ | — |
| Themes (light/dark/system + accent) | ✅ | ✅ 22 built-in + custom theme files + VS Code theme import + fade on switch | ✅ | — |
| Font, font size, interface zoom | ✅ | 🟡 font size slider 12–16px; interface zoom 80%–150% (applies immediately, saved in settings.toml, adjusted in Preferences → Display); code font dropdown lists installed monospace fonts; CPUI loads fonts only at startup, so changes take effect after restart; no UI font family picker | 🟡 | S |
| Toast notifications | ✅ | ✅ bottom-right notifications (green success / red error, auto-dismiss), alongside the status bar | ✅ | — |
| Welcome page / recent collections | ✅ | ✅ | ✅ | — |
| Preferences page | ✅ | 🟡 General reordered to official groups/labels (General Settings / Requests with HTTP Version Beta + Request Timeout (ms) / Certificates with SSL/TLS Certificate Verification switch / Cookies & Authorization with Store/Send Cookies switches / Auto Save with Enable Auto Save + Auto Save Delay (ms)); APICat application extras (language/startup/history) sit below; Themes uses official Appearance/Light Theme/Dark Theme labels; Display uses Font Size / Interface Zoom / Code Editor Font labels; tab label is Keybindings. Still a dialog with horizontal tabs instead of the official Preferences editor tab and vertical rail; official Proxy, Client Certificates, AI, Cache, Support, Beta tabs plus custom CA, Keep Default CA, System Browser for OAuth2, Max Preview Size and Default Location settings are not present | 🟡 | S |
| Multi-language i18n | ✅ | ✅ English / Simplified Chinese / Traditional Chinese / follow system, switching applies immediately | ✅ | — |
| Auto update | ✅ | none | ❌ | L |
| Telemetry/privacy toggle | ✅ | no telemetry and no toggle UI | 🟡 | S |
| Developer tools (Console/Network/Terminal/Performance) | ✅ Devtools | none (script console logs stay in the run data only) | ❌ | M |

## 2. Protocols and request types

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| HTTP/1.1 | ✅ | ✅ reqwest | ✅ | — |
| HTTP/2 | ✅ | ✅ app preferences default HTTP Version (Auto / HTTP/1.1 / HTTP/2, default HTTP/1.1) and per-collection Inherit / Auto / HTTP/1.1 / HTTP/2 stored in official `requestSettings.http.httpVersion` (legacy `http.version` read); NTLM forces HTTP/1.1; supports h2c and TLS | ✅ | — |
| GraphQL (query + variables) | ✅ | ❌ removed by request; legacy `.bru` files are still read (body opens empty), YAML graphql items are skipped | ❌ | — |
| GraphQL schema introspection / docs browser | ✅ | ❌ removed together with GraphQL | ❌ | — |
| gRPC (unary + streaming + proto) | ✅ | none (explicitly out of scope by request) | ❌ | — |
| WebSocket | ✅ | ✅ `meta type: ws` / YAML `type: websocket`; connect/disconnect (icon-only Connect / Close Connection with tooltips), main Send auto-connects and sends the selected message (`selected` persisted), variable interpolation (JSON messages escape dynamic values), message log, saved messages & Prettify All/Add Message, JSON/XML/TEXT under Raw, Headers/Auth/Settings (handshake timeout 0 = no timeout, falls back to the Preferences timeout when unset, keep-alive ping interval), official pane tab order Message/Headers/Auth/Settings/Docs, response Messages+count/Headers+count/Timeline tabs (101 and handshake headers with Name/Value table, "No headers received" empty state), close codes (1000 / peer code) and error-level events, subprotocols from several request header rows merged; the Auth tab offers the official WebSocket modes (Basic/Bearer/API Key/OAuth2/Inherit/None; OAuth2 shows the official "not yet supported" notice and sends no auth); skipped by batch Runner and Postman/OpenAPI export (as official); residual: accordion message list/double-click rename layout not matched | 🟡 | M |
| SSE / EventSource | ✅ | ✅ auto-detects `text/event-stream`; live events render inside the Response tab (no separate Events tab, matching the official tab set) | ✅ | — |
| SOAP / WSDL | ✅ imports and sends | none | ❌ | L |

## 3. Request editor

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Method + URL + send | ✅ | ✅ official QueryUrl/WsQueryUrl layout: `pt-3 pb-4 px-4` URL bar wrapper, 32px bordered URL group (method selector + input + Generate Code/Save icons), 6px radius, text-only `Send` button matching the URL group height (32px, 66px minimum width); method selector uses the official light/dark method palette without a caret, colored hover tint and the "+ Add Custom" inline method input (Enter/blur commit uppercase with GET fallback, Esc restores the previous method); URL is trimmed on edit; pasting a `curl ...` command imports URL/method/headers/body/auth in place with success/error feedback; the WebSocket bar uses the same frame with WS label, Save/Connect icons, a 2px connected strip and Send | ✅ | — |
| Query params table | ✅ | ✅ official EditableTable grid styling: rounded bordered 35px-row table, header background, 1px grid lines, borderless cell inputs with full-cell click focus, 25px checkbox column, 57px delete column, placeholder blank row, right-aligned "Bulk Edit" text link; the same grid is used by Headers/Vars/Assert/Path/form tables | ✅ | — |
| Path params table | ✅ | ✅ (`:name` substitution) | ✅ | — |
| Headers table | ✅ | ✅ plus the official "Show Additional Headers (N)" toggle: an Inherited & Runtime Headers section (collection/folder inheritance with request headers claiming names, Bruno/Axios defaults with User-Agent/Accept/Encoding/Connection/Host, HTTP/2 notes) whose default-row checkbox writes `omitHeaders` (inherited/non-omittable rows disabled), Show/Hide Additional Headers and Bulk Edit share the bottom row; residual gap: no jump-to-source link or persisted collapse state | 🟡 | — |
| Body in 8 modes (official 9 minus GraphQL) | ✅ | ✅ all | ✅ | — |
| Table bulk editing (BulkEditor) | ✅ | ✅ Params/Headers plain-text bulk editing mode | ✅ | — |
| Form / multipart / file body | ✅ | 🟡 multipart table has Key / Value / Content-Type / Description columns: a file is written as `@file(path)` in the value (multiple with `|` separated), type goes in the Content-Type column; File / Binary has the official File / Content-Type / Selected radio / Description columns and + Add File button (no OS file picker). No multipart file picker chips | 🟡 | M |
| Body formatting/validation | ✅ | ✅ JSON multi-line Prettify, XML formatting (same-name elements grouped on one line, the rest wrapped by indent) + live syntax validation (JSON reports line and column, XML reports tag-nesting errors), errors shown in red below the editor | ✅ | — |
| Auth tab | ✅ | ✅ 12 modes (including inherit) | ✅ | — |
| Vars separate tab | ✅ | ✅ separate Vars tab: Pre Request and Post Response tables | ✅ | — |
| Script tab (pre/post) | ✅ | ✅ Pre Request / Post Response sub-tabs in one Script tab | ✅ | — |
| Assert separate tab | ✅ | ✅ separate Assert tab | ✅ | — |
| Tests tab | ✅ | ✅ | ✅ | — |
| Docs tab | ✅ | ✅ Markdown render/edit toggle | ✅ | — |
| Response examples (ResponseExample) | ✅ 2.x | ✅ response bookmark saves the request/response pair as an example in the official format (`.bru` `example {}` block / YAML `examples:` array); the request row in the sidebar has the official expand chevron with example sub-rows (collapsed by default, revealed while searching), and clicking a sub-row opens the request's Examples tab, which lists them with Try (sends as a transient request) and Delete. Still missing the standalone ResponseExample editor and the example-row Rename/Clone/Generate Code/Delete menu | 🟡 | — |
| Transient requests (unpersisted, send first then save) | ✅ 2.x Transient | ✅ tab bar `+` creates one (temp directory `Untitled N`), Ctrl+S picks a folder to persist it, closing deletes the temp file; an example's Try reuses this path | ✅ | — |
| App tab (2.0 app preview) | ✅ | none | ❌ | L |
| Settings tab | ✅ | ✅ official layout: Tags chips, switch-style URL Encoding, Automatically Follow Redirects, Forward Authorization on Redirect, Max Redirects (empty = 0), Timeout (ms) with Override/Inherit buttons (inherit falls back to Preferences, explicit 0 = no timeout); WebSocket Settings shows only Timeout/Keep Alive Interval (no Tags/intro); Enable App is omitted with App preview | ✅ | — |
| Request tags / tag filtering | ✅ | ✅ Settings chips (Enter adds / X removes / comma batch paste), collection & folder tags cascade (`.bru` `meta.tags` / YAML `info.tags`); Runner dialog Include/Exclude filters (official semantics); sidebar filtering by tags is not done by official either | ✅ | — |
| Request-level proxy / client certificate | ✅ | 🟡 collection-level ✅ (Settings tab), no request-level fields | 🟡 | M |
| Code editor (completion/folding/find) | ✅ CodeMirror | 🟡 self-drawn editor (Winc-style wrap table): syntax highlighting, line numbers, soft wrap, caret/selection/click alignment, Ctrl+F floating find bar (top right, does not squeeze the code), Ctrl+Z/Y undo/redo, Ctrl+A/C/X/V, double-click word / triple-click line; no completion | 🟡 | S |
| Request clone/rename/delete | ✅ | ✅ both requests and folders | ✅ | — |
| Send / cancel / timeout | ✅ | 🟡 Runner can cancel; the single-request cancel button was removed by request; timeouts are supported | 🟡 | S |
| Cookie management | ✅ | 🟡 persisted per collection (`.bruno/cookies.json`), collection settings Settings tab view/clear; Preferences "Store Cookies automatically" / "Send Cookies automatically" are honored (send off merges new cookies into the jar without sending stored ones; store off sends stored cookies but does not save new ones); no status-bar Cookies modal and no `bru.cookies` script API | 🟡 | S |

## 4. Authentication

| Mode | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Inherit / None / Basic / Bearer / API Key | ✅ | ✅ | ✅ | — |
| Digest | ✅ | ✅ 401 challenge retry | ✅ | — |
| NTLM | ✅ | ✅ NTLMv2 three-way handshake | ✅ | — |
| OAuth 1.0 | ✅ | ✅ HMAC-SHA1/SHA-256/SHA-512, RSA-SHA1/SHA-256/SHA-512 (PKCS#8/PKCS#1 PEM or `@file(path)` relative to the collection), PLAINTEXT; official snake_case `.bru` fields, legacy camelCase and YAML privateKey/privateKeyType normalize; residual gap: the UI exposes the key as a multiline text/`@file` field instead of the official upload button | 🟡 | — |
| OAuth 2.0 (authorization code / client credentials / implicit / password) | ✅ | 🟡 client credentials / password grants run; fields, `.bru`/YAML round-trip and the official UI panes for authorization code / implicit are present, but those interactive grants and PKCE are not executed; token additional parameters (headers/query/body for token and refresh requests) and `id_token` source are supported; cache key is collection + token URL + credentialsId as official | 🟡 | L |
| AWS Signature v4 / WSSE / Akamai EdgeGrid | ✅ | ✅ | ✅ | — |
| Collection/folder-level auth + inheritance | ✅ | ✅ editable in the settings UI, core resolves inheritance | ✅ | — |
| OAuth2 token cache/refresh | ✅ | 🟡 in-process credential cache (`access_token`/`id_token`/`refresh_token`, `expires_in`); autoRefreshToken refreshes through refreshTokenUrl (or accessTokenUrl) with refresh additional parameters and falls back to autoFetch/expired token as official; tokens do not persist across app restarts | 🟡 | M |
| Client certificates | ✅ | ✅ collection-level PFX / PKCS#8 PEM selected by domain; server certificate and hostname verification always ignored (intranet self-signed works directly) | 🟡 | — |

## 5. Response viewing

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Status code / time / size | ✅ | ✅ official status colors (1xx/2xx green, 3xx/4xx/5xx red), `Nms`/`N.NNs` duration, `512B`/`1.00KB`/`1.00MB`/`1.00GB` size, tab-row placement | ✅ | — |
| Response body display (line numbers + highlight + format switch) | ✅ | ✅ JSON/HTML/XML/JavaScript/Raw/Hex/Base64, source view; YAML removed from the selector to match the official option list | ✅ | — |
| In-response search/filter | ✅ | ✅ line filter + match count | ✅ | — |
| Copy / download response | ✅ | ✅ copy + save-dialog download | ✅ | — |
| JSON/XML folding | ✅ | ✅ response folding in the official style: ▾/▸ marker right of the line number, folded line keeps the source with `↤N↦` (member count for JSON objects/arrays) or `↔` placeholder, clicking the marker or placeholder expands; JSON by brackets, XML/HTML by tags (skips comments/CDATA/attribute quotes, void elements); the editing area does not fold | ✅ | — |
| Preview formats (HTML/image/PDF rendering) | ✅ | cancelled by request, source view only | ❌ | — |
| Response Headers table | ✅ | ✅ official grid table: rounded bordered Name/Value table with header row, 1px grid lines, 4px/8px cell padding, striped odd body rows and 12px text, no placeholder text for an empty list | ✅ | — |
| Timeline (DNS/TCP/TLS/TTFB breakdown) | ✅ | ✅ Timeline tab: method/URL/status/total time/size + sent headers/body + phase timings (DNS resolution, TCP connect measured by a pre-send probe, waiting for response incl. TLS handshake and TTFB, content download as body-read time; each send opens a new connection, so the probe is the real connection cost) | ✅ | — |
| Tests / Assert results and logs | ✅ | 🟡 official TestResults layout: "No tests found" empty state, Tests/Assertions sections with "Title (N), Passed: X, Failed: Y", check/x icons; results tab shows count/failed superscript. Script logs stay in the run data (no Dev Tools console yet) | 🟡 | — |
| Sent request preview | ✅ | ✅ | ✅ | — |
| Response Cookies view | ✅ | 🟡 official has no response Cookies tab (cookies live in the global cookies modal); APICat removed its extra Cookies tab to match the official tab set; the collection cookie jar is viewable/clearable in collection settings → Settings | 🟡 | S |
| Response tab structure | ✅ | ✅ Response / Headers (+count) / Timeline / Tests (+count) in official order, no Cookies or Events tabs; SSE events render inside the Response tab; save/copy/download/clear actions on the tab row with official tooltips, Clear response drops the shown response; source-only view by request; the pane uses the official base background, `px-4` horizontal padding, 1rem tab-content gap and 1rem bottom padding, the body fills the pane with no bordered card, status/time/size use the official 12px weights and the static placeholder uses the 150px send icon with 20%-down placement and split shortcut columns; the WebSocket response pane uses the same frame | ✅ | S |

## 6. Variables, scripts and tests

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Environment variables | ✅ | ✅ editor (Variables table) | ✅ | — |
| Secret variables | ✅ | ✅ Secrets page add/edit (values masked + eye toggle), core parses/writes `vars:secret` (`~` = disabled, compatible with official); global environments also support secrets | ✅ | S |
| Collection/folder variables | ✅ | ✅ settings dialog Vars page (pre/post); variables sidebar edits directly | ✅ | — |
| Variables sidebar (cross-scope view/edit) | ✅ 2.x VariablesSidebar | ✅ toolbar button docks a panel on the right: opens on "Used in request"; both tabs show item counts; scope titles match official (Runtime Variable / Request Variable / Folder Variable / Collection Environment / Collection Variable / Global Environment / Process Env (.env) / Not defined), empty scopes hidden, inline edits write back; "Used in request" view grouped by actual resolution + one-click define for undefined references (official allows resizing and jumping to the definition; here resizable, no jump; inline define editor not matched) | 🟡 | — |
| Cell "Set as Variable" | ✅ 2.x | ✅ Params/Headers row `{{}}` button: target scope dropdown (request/folder/collection/environment/global), secret optional, auto-replaces with `{{name}}`; official supports editor selection right-click and script-API replacement, here it is the whole cell value | 🟡 | — |
| Runtime variables `bru.setVar/getVar` | ✅ | ✅ persist across requests in the session (sidebar can view/edit/delete) | ✅ | — |
| Pre/post scripts, Tests, assertions | ✅ | ✅ | ✅ | — |
| `req` / `res` / `bru` script API | ✅ | 🟡 official request and headerList APIs; callable `res(...)` query lookup, `getDataBuffer`, `setBody`, size/header/timing getters; `bru` variable scopes (objects keep dot/bracket member lookup), interpolation, `minifyJson`/`minifyXml`, `sleep`, `runner.stopExecution/skipRequest/setNextRequest(null ends run)`, `req.getExecutionMode()` (standalone/runner); missing: `bru.cookies`, `bru.sendRequest`, `bru.runRequest`, `getTestResults`/`getAssertionResults`, OAuth2 credential variables, `req.onFail` callback, `Buffer` global | 🟡 | L |
| Dynamic variables / interpolation | ✅ | ✅ official `{{$...}}` mock set (timestamp/isoTimestamp/guid/randomUUID/person/location/company/finance/date/internet/system/file/lorem etc.), recursive interpolation with cycle guard, nested object dot/bracket paths, JSON-body/WS-JSON escaping of dynamic values; also keeps the non-official `$localTimestamp` and `$randomString` aliases | ✅ | — |
| `expect` assertion API | ✅ Chai subset | 🟡 basic subset | 🟡 | S |
| `console` logging | ✅ | ✅ | ✅ | — |
| `require` local modules / npm packages | ✅ | ❌ explicitly throws unsupported | ❌ | L |
| Prompt variables `{{?name}}` | ✅ | ✅ dialog before send (cancel keeps request unsent, blank becomes empty, no persistence), highest precedence, scripts resolve via interpolation; collection runner skips with a note (as official). Official cancel rejects and CLI skips directly; semantics equivalent | ✅ | — |
| `.env` file loading | ✅ | ✅ collection-root `.env*` files load into `{{process.env.X}}` and scripts' `process.env` on open; environment editor lists/creates files; variables sidebar shows them read-only | ✅ | S |
| Global environments | ✅ | ✅ app-level named environments + active entry (`global-environments.toml` beside the exe), environment selector switch, manage dialog add/delete/rename and edit variables/secrets; interpolation has the lowest precedence (official order), applies to both runner and single sends; scripts `getGlobalEnvVar/setGlobalEnvVar/deleteGlobalEnvVar/getAllGlobalEnvVars/hasGlobalEnvVar/getGlobalEnvName` read/write and persist (official `extends` inheritance and colour marks not done) | 🟡 | — |
| Script sandbox/timeout/permissions | ✅ | 🟡 dedicated thread and stack limit, no timeout, no sandbox-mode option | 🟡 | M |
| JS sandbox mode setting (safe/standard/developer) | ✅ 2.x SecuritySettings | none | ❌ | S |
| Cookie jar | ✅ | ✅ per collection (`.bruno/cookies.json`); Preferences store/send-cookie switches honored; script cookie API missing (`bru.cookies`) | 🟡 | — |

## 7. Collections, folders and environment management

| Feature | Official | Current | Status | Complexity |
|---|---|---|---|---|
| Open/new collection | ✅ | ✅ `.bru` and OpenCollection YAML both, **new defaults to YAML** (uncheck to use `.bru`) | ✅ | — |
| Collection tree | ✅ | ✅ official folder/request ordering, `⋮` row menus, collection/folder click expansion, reveal-on-activate, empty-state "+ Add request", example sub-rows | 🟡 | — |
| New folder/request | ✅ | ✅ | ✅ | — |
| Rename/delete/clone | ✅ | ✅ both requests and folders, delete has a confirmation dialog | ✅ | — |
| Drag reorder / cross-folder move | ✅ | ✅ | ✅ | — |
| Context menu | ✅ | ✅ | ✅ | — |
| Collection settings (Overview/Auth/Headers/Vars/Script/Tests/Proxy/Cert/Protobuf/Docs) | ✅ | 🟡 official tab order Overview/Headers/Vars/Auth/Script/Tests/Settings; Docs moves into Overview; Headers/Vars use Name/Value/Description tables with Bulk Edit, Script has Pre Request/Post Response subtabs; the Settings tab combines HTTP version (official Inherit (app value) / Auto / HTTP/1.1 / HTTP/2 writing `requestSettings.http.httpVersion`), Proxy, Client certificates and Cookies; still a dialog with one Save/Cancel instead of the official main settings tab with per-section Save; no Presets/Protobuf/GraphQL sections | 🟡 | S |
| Folder settings | ✅ | 🟡 official tabs Headers/Script/Test/Vars/Auth/Docs/Settings, opens on Headers; Settings holds folder Tags; shares the collection dialog and global Save/Cancel (no per-section Save) | 🟡 | — |
| Collection search/filter | ✅ | ✅ sidebar instant filter sits below the header: matches request names and URLs, folders only through matching descendants, live match count, highlighted matches, search-only collapse reset on query changes; plus the global search modal (searches name/URL/headers/body across requests, click opens) | ✅ | — |
| Environment select/edit | ✅ | ✅ saving omits the trailing blank placeholder row; deleting an environment asks for confirmation | ✅ | — |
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
| Result tree / filter / single-request rerun | ✅ | ✅ official-style "Filter by:" All/Passed/Failed/Skipped buttons with counts; each result can rerun alone (same environment, replaces that row and recalculates counts; requests with `{{?prompt}}` variables are directed to the request pane); data-driven runs stay flat by iteration, reruns do not carry a data row; official request-selection panel and response preview pane not implemented | 🟡 | M |
| Stop/cancel run | ✅ | ✅ Cancel Execution button; Run Again after completion | ✅ | — |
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
