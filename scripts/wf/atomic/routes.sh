#!/usr/bin/env bash
# routes.sh — standalone shell form of ../../../specs/run/wf/atomic/routes.yaml.
# The routes in force for a family: the defaults (layer ao), the
# product's and the family's own, each with its file and how it stands
# (own, inherited, forced, replaced, off); with --event, which routes
# would take that event now. Exit 1 when a file is wrong
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-event, --family, --notify-field, --json, --product,
# --notify-routes-file, --notify-severity
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_EVENT="${NOTIFY_EVENT:-}"
FAMILY="${FAMILY:-ao}"
NOTIFY_FIELD="${NOTIFY_FIELD:-}"
JSON="${JSON:-false}"
PRODUCT="${PRODUCT:-}"
NOTIFY_ROUTES_FILE="${NOTIFY_ROUTES_FILE:-}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-error}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-event) NOTIFY_EVENT="$2"; shift 2 ;;
    --family) FAMILY="$2"; shift 2 ;;
    --notify-field) NOTIFY_FIELD="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    --product) PRODUCT="$2"; shift 2 ;;
    --notify-routes-file) NOTIFY_ROUTES_FILE="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: routes"
timeout 28800 aoex ntfr routes --event "${NOTIFY_EVENT}" --family "${FAMILY}" --field "${NOTIFY_FIELD}" --json "${JSON}" --product "${PRODUCT}" --routes-file "${NOTIFY_ROUTES_FILE}" --severity "${NOTIFY_SEVERITY}"

log "routes complete."
