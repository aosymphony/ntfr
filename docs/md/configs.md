---
kind: reference
topic: configs
---

# NTFR configuration

*The files, environment variables and state of the shared notifier. The file formats — channels, calendars, routes, secrets by reference — are in [`notifications.md`](notifications.md); the commands in [`commands.md`](commands.md).*

## The files

| File | What it holds | Who writes it |
|---|---|---|
| `$AO_HOME/config/ntfr/notify.toml` | the central file: the channels, the calendars, the default routes (layer `ao`) | the operator |
| `$AO_HOME/config/ao/notify.toml` | family ao's old place; read only while the central file does not exist; never rewritten | — (`aoex ntfr config migrate` copies it once) |
| `$AO_HOME/config/<family>/notify.toml` | one family's own routes — routes only; a `[channel.…]` or `[calendar.…]` there is refused by name | the operator, or the GUI's Notifications section |
| the secret files a channel names (`file:PATH`) | a password, token or key | the operator; mode 600 |

- Every file belongs under `$AO_HOME/config/`, never the account's `~/.config`.
- A secret in a file is a reference, `env:NAME` or `file:PATH`; a plain value is refused when the file is read.

## Environment variables

| Variable | Default | Meaning |
|---|---|---|
| `AO_NOTIFY_CONFIG` | `$AO_HOME/config/ntfr/notify.toml` | the central file (also `--notify-config`) |
| `AO_NOTIFY_STATE` | `$AO_DATA/state/ntfr/notify-state.json` | the state file |
| `AO_NOTIFY_ROUTES_DIR` | unset | a directory of family route files, `<dir>/<family>/notify.toml`, instead of the place next to the central file (tests) |
| `AO_HOME` | `/appl/ao` | the installation root |
| `AO_DATA` | `/dat/ao` | the data root (state; the parameter policies) |
| `AO_ISVF_BIN` | `aoex-isvf` | the isvf binary of an `isvf` channel with `via = cli` |
| `AO_NODE` | the kernel's host name | the host named in a message |
| the `env:NAME` of a channel | — | the secret or URL that channel reads (`AO_NOTIFY_PD_KEY`, `AO_NOTIFY_SLACK_URL`, … — names the operator chooses) |

The callers read their own variables, not ntfr:

| Variable | Read by | Meaning |
|---|---|---|
| `AO_NOTIFY_BIN` | wfen, moni, prot, mftr, ctpl | the notifier binary, else `aoex-ntfr`, else `aoex-ao notify send` |
| `AO_WFEN_NOTIFY`, `AO_PROT_NOTIFY`, `AO_MFTR_NOTIFY`, `AO_CTPL_NOTIFY` | that family | `off` switches its notifications off |

ntfr reads no `AO_NTFR_*` variable.

## State

| What | Where |
|---|---|
| throttles and open alerts (incident ids, the opening severity) | `$AO_DATA/state/ntfr/notify-state.json`; the old `$AO_DATA/state/ao/notify-state.json` is read while it is the only one |
| the lock that serialises writers | `notify-state.lock`, next to the state file |
| parameter policies | `$AO_DATA/ntfr/policies/` ([`policies.md`](policies.md)) |

## Install

- `specs/deploy/host/repo.conf`: `BINS="aoex-ntfr"`, `INSTALL_STEPS="bin man specs docs"`, `CLASS=substrate`.
- No unit and no daemon: every `send` is its own process.
- The families start it as an optional spawn (ao-ao `specs/deploy/spawn-optional.yaml`).

## Checking a configuration

```sh
aoex ntfr config show                              # which file is read, and whether a migration is due
aoex ntfr channels                                 # the central file, its problems (exit 1)
aoex ntfr routes --family prot --routes-file new.toml   # a candidate route file, before it is written
```
