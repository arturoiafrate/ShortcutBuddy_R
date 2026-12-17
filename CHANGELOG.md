# Changelog

## Unreleased

- Add a Windows global-input monitor with a 300 ms Ctrl hold threshold,
  foreground-window capture, cancellation on focus changes, and Ctrl+Shift+F12
  exit.
- Add a Windows Slint overlay with arrow-key navigation, Enter selection, and
  Esc cancellation.
- Send the selected shortcut after the overlay closes and Ctrl is released,
  only while the original window remains foreground.
- Show static Chrome and Notepad shortcut profiles based on the foreground
  executable, with a generic profile for unsupported or unrecognized apps.
