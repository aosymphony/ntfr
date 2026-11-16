#!/usr/bin/env bash
# routes.sh — standalone shell form of ../../../specs/run/wf/atomic/routes.yaml.
# Show the notification routes in force for a family
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-event, --notify-family, --notify-field, --json, --notify-
# product, --notify-routes-file, --notify-severity, --time-limit,
# --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_EVENT="${NOTIFY_EVENT:-}"
NOTIFY_FAMILY="${NOTIFY_FAMILY:-ao}"
NOTIFY_FIELD="${NOTIFY_FIELD:-}"
JSON="${JSON:-false}"
NOTIFY_PRODUCT="${NOTIFY_PRODUCT:-}"
NOTIFY_ROUTES_FILE="${NOTIFY_ROUTES_FILE:-}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-error}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-event) NOTIFY_EVENT="$2"; shift 2 ;;
    --notify-family) NOTIFY_FAMILY="$2"; shift 2 ;;
    --notify-field) NOTIFY_FIELD="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    --notify-product) NOTIFY_PRODUCT="$2"; shift 2 ;;
    --notify-routes-file) NOTIFY_ROUTES_FILE="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: routes"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr routes --event "${NOTIFY_EVENT}" --family "${NOTIFY_FAMILY}" --field "${NOTIFY_FIELD}" --json "${JSON}" --product "${NOTIFY_PRODUCT}" --routes-file "${NOTIFY_ROUTES_FILE}" --severity "${NOTIFY_SEVERITY}"

log "routes complete."
