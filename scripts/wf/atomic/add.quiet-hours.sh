#!/usr/bin/env bash
# add quiet-hours.sh — standalone shell form of ../../../specs/run/wf/atomic/add.quiet-hours.yaml.
# Give a person quiet hours: below --min-severity nothing reaches the
# person then
# 1 step(s).
# Required (export as environment variables): PERSON, QUIET_FROM,
# QUIET_TO
# Optional (--flag, or environment variable): --workflow, --workload,
# --timezone, --notify-severity, --dry-run, --output, --time-limit,
# --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${PERSON:?required — set the PERSON environment variable}"
: "${QUIET_FROM:?required — set the QUIET_FROM environment variable}"
: "${QUIET_TO:?required — set the QUIET_TO environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
TIMEZONE="${TIMEZONE:-}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-critical}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --timezone) TIMEZONE="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: quiet-hours"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr add quiet-hours --person "${PERSON}" --from "${QUIET_FROM}" --to "${QUIET_TO}" --timezone "${TIMEZONE}" --min-severity "${NOTIFY_SEVERITY}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "add quiet-hours complete."
