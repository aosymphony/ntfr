#!/usr/bin/env bash
# send.sh — standalone shell form of ../../../specs/run/wf/atomic/send.yaml.
# Send a notification: where the effective routes of its family send
# its event, or to the named channels. Exit 1 when a delivery failed
# 1 step(s).
# Required (export as environment variables): NOTIFY_EVENT,
# NOTIFY_TITLE
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-action, --notify-channel, --notify-dedup-key, --dry-run,
# --notify-field, --json, --notify-link, --notify-mail-to, --notify-
# mail-via, --notify-severity, --notify-text, --notify-webhook-url,
# --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${NOTIFY_EVENT:?required — set the NOTIFY_EVENT environment variable}"
: "${NOTIFY_TITLE:?required — set the NOTIFY_TITLE environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_ACTION="${NOTIFY_ACTION:-}"
NOTIFY_CHANNEL="${NOTIFY_CHANNEL:-}"
NOTIFY_DEDUP_KEY="${NOTIFY_DEDUP_KEY:-}"
DRY_RUN="${DRY_RUN:-false}"
NOTIFY_FIELD="${NOTIFY_FIELD:-}"
JSON="${JSON:-false}"
NOTIFY_LINK="${NOTIFY_LINK:-}"
NOTIFY_MAIL_TO="${NOTIFY_MAIL_TO:-}"
NOTIFY_MAIL_VIA="${NOTIFY_MAIL_VIA:-}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-info}"
NOTIFY_TEXT="${NOTIFY_TEXT:-}"
NOTIFY_WEBHOOK_URL="${NOTIFY_WEBHOOK_URL:-}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-action) NOTIFY_ACTION="$2"; shift 2 ;;
    --notify-channel) NOTIFY_CHANNEL="$2"; shift 2 ;;
    --notify-dedup-key) NOTIFY_DEDUP_KEY="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --notify-field) NOTIFY_FIELD="$2"; shift 2 ;;
    --json) JSON="$2"; shift 2 ;;
    --notify-link) NOTIFY_LINK="$2"; shift 2 ;;
    --notify-mail-to) NOTIFY_MAIL_TO="$2"; shift 2 ;;
    --notify-mail-via) NOTIFY_MAIL_VIA="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    --notify-text) NOTIFY_TEXT="$2"; shift 2 ;;
    --notify-webhook-url) NOTIFY_WEBHOOK_URL="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: send"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr send --action "${NOTIFY_ACTION}" --channel "${NOTIFY_CHANNEL}" --dedup-key "${NOTIFY_DEDUP_KEY}" --dry-run "${DRY_RUN}" --event "${NOTIFY_EVENT}" --field "${NOTIFY_FIELD}" --json "${JSON}" --link "${NOTIFY_LINK}" --mail-to "${NOTIFY_MAIL_TO}" --mail-via "${NOTIFY_MAIL_VIA}" --severity "${NOTIFY_SEVERITY}" --text "${NOTIFY_TEXT}" --title "${NOTIFY_TITLE}" --webhook-url "${NOTIFY_WEBHOOK_URL}"

log "send complete."
