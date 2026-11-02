#!/usr/bin/env bash
# config show.sh — standalone shell form of ../../../specs/run/wf/atomic/config.show.yaml.
# Where the central file is read from now, the new and the old place,
# and whether a migration is due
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

log "Step 1/1: show"
timeout 28800 aoex ntfr config show --json "${JSON}"

log "config show complete."
