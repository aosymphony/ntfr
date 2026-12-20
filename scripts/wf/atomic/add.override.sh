#!/usr/bin/env bash
# add override.sh — standalone shell form of ../../../specs/run/wf/atomic/add.override.yaml.
# Put a stand-in into an on-call rota for a while
# 1 step(s).
# Required (export as environment variables): ROTA, MEMBER,
# OVERRIDE_FROM, OVERRIDE_TO
# Optional (--flag, or environment variable): --workflow, --workload,
# --comment, --by, --json, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${ROTA:?required — set the ROTA environment variable}"
: "${MEMBER:?required — set the MEMBER environment variable}"
: "${OVERRIDE_FROM:?required — set the OVERRIDE_FROM environment variable}"
: "${OVERRIDE_TO:?required — set the OVERRIDE_TO environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
COMMENT="${COMMENT:-}"
BY="${BY:-}"
JSON="${JSON:-false}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --comment) COMMENT="$2"; shift 2 ;;
    --by) BY="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: override"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr add override --rota "${ROTA}" --member "${MEMBER}" --from "${OVERRIDE_FROM}" --to "${OVERRIDE_TO}" --comment "${COMMENT}" --by "${BY}" --json "${JSON}"

log "add override complete."
