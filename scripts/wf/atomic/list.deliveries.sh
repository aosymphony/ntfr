#!/usr/bin/env bash
# list deliveries.sh — standalone shell form of ../../../specs/run/wf/atomic/list.deliveries.yaml.
# The delivery log: one line per delivery — when, the event, the
# route, the channel, ok or why it failed
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-channel, --failed, --since, --limit, --output, --time-
# limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_CHANNEL="${NOTIFY_CHANNEL:-}"
FAILED="${FAILED:-false}"
SINCE="${SINCE:-24h}"
LIMIT="${LIMIT:-100}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-channel) NOTIFY_CHANNEL="$2"; shift 2 ;;
    --failed) FAILED="$2"; shift 2 ;;
    --since) SINCE="$2"; shift 2 ;;
    --limit) LIMIT="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: deliveries"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr list deliveries --channel "${NOTIFY_CHANNEL}" --failed "${FAILED}" --since "${SINCE}" --limit "${LIMIT}" --output "${OUTPUT}"

log "list deliveries complete."
