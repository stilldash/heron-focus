# Do Not Disturb during focus (macOS)

Approved by Aleksandr on 2026-12-02. This is a small change: a short design.

## Intent

Notifications are the other half of a distraction, next to apps and sites. Heron can switch on
macOS Do Not Disturb for the length of a focus session. It is opt-in, off by default, and costs
the user one click to set up.

## Goals, non-goals, anti-goals

- Goal: a Settings toggle "Turn on Do Not Disturb during focus". When it is on, Do Not Disturb
  goes on at session start and off at session end, whatever ends the session.
- Goal: one-click setup. Heron ships a ready, signed shortcut, and the user only presses "Add
  Shortcut" once.
- Non-goal: choosing another Focus (Work, Personal). Do Not Disturb is the only Focus that every
  Mac has out of the box.
- Non-goal: Windows and Linux. The setting is hidden there.
- Non-goal: reacting when the user switches a Focus on. That needs Focus filters, App Intents and
  a Developer ID; it is for later.
- Anti-goal: touching a Focus the user turned on themselves. If any Focus is already active at
  session start, Heron leaves it alone and does not switch it off at the end.
- Anti-goal: Do Not Disturb stuck on after a crash.

## Constraints and facts verified on Aleksandr's Mac (macOS 27)

- An app can't switch Focus on directly. It can run a shortcut: `shortcuts run <name> -i <file>`.
  No permission prompt appears, and a run takes about 2 s.
- `shortcuts sign --mode anyone` signs a hand-built `.shortcut` file. Opening the signed file shows
  the system's "Add Shortcut" sheet.
- One shortcut, "Heron Focus", reads text input: input containing `on` sets Do Not Disturb on
  until turned off, anything else sets it off. Its last action is "Nothing"; without it, every
  CLI run asks "Allow … to output 1 text item?".
- Icon: moon glyph `59782`, Dark Gray `255`. Shortcuts can't show a custom image.
- "Replace" on re-import created a second shortcut with the same name, so Heron must not open the
  import when the shortcut already exists. It should run it by identifier (`shortcuts list
  --show-identifiers`).
- `~/Library/DoNotDisturb/DB/Assertions.json` shows the active Focus: `storeAssertionRecords`
  holds the mode identifiers, or is empty when none is active.
- Focus is shared across devices by default, so the iPhone goes quiet too.

## Approaches

1. **Bundled signed shortcut plus `shortcuts run` (chosen).** It works today with no Developer
   ID, and it was verified end to end on the Mac.
2. Ask the user to build the shortcut by hand from instructions. Rejected: too much work for the
   user, and it fails silently on typos.
3. Private frameworks or writing the DoNotDisturb database directly. Rejected: fragile across
   macOS updates and likely blocked by privacy protection.

## Design

- **Settings.** Add a row under the sites list: a checkbox "Turn on Do Not Disturb during focus",
  with the hint "Also silences your iPhone if Focus is shared across devices". The row is
  macOS-only.
- **Turning it on.**
  - If a shortcut named "Heron Focus" exists, the checkbox turns on.
  - If it doesn't, Heron opens the bundled shortcut and the checkbox stays off. A note under it
    reads "Add the shortcut in Shortcuts, then turn this on again". When Heron's window regains
    focus, it checks again and turns the checkbox on if the shortcut is now there.
- **Session start** (setting on): Heron reads the active Focus.
  - If one is active, Heron does nothing.
  - If none is, Heron runs the shortcut with `on` and writes a `dnd-owned` flag file in the app
    data folder.
  - All of this runs off the main thread, so the session never waits.
- **Session end, any path** (the same place `site_guard::end` is called): if `dnd-owned` exists,
  Heron runs the shortcut with `off` and deletes the flag.
- **Crash safety.** At launch, if `dnd-owned` exists and no session is running, Heron runs `off`
  and deletes the flag.
- **Failures.** If the shortcut is missing or the run fails, Heron shows the toast "Do Not
  Disturb didn't turn on" once and the session carries on. If the setting is on but the
  shortcut is gone, Heron opens the Add Shortcut sheet at session start and keeps the setting.
- **Focus check (changed 2026-12-02).** macOS privacy protection blocks apps from reading
  `~/Library/DoNotDisturb`, so Heron can't see the active Focus. The shortcut checks it itself
  ("Get Current Focus"): for `on` it answers `busy` and changes nothing when a Focus is on, or
  turns Do Not Disturb on and answers `on`. Every branch ends with "Stop and Output", which
  avoids the "Allow … to output" prompt. Heron writes `dnd-owned` only on `on`.

## Left to the builder

- Where the signed `.shortcut` lives: a Tauri resource, copied to a temp file before `open`.
- What to do when `Assertions.json` is unreadable (no permission). Fall back to "assume no Focus
  is active", and log it.
- Exact wording of the toast and hint, following the existing copy style.
