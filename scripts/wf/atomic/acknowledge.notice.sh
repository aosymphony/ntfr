#!/usr/bin/env bash
# acknowledge notice.sh — standalone shell form of ../../../specs/run/wf/atomic/acknowledge.notice.yaml.
# Acknowledge the open notices of a dedup key: their escalation stops
# 1 step(s).
# Required (export as environment variables): DEDUP_KEY
# Optional (--flag, or environment variable): --workflow, --workload,
# --by, --comment, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${DEDUP_KEY:?required — set the DEDUP_KEY environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
BY="${BY:-}"
COMMENT="${COMMENT:-}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --by) BY="$2"; shift 2 ;;
    --comment) COMMENT="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: notice"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr acknowledge notice --dedup-key "${DEDUP_KEY}" --by "${BY}" --comment "${COMMENT}" --output "${OUTPUT}"

log "acknowledge notice complete."
