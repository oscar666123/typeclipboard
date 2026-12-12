# Type Clipboard

Type Clipboard is a small Windows desktop app that simulates typing clipboard text into a selected external target window. It is useful when an RDP, server, remote console, or locked-down app blocks normal paste.

[中文说明](README.zh-CN.md)

> [!IMPORTANT]
> Extract the entire ZIP archive to a normal folder before launching Type Clipboard. Running `TypeClipboard.exe` directly from an archive viewer can use a temporary extraction directory and cause repeated **Auto loaded** messages, window flicker, or cache and settings conflicts.

## Features

- Loads Windows clipboard text into an editable preview box.
- Automatically refreshes the preview when the Windows clipboard changes.
- Clears the preview when the clipboard no longer contains text.
- Types text one character at a time with `SendInput`.
- Uses Unicode input for normal characters.
- Converts line breaks to real Enter key presses.
- Optional final Enter after typing.
- Configurable start delay and interkey delay.
- Responsive async typing loop with cancellation.
- Emergency stop by button or global hotkey.
- Customizable, persistent global shortcuts for Emergency, Type, and Stop, defaulting to F8, F9, and F10.
- Click a shortcut button and press the new key to change it. F1–F24 and Pause work as single keys; other keys use Ctrl or Alt.
- Optional always-on-top mode, enabled by default.
- Restores the most recently selected external target when **Type** is clicked, then locks the run to that window and its detectable focused control after the start delay.
- Stops when the active window or detectable focused control changes during typing.
- When enabled, saves text sent through the **Type** action to a local Type History with Started, Completed, Stopped, and Failed states.
- Reuses exact duplicate history entries while updating their last-used time and use count.
- Provides a searchable history list with load, type again, copy, pin, and delete actions.
- Supports pausing history, disabling new history recording, and keeping pinned entries during normal clearing.
- Limits unpinned history to a configurable 20–1000 entries; the default is 100.

## Installation

1. Download `TypeClipboard-Portable-vX.Y.Z.zip` from the latest GitHub Release.
2. Right-click the ZIP and select **Extract All**, or extract the complete archive with your preferred archive tool.
3. Open the extracted folder and run `TypeClipboard.exe` from that folder.

Always launch the extracted copy. Archive preview tools may start the EXE from a temporary directory, which can break stable access to the app's cache and settings.

## Usage

1. Confirm that `TypeClipboard.exe` is running from a fully extracted folder.
2. Copy text on the local PC.
3. Open **Type Clipboard**. The preview updates automatically.
4. Place the caret in the target RDP, server, or app field, then click **Type**. The app restores that target automatically. You can also press the global Type shortcut in the target window; the default is F9.
5. The app waits for the configured start delay after restoring the target, then types at the currently focused input position.
6. Press the Emergency shortcut, the Stop shortcut, or click **Stop** to interrupt. The defaults are F8 and F10.
7. Open **History** or press Ctrl+H to reuse previously typed text.

## Controls

The main window keeps the preview, typing controls and delays together. Open **Settings** for always-on-top, global shortcuts and history preferences. On narrower desktops the panel replaces the editor until you press Esc or close the panel.

- **Refresh**: manually reloads text from the Windows clipboard.
- **Type**: restores the most recently selected external target and types after the start delay.
- **Stop**: requests immediate cancellation.
- **Press Enter after typing**: sends Enter after all text is typed.
- **Emergency stop** in Settings: enables the global Emergency stop shortcut.
- **Emergency key**: click the key button, then press a new Emergency shortcut; the default is F8.
- **Start delay (ms)**: time from target restoration to the first typed character.
- **Interkey delay (ms)**: delay after each typed character or line break.
- **Type shortcut**: click the key button, then press a new global Type shortcut; the default is F9.
- **Stop shortcut**: click the key button, then press a new global Stop shortcut; the default is F10.
- **Always on top**: keeps Type Clipboard above other windows while preserving normal minimization.
- **History**: opens or collapses the searchable history panel.
- **Save history (plain text)**: controls whether future Type actions are recorded. Disabled by default for new users; existing explicit settings are preserved.
- **Pause history**: pauses recording for the current app session while keeping existing history available.
- **History limit**: sets the unpinned history limit from 20 to 1000.

Settings migrated from an older release preserve a disabled Type or Stop shortcut. Recording a new key on the corresponding button enables it.

History list actions include **Load to textbox**, **Type again**, **Copy to clipboard**, **Pin / Unpin**, and **Delete**. **Clear unpinned** removes unpinned entries after confirmation. Open **Manage** to clear history or choose **Delete all including pinned**. Both actions ask for confirmation. When recording is off, **History settings** opens the preferences without turning recording on.

Keyboard navigation:

- **Ctrl+H**: opens and focuses Type History.
- Press **Down** in the search field to focus the results. **Enter** loads the selection or the first match from the search field.
- **Ctrl+Enter**: types the selected history item again.
- **Delete**: asks to delete the selected history item.
- **Escape**: closes History or Settings.
- **Escape while changing a shortcut**: cancels the shortcut change.

The three custom shortcuts, Emergency enablement, always-on-top, history enablement, and history limit settings are stored in `%LOCALAPPDATA%\TypeClipboard\settings.json`.

Type History is stored in `%APPDATA%\TypeClipboard\type-history.json`. History recording uses only the app's **Type** action; clipboard auto-refresh does not create history entries. The history file contains typed text in plain JSON, so use **Pause history**, disable **Save history (plain text)**, or delete sensitive entries when working with passwords, API keys, tokens, or private commands.

## Repeated Auto Loaded Messages or Flicker

Repeated **Auto loaded** messages, rapid status updates, or visible window flicker can occur when the EXE is launched directly from inside the ZIP archive.

1. Close every running Type Clipboard instance.
2. Extract the complete ZIP to a permanent folder such as `C:\Tools\TypeClipboard`.
3. Launch `TypeClipboard.exe` from the extracted folder.
4. Keep future updates in their own fully extracted folders.

## Build From Source

The default implementation uses Rust and native Win32 controls. The portable EXE runs independently. Building requires Windows, Rust 1.88 or newer, the x64 MSVC C++ build tools, and the Windows SDK.

```powershell
cargo run --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\packaging\build-release.ps1
```

The script reads the version from Cargo.toml and produces a Windows x64 ZIP containing TypeClipboard.exe. Use `-Version 0.5.1` to override the ZIP and EXE version. Settings, history files, and the per-user instance lock stay compatible with earlier C# releases.

With Type Clipboard closed, run `.\tests\package-smoke.ps1 -Zip .\artifacts\TypeClipboard-Portable-v0.5.1.zip` to check the packaged EXE with a temporary profile. Add `-TestTyping` on an interactive Windows desktop to verify received Unicode text and US scan codes in a dedicated text box. Use an English (US) layout, turn off Caps Lock, and release modifier keys for this test.

## Known Runtime Boundaries

- Running directly from a ZIP archive or archive preview window is unsupported because temporary extraction can cause cache, settings, and repeated clipboard-status conflicts.
- Apps running as administrator may require Type Clipboard to run with the same integrity level.
- Some remote consoles and specialized apps may handle synthetic input differently.
- Stop cancellation is checked before each character and after each delay. A key event already sent to Windows cannot be recalled.
- The app restores and locks the target before typing. Changing to another local window or detectable focused control stops the run.
- A global shortcut may be unavailable when another app already registered it; Type Clipboard reports this in the status bar.
- Pinned history entries are excluded from automatic limit cleanup and normal **Clear unpinned** operations.
- A corrupted history file is renamed to `type-history-corrupted-<UUID>.json`, and the app continues with an empty history.

The app runs as a single instance per user. Closing waits for pending history saves; a save failure keeps the window open and displays the error.

## RDP / Citrix input troubleshooting

If F9 has no effect, click **Type** in the local app. Remote clients can route function keys into the remote session. Watch the local status bar to confirm that typing starts.

If typing starts but the remote field stays empty, enable **RDP / Citrix mode**. This sends English (US) keyboard scan codes, waits at least 1.5 seconds before typing, and uses at least 50 ms between characters. Set the remote keyboard to English (US), use direct English input, and turn Caps Lock off on both computers. Release Ctrl, Alt, Shift and Windows keys. Keep the intended target field selected.

Remote mode supports printable ASCII plus Enter and Tab. Tab acts as a physical Tab key and may change focus; the existing target-field guard then stops typing. Unsupported text is rejected before sending any characters. Use Unicode mode for Chinese and other Unicode text; successful forwarding depends on the remote client and server configuration.

“Input sent” confirms local event submission. Verify the remote text before submitting it; clear **Press Enter after typing** while diagnosing. If Windows rejects injection, check the target application's privilege level and your administrator's input policies. This mode respects those restrictions. Keyboard layout and Caps Lock state inside a remote session require manual verification.
