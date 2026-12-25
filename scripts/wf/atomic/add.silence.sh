#!/usr/bin/env bash
# add silence.sh — standalone shell form of ../../../specs/run/wf/atomic/add.silence.yaml.
# Hold back the events a silence matches for a while (every route,
# every family)
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-event, --silence-match, --silence-from, --silence-to,
# --silence-for, --comment, --by, --dry-run, --output, --time-limit,
# --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_EVENT="${NOTIFY_EVENT:-}"
SILENCE_MATCH="${SILENCE_MATCH:-}"
SILENCE_FROM="${SILENCE_FROM:-}"
SILENCE_TO="${SILENCE_TO:-}"
SILENCE_FOR="${SILENCE_FOR:-}"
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
    --silence-match) SILENCE_MATCH="$2"; shift 2 ;;
    --silence-from) SILENCE_FROM="$2"; shift 2 ;;
    --silence-to) SILENCE_TO="$2"; shift 2 ;;
    --silence-for) SILENCE_FOR="$2"; shift 2 ;;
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
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr add silence --event "${NOTIFY_EVENT}" --match "${SILENCE_MATCH}" --from "${SILENCE_FROM}" --to "${SILENCE_TO}" --for "${SILENCE_FOR}" --comment "${COMMENT}" --by "${BY}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "add silence complete."
