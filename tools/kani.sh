#!/usr/bin/env bash
# Kani formal verification of dotaoss_proto, dotaoss_wire, dotaoss_core, dotaoss_sim and dotaoss_delta_stream: every crate is
# compiled once and its harnesses are proved side by side under a memory cap. tools/kani.py does the work; the harnesses, their
# lanes and what CBMC may have to work through for each stand in tools/kani_budgets.tsv.
#
# Pinned toolchain: kani-verifier 0.68.0 (CBMC 6.11.0). Any other version fails the run: what a
# harness covers, and what it costs, is only known for this one. Install once with:
#   cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup
#
# Usage:
#   tools/kani.sh [--lane gate|ext|night|all|list] [--list] [--crate NAME]... [--harness ID|PATH|NAME]
#                 [--affected [--base REVISION]] [--again] [--record-budgets]
#   tools/kani.sh [gate|ext|night|all|list]
#
# Lanes:
#   gate   Fast subset across proto, wire, core, and world
#   ext    Full gate + extended verification set (P1-P17, W1-W13, C1-C10)
#   night  Heavy postcard decode (P2), roundtrip (P3) and order admission (C11) harnesses
#   all    Every registered harness (gate + ext + night)
#   list   Print registered harnesses as tab-separated rows (no cargo-kani required)
#
# What runs:
#   --crate     Only the proofs of the crate, whatever else changed.
#   --affected  Only the crates whose proofs a change can reach: the crate itself or a workspace crate it builds on changed.
#               dotaoss_wire and dotaoss_core build on dotaoss_proto and not on each other, dotaoss_sim on dotaoss_core;
#               nothing proved builds on dotaoss_sim, the kits, dotaoss_world, the server or the bots.
#   Proofs that passed with the same content are not compiled or run again: the hash covers the sources of the crate and of
#   the workspace crates it builds on, the manifests of those only its tests build on, the workspace manifest and lock, this
#   runner, the budgets of the crate and the versions of Kani and CBMC. --again (or --no-cache) proves them anew. A run with
#   --harness neither trusts a stamp nor leaves one.
#   A stamp counts within the memory and time limits it was made with alone, and RUSTFLAGS of the caller do not reach a proof.
#
# A proof fails without a satisfied kani::cover!, or when CBMC counts over 20 % more steps, checks or conditions than budgeted.
#
# What some proofs leave out:
#   P2  Decodes every ClientMsg, Order, SeatOrder and Cheat tag, each with a valid payload among those
#       tried, but at fixed short lengths: Cheats with long fields complete only without a target.
#   P3  Roundtrips every Order and SeatOrder, and every ClientMsg but Say and Cheat, so none of the
#       Cheats. Numbers in P3d-P3f are ones postcard writes in one byte (seq also in two), and Hello
#       has no name, key or agent.
#   W3, W12  Take what the inflater and the packer do from models. The codec's own tests and
#       tools/panic_audit.py answer for the two.
#   W9  Drives the server's per-peer counters, but takes the shared buckets from AtomicBuckets, a
#       stand-in for the tokio semaphores the server uses.
#   W10  Drives the server's outbox queue on an array of three entries, with lengths for frames, costs
#       for events and caps of a few entries and 64 bytes, so that every cap is met in a few steps.
#   W11  Ends at the connection's state machine, given any decoded message or a failure to decode one.
#       What the tasks around it do with timers and sockets is tested, not proved.
#   C6-C9  Prove the parts of the simulation that need no world: the purse, the line of orders in flight, the leave to scan and
#       the queue of a unit. What the world hands them is drawn; that it hands them the right thing is tested.
#   C7  C7a and C7b take one step from any line of two orders a tick and one tick of delay, which never holds more than four, so
#       what they prove holds after any number of orders and ticks. C7c and C7d take the same step at the limits of a match (64
#       orders a tick, 30 ticks of delay), from any line of at most four orders; a full one is tested.
#   C11  Proves the admission a client asks for, not the server's checks. The view holds one unit of the seat with at most one
#       ability, one item and one effect, and beside it at most a unit, an item on the ground and a rune that the seat does not
#       see; the tables of abilities and items answer one row, whose flags are drawn, or none. A draft has no view: the match
#       refuses every order then, before it asks for admission.
#   C11h  A cast at a unit the seat does not see is never legal but for one: with Aghanim's Scepter an Electric Vortex is cast
#       around its caster and may be legal, whatever unit is named with it. It is proved to be answered as one that names none,
#       so that nothing of the unit is told.
#
# Environment:
#   KANI_MEM_LIMIT_KB       Per-process virtual memory cap in KiB (default: 10485760 = 10 GiB)
#   KANI_HARNESS_TIMEOUT    CPU seconds CBMC may take for a harness (default: 900; 1800 for night/all)
#   KANI_JOBS               Most harnesses at once (default: the CPU share); each waits until its memory fits (tools/kani_cbmc.py)
#   KANI_LOGS               Optional directory for Kani's output, a file for each crate and each harness
#   DOTAOSS_KANI_STAMP_DIR  Where passed proofs are remembered (default: ${XDG_CACHE_HOME:-~/.cache}/dotaoss/kani-stamps)
#   CARGO_TARGET_DIR        Honored directly when set
# One run at a time on a machine: another waits for it (the lock is $XDG_RUNTIME_DIR/dotaoss-kani.lock).
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
exec python3 -B "$here/tools/kani.py" "$@"
