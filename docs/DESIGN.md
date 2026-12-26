# How Borderless works

Borderless is a tray app that changes other programs' windows from the outside, using ordinary Win32 calls. It never injects code into a game, because anti-cheat software rightly objects to that.

It isn't a Windows service: services run in Session 0, where they can't see desktop windows or register hotkeys.

## Structure

| Crate | What it holds |
|---|---|
| `crates/core` | The logic: engine, settings, geometry, profiles, command line, startup plan. Win32 sits behind the `WindowApi` trait, with an in-memory fake for tests. |
| `crates/ui` | The Slint settings window and tray menu, and the controller that maps settings to the UI and back. |
| `crates/app` | The Windows program: threads, hotkeys, IPC, notifications, startup entries, update check. |

The code comments often compare Rust idioms to C#, since the project began as a C# developer's way into Rust.

## Threads

```
Main thread (Slint event loop)
  UI, tray, global hotkeys, commands from later launches (WM_COPYDATA)
       │ ToEngine                       ▲ FromEngine
       ▼                                │
Engine thread (its own Win32 message loop)
  every call into a game's window, black-out curtains,
  window-event hooks (foreground changed, window shown), the watcher
```

Calls into another program's window can block if that program hangs. Keeping them on the engine thread means a hung game can't freeze the tray or settings. If the engine crashes, it's restarted and picks its windows back up from `state.json`.

## Making a window borderless

1. Record its styles, position, always-on-top state, visible outline and game area.
2. Remove the title bar and resize frame, then move it to where the preset says.
3. Watch it. If it moves, the restore position moves with it. If the frame comes back, remove it again.
4. If the frame keeps coming back (more than 3 times in 3 seconds by default), restore the window and stop. The game's profile is flagged so it isn't tried again.

A hotkey toggles based on whether *Borderless* changed the window, so a window that was borderless by itself is never given a frame.

## App profiles

A profile applies when a matching window appears, after a short delay. Games often create a bare window first and add the frame or title later, so a window that isn't ready is retried for 15 seconds. A window you restore by hand is left alone until it closes or you turn the profile back on.

## Black-out and cursor lock

The black-out is a plain window of ours placed directly beneath the game, covering its monitor. It and the cursor lock are only active while the game is in front. They are released when you switch away, pause, restore, quit, or the game closes.

## Starting with Windows

Normal startup is an entry in the user's Run key. It's off until the user turns it on. If the entry disappears later, Borderless doesn't quietly write it back: someone may have removed it on purpose. Settings says it's gone and offers to restore it.

## Running as administrator

A normal program can't change an administrator's window, so some games need Borderless elevated. Starting elevated without a prompt at every sign-in takes a Task Scheduler task. If that task ran an exe from, say, Downloads, any program could replace the file and be started as administrator. So the task is only created when Borderless is installed for all users, in Program Files. The portable version can still be restarted as administrator by hand.

## What can't be done

- **Exclusive fullscreen** belongs to the game and can't be changed from outside. Games need to be in windowed mode.
- **Some games undo every change.** We recorded Guild Wars 2 putting its frame back within about 30 ms, however it was removed. Clipping the window with a region left the title bar visible. Resizing its own windowed-fullscreen mode snapped back in about 50 ms. Diablo IV shows the same symptoms.
