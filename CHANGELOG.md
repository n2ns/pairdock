# Changelog

All notable changes to PairDock are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- The Windows setup executable now installs to `%LOCALAPPDATA%\Programs\PairDock`.
  Upgrades move the old default installation and keep custom locations.

## [0.0.5] - 2026-12-21

### Fixed

- Pairing no longer crashes when a Bolt device sends its name in multiple
  reports. The wizard now shows the full Alto Keys K98M name when both parts arrive.
- Ignore late replies for other receiver slots and check the device identity
  again before removing a pairing in the desktop app.
- Stop searching when the wizard is hidden or the receiver disconnects, and
  let users retry when the receiver stops responding.
- Retry button assignments after a device wakes up, report failed mouse
  button resets, and show more supported side buttons in the mouse diagram.
- Preserve other receiver notification settings, support receivers with only
  a long HID report interface, and show battery levels on percentage-only devices.
- Restore the Windows tray icon if the update installer fails to start.

### Changed

- When multiple Bolt receivers are connected, `pairdock-cli unpair` now requires
  `--receiver <id>`. Use `pairdock-cli list` to find the receiver ID.
- Updated Rust and frontend dependencies.

## [0.0.4] - 2026-12-13

### Added

- Customize the Alto Keys K98M's nine function-row actions and three action keys,
  including per-app shortcuts on Windows.

### Changed

- Mouse settings now use one list for general and app profiles. Both mouse and keyboard
  settings show when changes are saved and whether device reporting was confirmed.

## [0.0.3] - 2026-12-13

### Added

- Windows app shortcuts for the back, forward and middle mouse buttons. Presets switch
  tabs in Chrome and control Mac desktops and Mission Control in Remote Desktop Manager.
  Other apps keep the general button settings.

## [0.0.2] - 2026-10-21

### Added

- macOS support: pairing, unpairing and button settings, a menu bar app without a Dock icon,
  a notice that leads to the Accessibility permission needed for shortcuts, and shortcut presets
  with Mac keys. Releases include `.dmg` files for Apple silicon and Intel Macs and update files
  for both.
- Common shortcuts for switching to the desktop on the left or right (Windows: `Win+Ctrl+Left` /
  `Win+Ctrl+Right`; macOS spaces: `Ctrl+Left` / `Ctrl+Right`), switching windows (`Alt+Tab`,
  `Cmd+Tab`), closing the window (`Alt+F4`, `Cmd+W`), the emoji panel (`Win+Period`,
  `Ctrl+Cmd+Space`), the app's windows on macOS (`Ctrl+Down`) and the previous track.
- `pairdock-cli send <shortcut>` sends a shortcut the way a mapped button does, and
  `scripts/smoke-shortcuts.ps1` checks what every Windows preset does.

### Changed

- A smaller window and interface (85 %) and a narrower sidebar, to fit laptop screens; the mouse
  picture on the button settings page is smaller, leaving more room for the settings.

### Removed

- The Copy, Paste and Undo common shortcuts; they can still be recorded.

## [0.0.1] - 2026-10-21

First public version.

### Added

- Pair and unpair devices on Logi Bolt receivers, with a guided pairing screen that highlights
  the next mouse button to click or the next digit to type.
- Detection of old slots a device leaves behind when it is paired again, with one-click cleanup.
- Button customization for Logitech mice: another button (stored on the device), keyboard
  shortcut or disabled. Settings are re-applied whenever the mouse reconnects.
- Battery level of connected devices.
- Tray app with launch at startup; buttons are restored when quitting.
- Light and dark appearance, English and Chinese interface.
- `pairdock-cli` command-line tool with protocol tracing.
- Update check on GitHub at startup (can be turned off) and in Settings; updates are signed and
  installed only after confirmation.
