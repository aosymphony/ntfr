---
kind: reference
topic: commands
---

# NTFR commands

*Every command of the shared notifier, `aoex ntfr` (binary `aoex-ntfr`). Sources: the clap tree in `cli/src/main.rs`, the generated surface spec `specs/run/cli/cli.yaml`, the cards in `specs/run/wf/atomic/`. How routes, channels and calendars work: [`notifications.md`](notifications.md).*

## How the commands are classified

- Every command is **atomic**: one compiled command, one generated card in `specs/run/wf/atomic/` (9 cards).
- There are no compound or complex cards (no `specs/run/wf/base/`).
- Groups: `policy set` and `policy get` are `govern`; every other card is `execute`.

## The commands

| Command | What it does | Parameters |
|---|---|---|
| `send` | a notification where the effective routes of its family send its event, or to the named channels | `--event SOURCE.KIND` and `--title T` (required), `--text`, `--severity info\|warning\|error\|critical` (default info), `--field K=V`…, `--link`, `--action trigger\|resolve`, `--dedup-key`, `--channel C`…, `--webhook-url U`…, `--mail-to A`…, `--mail-via`, `--json`, `--dry-run` |
| `test` | a test straight to the channels (all, or `--channel C`…), or through a family's routes (`--family F --event E`, default event `run.failed`) | `--channel`, `--family`, `--event`, `--severity`, `--field`, `--json` |
| `routes` | the routes in force for a family, each with its file and how it stands; with `--event`, which routes would take it now | `--family` (default `ao`), `--product`, `--routes-file`, `--event`, `--severity` (default error), `--field`, `--json` |
| `events` | the standard events a route names, and the kinds the families raise for each | `--json` |
| `channels` | the channels, calendars and default routes of the central file — never a secret — and what is wrong with it | `--json` |
| `channel set` | creates a channel (`--kind` and its fields) or changes fields of one, in the central file in place — its comments kept; a plain secret, or a file the notifier would refuse, is not written | `--name` (required), `--kind` (required for a new channel; another kind replaces it whole), `--set KEY=VALUE`… (a number, true/false or a TOML array as such, anything else as text; a secret only as `env:NAME` or `file:/path`), `--json` |
| `channel delete` | removes a channel; refused while a route names it | `--name`, `--json` |
| `calendar set` | creates or changes a business-hours calendar (what a route's `when` names) | `--name`, `--set timezone=…`, `--set 'days=["mon-fri"]'`, `--set hours=08:00-18:00`, `--set 'holidays=[…]'`, `--json` |
| `calendar delete` | removes a calendar; refused while a route names it | `--name`, `--json` |
| `config show` | where the central file is read from, the new and the old place, whether a migration is due | `--json` |
| `config migrate` | copies `$AO_HOME/config/ao/notify.toml` (and the state file) to the ntfr place, once; the old files are kept | `--dry-run`, `--json` |
| `policy set` | a parameter policy of one command, as its next version ([`policies.md`](policies.md)) | `--command`, `--name`, `--description`, `--dry-run`, `--<param> V` |
| `policy get` | the stored policies, or one | `--command`, `--name`, `--json` |

- Global: `--notify-config <file>` (env `AO_NOTIFY_CONFIG`) names the central file ([`configs.md`](configs.md)).
- `policy` is added by the fleet router: it is not listed in `aoex ntfr --help`, `aoex ntfr policy --help` shows it.

## Exit codes

| Code | When |
|---|---|
| 0 | done; also when no route takes an event (`send` says so) |
| 1 | a delivery failed (`send`, `test`); a route file is wrong (`routes`); the central file is wrong (`channels`) |
| 2 | an error before any delivery: usage, an unreadable configuration, a malformed event name; `channel`/`calendar` `set`/`delete` refused (nothing written) |

## Examples

```sh
aoex ntfr send --event wfen.run.failed --title "nightly-orders failed" --severity error --field run=r7
aoex ntfr send --event prot.restore.refused --title "restore refused" --dry-run
aoex ntfr routes --family prot --event run.failed
aoex ntfr test --channel ops-mail
aoex ntfr test --family wfen --event run.failed
aoex ntfr channels
aoex ntfr channel set --name ops-chat --kind slack --set url=env:AO_NOTIFY_SLACK_URL
aoex ntfr channel set --name ops-mail --kind smtp --set host=mail.example --set 'to=["ops@example"]' --set password=file:/appl/ao/config/ntfr/smtp.pass --set username=ao
aoex ntfr calendar set --name office --set timezone=Europe/Berlin --set hours=08:00-18:00
aoex ntfr channel delete --name ops-chat
aoex ntfr config migrate --dry-run
```

## The callers

- wfen, moni, prot, mftr and ctpl call `aoex-ntfr send …` (`AO_NOTIFY_BIN` names another binary).
- Where ntfr is not installed they fall back to family ao's forwarder `aoex-ao notify send …`; where neither is there, nobody is notified and nothing fails.
