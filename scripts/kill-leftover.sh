#!/usr/bin/env bash
# Usage: kill-leftover.sh PROCESS_NAME CONTEXT LOG_FILE
#
# SIGKILL all of the current user's processes named PROCESS_NAME. If any were
# found, append a timestamped entry with CONTEXT and their details to LOG_FILE.

process_name="$1"
context="$2"
log_file="$3"

pids=$(pgrep --uid "$(id -u)" --exact "$process_name")
if [ -z "$pids" ]; then
	exit 0
fi

mkdir -p "$(dirname "$log_file")"
{
	echo "$(date --iso-8601=seconds) $context: leftover $process_name processes"
	ps -o pid,ppid,etime,args -p $pids
	echo
} >> "$log_file"

echo "WARNING: killed leftover $process_name processes, see $log_file" >&2
kill -9 $pids
