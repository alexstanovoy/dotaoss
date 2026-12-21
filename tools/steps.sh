#!/usr/bin/env bash
# The build checks a change needs, by the crates it touches (sourced by gate.sh and precheck.sh; not run on its own).
# `lint_steps` and opt-in `wasm_steps` (GATE_WASM=1) take the plan's crates (the changed ones and every crate building on them),
# `fuzz_matrix` the plan's fuzz flag and `panic_audit_steps` the crates and the changed files; each prints one line per step, tab
# separated: its name, 1 when the change needs it and 0 otherwise, why it is not needed, its command (words without quoting).
# The gate names every step and runs the needed ones; the precheck runs the needed ones, without the panic audit. Standard
# gate/precheck omit wasm32 unless GATE_WASM=1.

# Read the four ordered rows from plan_report. An incomplete plan cannot authorize a stamp.
read_plan() {
    local plan rows
    plan=$(python3 tools/test_groups.py plan "$@") || return 1
    mapfile -t rows <<< "$plan"
    [[ ${#rows[@]} == 4 && ${rows[0]} =~ ^groups(\ [a-zA-Z0-9_-]+)*\ ?$ &&
       ${rows[1]} =~ ^crates(\ [a-zA-Z0-9_-]+)*\ ?$ && ${rows[2]} =~ ^fuzz\ [01]$ &&
       ${rows[3]} =~ ^scope\ (full|affected-[0-9a-f]{16})$ ]] || return 1
    read -r _ groups <<< "${rows[0]}"
    read -r _ crates <<< "${rows[1]}"
    fuzz=${rows[2]#fuzz }
    scope=${rows[3]#scope }
}

has() { # list word: success when word is in the space separated list
    case " $1 " in *" $2 "*) return 0 ;; esac
    return 1
}

needed() { # list word: 1 when word is in the list, 0 otherwise
    if has "$1" "$2"; then echo 1; else echo 0; fi
}

lint_steps() { # crates
    local crates=$1 packages="" crate unchanged="and what it builds on are unchanged"
    for crate in $crates; do
        case "$crate" in dotaoss_radovid | dotaoss_lua) ;; *) packages+=" -p $crate" ;; esac
    done
    printf '%s\t%s\t%s\t%s\n' \
        clippy "$([ -n "$packages" ] && echo 1 || echo 0)" "no crate changed" \
        "cargo clippy$packages --all-targets -- -D warnings" \
        clippy-client-default "$(needed "$crates" dotaoss_client)" "dotaoss_client $unchanged" \
        "cargo clippy -p dotaoss_client --no-default-features --all-targets -- -D warnings" \
        clippy-client-tokio "$(needed "$crates" dotaoss_client)" "dotaoss_client $unchanged" \
        "cargo clippy -p dotaoss_client --features tokio --all-targets -- -D warnings" \
        clippy-bot-sdk-default "$(needed "$crates" dotaoss_bot_sdk)" "dotaoss_bot_sdk $unchanged" \
        "cargo clippy -p dotaoss_bot_sdk --no-default-features --all-targets -- -D warnings" \
        clippy-bot-sdk-cli "$(needed "$crates" dotaoss_bot_sdk)" "dotaoss_bot_sdk $unchanged" \
        "cargo clippy -p dotaoss_bot_sdk --all-targets --all-features -- -D warnings" \
        clippy-bot-default "$(needed "$crates" dotaoss_bot)" "dotaoss_bot $unchanged" \
        "cargo clippy -p dotaoss_bot --no-default-features --all-targets -- -D warnings" \
        clippy-bot-cli "$(needed "$crates" dotaoss_bot)" "dotaoss_bot $unchanged" \
        "cargo clippy -p dotaoss_bot --all-targets --all-features -- -D warnings" \
        clippy-dem-convert-minimal "$(needed "$crates" dotaoss_dem_convert)" "dotaoss_dem_convert $unchanged" \
        "cargo clippy -p dotaoss_dem_convert --no-default-features --all-targets -- -D warnings" \
        clippy-radovid "$(needed "$crates" dotaoss_radovid)" "dotaoss_radovid $unchanged" \
        "cargo clippy -p dotaoss_radovid --all-targets --features e2e -- -D warnings" \
        clippy-lua "$(needed "$crates" dotaoss_lua)" "dotaoss_lua $unchanged" \
        "cargo clippy -p dotaoss_lua --all-targets --all-features -- -D warnings"
}

panic_audit_steps() { # crates files (those that changed, one a line)
    local need reason="dotaoss_wire, what it builds on and the audit are unchanged"
    need=$(needed "$1" dotaoss_wire)
    if grep -q '^tools/panic_audit' <<< "$2"; then need=1; fi
    printf '%s\t%s\t%s\t%s\n' \
        panic-audit "$need" "$reason" "python3 tools/panic_audit.py" \
        panic-audit-clippy "$need" "$reason" \
        "cargo clippy --manifest-path tools/panic_audit/Cargo.toml --locked -- -D warnings"
}

fuzz_matrix() { # the plan's fuzz flag (0 or 1)
    local manifest manifests="" reason="no fuzz target or dependency changed"
    for manifest in fuzz/Cargo.toml crates/*/fuzz/Cargo.toml; do
        [ -e "$manifest" ] || continue
        manifests+="${manifests:+ }$manifest"
    done
    [ -z "$manifests" ] || printf '%s\t%s\t%s\t%s\n' \
        fuzz-smoke "$1" "$reason" "python3 tools/fuzz_smoke.py $manifests"
}

wasm_steps() { # crates
    local crates=$1 unchanged="and what it builds on are unchanged"
    printf '%s\t%s\t%s\t%s\n' \
        wasm "$(needed "$crates" dotaoss_client)" "dotaoss_client $unchanged" \
        "cargo check --target wasm32-unknown-unknown -p dotaoss_client -p dotaoss_proto" \
        wasm-world "$(needed "$crates" dotaoss_world)" "dotaoss_world $unchanged" \
        "cargo check --target wasm32-unknown-unknown -p dotaoss_world --no-default-features" \
        wasm-bot-sdk "$(needed "$crates" dotaoss_bot_sdk)" "dotaoss_bot_sdk $unchanged" \
        "cargo check --target wasm32-unknown-unknown -p dotaoss_bot_sdk --no-default-features" \
        wasm-bot "$(needed "$crates" dotaoss_bot)" "dotaoss_bot $unchanged" \
        "cargo check --target wasm32-unknown-unknown -p dotaoss_bot --no-default-features" \
        wasm-lua "$(needed "$crates" dotaoss_lua)" "dotaoss_lua $unchanged" \
        "cargo check --release --target wasm32-unknown-unknown -p dotaoss_lua --no-default-features" \
        wasm-radovid "$(needed "$crates" dotaoss_radovid)" "dotaoss_radovid $unchanged" \
        "cargo check --target wasm32-unknown-unknown -p dotaoss_radovid --features web" \
        wasm-web "$(needed "$crates" dotaoss_client)" "dotaoss_client $unchanged" \
        "cargo check --target wasm32-unknown-unknown -p dotaoss_client --features dotaoss_client/web"
}
