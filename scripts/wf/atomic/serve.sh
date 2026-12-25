#!/usr/bin/env bash
# serve.sh — standalone shell form of ../../../specs/run/wf/atomic/serve.yaml.
# Run the listener for alert intake and acknowledge links (switched on
# only on the USER's decision)
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --listen, --max-requests, --listen-port-file, --time-limit,
# --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
LISTEN="${LISTEN:-127.0.0.1:7894}"
MAX_REQUESTS="${MAX_REQUESTS:-0}"
LISTEN_PORT_FILE="${LISTEN_PORT_FILE:-}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --listen) LISTEN="$2"; shift 2 ;;
    --max-requests) MAX_REQUESTS="$2"; shift 2 ;;
    --listen-port-file) LISTEN_PORT_FILE="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: serve"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr serve --listen "${LISTEN}" --max-requests "${MAX_REQUESTS}" --port-file "${LISTEN_PORT_FILE}"

log "serve complete."
