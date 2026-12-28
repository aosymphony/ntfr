#!/usr/bin/env bash
# send.sh — standalone shell form of ../../../specs/run/wf/atomic/send.yaml.
# Send a notification: where the effective routes of its family send
# its event, or to the named channels. Exit 1 when a delivery failed
# 1 step(s).
# Required (export as environment variables): NOTIFY_EVENT,
# NOTIFY_TITLE
# Optional (--flag, or environment variable): --workflow, --workload,
# --notify-text, --notify-severity, --notify-field, --notify-label,
# --notify-link, --notify-action, --dedup-key, --notify-message-id,
# --notify-at, --notify-channel, --webhook-url, --mail-to, --mail-via,
# --letter-file, --output, --dry-run, --time-limit, --memory-limit
# Generated from the wfen workflow by ao/gen-wf-scripts.py — edit the yaml.

set -euo pipefail

: "${NOTIFY_EVENT:?required — set the NOTIFY_EVENT environment variable}"
: "${NOTIFY_TITLE:?required — set the NOTIFY_TITLE environment variable}"

WORKFLOW="${WORKFLOW:-wfen}"
WORKLOAD="${WORKLOAD:-wlen}"
NOTIFY_TEXT="${NOTIFY_TEXT:-}"
NOTIFY_SEVERITY="${NOTIFY_SEVERITY:-info}"
NOTIFY_FIELD="${NOTIFY_FIELD:-}"
NOTIFY_LABEL="${NOTIFY_LABEL:-}"
NOTIFY_LINK="${NOTIFY_LINK:-}"
NOTIFY_ACTION="${NOTIFY_ACTION:-}"
DEDUP_KEY="${DEDUP_KEY:-}"
NOTIFY_MESSAGE_ID="${NOTIFY_MESSAGE_ID:-}"
NOTIFY_AT="${NOTIFY_AT:-}"
NOTIFY_CHANNEL="${NOTIFY_CHANNEL:-}"
WEBHOOK_URL="${WEBHOOK_URL:-}"
MAIL_TO="${MAIL_TO:-}"
MAIL_VIA="${MAIL_VIA:-}"
LETTER_FILE="${LETTER_FILE:-}"
OUTPUT="${OUTPUT:-text}"
DRY_RUN="${DRY_RUN:-false}"
TIME_LIMIT="${TIME_LIMIT:-}"
MEMORY_LIMIT="${MEMORY_LIMIT:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --workload) WORKLOAD="$2"; shift 2 ;;
    --notify-text) NOTIFY_TEXT="$2"; shift 2 ;;
    --notify-severity) NOTIFY_SEVERITY="$2"; shift 2 ;;
    --notify-field) NOTIFY_FIELD="$2"; shift 2 ;;
    --notify-label) NOTIFY_LABEL="$2"; shift 2 ;;
    --notify-link) NOTIFY_LINK="$2"; shift 2 ;;
    --notify-action) NOTIFY_ACTION="$2"; shift 2 ;;
    --dedup-key) DEDUP_KEY="$2"; shift 2 ;;
    --notify-message-id) NOTIFY_MESSAGE_ID="$2"; shift 2 ;;
    --notify-at) NOTIFY_AT="$2"; shift 2 ;;
    --notify-channel) NOTIFY_CHANNEL="$2"; shift 2 ;;
    --webhook-url) WEBHOOK_URL="$2"; shift 2 ;;
    --mail-to) MAIL_TO="$2"; shift 2 ;;
    --mail-via) MAIL_VIA="$2"; shift 2 ;;
    --letter-file) LETTER_FILE="$2"; shift 2 ;;
    --output) OUTPUT="$2"; shift 2 ;;
    --dry-run) DRY_RUN="$2"; shift 2 ;;
    --time-limit) TIME_LIMIT="$2"; shift 2 ;;
    --memory-limit) MEMORY_LIMIT="$2"; shift 2 ;;
    -h | --help) grep "^# " "$0" | sed "s/^# //"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

log() { printf '[%s] %s\n' "$(date -u +%FT%TZ)" "$*" >&2; }

log "Step 1/1: send"
${TIME_LIMIT:+timeout ${TIME_LIMIT}} aoex ntfr send --event "${NOTIFY_EVENT}" --title "${NOTIFY_TITLE}" --text "${NOTIFY_TEXT}" --severity "${NOTIFY_SEVERITY}" --field "${NOTIFY_FIELD}" --label "${NOTIFY_LABEL}" --link "${NOTIFY_LINK}" --action "${NOTIFY_ACTION}" --dedup-key "${DEDUP_KEY}" --message-id "${NOTIFY_MESSAGE_ID}" --at "${NOTIFY_AT}" --channel "${NOTIFY_CHANNEL}" --webhook-url "${WEBHOOK_URL}" --mail-to "${MAIL_TO}" --mail-via "${MAIL_VIA}" --letter-file "${LETTER_FILE}" --output "${OUTPUT}" --dry-run "${DRY_RUN}"

log "send complete."
