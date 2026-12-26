#!/bin/sh
# Prints "epoch rss_mb" for a Docker container or a process until stopped (Ctrl+C).
# Usage: scripts/perf/rss-sample.sh <container-name|pid> [interval_seconds]
# RSS on macOS is lowered by memory compression; read `footprint <pid>` there instead.
set -eu

target=${1:?usage: rss-sample.sh <container-name|pid> [interval_seconds]}
interval=${2:-2}

rss_kb() {
  case "$target" in
    *[!0-9]*) docker top "$target" -o pid,rss 2>/dev/null | awk 'NR==2 {print $2}' ;;
    *) ps -o rss= -p "$target" 2>/dev/null | tr -d ' ' ;;
  esac
}

while :; do
  kb=$(rss_kb)
  if [ -z "$kb" ]; then
    echo "rss-sample: $target is not running" >&2
    exit 1
  fi
  echo "$(date +%s) $((kb / 1024))"
  sleep "$interval"
done
