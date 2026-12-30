# Changelog

What changed for you in each version of Quayra, the newest first.

## 0.4.0 (2026-12-30)

### New

- **Update with one click.** The new About page in Quayra settings looks for a newer version, downloads it,
  checks it against the SHA-256 on GitHub, and installs it. Your settings stay.
- **A daily look for updates.** Off by default, because Quayra works offline. Turn it on to get a
  notification when there is a new version.
- **About page.** Also what is new, the documentation, reporting a problem, donations, and the licenses.

### Good to know

- Version 0.3.0 and older cannot update themselves. Download this version by hand once.

## 0.3.0 (2026-12-30)

### New

- **A new settings window.** Icons without tiles, larger titles, and more room. A click anywhere on a row turns its
  switch.
- **Find a setting.** The search in the sidebar opens the right page and marks the setting there.
- **Previews that keep up.** The Dock and the top bar stay in view while you scroll, and follow a slider
  while you drag it.

## 0.2.0 (2026-12-30)

### New

- **Notifications on Dock icons.** A red number counts what arrived since you last used the app. A red dot
  means that one of its windows asks for attention.
- **Find open windows.** Type a word from the title or the name of the app in the launcher or in Start, and
  press Enter to switch to it.
- **Drop files on the Dock.** An app in the Dock opens the files you drop on its icon.
- **Volume of each app.** The arrow next to the volume now also lists the apps that play sound.
- **Your taskbar moves along.** On the first start, the Dock takes over the apps pinned to the Windows
  taskbar, in the same order.
- **Ready for Ramadan.** The calendar shows the Islamic date, and imsak comes first during Ramadan.
- **Prayer reminders.** A notification of Windows when a prayer begins, also while the bar is hidden. Off by
  default.
- **Public holidays in Indonesia.** The 18 holidays and 8 joint leave days of 2027, in red and with their
  names. Off by default.
- **Power menu in Start.** Lock, sleep, restart, shut down, and sign out without leaving Start.

### Fixed

- Start stayed away at times when the Windows Start had opened at the same moment. Quayra now waits until
  that one is gone, and another window that takes the focus meanwhile no longer closes Start.
- New notifications reached the panel late, at times only after half a minute. They now arrive within two
  seconds.
- **Clear all** at times left notifications in the panel or brought them back.
- Notifications no longer disappear from the panel when Windows fails to answer once.

### Good to know

- The holidays and the Islamic calendar are those of the Indonesian government for 2027. If it starts a
  month on another day, set `hijri_shift` in `config.toml`.
- Files dropped on a folder in the Dock, on Downloads, or on the Recycle Bin are ignored.

## 0.1.0 (2026-12-28)

The first release: a Dock, a top bar, Start, and a launcher for Windows 10 and 11.
