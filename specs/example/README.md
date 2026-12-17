# NTFR examples

What ships under `specs/example`: one runnable workflow per example (`wf/`) and the fixtures they use (`fixtures/`). This page is what the GUI's examples documents window shows for the ntfr family.

- Every example runs in its own sandbox: `AO_HOME`, `AO_DATA` and `HOME` are directories of the run; the notifier's central file and state are named under them (`fixtures/estate.sh`), never an installation's.
- Every delivery goes to a LOCAL sink (`fixtures/sink.py`: an SMTP server and an HTTP receiver on free loopback ports) that the step starts and stops itself; nothing leaves the host. Without `python3` the sending examples SKIP.
- The central file of the scratch estate is `fixtures/notify.toml.in` (rendered with the sinks' ports), wfen's own routes `fixtures/wfen-notify.toml`; a secret is named by reference (`env:AO_NOTIFY_EXAMPLE_TOKEN`).
- Names and addresses are fictitious: `ops@example.org`, `db01.example.org`, `192.0.2.25`, `192.0.2.41`.

## Run them

```sh
aoex sdlc run example --family ntfr --list-only true        # the examples by name
aoex sdlc run example --family ntfr           # every example, as a smoke test
aoex sdlc run example --family ntfr --name send
```

## The configuration — group `execute`

| Example | Command | What it shows |
|---|---|---|
| `show-config` | `show config` | where the central file and the state file are, before and after the file exists, another file by `--notify-config`; the JSON |
| `channels` | `channels` | no file (a template shown); the channels, calendar and default routes of the scratch file; a plain secret refused; the JSON |
| `events` | `events` | the standard events a route names without a family, and the kinds the families raise for each |
| `routes` | `routes` | wfen's routes over the defaults (replaced, off, forced, own), moni inheriting, which route takes an event, a candidate file checked (exit 1) |

## Sending — group `execute`

| Example | Command | What it shows |
|---|---|---|
| `test` | `test` | a test to every channel, to one, through wfen's routes; a dead channel exits 1 |
| `send` | `send` | a dry run; a routed failure by mail and webhook read back from the sinks; a critical one to chat; an unrouted one; ad-hoc webhook and mail; a forced audit route |

## Policies — group `govern`

| Example | Command | What it shows |
|---|---|---|
| `set-policy-get-policy` | `set policy`, `get policy` | a parameter policy of `routes` set, shown and used with `--policy`; the default policies |
