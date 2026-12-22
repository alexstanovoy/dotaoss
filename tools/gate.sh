#!/usr/bin/env bash
# Replaced by tools/gate: what GATE_FULL=1 asked for is a tier of its own now.
if [ "${GATE_FULL:-0}" = 1 ]; then tier="standard --all"; else tier=standard; fi
echo "gate.sh is gone. Run: tools/gate $tier" >&2
exit 64
