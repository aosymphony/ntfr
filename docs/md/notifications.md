---
kind: architecture
---

# Notifications — the shared notifier, family ntfr

![The way of an event](../diagrams/kinds/img/nt-way.svg)

The picture shows the way of an event from the family that raises it to the channels and the delivery log.

One notifier, family `ntfr`, carries every family's notifications.
A family that has to tell a person something hands the notifier an *event*; it owns no channels of its own.

| piece | where |
|---|---|
| the library | `ntfr/lib` — crate `ntfr-lib` (MIT, like `msgh-lib`) |
| the command | `aoex ntfr send \| test \| routes \| events \| channels \| config` — binary `aoex-ntfr` (`ntfr/cli`) |
| the channels, calendars and default routes | `$AO_HOME/config/ntfr/notify.toml` (`AO_NOTIFY_CONFIG` names another file) |
| a family's routes | `$AO_HOME/config/<family>/notify.toml` |
| what it remembers (throttles, open alerts) | `$AO_DATA/state/ntfr/notify-state.json` (`AO_NOTIFY_STATE` names another file) |
| the scenarios | `specs/test/cli/wf/notify.yaml`, `notify-more-channels.yaml`, `notify-snmp.yaml`, `notify-routes.yaml`, `notify-config-place.yaml` |

## The configuration per family

![The three layers of routes](../diagrams/kinds/img/nt-layers.svg)

The picture shows the three layers; for one event the highest layer with a matching route decides.

![Routes of the same name in two layers](../diagrams/kinds/img/nt-route-rules.svg)

The table shows, read from the top, which route is in force when two layers have one of the same name.

The central file holds the **channels** (every destination, secrets by reference), the **calendars** (business hours) and the **default routes** (layer `ao`).
Family ao's routes are the defaults of every family.
A family's file holds **routes only**; a `[channel.…]` or `[calendar.…]` there is refused by name.

The layers follow the Configuration window's precedence:

| layer | file | role |
|---|---|---|
| global | `$AO_HOME/config/ntfr/notify.toml` | the default routes (layer `ao`) |
| product | `$AO_HOME/config/<product>/notify.toml` | the family the event is for, when another family raised it (its `family` field: wfen running a prot card) |
| family | `$AO_HOME/config/<family>/notify.toml` | the family that raised the event (its source: `wfen` of `wfen.run.failed`) |

The rules:

- A route of a higher layer with the same `name` as a lower one **replaces** it.
- `off = true` with a `name` **switches** the lower layer's route of that name **off** for this family.
- For one event, the **highest layer with a matching route decides**; the lower layers' matching routes are *shadowed*.
- A default route (layer `ao`) with `forced = true` **applies whatever the layers above say**; it cannot be replaced or switched off.
- A family file that cannot be read is reported (`routes`, and the `problems` of a `send`) and left out; the defaults still deliver.

`aoex ntfr routes --family F [--product P]` shows every route in force for F, the file it comes from and how it stands (`own`, `inherited`, `forced`, `replaced by F`, `off in F`).
`--event E [--severity S] [--field K=V]…` adds which routes would take that event now, and why the others do not (`shadowed by F`, `outside its window`, `throttled`).
`--routes-file PATH` checks a candidate file in the family's place before it is written.

## Routes

```toml
[[route]]
name = "failures"                    # what a family's route of the same name replaces
events = ["run.failed", "sla.breach", "moni.problem.*"]
min_severity = "warning"             # info | warning | error | critical
runs = ["nightly-*"]                 # globs over the event's field run …
commands = ["prot backup*"]          # … command …
cards = ["backup-*"]                 # … and card; each list, when given, must match
when = "out-of-hours"                # always (default) | in-hours | out-of-hours
calendar = "office"                  # the calendar `when` reads (default office)
throttle = "5m"                      # at most one message per key per 5 minutes (s | m | h | d)
throttle_key = ["run"]               # the fields of the key (default: the event and its subject)
to = ["requester", "assignee"]         # mail the accounts these fields of the event name (see below)
channels = ["oncall-pd", "ops-mail"]
channel_kinds = ["alertmanager"]     # and every channel of these kinds the central file has
runbook = "https://wiki.example/runbooks/{source}/{card}"   # the runbook link every notification of this route carries
```

`channel_kinds` names channel kinds (`alertmanager`, `pagerduty`, … — the `kind` words of the destinations); the route sends to every channel of those kinds the central file has.
None of them configured is no problem: the route takes the event and sends it nowhere (`no channel of kind alertmanager`).
A route needs `channels` or `channel_kinds`.

`runbook` is the link to the instructions for what the route tells about: every notification the route sends carries it as its field `runbook` — a line of a mail's and a chat message's body, a field of the structured destinations, `fields.runbook` in a message template.
`{name}` in the link is the event's field of that name (`{run}`, `{card}`, `{asset}`), `{source}` the family and `{kind}` what happened; the values are percent-encoded, a field the event does not carry is empty.
When several routes send one event, the link of the first route that names one is carried; an event that brings its own field `runbook` keeps it.
The link is http(s) without blanks; `aoex ntfr routes` names another as a problem.

An event pattern is a glob over the event's full name (`wfen.run.failed`) or its kind (`run.failed`): a bare kind selects that kind in every family.
A standard event stands for the kinds the families raise for it; a kind written with its family is that family's only.
An event no route takes goes nowhere — `send` says so and exits 0.
An event goes to each channel once, however many routes name it.

| standard event | the kinds it selects | about |
|---|---|---|
| `run.failed` | `run.failed` | a run ended in failure |
| `run.held` | `run.held` | a run was held by an operator |
| `sla.breach` | `sla.breach`, `sla.breached`, `sla.missed`, `icsf.incident.breached` | an SLA deadline was breached or missed |
| `sla.warning` | `sla.warning`, `sla.at-risk` | an SLA deadline is at risk |
| `restore.refused` | `restore.refused` | a restore was refused (malware, an incomplete scan, a legal hold) |
| `legal-hold.placed` | `legal-hold.placed` | a legal hold was placed |
| `legal-hold.released` | `legal-hold.released` | a legal hold was released |
| `approval.requested` | `approval.requested` | a four-eyes approval is waiting for a decision |
| `access.refused` | `access.refused` | a call was refused for missing rights or a missing approval |
| `trigger.dead-lettered` | `trigger.dead-lettered` | a trigger's start was not delivered after its retries (the dead-letter bus holds its event) |
| `desk.opened` | `icsf.incident.opened`, `icsf.problem.raised`, `icsf.change.drafted`, `icsf.request.submitted` | a service desk record was opened |
| `desk.assigned` | `icsf.incident.assigned`, `icsf.request.assigned`, `icsf.incident.escalated`, `icsf.request.escalated` | a service desk record was given to a person or a group |
| `desk.changed` | `icsf.incident.started`, `icsf.incident.reopened`, `icsf.problem.investigating`, `icsf.problem.known-error`, `icsf.change.submitted`, `icsf.change.scheduled`, `icsf.change.started`, `icsf.change.failed`, `icsf.change.rolled-back`, `icsf.request.failed` | a service desk record changed its state |
| `desk.commented` | `icsf.{incident,problem,change,request}.commented` | a comment was added to a service desk record |
| `desk.asked` | `icsf.incident.asked`, `icsf.request.asked` | the service desk asks the requester; the SLA clocks stand |
| `desk.answered` | `icsf.incident.answered`, `icsf.request.answered` | the requester answered the service desk |
| `desk.resolved` | `icsf.incident.resolved`, `icsf.problem.resolved`, `icsf.change.completed`, `icsf.request.fulfilled` | a service desk record was resolved |
| `desk.closed` | `icsf.incident.closed`, `icsf.problem.closed`, `icsf.request.cancelled` | a service desk record was closed |
| `desk.approval-asked` | `icsf.change.approval-asked`, `icsf.request.approval-asked` | a change or a request waits for its approvers |
| `desk.approval-decided` | `icsf.change.approved`, `icsf.change.rejected`, `icsf.request.approved`, `icsf.request.rejected` | a change or a request was approved or rejected |

`aoex ntfr events` lists them.
A family's own events are routed by their names (`moni.problem.escalated`, `mftr.partner.error`).

### Mail to the people of an event

`to` names fields of the event that hold accounts (`requester`, `assignee`, `approvers`; several accounts in one field are comma-separated).
The route's `smtp` channels then send one mail to each account's own address instead of to the channel's `to` list; its other channels are sent to as ever.
The address is read from the account plane (the realm of the global accounts, `aoex usrm list global-accounts`) at the moment of sending.
An address is in no log, no state file and no answer: the delivery is shown as `mail to anna`.
An account without an address is a reported problem, not a failed delivery; a realm that cannot be asked is a failed delivery (exit 1).
An event that names nobody is sent to nobody (`nobody to mail`).

```toml
[[route]]
name = "desk-people"
events = ["desk.opened", "desk.assigned", "desk.resolved", "desk.approval-asked"]
channels = ["ops-mail"]
to = ["requester", "assignee", "approvers"]
```

### A letter to one person outside

`send --letter-file FILE` sends one letter to a person who is no account of the estate, for example a customer of the shop who confirms a mail address.
The file is JSON, `{to, subject, text}`; `-` reads it from standard input, so neither the address nor the text stands on a command line.
The mail is that subject and that text alone: no severity, no event, no host of the estate.
It goes through the `smtp` channel `--mail-via` names, else the first one; the channel's own `to` is not read, and no route is asked.
The answer and an error hold neither the address nor the text; a server that refuses is shown by its step and its code (`RCPT TO: 550`).
A letter is in no delivery log and is not tried again: whoever sent it decides.

### A message sent again

`send --message-id ID` gives the message an id, the same at every attempt.
A channel that took the message is not sent it again; a second call goes only where the first failed, past the window and the throttle it has passed already.
`send --at TIME` says when the event happened: with an id, the route's window is judged by it, so a message that had to wait still reaches the route of its hour.
A fallback that stood in for a failed channel counts as arrived.
Ids are kept 35 days in the state file.

### The shipped routes

The notifier ships routes of its own; they join family ao's layer unless the central file has a route of the same name, and a family's file replaces one by name or switches it off (`off = true`).
`aoex ntfr routes --family F` lists them as `ao:<name>`.

| route | events | channels | about |
|---|---|---|---|
| `migr-alertmanager` | `migr.*` | `channel_kinds = ["alertmanager"]` | the migration family's events in Prometheus Alertmanager: every `alertmanager` channel of the central file; none configured, nothing is sent and nothing is said |
| `moni-servicenow` | `moni.problem.*` | `channel_kinds = ["servicenow"]` | moni's problems (opened, escalated, acknowledged, resolved) as tickets in ServiceNow: every `servicenow` channel of the central file; none configured, nothing is written there and nothing is said |
| `moni-jira-sm` | `moni.problem.*` | `channel_kinds = ["jira-sm"]` | the same for Jira Service Management |
| `moni-jira` | `moni.problem.*` | `channel_kinds = ["jira"]` | the same for a project of Jira that is no service project |
| `moni-bmc` | `moni.problem.*` | `channel_kinds = ["bmc"]` | the same for BMC Helix |
| `hlth-alertmanager` | `hlth.*` | `channel_kinds = ["alertmanager"]` | health in Prometheus Alertmanager, both scopes: AO health (`hlth.ao.check.warn`, `hlth.ao.check.fail`, the recovery `hlth.ao.check.pass`, a resolution) and provider health (`hlth.provider.check.*`); every `alertmanager` channel of the central file; none configured, nothing is sent and nothing is said; hlth's family file sends each scope its own way by those names (`hlth.ao.*` to the platform's on-call, `hlth.provider.*` to the estate's operations) |
| `hlth-admission` | `hlth.admission.*` | `channel_kinds` = every kind | a node that takes no new work (`hlth.admission.fail`, repeated while it lasts), a file system near that limit (`hlth.admission.warn`), the recovery (`hlth.admission.pass`, a resolution): every channel of the central file, whatever its kind; by mail (`smtp`) only what is critical and its end, at most one mail per cause and hour (`mail_min_severity = "critical"`, `mail_every = "1h"`); a route of the same name in the central file or in hlth's replaces it |

The Alertmanager URL is the `url` of a `[channel.<name>]` with `kind = "alertmanager"` in the central file:

```toml
[channel.alertmanager]
kind = "alertmanager"
url = "http://alertmanager:9093"
```

### Time windows

```toml
[calendar.office]
timezone = "Europe/Berlin"                   # an IANA name, daylight saving included (default UTC)
days = ["mon-fri"]                           # mon … sun, ranges allowed (default mon-fri)
hours = ["08:00-12:00", "13:00-18:00"]       # one range or several (default 08:00-18:00)
holidays = ["2026-12-24", "2026-12-25"]      # out of hours all day
```

`when = "in-hours"` sends only inside the calendar's hours, `when = "out-of-hours"` only outside them.
Two routes for the same event, one `in-hours` to mail and one `out-of-hours` to PagerDuty, page the on-call person only at night.

### Throttling and de-duplication

`throttle` holds a route back from sending the same key again inside the window: a flapping run reaches a channel at most once per window.
The key is the event's name and subject (`wfen.run.failed:r7`), or the values of the `throttle_key` fields.
The throttle is per route: another route of the same event counts on its own.

Two fields hold back only the route's mail, its other channels are told as ever:

```toml
[[route]]
name = "node-news"
events = ["hlth.admission.*"]
channels = ["ops-mail", "ops-chat"]
mail_min_severity = "critical"         # mail only from this severity on
mail_every = "1h"                      # at most one mail per cause and hour
```

- The cause is the event's dedup key.
- The end of something is mailed only when its beginning was.
- The first news of a cause is mailed at once; what follows within the window waits and comes as one mail when it is over (`2 more messages: …`), sent by `aoex ntfr deliver digests`. That mail starts the next window.
- hlth's agent sends what waits for its own news; for other families' routes with `mail_every`, run `deliver digests` on a schedule.

The state file keeps the throttles across processes (each `send` is its own process); a lock file next to it serialises writers.

Every event has a **dedup key**: `--dedup-key K`, else `<source>.<stem>:<subject>`.
The stem is the kind without its last segment (`problem` of `problem.opened`); the subject is the first present field of `run`, `sla`, `case`, `asset`, `partner`, `transfer`, `request`, `package`, `trigger` (moni: `<trigger>/<asset>`).
A trigger and its resolution share it: `moni.problem.opened` and `moni.problem.resolved` of the same problem are `moni.problem:disk/h1`.

### Trigger and resolve

![A resolve goes where its trigger went](../diagrams/kinds/img/nt-resolve.svg)

The picture shows a trigger that opens an alert and the resolve that closes it.

An event is a *trigger* or a *resolve* (`--action trigger | resolve`).
A kind ending in `.resolved`, `.released`, `.recovered` or `.cleared` is a resolve by default.
A resolve goes where its trigger went: a route's pattern of the same stem takes it (`run.failed` takes `run.recovered`), its severity floor does not hold it back, and it passes the time window and the throttle.
PagerDuty, Opsgenie/JSM, Splunk On-Call, Alertmanager and the service desks close what the trigger of the same dedup key opened; the other destinations carry it as a message headed `[RESOLVED]`.

### Message templates

A **template** words what a channel gets: its title (the mail's subject after the `[AO] [<severity>]` mark, the chat message's head) and its text (the body above the fields), in MiniJinja.
The layout of a destination (Block Kit, an Adaptive Card, a PagerDuty summary) stays the destination's.

```toml
[template.short]
title = "{{ severity_word }}: {{ title }} ({{ fields.run }})"
text  = "{{ text }}{% for k, v in fields | items %}\n{{ k }}: {{ v }}{% endfor %}"
kinds = ["twilio", "sns", "ntfy"]      # the default of these channel kinds
lang  = "de"                           # en (default) | de: the words of severity_word and action_word

[[route]]
events = ["run.failed"]
channels = ["ops-chat"]
template = "short"                     # everything this route sends
```

- Which template a delivery uses: the route's `template`, else the template whose `kinds` names the channel's kind, else none (the event as the family wrote it).
- What a template reads: `event`, `source`, `kind`, `severity`, `severity_word`, `action`, `action_word`, `title`, `text`, `fields`, `labels`, `link`, `host`, `at`, `dedup_key`, `channel`, `channel_kind`.
- A part a template leaves out (`title` or `text`) stays as it was.
- A template that cannot be compiled, a `lang` other than `en` or `de`, a `kinds` entry that is no channel kind and a route naming a template that is not there are refused when the file is read (`aoex ntfr channels` names them).
- A template that fails on one event (a missing field, its step limit) leaves that event as it was; the delivery's detail says why.
- `aoex ntfr send … --dry-run true` shows what each channel would get (`rendered`: the template, the title, the text).

### Silences, maintenance windows and inhibition

Three things hold an event back before any route sends it, for every family's events; a resolution is never held back.

| what | how it is kept | what it holds back |
|---|---|---|
| a **silence** | `aoex ntfr add silence --event GLOB --match FIELD=GLOB --from T --to T \| --for 2h`, `list silences`, `remove silence --id sil-<n>`; kept beside the state (`$AO_DATA/state/ntfr/silences.json`), an ended one 30 days | the events of its `--event` globs whose fields match every `--match`, from … to |
| a **maintenance window** of moni | `aoex moni create maintenance-window` — moni's `$AO_HOME/config/moni/maintenance.yaml` (setting `moni.watch.maintenance`, `AO_MONI_WATCH_MAINTENANCE`); read only by ntfr | every event about an asset it covers while an occurrence lasts: the event's `asset` field, else its `host`, `node` or `target` field, else the host that raised it, starts with the window's asset prefix |
| **inhibition** | `[[inhibit]]` in the central file | while an alert of the `source` events with at least `source_min_severity` (default critical) is open, the `target` events with the same values of the `equal` fields |

```toml
[[inhibit]]
source = ["moni.problem.*"]
source_min_severity = "critical"
target = ["moni.problem.*", "run.failed"]
equal = ["asset"]
```

- A held-back event is sent nowhere; `send` and `routes --event` say why: `silenced by sil-3`, `in maintenance (moni window mw-1)`, `inhibited by moni.problem:down/h1`.
- Inhibition reads the alerts open in the notifier's state (kept while `[[inhibit]]` rules exist; an alert without its resolution is forgotten after a day).
- A silence that matches everything (no `--event`, no `--match`) and one whose end is over are refused.

### Digests and groups

A route with `digest` or `group_by` sends nothing at once: it gathers its events, and `aoex ntfr deliver digests` (scheduled every minute, like `escalate notices`) sends each gathering whose window is over as **one** message.

```toml
[[route]]
name = "night-digest"
events = ["run.failed", "sla.warning"]
channels = ["ops-mail"]
digest = "15m"                         # every event of 15 minutes in one message

[[route]]
name = "by-asset"
events = ["moni.problem.*"]
channels = ["ops-chat"]
group_by = ["asset"]                   # one message per asset
group_wait = "1m"                      # gathered for a minute (default 30s)
```

- The message: the title says how many events and of which group (`3 events for asset=h1 (route by-asset)`), the text lists them (time, severity, event, title; at most 200, the rest counted), the severity is the highest of them; a group's message carries the group's fields; the route's `template` words it.
- A resolution is gathered like a trigger (its line says `resolved`).
- Silences, the time window and the throttle are judged when an event arrives; `send` says `gathered into its digest (2 so far, due …)`.
- A digest is kept for the channels it did not reach and tried at the next run, up to 35 days; a channel it reached does not get it again; `deliver digests --dry-run true` shows the ones due.
- `digest` and `group_by` exclude each other; a gathering route cannot escalate.

### Told later

What a silence, a maintenance window, an inhibiting alert or the route's own hours hold back is not told.
A route with `later = true` tells it when that is over, if the problem is still open: neither its resolution nor an acknowledgement has come.

```toml
[[route]]
name = "db"
events = ["moni.problem.*"]
channels = ["ops-chat"]
later = true                           # told when the silence ends
```

- `aoex ntfr deliver digests` (every minute) sends it, once, by this route alone; `--dry-run true` shows what is due.
- Set it for events that have an end. A report or a failed run has none: it would come late.
- An event waits up to 35 days.

## Destinations

![When a failed delivery is tried again](../diagrams/kinds/img/nt-retry.svg)

The table shows when a delivery to a web destination is tried again.

Every destination is a `[channel.<name>]` with a `kind`.
A secret is a reference; every web destination takes `timeout_secs` (default 10) and `retries` (default 2, with a growing pause, `Retry-After` up to 5 s honoured): a connection that was not made, 408, 429 and a 5xx are tried again.
After a time-out, a broken connection, 502 or 504 the message may have arrived: it is sent again only where the destination takes a key against doubles (PagerDuty, Opsgenie, Splunk On-Call, Alertmanager, a PUT, a webhook with an `Idempotency-Key`).
A redirect is an error: write the new address into the file.
A missing key is named when the file is read (`missing field routing_key`, `` `from` (a sending number) or `messaging_service_sid` is missing ``).

| kind | transport | payload | resolve |
|---|---|---|---|
| `smtp` | SMTP: `tls = none \| starttls \| tls` (default `starttls`, port 587; `tls` 465; `none` 25), AUTH PLAIN; no `host` = the local mail relay (127.0.0.1:2525, no TLS, no login) | a text mail: subject `[AO] [<severity>] <title>`, the body, the fields | a mail `[AO] [resolved] …` |
| `webhook` | HTTP POST JSON; `token` → `Authorization: Bearer`; `hmac_secret` → `X-AO-Timestamp` + `X-AO-Signature: sha256=<hex HMAC-SHA256 of "<timestamp>.<body>">`; plain `headers` | the event: `event`, `source`, `kind`, `severity`, `action`, `dedup_key`, `title`, `text`, `fields`, `link`, `at`, `host` | the event with `action: resolve` |
| `slack` | an incoming webhook | Block Kit: header, text, up to 10 fields, a context line, an *Open* button; `text` is the fallback | a message |
| `teams` | a Teams workflow's "When a Teams webhook request is received" URL (Workflows / Power Automate) | a message with an Adaptive Card 1.4 (title in the severity's colour, text, a fact set, an *Open* action) | a message |
| `mattermost` | an incoming webhook | the head as text, one attachment with the colour, the body and the fields | a message |
| `google-chat` | a Google Chat space's incoming webhook (`…/v1/spaces/<space>/messages?key=…&token=…`); `thread = true` sends `threadKey` = the dedup key with `messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD` | `text` = the head (the fallback) and one `cardsV2` card: header (head; event, host, time), the head in the severity's colour, the text, the fields as decorated texts, an *Open* button | a message (with `thread = true` in the trigger's thread) |
| `rocketchat` | a Rocket.Chat incoming webhook integration (`…/hooks/<id>/<token>`); optional `channel`, `alias`, `emoji`, `avatar` | the head as text, one attachment with the colour, the body, the fields, the link as title link | a message, green |
| `discord` | a Discord channel webhook (`https://discord.com/api/webhooks/<id>/<token>`); optional `username`, `avatar_url`, `thread_id` | the head as content, one embed: title, text, up to 25 inline fields, the colour as a number, footer (event, host), timestamp, the link; mentions off | a message, green |
| `telegram` | the Bot API: `POST <url>/bot<bot_token>/sendMessage` (`url` default `https://api.telegram.org`); `bot_token` by reference (never shown: an error names `<bot_token>`), `chat_id` a number or `@channelname`, optional `message_thread_id` | HTML: the head bold, the text, up to 20 fields, the event line, an *Open* link; info events come silently | a silent message |
| `matrix` | client-server API: `PUT /_matrix/client/v3/rooms/<room>/send/m.room.message/<txn>`, Bearer access token; an alias `#name:server` is resolved first | `m.text` with an HTML `formatted_body` | a message |
| `pagerduty` | Events API v2 (`url` default `https://events.pagerduty.com/v2/enqueue`) | `trigger` with summary, severity, source, component = family, the fields as custom details, `dedup_key` | `resolve` of the dedup key |
| `opsgenie` | Alerts API, `Authorization: GenieKey`; `flavor = jsm` (Jira Service Management Operations, `https://api.atlassian.com/jsm/ops/integration` — the one to write) or `opsgenie` (default `https://api.opsgenie.com`, EU `https://api.eu.opsgenie.com`; Opsgenie's support ends on 2027-04-05 and `aoex ntfr channels` says so of every such channel) | an alert: message, alias = dedup key, description, details, entity = subject, priority P1 critical · P2 error · P3 warning · P5 info, team responders, tags | close by alias |
| `splunk-oncall` (also `victorops`) | the REST endpoint integration: `POST <url>/<api_key>/<routing_key>` (`url` default `https://alert.victorops.com/integrations/generic/20131114/alert`); `api_key` by reference (never shown), `routing_key` plain | `message_type` CRITICAL critical and error · WARNING warning · INFO info, `entity_id` = the dedup key, `entity_display_name` = the title, `state_message` = the body, `state_start_time`, `host_name`, `monitoring_tool` AO, `alert_url` = the link, the fields as `ao_field_<name>` | `message_type` RECOVERY of the same `entity_id` |
| `alertmanager` | `POST <url>/api/v2/alerts`; Bearer `token` or `username` + `password` | one alert: labels `alertname` = `<family>.<stem>`, `family`, `severity`, `dedup_key`, `instance`, the event's label fields (`--label`; without them `subject`) and the channel's `labels`; annotations summary, description, event, fields; `endsAt` now + `active_hours` (default 24) | the same labels with `endsAt` = now (the opening severity kept in the state) |
| `twilio` | Programmable Messaging, `POST /2010-04-01/Accounts/<sid>/Messages.json`, basic auth | an SMS per number (≤ 300 characters: head, subject, family, host) | an SMS `[RESOLVED] …` |
| `sns` | AWS SNS `Publish`, signed with SigV4 (`https://sns.<region>.amazonaws.com/`) | an SMS per number (`AWS.SNS.SMS.SMSType` Transactional by default, optional sender id), or a message to `topic_arn` | a message |
| `ntfy` | JSON publish to the server (default `https://ntfy.sh`); Bearer `token`, `username` + `password`, or anonymous | topic, title, body, priority 5 critical · 4 error · 3 warning · 2 info, tags, click = the link | priority 2, a check-mark tag |
| `gotify` | `POST <url>/message`, `X-Gotify-Key` = the application token | title, body, priority 10 · 8 · 5 · 2, the link as click URL | priority 2 |
| `splunk-hec` | Splunk's HTTP Event Collector: `POST <url>/services/collector/event` (a `url` already ending in `/services/collector…` is used as it is), `Authorization: Splunk <token>` | `time` (epoch seconds), `host`, `source` (default `ao`), `sourcetype` (default `ao:notification`), `index` (default: the token's), the event JSON as `event` | the event with `action: resolve` |
| `syslog` | RFC 5424 over `transport = udp` (default, port 514), `tcp` (octet counting) or `tls` (RFC 5425, port 6514; `ca_file` for a private CA) | `<PRI>1 time host ao pid <event> [ao@32473 event= severity= action= dedup= <fields>] <head — text>`; `format = "cef"` puts a CEF record in the message part | severity notice, `action="resolve"` |
| `snmp` | an SNMP notification over UDP (`address` host:port, default port 162): `version = "2c"` (default) with a `community`, or `version = "3"` with a `user` of the user-based security model — `auth_protocol` sha256 (default), sha512 or sha1 with `auth_password`, AES-128 privacy with `priv_password`, this sender's `engine_id` in hex (default: the enterprise number and the host's name); `inform = true` sends an InformRequest that waits for the station's Response (`timeout_secs`, `retries`; version 2c) | an SNMPv2-Trap: `sysUpTime.0`, `snmpTrapOID.0` = `<enterprise_oid>.0.1`, and the objects `<enterprise_oid>.1.1.0` … `.1.10.0`: family, event, severity (1 info · 2 warning · 3 error · 4 critical), title, text, host, time, dedup key, link, fields (`name=value; …`); `enterprise_oid` default `1.3.6.1.4.1.32473.1` (the documentation enterprise number: set your own subtree); the MIB is `specs/mibs/AO-NOTIFICATION-MIB.txt` | `snmpTrapOID.0` = `<enterprise_oid>.0.2` with the same dedup key |

### The service desks (the add-on `ntfr.enterprise`)

The service desk destinations come with the Standard edition.
In the open source edition such a channel is shown with that note and sends nothing; every other channel works.

| kind | transport | a ticket | resolve |
|---|---|---|---|
| `broker` | a bus of the workflow engine (`aoex wfen send broker`; `bus`, default `estate`): a trigger that reads the bus starts a card | an event of the type `ao.notice.<family>.<kind>` with the notice as its payload and its subject; the event's id is the message's id, else the dedup key with the moment, so a notice sent again starts nothing twice. A trigger on `ao.notice.*` whose card fails and is told of again would start itself: name the types it is for |
| `icsf` | AO's own ICT service management: `via = cli` (`aoex-icsf open \| add note \| resolve incident`, `AO_ICSF_BIN`) or `via = rest` (icsf's REST API, a service account's session token) | an incident `[AO <event>] <title>` by the channel `alert` (requester: the event's source), impact × urgency high × high critical · high × medium error · medium × medium warning · low × low info, the channel's service, CI (else the event's `ci` field), category (else the event's `category` field) and assignee; one incident per dedup key — a repeat or a new member of a correlated group (moni's `moni.group:<id>`) is a note on it; an `icsf.*` event is never sent (a loop) | resolves the incident with a note when the last member resolves; before that, a note |
| `servicenow` | the instance's REST API: `mode = event` (default; Event Management, `POST /api/global/em/jsonv2`) or `mode = incident` (the Table API, `/api/now/table/incident`); `instance` + `username` + `password` (basic) or `token` (OAuth bearer), or `connection` = a prvd connection of type `servicenow` | event: source `AO`, event_class `AO <family>`, node and resource from the `asset` field, metric_name = the trigger, type = the event, message_key = the dedup key, severity 1 critical · 2 error · 4 warning · 5 info (`severity` overrides), the fields, the link and the assignment group in additional_info; incident: `[AO <event>] <title>`, impact/urgency 1/1 critical · 1/2 error · 2/2 warning · 3/3 info (`impact_urgency` overrides), correlation_id = the dedup key, contact type monitoring, the assignment group (`assignment_groups` by family, else `assignment_group`, else the instance's assignment rules), `caller`, `category`, the event's `ci` field as cmdb_ci; one incident per dedup key — a repeat or a new group member is a work note, a lost state finds the open incident by its correlation_id; an acknowledgement in AO is a work note (an alert: `acknowledged`); a `servicenow.*` event or an acknowledgement by `servicenow` is never sent (a loop) | event: severity 0 (Clear) of the same message_key; incident: state 6 with `close_code` (default `Solved (Permanently)`) and close notes — when the last member resolves |
| `jira-sm` | Jira's REST API v2 (Cloud: `username` + API `token`; Data Center: a personal access `token`) | an issue of the service `project`: `[AO <event>] <title>`, `issue_type` (default `[System] Incident`), the priority of the severity (`priority` overrides), `fields` for what the project demands; notes are internal comments | the transition into a status of the category done (`transition` names one), with `resolution` where it asks for one |
| `jira` | the same API and the same login | the same issue in a project that is no service project: `issue_type` (default `Task`), notes are plain comments | the same transition |
| `bmc` | the BMC Helix platform's REST API; a token of `username` + `password`, given back after the call | an incident for the person `first_name` `last_name`, impact and urgency of the severity, `values` for what the desk demands (company, support group); notes are work log entries | status Resolved with `status_reason` and a resolution |

ONE TICKET PER ALERT: the notifier keeps a record per alert and lets one notification of it through at a time; a new ticket is opened only when neither the record nor the desk itself has an open one.
The request that opens a ticket is never repeated by itself: after an answer that did not arrive the next notification looks in the desk first.
A repeat, or another member of a correlated group, is a note on the ticket; it is closed when the last member resolves.
`aoex ntfr list tickets` lists the open ones.

The older `kind = "chat"` with `flavor = slack | mattermost | teams` is the same as the three kinds.
`channels` notes a Teams URL of an Office 365 connector (`*.webhook.office.com`): Microsoft retires these connectors; a Teams workflow's URL replaces it.

### An example per destination

```toml
[channel.mail]
kind = "smtp"
from = "AO <noreply@aomation.net>"
to = ["ops@example.com"]
```

- An smtp channel that names no `host` submits to the local mail relay of the node (family mail, `mail`): 127.0.0.1:2525, no TLS, no login; the relay delivers it directly or through the estate's provider.
- `--mail-to` without any smtp channel uses the relay too, from `AO <noreply@<node>>`.
- A login (`username`, `password`) needs a `host`: the relay takes none.

```toml
[channel.ops-mail]
kind = "smtp"
host = "mail.example.com"
port = 587
tls = "starttls"
from = "AO <ao@example.com>"
to = ["ops@example.com"]
username = "ao"
password = "file:$AO_HOME/config/ntfr/smtp.secret"

[channel.siem-hook]
kind = "webhook"
url = "https://hooks.example.com/ao"
token = "env:AO_NOTIFY_HOOK_TOKEN"
hmac_secret = "file:$AO_HOME/config/ntfr/hook.hmac"

[channel.ops-slack]
kind = "slack"
url = "env:AO_NOTIFY_SLACK_URL"
channel = "#ops"
username = "AO"

[channel.ops-teams]
kind = "teams"
url = "env:AO_NOTIFY_TEAMS_WORKFLOW_URL"

[channel.ops-mm]
kind = "mattermost"
url = "env:AO_NOTIFY_MATTERMOST_URL"
channel = "ops"

[channel.ops-matrix]
kind = "matrix"
homeserver = "https://matrix.example.com"
room = "#ops:example.com"
access_token = "file:$AO_HOME/config/ntfr/matrix.token"

[channel.oncall-pd]
kind = "pagerduty"
routing_key = "env:AO_NOTIFY_PD_KEY"

[channel.oncall-og]
kind = "opsgenie"
flavor = "jsm"
api_key = "file:$AO_HOME/config/ntfr/jsm.key"
teams = ["platform"]
# the way back (sync acknowledgements): the JSM Operations REST API
cloud_id = "<the site's cloud id>"
api_user = "ops-reader@example.com"
api_token = "file:$AO_HOME/config/ntfr/jsm-read.token"

[channel.prom-am]
kind = "alertmanager"
url = "http://alertmanager.example.com:9093"
labels = { team = "platform" }

[channel.oncall-sms]
kind = "twilio"
account_sid = "AC0123456789abcdef0123456789abcdef"
auth_token = "env:AO_NOTIFY_TWILIO_TOKEN"
from = "+15005550006"
to = ["+4915100000000"]

[channel.oncall-sns]
kind = "sns"
region = "eu-central-1"
access_key_id = "env:AWS_ACCESS_KEY_ID"
secret_access_key = "env:AWS_SECRET_ACCESS_KEY"
phone_numbers = ["+4915100000000"]

[channel.phone-push]
kind = "ntfy"
url = "https://ntfy.example.com"
topic = "ao-alerts"
token = "env:AO_NOTIFY_NTFY_TOKEN"

[channel.gotify]
kind = "gotify"
url = "https://gotify.example.com"
token = "env:AO_NOTIFY_GOTIFY_TOKEN"

[channel.ops-gchat]
kind = "google-chat"
url = "env:AO_NOTIFY_GCHAT_URL"
thread = true

[channel.ops-rocket]
kind = "rocketchat"
url = "env:AO_NOTIFY_ROCKETCHAT_URL"
channel = "#ops"
alias = "AO"

[channel.ops-discord]
kind = "discord"
url = "env:AO_NOTIFY_DISCORD_URL"
username = "AO"

[channel.ops-telegram]
kind = "telegram"
bot_token = "file:$AO_HOME/config/ntfr/telegram.token"
chat_id = -1001234567890

[channel.oncall-vo]
kind = "splunk-oncall"
api_key = "env:AO_NOTIFY_VO_KEY"
routing_key = "platform"
# the way back (sync acknowledgements): the public API
api_id = "env:AO_NOTIFY_VO_API_ID"
api_token = "env:AO_NOTIFY_VO_API_KEY"

[channel.siem-hec]
kind = "splunk-hec"
url = "https://splunk.example.com:8088"
token = "env:AO_NOTIFY_HEC_TOKEN"
index = "ao"

[channel.siem-syslog]
kind = "syslog"
address = "siem.example.com:6514"
transport = "tls"
format = "cef"
facility = "local3"

[channel.nms]
kind = "snmp"
address = "nms.example.com:162"
version = "3"
user = "ao"
auth_protocol = "sha256"
auth_password = "env:AO_NOTIFY_SNMP_AUTH"
priv_password = "env:AO_NOTIFY_SNMP_PRIV"
enterprise_oid = "1.3.6.1.4.1.32473.1"

[channel.icsm]
kind = "icsf"
via = "rest"
url = "https://icsf.example.com:<port>"
token = "file:$AO_HOME/config/ntfr/icsf-notifier.session"
service = "batch"
assignee = "ops"
category = "monitoring"
```

### ServiceNow: the two-way link

A `servicenow` channel takes moni's problems through the shipped route `moni-servicenow`; nothing is written to ServiceNow without such a channel.
The integration account needs the roles `evt_mgmt_integration` (events, mode `event`) or `itil` (incidents, mode `incident`) and read access to `em_alert` / `incident` for the way back.

```toml
[channel.snow]
kind = "servicenow"
connection = "snow-prod"            # a prvd connection of type servicenow, or:
# instance = "acme.service-now.com"
# username = "ao.integration"
# password = "env:AO_SNOW_PASSWORD"
mode = "incident"                    # event (default) | incident
assignment_groups = { moni = "Monitoring" }
# assignment_group = "Service Desk"  # none = the instance's assignment rules
# severity = { warning = 3 }         # Event Management severity per AO severity
# impact_urgency = { info = [3, 3] } # incident impact and urgency per AO severity
# caller = "ao.integration"
# close_code = "Solved (Permanently)"
```

The prvd connection lives at `$AO_HOME/config/ntfr/connections/servicenow/<name>.yaml` (else `$AO_HOME/config/connections/servicenow/<name>.yaml`): `instance_url`, `auth_method` (`basic` or `oauth` — client credentials against `/oauth_token.do` with `client_id`), `user`, and the secrets `password` / `client_secret` only as `<secret>_env` or `<secret>_file`.

The address of the instance (`instance`, `instance_url`) is a host name or an `https://` address. Plain `http://` is taken only for a test on the same machine (`127.0.0.1`, `localhost`, `[::1]`). A destination set up with `http://` to another host does not deliver and says why: change it to `https://`.

### Jira Service Management, Jira and BMC Helix

```toml
[channel.jira]
kind = "jira-sm"
url = "https://acme.atlassian.net"
project = "ITSM"
username = "ao@acme.example"          # Jira Cloud; Data Center takes the token alone
token = "env:AO_JIRA_TOKEN"
# issue_type = "[System] Incident"
# priority = { critical = "Highest" }
# fields = { customfield_10010 = "itsm/incident" }   # the request type, for example
# transition = "Resolve"

[channel.plant]
kind = "jira"                         # any other project: a Task with plain comments
url = "https://acme.atlassian.net"
project = "PLANT"
username = "ao@acme.example"
token = "env:AO_JIRA_TOKEN"
# issue_type = "Bug"

[channel.helix]
kind = "bmc"
url = "https://acme-restapi.onbmc.com"
username = "ao"
password = "env:AO_BMC_PASSWORD"
first_name = "Ada"                    # the person the incident is for
last_name = "Byron"
# values = { Company = "Acme", "Assigned Support Group" = "Monitoring" }
```

Check these three against your own instance before you rely on them (`aoex ntfr test --channel jira`): they are tested against stand-ins only.

- `jira-sm`: the property that makes a comment internal (`sd.public.comment`) is not confirmed against an instance.
- `bmc`: creating, changing and the work log follow BMC's documentation; the login path, the search's syntax and the values of the service type and the reported source are not confirmed against an instance.

### The way back from PagerDuty, Opsgenie, Jira Service Management, Splunk On-Call and Alertmanager

`aoex ntfr sync acknowledgements` (on a schedule, every minute) reads back every alert a PagerDuty, Opsgenie (JSM included), Splunk On-Call or Alertmanager channel holds open.
PagerDuty: REST API v2 "List incidents" (`GET /incidents?incident_key=<dedup key>&date_range=all`) with the channel's `api_token` (a REST API key with read access, by reference; `api_url` default `https://api.pagerduty.com`); no `api_token` = not read back, said so.
Opsgenie: Alert API "Get alert" (`GET /v2/alerts/<dedup key>?identifierType=alias`) with the channel's `api_key` (the API integration needs read access).
Jira Service Management (`flavor = "jsm"`): JSM Operations REST API "Get alert by alias" (`GET <api_url>/api/<cloud_id>/v1/alerts/alias?alias=<dedup key>`, `api_url` default `https://api.atlassian.com/jsm/ops`) with basic auth of `api_user` and `api_token` (an Atlassian API token by reference; scope `read:ops-alert:jira-service-management`); the integration key cannot read — without the three the alert is not read back, said so.
JSM's `status` `acked` (or `acknowledged: true`) is acknowledged, `closed`/`resolved` resolved; the person is the alert's `owner` (the display name of who took it — JSM names no acknowledger in the alert itself).
Splunk On-Call: the public API's incident list (`GET <api_url>/api-public/v1/incidents`, `api_url` default `https://api.victorops.com`) with the channel's `api_id` and `api_token` (an API id and key by reference); the incident whose `entityId` is the dedup key, its `currentPhase` `ACKED` or `RESOLVED`, the person and the message of its last transition; without the two the alert is not read back, said so.
Alertmanager: `GET /api/v2/alerts?filter=dedup_key="<key>"`; a silence over the alert is its acknowledgement, by the silence's `createdBy` with its `comment` (`GET /api/v2/silence/<id>`).
The state read back is kept on the alert; an acknowledgement there acknowledges the open notices of the dedup key (their escalation stops) and — once — the AO problems it stands for, through `aoex moni acknowledge problem` with the tool and the person as the comment (`acknowledged in PagerDuty (pd) by Alice`).
A resolution made there is noted on the AO problem — once, through `aoex moni add note` (`resolved in Splunk On-Call (vo) by bob`): the problem itself ends when moni's own check recovers.
A correlated group is one alert there: its members come under one dedup key, and the alert ends with the last of them, not with the first recovery.
`--dry-run` reads and shows what would be acknowledged or noted; nothing is acknowledged, noted or kept.

### The way back from the service desks

`aoex ntfr sync tickets` (on a schedule, every minute) reads every open ticket and keeps its number and state.
Once somebody works on it in the desk (in progress, assigned, an alert acknowledged), or it is done there, the AO problems it stands for are acknowledged — once, in the desk's name, with the number and state as the comment (`ServiceNow INC0010042: In Progress (assigned to Beth Anglin)`), through `aoex moni acknowledge problem` (`AO_MONI_BIN`).
The AO problem resolves when its check recovers; a ticket closed in the desk before that is said in the comment.
`sync tickets --dry-run` reads the desks and shows what it would acknowledge; nothing is acknowledged or kept.
`send --dry-run` shows the request a service desk would get (`payloads`: method, URL, body — never a credential).

## The delivery log, the fallback, a channel that keeps failing

![A channel that keeps failing](../diagrams/kinds/img/nt-fallback.svg)

The picture shows how a channel comes to count as failing and how it leaves that state.

Every delivery is kept: one JSON line in `$AO_DATA/state/ntfr/deliveries/deliveries-YYYY-MM-DD.jsonl` (beside the state file; `AO_NOTIFY_LOG` names another directory).
A record holds the time, the event, its severity, action and dedup key, the subject, the route, the channel and its kind, ok or not, what the far end said or why it failed.
A fallback delivery names the channel it stood in for; an escalation's delivery names the policy, the level and the person.
`AO_NOTIFY_LOG_DAYS` days are kept (default 30); older day files go when a new day's file is begun.
`aoex ntfr list deliveries` shows the log (`--failed`, `--channel`, `--since`).

The events of enterprise asset management (plnt, aspm, asrm, mntc, work, wlph) are kept too, whether a route took them or not: one JSON line in `events/events-YYYY-MM-DD.jsonl` beside the state file.
A line is an event of the correlator, `{id, at, attrs}`: `aoex eamp list correlations` folds them, and `aoex crlt correlate` reads the file as it is.
It holds the event's name, severity, title, dedup key and named facts, not its body.
`AO_NOTIFY_EVENT_FAMILIES` names other families; the events of a family that is not named are not kept, because their facts may be meant for one person (an invitation link).

A route may name `fallback = ["<channel>", …]`: when one of its deliveries fails, the notification goes to the fallback channels too, each once; the failed delivery is still reported (exit 1).

The state counts each channel's failures in a row; a good delivery ends the row.
A channel that failed `AO_NOTIFY_FAILING_AFTER` times in a row (default 3) KEEPS FAILING: `aoex ntfr list failing-channels` says so, and moni's platform watch opens the problem `ntfr-channel-failing@<channel>` (warning) until the channel delivers again.

```toml
[[route]]
name = "problems"
events = ["moni.problem.*"]
channels = ["pd"]
fallback = ["ops-mail"]
```

## On call and escalation

![An example of an escalation in three levels](../diagrams/kinds/img/nt-escalation.svg)

The picture shows an example with three levels: each level is told when its wait is over and nobody acknowledged.

The central file may name PEOPLE with the channels that reach them, ROTAS of people in turn, and ESCALATION POLICIES of levels.
A rota: `timezone`, `members` (in turn), `turn` (`week` or `day`), `handover` (local `HH:MM`, default `09:00`), `start` (the date the first member's first turn begins), and `[[rota.<name>.override]]` stand-ins (`member`, local `from` and `to`).
The turns follow the wall clock: a hand-over stays at its local time across a daylight-saving change.
A policy's levels: each a `rota` (its person on duty at the time it is told) or `channels`, and `after` (since the notice opened; `0m` = at once); the waits rise from level to level.
A route names a policy with `escalation = "<policy>"`: a trigger goes to level 0 at once and opens a NOTICE (one per policy and dedup key); `aoex ntfr escalate notices` (on a schedule, every minute) tells the next level once its wait is over, while nobody acknowledged.
A level that reached nobody (every delivery failed, nobody on duty) is told again at the next run; the next levels keep their times.
A notice whose policy is not in the file any more is an error of every run until the policy is back or the notice is closed.
An acknowledgement stops it: `aoex ntfr acknowledge notice --dedup-key K`, an event of the same dedup key whose kind ends in `.acknowledged` (moni's `moni.problem.acknowledged`), or one read back by `sync acknowledgements`.
The resolution goes to every level the notice told and closes it; a resolved notice is kept a week.
A stand-in needs no edit of the file: `aoex ntfr add override --rota ops --member bob --from 2026-12-24T00:00 --to 2026-12-27T00:00` takes the duty at once, `aoex ntfr list overrides` shows every stand-in with who put it in, `aoex ntfr remove override --id ovr-1` gives the duty back.
The stand-ins put in by command are kept beside the notifier's state (`overrides.json`); where two cover the same time, the one put in last holds, before those of the file.
`aoex ntfr show on-call` says who is on duty and why; `aoex ntfr list notices` shows each notice's level, person and acknowledgement.

```toml
[person.alice]
channels = ["sms-alice"]
[person.bob]
channels = ["sms-bob"]

[rota.ops]
timezone = "Europe/Berlin"
members = ["alice", "bob"]
turn = "week"
handover = "09:00"
start = "2026-12-07"

[[rota.ops.override]]
member = "bob"
from = "2026-12-24T00:00"
to = "2026-12-27T00:00"

[escalation.ops]
levels = [ { rota = "ops" }, { channels = ["ops-lead"], after = "15m" } ]

[[route]]
name = "problems"
events = ["moni.problem.*"]
min_severity = "error"
escalation = "ops"
```

### A person's own rules: urgency, delay, quiet hours

Without rules a person is told through `channels`, at once.
With rules, each rule names channels, a `min_severity` and optionally `after`: a rota's escalation level tells the person through the rules the event's severity reaches — those without `after` at once, the others through `aoex ntfr escalate notices` once `after` has passed since the level reached the person, while nobody acknowledged (each once).
Quiet hours (`from`, `to` local `HH:MM`, over midnight when `to` is before `from`; `timezone`; `min_severity`, default critical): an event below it is not sent to the person then; the route's own channels still get it.

```toml
[[person.alice.rule]]
channels = ["alice-push"]
min_severity = "warning"
[[person.alice.rule]]
channels = ["alice-sms"]
min_severity = "critical"
after = "5m"

[person.alice.quiet]
from = "22:00"
to = "07:00"
timezone = "Europe/Berlin"
min_severity = "critical"
```

The person keeps them by command too, without the file: `aoex ntfr add contact-rule --person alice --channel alice-sms --min-severity critical --after 5m`, `remove contact-rule --id cr-1`, `list contact-rules [--person alice]`, `add quiet-hours --person alice --from 22:00 --to 07:00 --timezone Europe/Berlin`, `remove quiet-hours --person alice`.
They lie beside the notifier's state (`contact-rules.json`): kept rules stand beside the file's, kept quiet hours replace the file's.
Editing them in the GUI's person view is not built.

### Acknowledge from the phone: the signed link

With `[acklink]` in the central file, a trigger that opens a notice carries the field `acknowledge`: a link `<base_url>?t=<token>`.
Mail, chat and SMS show it among the fields; an ntfy message gets an *Acknowledge* button.
An escalation level told later gets a link of its own, for its person.

```toml
[acklink]
base_url = "https://ao.example.net/ntfr/ack"   # https (plain http only on the loopback)
key = "file:$AO_HOME/config/ntfr/ack.key"       # by reference; at least 32 bytes
ttl = "4h"                                      # how long a link works (default 4h)
```

- The token is `<payload>.<signature>` in base64url: the payload names the dedup key, the person told and the end of its life; the signature is HMAC-SHA256 with the key.
- A token whose signature does not hold, or whose time is over, acknowledges nothing.
- `aoex ntfr acknowledge link --token T` acknowledges every open notice of the token's dedup key, by the person the link names (or `--by`); `--dry-run true` checks it and shows the notices.
- The listener (`aoex ntfr serve`) answers the link: `GET /ack?t=…` shows a page that asks, its `POST` acknowledges — a chat's link preview never acknowledges.
- Answering the link in the GUI daemon (`/api/v1/notify/ack`) is not built.

## Alert intake: third-party alerts into the routes

An `[intake.<name>]` lets another tool hand its alerts to the same routes, rotas, escalation, silences and templates as AO's own events.

```toml
[intake.prom]
format = "alertmanager"                 # alertmanager | json | mail
source = "prom"                         # the name its events carry (routes: "prom.*")
key = "env:AO_NOTIFY_INTAKE_PROM"       # by reference: the listener's shared secret

[intake.zabbix-mail]
format = "mail"
source = "zbx"
```

| format | what one message holds | the events |
|---|---|---|
| `alertmanager` | Alertmanager's webhook (version 4) | one per alert: `<source>.alert.firing` or `.alert.resolved`; severity from the `severity` label (else warning); title = the `summary` annotation (else the alertname); text = `description`; the labels as label fields; the link = `generatorURL`; dedup key `<source>.alert:<fingerprint>` |
| `json` | one event or a list: `title` (required), `kind` (default `alert.firing`), `severity`, `text`, `fields`, `labels`, `link`, `action`, `dedup_key` | the source is always the intake's — a sender cannot speak for an AO family; a `dedup_key` stays under the intake's name |
| `mail` | an RFC 5322 mail, plain text | `<source>.mail.received` (a subject starting `RESOLVED` or `[RESOLVED]`: `.mail.resolved`); the subject is the title, `[critical]`, `[error]`, `[warning]`, `[info]` in it the severity; the body the text; `from` a field; dedup key = the subject without its marks |

Two ways in:

- `aoex ntfr receive alerts --intake NAME --file F` (`-` = stdin): no daemon — a mail server's pipe (`| aoex ntfr receive alerts --intake zabbix-mail`), a cron job, a test; `--dry-run true` shows the events and where they would go.
- The listener `aoex ntfr serve` (loopback, default `127.0.0.1:7894`; the front door proxies to it): `POST /intake/<name>` with `Authorization: Bearer <key>` (Alertmanager: `http_config.authorization.credentials`), `GET /healthz`. A wrong key is 401, an unknown intake 404, a message over `max_bytes` (default 1 MiB) 413.

The listener is OFF: the notifier runs no daemon unless an operator switches it on; `specs/deploy/systemd/ao-ntfr-serve.service` is shipped and enabled by no install.

## Secrets by reference

A password, token or key is **never plain** in the file: it is `env:NAME` or `file:PATH` (`$AO_HOME`, `$AO_DATA` and other `$NAME`s expand).
A plain value is refused when the file is read — `aoex ntfr channels` names the problem and exits 1.
A URL may be plain or a reference; an incoming-webhook URL carries its own secret, so a reference is the better choice there.
`channels` and `routes` never print a secret: a referenced URL shows its reference, a plain one only its scheme and host.
The files belong under `$AO_HOME/config/` (never the account's `~/.config`, a fleet rule), mode 600 when they name files of secrets.

## The events the families raise

| event | severity | raised by | fields |
|---|---|---|---|
| `wfen.run.failed` | error | the workflow engine, at the end of a top-level run that failed | `run`, `card`, `failed_step`, `family`, `user` |
| `wfen.run.held` | warning | `aoex wfen hold run` | `run`, `card`, `by` |
| `wfen.run.released` | info | `aoex wfen release run` | `run`, `card`, `by` |
| `wfen.sla.at-risk` | warning | the workflow daemon's schedule tick, once per SLA, day and verdict | `sla`, `for`, `run`, `deadline`, `forecast_end` |
| `wfen.sla.breached`, `wfen.sla.missed` | error | the same | the same |
| `wfen.trigger.dead-lettered` | error | the workflow engine, when a trigger's start was not delivered after its retries (the event went to the dead-letter bus) | `trigger`, `event`, `type`, `source`, `reason`, `attempts`, `dead_letter` |
| `wfen.run.completed` | info | the enterprise server's alert rules (`wfen-daemon`) | `run`, `card` |
| `moni.problem.opened`, `.escalated` | the problem's | moni's watch, through an action `kind: notify` | `trigger`, `asset`, `level` |
| `moni.problem.resolved` | info (a resolve) | the same | `trigger`, `asset` |
| `prot.restore.refused` | error | `scan malware` refuses a restore (malware found, the scan incomplete) | `package`, `chain`, `path`, `reason`, `user`, `command` |
| `prot.legal-hold.placed` | warning | a legal hold placed | `case`, `hold`, `package`, `chain`, `by`, `reason`, `command` |
| `prot.legal-hold.released` | info (a resolve) | a legal hold released | the same |
| `prot.access.refused` | warning | a refused call: no session, no role, a missing or invalid four-eyes approval | `command`, `user`, `reason` |
| `mftr.transfer.failed` | error | a transfer failed (send, receive, list, encrypt, decrypt; an inbound partner file in `mftr serve`) | `transfer`, `partner`, `protocol`, `direction`, `reason`, `command`, `run`, `card` |
| `mftr.partner.error` | error | the partner was at fault: connect, auth, host key, TLS, rejected, MDN rejected | `partner`, `transfer`, `protocol`, `host`, `reason`, `command` |
| `ctpl.approval.requested` | warning | a self-service request waits for a four-eyes approval | `request`, `requester`, `product`, `card` |
| `ctpl.approval.granted`, `ctpl.approval.rejected` | info (a resolve) | the approval was decided | `request`, `requester`, `by`, `product`, `card` |
| `migr.job.failed` | critical | `aoex migr run`: a phase's step workflow failed | labels `job`, `kind`, `source`, `target`, `plan`, `phase`; fields `value` (the exit status), `run`, `card` |
| `migr.job.succeeded` | info (a resolve) | the same, completed | the same labels |
| `migr.cutover.waiting` | warning | the cutover condition waits | the labels, `phase` = `cutover`; fields `reason`, `value` |
| `migr.cutover.refused` | warning | `aoex migr run --phase cutover` refused by a cutover gate | the same; field `reason` |
| `migr.cutover.done` | info (a resolve) | the cutover completed | the same labels |
| `migr.check.failed`, `migr.check.ok` (a resolve) | warning, info | `aoex migr check cutover`; the cutover condition | the labels and `check`; fields `value`, `run`, `card` |
| `migr.validate.mismatch`, `migr.validate.ok` (a resolve) | critical, info | `aoex migr check` | the labels, `phase` = `validate`; fields `value` (the differences), `compare` |
| `ctpl.access.refused` | warning | an approval refused: no approve permission, one's own request | `request`, `user`, `reason`, `product`, `card` |
| `ntfr.test` | info | `aoex ntfr test` | `config` |

wfen says what it delivered as messages of the run (WFEN2006I delivered, WFEN2007W not delivered); a notification never fails the work.
Each family has an off switch: `AO_WFEN_NOTIFY`, `AO_PROT_NOTIFY_MODE`, `AO_MFTR_NOTIFY`, `AO_CTPL_NOTIFY_ENABLED`, `AO_MIGR_NOTIFY` = `off`.
migr's events: [migr configs.md §8](../../../../cl/migr/docs/md/configs.md).

## How a family calls it

Through the command: `aoex ntfr send --output json --event … --title … [--severity …] [--text …] [--field K=V]… [--label K=V]… [--action trigger|resolve] [--dedup-key K] [--channel C]…` (`AO_NOTIFY_BIN` names the binary, else `aoex-ntfr` on the PATH or in `$AO_HOME/bin`).
A `--label` is a field that also identifies the alert — an Alertmanager label of its own, the same on the trigger and its resolution (a job, a source, a phase; never a measured value or a run id).
The answer on stdout is `{"event", "action", "dedup_key", "delivered": [{"channel", "kind", "ok", "detail"}], "decisions": [{"route", "file", "verdict", "channels"}], "problems", "ok"}`; exit 1 when a delivery failed.
A host without the notifier notifies nobody — the families stay buildable and runnable without it; the families start it as an optional spawn.
The crate `ntfr-lib` is the same implementation as a library.

## Test sends

`aoex ntfr test` sends `ntfr.test` straight to every channel, or to the named ones (`--channel C`), past the routes.
`aoex ntfr test --family F --event E [--severity S] [--field K=V]…` sends a test event `F.E` through F's effective routes, past their time window and throttle, and shows which routes took it.

## The GUI

Every family's Configuration window has a *Notifications* section: the family's effective routes (file and status per route), its own route file to edit (checked with `routes --routes-file` before it is written) and a *send test* button (`test --family`).
The notifier's own window also has *Service desk tickets*: the open tickets and the sync of their state, each command as a form.
The guip daemon serves it at `GET /api/v1/notify/routes?family=F`, `PUT /api/v1/notify/routes?family=F` and `POST /api/v1/notify/test`.

## Testing it

The unit tests drive every destination against local mock HTTP servers (payload shape, signature, auth headers, retries), a syslog listener (UDP, TCP) and a scripted SMTP server.
The scenario `notify` runs mail, webhook and chat against local sinks (`fixtures/notify/sink.py`: an SMTP server and an HTTP receiver on free loopback ports); with `MAILPIT_SMTP=host:port` and `MAILPIT_API=http://…` set, the mail goes to a mailpit and is read back through its API.
The scenario `notify-more-channels` delivers Google Chat, Rocket.Chat, Discord, Telegram, Splunk On-Call and Splunk HEC to a local HTTP sink standing in for each product's endpoint: payload shape, the thread key, the token in the Telegram path and the HEC `Authorization`, a resolution sent as RECOVERY of the same entity id, and no secret in any output.
The scenario `notify-snmp` sends a trigger and its resolution to net-snmp's `snmptrapd` on the loopback, a real receiver: an SNMPv2c trap, an SNMPv2c inform that `snmptrapd` acknowledges, an SNMPv3 trap authenticated with HMAC-SHA-256 and one encrypted with AES-128; a trap with a wrong password is not accepted, an unanswered inform fails, no secret is in any output; it is skipped where `snmptrapd` is not installed.
- The snmp unit tests check the BER encoding, the RFC 3414 key localization against the RFC's own vector, the authentication code and the AES-128-CFB decryption of the scoped PDU.
- An SNMPv3 inform is refused when the channel is read: its receiver is the authoritative engine and must be discovered first.
- No run against a vendor's network management system is on record.
The scenario `notify-routes` resolves routes per family (replace, off, forced, product layer, time windows, a candidate file), sends tests through them and throttles a flapping run.
The live checks (`scripts/notify-live.sh [aoex-ntfr]`) run against containers on the loopback and remove them at the end: mailpit (`docker.io/axllent/mailpit`) for smtp, ntfy (`docker.io/binwiederhier/ntfy`), Alertmanager (`quay.io/prometheus/alertmanager`, firing and resolved), Gotify (`docker.io/gotify/server`), a Matrix homeserver (`docker.io/matrixconduit/matrix-conduit`, a room alias resolved), syslog listeners for UDP, TCP (CEF) and TLS with a private CA, and icsf through `aoex-icsf` on a scratch store (an incident opened and resolved).
The scenarios `notify-servicenow` and `notify-service-desks` run against stand-ins of ServiceNow, Jira Service Management and BMC Helix with the documented answers: five notifications at once open one ticket, its state comes back, the end of the alert closes it. No instance of these three has been reached.
Slack, Teams, Mattermost, Google Chat, Rocket.Chat, Discord, Telegram, webhook, PagerDuty, Opsgenie/JSM, Splunk On-Call, Splunk HEC, Twilio and SNS are checked against mock servers and sinks only: no run against the real endpoint is on record.
