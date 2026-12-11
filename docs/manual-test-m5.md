# M5 manual checklist (Linux + Windows)

M5 adds atomic no-replace renames, multi-target copy/move, on-finish actions,
favorites and the Target/Status/Log tabs.

## Multi-target

- [ ] Copy one source into two targets with Verify on: both targets contain the files and both rows show verified hashes.
- [ ] Make one target unwritable: the task ends "Done with errors", the good target is complete, the file is `Partial`.
- [ ] Move into two targets: the source is deleted only after both targets verified.
- [ ] Move with one failing target: the source stays.
- [ ] Concurrent overwrite: run a shell loop creating `name` while a Keep-both copy runs; verify never overwrites the existing file.

## On finish

- [ ] Set On finish: close app; finish a task; the window closes.
- [ ] Set On finish: shutdown in a VM; the VM powers off after the task.
- [ ] Set On finish while a second task is queued: the action waits.
- [ ] A task with errors does not trigger shutdown.

## Favorites and tabs

- [ ] Target tab lists recents (newest first, max 20) and favorites.
- [ ] Add the current target to favorites, use it in a new task, then remove it.
- [ ] Status tab shows transferred/total, files done, skipped, failed, speed and ETA.
- [ ] Log tab shows the speed sparkline and the latest error text.
- [ ] No panics switching tabs with no task selected.

## Not in M5

Ignore lists, clone/rescan, compact mode polish, the Explorer shell extension,
tray icon, localization.
