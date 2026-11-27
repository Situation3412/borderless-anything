#Requires AutoHotkey v2.0
#SingleInstance Force

; Ctrl+Alt+F toggles the active window between normal and borderless.
; Borderless keeps the window's original on-screen footprint: the game area
; grows to fill the space the title bar and borders used to occupy.
; Pressing it again restores the exact original style, size and position.
;
; While a window is borderless, the script watches it: if the game briefly puts
; its title bar back (e.g. after a resolution change), it's stripped again; if
; the window is moved (Win+arrows, FancyZones), the new spot is remembered.
;
; Some games (e.g. Guild Wars 2, Diablo IV) re-add their frame instantly every
; time. Those can't be made borderless from outside; the script detects that,
; puts the window back to normal and says so.
;
; Exiting the script from its tray icon restores every borderless window.
; Reloading it does not: they stay borderless and are picked back up.

; Set this to true to keep Windows 11 rounded corners on the borderless window
global KeepRoundedCorners := true

; How often (ms) to check borderless windows for a returning title bar
global WatchInterval := 100

; If a game re-adds its frame more than this many times within GiveUpWindow ms,
; it's fighting back: restore the window instead of flickering
global GiveUpCount  := 3
global GiveUpWindow := 3000

; Original state of each window we've made borderless, keyed by HWND.
; Mirrored to a file so a reload of this script can still restore them.
global OriginalStates := Map()
global StateFile := A_Temp "\RemoveTitleBar.state.ini"

global WS_CAPTION    := 0xC00000   ; title bar + thin border
global WS_THICKFRAME := 0x040000   ; resize border
; WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE
global WS_EX_EDGES   := 0x020301
global STATE_KEYS    := ["X", "Y", "W", "H", "Style", "ExStyle"
                       , "FX", "FY", "FW", "FH"]

SetDpiAwareness()
LoadSavedStates()
OnExit(RestoreAllOnExit)

^!f::
{
    ; Debounce: prevent rapid toggling from causing DWM race conditions
    static lastRun := 0
    if (A_TickCount - lastRun < 300)
        return
    lastRun := A_TickCount

    SetDpiAwareness()

    try hwnd := WinGetID("A")
    catch
        return

    PruneClosedWindows()

    ; Toggle based on whether *we* changed this window, not on its current
    ; style, so windows that were already borderless are never given a frame
    if (state := GetSavedState(hwnd))
        RestoreWindow(hwnd, state)
    else if (WinGetStyle(hwnd) & WS_CAPTION)
        MakeBorderless(hwnd)
}

MakeBorderless(hwnd)
{
    ; Ignore maximized (1) or minimized (-1) windows
    if (WinGetMinMax(hwnd) != 0)
        return

    style   := WinGetStyle(hwnd)
    exStyle := WinGetExStyle(hwnd)
    WinGetPos(&X, &Y, &W, &H, hwnd)

    ; The footprint to keep: the window's visible outline (excludes the
    ; invisible resize borders that GetWindowRect includes on Win10/11)
    if !GetVisibleBounds(hwnd, &FX, &FY, &FW, &FH) {
        ; Fallback approximation: client area sides/bottom, title bar top
        WinGetClientPos(&CX, &CY, &CW, &CH, hwnd)
        FX := CX, FY := Y, FW := CW, FH := (CY + CH) - Y
    }

    state := {X: X, Y: Y, W: W, H: H, Style: style, ExStyle: exStyle
        , FX: FX, FY: FY, FW: FW, FH: FH, Exe: WinGetProcessName(hwnd)}
    SaveState(hwnd, state)

    if !ApplyBorderless(hwnd, state) {
        ; Usually an elevated window that a non-elevated script can't touch
        try {
            WinSetStyle(style, hwnd)
            WinSetExStyle(exStyle, hwnd)
            RefreshFrame(hwnd)
        }
        ForgetState(hwnd)
        Notify("Couldn't modify this window.`nIf it runs as administrator, run this script as administrator too.")
        return
    }

    StartWatching()
}

; Strip the frame and fit the window to its saved footprint.
; Starts from the window's *current* styles so anything the game changed
; meanwhile (other than the frame) is left as the game wants it.
ApplyBorderless(hwnd, state)
{
    try {
        WinSetStyle(WinGetStyle(hwnd) & ~(WS_CAPTION | WS_THICKFRAME), hwnd)
        WinSetExStyle(WinGetExStyle(hwnd) & ~WS_EX_EDGES, hwnd)
        RefreshFrame(hwnd)
        WinMove(state.FX, state.FY, state.FW, state.FH, hwnd)
    } catch {
        return false
    }
    if KeepRoundedCorners
        SetCornerPreference(hwnd, 2)   ; DWMWCP_ROUND
    return true
}

RestoreWindow(hwnd, state)
{
    ; If it got maximized/minimized while borderless, un-maximize first
    if (WinGetMinMax(hwnd) != 0)
        WinRestore(hwnd)

    try {
        WinSetStyle(state.Style, hwnd)
        WinSetExStyle(state.ExStyle, hwnd)
        RefreshFrame(hwnd)
        WinMove(state.X, state.Y, state.W, state.H, hwnd)
    } catch {
        Notify("Couldn't restore this window.")
        return
    }

    if KeepRoundedCorners
        SetCornerPreference(hwnd, 0)   ; DWMWCP_DEFAULT

    ForgetState(hwnd)
}

; ---- Watcher: re-strip the frame if a game puts it back

StartWatching() => SetTimer(WatchBorderless, WatchInterval)

WatchBorderless()
{
    SetDpiAwareness()
    PruneClosedWindows()

    if (OriginalStates.Count = 0) {
        SetTimer(WatchBorderless, 0)   ; nothing left to watch
        return
    }

    giveUp := []
    for hwnd, state in OriginalStates {
        ; Leave it alone while minimized/maximized (or in exclusive fullscreen,
        ; where games drop their own frame anyway)
        try {
            if (WinGetMinMax(hwnd) != 0)
                continue
            if !(WinGetStyle(hwnd) & (WS_CAPTION | WS_THICKFRAME)) {
                TrackMove(hwnd, state)
                continue
            }
        } catch {
            continue
        }

        ; The frame came back: note when, and give up if the game keeps fighting
        if !state.HasOwnProp("Reapplied")
            state.Reapplied := []
        now := A_TickCount
        while (state.Reapplied.Length && now - state.Reapplied[1] > GiveUpWindow)
            state.Reapplied.RemoveAt(1)
        state.Reapplied.Push(now)
        if (state.Reapplied.Length > GiveUpCount) {
            giveUp.Push(hwnd)
            continue
        }

        ApplyBorderless(hwnd, state)
    }

    ; Games that fight back: put them back to normal rather than leave them
    ; half-modified (restoring removes them from OriginalStates, so it's done
    ; outside the loop above)
    for hwnd in giveUp {
        RestoreWindow(hwnd, OriginalStates[hwnd])
        Notify("This game won't stay borderless: it puts its title bar back every time.`nRestored it to normal.")
    }
}

; A borderless window was moved or resized (Win+arrows, FancyZones, the game
; itself): adopt the new spot as its footprint, and shift the saved original
; window by the same amount so restoring puts the frame around where it is now
TrackMove(hwnd, state)
{
    WinGetPos(&X, &Y, &W, &H, hwnd)   ; no frame, so this is the visible outline
    if (X = state.FX && Y = state.FY && W = state.FW && H = state.FH)
        return
    state.X += X - state.FX, state.W += W - state.FW
    state.Y += Y - state.FY, state.H += H - state.FH
    state.FX := X, state.FY := Y, state.FW := W, state.FH := H
    SaveState(hwnd, state)
}

; Exiting from the tray (or an error) restores every borderless window, so
; nothing is left stuck without a frame. Reloads keep them borderless.
RestoreAllOnExit(reason, *)
{
    if (reason != "Menu" && reason != "Exit" && reason != "Error")
        return
    SetDpiAwareness()
    hwnds := []
    for hwnd in OriginalStates
        hwnds.Push(hwnd)
    for hwnd in hwnds
        if DllCall("IsWindow", "Ptr", hwnd)
            RestoreWindow(hwnd, OriginalStates[hwnd])
}

; Make Windows recalculate the frame after a style change, without repainting
; (the WinMove that follows triggers the clean repaint).
; SWP_FRAMECHANGED | NOACTIVATE | NOREDRAW | NOZORDER | NOMOVE | NOSIZE = 0x3F
RefreshFrame(hwnd)
{
    DllCall("SetWindowPos", "Ptr", hwnd, "Ptr", 0, "Int", 0, "Int", 0
        , "Int", 0, "Int", 0, "UInt", 0x3F)
}

; Per-monitor DPI awareness (v2, falling back to v1) so coordinates are
; real pixels on every monitor and don't drift from rounding
SetDpiAwareness()
{
    try {
        if !DllCall("SetThreadDpiAwarenessContext", "Ptr", -4, "Ptr")
            DllCall("SetThreadDpiAwarenessContext", "Ptr", -3, "Ptr")
    }
}

; DWMWA_EXTENDED_FRAME_BOUNDS (9): the window's visible outline on screen
GetVisibleBounds(hwnd, &X, &Y, &W, &H)
{
    rect := Buffer(16, 0)
    try hr := DllCall("dwmapi\DwmGetWindowAttribute", "Ptr", hwnd, "UInt", 9
        , "Ptr", rect, "UInt", 16)
    catch
        return false
    if (hr != 0)
        return false
    X := NumGet(rect, 0, "Int"), Y := NumGet(rect, 4, "Int")
    W := NumGet(rect, 8, "Int") - X, H := NumGet(rect, 12, "Int") - Y
    return (W > 0 && H > 0)
}

; DWMWA_WINDOW_CORNER_PREFERENCE (33); no-op on Windows 10
SetCornerPreference(hwnd, pref)
{
    try DllCall("dwmapi\DwmSetWindowAttribute", "Ptr", hwnd, "UInt", 33
        , "Int*", pref, "UInt", 4)
}

; ---- State storage (memory + file, so a script reload doesn't strand windows)

SectionName(hwnd) => Format("{:#x}", hwnd)

SaveState(hwnd, state)
{
    OriginalStates[hwnd] := state
    section := SectionName(hwnd)
    for key in STATE_KEYS
        IniWrite(state.%key%, StateFile, section, key)
    IniWrite(state.Exe, StateFile, section, "Exe")
}

GetSavedState(hwnd)
{
    if OriginalStates.Has(hwnd)
        return OriginalStates[hwnd]

    section := SectionName(hwnd)
    try {
        exe := IniRead(StateFile, section, "Exe")
        ; HWNDs get reused; ignore entries that belong to a different program
        if (exe != WinGetProcessName(hwnd)) {
            ForgetState(hwnd)
            return ""
        }
        state := {Exe: exe}
        for key in STATE_KEYS
            state.%key% := Integer(IniRead(StateFile, section, key))
        OriginalStates[hwnd] := state
        return state
    } catch {
        ; Missing or outdated entry (e.g. from an older version of this script)
        ForgetState(hwnd)
    }
    return ""
}

; On startup, pick back up any windows left borderless before a reload
LoadSavedStates()
{
    PruneClosedWindows()
    try {
        for section in StrSplit(IniRead(StateFile), "`n")
            if (section != "")
                GetSavedState(Integer(section))
    }
    if (OriginalStates.Count > 0)
        StartWatching()
}

ForgetState(hwnd)
{
    if OriginalStates.Has(hwnd)
        OriginalStates.Delete(hwnd)
    try IniDelete(StateFile, SectionName(hwnd))
}

; Drop saved state for windows that no longer exist
PruneClosedWindows()
{
    stale := []
    for hwnd in OriginalStates
        if !DllCall("IsWindow", "Ptr", hwnd)
            stale.Push(hwnd)
    try {
        for section in StrSplit(IniRead(StateFile), "`n")
            if (section != "") && !DllCall("IsWindow", "Ptr", Integer(section))
                stale.Push(Integer(section))
    }
    for hwnd in stale
        ForgetState(hwnd)
}

Notify(msg)
{
    ToolTip(msg)
    SetTimer(() => ToolTip(), -4000)
}
