# v0.1.85

- Add a Response fields sheet for JSON/XML responses to copy a field path, add an assertion row or extract a post-response variable.
- Remember the last Runner setup per target, save/load/delete named presets and export finished runs as JUnit XML, JSON or HTML reports.
- Add file pickers, file chips and file drops for multipart and File/Binary request bodies.
- Add a cookie manager and the official `bru.cookies` script API backed by the collection cookie jar, including `jar()` helpers and `Set-Cookie` visibility in post-response scripts.
- Fix cookie host/port matching, Secure/expires/host-only rules, XML namespace-aware XPath paths, response-field placeholder rows and runner environment/preset error handling.

# v0.1.84

- Edit request, collection and folder Docs directly in the rendered Markdown preview; changes are saved back as Markdown.
- Add PyCharm-style Git shortcuts to the customizable keybindings: Update Project `Ctrl+T`, Push `Ctrl+Shift+K`, Show Commit Window `Alt+0` (macOS `Cmd+0`) and Show Git Window `Alt+9` (macOS `Cmd+9`); Global Search keeps `Ctrl+K` and shortcut labels follow the platform.
- Harden Windows, macOS and Linux path handling and 32-bit arithmetic; center table checkboxes while keeping header borders, drop the sending caption, draw the top window border, and size the Docs toolbar from the active font.

# v0.1.83

- Build and publish release archives for Windows (x86, x64, ARM64), Linux (x86, x64, ARM64), and macOS (Intel x64, Apple Silicon ARM64).

# v0.1.82

- Center checkboxes in parameter tables and related rows.
