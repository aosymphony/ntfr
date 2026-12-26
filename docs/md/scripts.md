---
kind: reference
topic: scripts
---

# NTFR scripts

*The shell entry point of the shared notifier, the shell forms of its cards and its live checks. The commands themselves are in [`commands.md`](commands.md).*

## The entry point

- `scripts/aoex.sh` delegates every command to the fleet driver: [the entry point](../../../ao/docs/md/scripts.md#the-entry-point).

```sh
aoex sdlc run test --family ntfr          # the shell scenario suite
```

## The shell forms of the cards

- `scripts/wf/atomic/<command>.sh` — one standalone shell form per card of `specs/run/wf/atomic/` (9 of them): the compiled command as plain shell, for a host without the workflow engine.
- Required parameters are exported as environment variables (`NOTIFY_EVENT`, `NOTIFY_TITLE` for `send.sh`); the optional ones are `--flag` or environment variable.
- How the shell forms are made and run, and the policy scripts every family has: [the shell forms of the cards](../../../ao/docs/md/scripts.md#the-shell-forms-of-the-cards-in-every-family).
- There is no `scripts/wf/base/`: ntfr has no workflow cards.

| Script | Card |
|---|---|
| `send.sh` | `send` |
| `test.sh` | `test` |
| `routes.sh` | `routes` |
| `events.sh` | `events` |
| `channels.sh` | `channels` |
| `show.config.sh` | `show config` |

## The live checks

- `scripts/notify-live.sh [path/to/aoex-ntfr] [--stage containers|accounts|all] [--accounts FILE] [--record FILE]` — the live checks of the notifier, in two stages; exit 0 when every check passed.
- Stage `containers` (the default): the notifier against real servers in containers (podman) on the loopback, in a temporary directory, removed at the end, pass or fail.
- Its servers: mailpit (smtp), ntfy, Alertmanager, Gotify, a Matrix homeserver (conduit), syslog listeners for UDP, TCP and TLS; icsf through `aoex-icsf` on a scratch store when it is found.
- Stage `accounts`: the notifier against the hosted services that have no free local server — Slack, Microsoft Teams, PagerDuty, Jira Service Management, Twilio, Amazon SNS, ServiceNow (the closed edition's binary).
- The accounts file (`--accounts`, lines `NAME=value` of the `AO_LIVE_*` names the script's head lists, never committed) names the accounts; a destination without its variables is skipped and said so; a skipped destination is no failure.
- A trigger goes to every named destination, a resolution to those that keep an alert open (PagerDuty, Jira Service Management, ServiceNow); every secret reaches the notifier by reference (`env:`), none is printed.
- `--record FILE` appends one JSON line per delivery (run, destination, kind, action, ok, the far end's answer): the record of a run against the real services.
- `AO_LIVE_<X>_URL` (PAGERDUTY, JSM, TWILIO, SNS) names another endpoint: a rehearsal of the stage against a local receiver.
- With `--accounts` and no `--stage` both stages run.

## No provisioning scripts

- ntfr has no `specs/provision/`: it provisions none of the systems it delivers to ([`providers.md`](providers.md)).
