---
kind: reference
topic: policies
---

# NTFR policies

*The stored, named parameters of the shared notifier. ntfr's parameter policies are the fleet policy (ao-clap `policy-lib`), the same model, store and precedence as [pkmg's](../../../ao-pkmg/docs/md/policies.md). Where a notification goes is not a policy: that is the routes ([`notifications.md`](notifications.md)).*

## Parameter policies

A parameter policy is one command's parameters with their values, under a name.

- A policy is keyed by command and name.
- The commands a policy may be set for: `send`, `test`, `routes`, `events`, `channels`, `config`.
- Every command has its **default policy**, named like the command: its parameters that have a default, with their defaults; `default` is an alias of it.
- Every call takes its command's default policy unless it names another (`--policy P`) or none (`--policy none`).
- A parameter given on the call overrides the policy's value (a warning says so).

```sh
# the severity and channel of a recurring notification, under a name
aoex ntfr policy set --command send --name ops-mail-warning --severity warning --channel ops-mail
aoex ntfr send --policy ops-mail-warning --event prot.legal-hold.placed --title "legal hold placed"

aoex ntfr policy get                                  # every stored policy
aoex ntfr policy get --command send --name ops-mail-warning
aoex ntfr policy get --name default                   # every command's default policy
```

- `aoex ntfr policy set --help --command C` lists every parameter a policy of C may hold.
- `policy set --dry-run` checks the policy and reports the version it would write; nothing is written.

## Setting and getting

| Command | What it does |
|---|---|
| `aoex ntfr policy set --command C --name P --<param> V …` | the policy's next version; a parameter left out or given empty is not stored |
| `aoex ntfr policy get [--command C] [--name P[@n]] [--json]` | the stored policies, or one (`@n` a kept version); none stored is an error |

## Storage

- `$AO_DATA/ntfr/policies/<command>/<name>.yaml` — a command's policies, the current version.
- `$AO_DATA/ntfr/policies/<command>/versions/` — every version set, kept.

## What decides a notification — the routes

The rules that decide where an event goes are kept in the route files, not in policies:

| Rule | Key of a `[[route]]` |
|---|---|
| which events | `events` (globs over the full name or the kind) |
| the severity floor | `min_severity` |
| which runs, commands, cards | `runs`, `commands`, `cards` |
| when | `when = always \| in-hours \| out-of-hours`, by `calendar` |
| how often | `throttle`, `throttle_key` |
| where | `channels` |
| a route a family may not switch off | `forced = true` (layer `ao` only) |

- The layers: the central file (`ao`) < the product's file < the family's file; the highest layer with a matching route decides.
- `aoex ntfr routes --family F` shows each route in force and how it stands.
