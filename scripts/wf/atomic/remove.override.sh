#!/usr/bin/env bash
# remove override.sh — standalone shell form of ../../../specs/run/wf/atomic/remove.override.yaml.
# Take a stand-in out of its rota: the turns are in force again
# 1 step(s).
# Required (export as environment variables): OVERRIDE_ID
# Optional (--flag, or environment variable): --workflow, --workload,
# --json, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${OVERRIDE_ID:?required — set the OVERRIDE_ID environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
JSON="${JSON:-false}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: override"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr remove override --id "${OVERRIDE_ID}" --json "${JSON}"

log "remove override complete."
