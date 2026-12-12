# Privacy

[简体中文](PRIVACY.zh-CN.md)

PairDock is a local tool. It has no account, no telemetry, no crash reporting and no
advertising. The only thing it connects to is GitHub, to check for updates, and you can turn
that off.

## Network

PairDock connects to the internet for one purpose: checking for a newer version on GitHub.

- **When**: once each time PairDock starts, unless *Check for updates at startup* is off in
  Settings, and whenever you click *Check for updates*.
- **What is requested**: the file
  `https://github.com/n2ns/pairdock/releases/latest/download/latest.json`, which lists the
  latest version. GitHub serves it from its own download servers. The request contains no
  information about you, your devices or your settings; like any web request it reveals your
  IP address, and it identifies itself as `tauri-plugin-updater/<version>` (the version of the
update component).
- **Downloading an update**: only after you click *Install and restart*. PairDock downloads
  the installer from the same GitHub release and checks its signature before running it.

The *Source code on GitHub* link and the *Star on GitHub* button in Settings open the
repository page in your web browser; PairDock itself sends nothing.

GitHub's handling of these requests is covered by the
[GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).
With update checks at startup turned off, PairDock makes no network requests unless you click
*Check for updates*.

Its interface is bundled with the program and runs in Microsoft Edge WebView2 on Windows and in
the system's WebKit on macOS, neither of which PairDock asks to load anything from the
internet.

Two parts of Windows that PairDock relies on are maintained by Microsoft under Microsoft's own
terms:

- **WebView2** keeps itself up to date through Microsoft's update service, independently of
  PairDock.
- The **installer** downloads the WebView2 runtime from Microsoft only if it is missing. It is
  part of Windows 11 and most up-to-date Windows 10 installations.

## What PairDock accesses

- **Logitech receivers**, through the HID driver built into Windows or macOS. PairDock reads the names,
  model IDs, serial numbers, battery levels and button capabilities of the devices paired to
  them, and sends the commands to pair, unpair and configure them.
- **Your mouse buttons**, only those you set to *Shortcut*, *Disabled* or an app shortcut. The mouse then reports
  presses of those buttons to PairDock instead of to Windows. PairDock does not see mouse
  movement or any other button.
- **Foreground app on Windows**. PairDock checks the foreground process path locally when
  you press a mouse button with an app shortcut. While a K98M with app shortcuts is connected,
  it also listens for foreground window changes and periodically checks the current app to
  restore native key behavior. It matches the filename without saving paths or usage history.
- **Your keyboard**. PairDock receives events for K98M function and action keys it takes
  over. While recording a shortcut it reads the key combination in the recorder. It does
  not log normal typing. Sending configured shortcuts on macOS requires Accessibility
  permission in System Settings.

## What PairDock stores

Everything stays on your computer:

| What | Where |
|---|---|
| Button settings: device model IDs, actions and configured executable names | `%APPDATA%\dev.pairdock.desktop\config.json` |
| Language, appearance and the update check setting | `%LOCALAPPDATA%\dev.pairdock.desktop` (WebView2 data) |
| The startup entry, if *Launch at startup* is on | `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`, value `PairDock` |

On macOS:

| What | Where |
|---|---|
| Button settings | `~/Library/Application Support/dev.pairdock.desktop/config.json` |
| Language, appearance and the update check setting | `~/Library/WebKit/dev.pairdock.desktop` and `~/Library/Caches/dev.pairdock.desktop` (WebKit data) |
| The startup entry, if *Launch at startup* is on | `~/Library/LaunchAgents/PairDock.plist` |
| The Accessibility permission, once you grant it | macOS's own privacy settings (System Settings → Privacy & Security → Accessibility) |

PairDock writes no log files. Device serial numbers are shown, not stored.

## Protocol traces

The command-line tool (`pairdock-cli --trace <file>`) can record every message exchanged with
the receiver, for troubleshooting. This file is only written when you ask for it, and only
where you choose. It contains device addresses, serial numbers and, while pairing, the pairing
code, so review it before attaching it to a bug report.

## Removing your data

Uninstall PairDock and delete the two folders listed above. Turning off *Launch at startup*
before uninstalling removes the startup entry. On macOS, delete the folders listed for macOS and
remove PairDock from **System Settings → Privacy & Security → Accessibility**.

## Changes

If PairDock ever needs network access for anything else, this document will say so before the
release that adds it, and the change will be listed in the [changelog](CHANGELOG.md).

Questions: [open an issue](https://github.com/n2ns/pairdock/issues).
