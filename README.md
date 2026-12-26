<p align="center">
  <img src="public/icon.svg" width="104" alt="PairDock icon">
</p>

<h1 align="center">PairDock</h1>

<p align="center">
  Pair mice and keyboards to a Logi Bolt receiver and customize supported buttons —<br>
  without Logi Options+.
</p>

<p align="center">
  <a href="https://github.com/n2ns/pairdock/releases/latest"><img src="https://img.shields.io/github/v/release/n2ns/pairdock?style=flat&amp;label=Release&amp;color=007ec6" alt="Release"></a>
  <a href="https://github.com/n2ns/pairdock/releases"><img src="https://img.shields.io/github/downloads/n2ns/pairdock/total?style=flat&amp;label=Downloads&amp;color=2ea44f" alt="Downloads"></a>
  <a href="https://github.com/n2ns/pairdock/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/n2ns/pairdock/ci.yml?branch=main&amp;style=flat&amp;label=CI" alt="CI"></a>
  <a href="https://github.com/n2ns/pairdock/blob/main/LICENSE"><img src="https://img.shields.io/github/license/n2ns/pairdock?style=flat&amp;label=License&amp;color=64748b" alt="License"></a>
  <a href="#-star-history"><img src="https://img.shields.io/github/stars/n2ns/pairdock?style=flat&amp;label=Stars&amp;color=e3b341&amp;logo=github" alt="Stars"></a>
</p>

<p align="center">
  <a href="https://github.com/n2ns/pairdock/releases/latest"><b>Download</b></a> ·
  <a href="docs/user-guide.md">User guide</a> ·
  <a href="PRIVACY.md">Privacy</a> ·
  <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <img src="docs/images/devices-light.png" width="49%" alt="PairDock in light mode">
  <img src="docs/images/devices-dark.png" width="49%" alt="PairDock in dark mode">
</p>

## Why PairDock

Logi Options+ is a large suite with background services, an updater, an account, cloud
features and analytics. If all you need is to pair a mouse or keyboard to your receiver and
remap a couple of buttons, PairDock does that and nothing else:

- **Small** — a ~3 MB Windows setup executable and one tray app.
- **No Logitech software or driver** — it talks to the receiver through the HID driver that
  comes with Windows or macOS.
- **Private** — no account or telemetry. You can disable startup update checks.
  PairDock downloads an update from GitHub only when you choose **Install and restart**. See [PRIVACY.md](PRIVACY.md).
- **Never holds up shutdown** — it answers Windows' shutdown request immediately.

## Features

**Guided pairing.** Put the device into pairing mode, pick it from the list, and follow the
picture: PairDock highlights which mouse button to click next — left, right, and finally
both together — or which digits to type on a keyboard.

<p align="center">
  <img src="docs/images/pair-confirm.png" width="820" alt="Pairing a mouse: the next button to click is highlighted">
</p>

**Button customization.** Pick a button on the top or side view of the mouse and choose what
it does:

| Action | What it does | Needs PairDock running |
|---|---|---|
| Default | The button's original function | No |
| Another button | Performs another button's action, stored on the mouse | Yes, in the tray |
| Shortcut | Sends a key combination such as `Ctrl+C` or `Alt+Left` while held | Yes, in the tray |
| Disabled | The button does nothing | Yes, in the tray |

<p align="center">
  <img src="docs/images/buttons-en.png" width="820" alt="Mapping the back button to a shortcut">
</p>

**Alto Keys K98M.** Select an F4–F12 action or one of the three action keys on the
keyboard diagram to record a shortcut, disable the key or restore its default.
Windows also supports app-specific shortcuts.

<p align="center">
  <img src="docs/images/keyboard-en.png" width="660" alt="K98M demo showing the keyboard diagram and shortcut settings for an action key">
</p>

**And also:** battery level of connected devices, unpairing, cleaning up the old slot a device
leaves behind when it is paired again, light and dark themes, English and Chinese.

⭐ If PairDock helps you pair a device or remap a button, [star PairDock on GitHub](https://github.com/n2ns/pairdock).

## Requirements

- Windows 10 or 11 (64-bit) with the Microsoft Edge WebView2 runtime (included in Windows 11),
  or macOS (tested on macOS 15 Sequoia on an Intel Mac).
- A **Logi Bolt** USB receiver and devices with the Bolt logo.

| | Status |
|---|---|
| Logi Bolt receiver | Supported |
| Logitech Unifying receiver | Detected, not supported yet (planned) |
| Mouse pairing and button settings | Tested with a Logi M650 |
| K98M key settings | Diversion and restoration verified on all 12 keys over Bolt on Windows |
| Keyboard pairing | Implemented, not yet tested on hardware |
| macOS | Pairing, unpairing and button settings tested on an Intel Mac with macOS 15; see [macOS](docs/user-guide.md#macos) for what is not tested yet |
| Linux | Not yet; the code is structured for it |

## Install

1. Download `PairDock_x.y.z_x64-setup.exe` from the
   [latest release](https://github.com/n2ns/pairdock/releases/latest).
2. Run it. The installer is not code-signed yet, so Windows SmartScreen may show
   *"Windows protected your PC"*. Click **More info → Run anyway**.
3. If Logi Options+ is installed, quit it or uninstall it first. Both programs would try to
   handle the same buttons.

On macOS, download `PairDock_x.y.z_aarch64.dmg` (Apple silicon) or `PairDock_x.y.z_x64.dmg`
(Intel), open it and drag PairDock into Applications. The app is not signed with an Apple
Developer ID yet, so the first start needs **Open Anyway**, and sending shortcuts needs the
Accessibility permission; the [user guide](docs/user-guide.md#macos) walks through both.

<p align="center">
  <img src="docs/images/macos.png" width="640" alt="PairDock on macOS">
</p>

Then follow the [user guide](docs/user-guide.md).

## FAQ

**Does it work with other brands?** No. Pairing and button settings use Logitech's own HID++
protocol, which only Logitech receivers and devices understand. For Bluetooth pairing, use the Bluetooth settings in Windows or macOS.

**Do my devices stay paired if I uninstall PairDock?** Yes. Pairings are stored in the
receiver, not on the computer.

**Do shortcuts work when PairDock is closed?** Shortcuts and disabled buttons need PairDock
running in the tray (the menu bar on macOS). Buttons mapped to another button are stored on the mouse, but the
mouse forgets them when it reconnects and PairDock sets them again. Closing the window keeps PairDock in the tray; use **Quit** in the tray menu to
exit, which restores the buttons first.

## Contributing

Bug reports with your device model and a protocol trace help most — see
[CONTRIBUTING.md](CONTRIBUTING.md) for how to record one and how to build PairDock from source.

## More from N2NS Lab

- [HyperHand](https://github.com/n2ns/hyperhand) — Let an AI assistant test Windows software in a Hyper-V virtual machine and restore a checkpoint.

## ⭐ Star History

<a href="https://www.star-history.com/#n2ns/pairdock&amp;Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=n2ns/pairdock&amp;type=Date&amp;theme=dark">
    <img src="https://api.star-history.com/svg?repos=n2ns/pairdock&amp;type=Date" alt="PairDock Star History" width="100%">
  </picture>
</a>

## License

[Apache-2.0](LICENSE). The vendored `crates/hidpp` is 0BSD, see [its notice](crates/hidpp/NOTICE.md).

PairDock is an independent project and is not affiliated with or endorsed by Logitech.
"Logitech", "Logi", "Logi Bolt", "Unifying" and "Logi Options+" are trademarks of Logitech.

---

Built by [N2NS Lab](https://n2ns.com).
