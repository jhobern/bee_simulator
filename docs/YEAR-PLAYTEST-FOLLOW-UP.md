# Year-long playtest follow-up

Status: all six improvements implemented and verified, 20 November 2026.

The ordinary-budget browser campaign covered a 48-day year plus a 12-day
season. Both colonies survived; no annual-rollover defect was reproduced.
These six approved improvements address its concrete findings, not prices,
wages, winter severity or forecast economics.

## 1. Consistent bee counts

Route player-facing bench, yard and swarm counts through the existing
`units` formatters. Audit adjacent population captions for the same mistake;
leave agent counts, simulation math and save data unchanged.

Acceptance: the same colony has consistent scaled counts across views and new
swarm messages. Focused rendered-label regressions cover the original defect.

## 2. Next completion with idle colleagues

Enable the action whenever any keeper has queued, active or travelling work.
Stop at the next completion, exhaustion of all work, explicit stop or alert.
Retain the approved starting-speed restoration and frame-backlog clearing.

Acceptance: an idle player can advance a hired keeper's work; an idle employee
does not block the player's work. No-work, paused/running, travel and alert
paths remain safe.

## 3. Distinguish laying space from storage space

Record queen-accessible drawn laying space separately from whole-hive
unoccupied storage cells at full inspections. Storage includes foundation
still needing drawing, avoiding further expansion orders after fresh empty
space is inspected. Give storage its own concern; old readings
without that field remain unknown until inspected, rather than inventing data.
Keep the serialized `Crowded` condition for compatibility but label it as low
laying space. New super recommendations/orders respond to storage shortage;
low laying space explains brood-frame/excluder management instead of promising
that a super above the excluder fixes it. Do not automatically rearrange brood,
remove excluders or harvest food.

Acceptance: empty supers above an excluder cannot mask a blocked brood nest.
Distinguish brood-only congestion from simultaneous storage shortage. Advice and orders use
recorded observations, not hidden current comb; old saves still load.
Successful expansion retires the old storage-shortage reading in every keeper's
beliefs, so the same inspection cannot repeatedly order more boxes. A new
inspection is required to diagnose another shortage.

## 4. Fewer repetitive interruptions, visible blocked orders

Remember the last alerted inspection concerns per stable colony identity.
Pause for newly observed concerns, recurrence after recovery, and substantial
worsening of the same low-store/space condition; retain all inspection results.
Group repeated identical automatic-order failures, show their count and last
attempt, and expose the blocked rule/reason in staff management. Retry on the
existing morning schedule; changed causes and new failures still notify.
Manual failures remain explicit. Clear blocked status when retried successfully,
no longer applicable or the player edits its orders. Persist necessary state
with backward-compatible defaults.

Reserve a fixed banner row below the time controls, with clipped text and full
hover detail, rather than covering speed/date controls with an overlay.

Acceptance: repeated unchanged concerns and supply failures do not repeatedly
pause play, but changed/worsening/cleared-then-returning problems do. Restocking
allows recovery; load and keeper-list changes retain correct associations.
Banner appearance/disappearance does not move or cover time controls.
Substantial worsening means more than a 50% decline from the retained warning
baseline, or reaching zero from a positive reading; small successive declines
therefore still accumulate. Unchanged forage-storage pressure also produces
one colony message until it clears and recurs.

## 5. Pinned calendar headings

Move vertical scrolling into the flower-row body. Keep month headings outside
that body, synchronized with its horizontal month offset; keep flower names
fixed horizontally and vertically aligned with their cells. Retain the
one-shot Current month action and manual scroll position.

Acceptance: lower rows retain visible, correctly aligned month headings at
desktop and 360x360. Wheel/scrollbar movement and current-month navigation work.

## 6. Restore viewport-constrained dialog sizes

Track the useful long-dialog size separately from a temporary viewport cap.
Restore it when space returns, while preserving deliberate user resizing.
Keep bounded dimensions and stable action targets; avoid changing short
confirmation sizing or overriding a user's chosen smaller desktop window.

Acceptance: shrink an open long dialog, then restore desktop: it regains useful
height. An intentionally shortened window stays short. Close/reopen and
content changes do not continually reset its size.
Deliberate resizing is preserved both on desktop and while viewport-constrained.
This restores height, not the window's pre-shrink position.

## Delivery and release gate

Counts, skip, calendar and resizing are independent. Alert handling follows
the new crowding diagnosis. Add focused behavioral regressions, run affected
library suites and native/wasm lint/build checks, then exercise the combined
controls in an isolated production browser. Record actual coverage and limits;
do not use player saves or claim human/device approval from automation.

### Verification completed

- Full GUI-enabled library suite: 841 passed, 32 deliberately ignored. After
  the final constrained-resize adjustment, all 23 control regressions passed.
  Native and wasm Clippy, formatting, Linux release GUI and portable web
  release builds passed.
- Isolated production Chromium at 1280x800 and 360x360: a hired keeper's
  inspection completed while the player remained idle, stopping paused at
  tick 1127. Another save retained that exact tick.
- Calendar lower rows retained month headings during vertical scrolling;
  Current month focused September, and manual horizontal scrolling reached
  January. Keepers/calendar regained desktop height after shrinking. An
  intentional 232px keeper-window height chosen while constrained survived
  desktop restoration.
- Reload/load/save preserved clock, wallet, workforce and inspection-alert
  state. The relative-URL website loaded from `/preview/`, including NOTICE.
  The final rebuilt bundle rendered and loaded the saved campaign. No
  application JavaScript exceptions were captured; the isolated browser,
  temporary profile and server were cleaned up.
- Alert recurrence/worsening, repeated automatic failures, restocking recovery,
  observation-only advice and save compatibility have focused app regressions;
  the browser pass did not recreate every one of those fault scenarios.

The GitHub workflow syntax also passed actionlint. Native macOS/Windows runner
builds await the first pushed workflow run; local Linux/web success does not
establish their runtime compatibility. No balance changes, signing, installers,
website deployment or new full-year playthrough were included. Human gameplay,
other regions, real touch/high-DPI devices and broader browser coverage remain
separate work.
