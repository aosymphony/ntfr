# ao-ntfr — the notifier

**One notifier every family hands what needs somebody's attention to: the channels, the routes per family, the calendars, throttling, secrets by reference.** A family raises an event (`wfen.run.failed`, `moni.problem.opened`, `prot.restore.refused`, `mftr.transfer.failed`, `ctpl.approval.requested`); the notifier decides by the routes in force for that family where it goes — mail, webhook, chat (Slack, Teams, Mattermost, Matrix), on-call (PagerDuty, Opsgenie / Jira Service Management, Alertmanager), SMS (Twilio, AWS SNS), push (ntfy, Gotify), syslog / CEF, or an incident in AO's own ICT service management (isvf).

> **substrate · service** · surfaces: **CLI** (`aoex-ntfr`) + **library** (`ntfr-lib`)

The library and its history come from family ao (`ao-ao/lib/notify`, crate `ao-notify`).

## The command

| command | what it does |
|---|---|
| `aoex ntfr send --event SOURCE.KIND --title T [--severity S] [--field K=V]… [--channel C]… [--webhook-url U]… [--mail-to A]…` | a notification where the routes of its family send it, or to the named channels; exit 1 when a delivery failed |
| `aoex ntfr routes [--family F] [--product P] [--event E] [--routes-file FILE]` | the routes in force for a family: the defaults (layer `ao`), the product's and the family's own, each with its file and how it stands |
| `aoex ntfr events` | the standard events a route names |
| `aoex ntfr test [--channel C]… \| --family F --event E` | a test straight to the channels, or through a family's effective routes |
| `aoex ntfr channels` | the channels, calendars and default routes of the central file — never a secret — and what is wrong with it |
| `aoex ntfr config show \| migrate [--dry-run]` | where the central file is read from; the one-time copy from family ao's old place |
| `aoex ntfr policy set \| get` | the fleet's parameter policies (ao-clap) |

## Where it reads and writes

| file | what |
|---|---|
| `$AO_HOME/config/ntfr/notify.toml` (`AO_NOTIFY_CONFIG`) | the central file: channels, calendars, the default routes. While it does not exist and `$AO_HOME/config/ao/notify.toml` (family ao's old place) does, the old one is read — never rewritten; `aoex ntfr config migrate` copies it once, explicitly, and keeps the old file |
| `$AO_HOME/config/<family>/notify.toml` | a family's own routes (routes only) |
| `$AO_DATA/state/ntfr/notify-state.json` (`AO_NOTIFY_STATE`) | throttles and the open alerts (incident ids); the old `state/ao/` file is read while it is the only one |

## The callers

wfen, moni, prot, mftr and ctpl start `aoex-ntfr send …` (`AO_NOTIFY_BIN` names another binary). Where ntfr is not installed they fall back to `aoex-ao notify send …` (family ao's forwarder, kept for one release); where neither is there, nobody is notified and nothing fails — a notification is never a reason for a run to fail. The families start it as an OPTIONAL spawn (ao-ao `specs/deploy/spawn-optional.yaml`); the open/closed map installs it with ao at bootstrap once the map is in force.

## Documents

| | |
|---|---|
| [docs/md/notifications.md](docs/md/notifications.md) | the notifier: channels, routes, calendars, secrets, the GUI's Notifications section |
| `scripts/notify-live.sh [aoex-ntfr]` | live checks against real servers in containers on the loopback (mailpit, ntfy, Alertmanager, Gotify, Matrix, syslog) in a scratch estate |

## Open/closed

opn-src, split (`specs/catalogs/open-closed.yaml` of ao-ao): `ntfr-lib` with the commodity destinations is open; the ITSM destinations (`isvf`, the planned ServiceNow, Jira SM, BMC) are the closed extension `ntfr.enterprise` (`ntfr-dest-itsm`, registration) — the `isvf` destination still lives in `ntfr-lib` until that crate is cut.
