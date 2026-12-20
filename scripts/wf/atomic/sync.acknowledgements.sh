#!/usr/bin/env bash
# sync acknowledgements.sh — standalone shell form of ../../../specs/run/wf/atomic/sync.acknowledgements.yaml.
# Read back what people did with the alerts in PagerDuty, Opsgenie,
# Splunk On-Call and Alertmanager
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-channel, --dry-run, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_CHANNEL="${NOTIFY_CHANNEL:-}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-channel) NOTIFY_CHANNEL="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: acknowledgements"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr sync acknowledgements --channel "${NOTIFY_CHANNEL}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "sync acknowledgements complete."
