---
kind: reference
topic: scripts
---

# NTFR scripts

*The shell entry point of the shared notifier, the shell forms of its cards and its live checks. The commands themselves are in [`commands.md`](commands.md).*

## The entry point

- `scripts/aoex.sh` delegates every verb to the fleet driver: [the entry point](../../../ao-ao/docs/md/scripts.md#the-entry-point).

```sh
scripts/aoex.sh ntfr test cli          # the shell scenario suite
```

## The shell forms of the cards

- `scripts/wf/atomic/<command>.sh` — one standalone shell form per card of `specs/run/wf/atomic/` (9 of them): the compiled command as plain shell, for a host without the workflow engine.
- Required parameters are exported as environment variables (`NOTIFY_EVENT`, `NOTIFY_TITLE` for `send.sh`); the optional ones are `--flag` or environment variable.
- How the shell forms are made and run, and the policy scripts every family has: [the shell forms of the cards](../../../ao-ao/docs/md/scripts.md#the-shell-forms-of-the-cards-in-every-family).
- There is no `scripts/wf/base/`: ntfr has no workflow cards.

| Script | Card |
|---|---|
| `send.sh` | `send` |
| `test.sh` | `test` |
| `routes.sh` | `routes` |
| `events.sh` | `events` |
| `channels.sh` | `channels` |
| `config.show.sh`, `config.migrate.sh` | `config show`, `config migrate` |

## The live checks

- `scripts/notify-live.sh [path/to/aoex-ntfr]` — runs the notifier against real servers in containers (podman) on the loopback, in a temporary directory, and removes them at the end, pass or fail.
- The servers: mailpit (smtp), ntfy, Alertmanager, Gotify, a Matrix homeserver (conduit), syslog listeners for UDP, TCP and TLS; isvf through `aoex-isvf` on a scratch store when it is found.
- Exit 0 when every check passed.

## No provisioning scripts

- ntfr has no `specs/provision/`: it provisions none of the systems it delivers to ([`providers.md`](providers.md)).
