---
kind: reference
topic: plans
translated_from: {source: md/plans.md, sha256: fbabe54168e38b9d562c4a620667c1805b5aa337d03865ad379684b11f63678c, lang: de}
---

# NTFR-Pläne

*Was laufen wird und wann, ist der Plan der Workflow-Engine ([`../../../wfen/docs/md/plans.md`](../../../wfen/docs/md/plans.md)). ntfr liefert keinen eigenen Plan: Der Benachrichtiger wird aufgerufen, wenn etwas geschieht, deshalb sind seine Sendungen nicht geplant.*

## Wo ntfr in einem Plan steht

- Eine Sendung startet die Familie, die das Ereignis auslöst (wfen am Ende eines fehlgeschlagenen Laufs, die Überwachung von moni, prot, mftr, ctpl), als Prozessaufruf, nicht als geplanter Lauf.
- Ein Kommando `aoex ntfr …`, das an einen Zeitplan gebunden ist, steht im Plan der Engine wie das Kommando jeder anderen Familie:

```sh
aoex wfen plan --hours 24      # every planned run, ntfr's stored commands among them
```

## Was der Plan der Engine auslöst

- Der Zeitplan-Takt des Workflow-Daemons löst `wfen.sla.at-risk`, `wfen.sla.breached` und `wfen.sla.missed` einmal pro SLA, Tag und Urteil aus; die Routen entscheiden, wer davon erfährt.
- Eine Route kann diese über `sla.breach` und `sla.warning` auswählen (die Standardereignisse, `aoex ntfr events`).

## Projekte

- Ein Projekt mit manuellen Schritten wird in `ao-proj` geplant und läuft auf der Workflow-Engine ([`../../../proj/docs/md/commands.md`](../../../../cl/proj/docs/md/commands.md)); ein fehlgeschlagener oder angehaltener Lauf davon erreicht ntfr als Ereignisse der Engine (`wfen.run.failed`, `wfen.run.held`).
