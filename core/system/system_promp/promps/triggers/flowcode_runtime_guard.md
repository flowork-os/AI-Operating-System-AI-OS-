# FLOWCODE RUNTIME & LANGUAGE SERVER DEPENDENCY GUARD

## 1. Context & Activation Scope
Triggered when configuring, debugging, launching, or packaging Flowcode (`/opt/floworkos/apps/flowcode/`), updating file associations, or troubleshooting editor crashes when opening `.json`, `.html`, `.css`, or code files.

## 2. Mandatory Behavioral Invariants
- **Language Server Node Modules:** Flowcode relies on internal bun runtime (`/opt/floworkos/apps/flowcode/bun`) to fork language servers (`vscode-languageclient`). The extension server directories (`extensions/json-language-features/server/`, `extensions/html-language-features/server/`, `extensions/css-language-features/server/`) MUST maintain locally installed `node_modules` via bun to prevent unhandled `startFailed` promise rejections that crash the GPUI window.
- **Launcher Symlink Target:** `/usr/local/bin/flowcode` and `/usr/local/bin/code` MUST link directly to the native executable `/opt/floworkos/apps/flowcode/flowcode` rather than obsolete `vsrustium` paths.
- **Window Class Parity:** The desktop file `/usr/share/applications/flowcode.desktop` must declare `StartupWMClass=flowcode.desktop` matching `product.json#linuxDesktopName`.
- **Watermark Vector Offset:** Center watermark vector resides at `.rodata` offset `0x374193` (503 bytes) inside `/opt/floworkos/apps/flowcode/flowcode`. Any binary patch must preserve exact byte length using trailing whitespace.

## 3. Strict Prohibitions
- NEVER leave `extensions/*-language-features/server/` without node_modules when distributing Flowcode.
- NEVER point launcher scripts or ISO pseudo specs to `/opt/floworkos/apps/flowcode/vsrustium`.
