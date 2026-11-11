---
kind: manifesto
area: common
---

# The Notifier Manifesto

*Say it once, to whom it concerns.*

`ntfr` is the substrate every family hands what needs somebody's attention to; its routes decide where an event goes — mail, chat, on-call, SMS, push, syslog or an incident. It answers to the AO manifesto and to the substrate creed. Doing its work, we have come to value:

- **Routes** over recipients written into code
- **The right person** over every person
- **A delivery confirmed** over a message sent
- **Secrets by reference** over secrets in the configuration

*What we value less is not thrown away; it serves. But appearances multiply without end, and only two things are infinite: the universe and human stupidity. The work is finite. Where the endless meets the finite, the finite decides.*

**Substance decides; appearance serves.**

## Propositions

- **1** A family raises an event. The notifier decides where it goes.
  - **1.1** The family names what happened. The routes name who must know.
- **2** Every family has its routes, and each route shows where it comes from.
  - **2.1** The defaults, the product's and the family's own are layered, and the layering is shown.
- **3** A notification respects the calendar and the rate.
  - **3.1** Who is on duty, when, and how often the same news may be repeated.
- **4** A delivery that failed is reported as failed.
  - **4.1** A silent notifier is worse than none.
- **5** Every channel can be tested without a real event.
- **6** A notification can become work: an incident with an owner, not only a message.

## Maxims

1. *An alert sent to everyone is read by no one.*
2. *The page that never arrived is remembered longer than the outage.*
