---
kind: reference
topic: providers
---

# NTFR providers

*The outside systems the shared notifier delivers to, and how it reaches them. ntfr keeps no provider catalogue of its own (no `specs/provision/providers.yaml`) and provisions nothing: every destination is a `[channel.<name>]` of the central file, and the far side is the operator's own service. Every key per kind: [`notifications.md`](notifications.md).*

- Each destination product is declared in one manifest part: `specs/providers/<provider>.yaml`, over the point `ntfr.channel` of `specs/extension-points.yaml`; both are written by `scripts/gen-providers.py` and checked by `aoex prvd check`, and the family's Providers window shows them by class.
- Every part is `partial`: no destination has a recorded run against a real system (see *How they are checked*).

## The destinations

| Kind | Reaches | Transport |
|---|---|---|
| `smtp` | a mail server | SMTP, `tls = none \| starttls \| tls`, AUTH PLAIN |
| `webhook` | any HTTP receiver | POST JSON; optional Bearer token and HMAC-SHA256 signature |
| `slack` | Slack | incoming webhook |
| `teams` | Microsoft Teams | a Teams workflow's webhook URL |
| `mattermost` | Mattermost | incoming webhook |
| `matrix` | a Matrix homeserver | client-server API, access token |
| `google-chat` | Google Chat | a space's incoming webhook, `cardsV2` |
| `rocketchat` | Rocket.Chat | incoming webhook integration |
| `discord` | Discord | channel webhook, embed |
| `telegram` | Telegram | Bot API `sendMessage`, bot token |
| `pagerduty` | PagerDuty | Events API v2 |
| `opsgenie` | Opsgenie, or Jira Service Management (`flavor = jsm`) | Alerts API |
| `splunk-oncall` | Splunk On-Call (VictorOps) | REST endpoint integration |
| `alertmanager` | Prometheus Alertmanager | `POST /api/v2/alerts` |
| `twilio` | Twilio SMS | Programmable Messaging |
| `sns` | AWS SNS (SMS or a topic) | `Publish`, SigV4 |
| `ntfy` | an ntfy server (default `https://ntfy.sh`) | JSON publish |
| `gotify` | a Gotify server | `POST /message` |
| `splunk-hec` | Splunk | HTTP Event Collector `POST /services/collector/event` |
| `syslog` | a syslog collector or SIEM | RFC 5424 over UDP, TCP or TLS; CEF with `format = "cef"` |
| `snmp` | a network management station (an SNMP notification receiver) | SNMPv2c trap or inform, SNMPv3 trap (USM: SHA-1, SHA-256 or SHA-512 authentication, AES-128 privacy) over UDP |
| `broker` | the workflow engine's bus: a trigger starts a card | `aoex wfen send broker` |
| `icsf` | AO's own ICT service management | `via = cli` (`aoex-icsf incident …`, `AO_ICSF_BIN`) or `via = rest` |

- `send --webhook-url U` and `send --mail-to A` reach a destination ad hoc, without a channel.
- Every web destination takes `timeout_secs` (default 10) and `retries` (default 2).
- The secrets of a destination are references (`env:NAME`, `file:PATH`), never plain values.

## Open and closed

- `ntfr-lib` with the commodity destinations is open source.
- The ITSM destinations are the closed extension `ntfr.enterprise`; the `icsf` destination still lives in `ntfr-lib` until that crate is cut.

## How they are checked

| Destinations | Checked against |
|---|---|
| smtp, ntfy, Alertmanager, Gotify, Matrix, syslog (UDP, TCP, TLS), icsf | real servers in containers, `scripts/notify-live.sh` ([`scripts.md`](scripts.md)) |
| Slack, Teams, Mattermost, webhook, PagerDuty, Opsgenie/JSM, Twilio, SNS | local mock servers in the unit tests: their real endpoints are not free and local; the stage `accounts` of `scripts/notify-live.sh` sends to the real endpoints of Slack, Teams, PagerDuty, Jira Service Management, Twilio, SNS and ServiceNow once an accounts file names them ([`scripts.md`](scripts.md)) — no such run is on record |
| snmp | net-snmp's `snmptrapd` on the loopback in the scenario `notify-snmp` (v2c trap and inform, v3 with authentication and with privacy): no run against a vendor's network management system is on record |
| Google Chat, Rocket.Chat, Discord, Telegram, Splunk On-Call, Splunk HEC | local mock servers in the unit tests and a local HTTP sink in the scenario `notify-more-channels`: no run against the real endpoint is on record |

## Where it runs

- On the host of the family that calls it: every `send` is its own process; no daemon runs (the listener `aoex ntfr serve` is shipped off; an operator switches it on).
- Installed by `specs/deploy/host/repo.conf` (`BINS="aoex-ntfr"`); no container or cluster form.
