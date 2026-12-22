#!/usr/bin/env bash
# Replaced by tools/gate, and by tools/pins.py for what RECORD=1 and RECORD_COVERAGE=1 did.
if [ "${RECORD:-0}" = 1 ]; then command="tools/pins.py record workshop"
elif [ "${RECORD_COVERAGE:-0}" = 1 ]; then command="tools/pins.py record coverage"
else command="tools/gate extended"; fi
echo "extended_gate.sh is gone. Run: $command" >&2
exit 64
