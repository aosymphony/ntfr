#!/usr/bin/env bash
# policy set.sh — standalone shell form of ../../../specs/run/wf/atomic/policy.set.yaml.
# Set a parameter policy — its next version: the command (--command)
# and every parameter of it given a value; a parameter left out or
# given empty is not stored. `--help` lists every parameter a policy
# of each command may hold
# 1 step(s).
# Required (export as environment variables): COMMAND, NAME
# Optional (--flag, or environment variable): --workflow, --workload,
# --description, --dry-run
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${COMMAND:?required — set the COMMAND environment variable}"
: "${NAME:?required — set the NAME environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
DESCRIPTION="${DESCRIPTION:-}"
DRY_RUN="${DRY_RUN:-false}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --description) DESCRIPTION="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: set"
timeout 28800 aoex ntfr policy set --command "${COMMAND}" --description "${DESCRIPTION}" --dry-run "${DRY_RUN}" --name "${NAME}"

log "policy set complete."
