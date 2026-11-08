---
kind: analysis
---

# NTFR gap analysis

## The shared notifier against Alertmanager, PagerDuty and Grafana Cloud

*Consumers: product management, the ntfr roadmap, the authors of the moni, obsv and disc analyses (which link here for the destination rows)*

The notifier is the one place every family's notifications go through: channels, routes per family, calendars, throttling, stateful destinations.
Its market is the receiver side of the monitoring and incident products.

- The destination rows N1–N26 are graded here once; the moni, obsv and disc analyses grade only the events their family raises and link this document for the destinations.
- The competitor cells are those of the obsv and moni analysis (`ao-obsv/docs/md/gap-analysis.md`), where each cell carries its source.

## 1. Scope and method

### 1.1 Products

| Column | Product | Sources |
|---|---|---|
| Alertmanager | Prometheus Alertmanager with Grafana (the receivers of the open-source stack) | `ao-obsv/docs/md/gap-analysis.md` §5.5 |
| PagerDuty | PagerDuty (incident response, Event Orchestration) | `ao-obsv/docs/md/gap-analysis.md` §5.28 |
| Grafana Cloud | Grafana Cloud alerting and IRM (OnCall) | `ao-obsv/docs/md/gap-analysis.md` §5.29 |

- Apprise and Opsgenie as products of their own are not graded: no source was read for them. Opsgenie is graded as a destination (N12).

### 1.2 How ntfr is graded

- **full**: the destination or function is built in `ntfr-lib` and reached by `aoex ntfr send`, with a test.
- **partial**: built for part of the row; the cell says what is missing.
- **missing**: not built.
- A competitor cell is `full`, `partial`, `missing` or `to verify`; `†` marks a capability bought as an add-on or a separate product.

### 1.3 Counts

| Column | full (incl. †) | partial | missing | to verify |
|---|---|---|---|---|
| ntfr | 15 | 2 | 9 | — |
| Alertmanager | 22 | 2 | 0 | 2 |
| PagerDuty | 15 | 9 | 0 | 2 |
| Grafana Cloud | 20 | 4 | 0 | 2 |

## 2. The destination matrix

| # | Capability | ntfr | Alertmanager | PagerDuty | Grafana Cloud |
|---|---|---|---|---|---|
| N1 | Email (SMTP) notifications | **full** | full | full | full |
| N2 | Generic outbound webhook (JSON POST) | **full** | full | full | full |
| N3 | Slack | **full** | full | full | full |
| N4 | Microsoft Teams | **full** | full | full | full |
| N5 | Mattermost | **full** | full | partial | partial |
| N6 | Google Chat | **missing** | full | full | full |
| N7 | Matrix | **full** | partial | partial | partial |
| N8 | Rocket.Chat | **missing** | full | partial | partial |
| N9 | Discord | **missing** | full | partial | full |
| N10 | Telegram | **missing** | full | partial | full |
| N11 | PagerDuty | **full** | full | full | full |
| N12 | Opsgenie / Jira Service Management alerts | **full** | full | partial | full |
| N13 | Splunk On-Call (VictorOps) | **missing** | full | partial | full |
| N14 | SMS | **full** | full | full | full† |
| N15 | Mobile push (ntfy, Gotify, own app) | **full** | full | full | full |
| N16 | Prometheus Alertmanager | **full** | full | partial | full |
| N17 | Syslog / CEF | **full** | to verify | to verify | to verify |
| N18 | Splunk HEC (HTTP Event Collector) | **missing** | partial | partial | partial |
| N19 | SNMP trap | **missing** | to verify | to verify | to verify |
| N20 | ServiceNow incident | **missing** | full† | full | full† |
| N21 | Jira issue | **missing** | full | full | full |
| N22 | Own incident record (ntfr: an isvf incident) | **full** | full† | full | full† |
| N23 | Routing per family or area, event, severity and job | **full** | full | full | full |
| N24 | Escalation and on-call (time-based levels, on-call rotas) | **partial** | full† | full | full† |
| N25 | Acknowledge / resolve back (two-way with the target) | **partial** | full† | full | full† |
| N26 | Throttling / de-duplication of notifications | **full** | full | full | full |

### 2.1 The ntfr column, cell by cell

| # | ntfr | What is built (`ao-ntfr/lib/src`) |
|---|---|---|
| N1 | full | `smtp.rs`: STARTTLS or implicit TLS, AUTH PLAIN, the password by reference |
| N2 | full | `channels.rs` `Webhook`: the event as JSON, an HMAC-SHA256 signature and a bearer token by reference |
| N3–N5, N7 | full | `chat.rs`: Slack, Microsoft Teams, Mattermost; Matrix (`m.room.message`, the access token by reference) |
| N6, N8–N10 | missing | no typed Google Chat, Rocket.Chat, Discord or Telegram channel; the generic webhook reaches the first three |
| N11, N12 | full | `oncall.rs`: PagerDuty Events v2 and Opsgenie / JSM alerts, trigger and resolve by the dedup key |
| N13 | missing | no Splunk On-Call (VictorOps) channel |
| N14 | full | `push.rs`: Twilio and AWS SNS (SigV4) |
| N15 | full | `push.rs`: ntfy and Gotify |
| N16 | full | `oncall.rs`: Alertmanager `POST /api/v2/alerts`, resolved by `endsAt` |
| N17 | full | `syslog.rs`: RFC 5424 over UDP, TCP or TLS, CEF optional |
| N18, N19 | missing | no Splunk HEC and no SNMP trap channel |
| N20, N21 | missing | no ServiceNow incident and no Jira issue channel (`isvf` is AO's own incident) |
| N22 | full | `isvf.rs`: an incident in isvf, resolved by the resolving event |
| N23 | full | `routes.rs`: routes per family (and product) over the estate's defaults, by event, severity and fields, with calendars (`when`) |
| N24 | partial | no escalation levels and no rotas in ntfr; moni escalates its problems by levels itself; on-call is delegated to PagerDuty or Opsgenie |
| N25 | partial | AO resolves at PagerDuty, Opsgenie, Alertmanager and isvf; an acknowledgement made there is not read back |
| N26 | full | `state.rs`: throttling per route (`throttle`, `throttle_key`) and open alerts per dedup key |

### 2.2 Beyond the destination rows

| Function | ntfr | Note |
|---|---|---|
| Channels and calendars through the CLI | full | `aoex ntfr channel set\|delete`, `calendar set\|delete` edit `notify.toml` in place; a plain secret is refused |
| Channels in the GUI | missing | the Configuration window shows routes and tests; channels and calendars only through the CLI |
| Message templates per route or channel | missing | title and body are fixed per destination |
| Delivery journal and outbox | missing | the callers record what was delivered; a failed delivery is lost after the HTTP retries |
| REST API (`aoex ntfr serve`) | missing | ntfr is not on the shared family router |

## 3. Gaps — where ntfr is behind

| # | Gap (rows) | Who has it | Priority | Closing item |
|---|---|---|---|---|
| 1 | Typed chat destinations Google Chat, Rocket.Chat, Discord, Telegram (N6, N8–N10); also Webex and Pushover | Alertmanager has all four; Grafana Cloud N6, N9, N10 | medium | typed flavours in `chat.rs`, a Telegram channel |
| 2 | Ticket destinations: a ServiceNow incident and a Jira issue (N20, N21) | all three columns | medium | open: built in `ntfr-lib` or in a closed `ntfr-dest-itsm` crate (a user decision) |
| 3 | Splunk On-Call, Splunk HEC, SNMP trap (N13, N18, N19) | N13 full at Alertmanager and Grafana Cloud | low | `oncall.rs`, `hec.rs`, `snmptrap.rs` |
| 4 | Escalation chains and rotas of its own (N24) | PagerDuty; Alertmanager and Grafana Cloud through OnCall† | low | open: built in ntfr, or delegated to PagerDuty / Opsgenie (a user decision) |
| 5 | Acknowledgements read back from the targets (N25) | PagerDuty | low | open: an inbound webhook or polling (a user decision) |
| 6 | A delivery journal, `aoex ntfr history` and an outbox for failed stateful deliveries | Alertmanager (notification log), PagerDuty, Grafana Cloud | medium | msgh records per delivery; `flush` on a schedule |
| 7 | Message templates | all three | medium | `[template.<name>]` selected per route or channel |
| 8 | REST, stored commands, runs and results through the shared family router | — (AO doctrine) | medium | `command_spec::router::Family` in `cli/src/main.rs` |

## 4. Sources

- The competitor cells and their sources: `ao-obsv/docs/md/gap-analysis.md` §2.1 (the segment tables) and §5.5, §5.28, §5.29.
- The ntfr cells: `ao-ntfr/lib/src/*.rs`, `ao-ntfr/cli/src/main.rs`, [`notifications.md`](notifications.md), [`commands.md`](commands.md).
