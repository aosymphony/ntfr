---
kind: reference
topic: policies
---

# NTFR policies

*The stored, named parameters of the shared notifier. ntfr's parameter policies are the fleet policy (ao-clap `policy-lib`), the same model, store and precedence as in [every family](../../../ao-ao/docs/md/policies.md#parameter-policies-in-every-family). Where a notification goes is not a policy: that is the routes ([`notifications.md`](notifications.md)).*

## Parameter policies

- The commands a policy may be set for: `send`, `test`, `routes`, `events`, `channels`, `config`.

```sh
# the severity and channel of a recurring notification, under a name
aoex ntfr policy set --command send --name ops-mail-warning --severity warning --channel ops-mail
aoex ntfr send --policy ops-mail-warning --event prot.legal-hold.placed --title "legal hold placed"

aoex ntfr policy get --command send --name ops-mail-warning
```

## Storage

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
