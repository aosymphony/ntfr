#!/usr/bin/env bash
# config migrate.sh — standalone shell form of ../../../specs/run/wf/atomic/config.migrate.yaml.
# Copy `$AO_HOME/config/ao/notify.toml` to
# `$AO_HOME/config/ntfr/notify.toml` (and the state file
# `$AO_DATA/state/ao/notify-state.json` to `state/ntfr/`), once. The
# old files are kept — remove them yourself when the new ones work.
# Refused when the new file exists and differs (--dry-run shows what
# would be done)
# 1 step(s).
# Optional (--flag, or environment variable): --workflow, --workload,
# --dry-run, --json
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
DRY_RUN="${DRY_RUN:-false}"
JSON="${JSON:-false}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: migrate"
timeout 28800 aoex ntfr config migrate --dry-run "${DRY_RUN}" --json "${JSON}"

log "config migrate complete."
