# Rearm — Dota 7.42a / build 6997

Ability key: `tinker_rearm`. Source READ: `scripts/npc/heroes/npc_dota_hero_tinker.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_NO_TARGET  /  DOTA_ABILITY_BEHAVIOR_CHANNELLED` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityCastPoint` | `0` |
| `AbilityCooldown` | `5.5 5 4.5` |
| `AbilityManaCost` | `100 150 200` |
| `AbilityValues.AbilityChannelTime.value` | `2.75 2.0 1.25` |
| `AbilityValues.AbilityChannelTime.special_bonus_unique_tinker_rearm_channel_time` | `-0.25` |
| `AbilityValues.magic_resistance.value` | `0` |
| `AbilityValues.armor_duration.value` | `0` |
| `AbilityValues.affects_items.value` | `0` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `tinker_defense_matrix` | `damage_absorb.value=240`; `status_resistance.value=30`; `barrier_duration.value=15`; `cooldown_reduction.value=0`; `flicker_range.value=0`; `flicker_angle=90` |
| `tinker_keen_teleport` | `minimun_distance=70`; `maximum_distance=800`; `vision_radius.value=200`; `vision_radius.affected_by_aoe_increase=1`; `AbilityChannelTime.value=3.0`; `AbilityChannelTime.special_bonus_unique_tinker_5=-0.5`; `channel_time_tooltip.value=3.0`; `channel_time_tooltip.special_bonus_unique_tinker_5=-0.5`; `additional_starting_cooldown=20.0`; `creep_teleport_level=2`; `hero_teleport_level=3`; `outpost_channel_time.value=4.0`; `outpost_channel_time.special_bonus_unique_tinker_5=-0.5`; `jungle_outpost_channel_time.value=4.0`; `jungle_outpost_channel_time.special_bonus_unique_tinker_5=-0.5` |
| `tinker_eureka` | `int_per_one_cdr=3`; `one_percent_tooltip=1`; `max_cdr=60`; `item_cooldown_tooltip.dynamic_value=true` |
| `tinker_innate_keen_teleport_gold_on_death` | `gold_on_death=50` |
| `tinker_innate_keen_teleport_xp_on_death` | `xp_on_death=50` |
| `tinker_laser` | `miss_rate=100`; `duration.value=3.0 3.5 4.0 4.5`; `laser_damage.value=75 150 225 300`; `laser_damage.special_bonus_unique_tinker=+50`; `radius_explosion.value=0`; `radius_explosion.special_bonus_unique_tinker_4=+300`; `radius_explosion.affected_by_aoe_increase=1`; `splash_pct=100`; `scepter_bonus_cast_range.special_bonus_scepter=0`; `scepter_reduction_pct.special_bonus_scepter=9`; `scepter_reduction_pierces_debuff_immunity=0` |
| `tinker_shrink_ray` | `scale_reduction.value=15`; `health_reduction.value=15`; `slow.value=20`; `duration.value=6`; `max_stacks.value=4`; `radius_explosion.value=250`; `radius_explosion.affected_by_aoe_increase=1` |
| `tinker_heat_seeking_missile` | `damage=360`; `radius.value=1500`; `radius.affected_by_aoe_increase=1`; `targets.value=2 2 2 2`; `speed=700`; `radius_explosion=0`; `splash_pct=0` |
| `tinker_march_of_the_machines` | `radius.value=900`; `radius.affected_by_aoe_increase=1`; `collision_radius=50`; `splash_radius=150`; `duration.value=6.0`; `duration.special_bonus_unique_tinker_march_duration=+1.0`; `speed=400`; `machines_per_sec=24`; `distance=1800`; `damage=13 22 31 40`; `heal_per_second.special_bonus_scepter=45`; `heal_duration.special_bonus_scepter=4` |
| `tinker_warp_grenade` | `damage=150`; `max_distance=2000`; `warp_distance_factor=0.6`; `warp_distance_pct_tooltip=60`; `range_reduction=40`; `debuff_duration=3`; `movement_slow_pct=100` |
| `tinker_deploy_turrets` | `drop_aoe_radius.value=250`; `drop_aoe_radius.affected_by_aoe_increase=1`; `turret_placement_radius.value=70`; `drop_delay.value=0.5`; `drop_knockback_duration.value=0.1`; `drop_knockback_duration_tinker.value=0.3`; `drop_knockback_distance.value=100`; `drop_knockback_distance_tinker.value=400`; `drop_knockback_distance_tinker.special_bonus_unique_tinker_deploy_turrets_knockback=+100`; `drop_count.value=1`; `drop_interval.value=0.22`; `drop_spread_pct.value=100`; `turrets_per_drop.value=3`; `extra_turrets_per_drop.value=0`; `AbilityCooldown.value=24 22 20 18`; `drop_damage.value=40 80 120 160`; `missile_damage.value=20 40 60 80`; `missile_damage.special_bonus_unique_tinker_deploy_turrets_missile_damage=+45`; `missile_speed.value=1350`; `missile_speed.special_bonus_scepter=+20%`; `turret_hp.value=40 80 120 160`; `missile_target_range.value=650 700 750 800`; `missile_target_range.special_bonus_scepter=+20%`; `missile_range.value=750 800 850 900`; `missile_range.special_bonus_scepter=+20%`; `missile_width.value=70`; `turret_duration.value=4.5`; `turret_duration.special_bonus_unique_tinker_deploy_turrets_turret_duration=+1.5`; `missile_spawn_interval.value=1.5`; `missile_spawn_interval.special_bonus_scepter=-0.3`; `radius_explosion.value=200`; `radius_explosion.affected_by_aoe_increase=1`; `splash_pct.value=50`; `activation_time.value=0.0` |

Declared hero slots (READ): `Ability1: tinker_laser`, `Ability2: tinker_march_of_the_machines`, `Ability3: tinker_deploy_turrets`, `Ability4: tinker_warp_grenade`, `Ability5: tinker_keen_teleport`, `Ability6: tinker_rearm`, `Ability7: tinker_eureka`.

Facets (READ): `tinker_repair_bots` (deprecated), `tinker_translocator` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `tinker_laser` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_PURE; AbilityCastPoint=0.4; AbilityCastRange=600; AbilityCooldown=19 18 17 16; AbilityManaCost=95 105 115 125; HasScepterUpgrade=1` |
| `tinker_march_of_the_machines` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_POINT; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.53; AbilityCastRange=300; AbilityCooldown=35.0 33.0 31.0 29.0; AbilityManaCost=100 120 140 160; HasScepterUpgrade=1` |
| `tinker_deploy_turrets` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_AOE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.1; AbilityCastRange=600; AbilityManaCost=100 120 140 160; HasScepterUpgrade=1` |
| `tinker_warp_grenade` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_DONT_ALERT_TARGET \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_SHOW_IN_GUIDES; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.2; AbilityCastRange=700; AbilityCooldown=15; AbilityManaCost=80; MaxLevel=1` |
| `tinker_keen_teleport` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_CHANNELLED \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK \| DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_FRIENDLY; AbilityUnitTargetType=DOTA_UNIT_TARGET_BUILDING; AbilityUnitTargetFlags=DOTA_UNIT_TARGET_FLAG_INVULNERABLE; AbilityCastPoint=0.0; AbilityCastRange=0; AbilityCooldown=50.0; AbilityManaCost=75; MaxLevel=3` |
| `tinker_eureka` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; MaxLevel=1; Innate=1` |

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

RAN `skills_rearm_refreshes_laser_but_keeps_blink_on_cooldown`: A completed rank-one Rearm resets Laser to exactly zero cooldown and leaves Blink Dagger on a strictly positive cooldown (affects_items = 0).

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 2/2 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## Verified interaction: Laser, Scepter and debuff immunity

RAN `skills_dotaoss_bug_shrink_ray_respects_debuff_immunity`: Scepter Laser cast against Black King Bar does not leave a banked Shrink Ray reduction that activates when immunity expires. Level-one Sven retains 880 maximum HP during and after BKB (680 base + 10 Strength × 20 HP). All five recorded checks pass in Dota; DotaOSS fails the final maximum-HP assertion at 800. Evidence: `scratch/shrink-causal-dota.json`, `scratch/shrink-causal-dotaoss.log`. Root READ: `crates/dotaoss_server/src/game/systems/tinker.rs:272` unconditionally stores Shrink Ray stacks; immunity suppresses their current stat effect but the stored stacks later become effective.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Start | No target and no cast point. Pay AbilityManaCost and begin the interruptible channel for AbilityChannelTime. The channel-time talent modifies that data-defined channel, not an observed VScript tick count. |
| During | The caster remains a channeling hero rather than becoming stunned/invulnerable. Rearm’s own cooldown runs during the channel. A normal Stop/interrupt prevents the completion refresh. |
| Complete | On full channel completion, reset eligible other ability cooldowns. For charged abilities, grant the defined single-charge restoration rather than unconditionally filling every charge. Do not refresh Rearm itself. |
| Items | affects_items is zero: item cooldowns remain independent. Eureka modifies item cooldown rates; Rearm is not an item-cooldown reset and is not a replacement for Refresher Orb. |
| Kit interactions | Laser/Scepter Shrink Ray, March, Deploy Turrets, Warp Flare and Keen Conveyance still use their own targeting, projectile and upgrade rules. Repeated turrets/March zones must not be confused with one refreshed persistent object. |
| Open boundaries | Stolen Rearm, multiple charged spells, cooldown exclusions outside Tinker’s native kit, channel death/silence, teleport interactions and exact cooldown-start/end boundaries beyond the positive cooldown check remain UNVERIFIED. Shrink Ray is checked after an explicit causal wait for BKB immunity to end. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_rules_rearm_starts_cooldown_during_its_channel_and_stop_prevents_refresh` | RAN: Rearm’s own cooldown runs during the unstunned channel. Stopping it leaves Laser’s cooldown active. 3/3 recorded assertions pass; `scratch/verify-4-dota.json`. |

RAN causal audit: `skills_dotaoss_bug_shrink_ray_respects_debuff_immunity` waits for `DEBUFF_IMMUNE` to clear before the final maximum-health check; all five Dota assertions pass (`scratch/shrink-causal-dota.json`). This avoids inferring effect lifetime from VScript callback counts.
