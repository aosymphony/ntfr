#!/usr/bin/env bash
# events.sh — standalone shell form of ../../../specs/run/wf/atomic/events.yaml.
# The standard events a route names without a family, and the kinds
# the families raise for each
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --json
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
JSON="${JSON:-false}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: events"
timeout 28800 aoex ntfr events --json "${JSON}"

log "events complete."
