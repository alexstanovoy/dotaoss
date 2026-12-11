# Dota 7.42a / build 6997 rule parity: complex abilities

Started 2026-12-11 17:01 UTC. Base: `5fd2bd1a`; branch: `ruleparity-skills`.
Only scenario, generator, and documentation changes; simulator source is read-only.

| id | test | system | Dota | bota | root cause file:line | class | verification |
|---|---|---|---|---|---|---|---|

Coverage: pending for all 17 abilities. Known open root causes excluded using `KNOWN_OPEN_BUGS.md`.

Evidence: `scratch/` holds exports, native logs and oracle JSON. `READ` means data/code only; `RAN` means an executed scenario with recorded assertions.

Environment READ: branch already exists and is checked out; initial disk free 153 GB. No preseeded `target/` exists in this unit.
