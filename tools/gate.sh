#!/usr/bin/env bash
# Replaced by tools/gate: the gate before a merge is its extended tier, and what GATE_FULL=1 asked for is --all.
if [ "${GATE_FULL:-0}" = 1 ]; then tier="extended --all"; else tier=extended; fi
echo "gate.sh is gone. Run: tools/gate $tier" >&2
exit 64
