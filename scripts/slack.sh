#!/bin/sh
set -eu

[ $# -eq 2 ] || { printf 'usage: WEBHOOK=<url> sh scripts/slack.sh <title> <url>  (release notes on stdin)\n' >&2; exit 1; }
[ -n "${WEBHOOK:-}" ] || { echo "WEBHOOK is not set: nothing posted to Slack."; exit 0; }

notes="$(tr -d '\r' | sed -E \
  -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' \
  -e 's/^#{1,6} +(.*)$/*\1*/' \
  -e 's/\*\*([^*]+)\*\*/*\1*/g' \
  -e 's/^- /• /' -e 's/^  - /    ◦ /')"
jq -n --arg title "$1" --arg url "$2" --arg notes "$notes" \
  '{text: ("*<\($url)|\($title)>*" + (if $notes == "" then "" else "\n\n\($notes[0:3900])" end)), unfurl_links: false, unfurl_media: false}' \
  | curl -sS --fail -H 'Content-Type: application/json' -d @- "$WEBHOOK"
