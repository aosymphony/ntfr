Recorded ServiceNow REST answers, written from the documented response shapes of
the Table API (`/api/now/table/<table>`, `{"result": …}`; `sysparm_display_value=all`
gives every field as `{value, display_value}`) and the Event Management inbound
API (`POST /api/global/em/jsonv2`). No ServiceNow instance is reachable from the
lab: the channel is tested against these answers and a local fake server only.
