#!/usr/bin/env bash
# test.sh — standalone shell form of ../../../specs/run/wf/atomic/test.yaml.
# Send a test notification to the channels or through a family's
# routes
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-channel, --family, --notify-event, --notify-severity,
# --notify-field, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_CHANNEL="${NOTIFY_CHANNEL:-}"
FAMILY="${FAMILY:-}"
NOTIFY_EVENT="${NOTIFY_EVENT:-}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-error}"
NOTIFY_FIELD="${NOTIFY_FIELD:-}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-channel) NOTIFY_CHANNEL="$2"; shift 2 ;;
    --family) FAMILY="$2"; shift 2 ;;
    --notify-event) NOTIFY_EVENT="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    --notify-field) NOTIFY_FIELD="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: test"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr test --channel "${NOTIFY_CHANNEL}" --family "${FAMILY}" --event "${NOTIFY_EVENT}" --severity "${NOTIFY_SEVERITY}" --field "${NOTIFY_FIELD}" --output "${OUTPUT}"

log "test complete."
