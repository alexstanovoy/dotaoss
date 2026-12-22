#!/usr/bin/env bash
# Sequential, memory-capped Kani formal verification runner for dotaoss_proto,
# dotaoss_wire, and dotaoss_core.
#
# Pinned toolchain: kani-verifier 0.68.0 (CBMC 6.11.0). Any other version fails the run: what a
# harness covers, and what it costs, is only known for this one. Install once with:
#   cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup
#
# Usage:
#   tools/kani.sh [--lane gate|ext|night|all|list] [--list] [--crate NAME] [--harness ID|NAME]
#   tools/kani.sh [gate|ext|night|all|list]
#
# Lanes:
#   gate   Fast subset across proto, wire, and core (target <= 5 min total)
#   ext    Full gate + extended verification set (P1-P17, W1-W13, C1-C5/C10)
#   night  Heavy postcard decode (P2) and roundtrip (P3) harnesses (default timeout 1800s)
#   all    Every registered harness (gate + ext + night; default timeout 1800s)
#   list   Print registered harnesses as tab-separated rows (no cargo-kani required)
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
#
# Environment:
#   KANI_MEM_LIMIT_KB     Per-process virtual memory cap in KiB (default: 10485760 = 10 GiB)
#   KANI_HARNESS_TIMEOUT  Per-harness wall-clock timeout in seconds (default: 300; 1800 for night/all)
#   KANI_LOGS             Optional directory for per-harness raw Kani logs
#   CARGO_TARGET_DIR      Honored directly when set
set -uo pipefail

pinned_version="0.68.0"
install_hint="install kani-verifier $pinned_version via 'cargo install --locked kani-verifier --version $pinned_version && cargo kani setup'"

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
cd "$here" || exit 2

# Registered Kani harnesses: id|lane|crate|harness|cargo_args|kani_args
# Every #[kani::proof] across dotaoss_proto, dotaoss_wire, and dotaoss_core is listed here;
# tools/test_kani_gate.py asserts a strict 1:1 bijection with the source files.
HARNESSES=(
    # --- dotaoss_proto (P1-P17) ---
    "P1|gate|dotaoss_proto|proofs::preamble_total||"
    "P4|gate|dotaoss_proto|proofs::frame_end_bounds||"
    "P6b|gate|dotaoss_proto|proofs::bounded_reserve_cap||"
    "P8|gate|dotaoss_proto|proofs::skipped_ticks_budget||"
    "P8b|ext|dotaoss_proto|proofs::skipped_events_budget||"
    "P10|gate|dotaoss_proto|proofs::vec2_distance_saturates||"
    "P10b|ext|dotaoss_proto|proofs::vec2_monotonic_saturation||"
    "P11|gate|dotaoss_proto|proofs::slot_domains||"
    "P12|gate|dotaoss_proto|proofs::talents_with||"
    "P13|gate|dotaoss_proto|proofs::seat_key_eq||"
    "P14a|gate|dotaoss_proto|proofs::seat_key_from_hex_radix_lemma||"
    "P16|gate|dotaoss_proto|proofs::cheat_modifier_duration||"
    "P2d|ext|dotaoss_proto|proofs::line_decode_no_panic||"
    "P2e|ext|dotaoss_proto|proofs::seat_order_decode_no_panic||"
    "P3a|ext|dotaoss_proto|proofs::match_action_roundtrip||"
    "P3b|ext|dotaoss_proto|proofs::draft_action_roundtrip||"
    "P3c|ext|dotaoss_proto|proofs::camera_target_roundtrip||"
    "P3f|ext|dotaoss_proto|proofs::seat_order_roundtrip||"
    "P5|ext|dotaoss_proto|proofs::frame_reader_sequence||"
    "P6|ext|dotaoss_proto|proofs::bounded_bytes_alloc||"
    "P7|ext|dotaoss_proto|proofs::capped_seq_alloc||"
    "P9a|ext|dotaoss_proto|proofs::fixed_checked_ops||"
    "P9b|ext|dotaoss_proto|proofs::fixed_ratio_rational_spec||"
    "P9c|ext|dotaoss_proto|proofs::fixed_checked_ratio_corners||"
    "P14b|ext|dotaoss_proto|proofs::seat_key_from_hex||-Z stubbing"
    "P15|ext|dotaoss_proto|proofs::valid_version_total||"
    "P15b|ext|dotaoss_proto|proofs::valid_version_length_limit||"
    "P17|ext|dotaoss_proto|proofs::preamble_accumulator||"
    "P2a1|night|dotaoss_proto|proofs::client_msg_hello_decode_no_panic||"
    "P2a1b|night|dotaoss_proto|proofs::client_msg_hello_agent_decode_no_panic||"
    "P2a2|night|dotaoss_proto|proofs::client_msg_control_decode_no_panic||"
    "P2a3|night|dotaoss_proto|proofs::client_msg_order_decode_no_panic||"
    "P2a4|night|dotaoss_proto|proofs::client_msg_seat_order_decode_no_panic||"
    "P2a5|night|dotaoss_proto|proofs::client_msg_cheat_decode_no_panic||"
    "P2a6|night|dotaoss_proto|proofs::client_msg_say_decode_no_panic||"
    "P2a6b|night|dotaoss_proto|proofs::client_msg_say_ping_decode_no_panic||"
    "P2b1a|night|dotaoss_proto|proofs::order_target_low_decode_no_panic||"
    "P2b1b|night|dotaoss_proto|proofs::order_target_high_decode_no_panic||"
    "P2b2|night|dotaoss_proto|proofs::order_other_decode_no_panic||"
    "P2c1|night|dotaoss_proto|proofs::cheat_0_to_6_decode_no_panic||"
    "P2c2|night|dotaoss_proto|proofs::cheat_apply_modifier_decode_no_panic||"
    "P2c3|night|dotaoss_proto|proofs::cheat_7_to_12_decode_no_panic||"
    "P2c4|night|dotaoss_proto|proofs::cheat_13_to_18_decode_no_panic||"
    "P2c5|night|dotaoss_proto|proofs::cheat_19_to_24_decode_no_panic||"
    "P2c6|night|dotaoss_proto|proofs::cheat_25_to_28_decode_no_panic||"
    "P2c7|night|dotaoss_proto|proofs::cheat_29_to_32_decode_no_panic||"
    "P2c8|night|dotaoss_proto|proofs::cheat_33_to_37_decode_no_panic||"
    "P2c9|night|dotaoss_proto|proofs::cheat_38_to_43_decode_no_panic||"
    "P2c10|night|dotaoss_proto|proofs::cheat_44_to_47_decode_no_panic||"
    "P2c11|night|dotaoss_proto|proofs::cheat_48_to_50_decode_no_panic||"
    "P2c12|night|dotaoss_proto|proofs::cheat_51_to_54_decode_no_panic||"
    "P2c13|night|dotaoss_proto|proofs::cheat_unknown_tags_refused||"
    "P3d1|night|dotaoss_proto|proofs::client_msg_hello_roundtrip||"
    "P3d2|night|dotaoss_proto|proofs::client_msg_control_roundtrip||"
    "P3d3|night|dotaoss_proto|proofs::client_msg_order_roundtrip||"
    "P3d4|night|dotaoss_proto|proofs::client_msg_seat_order_roundtrip||"
    "P3e1a|night|dotaoss_proto|proofs::order_target_low_roundtrip||"
    "P3e1b|night|dotaoss_proto|proofs::order_target_high_roundtrip||"
    "P3e2|night|dotaoss_proto|proofs::order_other_roundtrip||"

    # --- dotaoss_wire (W1-W13) ---
    "W1|gate|dotaoss_wire|proofs::frame_length_limit|--features server|"
    "W4|gate|dotaoss_wire|proofs::allowance_take|--features server|"
    "W5|gate|dotaoss_wire|proofs::groups_shape|--features server|"
    "W8|gate|dotaoss_wire|proofs::standing_fail_closed|--features server|-Z stubbing"
    "W9|gate|dotaoss_wire|proofs::inbound_counters|--features server|-Z stubbing"
    "W2|ext|dotaoss_wire|proofs::frame_decoder_chunks|--features server|"
    "W3a|ext|dotaoss_wire|proofs::unpacker_bomb_bound|--features server|-Z stubbing"
    "W3b|ext|dotaoss_wire|proofs::unpacker_plain_and_nested|--features server|-Z stubbing"
    "W6|ext|dotaoss_wire|proofs::places_balance|--features server|"
    "W7a|ext|dotaoss_wire|proofs::handshake_table|--features server|"
    "W7b|ext|dotaoss_wire|proofs::handshake_eviction_order|--features server|"
    "W10a|ext|dotaoss_wire|server::transport_proofs::outbox_byte_budget|--features server|"
    "W10b|ext|dotaoss_wire|server::transport_proofs::outbox_tick_replacement|--features server|"
    "W10c|ext|dotaoss_wire|server::transport_proofs::outbox_ops_accounting|--features server|"
    "W10d|ext|dotaoss_wire|server::transport_proofs::outbox_urgent_cap|--features server|"
    "W11a|ext|dotaoss_wire|server::transport_proofs::conn_preamble_total|--features server|"
    "W11b|ext|dotaoss_wire|server::transport_proofs::conn_typestate_total|--features server|"
    "W11c|ext|dotaoss_wire|server::transport_proofs::conn_receive_frame_total|--features server|"
    "W12|ext|dotaoss_wire|proofs::deflate_part_bounds|--features server|-Z stubbing"
    "W13a|ext|dotaoss_wire|proofs::inbox_push_bounds|--features server|"
    "W13b|ext|dotaoss_wire|proofs::inbox_shed_bounds|--features server|"

    # --- dotaoss_core (C1-C5, C10) ---
    "C1|gate|dotaoss_core|proofs::cheats_off_rejects_all||-Z stubbing"
    "C2|gate|dotaoss_core|proofs::cheat_bounds||-Z stubbing"
    "C3|gate|dotaoss_core|proofs::swap_refusal_safe||-Z stubbing"
    "C4|gate|dotaoss_core|proofs::slot_partition||"
    "C5a|gate|dotaoss_core|proofs::geometry_map_clamp||"
    "C5b|gate|dotaoss_core|proofs::geometry_isqrt64||"
    "C10|gate|dotaoss_core|proofs::order_controls_total||"
)

usage() {
    cat <<'EOF'
Usage: tools/kani.sh [--lane gate|ext|night|all|list] [--list] [--crate NAME] [--harness ID|NAME]
EOF
}

lane="gate"
lane_set=0
list_only=0
filter_crate=""
filter_harness=""

while [ $# -gt 0 ]; do
    case "$1" in
        --lane)
            if [ $# -lt 2 ]; then
                echo "kani: --lane requires an argument" >&2
                exit 2
            fi
            lane=$2
            lane_set=1
            shift 2
            ;;
        --lane=*)
            lane=${1#--lane=}
            lane_set=1
            shift
            ;;
        --list)
            list_only=1
            shift
            ;;
        --crate)
            if [ $# -lt 2 ]; then
                echo "kani: --crate requires an argument" >&2
                exit 2
            fi
            filter_crate=$2
            shift 2
            ;;
        --crate=*)
            filter_crate=${1#--crate=}
            shift
            ;;
        --harness)
            if [ $# -lt 2 ]; then
                echo "kani: --harness requires an argument" >&2
                exit 2
            fi
            filter_harness=$2
            shift 2
            ;;
        --harness=*)
            filter_harness=${1#--harness=}
            shift
            ;;
        gate|ext|night|all|list)
            lane=$1
            lane_set=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "kani: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ "$lane" = "list" ]; then
    list_only=1
    lane="all"
elif [ "$list_only" = 1 ] && [ "$lane_set" = 0 ]; then
    lane="all"
fi

case "$lane" in
    gate|ext|night|all) ;;
    *)
        echo "kani: unknown lane '$lane' (expected gate, ext, night, all, or list)" >&2
        exit 2
        ;;
esac

lane_includes() {
    local requested=$1 entry_lane=$2
    case "$requested" in
        gate) [ "$entry_lane" = "gate" ] ;;
        ext) [ "$entry_lane" = "gate" ] || [ "$entry_lane" = "ext" ] ;;
        night) [ "$entry_lane" = "night" ] ;;
        all) return 0 ;;
        *) return 1 ;;
    esac
}

selected=()
for entry in "${HARNESSES[@]}"; do
    IFS="|" read -r id entry_lane crate harness cargo_args kani_args <<< "$entry"
    if ! lane_includes "$lane" "$entry_lane"; then
        continue
    fi
    if [ -n "$filter_crate" ] && [ "$crate" != "$filter_crate" ]; then
        continue
    fi
    if [ -n "$filter_harness" ] && [ "$id" != "$filter_harness" ] && [ "$harness" != "$filter_harness" ] && [ "${harness##*::}" != "$filter_harness" ]; then
        continue
    fi
    selected+=("$entry")
done

if [ "$list_only" = 1 ]; then
    for entry in "${selected[@]}"; do
        IFS="|" read -r id entry_lane crate harness cargo_args kani_args <<< "$entry"
        flags=$(printf '%s %s' "$cargo_args" "$kani_args" | xargs)
        printf '%s\t%s\t%s\t%s\t%s\n' "$id" "$entry_lane" "$crate" "$harness" "$flags"
    done
    exit 0
fi

if [ "${#selected[@]}" -eq 0 ]; then
    echo "KANI-FAIL lane=$lane reason=no-harnesses-matched" >&2
    exit 1
fi

mem_limit_kb=${KANI_MEM_LIMIT_KB:-10485760}
default_timeout=300
if [ "$lane" = "night" ] || [ "$lane" = "all" ]; then
    default_timeout=1800
fi
harness_timeout=${KANI_HARNESS_TIMEOUT:-$default_timeout}
if ! [[ "$mem_limit_kb" =~ ^[1-9][0-9]*$ ]]; then
    echo "kani: KANI_MEM_LIMIT_KB must be a positive integer KiB value, got '$mem_limit_kb'" >&2
    exit 2
fi
if ! [[ "$harness_timeout" =~ ^[1-9][0-9]*$ ]]; then
    echo "kani: KANI_HARNESS_TIMEOUT must be a positive integer seconds value, got '$harness_timeout'" >&2
    exit 2
fi

if ! command -v cargo-kani >/dev/null 2>&1; then
    echo "KANI-FAIL lane=$lane reason=cargo-kani-missing ($install_hint)" >&2
    exit 1
fi
installed_version=$(cargo kani --version 2>/dev/null | sed -nE 's/^Kani Rust Verifier ([^ ]+).*/\1/p')
if [ "$installed_version" != "$pinned_version" ]; then
    echo "KANI-FAIL lane=$lane reason=kani-version-mismatch installed=${installed_version:-unknown} pinned=$pinned_version ($install_hint)" >&2
    exit 1
fi

log_dir=${KANI_LOGS:-}
tmp_dir=""
if [ -z "$log_dir" ]; then
    tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/dotaoss-kani.XXXXXX")
    log_dir=$tmp_dir
    trap 'rm -rf "$tmp_dir"' EXIT
else
    mkdir -p "$log_dir"
fi

echo "kani: lane=$lane harnesses=${#selected[@]} mem_limit_kb=$mem_limit_kb timeout_s=$harness_timeout"

total_began=$SECONDS
passed=0
max_rss_kb=0

for entry in "${selected[@]}"; do
    IFS="|" read -r id entry_lane crate harness cargo_args kani_args <<< "$entry"
    cmd=(cargo kani)
    if [ -n "$kani_args" ]; then
        read -ra extra_kani <<< "$kani_args"
        cmd+=("${extra_kani[@]}")
    fi
    cmd+=(--tests -p "$crate")
    if [ -n "$cargo_args" ]; then
        read -ra extra_cargo <<< "$cargo_args"
        cmd+=("${extra_cargo[@]}")
    fi
    cmd+=(--exact --harness "$harness")

    log_file="$log_dir/${id}_${crate}_${harness##*::}.log"
    # Run each harness strictly sequentially in an isolated subshell with a hard
    # virtual-memory cap (ulimit -v) and wall-clock timeout so CBMC can never OOM the host.
    metrics=$(
        python3 - "$mem_limit_kb" "$harness_timeout" "$log_file" "$crate" "$harness" "${cmd[@]}" <<'PY'
import pathlib
import re
import resource
import subprocess
import sys
import time

mem_limit_kb = int(sys.argv[1])
timeout_s = int(sys.argv[2])
log_path = sys.argv[3]
crate = sys.argv[4]
harness = sys.argv[5]
argv = sys.argv[6:]


def harness_expects_cover(crate_name: str, harness_path: str) -> bool:
    fn_name = harness_path.rsplit("::", 1)[-1]
    fn_re = re.compile(rf"^\s*fn\s+{re.escape(fn_name)}\b")
    src_root = pathlib.Path("crates") / crate_name / "src"
    if not src_root.is_dir():
        return False
    for rs_path in sorted(src_root.rglob("*.rs")):
        lines = rs_path.read_text(encoding="utf-8", errors="replace").splitlines()
        for idx, line in enumerate(lines):
            if not fn_re.match(line):
                continue
            depth = 0
            started = False
            for body_line in lines[idx:]:
                code = body_line.split("//", 1)[0]
                if "{" in code:
                    started = True
                depth += code.count("{") - code.count("}")
                if "kani::cover!" in code:
                    return True
                if started and depth <= 0:
                    return False
            return False
    return False


expects_cover = harness_expects_cover(crate, harness)

t0 = time.monotonic()
with open(log_path, "wb") as log_out:
    proc = subprocess.run(
        [
            "bash",
            "-c",
            'ulimit -v "$1" || exit 125; shift; exec timeout --kill-after=5 "$@"',
            "kani-capped",
            str(mem_limit_kb),
            str(timeout_s),
            *argv,
        ],
        stdout=log_out,
        stderr=subprocess.STDOUT,
    )
wall_s = time.monotonic() - t0
rss_kb = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss

text = open(log_path, "r", encoding="utf-8", errors="replace").read()
verified = "VERIFICATION:- SUCCESSFUL" in text
cbmc_match = re.findall(r"Verification Time:\s*([0-9.]+)s", text)
cbmc_s = cbmc_match[-1] if cbmc_match else "-"

cover_ok = True
cover_missing = False
cover_summary = "-"
cover_matches = re.findall(r"\*\*\s+(\d+)\s+of\s+(\d+)\s+cover properties satisfied", text)
if cover_matches:
    sat, total = map(int, cover_matches[-1])
    cover_summary = f"{sat}/{total}"
    if sat != total:
        cover_ok = False
elif expects_cover:
    cover_missing = True
if re.search(r"Status:\s*UNSATISFIABLE", text):
    cover_ok = False

status = "OK"
if proc.returncode == 124:
    status = "TIMEOUT"
elif proc.returncode == 125:
    status = "ULIMIT-FAIL"
elif proc.returncode != 0:
    status = "RC"
elif not verified:
    status = "NO-SENTINEL"
elif cover_missing:
    status = "COVER-MISSING"
elif not cover_ok:
    status = "COVER-FAIL"

print(f"{status}\t{proc.returncode}\t{wall_s:.2f}\t{cbmc_s}\t{rss_kb}\t{cover_summary}")
PY
    )
    IFS=$'\t' read -r status rc wall_s cbmc_s rss_kb cover_summary <<< "$metrics"
    if [ "${rss_kb:-0}" -gt "$max_rss_kb" ] 2>/dev/null; then
        max_rss_kb=$rss_kb
    fi
    rss_mb=$(python3 -c "print(f'{int(${rss_kb:-0})/1024:.1f}')")
    printf '  [%s] %-4s %-5s %-13s %-36s wall=%6ss cbmc=%7ss rss=%7sMB covers=%s\n' \
        "$status" "$id" "$entry_lane" "$crate" "$harness" "$wall_s" "$cbmc_s" "$rss_mb" "$cover_summary"

    if [ "$status" != "OK" ]; then
        echo "--- tail of $log_file ---" >&2
        tail -n 40 "$log_file" >&2
        echo "KANI-FAIL lane=$lane harness=$id:$crate:$harness status=$status rc=$rc wall=${wall_s}s" >&2
        exit 1
    fi
    passed=$((passed + 1))
done

total_wall=$((SECONDS - total_began))
max_rss_mb=$(python3 -c "print(f'{int($max_rss_kb)/1024:.1f}')")
echo "KANI-OK lane=$lane passed=$passed total=${#selected[@]} wall=${total_wall}s max_rss=${max_rss_mb}MB"
