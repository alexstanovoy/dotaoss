# Infest — Dota 7.42a / build 6997

Ability key: `life_stealer_infest`. Source READ: `scripts/npc/heroes/npc_dota_hero_life_stealer.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET  /  DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_CUSTOM` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_CUSTOM` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ALLIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityUnitDamageType` | `DAMAGE_TYPE_MAGICAL` |
| `FightRecapLevel` | `1` |
| `HasScepterUpgrade` | `1` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.2` |
| `AbilityManaCost` | `100 125 150` |
| `AbilityValues.radius.value` | `600` |
| `AbilityValues.radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.damage.value` | `150 275 400` |
| `AbilityValues.damage.special_bonus_unique_lifestealer_infest_damage` | `+175` |
| `AbilityValues.bonus_movement_speed.value` | `15 20 25` |
| `AbilityValues.bonus_movement_speed.special_bonus_unique_lifestealer_infest_target_bonus` | `+12` |
| `AbilityValues.bonus_health.value` | `400 800 1200` |
| `AbilityValues.bonus_health.special_bonus_unique_lifestealer_infest_target_bonus` | `+15%` |
| `AbilityValues.self_regen.value` | `2 3 4` |
| `AbilityValues.self_regen.special_bonus_scepter` | `+100%` |
| `AbilityValues.infest_duration_enemy.value` | `0` |
| `AbilityValues.infest_duration_enemy.special_bonus_scepter` | `+4` |
| `AbilityValues.AbilityCastRange.value` | `150` |
| `AbilityValues.AbilityCastRange.special_bonus_scepter` | `+250` |
| `AbilityValues.attack_rate_enemy.value` | `0` |
| `AbilityValues.attack_rate_enemy.special_bonus_scepter` | `+1.0` |
| `AbilityValues.AbilityCooldown.value` | `80 65 50` |
| `AbilityValues.AbilityCooldown.special_bonus_scepter` | `=20` |
| `AbilityValues.creep_max_hp_drain_pct_per_second.value` | `1.5 0.75 0.0` |
| `AbilityValues.creep_max_hp_drain_pct_per_second.CalculateSpellDamageTooltip` | `0` |
| `AbilityValues.creep_max_hp_drain_pct_per_second.DamageTypeTooltip` | `DAMAGE_TYPE_PURE` |
| `AbilityValues.can_target_ancients.value` | `1` |
| `AbilityValues.dot_damage_as_pct_of_damage_dealt.value` | `0` |
| `AbilityValues.dot_damage_as_pct_of_damage_dealt.special_bonus_shard` | `+30.0` |
| `AbilityValues.dot_damage_as_pct_of_damage_dealt.DamageTypeTooltip` | `DAMAGE_TYPE_MAGICAL` |
| `AbilityValues.dot_duration.value` | `0` |
| `AbilityValues.dot_duration.special_bonus_shard` | `+3.0` |
| `AbilityValues.dot_tick_interval.value` | `0` |
| `AbilityValues.dot_tick_interval.special_bonus_shard` | `+1.0` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `life_stealer_rage` | `duration.value=3.0 4.0 5.0 6.0`; `duration.special_bonus_unique_lifestealer=+1.0`; `magic_resist.value=80`; `status_resist.value=0`; `debuff_immunity.value=1`; `movespeed_bonus.value=6 9 12 15`; `movespeed_bonus.special_bonus_unique_lifestealer_rage_movespeed==8`; `bonus_armor.value=0` |
| `life_stealer_unfettered` | `duration.value=4.0 5.0 6.0 7.0`; `duration.special_bonus_unique_lifestealer=+1.0`; `magic_resist.value=60`; `status_resist.value=60` |
| `life_stealer_feast` | `hp_leech_percent.value=1.45 2.05 2.65 3.25`; `hp_leech_percent.special_bonus_unique_lifestealer_3=+1.0`; `hp_damage_percent.value=1.45 2.05 2.65 3.25`; `hp_damage_percent.special_bonus_unique_lifestealer_3=+1.0`; `hp_damage_percent.CalculateSpellDamageTooltip=0`; `creep_deny_percent=50`; `bonus_hp_per_hero=10`; `bonus_hp_per_creep=1`; `bonus_hp_per_creep_num_required=1`; `bonus_hp_total.dynamic_value=true` |
| `life_stealer_open_wounds` | `duration=7`; `slow_steps.value=-50 -50 -40 -30 -20 -10 -10 -10`; `heal_percent.value=20 30 40 50`; `heal_percent.special_bonus_unique_lifestealer_6=+25`; `max_health_as_damage_pct=0`; `spread_radius.value=700`; `spread_radius.affected_by_aoe_increase=1`; `slow_step_pct_of_max=100`; `slow_tooltip.value=50`; `reset_cooldown_on_kill.value=0`; `attack_speed_on_target.value=0`; `attack_speed_on_target.special_bonus_unique_lifestealer_4=+50` |
| `life_stealer_ghoul_frenzy` | `movement_speed_bonus.value=0`; `movement_speed_bonus.hero_levelup=+0.3`; `attack_speed_bonus.hero_levelup=+4` |
| `life_stealer_assimilate` | `damage.special_bonus_scepter=300`; `radius.special_bonus_scepter=700 700 700`; `order_lock_duration.special_bonus_scepter=2` |
| `life_stealer_assimilate_eject` | `damage_tooltip.value=300`; `radius_tooltip.value=700 700 700` |
| `life_stealer_corpse_eater` | `bonus_hp_per_hero=15`; `bonus_hp_per_creep=1` |

Declared hero slots (READ): `Ability1: life_stealer_rage`, `Ability2: life_stealer_open_wounds`, `Ability3: life_stealer_feast`, `Ability4: life_stealer_ghoul_frenzy`, `Ability5: generic_hidden`, `Ability6: life_stealer_infest`, `Ability7: life_stealer_consume`.

Facets (READ): `life_stealer_maxhp_gain` (deprecated), `life_stealer_rage` (deprecated), `life_stealer_rage_dispell` (deprecated), `life_stealer_fleshfeast` (deprecated), `life_stealer_gorestorm` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `life_stealer_rage` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityCastPoint=0; AbilityCastRange=0; AbilityCooldown=21 20 19 18; AbilityManaCost=80 100 120 140` |
| `life_stealer_open_wounds` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityCastPoint=0.2; AbilityCastRange=300 400 500 600; AbilityCooldown=30 25 20 15; AbilityManaCost=90; MaxLevel=4` |
| `life_stealer_feast` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityUnitDamageType=DAMAGE_TYPE_PHYSICAL` |
| `life_stealer_ghoul_frenzy` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; MaxLevel=1; Innate=1` |
| `life_stealer_consume` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_UNRESTRICTED \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; AbilityType=ABILITY_TYPE_ULTIMATE; AbilityCastPoint=0.0` |

## Runtime contract and evidence

| rule area | verification |
|---|---|
| order admission, legal targets, cast point, cost/cooldown timing | UNVERIFIED |
| start/during/end, duration, interruption, caster/target death | UNVERIFIED |
| debuff immunity, invulnerability, dispels, Linken’s, reflection | UNVERIFIED |
| illusions, copies, summons, owner information and client view | UNVERIFIED |
| shard, scepter, talents, innates and item interactions | UNVERIFIED |
| damage/healing pipeline, vision, movement, economy/objectives when affected | UNVERIFIED |

No runtime claim is established merely by a raw snapshot. Scenario assertions must be recorded and executed in both engines.

## Executed baseline contract

RAN `skills_infest_boosts_allied_movement_until_consume`: Rank-one Infest makes Lifestealer invulnerable and gives allied Sven 15% movement speed (325 × 1.15 = 373.75). Consume removes both the protection and the host’s movement bonus.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 4/4 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission | Use a legal allied hero or a legal creep, including permitted Ancient creeps. Enemy heroes require Scepter and its finite enemy-host duration. A debuff-immune enemy hero is refused even with Scepter. |
| Entry | Apply the entry basic debuff dispel to Lifestealer, hide and protect his body, attach it to the host and enable Consume. Distinguish hiding/protection from debuff immunity; the known caster-status-profile discrepancy is not a new finding here. |
| Allied/control host | Give a friendly or controlled host bonus_health and bonus_movement_speed. While inside, restore self_regen percent of Lifestealer’s maximum health per second. Lifestealer continues receiving experience. Controlling a hostile/neutral creep changes command custody without replacing its identity. |
| Enemy hero | Scepter supplies the listed range, cooldown, regeneration multiplier and infest_duration_enemy. Perform internal attacks at attack_rate_enemy; leave the enemy’s normal disarmed flag clear in this build. End this host state when its duration elapses. |
| Creep drain | During a creep infestation, drain creep_max_hp_drain_pct_per_second of the host’s maximum health each second. A controlled creep’s movement/attack commands belong to the infesting player until release; exact original-owner restoration remains UNVERIFIED. |
| Consume/end | Consume exits at the host and deals damage in radius. Consuming a controlled creep kills that host. Host death and invalidated host state must release the passenger coherently. Remove host-only speed/health bonuses when the infestation ends. |
| Shard | The explosion applies the specified short Open Wounds and the consumed-creep blood damage-over-time effect. Use the host’s remaining health and the listed percentage/interval/duration rather than total max HP. Exact damage ordering, aura hosts, illusion eligibility and Consume attribution still require individual oracle verification. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_infest_survives_a_strong_buff_dispel` | RAN: A strong positive-buff dispel does not eject Lifestealer from an allied host. 2/2 recorded assertions pass; `scratch/extras-1-dota.json`. |
| `skills_extra_scepter_infest_refuses_a_debuff_immune_enemy` | RAN: Scepter Infest stays ready and does not hide Lifestealer when an enemy BKB hero is targeted. 3/3 recorded assertions pass; `scratch/extras-1-dota.json`. |
| `skills_rules_scepter_infest_uses_a_four_second_enemy_host` | RAN: An unprotected enemy hero can host Scepter Infest; its disarmed flag stays false and Lifestealer exits after the finite enemy-host interval. 3/3 recorded assertions pass; `scratch/verify-4-dota.json`. |

## Verified discrepancy

RAN `skills_dotaoss_bug_shard_infest_uses_the_hosts_health_before_exiting`: after staging the controlled Kobold at 400 HP, rank-one Consume deals 150 raw burst plus 30% of 400 as total blood damage in three ticks. Against 27% magic resistance, integer damage reports are ceil(109.5) + 3*ceil(29.2) = 200. Dota passes all four assertions (`scratch/blood-final-dota.json`); DotaOSS reports 146 and fails the exact damage check (`scratch/blood-final-dotaoss-red.log`). Root READ: `crates/dotaoss_server/src/game/systems/life_stealer.rs:584` removes the host health bonus and refreshes its stats before `consume_infest_host` snapshots remaining health at line 617.

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_infest_refuses_an_enemy_hero_without_scepter` | RAN both engines: An ordinary enemy hero is refused without Scepter: Lifestealer stays outside and Infest stays ready. Live 3/3 assertions pass; `scratch/exact-zero-dota.json`. |
| `skills_edges_infest_releases_lifestealer_when_the_host_dies` | RAN both engines: A lethal pure hit kills the controlled host and releases a living, no-longer-invulnerable Lifestealer. Live 5/5 assertions pass; `scratch/edges-dota.json`. |

## Verified invulnerable-host admission discrepancy

RAN `skills_dotaoss_bug_infest_refuses_an_invulnerable_allied_host`: an invulnerable allied Sven is refused and Infest remains exactly ready. Dota passes all three assertions (`scratch/admission-minimal-dota.json`); DotaOSS starts the cooldown and fails the exact-zero assertion (`scratch/admission-minimal-dotaoss-red.log`). Root READ: `crates/dotaoss_server/src/game/systems/life_stealer.rs:295` passes `true` for the common validator’s invulnerability override. This admission bug is separate from the known enemy-host caster-status-profile discrepancy.
