---
kind: reference
topic: schedules
---

# NTFR schedules

*When the shared notifier's commands run. ntfr ships no schedule of its own: a send runs when a family raises an event. Its calendars are not schedules — they only say when a route may deliver. Schedules of the workflow engine: [`../../../ao-wfen/docs/md/schedules.md`](../../../ao-wfen/docs/md/schedules.md).*

## When a send runs

- When a family raises an event: the family starts `aoex-ntfr send …` as a process at that moment.
- When a person or a workflow step calls `aoex ntfr send` or `aoex ntfr test`.

## Scheduling a command

Every `aoex ntfr` command can be stored and bound to a workflow engine schedule like any family's:

```sh
# a weekly test through the routes of prot, fired every Monday morning
aoex ntfr test --family prot --event run.failed --save-command prot-route-test --schedule 'weekly Mon 08:00'
```

- `--save-command NAME` stores the call with its values as a **stored command** (`$AO_DATA/ntfr/commands/<name>.yaml`), run by its name: `aoex ntfr prot-route-test`.
- `--schedule S` binds it to a schedule: a schedule object's name, or a calendar expression.
- A schedule says only *when*; the parameters stay the command's (a parameter policy holds them under a name: [`policies.md`](policies.md)).

## Calendars of the routes — not schedules

```toml
[calendar.office]
timezone = "Europe/Berlin"
days = ["mon-fri"]
hours = ["08:00-12:00", "13:00-18:00"]
holidays = ["2026-12-24", "2026-12-25"]
```

- A route's `when = in-hours | out-of-hours` reads its `calendar` (default `office`): it holds a delivery back, it never starts one.
- These calendars live in the central file and are evaluated by ntfr itself; they are not the workflow engine's calendars.
- `throttle` holds back a repeat of the same key inside its window; it is not a schedule either.

## In the GUI

- Schedules → Time → Schedule list: the schedules an ntfr command is bound to.
- Every family's Configuration window → Notifications: its effective routes and a *send test* button.
