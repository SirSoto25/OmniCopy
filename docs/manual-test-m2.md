# M2 manual checklist (Linux + Windows)

M2 adds the sequential queue, task history, restart recovery, global
preferences and the single-instance lock.

## Setup

```bash
cargo run -p omnicopy-gui --release
```

## Checks

- [ ] Add three copy tasks while the first runs. They execute one at a time, in creation order.
- [ ] Press Start again while a task runs: the new task is queued, not rejected.
- [ ] Pause the active task; Resume continues it.
- [ ] Cancel a queued task. It becomes Cancelled and the next task starts.
- [ ] Close the app mid-copy (`SIGTERM`/window close), reopen it: the task is `Paused`, not `Running`.
- [ ] Press Resume: completed files are not copied again; the remaining files finish.
- [ ] `kill -9` may leave an orphan `*.omnicopy.part` (SIGKILL cannot clean up); a normal window close must not. Orphan sweeping is M3.
- [ ] The sidebar lists past tasks. Select one; its file list appears.
- [ ] Delete a finished task. Clear history keeps active/queued tasks.
- [ ] Options tab opens, change threads, hash and history, Save. Create a task and confirm it uses the new defaults.
- [ ] Launch a second instance: it shows "OmniCopy is already running." and does not touch the database.
- [ ] Set history to 1 day, finish a task, move the clock forward (or edit `history_expires_at` in SQLite): the entry disappears on the next start.
- [ ] Kill the app with SIGKILL during a copy: no `Writing` rows after recovery; a normal close pauses the task and leaves the queue intact.
- [ ] No panics, no duplicated task execution, no re-copy of verified files.

## What M2 does not do yet

Conflict dialog/policies, retry failed files, reports, CLI, compact mode,
per-operation Options (buffers, collision policy), reordering queued tasks,
target/status/log tabs. Those are M3–M6.
