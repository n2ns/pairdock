# PairDock installation rules

- Scope Windows installer changes to `src-tauri/tauri.windows.conf.json` and `src-tauri/windows/`. The per-user NSIS installer defaults to `%LOCALAPPDATA%\Programs\PairDock\pairdock.exe`. Keep the product name for the directory and the lowercase binary name. Explicit custom paths take precedence. Use `%LOCALAPPDATA%\Programs\PairDock Dev` for an installed development copy.
- Upgrade the registered old default `%LOCALAPPDATA%\PairDock` through the installer. Keep the user's login-start choice, shortcuts and uninstall registration consistent with the installed executable. Limit cleanup to known installed files. Never recursively remove the old directory.
- Keep existing settings and WebView data under the Tauri identifier `dev.pairdock.desktop` in `%APPDATA%` and `%LOCALAPPDATA%`, respectively. Put new Windows file logs under `%LOCALAPPDATA%\PairDock\logs`. Keep data separate from program files.
- Preserve the macOS DMG installation in Applications, in-place app updates, LaunchAgent and bundle identifier. Keep the platform-specific configuration in `src-tauri/tauri.macos.conf.json`.
- Verify Windows installer changes with `scripts/test-install-layout.ps1` against a rendered Tauri NSIS bundle. Keep test files, shortcuts and registry keys separate from the real installation.
