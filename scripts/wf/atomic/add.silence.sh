#!/usr/bin/env bash
# add silence.sh — standalone shell form of ../../../specs/run/wf/atomic/add.silence.yaml.
# Hold back the events a silence matches for a while (every route,
# every family)
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-event, --match, --from, --to, --for, --comment, --by,
# --dry-run, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_EVENT="${NOTIFY_EVENT:-}"
MATCH="${MATCH:-}"
FROM="${FROM:-}"
TO="${TO:-}"
FOR="${FOR:-}"
COMMENT="${COMMENT:-}"
BY="${BY:-}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-event) NOTIFY_EVENT="$2"; shift 2 ;;
    --match) MATCH="$2"; shift 2 ;;
    --from) FROM="$2"; shift 2 ;;
    --to) TO="$2"; shift 2 ;;
    --for) FOR="$2"; shift 2 ;;
    --comment) COMMENT="$2"; shift 2 ;;
    --by) BY="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: silence"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr add silence --event "${NOTIFY_EVENT}" --match "${MATCH}" --from "${FROM}" --to "${TO}" --for "${FOR}" --comment "${COMMENT}" --by "${BY}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "add silence complete."
