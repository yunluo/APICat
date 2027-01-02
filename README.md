# APICat

**English** | [简体中文](README.zh-CN.md)

APICat is a Rust API client compatible with [Bruno](https://www.usebruno.com/)'s `.bru` and OpenCollection YAML files: a core engine plus an immediate-mode desktop app named `APICat` built with [CPUI](https://crates.io/crates/cpui). Collections stay plain text on disk and version cleanly with Git.

---

## Features

- **Official-style desktop UI**: frameless title bar, collection sidebar, multi-tab requests, request-beside-response layout, status bar, and light/dark/system themes with custom theme support.
- **`.bru` and OpenCollection YAML**: reads and writes requests, folders, collections, environments and collection config; a directory is recognized by `bruno.json` or `opencollection.yml`, and new collections can be created in YAML.
- **YAML as the primary format**: new collections default to OpenCollection YAML; request and folder tags, response examples, environments and default request settings follow the official filestore's YAML semantics, and known commands and fields are preserved.
- **HTTP requests**: GET / POST / PUT / PATCH / DELETE / OPTIONS / HEAD / TRACE / CONNECT with query params, path params, headers and several body types. The URL bar follows official QueryUrl: a bordered method + URL group with the official method colours, a colored "Send" button, the "+ Add Custom" inline method editor (Enter/blur commits, Esc cancels), Generate Code/Save actions, and pasting a `curl ...` command imports its method, URL, headers, body and auth into the open request.
- **Request bodies**: JSON, text, XML, SPARQL, `x-www-form-urlencoded`, `multipart/form-data` and single-file upload; multipart and File/Binary bodies support the system file picker, file chips and dropping files onto the body area.
- **Authentication**: Basic, Bearer Token, API Key (header or query), Digest (401 challenge), OAuth 1.0 (HMAC-SHA1/SHA-256/SHA-512, RSA-SHA1/SHA-256/SHA-512 with PKCS#8/PKCS#1 PEM or `@file(path)`, PLAINTEXT), OAuth 2.0 (client credentials and password grants with token/refresh additional parameters, refresh tokens, `id_token` source and `expires_in` cache; authorization-code and implicit fields round-trip and are editable but the interactive grants are not executed), NTLMv2, AWS Signature v4, WSSE and Akamai EdgeGrid, with inheritance from folders and the collection.
- **Variables**: recursive `{{var}}` interpolation across global environments, collection, folders, environments, requests and runtime values, plus `process.env`, the official `{{$...}}` mock data functions (timestamps, UUID, person/company/finance/internet/system/lorem data), nested object dot/bracket paths and JSON-safe escaping of dynamic values in JSON bodies and WebSocket JSON messages; `.env*` files in the collection root load into `{{process.env.NAME}}` and scripts' `process.env` when the collection opens.
- **Prompt variables `{{?name}}`**: the app asks for their values in a dialog on every send (cancel keeps the request unsent); values never persist, and the collection runner skips such requests with a note, as the official app does.
- **Global environments**: app-wide named environments with one active entry, switched in the environment selector and managed (create/rename/delete, variables and secrets) in their own dialog; scripts read and write them via the `bru.getGlobalEnvVar` family and writes persist.
- **Variables sidebar**: the toolbar `{{}}` button docks a variables panel right of the request pane, grouped runtime / request / folders / environment / collection / global / process env from highest precedence down; values edit in place back to their file, and the "Used in request" view places every `{{reference}}` in the scope that resolves it, with one-click "Set as variable" for the undefined ones.
- **Set as variable**: the `{{}}` button on every Params/Headers row saves the cell's value as a variable — target scope dropdown (request / each folder / collection / environment / global), optional secret storage, and the source value becomes a `{{name}}` reference.
- **Response examples**: the response pane's bookmark button saves the current request/response pair as an example, written in the official format (`.bru` `example {}` blocks, OpenCollection YAML `examples:` arrays, with URL, method, query/path params, headers, request body and response status/headers/body); the request row in the sidebar expands to show example sub-rows (clicking one opens the request's Examples tab), which lists them with Try (sends as a transient request) and Delete.
- **Transient requests**: the tab bar's `+` opens an unsaved request (`Untitled N`, kept in the app's temp directory); `Ctrl+S` asks for a target folder to save it into the collection, and closing the tab discards the temp file. An example's Try reuses this path.
- **Request tags**: the Settings tab edits tags as chips (Enter adds, X removes, pasted comma lists split); folder and collection meta tags (`.bru` `meta.tags`, YAML `info.tags`) cascade into requests. The runner dialog gains Include/Exclude tag filters (include needs at least one match, any exclude match drops the request, as in the official runner).
- **Bulk edit**: Params and Headers switch to a plain-text bulk editor, one `name:value` pair per line; a line starting with `//` is a disabled row.
- **Scripts and tests**: Bruno pre-request scripts, post-response scripts and tests run in the pure-Rust [Boa](https://crates.io/crates/boa_engine) engine, exposing `bru`, `req`, `res`, `expect`, `test` and `console`.
- **Assertions**: concise checks for status, response body fields, headers and more.
- **Visual Docs editor**: the request Docs tab is directly editable in its rendered Markdown view (headings, bold/italic/strikethrough, links, lists and task boxes, quotes, syntax-highlighted code blocks, tables) with a formatting toolbar and undo/redo; every edit is serialized back to the stored Markdown, and the top-right toggle switches between Rich Text and Markdown source. Collection and folder docs in settings edit the same way, and the collection menu exports the whole tree's docs as one Markdown file.
- **Sidebar tree**: folders sort by name then sequence and requests by sequence like official Bruno; empty collections and expanded empty folders offer the "+ Add request" menu (HTTP/WebSocket), requests with examples expand into example sub-rows, clicking a collapsed collection or folder expands it, and opening or activating a request reveals its ancestor folders. The search field sits below the header with autofocus, a match count and highlighted request names, matching request names/URLs (folders only through matching descendants). Requests and folders drag into any folder or back to the collection root, and drag within a level to reorder. Clicking a collection or folder opens its settings; the chevron collapses it. Context-menu labels follow official Bruno (New Request, New Folder, Run, Clone, Copy, Paste, Rename, Reveal in File Explorer, Settings, Delete), with the collection menu keeping the extra APICat import/export actions. The sidebar width drags on a divider, and a row's `⋮` button (including the collection row) appears while the pointer rests on it.
- **Preferences**: General follows the official groups (Requests: HTTP version with Beta badge and request timeout; Certificates: SSL/TLS certificate verification switch, off by default for intranet self-signed servers; Cookies & Authorization: automatic store/send switches; Auto Save: enable switch and delay), followed by APICat's language/startup/history section; Themes, Display (Font Size / Interface Zoom / Code Editor Font), Keybindings and About tabs, persisted in `settings.toml` next to the executable (older JSON preferences in `%APPDATA%` migrate on first start).
- **Collection runner**: before running the collection or a folder, a dialog picks the environment, iteration count, delay between requests and an optional CSV/JSON data file (each row injects a set of variables; total rounds = iterations × data rows); the last setup is remembered per target and named presets can be saved, loaded and deleted in the dialog; the Runner tab summarizes pass/fail/skipped and duration, filters with official-style "Filter by:" All / Passed / Failed / Skipped buttons with counts, labels rounds by iteration when data-driven, can be cancelled while running ("Cancel Execution"), and "Run Again" repeats the same setup; finished runs export JUnit XML, JSON or HTML reports (Export report).
- **Floating toasts**: save, copy and import feedback also appears as floating notifications in the bottom-right corner (green for success, red for errors) that dismiss after a few seconds.
- **Global search**: `Ctrl+K` or the sidebar search button searches every request's name, URL, query parameters, headers, body, variables and docs across the collection; click a result to open the request.
- **Collection switcher**: the title-bar collection menu opens or creates collections and switches among recent ones; unsaved request edits prompt to save or discard before switching.
- **Keyboard shortcuts**: 23 customizable actions in seven sections (tabs, sidebar, requests, collections and environments, search, git, others). Non-Git actions default to the official Windows bindings with `mod` mapped to Command on macOS; the Git section follows PyCharm's default keymap: Update Project `Ctrl+T` (pull), Show Commit Window `Alt+0` (`⌘0` on macOS), Push `Ctrl+Shift+K`, Show Git Window `Alt+9` (`⌘9` on macOS), and Fetch left unassigned. `Ctrl+K` stays Global Search, so the commit window uses `Alt+0` instead of PyCharm's `Ctrl+K` Commit. Shortcut labels follow the platform (`Ctrl+S` on Windows/Linux, `⌘S` on macOS). The preferences page records a new combination when you click one, refuses a combination another action already uses, and restores defaults per action or all at once.
- **Code editor**: the code areas paint themselves, the way Winc does — syntax highlighting, line numbers and soft wrapping, with the caret, the selection and clicks sitting on the glyphs. Ctrl+Z / Ctrl+Y undo and redo, Ctrl+A/C/X/V, and the up/down keys move across wrapped rows; `Ctrl+F` opens the floating find bar at the top right (match count, previous/next, the current match highlighted and scrolled into view) without squeezing the editor; double-click selects a word and triple-click selects a line.
- **Response highlighting and formats**: JSON/XML/HTML/JavaScript responses are syntax highlighted, with the official JSON/HTML/XML/JavaScript/Raw/Hex/Base64 format list. Only the source view remains; rendered previews were intentionally removed.
- **Response filter**: the floating funnel at the bottom-right expands over the response body without moving it; JSON responses filter with JSONPath (matched values appear as a pretty-printed JSON array, official placeholder `$.store.books..author`) and XML responses filter with XPath 1.0 (official placeholder `/store/books//author`); closing clears and collapses the filter, and invalid filters fall back to the full response.
- **Response field extraction**: the Response fields button in the JSON/XML response toolbar opens a searchable field sheet to copy a path, add an assertion row (`res.body...` or `res.xpath(...)`) or extract a post-response variable (`$res.body...` / `$res.xpath(...)`); XML `res.xpath(...)` assertions and captures are evaluated by the XPath 1.0 engine with number/boolean types kept.
- **Cookie manager**: the status-bar Cookies button opens a manager to search by domain, add/edit/delete cookies and clear a domain or all cookies with confirmation, showing Secure/HttpOnly flags; scripts get the official `bru.cookies` API (including `jar()`) backed by the same collection jar.
- **Response body folding**: JSON and JavaScript fold by brackets (a link shows how many members an object or array holds), and XML/HTML by matching tags (quotes, comments and CDATA are stepped over, and void elements open nothing); a folded block keeps its line (`"headers": {↤6↦},`, `<div>↔</div>`). The marker and the link both unfold it.
- **Body formatting and validation**: Prettify formats JSON (multi-line pretty) and XML (same-name elements grouped per line); live validation reports JSON errors with line and column and XML tag-nesting errors in red below the editor.
- **Environment management**: create, rename and delete environments and edit variables; the Secrets page adds secret variables masked as dots with an eye toggle; secret values are kept outside the collection in the app's own store, encrypted with Windows DPAPI, so the environment file only lists their names; the environment editor also lists and creates `.env` files.
- **Import and export**: Postman v2.1 collections, Postman environments, Insomnia v4/v5, HAR 1.2 captures and OpenAPI 3 / Swagger 2 (local file or URL) import as YAML collections; a collection exports to Postman v2.1, OpenAPI 3 YAML or a single-file Swagger UI page (swagger-ui-dist embedded, works offline).
- **Git**: changed files with per-file stage / unstage / discard (discard asks first), a diff of the clicked file with added and removed lines in colour, fetch / pull / push, a warning listing files with unresolved conflicts, and a busy note while a job runs. Branches are not managed here; the panel only shows the current one.
- **Three languages**: 简体中文 / 繁體中文 / English (follows the system by default; switch in Preferences).
- **Local-first**: no account or cloud; history and recent collections live only on this machine.
- **Optional TLS verification**: certificate chain and hostname verification follow the Preferences switch ("SSL/TLS Certificate Verification", off by default so intranet self-signed certificates work directly) unless a request sets its own `verifyTls`; client certificates support PFX and PKCS#8 PEM, selected by domain. HTTP/2 works over TLS and cleartext h2c.

## Layout

| Path | Purpose |
| --- | --- |
| `crates/apicat-core` | Core library: `.bru` / OpenCollection YAML parser and writer, collection loading, variables, HTTP, scripts, runner, themes, history |
| `crates/apicat-gui` | CPUI desktop app, binary `apicat` (released as `APICat.exe`) |
| `examples/demo-collection` | Ready-to-open demo collection with a full httpbin.org test suite (needs internet) |

## Requirements

- Rust **1.89+** (CPUI's MSRV; verified with Rust 1.100).
- Supported release targets: Windows 10/11 (x86_64, x86, ARM64), Linux (x86_64, x86, ARM64), and macOS (Intel x86_64 and Apple Silicon ARM64).
- macOS releases are 64-bit only; macOS no longer supports 32-bit applications.
- Linux builds need OpenSSL, fontconfig and X11/Wayland development packages (`pkg-config libssl-dev libfontconfig1-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libxkbcommon-dev libwayland-dev`; the CI workflow lists the 32-bit equivalents); the resulting binary links the system OpenSSL at runtime.
- The demo collection calls `https://httpbin.org`.

## Build

```bat
.\build-windows.bat          :: build, showing every compiler message
.\build-windows.bat -v       :: also show every rustc invocation
```

The script builds for the host triple directly (on this machine `x86_64-pc-windows-msvc`), or takes an explicit target triple as an argument. It always copies the artifact to `dist\APICat.exe`; no separate `target\x86_64-pc-windows-msvc` folder is kept.

Or manually:

```powershell
cargo build --release -p apicat-gui
Copy-Item target\release\apicat.exe dist\APICat.exe -Force
```

Output: `dist\APICat.exe` (desktop app, Windows x64).

During development:

```powershell
cargo run -p apicat-gui -- examples\demo-collection
```

GitHub Actions tests on Windows, Linux and macOS, then a pushed `v*` tag builds and publishes release archives for the supported OS/architecture targets:

| Platform | Architecture | Archive |
| --- | --- | --- |
| Windows | x86_64 / x86 / ARM64 | `.zip` |
| Linux | x86_64 / x86 / ARM64 | `.tar.gz` |
| macOS | x86_64 / ARM64 | `.zip` |

## Desktop app

Starting without an argument shows a welcome page with an open button and recent collections. A collection folder must contain `bruno.json` or `opencollection.yml` (the format is detected automatically); new collections default to OpenCollection YAML, and clearing the checkbox creates a `.bru` collection instead.

- Pick a request in the left tree: folders/requests use the official ordering, clicking a collapsed collection or folder expands it (and opens its settings), expanding a request with examples shows example sub-rows, and opening or clicking a request tab expands its ancestor folders; the header's search button opens a field below the header that filters by request name/URL with a live match count. Requests and folders drag into any folder or back to the collection root, and drag within a level to reorder. Its `⋮` button on hover (and the context menu) follows official labels (New Request, New Folder, Run, Clone, Copy, Paste, Rename, Reveal in File Explorer, Settings, Delete). The divider between the sidebar and the main area drags to resize.
- Multi-tab: one tab per request, with a dirty marker; context menu New Request / Clone Request / Revert Changes / Close / Close Others / Close to the Left / Close to the Right / Close Saved / Close All, `Ctrl+Tab` switching, `+` creates a transient request, and a `>>` overflow menu when tabs run out of room.
- Method + URL bar (placeholder "Enter URL or paste a cURL request"; Save is enabled only with unsaved changes; Generate Code reports "URL is required" when empty); press Enter in the URL field or click **Send**. The `</>` button opens **Generate Code**.
- Request tabs follow the official order: Params, Body, Headers, Auth, Vars, Script, Assert, Tests, Docs, Settings (an Examples tab appears after Settings only while the request has saved examples). A request opens on Params unless it has a body mode and no enabled query params, in which case it opens on Body; the Script tab opens on Post Response unless a Pre Request script exists. WebSocket requests use Message, Headers, Auth, Settings, Docs.
- Response tabs: Response / Headers (with count) / Timeline / Tests (with count); SSE events render in the Response tab. The tab row also holds the format selector, status (green 1xx/2xx, red otherwise), `Nms`/`N.NNs` duration, `512B`/`1.00KB` size and Copy / Save example / Download / Clear response actions.
- Response history (an APICat extension over official Bruno): the History tab follows Tests and keeps the last 20 responses of each request inside the collection (`.bruno/response-history.json`, bodies cut at 128 KB); the rows show local time, status and duration, picking one shows that body, and picking two shows a unified line diff with `@@` hunks, `-`/`+` lines and added/removed line counts. Runner runs and transient requests keep no history.
- Params and Headers offer **Bulk Edit** (plain text, one `name:value` per line); the Body tab offers **Prettify** for JSON and XML, with syntax errors shown in red below the editor. The Headers tab has the official **Show Additional Headers (N)** toggle: inherited collection/folder headers and runtime defaults (User-Agent, Accept, Accept-Encoding, Connection, Host, with HTTP/2 notes) appear above the request headers, and unticking a default writes `omitHeaders`. Path parameter names are read-only.
- Request **Settings** match the official tab: an 11px muted intro, Tags with a 34px input above 26px outlined chips (tag icon, remove button), switch rows for URL Encoding / Automatically Follow Redirects / Forward Authorization on Redirect, and inline Max Redirects (96×34px, empty = 0) and Timeout (ms) (96×34px, disabled placeholder shows the inherited value) with Override + info tooltip / Inherit links (Override restores the inherited timeout and focuses the input; 0 disables it), all within a 600px field list. WebSocket Settings uses a full-width two-column grid with label + Help tooltip and full-width inputs for Timeout and Keep Alive Interval.
- Collection settings open with official tabs **Overview / Headers / Vars / Auth / Script / Tests / Settings**; folder settings open on **Headers** with **Headers / Script / Test / Vars / Auth / Docs / Settings**. The Settings tab holds HTTP/HTTPS/SOCKS4/SOCKS5 proxies (Basic auth and bypass list), client certificates (PFX or PKCS#8 PEM, selected by domain), cookies and the HTTP version picker (Inherit (app value) / Auto / HTTP/1.1 / HTTP/2, stored in the official `requestSettings.http.httpVersion` slot); folder Settings edits its Tags.
- The Auth tab matches the official layout: a compact accent mode dropdown in official order/labels (AWS Sig v4, Basic Auth, Bearer Token, Digest Auth, NTLM Auth, OAuth 1.0, OAuth 2.0, WSSE Auth, API Key, Akamai EdgeGrid, Inherit, No Auth), 400px-capped label/input rows and compact dropdowns for API Key Add To and OAuth2 placements; password-style fields show bullets with an eye button to reveal. EdgeGrid shows labels with info tooltips and a Base URL that falls back to the request URL. Inherit shows the source line plus read-only inherited fields and opens folder/collection Auth settings from the mode label. OAuth 2.0 offers all four grant panes with icon section headings, per-grant field order, Token ID, refresh URL, auto fetch/refresh (auto refresh disabled without a refresh URL), Additional Parameters pill tabs and grid table; OAuth 1.0 offers Configuration / Signature / Advanced sections, RSA methods, collapsible Advanced and Upload File storing a collection-relative `@file(path)` chip. Every field accepts `{{var}}` references, resolved from collection variables, environments or process environment on send.
- Generate Code opens in a side panel at a larger size and lists the official httpsnippet target/client pairs, 39 in all with Shell-curl first (C, Clojure, Crystal, C#-httpclient/restsharp, Go, HTTP, Java-asynchttp/nethttp/okhttp/unirest, JavaScript-axios/fetch/jquery/xhr, Kotlin, Node-axios/fetch/native/request/unirest, Objective-C, OCaml, PHP-curl/guzzle/http1/http2, PowerShell-restmethod/webrequest, Python-python3/requests, R, Ruby-faraday/native, Rust, Shell-httpie/wget, Swift), with syntax highlighting per language family and multipart bodies carrying their own boundary.
- Preferences open in a side panel with sections (General / Themes / Display / Keybindings / About) down the left; About shows the version, feature list, repository, licence and build information.
- The last opened collection is restored on start.
- Responses with `text/event-stream` are parsed as an SSE stream: events show up live in the Response tab, and long-lived streams can set the request timeout to 0 (no timeout).
- Other response bodies draw in the Response tab while they download (8 KB or 100 ms batches, newest lines first kept up to a cap), then the finished, highlighted response replaces the preview; cancelling stops the download and a timed-out read keeps the partial body marked truncated.
- WebSocket requests: create one with the **WebSocket** type (or **New WebSocket** in a folder menu). Icon-only Connect / Close Connection buttons in the URL bar manage the socket, and **Send** (or `Ctrl+Enter`) sends the selected saved message, connecting first when needed, as the official app does; the Message tab manages saved messages (name, type JSON/XML/TEXT under Raw, content; Add Message and Prettify All). The right pane has Messages (with count) and Headers (with count) plus Timeline tabs: the log (sent / received / info / error, with time, byte counts and close codes), the handshake status/duration, and the handshake response headers as a Name/Value table. Headers and the official WebSocket Auth menu work as for HTTP requests (Basic / Bearer / API Key / OAuth 2.0 / Inherit / No Auth; OAuth 2.0 shows the official unsupported notice and sends no auth), several `Sec-WebSocket-Protocol` header rows are merged, and Settings holds Timeout (ms, inherits the Preferences timeout when unset; 0 = no timeout) and Keep Alive Interval. `.bru` files use the official `meta type: ws` with a `ws { }` block and one `body:ws { }` per message (content always a `'''` block; a missing type shows as text); YAML collections use `info.type: websocket` with a `websocket` block. Collection runs and Postman/OpenAPI exports skip WebSocket requests, as the official app does.
- Docs export: collections, folders and single requests all export as Markdown or HTML. Markdown carries the base URL, each request's method and docs, parameter tables (name/type/required/example/description), an authentication section (secrets masked), the request body with its JSON fields, the saved response examples and a ready-to-run cURL (authentication values stay placeholders); HTML is a single-file Swagger UI page embedding swagger-ui-dist and the OpenAPI 3 document (works offline, deep links, Try it out, base URL resolved from the active environment). The collection menu, the folder menu and the sidebar request menu offer **Export documentation… / Export HTML documentation…** (the request menu says **Export as Markdown… / Export as HTML…**).
- Title bar: the app menu and the collection dropdown on the left (open / create collections, switch among recent collections, new request / folder, collection settings, import and export, run the collection; where the official title bar has the workspace dropdown), the 🐱 emoji (the emoji font itself serves as the logo) and the name in the center, and preferences (`Ctrl+,`), theme toggle, history and the request/response layout toggle (side-by-side / stacked) on the right. There is no separate collection toolbar. Sidebar section headers follow the official "Collections" header with Search requests / Create collection / Open or Import collection / More actions buttons.
- Preferences: General Settings (Requests / Certificates / Cookies & Authorization / Auto Save groups, then Application), Themes, Display (Font Size / Interface Zoom / Code Editor Font), Keybindings and About, in a side panel with the tabs across the top.
- Status bar: official sidebar background with a top hairline; the environment picker, variables sidebar / Cookies / runner buttons and the transient status text on the left; the Git button, request count, divider and version on the right. Interface zoom lives in Preferences → Display (80%–150%); the request/response layout toggle is in the title bar. The code font takes effect at the next start.
- Shortcuts (`Ctrl` on Windows/Linux, `⌘` on macOS): `Ctrl+S` save, `Ctrl+N` new request, `Ctrl+Enter` send, `Ctrl+W` close tab, `Ctrl+Tab` / `Ctrl+Shift+Tab` switch tabs, `Ctrl+K` global search, `Ctrl+T` update Git (pull), `Ctrl+Shift+K` push, `Alt+0` commit window, `Alt+9` Git window, `Ctrl+,` preferences (`Alt+0` / `Alt+9` are `⌘0` / `⌘9` on macOS). The preferences page lists them all and lets you rebind them.
- Git panel: the changed files with per-file stage / unstage / discard (discard asks first), a diff of the clicked file with the added and removed lines in colour, fetch / pull / push, and a warning listing the files with unresolved conflicts; busy work is noted next to the Close button without changing the dialog height. Branches are not managed here; the panel only shows the current one.
- Sends run on a background thread and repaint when finished; results are recorded in local history.

## Custom themes

Theme files are JSON in `%APPDATA%\APICat\themes\`:

```json
{
  "name": "My Theme",
  "base": "apicat-dark",
  "dark": true,
  "colors": {
    "frame": "#17101F",
    "accent": "#A78BFA"
  }
}
```

- `base` refers to a built-in theme (`apicat-light` / `apicat-dark`); colors you omit are inherited.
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

## `.bru` coverage

Supported sections:

- `meta` (`name`, `type`, `seq`, `tags`)
- `get` / `post` / `put` / `patch` / `delete` / `head` / `options` (`url`, `body`, `auth`)
- `params:query`, `params:path`, `headers`
- `body:json`, `body:text`, `body:xml`, `body:sparql` (`body:graphql` sections are still read for legacy files; GraphQL requests are no longer supported)
- `body:form-urlencoded`, `body:multipart-form`, `body:file`
- `auth:basic`, `auth:bearer`, `auth:apikey`, `auth:digest`, `auth:oauth1`, `auth:oauth2`, `auth:ntlm`, `auth:awsv4`, `auth:wsse`, `auth:akamai-edgegrid`, `auth:none`, `auth:inherit`
- `auth:oauth2:additional_params:*` sections (headers/queryparams/body for the authorization, access-token and refresh-token requests; also round-tripped in OpenCollection YAML `additionalParameters`)
- `vars:pre-request`, `vars:post-response`
- `script:pre-request`, `script:post-response`, `tests`, `docs`
- `assert` / `asserts`
- `settings` (`timeout`, `keepAliveInterval`, `maxRedirects`, `followRedirects`, `verifyTls`, `encodeUrl`)
- `example {}` blocks (`name`, `description`, the `request` url/method/mode/params/headers/body and the `response` status/headers/body)
- `meta.tags` lists on requests and folders/collections; folder tags cascade into requests
- Environment `vars` and `vars:secret`
- Collection/folder defaults in `bruno.json` and `folder.bru`

List rows support `~` (disabled) and `@` (local) prefixes. Text blocks support Bruno's triple-quote multiline syntax and are dedented by their common indentation.

## OpenCollection YAML coverage

A directory rooted at `opencollection.yml` (or `.yaml`) loads as a YAML collection, and saves stay in YAML (new requests, folders and environments are created as `.yml`):

- `info` (`name`, `type`, `seq`, `tags`)
- `http` blocks: `method`, `url`, `headers`, `params` (`query` / `path`), `body`, `auth`
- Bodies: `json`, `text`, `xml`, `sparql`, `form-urlencoded`, `multipart-form`, `file`
- `runtime`: `variables` (including typed `number` / `boolean` / `object` values), `scripts` (`before-request` / `after-response` / `tests`), `assertions`, `actions`
- `settings` (including `maxRedirects`), `docs`, `info.description` and other item fields
- `info.tags` on requests and folders (folder tags cascade into requests)
- `examples`: request/response example arrays (`request` url/method/params/headers/body and `response` status/statusText/headers/body{type,data})
- Folder defaults in `folder.yml`: headers, auth, variables, scripts, tests and docs
- `environments/*.yml`: variables, typed values and `secret` variables
- Collection `config`: proxy, client certificates and `extensions.bruno.http.version`

Saving merges into the original document, so fields this app does not model (`app`, `extensions`, unknown `settings` entries) survive a round trip. gRPC is explicitly out of scope. WebSocket items (`info.type: websocket` with a `websocket` block) appear in the tree and connect from the request pane; script and app items are still not executed and do not appear in the tree.

New collections are created as OpenCollection YAML by default; `.bru` collections still open, run and save in their own format.

## Variable precedence

Low to high (matching the official app):

```text
global environment < collection defaults < environment < folder defaults < request < runtime values (scripts, response capture) < prompt variables
```

Values are interpolated recursively over several passes so `{{a}}` can reference `{{b}}`. Unknown variables are left intact, which makes typos easy to spot.

Built-ins include `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomUUID}}`, `{{$randomInt}}`, and `{{process.env.NAME}}` is supported.

## Assertions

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

## Scripts and tests

Scripts run in Boa on a dedicated 32 MB-stack thread (the Windows main thread's default stack is too small for some scripts). Available APIs:

- `req`: `method`, `url`, `headers`, `body`, plus `getUrl/setUrl`, `getMethod/setMethod`, `getHeader/setHeader/removeHeader`, `getHeaders`, `getBody/setBody`.
- `res`: `status`, `statusText`, `body`, `headers`, `responseTime`, `size`, plus `getStatus`, `getStatusText`, `getBody`, `getHeader`, `getHeaders`, `getResponseTime`, `getSize`.
- `bru`: `setVar`, `getVar`, `deleteVar`, `setEnvVar`, `getEnvVar`, `deleteEnvVar`, `getGlobalEnvVar`, `setGlobalEnvVar`, `deleteGlobalEnvVar`, `getAllGlobalEnvVars`, `hasGlobalEnvVar`, `getGlobalEnvName`, `cwd`, `setNextRequest`, `runner.stopExecution` / `runner.skipRequest`, and `bru.sendRequest` (`await bru.sendRequest({ url, method, headers, data, params, timeout, validateStatus })`, axios-style response, callback form).
- `expect`: `to.equal/equals/eql`, `include/contain`, `match`, `property`, `lengthOf`, `above/below/atLeast/atMost`, `a/an`, `true/false/null/undefined/ok/empty`, and `.not`.
- `test(name, fn)` / `it(name, fn)` and `console.log/info/warn/error`.

Scripts run inside an async function, so `await` works at the top level of a pre-request, post-response or test script.

Example:

```js
test("returns a todo", function () {
  expect(res.getStatus()).to.equal(200);
  expect(res.getBody().id).to.equal(1);
  expect(res.getBody().title).to.be.a("string");
});

bru.setVar("todoId", res.getBody().id);
```

`bru.sendRequest` sends a request of its own with the collection's proxy and client certificates and the app's TLS policy; it does not use the collection cookie jar, `{{variables}}` are not interpolated (call `bru.interpolate` first), and a status outside 2xx rejects unless `validateStatus` accepts it:

```js
const login = await bru.sendRequest({
  method: "POST",
  url: bru.interpolate("{{base}}/login"),
  data: { user: bru.getEnvVar("user") }
});
bru.setVar("token", login.data.token);
```

Note: this is a lightweight embedded runtime. It does not support `require()`, Node.js built-ins or the full Chai ecosystem; use the `expect` subset listed above.

## Tests

```powershell
cargo test --workspace
```

The core integration tests start a local TCP HTTP server and do not need external network access.

## Known limitations

- OAuth 2.0 supports client credentials and password grants, not authorization code or implicit flows.
- Proxies and client certificates are configured per collection (request-level overrides are not implemented); the cookie jar is persisted per collection in `.bruno/cookies.json`.
- The script runtime cannot load Node modules. In the collection Runner, `bru.setNextRequest(name)` jumps to a matching request and `bru.setNextRequest(null)` ends the run.
- The `.bru` parser covers common syntax but is not a byte-for-byte clone of every upstream edge case.

## License

MIT, see [LICENSE](LICENSE).
