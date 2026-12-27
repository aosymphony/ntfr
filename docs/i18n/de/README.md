---
translated_from: {source: ../README.md, sha256: 6dfc43e18778f5acc5a527d0a0c7d17ef98b5d0d0a64aca0c720b3813d882ee5, lang: de}
---

# ntfr — der Benachrichtiger

**Ein Benachrichtiger, dem jede Familie übergibt, was die Aufmerksamkeit von jemandem braucht: die Kanäle, die Routen je Familie, die Kalender, Drosselung, Secrets per Referenz.** Eine Familie löst ein Event aus (`wfen.run.failed`, `moni.problem.opened`, `prot.restore.refused`, `mftr.transfer.failed`, `ctpl.approval.requested`); der Benachrichtiger entscheidet nach den für diese Familie geltenden Routen, wohin es geht — Mail, Webhook, Chat (Slack, Teams, Mattermost, Matrix), Bereitschaft (PagerDuty, Opsgenie / Jira Service Management, Alertmanager), SMS (Twilio, AWS SNS), Push (ntfy, Gotify), Syslog / CEF und ein Ticket je Alarm in einem Service Desk (das eigene icsf von AO, ServiceNow, Jira Service Management, BMC Helix: das Add-on `ntfr.enterprise`), dessen Nummer und Zustand zum AO-Problem zurückkommen (`sync tickets`).

> **Substrat · Dienst** · Oberflächen: **CLI** (`aoex-ntfr`) + **Bibliothek** (`ntfr-lib`)

## Das Kommando

| Kommando | was es tut |
|---|---|
| `aoex ntfr send --event SOURCE.KIND --title T [--severity S] [--field K=V]… [--channel C]… [--webhook-url U]… [--mail-to A]…` | eine Benachrichtigung dorthin, wohin die Routen ihrer Familie sie schicken, oder an die genannten Kanäle; Exit 1, wenn eine Zustellung fehlschlug |
| `aoex ntfr routes [--family F] [--product P] [--event E] [--routes-file FILE]` | die für eine Familie geltenden Routen: die Standardwerte (Schicht `ao`), die des Produkts und die eigenen der Familie, jede mit ihrer Datei und ihrem Stand |
| `aoex ntfr events` | die Standard-Events, die eine Route nennt |
| `aoex ntfr test [--channel C]… \| --family F --event E` | ein Test direkt an die Kanäle oder über die wirksamen Routen einer Familie |
| `aoex ntfr channels` | die Kanäle, Kalender und Standardrouten der zentralen Datei — nie ein Secret — und was daran falsch ist |
| `aoex ntfr list tickets [--channel C]…` | die offenen Tickets in den Service Desks: die Alarme, für die jedes steht, sein Zustand, ob AO die Antwort kennt |
| `aoex ntfr sync tickets [--channel C]… [--dry-run true]` | ihr Zustand zurückgelesen; das AO-Problem wird bestätigt, sobald jemand an seinem Ticket arbeitet |
| `aoex ntfr list notices`, `acknowledge notice`, `escalate notices` | die Meldungen der Dienstpläne: offene, bestätigte, an die nächste Stufe übergebene |
| `aoex ntfr list deliveries`, `list failing-channels` | das Zustellprotokoll und die Kanäle, die mehrmals in Folge fehlschlagen |
| `aoex ntfr serve` | der Listener für die Alarmannahme und die Bestätigungslinks; standardmäßig aus |
| `aoex ntfr show config` | woher die zentrale Datei und die Zustandsdatei gelesen werden |
| `aoex ntfr set \| get policy` | die Parameterrichtlinien der Flotte (clap) |

## Wo es liest und schreibt

| Datei | was |
|---|---|
| `$AO_HOME/config/ntfr/notify.toml` (`AO_NOTIFY_CONFIG`) | die zentrale Datei: Kanäle, Kalender, die Standardrouten |
| `$AO_HOME/config/<family>/notify.toml` | die eigenen Routen einer Familie (nur Routen) |
| `$AO_DATA/state/ntfr/notify-state.json` (`AO_NOTIFY_STATE`) | Drosselungen und die offenen Alarme (Incident-IDs) |

## Die Aufrufer

wfen, moni, prot, mftr und ctpl starten `aoex-ntfr send …` (`AO_NOTIFY_BIN` nennt ein anderes Binary). Wo ntfr nicht installiert ist, wird niemand benachrichtigt und nichts schlägt fehl — eine Benachrichtigung ist nie ein Grund, dass ein Lauf fehlschlägt. Die Familien starten es als OPTIONALEN Spawn (Familie ao `specs/deploy/spawn-optional.yaml`); die Open/Closed-Zuordnung installiert es beim Bootstrap mit ao, sobald die Zuordnung gilt.

## Dokumente

| | |
|---|---|
| [docs/md/notifications.md](docs/md/notifications.md) | der Benachrichtiger: Kanäle, Routen, Kalender, Secrets, der Abschnitt „Notifications“ der GUI |
| `scripts/notify-live.sh [aoex-ntfr]` | Live-Prüfungen gegen echte Server in Containern auf dem Loopback (mailpit, ntfy, Alertmanager, Gotify, Matrix, Syslog) in einem Wegwerf-Bestand |

## Open/Closed

opn-src, geteilt (`specs/catalogs/open-closed.yaml` der Familie ao): Der Benachrichtiger und seine Ziele sind offen; die Service Desks (`icsf`, `servicenow`, `jira-sm`, `jira`, `bmc`) sind die geschlossene Erweiterung `ntfr.enterprise` (Crate `ntfr-dest-itsm` in cl/ntfr), registriert im Socket `ntfr_lib::desk`. Ohne sie wird ein Service-Desk-Kanal mit dem Hinweis angezeigt, dass er das Add-on braucht; jeder andere Kanal funktioniert.

## Diagramme

- Jedes Bild unten erzeugt `aoex diag` aus einer Quelle, die AO hält — nie von Hand gezeichnet; `aoex diag export --docs` auf dieser Seite zeichnet sie neu, und die Gate-Prüfung check-doc-diagrams der Flotte schlägt bei einem veralteten Bild fehl.
- Die Begriffe: Ein DAG (gerichteter azyklischer Graph) hat Pfeile in eine Richtung und keinen Pfad, der zurückführt — eine Karte, eine Build-Reihenfolge, eine Kette; ein DG (gerichteter Graph) darf einen haben — die Abhängigkeiten der Familien, ein Netzwerk, ein Zustandsautomat.

- Als UML-Komponente: was sie nutzt, wer sie nutzt, die Daemons, die sie mitbringt.

<!-- diag:view uml_component_ntfr -->
![UML: ntfr — Komponenten](docs/diagrams/types/uml_component_ntfr.svg)

- Die Anforderungen der Standards, denen seine Funktionen dienen (SysML-Anforderungsdiagramm).

<!-- diag:view sysml_requirement_ntfr -->
![SysML: ntfr — die Anforderungen, denen es dient](docs/diagrams/types/sysml_requirement_ntfr.svg)
