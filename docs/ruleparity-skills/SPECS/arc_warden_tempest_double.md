# Tempest Double — Dota 7.42a / build 6997

Ability key: `arc_warden_tempest_double`. Source READ: `scripts/npc/heroes/npc_dota_hero_arc_warden.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_POINT` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `FightRecapLevel` | `2` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.15` |
| `AbilityValues.AbilityCastRange.value` | `700` |
| `AbilityValues.AbilityCooldown.value` | `60 55 50` |
| `AbilityValues.bounty_gold.value` | `100` |
| `AbilityValues.bounty_gold.hero_levelup` | `+10` |
| `AbilityValues.bounty_xp.value` | `100` |
| `AbilityValues.bounty_xp.hero_levelup` | `+10` |
| `AbilityValues.duration` | `18 21 24` |
| `AbilityValues.max_blind_chance` | `35.0` |
| `AbilityValues.max_slow` | `35.0` |
| `AbilityValues.has_debuff.value` | `1` |
| `AbilityValues.rune_duration.value` | `0` |
| `AbilityValues.rune_duration.special_bonus_shard` | `=12` |
| `AbilityValues.invis_rune.value` | `0` |
| `AbilityValues.invis_rune.special_bonus_shard` | `+1` |
| `AbilityValues.arcane_rune.value` | `0` |
| `AbilityValues.arcane_rune.special_bonus_shard` | `+1` |
| `AbilityValues.haste_rune.value` | `0` |
| `AbilityValues.haste_rune.special_bonus_shard` | `+1` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `arc_warden_scepter` | `tooltip_scepter_cooldown.special_bonus_scepter=60`; `tooltip_scepter_manacost.special_bonus_scepter=100` |
| `arc_warden_flux` | `duration.value=6.0`; `duration.special_bonus_scepter=+2.0`; `search_radius=225`; `think_interval=0.5`; `damage_per_second.value=15 30 45 60`; `damage_per_second.special_bonus_scepter=+50%`; `move_speed_slow_pct.value=20 25 30 35`; `move_speed_slow_pct.special_bonus_unique_arc_warden_4=+20`; `AbilityCastRange.value=625 700 775 850`; `AbilityCastRange.special_bonus_unique_arc_warden_5=+200`; `applies_silence.value=0`; `applies_silence.special_bonus_scepter=1` |
| `arc_warden_magnetic_field` | `radius.value=300`; `radius.affected_by_aoe_increase=1`; `knockback_enemies.value=0`; `duration.value=4 5 6 7`; `attack_speed_bonus.value=30 60 90 120`; `attack_speed_bonus.special_bonus_unique_arc_warden_3=+25`; `evasion_chance.value=100`; `AbilityCooldown.value=20 19 18 17`; `AbilityCooldown.special_bonus_unique_arc_warden_9=-4`; `affects_buildings.value=0`; `rune_pull_strength.value=100`; `rune_pull_max_speed_as_multiplier_of_pull_strength.value=4.0`; `rune_pull_falloff_multiplier.value=3.0`; `rune_pull_radius.value=800 1200 1600 2000`; `rune_activate_radius_buffer.value=30` |
| `arc_warden_spark_wraith` | `radius.value=375`; `radius.affected_by_aoe_increase=1`; `duration.value=16`; `duration.special_bonus_unique_arc_warden_7=+30`; `move_speed_slow_pct=100`; `base_activation_delay.value=1.5`; `spark_damage_base.value=100 170 240 310`; `spark_damage_base.special_bonus_unique_arc_warden=+240`; `wraith_speed_base.value=550`; `ministun_duration.value=0.7 0.8 0.9 1.0`; `think_interval=0.2`; `wraith_vision_radius.value=300`; `wraith_vision_radius.affected_by_aoe_increase=1`; `wraith_vision_duration=3.34`; `maximum_targets.value=1`; `second_wraith_damage_pct.value=0`; `second_wraith_speed_pct.value=0`; `creep_damage_bonus_pct=0` |
| `arc_warden_tempest_recall` | `restore_pct=50` |
| `arc_warden_runic_infusion` | `regeneration_effect=0`; `duration=0`; `water_bounty_rune_duration_pct=67`; `bonus_stacks_per_rune_pickup.value=1`; `all_attribute_bonus_per_stack.value=1.5`; `all_attribute_bonus_per_stack.special_bonus_unique_arc_warden_8=+0.5` |

Active kit slots (READ): `Ability1: arc_warden_flux`, `Ability2: arc_warden_magnetic_field`, `Ability3: arc_warden_spark_wraith`, `Ability4: arc_warden_runic_infusion`, `Ability5: generic_hidden`, `Ability6: arc_warden_tempest_double`.

Facets (READ): `arc_warden_order` (deprecated), `arc_warden_disorder` (deprecated), `arc_warden_runed_replica` (deprecated), `arc_warden_power_capture` (deprecated).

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
