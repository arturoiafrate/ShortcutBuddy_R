# Changelog

## Unreleased

- Add a Windows global-input monitor with a 300 ms Ctrl hold threshold,
  foreground-window capture, and cancellation on focus changes.
- Add a Windows Slint overlay with arrow-key navigation, Enter selection, and
  Esc cancellation.
- Send the selected shortcut after the overlay closes and Ctrl is released,
  only while the original window remains foreground.
- Show static Chrome and Notepad shortcut profiles based on the foreground
  executable, with a generic profile for unsupported or unrecognized apps.
- Add a Windows tray menu to pause, resume, or exit the input monitor.
  Ctrl+Shift+F12 pauses the monitor without closing the app.
- Add profile-scoped, case-insensitive overlay search, activated with Space.
