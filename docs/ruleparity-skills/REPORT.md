# Dota 7.42a / build 6997 rule parity: complex abilities

Base `5fd2bd1a`; branch `ruleparity-skills`; started 2026-12-11 17:01 UTC.
Simulator source is read-only. Changes contain scenarios, testkit/oracle tooling, catalogue and specs.

RAN: **10 distinct red tests fail at intended native assertions; their 10 live cases pass 26/26 recorded assertions.** RAN: **47 green native tests produce 50 live scenarios and 131 passing assertions.** READ: 17 installed-build specs include exact data, linked action declarations and explicit UNVERIFIED edges. This is not an exhaustive proof of all pairings.

| id | test | system | Dota | DotaOSS | root cause file:line | class | verification |
|---|---|---|---|---|---|---|---|
| SK-01 | `skills_dotaoss_bug_morph_copies_the_donors_base_movement_speed` | Morph / movement | 333.1 at level 6 copying Sven | 293.1 | `crates/dotaoss_server/src/game/systems/stats.rs:2728`; `morphling.rs:318` | copied body stats | RAN: `scratch/minimal-2-dotaoss-red.log` (0 passed, 1 failed); `scratch/minimal-2-dota.json` (2/2 assertions pass) |
| SK-02 | `skills_dotaoss_bug_geomancy_shares_each_clones_dirt_bonus` | Divided We Stand / Geomancy | two bodies: 317.2 MS | one bonus: 311.1 MS | `crates/dotaoss_server/src/game/systems/stats.rs:1965` | shared innate stacking | RAN: `scratch/geomancy-1-dotaoss-red.log`; `scratch/geomancy-1-dota.json`, 1/1 assertions pass |
| SK-03 | `skills_dotaoss_bug_shrink_ray_respects_debuff_immunity` | Tinker / Laser / BKB | 880 max HP during and after immunity | 880 during, 800 after immunity expires | `crates/dotaoss_server/src/game/systems/tinker.rs:272` | debuff admission / persistence | RAN: `scratch/shrink-causal-dotaoss.log`; `scratch/shrink-causal-dota.json`, 5/5 assertions pass |
| SK-04 | `skills_dotaoss_bug_spirit_bear_does_not_stun_the_stored_druid` | Spirit Bear / stored-body view | stored druid alive, unstunned | stored druid stunned | `crates/dotaoss_server/src/game/systems/lone_druid.rs:269` | stored-body status profile | RAN: `scratch/stored-1-dotaoss-red.log`; `scratch/stored-1-dota.json`, 2/2 assertions pass |
| SK-05 | `skills_dotaoss_bug_chronosphere_includes_the_targets_hull` | Chronosphere / area geometry | intersecting hull frozen, outside control unfrozen | center-only test misses the hull | `crates/dotaoss_server/src/game/systems/faceless_void.rs:509` | area target geometry | RAN: `scratch/chrono-edge-2-dotaoss-red.log`; `scratch/verify-4-dota.json`, 2/2 assertions pass |
| SK-06 | `skills_dotaoss_bug_shard_infest_uses_the_hosts_health_before_exiting` | Infest Shard / Consume | 200 reported damage from 400-HP host | 146 damage after premature host HP rescale | `crates/dotaoss_server/src/game/systems/life_stealer.rs:584` | health snapshot / effect ordering | RAN: `scratch/blood-final-dotaoss-red.log`; `scratch/blood-final-dota.json`, 4/4 assertions pass |
| SK-07 | `skills_dotaoss_bug_false_promise_refuses_an_invulnerable_ally` | False Promise / targeting | invulnerable ally refused; cooldown 0 | starts cooldown | `crates/dotaoss_server/src/game/systems/oracle.rs:540` | custom admission omits invulnerability | RAN: `scratch/zero-cooldown-red-dotaoss.log`; `scratch/exact-zero-dota.json`, 3/3 assertions pass |
| SK-08 | `skills_dotaoss_bug_scepter_supernova_requires_a_unit_target` | Supernova / Scepter orders | no-target order refused; cooldown 0 | starts cooldown | `crates/dotaoss_server/src/game/systems/phoenix.rs:597` | upgrade changes order shape | RAN: `scratch/zero-cooldown-red-dotaoss.log`; `scratch/exact-zero-dota.json`, 2/2 assertions pass |
| SK-09 | `skills_dotaoss_bug_infest_refuses_an_invulnerable_allied_host` | Infest / targeting | invulnerable allied host refused; cooldown 0 | accepts host and starts cooldown | `crates/dotaoss_server/src/game/systems/life_stealer.rs:295` | invulnerable target override | RAN: `scratch/admission-minimal-dotaoss-red.log`; `scratch/admission-minimal-dota.json`, 3/3 assertions pass |
| SK-10 | `skills_dotaoss_bug_battle_trance_does_not_phase_without_an_eligible_target` | Battle Trance / target lock | active ultimate, no eligible enemy: unphased | phased | `crates/dotaoss_server/src/game/systems/troll_warlord.rs:744` (also `:608`) | conditional status projection | RAN: `scratch/admission-minimal-dotaoss-red.log`; `scratch/admission-minimal-dota.json`, 2/2 assertions pass |

`READ` means data/code only. `RAN` means executed with recorded assertions. Exports, native logs and live oracle JSON remain in the unit’s `scratch/`; no game assets are committed. Known open root causes are excluded using `KNOWN_OPEN_BUGS.md`.

## Minimal verification

| set | native evidence | live evidence |
|---|---|---|
| SK-01 through SK-06 | `scratch/final-red-7-dotaoss.log`: intended assertion failures (the seventh case is superseded below) | `scratch/final-red-7-dota.json`: these six cases pass 16/16 assertions |
| SK-07 and SK-08 | `scratch/zero-cooldown-red-dotaoss.log`: **0 passed; 2 failed** at exact-zero cooldown checks | `scratch/exact-zero-dota.json`: these two cases pass 5/5 assertions |
| SK-09 and SK-10 | `scratch/admission-minimal-dotaoss-red.log`: **0 passed; 2 failed** at intended assertions | `scratch/admission-minimal-dota.json`: 2 cases, 5/5 assertions pass |
| initial green contracts | `scratch/basics-2-dotaoss.log`: 17 passed | `scratch/basics-2-dota.json`: 17 cases, 49/49 assertions |
| additional greens | individual passing cases in `scratch/bear-3-dotaoss.log`, `extras-1-dotaoss.log`, `extras-2a-dotaoss.log`, `extras-2b-dotaoss.log`, `rules-1-dotaoss.log`, `sun-2-dotaoss.log`, `sun-quarter-1-dotaoss.log`, `edges-2-dotaoss.log`, `edges-host-dotaoss.log`, `rubick-upgrade-dotaoss.log`, `memory-edges-dotaoss.log`, `morph-toggle-dotaoss.log`, `zero-cooldown-green-dotaoss.log` | `scratch/green_evidence_index.json` maps every current green scenario to its passing oracle report |

Red exports used `DOTAOSS_EXPORT_VSCRIPT_ON_FAIL=1`. Every accepted live case has at least one assertion, all passed, with no setup/order-rejection panic. Passing statements in mixed discovery logs refer only to the named passing cases; failed probes are excluded from green totals.

## Baseline contracts

| ability | baseline test | verified contract |
|---|---|---|
| `antimage_counterspell` | `skills_counterspell_reflects_fireblast_without_stunning_antimage` | RAN: Counterspell reflects Fireblast: Anti-Mage is unstunned and the original caster is stunned after impact. |
| `morphling_replicate` | `skills_morph_copies_learned_basics_without_the_ultimate` | RAN: Morph obtains the donor’s learned rank-one Warcry and does not obtain God’s Strength (the observation contract uses level zero for an absent ability). |
| `rubick_spell_steal` | `skills_spell_steal_grants_the_last_cast_basic_at_the_donors_rank` | RAN: After the return projectile arrives, Spell Steal supplies the donor’s last cast Warcry at rank one. |
| `life_stealer_infest` | `skills_infest_boosts_allied_movement_until_consume` | RAN: Rank-one Infest makes Lifestealer invulnerable and gives allied Sven 15% movement speed (325 × 1.15 = 373.75). Consume removes both the protection and the host’s movement bonus. |
| `spirit_breaker_charge_of_darkness` | `skills_stop_cancels_charge_of_darkness` | RAN: The Charge of Darkness modifier is present while charging and is removed by Stop. |
| `arc_warden_tempest_double` | `skills_tempest_double_uses_its_own_copied_black_king_bar` | RAN: Tempest Double receives the source’s Black King Bar and can activate that independent copy. The double becomes debuff immune; Arc Warden does not. |
| `axe_culling_blade` | `skills_culling_blade_executes_through_borrowed_time` | RAN: Culling Blade executes a 100-HP Abaddon through active Borrowed Time and immediately resets its own cooldown on that hero kill. |
| `chen_holy_persuasion` | `skills_holy_persuasion_converts_a_lane_creep_and_applies_its_modifier` | RAN: Rank-one Holy Persuasion at hero level one converts a normal enemy melee lane creep and applies modifier_chen_holy_persuasion. Mid-scenario unit creation must complete its native server tick before a dependent cast in the oracle. |
| `faceless_void_chronosphere` | `skills_chronosphere_freezes_allies_and_exempts_enemy_faceless_void` | RAN: Chronosphere stuns an allied Sven, leaves its caster unstunned, and leaves an enemy Faceless Void unstunned inside the same sphere. |
| `legion_commander_duel` | `skills_duel_mutes_both_and_taunts_only_the_challenged_target` | RAN: Duel mutes both participants. Its challenged target is silenced and taunted; Legion Commander is neither silenced nor taunted. |
| `lone_druid_spirit_bear` | `skills_spirit_bear_starts_with_1500_health_and_310_speed` | RAN: The level-one Spirit Bear has 1500 maximum HP, 300 maximum mana and 310 movement speed. All three are recorded assertions against the actual summoned bear. |
| `meepo_divided_we_stand` | `skills_a_meepo_clones_death_kills_the_main_body` | RAN: Killing an actual Divided We Stand clone kills the main Meepo body. |
| `oracle_false_promise` | `skills_false_promise_defers_lethal_damage_until_expiration` | RAN: A 1000 pure damage hit against the staged 100-HP ally does not kill during False Promise. The ally dies after the rank-one promise expires. |
| `abaddon_borrowed_time` | `skills_borrowed_time_strong_dispels_a_stun_and_expires` | RAN: Borrowed Time can be cast while stunned, immediately strongly dispels the stun, and is absent five seconds after its rank-one activation. |
| `phoenix_supernova` | `skills_supernova_protects_phoenix_and_rebirths_after_six_seconds` | RAN: Phoenix is muted and invulnerable inside Supernova. With no attacker in range, Phoenix is alive and no longer invulnerable seven seconds after activation. The exact six-second boundary is READ from AbilityDuration, not inferred from this checkpoint. |
| `tinker_rearm` | `skills_rearm_refreshes_laser_but_keeps_blink_on_cooldown` | RAN: A completed rank-one Rearm resets Laser to exactly zero cooldown and leaves Blink Dagger on a strictly positive cooldown (affects_items = 0). |
| `troll_warlord_battle_trance` | `skills_battle_trance_prevents_death_only_during_the_buff` | RAN: Battle Trance prevents death from the staged lethal pure hit during its buff; the same staged hit kills after the buff expires. |

## Catalogue sweeps

`dotaoss_vscript_fuzz --skills` enumerates 17 abilities × 8 rank/upgrade combinations × 10 phases = 1360 cases. Phases cover basic resolution, incoming spells, early interruption, target invulnerability during the cast, caster death, target death, dispels, follow-ups, level-30 talents and pre-cast hero-target invulnerability. Chen’s separate creep is not staged invulnerable by the hero-only protocol cheat. `--skills-bare` removes target item defenses.

| sweep | executed | pass | discovery mismatch | error | evidence |
|---|---:|---:|---:|---:|---|
| first catalogue pass | 136 | 54 | 82 | 0 | `scratch/sweep-1/fuzz_summary.json` |
| eight phases | 1088 | 475 | 613 | 0 | `scratch/sweep-2/fuzz_summary.json` |
| bare upgrades | 136 | 51 | 85 | 0 | `scratch/sweep-bare/fuzz_summary.json` |
| level-30 talents | 136 | 50 | 82 | 4 | `scratch/sweep-talents/fuzz_summary.json` |
| corrected Scepter Supernova subset | 4 | 0 | 4 | 0 | `scratch/talent-sun-fixed-dota.json` |
| fresh pre-cast admission pass | 136 | 68 | 68 | 0 | `scratch/sweep-admission/fuzz_summary.json` |
| new-seed confirmation after minimization | 136 | 68 | 68 | 0 | `scratch/sweep-final/fuzz_summary.json` |

The four talent-sweep errors were invalid Scepter no-target Supernova orders. The corrected explicit self-target cases execute without binding errors; remaining mismatches include known early mana restoration and pip-health/view representation. This discovery also produced minimized SK-08. Other discovery comparisons include known roots, combat randomness and scheduler-boundary differences; mismatch counts are not bug counts. Old Sun queries excluded OTHER units; the selector now includes them and reports a failed bind explicitly.

RAN native catalogue checks: `scratch/catalog-phases-dotaoss.log`, `catalog-dispels-verified.log`, `catalog-bare-dotaoss.log`, `catalog-talents-dotaoss.log`, `catalog-supernova-dotaoss.log`, `catalog-admission-fixed-dotaoss.log`. Only changed phases/branches were rerun.

## Testkit evidence and limits

RAN: explicit summon identities; real item transfer to the bear; maximum-pool and duration-range assertions; causal health-decrease waits; normalized pip health; immediate-cast waits in the native IR runner. IR replays pass in `scratch/bear-3-roundtrip-dotaoss.json` (2 cases) and `scratch/sun-roundtrip-dotaoss.json` (2 cases, 5 assertions). Raw reads no longer create hidden assertions; reproduction and regression are in `scratch/raw-read-reproduction.log` and `scratch/recording-contract-final.log`.

READ: the existing cooldown-equality Lua emitter adds an implicit 0.5-second allowance. This lane uses explicit zero-tolerance cooldown assertions instead. RAN: both affected green cases and both red admission cases pass in Dota with zero tolerance (`scratch/exact-zero-dota.json`).

UNVERIFIED: the bear leash positive control remains disarmed in the live fixture even after the caster returns. Owner-assignment and alternate-constructor probes did not resolve it (`scratch/edges-diagnostics-dota.json`, `owner-assignment-probe-dota.json`, `hero-constructor-probe-dota.json`). The probe is excluded from passing tests; full leash behavior remains marked UNVERIFIED.

Pending ruling: `new_dota_bugs.rs::skills_dota_bug_tempest_double_does_not_gain_free_attributes` is a normal passing DotaOSS test. RAN DotaOSS pass (`scratch/double-1-dotaoss.log`); Dota has two passing source controls and two tagged expected failures (`scratch/double-1-dota.json`). The copy gains six attributes without a declared bonus; automatic leveling/fixture involvement and DOTA_BUG classification remain for the coordinator. This is not an accepted DotaOSS root or a settled Valve-bug verdict.

RAN pre-cast admission minimization produced SK-09 (Infest’s invulnerability override) and SK-10 (unconditional Trance phasing). Both pass every live assertion; neither duplicates the known enemy-Infest caster status profile.

RAN final native red suite: `scratch/final-red-10-dotaoss.log`, **0 passed; 10 failed**, all at intended assertions. Every final `.scenario.json` and `.lua` is byte-identical to its previously executed live input; `scratch/final-red-verification.json` records SHA-256 identities and all **26/26 live assertions passing**. Unchanged live inputs were not rerun.

RAN final seed-7001 sweep: 136 cases, 68 pass / 68 discovery mismatches / zero errors. Comparing hero/actor/property mismatch categories with seed 7000 yields no new categories and no additional confirmed roots after SK-09/SK-10. Unminimized stat/damage leads and the remaining spec matrix stay UNVERIFIED.

RAN checks: testkit clippy (`scratch/testkit-clippy-handoff.log`), all three changed E2E targets (`scratch/e2e-clippy-handoff.log`), then the two newly added red cases (`scratch/red-clippy-final.log`), all with warnings denied. Formatting and `git diff --check` pass. No whole-workspace gate was run.

Finished 2026-12-11 20:28 UTC (about 3 h 27 min). RAN process audit: no Dota process from this unit remains; another unit’s headless process was left untouched. Disk free remains above 100 GB.
