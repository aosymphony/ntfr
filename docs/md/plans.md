---
kind: reference
topic: plans
---

# NTFR plans

*What will run, and when, is the workflow engine's plan ([`../../../ao-wfen/docs/md/plans.md`](../../../ao-wfen/docs/md/plans.md)). ntfr ships no plan of its own: the notifier is called when something happens, so its sends are not planned.*

## Where ntfr stands in a plan

- A send is started by the family that raises the event (wfen at the end of a failed run, moni's watch, prot, mftr, ctpl), as a process call, not as a planned run.
- An `aoex ntfr …` command bound to a schedule stands in the engine's plan like any other family's command:

```sh
aoex wfen plan --hours 24      # every planned run, ntfr's stored commands among them
```

## What the engine's plan raises

- The workflow daemon's schedule tick raises `wfen.sla.at-risk`, `wfen.sla.breached` and `wfen.sla.missed` once per SLA, day and verdict; the routes decide who hears of them.
- A route can select these by `sla.breach` and `sla.warning` (the standard events, `aoex ntfr events`).

## Projects

- A project with manual steps is planned in `ao-proj` and runs on the workflow engine ([`../../../ao-proj/docs/md/commands.md`](../../../ao-proj/docs/md/commands.md)); a failed or held run of it reaches ntfr as the engine's events (`wfen.run.failed`, `wfen.run.held`).
