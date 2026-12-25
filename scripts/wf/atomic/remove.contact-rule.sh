#!/usr/bin/env bash
# remove contact-rule.sh — standalone shell form of ../../../specs/run/wf/atomic/remove.contact-rule.yaml.
# Take a person's kept contact rule out
# 1 step(s).
# Required (export as environment variables): CONTACT_RULE_ID
# Optional (--flag, or environment variable): --workflow, --workload,
# --dry-run, --output, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${CONTACT_RULE_ID:?required — set the CONTACT_RULE_ID environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
DRY_RUN="${DRY_RUN:-false}"
OUTPUT="${OUTPUT:-text}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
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
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr remove contact-rule --id "${CONTACT_RULE_ID}" --dry-run "${DRY_RUN}" --output "${OUTPUT}"

log "remove contact-rule complete."
