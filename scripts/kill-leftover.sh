#!/usr/bin/env bash
# Usage: kill-leftover.sh CONTEXT LOG_FILE PROCESS_NAME...
#
# SIGKILL all of the current user's processes named PROCESS_NAME. If any were
# found, append a timestamped entry with CONTEXT and their details to LOG_FILE.

context="$1"
log_file="$2"
shift 2

for process_name in "$@"; do
	# The kernel truncates process names (comm) to 15 characters.
	pids=$(pgrep --uid "$(id -u)" --exact "${process_name:0:15}")
	if [ -z "$pids" ]; then
		continue
	fi

	mkdir -p "$(dirname "$log_file")"
	{
		echo "$(date --iso-8601=seconds) $context: leftover $process_name processes"
		ps -o pid,ppid,etime,args -p $pids
		echo
	} >> "$log_file"

	echo "WARNING: killed leftover $process_name processes, see $log_file" >&2
	kill -9 $pids
done
