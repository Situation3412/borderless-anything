# Borderless Anything: borderless fullscreen and windowed gaming on Windows

Borderless Anything (just "Borderless" once installed) is a free, open-source Windows app that puts games in **borderless fullscreen** or a **borderless window**, on a hotkey or automatically when they start. Alt-tab stays instant, and there's no title bar in the way.

![Borderless settings: a centered 16:9 preset for an ultrawide monitor](docs/images/presets.png)

- **Borderless fullscreen** for games that only offer windowed mode.
- **Remove the title bar and frame** while the window keeps its exact outline. Handy with PowerToys FancyZones and other tiling tools.
- **Play 16:9 games on an ultrawide**: center them at any size or aspect ratio, with the rest of the screen blacked out.
- **Lock the mouse cursor** to the game, so it can't wander onto a second monitor.
- Keep a window **always on top**, or move it to the **next monitor**.
- **App profiles** apply all of this when a game starts.
- Everything is undone when you press the hotkey again or quit.

It works from the outside with ordinary Windows calls. It doesn't inject anything into games.

## Install

Borderless needs 64-bit Windows 10 or 11.

1. Get the latest version from the [Releases page](https://github.com/Situation3412/borderless-anything/releases/latest):
   - `borderless-x.y.z-setup.exe` installs it, with a Start menu entry and an uninstaller. Choose *Install for all users* if you want Borderless to start as administrator with Windows. Otherwise your own account is enough.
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

**"Couldn't change this game."** The game probably runs as administrator. Turn on *General → Run as administrator*. To have that at every sign-in, Borderless must be installed for all users.

**"Won't stay borderless."** Some games put their title bar back every time, including Guild Wars 2 and Diablo IV. Borderless notices, restores the window and stops trying. This can't be fixed from outside the game.

**Something else?** *About → Troubleshoot* records what a game does to its window. Please attach that file when you [open an issue](https://github.com/Situation3412/borderless-anything/issues). It contains the game's window titles, so check it first.

## Questions

### How do I force a game into borderless fullscreen?

Set the game to windowed mode in its video settings, click into it, and press Ctrl+Alt+Shift+F. To make it automatic, add the game on the Apps page.

### How do I play a 16:9 game on a 21:9 or 32:9 ultrawide without stretching?

Use the *Centered 16:9* preset. It sizes the game to fit your monitor's height, centers it, and can black out both sides. Give it a hotkey, or use it in an app profile.

### How do I stop the mouse from leaving the game window?

Turn on *Lock the cursor to the window* in a preset. The cursor is freed whenever you switch to another window.

### Does it work with programs that aren't games?

Yes, with most windows that have a normal title bar.

### Will it get me banned?

Borderless only changes the window from outside, as window managers do. It never touches a game's memory or files. No tool can speak for every anti-cheat system, though, so check a game's rules if you're unsure.

## Alternatives

Borderless is a separate project, not affiliated with any of these. Details are from their own pages in December 2026.

| | Good to know |
|---|---|
| [Borderless Gaming](https://store.steampowered.com/app/388080) | Paid, on Steam, for Windows and Linux. Has profiles and cursor lock too, and can mute games in the background. |
| [DisplayFusion](https://www.displayfusion.com/Features/) | A much broader multi-monitor manager, with free and Pro versions. Choose it if you also want its wider desktop tools. |
| [ihateborders](https://github.com/Z1xus/ihateborders) | Free and open source (GPL-3.0), with a hotkey, automatic rules and a command line. |

Choose Borderless if you want a free, small app that also keeps a window's exact outline, centers games at a set aspect ratio with a black-out, and notices when a game won't cooperate.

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
