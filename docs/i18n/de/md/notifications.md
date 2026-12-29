---
kind: architecture
translated_from: {source: md/notifications.md, sha256: db6297a345636022e993c97ad246391099d9be4a81cd12fe69e629fe18c5ff50, lang: de}
---

# Benachrichtigungen — der gemeinsame Benachrichtiger, Familie ntfr

Ein Benachrichtiger, die Familie `ntfr`, trägt die Benachrichtigungen aller Familien.
Eine Familie, die einer Person etwas mitteilen muss, übergibt dem Benachrichtiger ein *Ereignis*; sie besitzt keine eigenen Kanäle.

| Teil | wo |
|---|---|
| die Bibliothek | `ntfr/lib` — Crate `ntfr-lib` (MIT, wie `msgh-lib`) |
| das Kommando | `aoex ntfr send \| test \| routes \| events \| channels \| config` — Binary `aoex-ntfr` (`ntfr/cli`) |
| die Kanäle, Kalender und Standardrouten | `$AO_HOME/config/ntfr/notify.toml` (`AO_NOTIFY_CONFIG` nennt eine andere Datei) |
| die Routen einer Familie | `$AO_HOME/config/<family>/notify.toml` |
| was er sich merkt (Drosselungen, offene Alarme) | `$AO_DATA/state/ntfr/notify-state.json` (`AO_NOTIFY_STATE` nennt eine andere Datei) |
| die Szenarien | `specs/test/cli/wf/notify.yaml`, `notify-more-channels.yaml`, `notify-snmp.yaml`, `notify-routes.yaml`, `notify-config-place.yaml` |

## Die Konfiguration pro Familie

Die zentrale Datei hält die **Kanäle** (jedes Ziel, Secrets per Referenz), die **Kalender** (Geschäftszeiten) und die **Standardrouten** (Schicht `ao`).
Die Routen der Familie ao sind die Standardwerte jeder Familie.
Die Datei einer Familie hält **nur Routen**; ein `[channel.…]` oder `[calendar.…]` darin wird mit Namen verweigert.

Die Schichten folgen der Rangfolge des Fensters „Configuration“:

| Schicht | Datei | Rolle |
|---|---|---|
| global | `$AO_HOME/config/ntfr/notify.toml` | die Standardrouten (Schicht `ao`) |
| Produkt | `$AO_HOME/config/<product>/notify.toml` | die Familie, für die das Ereignis ist, wenn eine andere Familie es ausgelöst hat (ihr Feld `family`: wfen führt eine prot-Karte aus) |
| Familie | `$AO_HOME/config/<family>/notify.toml` | die Familie, die das Ereignis ausgelöst hat (seine Quelle: `wfen` von `wfen.run.failed`) |

Die Regeln:

- Eine Route einer höheren Schicht mit demselben `name` wie eine niedrigere **ersetzt** diese.
- `off = true` mit einem `name` **schaltet** die Route dieses Namens aus der niedrigeren Schicht für diese Familie **aus**.
- Für ein Ereignis **entscheidet die höchste Schicht mit einer passenden Route**; die passenden Routen der niedrigeren Schichten werden *verdeckt*.
- Eine Standardroute (Schicht `ao`) mit `forced = true` **gilt, was auch immer die Schichten darüber sagen**; sie lässt sich weder ersetzen noch ausschalten.
- Eine Familiendatei, die nicht gelesen werden kann, wird gemeldet (`routes` und die `problems` eines `send`) und ausgelassen; die Standardwerte stellen weiterhin zu.

`aoex ntfr routes --family F [--product P]` zeigt jede Route, die für F gilt, die Datei, aus der sie kommt, und wie sie steht (`own`, `inherited`, `forced`, `replaced by F`, `off in F`).
`--event E [--severity S] [--field K=V]…` ergänzt, welche Routen dieses Ereignis jetzt annehmen würden und warum die anderen es nicht tun (`shadowed by F`, `outside its window`, `throttled`).
`--routes-file PATH` prüft eine Kandidatendatei an der Stelle der Familie, bevor sie geschrieben wird.

## Routen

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

`channel_kinds` nennt Kanalarten (`alertmanager`, `pagerduty`, … — die `kind`-Wörter der Ziele); die Route sendet an jeden Kanal dieser Arten, den die zentrale Datei hat.
Ist keiner davon konfiguriert, ist das kein Problem: Die Route nimmt das Ereignis an und sendet es nirgendwohin (`no channel of kind alertmanager`).
Eine Route braucht `channels` oder `channel_kinds`.

`runbook` ist der Link zur Anleitung für das, wovon die Route berichtet: Jede Benachrichtigung, die die Route sendet, trägt ihn als ihr Feld `runbook` — eine Zeile im Body einer Mail und einer Chat-Nachricht, ein Feld der strukturierten Ziele, `fields.runbook` in einer Nachrichtenvorlage.
`{name}` im Link ist das Feld dieses Namens am Ereignis (`{run}`, `{card}`, `{asset}`), `{source}` die Familie und `{kind}` das, was geschah; die Werte sind prozentkodiert, ein Feld, das das Ereignis nicht trägt, ist leer.
Senden mehrere Routen ein Ereignis, wird der Link der ersten Route getragen, die einen nennt; ein Ereignis, das sein eigenes Feld `runbook` mitbringt, behält es.
Der Link ist http(s) ohne Leerzeichen; `aoex ntfr check routes` weist jeden anderen ab.

Ein Ereignismuster ist ein Glob über den vollen Namen des Ereignisses (`wfen.run.failed`) oder über seine Art (`run.failed`): Eine Art ohne Familie wählt diese Art in jeder Familie aus.
Ein Standardereignis steht für die Arten, die die Familien dafür auslösen; eine Art, die mit ihrer Familie geschrieben ist, gilt nur für diese Familie.
Ein Ereignis, das keine Route annimmt, geht nirgendwohin — `send` sagt das und endet mit 0.
Ein Ereignis geht an jeden Kanal einmal, gleich wie viele Routen ihn nennen.

| Standardereignis | die Arten, die es auswählt | worum es geht |
|---|---|---|
| `run.failed` | `run.failed` | ein Lauf endete mit einem Fehlschlag |
| `run.held` | `run.held` | ein Lauf wurde von einem Operator angehalten |
| `sla.breach` | `sla.breach`, `sla.breached`, `sla.missed`, `icsf.incident.breached` | eine SLA-Frist wurde verletzt oder verpasst |
| `sla.warning` | `sla.warning`, `sla.at-risk` | eine SLA-Frist ist gefährdet |
| `restore.refused` | `restore.refused` | eine Wiederherstellung wurde verweigert (Malware, ein unvollständiger Scan, ein Legal Hold) |
| `legal-hold.placed` | `legal-hold.placed` | ein Legal Hold wurde gesetzt |
| `legal-hold.released` | `legal-hold.released` | ein Legal Hold wurde aufgehoben |
| `approval.requested` | `approval.requested` | eine Freigabe nach dem Vier-Augen-Prinzip wartet auf eine Entscheidung |
| `access.refused` | `access.refused` | ein Aufruf wurde wegen fehlender Rechte oder einer fehlenden Freigabe verweigert |
| `trigger.dead-lettered` | `trigger.dead-lettered` | der Start eines Triggers wurde nach seinen Wiederholungen nicht zugestellt (der Dead-Letter-Bus hält sein Ereignis) |
| `desk.opened` | `icsf.incident.opened`, `icsf.problem.raised`, `icsf.change.drafted`, `icsf.request.submitted` | ein Datensatz des Service-Desks wurde geöffnet |
| `desk.assigned` | `icsf.incident.assigned`, `icsf.request.assigned`, `icsf.incident.escalated`, `icsf.request.escalated` | ein Datensatz des Service-Desks wurde einer Person oder einer Gruppe übergeben |
| `desk.changed` | `icsf.incident.started`, `icsf.incident.reopened`, `icsf.problem.investigating`, `icsf.problem.known-error`, `icsf.change.submitted`, `icsf.change.scheduled`, `icsf.change.started`, `icsf.change.failed`, `icsf.change.rolled-back`, `icsf.request.failed` | ein Datensatz des Service-Desks hat seinen Zustand geändert |
| `desk.commented` | `icsf.{incident,problem,change,request}.commented` | ein Kommentar wurde einem Datensatz des Service-Desks hinzugefügt |
| `desk.asked` | `icsf.incident.asked`, `icsf.request.asked` | der Service-Desk fragt die anfragende Person; die SLA-Uhren stehen |
| `desk.answered` | `icsf.incident.answered`, `icsf.request.answered` | die anfragende Person hat dem Service-Desk geantwortet |
| `desk.resolved` | `icsf.incident.resolved`, `icsf.problem.resolved`, `icsf.change.completed`, `icsf.request.fulfilled` | ein Datensatz des Service-Desks wurde gelöst |
| `desk.closed` | `icsf.incident.closed`, `icsf.problem.closed`, `icsf.request.cancelled` | ein Datensatz des Service-Desks wurde geschlossen |
| `desk.approval-asked` | `icsf.change.approval-asked`, `icsf.request.approval-asked` | ein Change oder eine Anfrage wartet auf die genehmigenden Personen |
| `desk.approval-decided` | `icsf.change.approved`, `icsf.change.rejected`, `icsf.request.approved`, `icsf.request.rejected` | ein Change oder eine Anfrage wurde genehmigt oder abgelehnt |

`aoex ntfr events` listet sie auf.
Die eigenen Ereignisse einer Familie werden über ihre Namen geroutet (`moni.problem.escalated`, `mftr.partner.error`).

### Mail an die Personen eines Ereignisses

`to` nennt Felder des Ereignisses, die Konten enthalten (`requester`, `assignee`, `approvers`; mehrere Konten in einem Feld sind durch Kommas getrennt).
Die `smtp`-Kanäle der Route senden dann eine Mail an die eigene Adresse jedes Kontos statt an die `to`-Liste des Kanals; an ihre anderen Kanäle wird wie immer gesendet.
Die Adresse wird im Moment des Sendens aus der Kontenebene gelesen (dem Realm der globalen Konten, `aoex usrm list global-accounts`).
Eine Adresse steht in keinem Protokoll, keiner Zustandsdatei und keiner Antwort: Die Zustellung wird als `mail to anna` angezeigt.
Ein Konto ohne Adresse ist ein gemeldetes Problem, keine fehlgeschlagene Zustellung; ein Realm, das nicht gefragt werden kann, ist eine fehlgeschlagene Zustellung (Exit 1).
Ein Ereignis, das niemanden nennt, wird an niemanden gesendet (`nobody to mail`).

```toml
[[route]]
name = "desk-people"
events = ["desk.opened", "desk.assigned", "desk.resolved", "desk.approval-asked"]
channels = ["ops-mail"]
to = ["requester", "assignee", "approvers"]
```

### Ein Brief an eine Person außerhalb

`send --letter-file FILE` sendet einen Brief an eine Person, die kein Konto der Umgebung ist, zum Beispiel an einen Kunden des Shops, der seine E-Mail-Adresse bestätigt.
Die Datei ist JSON, `{to, subject, text}`; `-` liest sie von der Standardeingabe, so steht weder die Adresse noch der Text in einer Befehlszeile.
Die E-Mail ist allein dieser Betreff und dieser Text: kein Schweregrad, kein Ereignis, kein Rechnername der Umgebung.
Sie geht über den `smtp`-Kanal, den `--mail-via` nennt, sonst über den ersten; das eigene `to` des Kanals wird nicht gelesen, und keine Route wird gefragt.
Weder die Antwort noch ein Fehler enthält die Adresse oder den Text; lehnt ein Server ab, werden der Schritt und der Code gezeigt (`RCPT TO: 550`).
Ein Brief steht in keinem Zustellprotokoll und wird nicht erneut versucht: Darüber entscheidet, wer ihn gesendet hat.

### Eine erneut gesendete Nachricht

`send --message-id ID` gibt der Nachricht eine ID, bei jedem Versuch dieselbe.
An einen Kanal, der die Nachricht angenommen hat, wird sie nicht noch einmal gesendet; ein zweiter Aufruf geht nur dorthin, wo der erste fehlschlug, vorbei an dem Fenster und der Drosselung, die er bereits passiert hat.
`send --at TIME` sagt, wann das Ereignis geschah: Mit einer ID wird das Fenster der Route danach beurteilt, sodass eine Nachricht, die warten musste, trotzdem die Route ihrer Stunde erreicht.
Ein Fallback, der für einen fehlgeschlagenen Kanal eingesprungen ist, zählt als angekommen.
IDs werden 35 Tage in der Zustandsdatei aufbewahrt.

### Die mitgelieferten Routen

Der Benachrichtiger liefert eigene Routen mit; sie kommen zur Schicht der Familie ao hinzu, sofern die zentrale Datei keine Route desselben Namens hat, und die Datei einer Familie ersetzt eine davon über den Namen oder schaltet sie aus (`off = true`).
`aoex ntfr routes --family F` listet sie als `ao:<name>` auf.

| Route | Ereignisse | Kanäle | worum es geht |
|---|---|---|---|
| `migr-alertmanager` | `migr.*` | `channel_kinds = ["alertmanager"]` | die Ereignisse der Migrationsfamilie in Prometheus Alertmanager: jeder `alertmanager`-Kanal der zentralen Datei; ist keiner konfiguriert, wird nichts gesendet und nichts gesagt |
| `moni-servicenow` | `moni.problem.*` | `channel_kinds = ["servicenow"]` | die Probleme von moni (geöffnet, eskaliert, bestätigt, gelöst) als Tickets in ServiceNow: jeder `servicenow`-Kanal der zentralen Datei; ist keiner konfiguriert, wird dort nichts geschrieben und nichts gesagt |
| `moni-jira-sm` | `moni.problem.*` | `channel_kinds = ["jira-sm"]` | dasselbe für Jira Service Management |
| `moni-jira` | `moni.problem.*` | `channel_kinds = ["jira"]` | dasselbe für ein Jira-Projekt, das kein Service-Projekt ist |
| `moni-bmc` | `moni.problem.*` | `channel_kinds = ["bmc"]` | dasselbe für BMC Helix |
| `hlth-alertmanager` | `hlth.*` | `channel_kinds = ["alertmanager"]` | Health in Prometheus Alertmanager, beide Bereiche: AO-Health (`hlth.ao.check.warn`, `hlth.ao.check.fail`, die Erholung `hlth.ao.check.pass`, eine Lösung) und Provider-Health (`hlth.provider.check.*`); jeder `alertmanager`-Kanal der zentralen Datei; ist keiner konfiguriert, wird nichts gesendet und nichts gesagt; die Familiendatei von hlth sendet jeden Bereich über diese Namen auf seinem eigenen Weg (`hlth.ao.*` an die Bereitschaft der Plattform, `hlth.provider.*` an den Betrieb des Bestands) |
| `hlth-admission` | `hlth.admission.*` | `channel_kinds` = jede Art | ein Knoten, der keine neue Arbeit annimmt (`hlth.admission.fail`, wiederholt, solange es dauert), ein Dateisystem nahe dieser Grenze (`hlth.admission.warn`), die Erholung (`hlth.admission.pass`, eine Lösung): jeder Kanal der zentralen Datei, gleich welcher Art; per Mail (`smtp`) nur das Kritische und sein Ende, höchstens eine Mail pro Ursache und Stunde (`mail_min_severity = "critical"`, `mail_every = "1h"`); eine Route desselben Namens in der zentralen Datei oder in der von hlth ersetzt sie |

Die Alertmanager-URL ist die `url` eines `[channel.<name>]` mit `kind = "alertmanager"` in der zentralen Datei:

```toml
[channel.alertmanager]
kind = "alertmanager"
url = "http://alertmanager:9093"
```

### Zeitfenster

```toml
[calendar.office]
timezone = "Europe/Berlin"                   # an IANA name, daylight saving included (default UTC)
days = ["mon-fri"]                           # mon … sun, ranges allowed (default mon-fri)
hours = ["08:00-12:00", "13:00-18:00"]       # one range or several (default 08:00-18:00)
holidays = ["2026-12-24", "2026-12-25"]      # out of hours all day
```

`when = "in-hours"` sendet nur innerhalb der Stunden des Kalenders, `when = "out-of-hours"` nur außerhalb.
Zwei Routen für dasselbe Ereignis, eine `in-hours` an Mail und eine `out-of-hours` an PagerDuty, rufen die Person in Bereitschaft nur nachts.

### Drosselung und Deduplizierung

`throttle` hält eine Route davon ab, denselben Schlüssel innerhalb des Fensters erneut zu senden: Ein flatternder Lauf erreicht einen Kanal höchstens einmal pro Fenster.
Der Schlüssel ist der Name und Gegenstand des Ereignisses (`wfen.run.failed:r7`) oder die Werte der `throttle_key`-Felder.
Die Drosselung gilt pro Route: Eine andere Route desselben Ereignisses zählt für sich.

Zwei Felder halten nur die Mail der Route zurück, ihre anderen Kanäle erfahren alles wie bisher:

```toml
[[route]]
name = "node-news"
events = ["hlth.admission.*"]
channels = ["ops-mail", "ops-chat"]
mail_min_severity = "critical"         # Mail erst ab diesem Schweregrad
mail_every = "1h"                      # höchstens eine Mail pro Ursache und Stunde
```

- Die Ursache ist der Dedup-Schlüssel des Ereignisses.
- Das Ende wird nur gemailt, wenn der Beginn gemailt wurde.
- Die erste Nachricht einer Ursache wird sofort gemailt; was innerhalb des Fensters folgt, wartet und kommt danach als eine Mail (`2 more messages: …`), gesendet von `aoex ntfr deliver digests`. Mit dieser Mail beginnt das nächste Fenster.
- Der Agent von hlth sendet, was von seinen eigenen Nachrichten wartet; für Routen anderer Familien mit `mail_every` läuft `deliver digests` nach Zeitplan.

Die Zustandsdatei hält die Drosselungen über Prozesse hinweg (jedes `send` ist ein eigener Prozess); eine Sperrdatei daneben bringt die Schreiber in eine Reihenfolge.

Jedes Ereignis hat einen **Dedup-Schlüssel**: `--dedup-key K`, sonst `<source>.<stem>:<subject>`.
Der Stamm ist die Art ohne ihr letztes Segment (`problem` von `problem.opened`); der Gegenstand ist das erste vorhandene Feld aus `run`, `sla`, `case`, `asset`, `partner`, `transfer`, `request`, `package`, `trigger` (moni: `<trigger>/<asset>`).
Ein Trigger und seine Lösung teilen ihn: `moni.problem.opened` und `moni.problem.resolved` desselben Problems sind `moni.problem:disk/h1`.

### Trigger und Lösung

Ein Ereignis ist ein *Trigger* oder eine *Lösung* (`--action trigger | resolve`).
Eine Art, die auf `.resolved`, `.released`, `.recovered` oder `.cleared` endet, ist standardmäßig eine Lösung.
Eine Lösung geht dorthin, wohin ihr Trigger ging: Das Muster einer Route mit demselben Stamm nimmt sie an (`run.failed` nimmt `run.recovered` an), ihre Mindestschwere hält sie nicht zurück, und sie passiert das Zeitfenster und die Drosselung.
PagerDuty, Opsgenie/JSM, Splunk On-Call, Alertmanager und die Service-Desks schließen, was der Trigger mit demselben Dedup-Schlüssel geöffnet hat; die anderen Ziele tragen sie als Nachricht mit der Überschrift `[RESOLVED]`.

### Nachrichtenvorlagen

Eine **Vorlage** formuliert, was ein Kanal bekommt: seinen Titel (der Betreff der Mail nach der Marke `[AO] [<severity>]`, der Kopf der Chat-Nachricht) und seinen Text (der Body über den Feldern), in MiniJinja.
Der Aufbau eines Ziels (Block Kit, eine Adaptive Card, eine PagerDuty-Zusammenfassung) bleibt Sache des Ziels.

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

- Welche Vorlage eine Zustellung nutzt: die `template` der Route, sonst die Vorlage, deren `kinds` die Art des Kanals nennt, sonst keine (das Ereignis, wie die Familie es geschrieben hat).
- Was eine Vorlage liest: `event`, `source`, `kind`, `severity`, `severity_word`, `action`, `action_word`, `title`, `text`, `fields`, `labels`, `link`, `host`, `at`, `dedup_key`, `channel`, `channel_kind`.
- Ein Teil, den eine Vorlage auslässt (`title` oder `text`), bleibt, wie er war.
- Eine Vorlage, die sich nicht kompilieren lässt, ein `lang` außer `en` oder `de`, ein Eintrag in `kinds`, der keine Kanalart ist, und eine Route, die eine nicht vorhandene Vorlage nennt, werden beim Lesen der Datei abgewiesen (`aoex ntfr channels` nennt sie).
- Eine Vorlage, die an einem Ereignis scheitert (ein fehlendes Feld, ihr Schrittlimit), lässt dieses Ereignis, wie es war; das Detail der Zustellung sagt, warum.
- `aoex ntfr send … --dry-run true` zeigt, was jeder Kanal bekäme (`rendered`: die Vorlage, der Titel, der Text).

### Stummschaltungen, Wartungsfenster und Inhibition

Drei Dinge halten ein Ereignis zurück, bevor eine Route es sendet, für die Ereignisse jeder Familie; eine Lösung wird nie zurückgehalten.

| was | wie es gehalten wird | was es zurückhält |
|---|---|---|
| eine **Stummschaltung** | `aoex ntfr add silence --event GLOB --match FIELD=GLOB --from T --to T \| --for 2h`, `list silences`, `remove silence --id sil-<n>`; neben dem Zustand gehalten (`$AO_DATA/state/ntfr/silences.json`), eine beendete 30 Tage lang | die Ereignisse ihrer `--event`-Globs, deren Felder auf jedes `--match` passen, von … bis |
| ein **Wartungsfenster** von moni | `aoex moni create maintenance-window` — die `$AO_HOME/config/moni/maintenance.yaml` von moni (Einstellung `moni.watch.maintenance`, `AO_MONI_WATCH_MAINTENANCE`); von ntfr nur gelesen | jedes Ereignis über ein Asset, das es abdeckt, solange ein Vorkommen dauert: Das Feld `asset` des Ereignisses, sonst sein Feld `host`, `node` oder `target`, sonst der Host, der es ausgelöst hat, beginnt mit dem Asset-Präfix des Fensters |
| **Inhibition** | `[[inhibit]]` in der zentralen Datei | solange ein Alarm der `source`-Ereignisse mit mindestens `source_min_severity` (Standard critical) offen ist, die `target`-Ereignisse mit denselben Werten der `equal`-Felder |

```toml
[[inhibit]]
source = ["moni.problem.*"]
source_min_severity = "critical"
target = ["moni.problem.*", "run.failed"]
equal = ["asset"]
```

- Ein zurückgehaltenes Ereignis wird nirgendwohin gesendet; `send` und `routes --event` sagen, warum: `silenced by sil-3`, `in maintenance (moni window mw-1)`, `inhibited by moni.problem:down/h1`.
- Die Inhibition liest die offenen Alarme im Zustand des Benachrichtigers (gehalten, solange es `[[inhibit]]`-Regeln gibt; ein Alarm ohne seine Lösung wird nach einem Tag vergessen).
- Eine Stummschaltung, die auf alles passt (kein `--event`, kein `--match`), und eine, deren Ende vorbei ist, werden abgewiesen.

### Sammelmeldungen und Gruppen

Eine Route mit `digest` oder `group_by` sendet nichts sofort: Sie sammelt ihre Ereignisse, und `aoex ntfr deliver digests` (nach Zeitplan jede Minute, wie `escalate notices`) sendet jede Sammlung, deren Fenster vorbei ist, als **eine** Nachricht.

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

- Die Nachricht: Der Titel sagt, wie viele Ereignisse es sind und aus welcher Gruppe (`3 events for asset=h1 (route by-asset)`), der Text listet sie auf (Zeit, Schweregrad, Ereignis, Titel; höchstens 200, der Rest gezählt), der Schweregrad ist der höchste von ihnen; die Nachricht einer Gruppe trägt die Felder der Gruppe; die `template` der Route formuliert sie.
- Eine Lösung wird gesammelt wie ein Trigger (ihre Zeile sagt `resolved`).
- Stummschaltungen, das Zeitfenster und die Drosselung werden beurteilt, wenn ein Ereignis eintrifft; `send` sagt `gathered into its digest (2 so far, due …)`.
- Eine Sammelmeldung, deren Zustellungen alle fehlschlugen, wird behalten und beim nächsten Lauf erneut versucht; `deliver digests --dry-run true` zeigt die fälligen.
- `digest` und `group_by` schließen einander aus; eine sammelnde Route kann nicht eskalieren.

## Ziele

Jedes Ziel ist ein `[channel.<name>]` mit einer `kind`.
Ein Secret ist eine Referenz; jedes Web-Ziel nimmt `timeout_secs` (Standard 10) und `retries` (Standard 2: Ein Verbindungsfehler, 408, 429 oder ein 5xx wird mit wachsender Pause erneut versucht, `Retry-After` bis 5 s wird beachtet).
Ein fehlender Schlüssel wird beim Lesen der Datei genannt (`missing field routing_key`, `` `from` (a sending number) or `messaging_service_sid` is missing ``).

| Art | Transport | Nutzlast | Lösung |
|---|---|---|---|
| `smtp` | SMTP: `tls = none \| starttls \| tls` (Standard `starttls`, Port 587; `tls` 465; `none` 25), AUTH PLAIN; kein `host` = das lokale Mail-Relay (127.0.0.1:2525, kein TLS, keine Anmeldung) | eine Text-Mail: Betreff `[AO] [<severity>] <title>`, der Text, die Felder | eine Mail `[AO] [resolved] …` |
| `webhook` | HTTP POST JSON; `token` → `Authorization: Bearer`; `hmac_secret` → `X-AO-Timestamp` + `X-AO-Signature: sha256=<hex HMAC-SHA256 of "<timestamp>.<body>">`; einfache `headers` | das Ereignis: `event`, `source`, `kind`, `severity`, `action`, `dedup_key`, `title`, `text`, `fields`, `link`, `at`, `host` | das Ereignis mit `action: resolve` |
| `slack` | ein Incoming Webhook | Block Kit: Kopf, Text, bis zu 10 Felder, eine Kontextzeile, eine Schaltfläche *Open*; `text` ist der Fallback | eine Nachricht |
| `teams` | die URL „When a Teams webhook request is received“ eines Teams-Workflows (Workflows / Power Automate) | eine Nachricht mit einer Adaptive Card 1.4 (Titel in der Farbe des Schweregrads, Text, ein Fact Set, eine Aktion *Open*) | eine Nachricht |
| `mattermost` | ein Incoming Webhook | der Kopf als Text, ein Anhang mit der Farbe, dem Text und den Feldern | eine Nachricht |
| `google-chat` | der Incoming Webhook eines Google-Chat-Bereichs (`…/v1/spaces/<space>/messages?key=…&token=…`); `thread = true` sendet `threadKey` = den Dedup-Schlüssel mit `messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD` | `text` = der Kopf (der Fallback) und eine `cardsV2`-Karte: Kopfzeile (Kopf; Ereignis, Host, Zeit), der Kopf in der Farbe des Schweregrads, der Text, die Felder als dekorierte Texte, eine Schaltfläche *Open* | eine Nachricht (mit `thread = true` im Thread des Triggers) |
| `rocketchat` | eine Rocket.Chat-Integration für Incoming Webhooks (`…/hooks/<id>/<token>`); optional `channel`, `alias`, `emoji`, `avatar` | der Kopf als Text, ein Anhang mit der Farbe, dem Text, den Feldern, der Link als Titel-Link | eine Nachricht, grün |
| `discord` | ein Discord-Kanal-Webhook (`https://discord.com/api/webhooks/<id>/<token>`); optional `username`, `avatar_url`, `thread_id` | der Kopf als Inhalt, ein Embed: Titel, Text, bis zu 25 Inline-Felder, die Farbe als Zahl, Fußzeile (Ereignis, Host), Zeitstempel, der Link; Erwähnungen aus | eine Nachricht, grün |
| `telegram` | die Bot API: `POST <url>/bot<bot_token>/sendMessage` (`url` Standard `https://api.telegram.org`); `bot_token` per Referenz (nie angezeigt: ein Fehler nennt `<bot_token>`), `chat_id` eine Zahl oder `@channelname`, optional `message_thread_id` | HTML: der Kopf fett, der Text, bis zu 20 Felder, die Ereigniszeile, ein Link *Open*; Info-Ereignisse kommen stumm | eine stumme Nachricht |
| `matrix` | Client-Server-API: `PUT /_matrix/client/v3/rooms/<room>/send/m.room.message/<txn>`, Bearer-Access-Token; ein Alias `#name:server` wird zuerst aufgelöst | `m.text` mit einem HTML-`formatted_body` | eine Nachricht |
| `pagerduty` | Events API v2 (`url` Standard `https://events.pagerduty.com/v2/enqueue`) | `trigger` mit Zusammenfassung, Schweregrad, Quelle, Komponente = Familie, den Feldern als Custom Details, `dedup_key` | `resolve` des Dedup-Schlüssels |
| `opsgenie` | Alerts API, `Authorization: GenieKey`; `flavor = jsm` (Jira Service Management Operations, `https://api.atlassian.com/jsm/ops/integration` — das zu verwendende) oder `opsgenie` (Standard `https://api.opsgenie.com`, EU `https://api.eu.opsgenie.com`; der Support von Opsgenie endet am 2027-04-05, und `aoex ntfr channels` sagt das bei jedem solchen Kanal) | ein Alarm: Nachricht, Alias = Dedup-Schlüssel, Beschreibung, Details, Entität = Gegenstand, Priorität P1 critical · P2 error · P3 warning · P5 info, Team-Responder, Tags | Schließen über den Alias |
| `splunk-oncall` (auch `victorops`) | die Integration über den REST-Endpunkt: `POST <url>/<api_key>/<routing_key>` (`url` Standard `https://alert.victorops.com/integrations/generic/20131114/alert`); `api_key` per Referenz (nie angezeigt), `routing_key` im Klartext | `message_type` CRITICAL bei critical und error · WARNING bei warning · INFO bei info, `entity_id` = der Dedup-Schlüssel, `entity_display_name` = der Titel, `state_message` = der Text, `state_start_time`, `host_name`, `monitoring_tool` AO, `alert_url` = der Link, die Felder als `ao_field_<name>` | `message_type` RECOVERY derselben `entity_id` |
| `alertmanager` | `POST <url>/api/v2/alerts`; Bearer-`token` oder `username` + `password` | ein Alarm: Labels `alertname` = `<family>.<stem>`, `family`, `severity`, `dedup_key`, `instance`, die Label-Felder des Ereignisses (`--label`; ohne sie `subject`) und die `labels` des Kanals; Annotationen Zusammenfassung, Beschreibung, Ereignis, Felder; `endsAt` jetzt + `active_hours` (Standard 24) | dieselben Labels mit `endsAt` = jetzt (der Schweregrad beim Öffnen wird im Zustand gehalten) |
| `twilio` | Programmable Messaging, `POST /2010-04-01/Accounts/<sid>/Messages.json`, Basic Auth | eine SMS pro Nummer (≤ 300 Zeichen: Kopf, Gegenstand, Familie, Host) | eine SMS `[RESOLVED] …` |
| `sns` | AWS SNS `Publish`, signiert mit SigV4 (`https://sns.<region>.amazonaws.com/`) | eine SMS pro Nummer (`AWS.SNS.SMS.SMSType` standardmäßig Transactional, optionale Absender-ID) oder eine Nachricht an `topic_arn` | eine Nachricht |
| `ntfy` | JSON-Publish an den Server (Standard `https://ntfy.sh`); Bearer-`token`, `username` + `password` oder anonym | Topic, Titel, Text, Priorität 5 critical · 4 error · 3 warning · 2 info, Tags, Klick = der Link | Priorität 2, ein Häkchen-Tag |
| `gotify` | `POST <url>/message`, `X-Gotify-Key` = das Anwendungs-Token | Titel, Text, Priorität 10 · 8 · 5 · 2, der Link als Klick-URL | Priorität 2 |
| `splunk-hec` | der HTTP Event Collector von Splunk: `POST <url>/services/collector/event` (eine `url`, die bereits auf `/services/collector…` endet, wird so verwendet, wie sie ist), `Authorization: Splunk <token>` | `time` (Epoch-Sekunden), `host`, `source` (Standard `ao`), `sourcetype` (Standard `ao:notification`), `index` (Standard: der des Tokens), das Ereignis-JSON als `event` | das Ereignis mit `action: resolve` |
| `syslog` | RFC 5424 über `transport = udp` (Standard, Port 514), `tcp` (Octet Counting) oder `tls` (RFC 5425, Port 6514; `ca_file` für eine private CA) | `<PRI>1 time host ao pid <event> [ao@32473 event= severity= action= dedup= <fields>] <head — text>`; `format = "cef"` setzt einen CEF-Datensatz in den Nachrichtenteil | Schweregrad notice, `action="resolve"` |
| `snmp` | eine SNMP-Benachrichtigung über UDP (`address` host:port, Standardport 162): `version = "2c"` (Standard) mit einer `community` oder `version = "3"` mit einem `user` des User-based Security Model — `auth_protocol` sha256 (Standard), sha512 oder sha1 mit `auth_password`, AES-128-Verschlüsselung mit `priv_password`, die `engine_id` dieses Absenders in Hex (Standard: die Enterprise-Nummer und der Name des Hosts); `inform = true` sendet einen InformRequest, der auf die Response der Station wartet (`timeout_secs`, `retries`; Version 2c) | ein SNMPv2-Trap: `sysUpTime.0`, `snmpTrapOID.0` = `<enterprise_oid>.0.1` und die Objekte `<enterprise_oid>.1.1.0` … `.1.10.0`: Familie, Ereignis, Schweregrad (1 info · 2 warning · 3 error · 4 critical), Titel, Text, Host, Zeit, Dedup-Schlüssel, Link, Felder (`name=value; …`); `enterprise_oid` Standard `1.3.6.1.4.1.32473.1` (die Enterprise-Nummer für Dokumentation: setzen Sie Ihren eigenen Teilbaum); die MIB ist `specs/mibs/AO-NOTIFICATION-MIB.txt` | `snmpTrapOID.0` = `<enterprise_oid>.0.2` mit demselben Dedup-Schlüssel |

### Die Service-Desks (das Add-on `ntfr.enterprise`)

Die Service-Desk-Ziele kommen mit der Standard-Edition.
Im Open-Source-Teil wird ein solcher Kanal mit diesem Hinweis angezeigt und sendet nichts; jeder andere Kanal funktioniert.

| Art | Transport | ein Ticket | Lösung |
|---|---|---|---|
| `icsf` | das eigene ICT-Service-Management von AO: `via = cli` (`aoex-icsf open \| add note \| resolve incident`, `AO_ICSF_BIN`) oder `via = rest` (die REST-API von icsf, das Sitzungs-Token eines Dienstkontos) | ein Incident `[AO <event>] <title>` über den Kanal `alert` (anfragende Stelle: die Quelle des Ereignisses), Auswirkung × Dringlichkeit hoch × hoch critical · hoch × mittel error · mittel × mittel warning · niedrig × niedrig info, Service, CI (sonst das Feld `ci` des Ereignisses), Kategorie (sonst das Feld `category` des Ereignisses) und zugewiesene Person des Kanals; ein Incident pro Dedup-Schlüssel — eine Wiederholung oder ein neues Mitglied einer korrelierten Gruppe (`moni.group:<id>` von moni) ist eine Notiz daran; ein `icsf.*`-Ereignis wird nie gesendet (eine Schleife) | löst den Incident mit einer Notiz, wenn sich das letzte Mitglied löst; davor eine Notiz |
| `servicenow` | die REST-API der Instanz: `mode = event` (Standard; Event Management, `POST /api/global/em/jsonv2`) oder `mode = incident` (die Table API, `/api/now/table/incident`); `instance` + `username` + `password` (Basic) oder `token` (OAuth Bearer), oder `connection` = eine prvd-Verbindung vom Typ `servicenow` | Event: Quelle `AO`, event_class `AO <family>`, Node und Resource aus dem Feld `asset`, metric_name = der Trigger, type = das Ereignis, message_key = der Dedup-Schlüssel, Schweregrad 1 critical · 2 error · 4 warning · 5 info (`severity` übersteuert), die Felder, der Link und die Zuweisungsgruppe in additional_info; Incident: `[AO <event>] <title>`, Auswirkung/Dringlichkeit 1/1 critical · 1/2 error · 2/2 warning · 3/3 info (`impact_urgency` übersteuert), correlation_id = der Dedup-Schlüssel, Kontaktart Monitoring, die Zuweisungsgruppe (`assignment_groups` pro Familie, sonst `assignment_group`, sonst die Zuweisungsregeln der Instanz), `caller`, `category`, das Feld `ci` des Ereignisses als cmdb_ci; ein Incident pro Dedup-Schlüssel — eine Wiederholung oder ein neues Gruppenmitglied ist eine Work Note, ein verlorener Zustand findet den offenen Incident über seine correlation_id; eine Bestätigung in AO ist eine Work Note (ein Alarm: `acknowledged`); ein `servicenow.*`-Ereignis oder eine Bestätigung durch `servicenow` wird nie gesendet (eine Schleife) | Event: Schweregrad 0 (Clear) desselben message_key; Incident: Zustand 6 mit `close_code` (Standard `Solved (Permanently)`) und Close Notes — wenn sich das letzte Mitglied löst |
| `jira-sm` | die REST-API v2 von Jira (Cloud: `username` + API-`token`; Data Center: ein persönliches Access-`token`) | ein Issue des Service-`project`: `[AO <event>] <title>`, `issue_type` (Standard `[System] Incident`), die Priorität des Schweregrads (`priority` übersteuert), `fields` für das, was das Projekt verlangt; Notizen sind interne Kommentare | der Übergang in einen Status der Kategorie done (`transition` nennt einen), mit `resolution`, wo er eine verlangt |
| `jira` | dieselbe API und dieselbe Anmeldung | derselbe Vorgang in einem Projekt, das kein Service-Projekt ist: `issue_type` (Standard `Task`), Notizen sind einfache Kommentare | derselbe Übergang |
| `bmc` | die REST-API der Plattform BMC Helix; ein Token aus `username` + `password`, nach dem Aufruf zurückgegeben | ein Incident für die Person `first_name` `last_name`, Auswirkung und Dringlichkeit des Schweregrads, `values` für das, was der Desk verlangt (Firma, Support-Gruppe); Notizen sind Work-Log-Einträge | Status Resolved mit `status_reason` und einer Lösung |

EIN TICKET PRO ALARM: Der Benachrichtiger hält einen Datensatz pro Alarm und lässt jeweils eine Benachrichtigung dazu durch; ein neues Ticket wird nur geöffnet, wenn weder der Datensatz noch der Desk selbst ein offenes hat.
Die Anfrage, die ein Ticket öffnet, wird nie von selbst wiederholt: Nach einer Antwort, die nicht ankam, sieht die nächste Benachrichtigung zuerst im Desk nach.
Eine Wiederholung oder ein weiteres Mitglied einer korrelierten Gruppe ist eine Notiz am Ticket; es wird geschlossen, wenn sich das letzte Mitglied löst.
`aoex ntfr list tickets` listet die offenen auf.

Das ältere `kind = "chat"` mit `flavor = slack | mattermost | teams` ist dasselbe wie die drei Arten.
`channels` vermerkt eine Teams-URL eines Office-365-Connectors (`*.webhook.office.com`): Microsoft stellt diese Connectors ein; die URL eines Teams-Workflows ersetzt sie.

### Ein Beispiel pro Ziel

```toml
[channel.mail]
kind = "smtp"
from = "AO <noreply@aomation.net>"
to = ["ops@example.com"]
```

- Ein smtp-Kanal, der keinen `host` nennt, übergibt an das lokale Mail-Relay des Knotens (Familie mail, `mail`): 127.0.0.1:2525, kein TLS, keine Anmeldung; das Relay stellt direkt oder über den Provider des Bestands zu.
- `--mail-to` ohne einen smtp-Kanal nutzt ebenfalls das Relay, mit Absender `AO <noreply@<node>>`.
- Eine Anmeldung (`username`, `password`) braucht einen `host`: Das Relay nimmt keine an.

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

### ServiceNow: die Verbindung in beide Richtungen

Ein `servicenow`-Kanal nimmt die Probleme von moni über die mitgelieferte Route `moni-servicenow` an; ohne einen solchen Kanal wird nichts in ServiceNow geschrieben.
Das Integrationskonto braucht die Rollen `evt_mgmt_integration` (Events, Modus `event`) oder `itil` (Incidents, Modus `incident`) und Lesezugriff auf `em_alert` / `incident` für den Rückweg.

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

Die prvd-Verbindung liegt unter `$AO_HOME/config/ntfr/connections/servicenow/<name>.yaml` (sonst `$AO_HOME/config/connections/servicenow/<name>.yaml`): `instance_url`, `auth_method` (`basic` oder `oauth` — Client Credentials gegen `/oauth_token.do` mit `client_id`), `user` und die Secrets `password` / `client_secret` nur als `<secret>_env` oder `<secret>_file`.

Die Adresse der Instanz (`instance`, `instance_url`) ist ein Hostname oder eine `https://`-Adresse. Einfaches `http://` wird nur für einen Test auf derselben Maschine angenommen (`127.0.0.1`, `localhost`, `[::1]`). Ein Ziel, das mit `http://` zu einem anderen Host eingerichtet ist, liefert nicht aus und sagt warum: auf `https://` ändern.

### Jira Service Management, Jira und BMC Helix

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

Prüfen Sie diese drei gegen Ihre eigene Instanz, bevor Sie sich auf sie verlassen (`aoex ntfr test --channel jira`): Sie sind nur gegen Stellvertreter getestet.

- `jira-sm`: Die Eigenschaft, die einen Kommentar intern macht (`sd.public.comment`), ist nicht gegen eine Instanz bestätigt.
- `bmc`: Anlegen, Ändern und das Work Log folgen der Dokumentation von BMC; der Anmeldepfad, die Syntax der Suche und die Werte des Servicetyps und der gemeldeten Quelle sind nicht gegen eine Instanz bestätigt.

### Der Rückweg von PagerDuty, Opsgenie, Jira Service Management, Splunk On-Call und Alertmanager

`aoex ntfr sync acknowledgements` (nach Zeitplan, jede Minute) liest jeden Alarm zurück, den ein PagerDuty-, Opsgenie- (JSM eingeschlossen), Splunk-On-Call- oder Alertmanager-Kanal offen hält.
PagerDuty: REST API v2 „List incidents“ (`GET /incidents?incident_key=<dedup key>&date_range=all`) mit dem `api_token` des Kanals (ein REST-API-Schlüssel mit Lesezugriff, per Referenz; `api_url` Standard `https://api.pagerduty.com`); kein `api_token` = nicht zurückgelesen, das wird gesagt.
Opsgenie: Alert API „Get alert“ (`GET /v2/alerts/<dedup key>?identifierType=alias`) mit dem `api_key` des Kanals (die API-Integration braucht Lesezugriff).
Jira Service Management (`flavor = "jsm"`): JSM Operations REST API „Get alert by alias“ (`GET <api_url>/api/<cloud_id>/v1/alerts/alias?alias=<dedup key>`, `api_url` Standard `https://api.atlassian.com/jsm/ops`) mit Basic Auth aus `api_user` und `api_token` (ein Atlassian-API-Token per Referenz; Scope `read:ops-alert:jira-service-management`); der Integrationsschlüssel kann nicht lesen — ohne die drei wird der Alarm nicht zurückgelesen, das wird gesagt.
Der `status` `acked` von JSM (oder `acknowledged: true`) bedeutet bestätigt, `closed`/`resolved` gelöst; die Person ist der `owner` des Alarms (der Anzeigename dessen, der ihn übernommen hat — JSM nennt im Alarm selbst niemanden, der bestätigt hat).
Splunk On-Call: die Incident-Liste der Public API (`GET <api_url>/api-public/v1/incidents`, `api_url` Standard `https://api.victorops.com`) mit `api_id` und `api_token` des Kanals (eine API-ID und ein Schlüssel per Referenz); der Incident, dessen `entityId` der Dedup-Schlüssel ist, seine `currentPhase` `ACKED` oder `RESOLVED`, die Person und die Nachricht seines letzten Übergangs; ohne die beiden wird der Alarm nicht zurückgelesen, das wird gesagt.
Alertmanager: `GET /api/v2/alerts?filter=dedup_key="<key>"`; ein Silence über dem Alarm ist seine Bestätigung, durch den `createdBy` des Silence mit dessen `comment` (`GET /api/v2/silence/<id>`).
Der zurückgelesene Zustand wird am Alarm gehalten; eine Bestätigung dort bestätigt die offenen Meldungen des Dedup-Schlüssels (ihre Eskalation stoppt) und — einmal — die AO-Probleme, für die er steht, über `aoex moni acknowledge problem` mit dem Werkzeug und der Person als Kommentar (`acknowledged in PagerDuty (pd) by Alice`).
Eine dort vorgenommene Lösung wird am AO-Problem vermerkt — einmal, über `aoex moni add note` (`resolved in Splunk On-Call (vo) by bob`): Das Problem selbst endet, wenn sich die eigene Prüfung von moni erholt.
Eine korrelierte Gruppe ist dort ein Alarm: Ihre Mitglieder kommen unter einen Dedup-Schlüssel, und der Alarm endet mit dem letzten von ihnen, nicht mit der ersten Erholung.
`--dry-run` liest und zeigt, was bestätigt oder vermerkt würde; nichts wird bestätigt, vermerkt oder gehalten.

### Der Rückweg von den Service-Desks

`aoex ntfr sync tickets` (nach Zeitplan, jede Minute) liest jedes offene Ticket und hält seine Nummer und seinen Zustand.
Sobald jemand im Desk daran arbeitet (in Bearbeitung, zugewiesen, ein Alarm bestätigt) oder es dort erledigt ist, werden die AO-Probleme, für die es steht, bestätigt — einmal, im Namen des Desks, mit Nummer und Zustand als Kommentar (`ServiceNow INC0010042: In Progress (assigned to Beth Anglin)`), über `aoex moni acknowledge problem` (`AO_MONI_BIN`).
Das AO-Problem löst sich, wenn sich seine Prüfung erholt; ein Ticket, das vorher im Desk geschlossen wurde, wird im Kommentar genannt.
`sync tickets --dry-run` liest die Desks und zeigt, was es bestätigen würde; nichts wird bestätigt oder gehalten.
`send --dry-run` zeigt die Anfrage, die ein Service-Desk bekäme (`payloads`: Methode, URL, Body — nie eine Anmeldeinformation).

## Das Zustellprotokoll, der Fallback, ein Kanal, der immer wieder fehlschlägt

Jede Zustellung wird aufbewahrt: eine JSON-Zeile in `$AO_DATA/state/ntfr/deliveries/deliveries-YYYY-MM-DD.jsonl` (neben der Zustandsdatei; `AO_NOTIFY_LOG` nennt ein anderes Verzeichnis).
Ein Datensatz hält die Zeit, das Ereignis, seinen Schweregrad, seine Aktion und seinen Dedup-Schlüssel, den Gegenstand, die Route, den Kanal und seine Art, ob erfolgreich oder nicht, was die Gegenseite gesagt hat oder warum es fehlschlug.
Eine Fallback-Zustellung nennt den Kanal, für den sie eingesprungen ist; die Zustellung einer Eskalation nennt die Richtlinie, die Stufe und die Person.
`AO_NOTIFY_LOG_DAYS` Tage werden aufbewahrt (Standard 30); ältere Tagesdateien werden entfernt, wenn die Datei eines neuen Tages begonnen wird.
`aoex ntfr list deliveries` zeigt das Protokoll (`--failed`, `--channel`, `--since`).

Die Ereignisse des Enterprise Asset Management (plnt, aspm, asrm, mntc, work, wlph) werden ebenfalls aufbewahrt, ob eine Route sie nahm oder nicht: eine JSON-Zeile in `events/events-YYYY-MM-DD.jsonl` neben der Zustandsdatei.
Eine Zeile ist ein Ereignis des Korrelators, `{id, at, attrs}`: `aoex eamp list correlations` faltet sie, und `aoex crlt correlate` liest die Datei, wie sie ist.
Sie enthält Name, Schweregrad, Titel, Dedup-Schlüssel und benannte Fakten des Ereignisses, nicht seinen Body.
`AO_NOTIFY_EVENT_FAMILIES` nennt andere Familien; die Ereignisse einer nicht genannten Familie werden nicht aufbewahrt, denn ihre Fakten können für eine einzelne Person bestimmt sein (ein Einladungslink).

Eine Route kann `fallback = ["<channel>", …]` nennen: Wenn eine ihrer Zustellungen fehlschlägt, geht die Benachrichtigung auch an die Fallback-Kanäle, an jeden einmal; die fehlgeschlagene Zustellung wird trotzdem gemeldet (Exit 1).

Der Zustand zählt die Fehlschläge jedes Kanals in Folge; eine gelungene Zustellung beendet die Folge.
Ein Kanal, der `AO_NOTIFY_FAILING_AFTER`-mal in Folge fehlschlug (Standard 3), SCHLÄGT IMMER WIEDER FEHL: `aoex ntfr list failing-channels` sagt das, und die Plattformüberwachung von moni öffnet das Problem `ntfr-channel-failing@<channel>` (warning), bis der Kanal wieder zustellt.

```toml
[[route]]
name = "problems"
events = ["moni.problem.*"]
channels = ["pd"]
fallback = ["ops-mail"]
```

## Bereitschaft und Eskalation

Die zentrale Datei kann PERSONEN mit den Kanälen nennen, die sie erreichen, DIENSTPLÄNE mit Personen im Wechsel und ESKALATIONSRICHTLINIEN mit Stufen.
Ein Dienstplan: `timezone`, `members` (im Wechsel), `turn` (`week` oder `day`), `handover` (lokal `HH:MM`, Standard `09:00`), `start` (das Datum, an dem die erste Schicht des ersten Mitglieds beginnt) und `[[rota.<name>.override]]`-Vertretungen (`member`, lokal `from` und `to`).
Die Schichten folgen der Uhrzeit vor Ort: Eine Übergabe bleibt über eine Zeitumstellung hinweg bei ihrer lokalen Uhrzeit.
Die Stufen einer Richtlinie: jede ein `rota` (seine diensthabende Person zu dem Zeitpunkt, an dem sie benachrichtigt wird) oder `channels`, und `after` (seit dem Öffnen der Meldung; `0m` = sofort); die Wartezeiten steigen von Stufe zu Stufe.
Eine Route nennt eine Richtlinie mit `escalation = "<policy>"`: Ein Trigger geht sofort an Stufe 0 und öffnet eine MELDUNG (eine pro Richtlinie und Dedup-Schlüssel); `aoex ntfr escalate notices` (nach Zeitplan, jede Minute) benachrichtigt die nächste Stufe, sobald ihre Wartezeit vorbei ist, solange niemand bestätigt hat.
Eine Bestätigung stoppt das: `aoex ntfr acknowledge notice --dedup-key K`, ein Ereignis desselben Dedup-Schlüssels, dessen Art auf `.acknowledged` endet (`moni.problem.acknowledged` von moni), oder eine von `sync acknowledgements` zurückgelesene.
Die Lösung geht an jede Stufe, die die Meldung benachrichtigt hat, und schließt sie; eine gelöste Meldung wird eine Woche aufbewahrt.
Eine Vertretung braucht keine Änderung der Datei: `aoex ntfr add override --rota ops --member bob --from 2026-12-24T00:00 --to 2026-12-27T00:00` übernimmt den Dienst sofort, `aoex ntfr list overrides` zeigt jede Vertretung mit der Person, die sie eingetragen hat, `aoex ntfr remove override --id ovr-1` gibt den Dienst zurück.
Die per Kommando eingetragenen Vertretungen werden neben dem Zustand des Benachrichtigers aufbewahrt (`overrides.json`); wo zwei dieselbe Zeit abdecken, gilt die zuletzt eingetragene, vor denen aus der Datei.
`aoex ntfr show on-call` sagt, wer Dienst hat und warum; `aoex ntfr list notices` zeigt Stufe, Person und Bestätigung jeder Meldung.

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

### Die eigenen Regeln einer Person: Dringlichkeit, Verzögerung, Ruhezeiten

Ohne Regeln wird eine Person über `channels` benachrichtigt, sofort.
Mit Regeln nennt jede Regel Kanäle, eine `min_severity` und optional `after`: Die Eskalationsstufe eines Dienstplans benachrichtigt die Person über die Regeln, die der Schweregrad des Ereignisses erreicht — die ohne `after` sofort, die anderen über `aoex ntfr escalate notices`, sobald `after` vergangen ist, seit die Stufe die Person erreicht hat, solange niemand bestätigt hat (jede einmal).
Ruhezeiten (`from`, `to` lokal `HH:MM`, über Mitternacht, wenn `to` vor `from` liegt; `timezone`; `min_severity`, Standard critical): Ein Ereignis darunter wird der Person dann nicht gesendet; die eigenen Kanäle der Route bekommen es trotzdem.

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

Die Person pflegt sie auch per Kommando, ohne die Datei: `aoex ntfr add contact-rule --person alice --channel alice-sms --min-severity critical --after 5m`, `remove contact-rule --id cr-1`, `list contact-rules [--person alice]`, `add quiet-hours --person alice --from 22:00 --to 07:00 --timezone Europe/Berlin`, `remove quiet-hours --person alice`.
Sie liegen neben dem Zustand des Benachrichtigers (`contact-rules.json`): So gehaltene Regeln stehen neben denen der Datei, so gehaltene Ruhezeiten ersetzen die der Datei.
Ihre Bearbeitung in der Personenansicht der GUI ist nicht gebaut.

### Vom Telefon aus bestätigen: der signierte Link

Mit `[acklink]` in der zentralen Datei trägt ein Trigger, der eine Meldung öffnet, das Feld `acknowledge`: einen Link `<base_url>?t=<token>`.
Mail, Chat und SMS zeigen ihn unter den Feldern; eine ntfy-Nachricht bekommt eine Schaltfläche *Acknowledge*.
Eine später benachrichtigte Eskalationsstufe bekommt einen eigenen Link, für ihre Person.

```toml
[acklink]
base_url = "https://ao.example.net/ntfr/ack"   # https (plain http only on the loopback)
key = "file:$AO_HOME/config/ntfr/ack.key"       # by reference; at least 32 bytes
ttl = "4h"                                      # how long a link works (default 4h)
```

- Das Token ist `<payload>.<signature>` in base64url: Die Nutzlast nennt den Dedup-Schlüssel, die benachrichtigte Person und das Ende seiner Gültigkeit; die Signatur ist HMAC-SHA256 mit dem Schlüssel.
- Ein Token, dessen Signatur nicht stimmt oder dessen Zeit vorbei ist, bestätigt nichts.
- `aoex ntfr acknowledge link --token T` bestätigt jede offene Meldung des Dedup-Schlüssels im Token, durch die Person, die der Link nennt (oder `--by`); `--dry-run true` prüft es und zeigt die Meldungen.
- Der Listener (`aoex ntfr serve`) beantwortet den Link: `GET /ack?t=…` zeigt eine Seite, die nachfragt, ihr `POST` bestätigt — die Linkvorschau eines Chats bestätigt nie.
- Die Beantwortung des Links im GUI-Daemon (`/api/v1/notify/ack`) ist nicht gebaut.

## Alarmannahme: Alarme fremder Werkzeuge in die Routen

Ein `[intake.<name>]` lässt ein anderes Werkzeug seine Alarme an dieselben Routen, Dienstpläne, Eskalationen, Stummschaltungen und Vorlagen übergeben wie die eigenen Ereignisse von AO.

```toml
[intake.prom]
format = "alertmanager"                 # alertmanager | json | mail
source = "prom"                         # the name its events carry (routes: "prom.*")
key = "env:AO_NOTIFY_INTAKE_PROM"       # by reference: the listener's shared secret

[intake.zabbix-mail]
format = "mail"
source = "zbx"
```

| Format | was eine Nachricht enthält | die Ereignisse |
|---|---|---|
| `alertmanager` | der Webhook des Alertmanagers (Version 4) | eines pro Alarm: `<source>.alert.firing` oder `.alert.resolved`; Schweregrad aus dem Label `severity` (sonst warning); Titel = die Annotation `summary` (sonst der alertname); Text = `description`; die Labels als Label-Felder; der Link = `generatorURL`; Dedup-Schlüssel `<source>.alert:<fingerprint>` |
| `json` | ein Ereignis oder eine Liste: `title` (Pflicht), `kind` (Standard `alert.firing`), `severity`, `text`, `fields`, `labels`, `link`, `action`, `dedup_key` | die Quelle ist immer die der Annahme — ein Absender kann nicht für eine AO-Familie sprechen; ein `dedup_key` bleibt unter dem Namen der Annahme |
| `mail` | eine Mail nach RFC 5322, reiner Text | `<source>.mail.received` (ein Betreff, der mit `RESOLVED` oder `[RESOLVED]` beginnt: `.mail.resolved`); der Betreff ist der Titel, `[critical]`, `[error]`, `[warning]`, `[info]` darin der Schweregrad; der Body der Text; `from` ein Feld; Dedup-Schlüssel = der Betreff ohne seine Marken |

Zwei Wege hinein:

- `aoex ntfr receive alerts --intake NAME --file F` (`-` = stdin): kein Daemon — die Pipe eines Mailservers (`| aoex ntfr receive alerts --intake zabbix-mail`), ein Cron-Job, ein Test; `--dry-run true` zeigt die Ereignisse und wohin sie gehen würden.
- Der Listener `aoex ntfr serve` (Loopback, Standard `127.0.0.1:7894`; der Eingang leitet an ihn weiter): `POST /intake/<name>` mit `Authorization: Bearer <key>` (Alertmanager: `http_config.authorization.credentials`), `GET /healthz`. Ein falscher Schlüssel ergibt 401, eine unbekannte Annahme 404, eine Nachricht über `max_bytes` (Standard 1 MiB) 413.

Der Listener ist AUS: Der Benachrichtiger betreibt keinen Daemon, solange ein Betreiber ihn nicht einschaltet; `specs/deploy/systemd/ao-ntfr-serve.service` wird mitgeliefert und von keiner Installation aktiviert.

## Secrets per Referenz

Ein Passwort, Token oder Schlüssel steht **nie im Klartext** in der Datei: Es ist `env:NAME` oder `file:PATH` (`$AO_HOME`, `$AO_DATA` und andere `$NAME` werden expandiert).
Ein Klartextwert wird beim Lesen der Datei verweigert — `aoex ntfr channels` nennt das Problem und endet mit 1.
Eine URL darf im Klartext oder als Referenz stehen; eine Incoming-Webhook-URL trägt ihr eigenes Secret, deshalb ist dort eine Referenz die bessere Wahl.
`channels` und `routes` geben nie ein Secret aus: Eine referenzierte URL zeigt ihre Referenz, eine im Klartext nur ihr Schema und ihren Host.
Die Dateien gehören unter `$AO_HOME/config/` (nie in das `~/.config` des Kontos, eine Regel der Flotte), mit Modus 600, wenn sie Dateien mit Secrets nennen.

## Die Ereignisse, die die Familien auslösen

| Ereignis | Schweregrad | ausgelöst von | Felder |
|---|---|---|---|
| `wfen.run.failed` | error | der Workflow-Engine, am Ende eines fehlgeschlagenen Laufs der obersten Ebene | `run`, `card`, `failed_step`, `family`, `user` |
| `wfen.run.held` | warning | `aoex wfen hold run` | `run`, `card`, `by` |
| `wfen.run.released` | info | `aoex wfen release run` | `run`, `card`, `by` |
| `wfen.sla.at-risk` | warning | dem Zeitplan-Takt des Workflow-Daemons, einmal pro SLA, Tag und Urteil | `sla`, `for`, `run`, `deadline`, `forecast_end` |
| `wfen.sla.breached`, `wfen.sla.missed` | error | demselben | dieselben |
| `wfen.trigger.dead-lettered` | error | der Workflow-Engine, wenn der Start eines Triggers nach seinen Wiederholungen nicht zugestellt wurde (das Ereignis ging an den Dead-Letter-Bus) | `trigger`, `event`, `type`, `source`, `reason`, `attempts`, `dead_letter` |
| `wfen.run.completed` | info | den Alarmregeln des Enterprise-Servers (`wfen-daemon`) | `run`, `card` |
| `moni.problem.opened`, `.escalated` | der des Problems | der Überwachung von moni, über eine Aktion `kind: notify` | `trigger`, `asset`, `level` |
| `moni.problem.resolved` | info (eine Lösung) | derselben | `trigger`, `asset` |
| `prot.restore.refused` | error | `scan malware` verweigert eine Wiederherstellung (Malware gefunden, der Scan unvollständig) | `package`, `chain`, `path`, `reason`, `user`, `command` |
| `prot.legal-hold.placed` | warning | ein gesetzter Legal Hold | `case`, `hold`, `package`, `chain`, `by`, `reason`, `command` |
| `prot.legal-hold.released` | info (eine Lösung) | ein aufgehobener Legal Hold | dieselben |
| `prot.access.refused` | warning | ein verweigerter Aufruf: keine Sitzung, keine Rolle, eine fehlende oder ungültige Freigabe nach dem Vier-Augen-Prinzip | `command`, `user`, `reason` |
| `mftr.transfer.failed` | error | eine Übertragung schlug fehl (senden, empfangen, auflisten, verschlüsseln, entschlüsseln; eine eingehende Partnerdatei in `mftr serve`) | `transfer`, `partner`, `protocol`, `direction`, `reason`, `command`, `run`, `card` |
| `mftr.partner.error` | error | der Fehler lag beim Partner: Verbindung, Authentifizierung, Host-Key, TLS, abgelehnt, MDN abgelehnt | `partner`, `transfer`, `protocol`, `host`, `reason`, `command` |
| `ctpl.approval.requested` | warning | eine Self-Service-Anfrage wartet auf eine Freigabe nach dem Vier-Augen-Prinzip | `request`, `requester`, `product`, `card` |
| `ctpl.approval.granted`, `ctpl.approval.rejected` | info (eine Lösung) | über die Freigabe wurde entschieden | `request`, `requester`, `by`, `product`, `card` |
| `migr.job.failed` | critical | `aoex migr run`: der Schritt-Workflow einer Phase schlug fehl | Labels `job`, `kind`, `source`, `target`, `plan`, `phase`; Felder `value` (der Exit-Status), `run`, `card` |
| `migr.job.succeeded` | info (eine Lösung) | dasselbe, abgeschlossen | dieselben Labels |
| `migr.cutover.waiting` | warning | die Cutover-Bedingung wartet | die Labels, `phase` = `cutover`; Felder `reason`, `value` |
| `migr.cutover.refused` | warning | `aoex migr run --phase cutover` von einem Cutover-Gate verweigert | dieselben; Feld `reason` |
| `migr.cutover.done` | info (eine Lösung) | der Cutover ist abgeschlossen | dieselben Labels |
| `migr.check.failed`, `migr.check.ok` (eine Lösung) | warning, info | `aoex migr check cutover`; die Cutover-Bedingung | die Labels und `check`; Felder `value`, `run`, `card` |
| `migr.validate.mismatch`, `migr.validate.ok` (eine Lösung) | critical, info | `aoex migr check` | die Labels, `phase` = `validate`; Felder `value` (die Unterschiede), `compare` |
| `ctpl.access.refused` | warning | eine verweigerte Freigabe: kein Recht zum Genehmigen, die eigene Anfrage | `request`, `user`, `reason`, `product`, `card` |
| `ntfr.test` | info | `aoex ntfr test` | `config` |

wfen sagt, was es zugestellt hat, in Meldungen des Laufs (WFEN2006I zugestellt, WFEN2007W nicht zugestellt); eine Benachrichtigung lässt die Arbeit nie fehlschlagen.
Jede Familie hat einen Ausschalter: `AO_WFEN_NOTIFY`, `AO_PROT_NOTIFY_MODE`, `AO_MFTR_NOTIFY`, `AO_CTPL_NOTIFY_ENABLED`, `AO_MIGR_NOTIFY` = `off`.
Die Ereignisse von migr: [migr configs.md §8](../../../../cl/migr/docs/md/configs.md).

## Wie eine Familie ihn aufruft

Über das Kommando: `aoex ntfr send --output json --event … --title … [--severity …] [--text …] [--field K=V]… [--label K=V]… [--action trigger|resolve] [--dedup-key K] [--channel C]…` (`AO_NOTIFY_BIN` nennt das Binary, sonst `aoex-ntfr` im PATH oder in `$AO_HOME/bin`).
Ein `--label` ist ein Feld, das auch den Alarm identifiziert — ein eigenes Alertmanager-Label, gleich am Trigger und an seiner Lösung (ein Job, eine Quelle, eine Phase; nie ein Messwert oder eine Lauf-ID).
Die Antwort auf stdout ist `{"event", "action", "dedup_key", "delivered": [{"channel", "kind", "ok", "detail"}], "decisions": [{"route", "file", "verdict", "channels"}], "problems", "ok"}`; Exit 1, wenn eine Zustellung fehlschlug.
Ein Host ohne den Benachrichtiger benachrichtigt niemanden — die Familien bleiben ohne ihn baubar und lauffähig; die Familien starten ihn als optionalen Prozess.
Die Crate `ntfr-lib` ist dieselbe Implementierung als Bibliothek.

## Testsendungen

`aoex ntfr test` sendet `ntfr.test` direkt an jeden Kanal oder an die genannten (`--channel C`), an den Routen vorbei.
`aoex ntfr test --family F --event E [--severity S] [--field K=V]…` sendet ein Testereignis `F.E` über die wirksamen Routen von F, vorbei an deren Zeitfenster und Drosselung, und zeigt, welche Routen es angenommen haben.

## Die GUI

Das Fenster „Configuration“ jeder Familie hat einen Abschnitt *Notifications*: die wirksamen Routen der Familie (Datei und Status pro Route), ihre eigene Routendatei zum Bearbeiten (mit `routes --routes-file` geprüft, bevor sie geschrieben wird) und eine Schaltfläche *send test* (`test --family`).
Das eigene Fenster des Benachrichtigers hat außerdem *Service desk tickets*: die offenen Tickets und den Abgleich ihres Zustands, jedes Kommando als Formular.
Der guip-Daemon stellt es unter `GET /api/v1/notify/routes?family=F`, `PUT /api/v1/notify/routes?family=F` und `POST /api/v1/notify/test` bereit.

## Wie es getestet wird

Die Unit-Tests treiben jedes Ziel gegen lokale Mock-HTTP-Server (Form der Nutzlast, Signatur, Auth-Header, Wiederholungen), einen Syslog-Listener (UDP, TCP) und einen geskripteten SMTP-Server.
Das Szenario `notify` führt Mail, Webhook und Chat gegen lokale Senken aus (`fixtures/notify/sink.py`: ein SMTP-Server und ein HTTP-Empfänger auf freien Loopback-Ports); mit gesetztem `MAILPIT_SMTP=host:port` und `MAILPIT_API=http://…` geht die Mail an ein mailpit und wird über dessen API zurückgelesen.
Das Szenario `notify-more-channels` stellt Google Chat, Rocket.Chat, Discord, Telegram, Splunk On-Call und Splunk HEC an eine lokale HTTP-Senke zu, die für den Endpunkt jedes Produkts steht: Form der Nutzlast, der Thread-Schlüssel, das Token im Telegram-Pfad und die HEC-`Authorization`, eine Lösung, die als RECOVERY derselben Entity-ID gesendet wird, und kein Secret in irgendeiner Ausgabe.
Das Szenario `notify-snmp` sendet einen Trigger und seine Lösung an `snmptrapd` von net-snmp auf dem Loopback, einen echten Empfänger: einen SNMPv2c-Trap, ein SNMPv2c-Inform, das `snmptrapd` bestätigt, einen mit HMAC-SHA-256 authentifizierten SNMPv3-Trap und einen mit AES-128 verschlüsselten; ein Trap mit falschem Passwort wird nicht angenommen, ein unbeantwortetes Inform schlägt fehl, kein Secret steht in irgendeiner Ausgabe; es wird übersprungen, wo `snmptrapd` nicht installiert ist.
- Die Unit-Tests für snmp prüfen die BER-Kodierung, die Schlüssellokalisierung nach RFC 3414 gegen den eigenen Vektor des RFC, den Authentifizierungscode und die AES-128-CFB-Entschlüsselung der Scoped PDU.
- Ein SNMPv3-Inform wird beim Lesen des Kanals abgewiesen: Sein Empfänger ist die autoritative Engine und muss zuerst ermittelt werden.
- Kein Lauf gegen das Netzwerkmanagementsystem eines Herstellers ist aufgezeichnet.
Das Szenario `notify-routes` löst Routen pro Familie auf (ersetzen, aus, forced, Produktschicht, Zeitfenster, eine Kandidatendatei), sendet Tests über sie und drosselt einen flatternden Lauf.
Die Live-Prüfungen (`scripts/notify-live.sh [aoex-ntfr]`) laufen gegen Container auf dem Loopback und entfernen sie am Ende: mailpit (`docker.io/axllent/mailpit`) für smtp, ntfy (`docker.io/binwiederhier/ntfy`), Alertmanager (`quay.io/prometheus/alertmanager`, firing und resolved), Gotify (`docker.io/gotify/server`), ein Matrix-Homeserver (`docker.io/matrixconduit/matrix-conduit`, ein Raum-Alias aufgelöst), Syslog-Listener für UDP, TCP (CEF) und TLS mit einer privaten CA und icsf über `aoex-icsf` auf einem Scratch-Speicher (ein Incident geöffnet und gelöst).
Die Szenarien `notify-servicenow` und `notify-service-desks` laufen gegen Stellvertreter von ServiceNow, Jira Service Management und BMC Helix mit den dokumentierten Antworten: Fünf Benachrichtigungen gleichzeitig öffnen ein Ticket, sein Zustand kommt zurück, das Ende des Alarms schließt es. Keine Instanz dieser drei wurde erreicht.
Slack, Teams, Mattermost, Google Chat, Rocket.Chat, Discord, Telegram, Webhook, PagerDuty, Opsgenie/JSM, Splunk On-Call, Splunk HEC, Twilio und SNS sind nur gegen Mock-Server und Senken geprüft: Kein Lauf gegen den echten Endpunkt ist aufgezeichnet.
