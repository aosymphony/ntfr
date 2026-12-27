---
kind: manifesto
area: common
translated_from: {source: md/manifesto.md, sha256: 3900a37c5cef114f3bf49f3d3fe5a703cd8f3c673c57bb7cfe44314437db406e, lang: de}
---

# Das Manifest des Benachrichtigers

*Einmal sagen, an die, die es betrifft.*

`ntfr` ist das Substrat, dem jede Familie übergibt, was die Aufmerksamkeit von jemandem braucht; seine Routen entscheiden, wohin ein Ereignis geht — Mail, Chat, Bereitschaft, SMS, Push, Syslog, ein SNMP-Trap oder ein Incident. Es steht unter dem AO-Manifest und dem Substrat-Credo. Bei dieser Arbeit haben wir zu schätzen gelernt:

- **Routen** mehr als in den Code geschriebene Empfänger
- **Die richtige Person** mehr als jede Person
- **Eine bestätigte Zustellung** mehr als eine gesendete Nachricht
- **Secrets per Referenz** mehr als Secrets in der Konfiguration

## Thesen

- **1** Eine Familie löst ein Ereignis aus. Der Benachrichtiger entscheidet, wohin es geht.
  - **1.1** Die Familie nennt, was geschah. Die Routen nennen, wer es wissen muss.
- **2** Jede Familie hat ihre Routen, und jede Route zeigt, woher sie kommt.
  - **2.1** Die Standards, die des Produkts und die eigenen der Familie liegen in Schichten übereinander, und die Schichtung wird gezeigt.
- **3** Eine Benachrichtigung achtet den Kalender und die Rate.
  - **3.1** Wer Dienst hat, wann, und wie oft dieselbe Nachricht wiederholt werden darf.
- **4** Eine fehlgeschlagene Zustellung wird als fehlgeschlagen gemeldet.
  - **4.1** Ein stummer Benachrichtiger ist schlimmer als keiner.
- **5** Jeder Kanal lässt sich ohne echtes Ereignis testen.
- **6** Eine Benachrichtigung kann zu Arbeit werden: ein Incident mit einem Eigentümer, nicht nur eine Nachricht.

## Maximen

1. *Ein Alarm an alle wird von niemandem gelesen.*
2. *Der Pager-Ruf, der nie ankam, bleibt länger in Erinnerung als der Ausfall.*
