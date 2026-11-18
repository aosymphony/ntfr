---
kind: reference
topic: results
---

# NTFR results

*What a run of the shared notifier leaves behind for a person, in the three classes of results: outputs, statuses and events. ntfr declares no results of its own: it has no `specs/run/results.yaml`, and its cards carry no `results:`; what its commands leave is listed here.*

## Outputs

| Command | Result | Where |
|---|---|---|
| `send`, `test` | **the delivered notification** | the destination: a mail, a chat message, an alert, an SMS, a push, a syslog record, an ifsv incident or a note on it |
| `send`, `test` | **the delivery report**: `event`, `action`, `dedup_key`, `delivered` (per channel: `ok`, `detail`), `decisions` (per route: `verdict`, `channels`), `problems`, `ok` | stdout (`--json`) |
| `send --dry-run` | **the rendered notification** and where it would go; nothing sent, no state stored | stdout |
| `routes` | **the routes in force** for a family, each with its file and how it stands | stdout |
| `channels`, `events`, `config show` | **the configuration as read** — never a secret | stdout |
| `config migrate` | **the central file and the state file at the ntfr place**; the old files kept | `$AO_HOME/config/ntfr/`, `$AO_DATA/state/ntfr/` |

## Statuses

- **A delivery**: ok or failed per channel; `send` and `test` exit 1 when one failed.
- **An event no route takes**: said by `send`, exit 0.
- **An open alert**: what a stateful destination holds open per channel and dedup key — an ifsv incident's id, the severity an Alertmanager alert opened with — in the state file, until its resolve closes it.
- **A throttle**: when a route last sent a key, in the state file.
- **The configuration**: `channels` and `routes` exit 1 when a file is wrong, and name the problem.

## Events

- ntfr carries the other families' events; it raises one of its own: `ntfr.test`, sent by `aoex ntfr test` straight to the channels.
- A test through a family's routes (`test --family F --event E`) sends `F.E`, marked with the field `test=yes`.
- The callers record what was delivered in their own runs: wfen as messages WFEN2006I (delivered) and WFEN2007W (not delivered); ctpl in its server log.
