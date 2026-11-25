#!/usr/bin/env bash
# sync tickets.sh — standalone shell form of ../../../specs/run/wf/atomic/sync.tickets.yaml.
# Read back the ServiceNow tickets of the open problems: number and
# state
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-channel, --dry-run, --json, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_CHANNEL="${NOTIFY_CHANNEL:-}"
DRY_RUN="${DRY_RUN:-false}"
JSON="${JSON:-false}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-channel) NOTIFY_CHANNEL="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: tickets"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr sync tickets --channel "${NOTIFY_CHANNEL}" --dry-run "${DRY_RUN}" --json "${JSON}"

log "sync tickets complete."
