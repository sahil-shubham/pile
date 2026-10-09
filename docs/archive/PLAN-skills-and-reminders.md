# pile skills + reminders: M5 make it mine, M6 reminders and routines

Status: **Plan, rev 2 (2026-10-08).** Part of `PLAN-roadmap.md`. Skill format from Delta and fx
(`docs/research/delta.md` §4, `docs/research/fx-paperoll-acp.md` §A); platform facts from
`docs/research/gpui-kit.md` §3 and `docs/research/awesome-gpui.md` §2.2; reminder UX from Mexit
(`docs/research/mexit-sputlit.md` §4); what the old pile planned and never built from
`docs/research/old-pile-and-openrouter.md` §1.4.

The old app planned cron and reminders through a second Hermes process and never shipped them. Here they are a
file, a timer and a notification inside the one process.

---

## M5: skills and personal rules

### Format

A skill is a folder with `SKILL.md`: YAML frontmatter + markdown body, optional supporting files
(`references/`, templates). Same convention as Claude Code, Codex, fx and Delta, so skills move between tools.

```markdown
---
name: weekly-review            # lowercase-hyphen, unique by name
description: Summarise the notes I touched this week and list open loops. Use when asked for a weekly review.
user-invocable: true           # shows in / menu (default true)
disable-model-invocation: false # if true, never listed to the model; only /weekly-review runs it
metadata:
  pile:
    tools: [read_file, search, list_dir, propose_file]   # optional narrowing; never widening
---
Steps…
```

`metadata.pile.tools` can only narrow the tool set for the turn the skill runs in; permissions (§6 of the agent
plan) still apply.

### Where skills come from (highest precedence first; same name → higher wins)

| Root | Trust |
|---|---|
| Project: nearest `.agents/skills/` walking up from a referenced file, stopping at the git root or `$HOME` | **Ask once per root** ("This folder has 3 skills. Load them?"), remembered in settings. Delta auto-loads repo content with no trust prompt (`delta.md` §4); a cloned repo shouldn't be able to instruct your agent silently |
| `~/Pile/skills/` | trusted (yours) |
| `~/.agents/skills/` | trusted (portable personal skills) |
| Extra roots from settings (e.g. `~/.claude/skills`) | trusted, off by default |
| Built-in (compiled into the binary) | trusted, read-only |

Built-ins are not seeded to disk. "Customize" copies one into `~/Pile/skills/<name>/`, which then overrides it by
name. This avoids the old app's hash-manifest seeding and sync (SK-P0) entirely: there is nothing on disk to drift.

Starter built-ins: the selection verbs `explain`, `summarize`, `continue`, `actionable` (Mexit's AI popover set,
`mexit-sputlit.md` §2 AI), `make-skill` (turns the current thread's procedure into a skill proposal),
`weekly-review`, `reminders` (how to phrase and confirm reminders).

### Use

- **User invocation**: `/name args` in the composer or ⌘K with `/`. The body is attached to that message.
- **Model invocation**: the system prompt lists `name: description` for model-invocable skills; the model calls
  `skill_read(name)` to load the body (progressive disclosure, keeps context small). The tool card shows which
  skill was loaded.
- Broken skill (bad YAML, missing name) shows in the skills view with path and error, and blocks a `/name` send
  with that error instead of failing silently (Delta does the same, `delta.md` §4).

### Manage

- ⌘K → "Skills": list with root, enabled, invocation flags, last used. Enter opens `SKILL.md` in the editor (it's a
  file, edit it like a note). Toggle enable (stored in settings, not in the file).
- "New skill": template into `~/Pile/skills/<name>/SKILL.md`.
- Agent-authored skills: "turn this into a skill" → `propose_file` into `~/Pile/skills/…` → normal review. The agent
  can't write a skill you haven't accepted.
- `notify` watches all roots; changes apply on the next send.

### Personal rules (`AGENTS.md`)

- `~/Pile/AGENTS.md` is always in context. This is pile's only memory: no hidden store. "Remember that I prefer
  metric" → the agent proposes an edit to `AGENTS.md`, you accept or reject the hunk.
- Project rules (`AGENTS.md`, `CLAUDE.md` at the git root of a referenced file) load under the same per-root trust
  prompt as project skills.

### Tests

Precedence and override by name across roots; trust prompt gate (untrusted project root contributes nothing to the
request); `disable-model-invocation` keeps a skill out of the index; `metadata.pile.tools` narrows but can't widen;
broken frontmatter reports path + error.

---

## M6: reminders and routines

### Data

`~/Pile/reminders.json`, app is the only writer (atomic rewrite), watched so a hand edit is picked up and
validated. Visible in the vault on purpose: it's yours.

```jsonc
{
  "v": 1,
  "reminders": [{
    "id": "01J…",
    "text": "Call the bank",
    "at": "2026-10-09T09:00:00[Asia/Kolkata]",   // jiff Zoned: civil time + IANA zone
    "repeat": null,                                 // or {"every":"day"|"weekday"|"week"|"month", "interval":1}
    "links": {"thread": "01J…", "file": "/Users/…/note.md"},
    "created_by": {"thread": "01J…"},               // or "user"
    "run": null,                                    // routine: {"prompt": "…", "skill": "weekly-review", "max_cost_usd": 0.25}
    "state": "pending",                             // pending | done | dismissed
    "snoozed_until": null,
    "last_fired": null
  }]
}
```

- Time: `jiff` for zone-aware arithmetic, so DST and month ends are correct. Repeats are civil-time ("09:00 on
  weekdays in my zone"); one-shots fire at the stored instant.
- Repeat set is deliberately small (day, weekday, week, month + interval). Cron/RRULE only if real use asks for it.

### Creating

Parsing is local and works without any model endpoint (Mexit's `getTimeInText` behaviour, `mexit-sputlit.md` §4):
- **Anywhere text is typed**: `/remind call the bank thu` in a note (the `/` combobox shows the parsed time live as
  you type, as Mexit's slash command did), or "Remind: …" in the bar. A local parser pulls out the time phrase and
  the rest becomes the title. A bare day name or "tomorrow" means 09:00. On Enter, if both title and time parse,
  the `/remind …` text is removed from the note and the reminder is added with a toast ("Reminder: Thu 9 Oct 09:00
  · call the bank · Undo"); otherwise a prefilled form opens. Parser: evaluate `interim` / `chrono-english` against
  our phrase list in M6; a ~300-line parser over `jiff` if neither fits.
- **Linked to where it was made**: from a note, the reminder links to that file plus the quoted line text
  (re-located on open, like comment anchors), and the note gets no markup (pile doesn't write metadata into notes);
  from a thread, to the thread.
- **Agent**: `reminder_create(text, at, zone, repeat?, links?)`. The model gives a timestamp; the app renders a
  confirm card spelling it out ("Thu 9 Oct, 09:00 IST, once") and Enter confirms. Never trusted silently.
- **Form**: bar → "New reminder" (base `DatePicker` + `TimeField`), default now + 15 min (Mexit's default).

### Firing

- One timer for the next due item (`background_executor().timer`), recomputed on change, on `on_system_wake` and
  on time zone change. No polling, no per-reminder timers.
- Reminders due in the same minute fire as **one** notification (Mexit grouped by minute).
- Notification via `cx.show_system_notification`, tag = reminder id (or group id), actions **Done**,
  **Snooze 15 min**, **Snooze 1 h**, **Tomorrow**, and the click opens the linked note/thread (S2 confirms the
  response callback; macOS delivers only from an app bundle). Mexit could only show one reminder at a time through
  chrome.notifications; grouping fixes that.
- **Missed**: not done and due within the last 24 h. On launch, one grouped notification ("3 reminders while pile
  was closed"); older ones just show as overdue. Never a burst.
- Reminders view (bar → Reminders, or `g r`): Overdue / Today / Upcoming; keys `d` done, `s` snooze menu
  (15 min / 1 h / 1 day), `e` edit, `x` delete, Enter open the link.

### Staying alive

Reminders only fire if pile is running, and GPUI has no tray, login item or global hotkey (`gpui-kit.md` §3). Every
resident GPUI app in awesome-gpui solves this the same way: hi5 (MIT) is the reference (`awesome-gpui.md` §2.2).

- Closing the last window keeps the process alive as an Accessory app (no Dock icon) when "Keep running in the
  background" is on (default on once a reminder exists).
- Menu bar item via `tray-icon` + `muda` (spike S3): next reminder, New note, Open pile, Quit. Events bridged by
  channel into a `cx.spawn` loop. Mind hi5's notes: the icon rect comes back in pixels not points, and items near
  the notch can be dropped.
- Launch at login: `SMAppService.mainApp` via objc2 (or `auto-launch`, as hi5 does), toggle in settings.
- Summon hotkey (default ⌥Space, rebindable by recording keys) shows the command bar as a panel over any app
  (`PLAN-shell-and-editor.md` §4.5): `global-hotkey` if S3 passes, else Carbon `RegisterEventHotKey` via objc2.
  Keep the hidden window alive: Steward measured 14–21 ms summons this way, vs 0.5–4.5 s when it lazily started
  GPUI on first summon.
- Idle cost while resident must stay at the M0 idle-CPU budget (≈ 0 %): hidden windows don't render, no animation,
  one pending timer. Idle RSS of the hidden-window approach is measured in M0 (Steward: 94–105 MB on Windows).

### Routines (scheduled agent runs)

A reminder with `run` set. At fire time:
1. Create a thread titled from the routine, first message = `run.prompt` (+ `/skill` if set).
2. Run unattended: permission `ask` resolves to reject, proposals are allowed but **never auto-applied**,
   `max_steps` and `run.max_cost_usd` (from streamed usage) stop the run.
3. Mark the thread unread; it appears in the **Inbox** (⌘K → Inbox, dock badge). Notification: "Weekly review is
   ready" with Open.
4. Not running at fire time: run on next launch if within 12 h, else record `skipped` and show it in the Inbox.
5. One run per routine at a time.

Creating or changing a routine always needs the confirm card, even when reminder rules say allow: it is a standing
instruction that spends money.

### Tests

Next-fire across DST transitions and month ends (Jan 31 + 1 month); snooze then repeat; missed-on-launch grouping;
external hand edit of `reminders.json` with invalid data keeps the last good state and shows an error; routine stops
at cost cap; unattended `ask` rejects; notification actions update state (fake notifier).

### Linux (after macOS)

Notifications through GPUI where supported, else `notify-rust`; autostart via an XDG `.desktop` file; no global
hotkey on Wayland (documented, users bind a compositor shortcut to `pile`, which the single-instance socket turns
into "summon").

## Open questions

1. Reminders inside notes: your daily notes use Obsidian's reminder-plugin syntax `- [ ] task (@2024-04-23 06:44)`
   (12 uses in 9 files, `notes-corpus.md` §A). Should pile read that syntax as reminders (read-only, never writing
   markup)? It would be a second source of truth next to `reminders.json`. Roadmap open question 3.
2. Travel: one-shot reminders fire at the stored instant; should repeats follow the machine's current zone
   instead of the zone they were created in? Proposed: follow the current zone.
3. Do project skills/rules need re-prompting when their contents change after trust (hash pinning), or is trust
   per root enough?
