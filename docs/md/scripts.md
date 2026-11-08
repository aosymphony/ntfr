---
kind: reference
topic: scripts
---

# NTFR scripts

*The shell entry point of the shared notifier, the shell forms of its cards and its live checks. The commands themselves are in [`commands.md`](commands.md).*

## The entry point

- `scripts/aoex.sh` — the family's one shell entry point over every developer verb: `run`, `install`, `uninstall`, `verify`, `generate`, `list`, `example`, `test`.
- It delegates to the fleet driver in `ao-ao/scripts`; every argument passes through (`--help` for the surface).

```sh
scripts/aoex.sh ntfr install host      # install the family on this host
scripts/aoex.sh ntfr verify host       # every installed file as written
scripts/aoex.sh ntfr test cli          # the shell scenario suite
```

## The shell forms of the cards

- `scripts/wf/atomic/<command>.sh` — one standalone shell form per card of `specs/run/wf/atomic/` (9 of them): the compiled command as plain shell, for a host without the workflow engine.
- Required parameters are exported as environment variables (`NOTIFY_EVENT`, `NOTIFY_TITLE` for `send.sh`); the optional ones are `--flag` or environment variable.
- They are generated from the cards (`ao-ao/scripts/build/gen-wf-scripts.py`) and are never edited by hand; the card is the source.
- There is no `scripts/wf/base/`: ntfr has no workflow cards.

| Script | Card |
|---|---|
| `send.sh` | `send` |
| `test.sh` | `test` |
| `routes.sh` | `routes` |
| `events.sh` | `events` |
| `channels.sh` | `channels` |
| `config.show.sh`, `config.migrate.sh` | `config show`, `config migrate` |
| `policy.set.sh`, `policy.get.sh` | the parameter policies ([`policies.md`](policies.md)) |

## The live checks

- `scripts/notify-live.sh [path/to/aoex-ntfr]` — runs the notifier against real servers in containers (podman) on the loopback, in a temporary directory, and removes them at the end, pass or fail.
- The servers: mailpit (smtp), ntfy, Alertmanager, Gotify, a Matrix homeserver (conduit), syslog listeners for UDP, TCP and TLS; isvf through `aoex-isvf` on a scratch store when it is found.
- Exit 0 when every check passed.

## No provisioning scripts

- ntfr has no `specs/provision/`: it provisions none of the systems it delivers to ([`providers.md`](providers.md)).
