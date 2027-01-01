---
kind: reference
title: NTFR — examples of every command
---

# NTFR: examples of every command

30 commands, 72 examples. Find the task in the list, copy the call, change the names.

Names, paths and addresses are examples (`example.com`, `192.0.2.x`, `/srv/demo`). A secret is always a reference (`safe://…`, `file:…`, `env:…`), never a value.

What stands behind an example:

- **tested in** a scenario: the test suite runs a call with these parameters; names and paths are replaced here. *Needs the real system* means the scenario runs only where that system is present.
- **checked against the command's parameters**: every name and value is accepted, but nobody ran this call in a test.

Every parameter of a command: `aoex ntfr <command> --help`. The tests: [`tests.md`](tests.md).

## Find a task

**Look** (see, changing nothing)

| You want to | Command |
|---|---|
| Where the central file and the state file are read from | [`show config`](#ntfr-show-config) |
| The people's contact rules and quiet hours, from the file and kept by command | [`list contact-rules`](#ntfr-list-contact-rules) |
| The delivery log | [`list deliveries`](#ntfr-list-deliveries) |
| The channels whose last deliveries failed | [`list failing-channels`](#ntfr-list-failing-channels) |
| The notices under an escalation policy | [`list notices`](#ntfr-list-notices) |
| Who is on duty | [`show on-call`](#ntfr-show-on-call) |
| The stand-ins of the on-call rotas | [`list overrides`](#ntfr-list-overrides) |
| The silences: what they hold back, from when to when, active, planned or ended | [`list silences`](#ntfr-list-silences) |
| The open tickets | [`list tickets`](#ntfr-list-tickets) |
| List the configured channels, calendars and default routes | [`channels`](#ntfr-channels) |
| The standard events a route names without a family, and the kinds the families raise for each | [`events`](#ntfr-events) |
| Show the notification routes in force for a family | [`routes`](#ntfr-routes) |

**Check** (judge whether it is right)

| You want to | Command |
|---|---|
| Send a test notification to the channels or through a family's routes | [`test`](#ntfr-test) |

**Run** (start or steer work)

| You want to | Command |
|---|---|
| Read back what people did with the alerts in PagerDuty, Opsgenie, Splunk On-Call and Alertmanager | [`sync acknowledgements`](#ntfr-sync-acknowledgements) |
| Read the tickets of the open alerts back from the service desks | [`sync tickets`](#ntfr-sync-tickets) |
| Run the listener for alert intake and acknowledge links | [`serve`](#ntfr-serve) |

**Add & remove** (an existing thing in or out of a list)

| You want to | Command |
|---|---|
| Add a person's own contact rule | [`add contact-rule`](#ntfr-add-contact-rule) |
| Take a person's kept contact rule out | [`remove contact-rule`](#ntfr-remove-contact-rule) |
| Put a stand-in into an on-call rota for a while | [`add override`](#ntfr-add-override) |
| Take a stand-in out of its rota | [`remove override`](#ntfr-remove-override) |
| Give a person quiet hours | [`add quiet-hours`](#ntfr-add-quiet-hours) |
| End a person's kept quiet hours | [`remove quiet-hours`](#ntfr-remove-quiet-hours) |
| Hold back the events a silence matches for a while | [`add silence`](#ntfr-add-silence) |
| Take a silence out | [`remove silence`](#ntfr-remove-silence) |

**Move data** (content in or out)

| You want to | Command |
|---|---|
| Take a third party's alerts into the routes | [`receive alerts`](#ntfr-receive-alerts) |
| Send every digest and group whose window is over, as one message each | [`deliver digests`](#ntfr-deliver-digests) |
| Send a notification | [`send`](#ntfr-send) |

**Decide** (approve, sign, hand over)

| You want to | Command |
|---|---|
| Acknowledge what a signed acknowledge link names | [`acknowledge link`](#ntfr-acknowledge-link) |
| Tell the next level of every notice nobody acknowledged in time | [`escalate notices`](#ntfr-escalate-notices) |
| Acknowledge the open notices of a dedup key | [`acknowledge notice`](#ntfr-acknowledge-notice) |

## Look

### ntfr show config

**Where the central file and the state file are read from**

```sh
aoex ntfr show config
```

Result: The text `config/ntfr/notify.toml (none)` and `state/ntfr/notify-state.json`. Tested in [`notify-config-place`](../../specs/test/cli/wf/notify-config-place.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr show config --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr list contact-rules

**The people's contact rules and quiet hours, from the file and kept by command**

```sh
aoex ntfr list contact-rules
```

Checked against the command's parameters.

**Only this person's**

```sh
aoex ntfr list contact-rules --person alice
```

Shows: `--person`. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

### ntfr list deliveries

**The delivery log**

```sh
aoex ntfr list deliveries
```

Result: The text `mail to anna`. Tested in [`notify-people`](../../specs/test/cli/wf/notify-people.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr list deliveries --output json
```

Shows: `--output json`. Result: JSON; its fields include `deliveries[].event`, `deliveries[].severity`, `deliveries[].route`. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

**Only the failed deliveries**

```sh
aoex ntfr list deliveries --failed true
```

Shows: `--failed true`. Result: JSON; its fields include `deliveries[].event`, `deliveries[].severity`, `deliveries[].route`. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

### ntfr list failing-channels

**The channels whose last deliveries failed**

```sh
aoex ntfr list failing-channels
```

Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr list failing-channels --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr list notices

**The notices under an escalation policy**

```sh
aoex ntfr list notices
```

Result: The text `prom.alert:fp1`. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**All of them**

```sh
aoex ntfr list notices --all true
```

Shows: `--all true`. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr list notices --output json
```

Shows: `--output json`. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

### ntfr show on-call

**Who is on duty**

```sh
aoex ntfr show on-call --rota ops --at 2026-12-08T10:00:00Z
```

Shows: `--rota`, `--at`. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr show on-call --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr list overrides

**The stand-ins of the on-call rotas**

```sh
aoex ntfr list overrides
```

Tested in [`notify-overrides`](../../specs/test/cli/wf/notify-overrides.yaml).

**Only this rota's**

```sh
aoex ntfr list overrides --rota ops
```

Shows: `--rota`. Tested in [`notify-overrides`](../../specs/test/cli/wf/notify-overrides.yaml).

### ntfr list silences

**The silences: what they hold back, from when to when, active, planned or ended**

```sh
aoex ntfr list silences
```

Tested in [`notify-silence-digest`](../../specs/test/cli/wf/notify-silence-digest.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr list silences --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr list tickets

**The open tickets**

```sh
aoex ntfr list tickets
```

Result: The text `no open tickets`. Tested in [`notify-service-desks`](../../specs/test/cli/wf/notify-service-desks.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr list tickets --output json
```

Shows: `--output json`. Tested in [`notify-service-desks`](../../specs/test/cli/wf/notify-service-desks.yaml).

### ntfr channels

**List the configured channels, calendars and default routes**

```sh
aoex ntfr channels
```

Result: The text `config/ntfr/notify.toml: none`. Tested in [`notify-config-place`](../../specs/test/cli/wf/notify-config-place.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr channels --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr events

**The standard events a route names without a family, and the kinds the families raise for each**

```sh
aoex ntfr events
```

Tested in [`events`](../../specs/test/cli/wf/events.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr events --output json
```

Shows: `--output json`. Tested in [`events`](../../specs/test/cli/wf/events.yaml).

### ntfr routes

**Show the notification routes in force for a family**

```sh
aoex ntfr routes --family icsf
```

Shows: `--family`. Result: The text `mail (mail to its requester, assignee)`. Tested in [`notify-people`](../../specs/test/cli/wf/notify-people.yaml).

**The answer as JSON, for a script; with the product layer between ao and the family**

```sh
aoex ntfr routes \
  --family wfen \
  --product prot \
  --event run.failed \
  --field card=backup-db \
  --field run=nightly-eu \
  --output json
```

Shows: `--product`, `--event`, `--field`, `--output json`. Tested in [`notify-routes`](../../specs/test/cli/wf/notify-routes.yaml).

**Read the family's routes from this file instead**

```sh
aoex ntfr routes --family prot --routes-file new.toml
```

Shows: `--routes-file`. Checked against the command's parameters.

**With the severity of the --event**

```sh
aoex ntfr routes --family migr --event migr.job.failed --severity critical
```

Shows: `--severity`. Tested in [`notify-migr-route`](../../specs/test/cli/wf/notify-migr-route.yaml).

## Check

### ntfr test

**Send a test notification to the channels or through a family's routes**

```sh
aoex ntfr test
```

Result: The text `by reference`. Tested in [`notify`](../../specs/test/cli/wf/notify.yaml).

**With the family whose effective routes the test goes through; with the event to test**

```sh
aoex ntfr test --family moni --event problem.opened --severity critical
```

Shows: `--family`, `--event`, `--severity`. Tested in [`notify-routes`](../../specs/test/cli/wf/notify-routes.yaml).

**The answer as JSON, for a script; with the value of a field**

```sh
aoex ntfr test --family wfen --event run.failed --field run=nightly-1 --output json
```

Shows: `--field`, `--output json`. Tested in [`notify-routes`](../../specs/test/cli/wf/notify-routes.yaml).

## Run

### ntfr sync acknowledgements

**Read back what people did with the alerts in PagerDuty, Opsgenie, Splunk On-Call and Alertmanager**

```sh
aoex ntfr sync acknowledgements
```

Result: Exit 1 when an alert could not be read or a problem not acknowledged. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr sync acknowledgements --dry-run true
```

Shows: `--dry-run true`. Result: The text `would acknowledge`. Tested in [`notify-overrides`](../../specs/test/cli/wf/notify-overrides.yaml).

### ntfr sync tickets

**Read the tickets of the open alerts back from the service desks**

```sh
aoex ntfr sync tickets
```

Result: Exit 1 when a ticket could not be read or a problem not acknowledged. Checked against the command's parameters.

**With the service-desk channel to sync**

```sh
aoex ntfr sync tickets --channel hook
```

Shows: `--channel`. Result: The text `a webhook channel, no service desk`. Tested in [`notify-servicenow`](../../specs/test/cli/wf/notify-servicenow.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr sync tickets --dry-run true --output json
```

Shows: `--dry-run true`, `--output json`. Result: What it would do; nothing is changed. Tested in [`notify-servicenow`](../../specs/test/cli/wf/notify-servicenow.yaml).

### ntfr serve

**Run the listener for alert intake and acknowledge links**

```sh
aoex ntfr serve
```

Checked against the command's parameters.

**Set the listen**

```sh
aoex ntfr serve --listen 127.0.0.1:8080
```

Shows: `--listen`. Checked against the command's parameters.

## Add & remove

### ntfr add contact-rule

**Add a person's own contact rule**

```sh
aoex ntfr add contact-rule --person alice --channel hook --min-severity critical --after 5m
```

Shows: `--person`, `--channel`, `--min-severity`, `--after`. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr add contact-rule \
  --person alice \
  --channel hook \
  --min-severity critical \
  --after 5m \
  --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr add contact-rule --person alice --channel hook --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr remove contact-rule

**Take a person's kept contact rule out**

```sh
aoex ntfr remove contact-rule --id cr-1
```

Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr remove contact-rule --id cr-1 --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Checked against the command's parameters.

### ntfr add override

**Put a stand-in into an on-call rota for a while**

```sh
aoex ntfr add override --rota ops --member bob --from 2027-01-01 --to 2027-03-31
```

Checked against the command's parameters.

**JSON instead of text; add a comment for the record**

```sh
aoex ntfr add override \
  --rota ops \
  --member bob \
  --from 2090-12-24T00:00 \
  --to 2090-12-27T00:00 \
  --by carol \
  --comment 'checked by the night shift' \
  --json true
```

Shows: `--comment`, `--json true`. Tested in [`notify-overrides`](../../specs/test/cli/wf/notify-overrides.yaml).

### ntfr remove override

**Take a stand-in out of its rota**

```sh
aoex ntfr remove override --id ovr-1
```

Tested in [`notify-overrides`](../../specs/test/cli/wf/notify-overrides.yaml).

### ntfr add quiet-hours

**Give a person quiet hours**

```sh
aoex ntfr add quiet-hours --person alice --from 2027-01-01 --to 2027-03-31
```

Checked against the command's parameters.

**With the time zone**

```sh
aoex ntfr add quiet-hours --person alice --from 22:00 --to 07:00 --timezone Europe/Berlin
```

Shows: `--timezone`. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr add quiet-hours --person alice --from 2027-01-01 --to 2027-03-31 --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Checked against the command's parameters.

### ntfr remove quiet-hours

**End a person's kept quiet hours**

```sh
aoex ntfr remove quiet-hours --person alice
```

Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr remove quiet-hours --person alice --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Checked against the command's parameters.

### ntfr add silence

**Hold back the events a silence matches for a while**

```sh
aoex ntfr add silence \
  --event run.failed \
  --match run=r9 \
  --for 1h \
  --comment 'checked by the night shift' \
  --by carol
```

Shows: `--event`, `--match`, `--for`, `--comment`. Tested in [`notify-silence-digest`](../../specs/test/cli/wf/notify-silence-digest.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr add silence \
  --event run.failed \
  --match run=r9 \
  --for 1h \
  --comment 'checked by the night shift' \
  --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Tested in [`notify-silence-digest`](../../specs/test/cli/wf/notify-silence-digest.yaml).

**The answer as JSON, for a script**

```sh
aoex ntfr add silence --output json
```

Shows: `--output json`. Checked against the command's parameters.

### ntfr remove silence

**Take a silence out**

```sh
aoex ntfr remove silence --id sil-1
```

Tested in [`notify-silence-digest`](../../specs/test/cli/wf/notify-silence-digest.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr remove silence --id sil-1 --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Checked against the command's parameters.

## Move data

### ntfr receive alerts

**Take a third party's alerts into the routes**

```sh
aoex ntfr receive alerts --intake zbx
```

Result: Exit 1 when a delivery failed, 2 when the message cannot be read. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr receive alerts --intake prom --file /srv/demo/am.json --dry-run true
```

Shows: `--file`, `--dry-run true`. Result: What it would do; nothing is changed. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

### ntfr deliver digests

**Send every digest and group whose window is over, as one message each**

```sh
aoex ntfr deliver digests
```

Result: Exit 1 when a digest could not be delivered. Tested in [`notify-silence-digest`](../../specs/test/cli/wf/notify-silence-digest.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr deliver digests --dry-run true
```

Shows: `--dry-run true`. Result: The text `due: 2 events (route ao:night)`. Tested in [`notify-silence-digest`](../../specs/test/cli/wf/notify-silence-digest.yaml).

### ntfr send

**Send a notification**

```sh
aoex ntfr send --event icsf.incident.opened --title 'Example for the documentation'
```

Result: The text `the route needs an smtp channel`. Tested in [`notify-people`](../../specs/test/cli/wf/notify-people.yaml).

**The answer as JSON, for a script; set the severity**

```sh
aoex ntfr send \
  --event wfen.run.failed \
  --severity error \
  --title 'run nightly-7 failed' \
  --field run=nightly-7 \
  --output json
```

Shows: `--severity`, `--field`, `--output json`. Result: The text `"channel":"pager"`. Tested in [`notify-routes`](../../specs/test/cli/wf/notify-routes.yaml).

**With a named fact that also IDENTIFIES the alert, KEY=VALUE; with the caller's id of this MESSAGE**

```sh
aoex ntfr send \
  --event iclm.patch.failed \
  --severity error \
  --title 'web-01 not patched' \
  --label host=web-01 \
  --message-id m-1 \
  --output json
```

Shows: `--label`, `--message-id`. Result: The text `on the bus estate`. Tested in [`notify-broker`](../../specs/test/cli/wf/notify-broker.yaml).

**When the event happened**

```sh
aoex ntfr send \
  --event icsf.incident.opened \
  --title 'INC-1 printer' \
  --field incident=INC-1 \
  --field requester=anna,carl \
  --message-id INC-1.0 \
  --at 2026-01-05T09:00:00Z
```

Shows: `--at`. Result: The text `this message was sent before, nothing sent`. Tested in [`notify-people`](../../specs/test/cli/wf/notify-people.yaml).

**With the body; empty = no body; send to this channel, past the routes**

```sh
aoex ntfr send \
  --event pkgm.pack.failed \
  --severity error \
  --title 'pack p7 failed' \
  --text 'target full' \
  --field package=p7 \
  --channel trap \
  --channel inform \
  --channel v3 \
  --channel v3priv
```

Shows: `--text`, `--channel`. Tested in [`notify-snmp`](../../specs/test/cli/wf/notify-snmp.yaml).

**A call that ends with an error**

```sh
aoex ntfr send --event icsf.incident.opened --title 'Example for the documentation' --at yesterday
```

Shows: a call that fails. Result: The text `--at yesterday: an RFC 3339 time`. Tested in [`notify-people`](../../specs/test/cli/wf/notify-people.yaml).

## Decide

### ntfr acknowledge link

**Acknowledge what a signed acknowledge link names**

```sh
aoex ntfr acknowledge link --token safe://demo/token
```

Result: Exit 1 when no open notice has the key, 2 when the token does not hold. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr acknowledge link --token safe://demo/token --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Tested in [`notify-intake-acklink`](../../specs/test/cli/wf/notify-intake-acklink.yaml).

### ntfr escalate notices

**Tell the next level of every notice nobody acknowledged in time**

```sh
aoex ntfr escalate notices
```

Result: The text `no notice is due`. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

**See what would happen, and change nothing**

```sh
aoex ntfr escalate notices --dry-run true
```

Shows: `--dry-run true`. Result: What it would do; nothing is changed. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

### ntfr acknowledge notice

**Acknowledge the open notices of a dedup key**

```sh
aoex ntfr acknowledge notice --dedup-key moni.problem:disk/h2
```

Result: Exit 1 when no open notice has the key. Checked against the command's parameters.

**The answer as JSON, for a script; add a comment for the record**

```sh
aoex ntfr acknowledge notice \
  --dedup-key moni.problem:disk/h2 \
  --by carol \
  --comment 'checked by the night shift' \
  --output json
```

Shows: `--comment`, `--output json`. Tested in [`notify-oncall`](../../specs/test/cli/wf/notify-oncall.yaml).

## Without an example

- `delete policy`, `get policy`, `set policy`: the same in every family
