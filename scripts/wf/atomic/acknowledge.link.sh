#!/usr/bin/env bash
# acknowledge link.sh — standalone shell form of ../../../specs/run/wf/atomic/acknowledge.link.yaml.
# Acknowledge what a signed acknowledge link names: its escalation
# stops
# 1 step(s).
# Required (export as environment variables): ACK_TOKEN
# Optional (--flag, or environment variable): --workflow, --workload,
# --by, --comment, --dry-run, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${ACK_TOKEN:?required — set the ACK_TOKEN environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
BY="${BY:-}"
COMMENT="${COMMENT:-}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --by) BY="$2"; shift 2 ;;
    --comment) COMMENT="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: link"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr acknowledge link --token "${ACK_TOKEN}" --by "${BY}" --comment "${COMMENT}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "acknowledge link complete."
