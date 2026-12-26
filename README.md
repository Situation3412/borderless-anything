# Borderless

A small Windows tray app that makes game windows borderless, on a hotkey or automatically.

![The Presets page](docs/images/presets.png)

- **Remove the title bar and frame** while the window keeps its exact outline. Handy with FancyZones and other tiling tools.
- **Borderless fullscreen** for games that only offer windowed mode.
- **Centered at any size or aspect ratio**, with the rest of the screen blacked out. Made for ultrawides.
- **Lock the cursor** to the game, keep a window **on top**, or move it to the **next monitor**.
- **App profiles** apply all of this when a game starts.
- Everything is undone when you press the hotkey again or quit.

It works from the outside with ordinary Windows calls. It doesn't inject anything into games.

## Install

Borderless needs 64-bit Windows 10 or 11.

1. Get the latest version from the [Releases page](https://github.com/Situation3412/borderless/releases/latest):
   - `borderless-x.y.z-setup.exe` installs it for your account, with a Start menu entry and an uninstaller.
   - `borderless-x.y.z-windows-x64.zip` is portable: unzip it anywhere and run `borderless.exe`.
2. **Windows may say it "protected your PC".** The app isn't code-signed, so SmartScreen doesn't recognize it. Choose **More info**, then **Run anyway**.

To check your download first, compare its hash with `SHA256SUMS.txt` on the release page:

```powershell
Get-FileHash .\borderless-x.y.z-setup.exe
```

## Use

Set your game to **windowed** mode, click into it, and press a hotkey:

| Hotkey | Action |
|---|---|
| Ctrl+Alt+F | Borderless, keeping the window's outline |
| Ctrl+Alt+Shift+F | Borderless fullscreen |
| Ctrl+Alt+R | Restore all borderless windows |

Press the same hotkey again to put the window back.

Borderless lives in the notification area. **Left-click** the icon for Settings, or **right-click** it to restore windows, pause or exit. In Settings you can change the hotkeys, make your own presets, and add app profiles.

![An app profile](docs/images/apps.png)

## Troubleshooting

**Nothing happens when I press the hotkey.** A notification says why. The usual reasons:
- The game is in exclusive fullscreen. Switch it to windowed mode.
- The window is maximized. Un-maximize it, or turn off *Behavior → Ignore maximized windows*.
- Another app uses the same hotkey. Pick a different one on the Hotkeys page.

**"Couldn't change this game."** The game probably runs as administrator. Turn on *General → Run as administrator*.

**"Won't stay borderless."** Some games put their title bar back every time, including Guild Wars 2 and Diablo IV. Borderless notices, restores the window and stops trying. This can't be fixed from outside the game.

**Something else?** *About → Troubleshoot* records what a game does to its window. Please attach that file when you [open an issue](https://github.com/Situation3412/borderless/issues). It contains the game's window titles, so check it first.

## Command line

A second launch passes its command to the running one, which suits shortcuts, scripts and Stream Decks:

```
borderless.exe --settings
borderless.exe --quit
borderless.exe --action <action> [--window <handle>]
```

Actions are `preset:<name or id>`, `restore-all`, `topmost`, `next-monitor`, `cursor-lock`, `save-profile` and `pause`. Without `--window`, they apply to the window in front.

## Privacy and files

Borderless collects nothing. It only goes online to ask GitHub for the latest version, when you press *Check now* or turn on automatic checks.

| Path | Contents |
|---|---|
| `%APPDATA%\Borderless\settings.json` | Your presets, hotkeys, profiles and options |
| `%LOCALAPPDATA%\Borderless\state.json` | Windows that are borderless right now, so a crash can't strand them |
| `%LOCALAPPDATA%\Borderless\logs` | The last 14 daily logs, plus your recordings |

Uninstalling leaves these behind. Delete the two `Borderless` folders to remove everything.

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers building and testing, and [docs/DESIGN.md](docs/DESIGN.md) explains how it works.

## License

[MIT](LICENSE). The interface is made with [Slint](https://slint.dev), used under its royalty-free license. Each download includes the licenses of the other libraries.
