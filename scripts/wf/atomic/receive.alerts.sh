#!/usr/bin/env bash
# receive alerts.sh — standalone shell form of ../../../specs/run/wf/atomic/receive.alerts.yaml.
# Take a third party's alerts into the routes: Alertmanager webhook,
# JSON, a mail
# 1 step(s).
# Required (export as environment variables): NOTIFY_INTAKE
# Optional (--flag, or environment variable): --workflow, --workload,
# --file, --dry-run, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${NOTIFY_INTAKE:?required — set the NOTIFY_INTAKE environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
FILE="${FILE:--}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --file) FILE="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: alerts"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr receive alerts --intake "${NOTIFY_INTAKE}" --file "${FILE}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "receive alerts complete."
