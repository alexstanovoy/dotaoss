# Supernova — Dota 7.42a / build 6997

Ability key: `phoenix_supernova`. Source READ: `scripts/npc/heroes/npc_dota_hero_phoenix.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_NO_TARGET  /  DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_FRIENDLY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_NOT_CREEP_HERO` |
| `AbilityUnitDamageType` | `DAMAGE_TYPE_MAGICAL` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `2` |
| `HasScepterUpgrade` | `1` |
| `AbilityCastRange` | `450` |
| `AbilityCastPoint` | `0.01` |
| `AbilityCooldown` | `120` |
| `AbilityDuration` | `6.0` |
| `AbilityManaCost` | `150 200 250` |
| `AbilityValues.aura_radius.value` | `1200` |
| `AbilityValues.aura_radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.damage_per_sec` | `50 80 110` |
| `AbilityValues.tick_interval` | `0.2` |
| `AbilityValues.stun_duration.value` | `1.8 2.1 2.4` |
| `AbilityValues.stun_duration.special_bonus_unique_phoenix_2` | `+0.6` |
| `AbilityValues.max_hero_attacks.value` | `6 8 10` |
| `AbilityValues.max_hero_attacks.special_bonus_unique_phoenix_1` | `+2` |
| `AbilityValues.max_hero_attacks_scepter.special_bonus_scepter` | `7 10 13` |
| `AbilityValues.max_hero_attacks_scepter.special_bonus_unique_phoenix_1` | `+2` |
| `AbilityValues.cast_range_tooltip_scepter.special_bonus_scepter` | `500` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `phoenix_icarus_dive` | `hp_cost_perc=15`; `dash_length.value=1100 1200 1300 1400`; `dash_length.special_bonus_unique_phoenix_4=+1000`; `dash_width.value=500`; `dash_width.affected_by_aoe_increase=1`; `hit_radius.value=200`; `hit_radius.affected_by_aoe_increase=1`; `burn_duration=4`; `damage_per_second.value=20 40 60 80`; `burn_tick_interval=0.2`; `slow_movement_speed_pct.value=10 15 20 25`; `slow_movement_speed_pct.special_bonus_unique_phoenix_6=+25`; `dive_duration=2.0` |
| `phoenix_fire_spirits` | `hp_cost_perc=20`; `spirit_duration=20`; `spirit_speed=1000`; `radius.value=200`; `radius.affected_by_aoe_increase=1`; `duration=4.0`; `attackspeed_slow=-35 -70 -105 -140`; `damage_per_second.value=20 40 60 80`; `damage_per_second.special_bonus_unique_phoenix_3=+20`; `spirit_count=5`; `tick_interval=0.2` |
| `phoenix_sun_ray` | `hp_cost_perc_per_second=5`; `base_damage=20 25 30 35`; `hp_perc_damage.value=1.5 3 4.5 6.0`; `hp_perc_damage.special_bonus_unique_phoenix_5=+1.25`; `base_heal=7 10 13 16`; `hp_perc_heal=0.4 0.8 1.2 1.6`; `radius.value=130`; `radius.affected_by_aoe_increase=1`; `tick_interval=0.2`; `forward_move_speed=250`; `turn_rate_initial=250`; `turn_rate=25`; `shard_move_slow_pct.value=0`; `focal_point_max_multiplier.value=0`; `focal_point_start_length_pct.value=0`; `focal_point_full_length_tooltip_only.value=0` |
| `phoenix_launch_fire_spirit` | `hp_cost_perc=20`; `spirit_duration=20.0 20.0 20.0 20.0`; `spirit_speed=1000 1000 1000 1000`; `radius.value=200`; `radius.affected_by_aoe_increase=1`; `duration=4.0`; `attackspeed_slow=-35 -70 -105 -140`; `damage_per_second.value=20 40 60 80`; `damage_per_second.special_bonus_unique_phoenix_3=+20`; `spirit_count=5`; `tick_interval=0.2` |
| `phoenix_dying_light` | `radius.value=400`; `radius.affected_by_aoe_increase=1`; `damage_pct.value=3.5`; `damage_pct.special_bonus_unique_phoenix_dying_light_damage=+1`; `tick_interval=0.2` |
| `phoenix_blinding_sun` | `blind_per_second.value=0`; `blind_per_second.special_bonus_unique_phoenix_blinding_sun_misschance=+0`; `blind_duration=0` |

Declared hero slots (READ): `Ability1: phoenix_icarus_dive`, `Ability2: phoenix_fire_spirits`, `Ability3: phoenix_sun_ray`, `Ability4: phoenix_sun_ray_toggle_move`, `Ability5: phoenix_dying_light`, `Ability6: phoenix_supernova`, `Ability7: phoenix_launch_fire_spirit`, `Ability8: phoenix_icarus_dive_stop`, `Ability9: phoenix_sun_ray_stop`.

Facets (READ): `phoenix_facet_immolate` (deprecated), `phoenix_hotspot` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `phoenix_icarus_dive` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.2; AbilityCooldown=40 35 30 25; AbilityManaCost=0` |
| `phoenix_fire_spirits` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastRange=1400; AbilityCooldown=50 40 30 20; AbilityManaCost=100` |
| `phoenix_sun_ray` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.01; AbilityCastRange=1200; AbilityCooldown=30; AbilityManaCost=90 105 120 135; HasShardUpgrade=1` |
| `phoenix_sun_ray_toggle_move` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES; AbilityCastPoint=0.0 0.0 0.0 0.0; MaxLevel=1` |
| `phoenix_dying_light` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; SpellDispellableType=SPELL_DISPELLABLE_NO; MaxLevel=1; Innate=1` |
| `phoenix_launch_fire_spirit` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_HIDDEN; AbilityType=ABILITY_TYPE_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastRange=1400; AbilityCooldown=0 0 0 0; AbilityManaCost=0 0 0 0` |
| `phoenix_icarus_dive_stop` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_IMMEDIATE \| DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK; AbilityCastPoint=0.0 0.0 0.0 0.0` |
| `phoenix_sun_ray_stop` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; AbilityCastPoint=0.0 0.0 0.0 0.0` |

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

RAN `skills_supernova_protects_phoenix_and_rebirths_after_six_seconds`: Phoenix is muted and invulnerable inside Supernova. With no attacker in range, Phoenix is alive and no longer invulnerable seven seconds after activation. The exact six-second boundary is READ from AbilityDuration, not inferred from this checkpoint.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 4/4 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Start | At commitment transform the participants into the Sun state, apply the strong debuff dispel and anchor their hidden bodies at the Sun. Ordinary orders must not leave the passengers walking away from their egg. |
| Sun | The Sun uses pip health. Required hero attacks come from max_hero_attacks or its Scepter version. Ordinary creeps and illusions contribute one quarter of a hero hit rather than being universally ignored. |
| During | Pulse the configured magical damage in aura_radius while the Sun lives. Account for Phoenix’s separate Dying Light snapshot/passive rule. The forced day/night behavior and exact pulse phase require their own world-state oracle checks. |
| Success | After ability_duration, destroy the Sun presentation, restore the participants’ health/mana and applicable ability cooldowns, and stun nearby eligible enemies. Do not refresh ordinary item cooldowns merely because abilities refreshed. |
| Failure | If the Sun is killed before rebirth, kill the relevant participants and attribute the destruction coherently. Enemy attacks versus non-hero attacks, attack procs, instant-kill abilities and simultaneous expiry/hit ordering remain individually UNVERIFIED. |
| Scepter/shard | Scepter adds the allied-hero target and the larger hit requirement. Shard permits the relevant Sun Ray use from Supernova. Early full-mana restoration is an existing catalogued discrepancy; it is excluded from new bug totals. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_rules_scepter_supernova_rebirths_an_allied_hero` | RAN: Scepter brings an allied hero into the protected/muted passenger state and releases that living ally on successful rebirth. 4/4 recorded assertions pass; `scratch/verify-4-dota.json`. |
| `skills_sun_six_hero_attacks_kill_the_rank_one_egg` | RAN: Five hero hits leave a rank-one Sun alive; the sixth kills Phoenix. Waits use actual health decreases, not unsupported damage events. 3/3 recorded assertions pass; `scratch/sun-verify-dota.json`. |
| `skills_probe_supernova_preserves_quarter_pip_health_in_the_client_view` | RAN: One normal creep hit leaves 23/24 health from six pips. The 0.01 bound is integer-health rounding of the live 100-HP representation. 2/2 recorded assertions pass; `scratch/sun-verify-dota.json`. |

## Verified Scepter admission discrepancy

RAN `skills_dotaoss_bug_scepter_supernova_requires_a_unit_target`: Scepter Supernova refuses a no-target order and keeps its cooldown exactly zero. Both recorded Dota assertions pass (`scratch/exact-zero-dota.json`); DotaOSS fails the exact-zero cooldown assertion (`scratch/zero-cooldown-red-dotaoss.log`). Root READ: `crates/dotaoss_server/src/game/systems/phoenix.rs:597` accepts `Target::None` without considering the Scepter order shape. A Scepter self-cast supplies an explicit caster unit target; corrected catalogue cases execute that form (`scratch/talent-sun-fixed-dota.json`, with unrelated known/view mismatches).
