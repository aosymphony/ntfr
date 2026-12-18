#!/usr/bin/env bash
# show on-call.sh — standalone shell form of ../../../specs/run/wf/atomic/show.on-call.yaml.
# Who is on duty: the person each rota names now (or at --at), and why
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-rota, --at, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_ROTA="${NOTIFY_ROTA:-}"
AT="${AT:-}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-rota) NOTIFY_ROTA="$2"; shift 2 ;;
    --at) AT="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: on-call"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr show on-call --rota "${NOTIFY_ROTA}" --at "${AT}" --output "${OUTPUT}"

log "show on-call complete."
