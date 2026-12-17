# UI parity check (official v4.4.0 vs APICat)

**English** | [简体中文](ui-parity.zh-CN.md)

Method: ran the official executable (`D:\GreenSoftware\bruno\Bruno.exe`, Electron) and `dist\APICat.exe` (open `examples/demo-collection`) side by side and compared PrintWindow screenshots; the component list comes from official `packages/bruno-app/src/components`. Screenshots live in `%TEMP%\opencode\ui-compare\`.

## Overall architecture differences (the biggest gap)

| | Official | APICat |
|---|---|---|
| Top-level model | **workspace first**: My Workspace → Overview / Environments workspace tabs, collections hang under workspaces | **collection first**: one active collection at a time; the title-bar collection menu opens/creates and switches recent collections, without workspace grouping |
| Sidebar sections | Collections tree + **API Specs** + **Mock Servers**, settings/help/notifications/Ultimate icons at the bottom | collection new/open/import + search + request tree + environment picker at the bottom |
| Status bar | global Search, Cookies, Dev Tools, version | message, environment, request count, layout toggle, version |
| Empty state | centered icon + primary action buttons (Create Environment / Import Environment etc.) | plain text hint |

## Page-by-page gap list

| # | Page / area | Official | APICat | Gap | Priority |
|---|---|---|---|---|---|
| 1 | Request tab strip | tabs fit the width, no truncation | ✅ fixed: the strip sits in a horizontal scroll container (`scrollable_tabs`), narrow windows scroll; applies to request/response/collection settings tabs | resolved | high |
| 2 | Global search | GlobalSearchModal: search request content across collections (URL/headers/body) | ✅ implemented: `Ctrl+K` / sidebar search button opens the modal; searches name/URL/query/headers/body/vars/docs; click opens the request | resolved (no collection-name/path matching) | high |
| 3 | Collection Overview | collection info (Location/Version/request count/environment count) + Docs side by side | ✅ core implemented: settings Overview shows name, location (copyable path), request/folder/environment counts; docs live in their own Docs tab | mostly aligned (no Version row, Docs not side by side) | medium |
| 4 | Environment management | workspace Environments tab: create/import/.env files block | ✅ core implemented: environments dialog supports new/rename/delete + variable/secret editing; the `.env` files block lists and creates `.env*` files in the collection root | mostly aligned (no environment import) | medium |
| 5 | Response examples | ResponseExample (2.0, examples section) | ✅ implemented: the response bookmark saves the request/response pair (`.bru` `example {}` block / YAML `examples:` array); the Examples tab lists them with Try and Delete | mostly aligned (no example editing tab or sidebar sub-row) | medium |
| 6 | Response body presentation | CodeMirror highlighting + wrap control + preview | ✅ core implemented: JSON/XML/HTML/JavaScript highlighting + format switch (8 formats incl. YAML/Raw/Hex/Base64) + JSON/XML/YAML folding; source-only view per request (rendered preview removed) | mostly aligned (no HTML rendering/preview) | medium |
| 7 | Table bulk editing | BulkEditor (paste multiline/Excel) | ✅ implemented: Params/Headers plain-text Bulk Edit (one `name:value` per line, `//` disables a row) | resolved | medium |
| 8 | Cookies entry | status bar Cookies modal (global) | collection settings → Network view/clear; no status bar shortcut | status bar shortcut (feature exists) | low |
| 9 | Variable hints | SetAsVariable menu, VariableScopeIcon | ✅ implemented: Params/Headers row `{{}}` button sets a variable (scope dropdown / optional secret / auto `{{name}}` replacement); variables sidebar "Used in request" one-click set as variable | resolved (whole-cell value, no caret-selection menu) | low |
| 10 | Share / migrate | ShareCollection, MigrateCollectionToYml | none | export/share | low |
| 11 | Security settings | SecuritySettings (collection-level) | none | security settings page | low |
| 12 | Git panel | Git component (embedded Git view) | ✅ implemented: changed files, per-file stage/unstage/discard (discard asks confirmation), coloured diff, fetch/pull/push, conflict warning, busy note; branch management intentionally excluded | resolved (conflict resolution is manual) | medium |
| 13 | Workspace | WorkspaceHome/Sidebar/ManageWorkspace | 🟡 recent collection switching implemented; no workspace grouping/rename/delete | workspace grouping and storage management | low/medium |
| 14 | API Specs | ApiSpecPanel/Tab (OpenAPI management) | none | P9/large |
| 15 | Mock Servers | MockServer component | none | P9/large |
| 16 | AI requests | AiChatSidebar/AIAssist | none | P9/large (needs an API key) |
| 17 | App preview tab | AppWebviewPane (webview rendering) | "App" tab placeholder | P9/large |
| 18 | Editor | CodeMirror: highlight/completion/folding/find | ✅ core implemented: self-drawn code editor (highlight, line numbers, soft wrap, caret/selection/click alignment, `Ctrl+F` floating find bar, undo/redo, double-click word / triple-click line selection) | roughly aligned (no completion, no editing-side folding) | medium |

## What APICat has that official does not / differs

- Response pane **Events** (SSE stream) tab: official uses a separate panel; ours keeps it inside the response pane, feature-equivalent.
- Theme system (JSON theme files, VS Code theme import) and three-language UI: official is English with a little i18n.
- Runner batch cancel: the runner has a Cancel button; the single-request cancel button was removed by request.

## Suggested schedule (next batches)

1. Editor completion (CodeMirror-level)
2. Conflict auto-resolution and Git credential management
3. Long term: workspace grouping, Mock Server, AI, OpenAPI sync, App preview, Devtools
