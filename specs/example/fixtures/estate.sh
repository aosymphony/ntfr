#!/usr/bin/env bash
# SOURCED by the ntfr example steps that deliver (`. estate.sh sinks`): the
# local SMTP and HTTP sinks (fixtures/sink.py, loopback, free ports) started
# for this step and stopped when it ends; the central file is rendered with
# their ports. The scratch estate itself (AO_HOME/AO_DATA, the notifier's
# files) is the examples' sandbox: (env + dirs); it is repeated here so the
# script stands alone.
: "${AO_HOME:?}" "${AO_DATA:?}" "${WORK:?}"
_fx="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export AO_NOTIFY_CONFIG="$AO_HOME/config/ntfr/notify.toml"
export AO_NOTIFY_STATE="$AO_DATA/state/ntfr/notify-state.json"
export AO_NOTIFY_EXAMPLE_TOKEN="${AO_NOTIFY_EXAMPLE_TOKEN:-tok-example}"
mkdir -p "$WORK" "$AO_DATA/state/ntfr" "${HOME:?}" "$AO_HOME/config/ntfr" "$AO_HOME/config/wfen"
if [ "${1:-}" = sinks ]; then
    command -v python3 > /dev/null || { echo "SKIP: python3 (the local sinks) is not installed"; exit 77; }
    rm -f "$WORK/smtp.port" "$WORK/http.port"
    python3 "$_fx/sink.py" smtp "$WORK/smtp.port" "$WORK/mail" & _s1=$!
    python3 "$_fx/sink.py" http "$WORK/http.port" "$WORK/http" & _s2=$!
    trap 'kill $_s1 $_s2 2>/dev/null' EXIT
    for _i in $(seq 1 100); do test -s "$WORK/smtp.port" && test -s "$WORK/http.port" && break; sleep 0.1; done
    SP=$(cat "$WORK/smtp.port"); HP=$(cat "$WORK/http.port")
    sed -e "s/@SP@/$SP/g" -e "s/@HP@/$HP/g" "$_fx/notify.toml.in" > "$AO_NOTIFY_CONFIG"
    cp "$_fx/wfen-notify.toml" "$AO_HOME/config/wfen/notify.toml"
fi
