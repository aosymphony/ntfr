---
kind: analysis
topic: promises
area: common
---

# Notifier — the promise ledger

Every value pair, proposition and maxim of [the notifier manifesto](manifesto.md) is a promise; this ledger says, for each, whether the code keeps it today and which work keeps it where it does not.

| no | promise | state | evidence | the work that keeps it |
|---|---|---|---|---|
| V1 | **Routes** over recipients written into code | kept | `lib/src/routes.rs`: `Route`, `FamilyRoutes`, `Effective::decide`; the families hand an event, not a recipient (`prot/cli/src/notify.rs`, `mftr/cli/src/notify.rs`, `ctpl/lib/src/notify.rs`, `moni/lib/engine/notify/src/lib.rs`); test `routes_match_by_name_prefix_and_severity` | — |
| V2 | **The right person** over every person | partly kept | routes select by event, severity, run / command / card globs and a calendar window (`Route::matches`, `Effective::decide`); throttling (`State::throttle`); who is on duty is left to PagerDuty / Opsgenie (`lib/src/oncall.rs`), the notifier has no rota of its own | see 3.1 |
| V3 | **A delivery confirmed** over a message sent | partly kept | `lib/src/lib.rs`: `Delivery { ok, detail }` records what the far end answered (HTTP status, SMTP reply — test `a_refused_recipient_is_an_error`); the answer is the relay's or endpoint's acceptance, not a person's acknowledgement; no acknowledge comes back from chat, mail or SMS (`emit/docs/md/gap-analysis.md` N25 partial) | two-way acknowledgement: read the acknowledge / resolve back from PagerDuty, Opsgenie, Alertmanager and the ifsv incident and show it on the notification (N25) |
| V4 | **Secrets by reference** over secrets in the configuration | kept | `lib/src/channels.rs`: `Channel::problems` refuses a plain password, token, key or HMAC secret ("give it by reference (env:NAME, file:PATH, vault:…, credential:<name> or safe://…)", the fleet's one grammar, `fndn_prim::secret`); tests `plain_secrets_and_dangling_routes_are_refused`, `references_resolve_from_env_and_file`; scenario `notify` (the `plain.toml` refusal) | — |
| 1 | A family raises an event. The notifier decides where it goes. | kept | `Event` (`source.kind`, severity) handed to `aoex ntfr send`; callers in prot, mftr, ctpl, moni and wfen (`wfen/lib/core/src/lib.rs`: `notifier_call`); `Effective::dispatch`; scenario `notify` | — |
| 1.1 | The family names what happened. The routes name who must know. | kept | the standard event list in `lib/src/lib.rs` (`run.failed`, `sla.breach`, …) and `aoex ntfr events`; channels are named only in routes (`FamilyRoutes::parse` refuses channels in a family file); test `globs_and_standard_events` | — |
| 2 | Every family has its routes, and each route shows where it comes from. | kept | `lib/src/routes.rs`: `Layer`, `EffectiveRoute::label`, `Status`; `aoex ntfr routes --family F`; tests `the_defaults_reach_every_family`, `family_route_files_sit_next_to_the_central_one`; scenario `notify-routes` | — |
| 2.1 | The defaults, the product's and the family's own are layered, and the layering is shown. | kept | `Effective::load` (ao < product < family, `forced`, `off`); tests `a_family_route_replaces_switches_off_and_shadows`, `the_most_specific_layer_decides_and_the_product_sits_between`; scenario `notify-routes` | — |
| 3 | A notification respects the calendar and the rate. | kept | `lib/src/routes.rs`: `Calendar::in_hours` (time zone, days, hours, holidays), `Route::throttle_secs`; `lib/src/state.rs`: `State::throttle`; tests `time_windows_follow_the_calendar_with_its_time_zone`, `a_throttle_holds_a_key_back_for_its_window_and_survives_a_restart` | — |
| 3.1 | Who is on duty, when, and how often the same news may be repeated. | partly kept | when (business-hours calendars) and how often (throttle, dedup keys — test `dedup_keys_join_a_trigger_and_its_resolution`) are kept; who is on duty has no model in ntfr — no rota, no escalation levels (`emit/docs/md/gap-analysis.md` N24 partial) | an on-call rota and escalation levels in the routes: a route names a rota, the rota resolves the person on duty at `now`, unacknowledged notices escalate (N24) |
| 4 | A delivery that failed is reported as failed. | kept | `Delivery::of` turns an error into `ok: false` with the reason; `aoex ntfr send` / `test` exit 1 when a delivery failed (`cli/src/main.rs`); scenario `notify` (the `dead` channel) | — |
| 4.1 | A silent notifier is worse than none. | partly kept | the caller sees a failed delivery; but nothing keeps it: no delivery log, no fallback channel, and the families' `notifier_call` swallows a failed or missing notifier ("nobody to tell, nothing fails") | a delivery record per notification under `$AO_DATA/state/ntfr/`, a fallback route for failed deliveries, and a moni problem when a channel keeps failing |
| 5 | Every channel can be tested without a real event. | kept | `aoex ntfr test [--channel C]` or `aoex ntfr test --family F --event E` (`cli/src/main.rs`: `Test`) sends a synthetic event with its own dedup key; scenarios `notify`, `notify-routes` | — |
| 6 | A notification can become work: an incident with an owner, not only a message. | kept | channel kind `ifsv` (`lib/src/ifsv.rs`): an incident in ifsv with service, CI and assignee, resolved by the resolving event; tests `rest_opens_once_and_resolves_on_the_resolution`, `a_correlated_group_is_one_incident_resolved_by_its_last_member` | — |
| M1 | *An alert sent to everyone is read by no one.* | kept | routes select per event, severity and window; throttling and dedup keep repeats back (see V1, 3) | — |
| M2 | *The page that never arrived is remembered longer than the outage.* | partly kept | a failed page is reported to its caller (see 4); a page that the far end accepted but no one received is not detected, and a failure is not kept (see 4.1, V3) | as in 4.1 and V3 |

kept 11 · partly kept 5 · not yet kept 0
