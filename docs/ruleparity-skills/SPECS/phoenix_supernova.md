# Supernova — Dota 7.42a / build 6997

Ability key: `phoenix_supernova`. Source READ: `scripts/npc/heroes/npc_dota_hero_phoenix.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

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

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `phoenix_icarus_dive` | `hp_cost_perc=15`; `dash_length.value=1100 1200 1300 1400`; `dash_length.special_bonus_unique_phoenix_4=+1000`; `dash_width.value=500`; `dash_width.affected_by_aoe_increase=1`; `hit_radius.value=200`; `hit_radius.affected_by_aoe_increase=1`; `burn_duration=4`; `damage_per_second.value=20 40 60 80`; `burn_tick_interval=0.2`; `slow_movement_speed_pct.value=10 15 20 25`; `slow_movement_speed_pct.special_bonus_unique_phoenix_6=+25`; `dive_duration=2.0` |
| `phoenix_fire_spirits` | `hp_cost_perc=20`; `spirit_duration=20`; `spirit_speed=1000`; `radius.value=200`; `radius.affected_by_aoe_increase=1`; `duration=4.0`; `attackspeed_slow=-35 -70 -105 -140`; `damage_per_second.value=20 40 60 80`; `damage_per_second.special_bonus_unique_phoenix_3=+20`; `spirit_count=5`; `tick_interval=0.2` |
| `phoenix_sun_ray` | `hp_cost_perc_per_second=5`; `base_damage=20 25 30 35`; `hp_perc_damage.value=1.5 3 4.5 6.0`; `hp_perc_damage.special_bonus_unique_phoenix_5=+1.25`; `base_heal=7 10 13 16`; `hp_perc_heal=0.4 0.8 1.2 1.6`; `radius.value=130`; `radius.affected_by_aoe_increase=1`; `tick_interval=0.2`; `forward_move_speed=250`; `turn_rate_initial=250`; `turn_rate=25`; `shard_move_slow_pct.value=0`; `focal_point_max_multiplier.value=0`; `focal_point_start_length_pct.value=0`; `focal_point_full_length_tooltip_only.value=0` |
| `phoenix_launch_fire_spirit` | `hp_cost_perc=20`; `spirit_duration=20.0 20.0 20.0 20.0`; `spirit_speed=1000 1000 1000 1000`; `radius.value=200`; `radius.affected_by_aoe_increase=1`; `duration=4.0`; `attackspeed_slow=-35 -70 -105 -140`; `damage_per_second.value=20 40 60 80`; `damage_per_second.special_bonus_unique_phoenix_3=+20`; `spirit_count=5`; `tick_interval=0.2` |
| `phoenix_dying_light` | `radius.value=400`; `radius.affected_by_aoe_increase=1`; `damage_pct.value=3.5`; `damage_pct.special_bonus_unique_phoenix_dying_light_damage=+1`; `tick_interval=0.2` |
| `phoenix_blinding_sun` | `blind_per_second.value=0`; `blind_per_second.special_bonus_unique_phoenix_blinding_sun_misschance=+0`; `blind_duration=0` |

Active kit slots (READ): `Ability1: phoenix_icarus_dive`, `Ability2: phoenix_fire_spirits`, `Ability3: phoenix_sun_ray`, `Ability4: phoenix_sun_ray_toggle_move`, `Ability5: phoenix_dying_light`, `Ability6: phoenix_supernova`, `Ability7: phoenix_launch_fire_spirit`, `Ability8: phoenix_icarus_dive_stop`, `Ability9: phoenix_sun_ray_stop`.

Facets (READ): `phoenix_facet_immolate` (deprecated), `phoenix_hotspot` (deprecated).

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
