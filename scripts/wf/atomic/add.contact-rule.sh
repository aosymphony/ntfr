#!/usr/bin/env bash
# add contact-rule.sh — standalone shell form of ../../../specs/run/wf/atomic/add.contact-rule.yaml.
# Add a person's own contact rule: which channels, from which
# severity, after how long
# 1 step(s).
# Required (export as environment variables): PERSON, NOTIFY_CHANNEL
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-severity, --after, --by, --dry-run, --output, --time-limit,
# --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${PERSON:?required — set the PERSON environment variable}"
: "${NOTIFY_CHANNEL:?required — set the NOTIFY_CHANNEL environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-info}"
AFTER="${AFTER:-}"
BY="${BY:-}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    --after) AFTER="$2"; shift 2 ;;
    --by) BY="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: contact-rule"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr add contact-rule --person "${PERSON}" --channel "${NOTIFY_CHANNEL}" --min-severity "${NOTIFY_SEVERITY}" --after "${AFTER}" --by "${BY}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "add contact-rule complete."
