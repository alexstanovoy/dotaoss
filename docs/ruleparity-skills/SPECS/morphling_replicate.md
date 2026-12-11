# Morph — Dota 7.42a / build 6997

Ability key: `morphling_replicate`. Source READ: `scripts/npc/heroes/npc_dota_hero_morphling.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_CUSTOM` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_CUSTOM` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `HasScepterUpgrade` | `1` |
| `AbilityCastRange` | `700 850 1000` |
| `AbilityCastPoint` | `0.25` |
| `AbilityCooldown` | `125 90 55` |
| `AbilityManaCost` | `50` |
| `AbilityValues.duration.value` | `24` |
| `AbilityValues.duration.special_bonus_unique_morphling_8` | `+12` |
| `AbilityValues.scepter_echo_count.value` | `0` |
| `AbilityValues.scepter_echo_count.special_bonus_scepter` | `+2` |
| `AbilityValues.scepter_echo_cast_delay.value` | `0` |
| `AbilityValues.scepter_echo_cast_delay.special_bonus_scepter` | `0.2` |
| `AbilityValues.scepter_echo_damage_outgoing_pct.value` | `0` |
| `AbilityValues.scepter_echo_damage_outgoing_pct.special_bonus_scepter` | `+50` |
| `AbilityValues.scepter_echo_damage_falloff_pct.special_bonus_scepter` | `+25` |
| `AbilityValues.scepter_echo_damage_second_tooltip_only.special_bonus_scepter` | `+25` |
| `AbilityValues.scepter_echo_min_model_scale.special_bonus_scepter` | `0.25` |
| `AbilityValues.scepter_echo_appear_distance.special_bonus_scepter` | `150` |
| `AbilityValues.scepter_echo_visible_duration.special_bonus_scepter` | `0.75` |
| `AbilityValues.scepter_echo_retarget_radius.special_bonus_scepter` | `450` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `morphling_waveform` | `speed=1250`; `width.value=200`; `width.affected_by_aoe_increase=1`; `AbilityCharges.value=0`; `AbilityCastRange.value=700 775 850 925`; `AbilityCastRange.special_bonus_unique_morphling_1=+250`; `AbilityCooldown.value=21 18 15 12`; `AbilityCooldown.special_bonus_unique_morphling_waveform_cooldown=-40%`; `process_procs.value=0`; `process_procs.special_bonus_unique_morphling_4=+1` |
| `morphling_adaptive_strike_agi` | `AbilityCooldown.value=17 14 11 8`; `AbilityCooldown.special_bonus_unique_morphling_7=-3`; `damage_base.value=50 70 90 110`; `damage_base.CalculateSpellDamageTooltip=1`; `damage_min.value=0.5`; `damage_min.CalculateSpellDamageTooltip=0`; `damage_max.value=1.0 1.5 2.0 2.5`; `damage_max.CalculateSpellDamageTooltip=0`; `stun_min.value=0.5`; `stun_max.value=1.4 1.8 2.2 2.6`; `knockback_min.value=50`; `knockback_max.value=350`; `knockback_duration.value=0.5`; `projectile_speed=1150`; `extra_targets.value=0` |
| `morphling_morph_agi` | `points_per_tick=1`; `morph_rate.value=4 8 12 16`; `mana_cost.value=10`; `mana_cost.special_bonus_shard=-50%`; `castable_while_stunned.value=0`; `castable_while_stunned.special_bonus_shard=+1` |
| `morphling_morph_str` | `points_per_tick=1`; `morph_rate.value=4 8 12 16`; `mana_cost.value=10`; `mana_cost.special_bonus_shard=-50%`; `castable_while_stunned.value=0`; `castable_while_stunned.special_bonus_shard=+1` |
| `morphling_syntropy` | `slow_duration=3`; `attack_range_bonus=75 125 175 225`; `movement_slow_max=20 25 30 35`; `movement_slow_min=10`; `attack_slow_max=35 45 55 65`; `attack_slow_min=10`; `AbilityManaCost=10 12 14 16` |
| `morphling_flow` | `agi_per_one_spell_amp=4`; `one_percent_tooltip=1`; `spell_amp_tooltip.dynamic_value=true` |
| `morphling_hybrid` | `illusion_damage_out_pct.value=-50 -50 -50`; `illusion_damage_out_pct.CalculateSpellDamageTooltip=0`; `tooltip_illusion_damage_out_pct.value=50 50 50`; `tooltip_illusion_damage_out_pct.CalculateSpellDamageTooltip=0`; `illusion_incoming_dmg_pct_tooltip.value=100 100 100`; `illusion_damage_in_pct.value=0 0 0`; `illusion_damage_in_pct.CalculateSpellDamageTooltip=0`; `illusion_damage_out_pct_scepter.value=-20`; `illusion_damage_out_pct_scepter.CalculateSpellDamageTooltip=0`; `duration.value=20` |
| `morphling_accumulation` | `percent_to_increment=50.0`; `bonus_primary_stat_per_level_of_attributes=3`; `bonus_int_per_level_of_attributes=0` |
| `morphling_ebb_and_flow` | `swell_up_duration=1.5`; `swell_down_duration=1.0`; `swell_duration.value=5.2`; `swell_duration.hero_levelup=+0.3`; `max_swell_duration.value=2.7`; `max_swell_duration.hero_levelup=+0.3`; `model_scale=40`; `stats_pct.value=25`; `attack_range_per_agi=25`; `move_speed_per_agi=15`; `cast_range_per_str=25`; `slow_resist_per_str=25`; `model_scale_min=0`; `model_scale_max=20` |

Active kit slots (READ): `Ability1: morphling_waveform`, `Ability2: morphling_adaptive_strike_agi`, `Ability3: generic_hidden`, `Ability4: morphling_morph_agi`, `Ability5: morphling_morph_str`, `Ability6: morphling_replicate`, `Ability7: morphling_morph_replicate`, `Ability8: generic_hidden`, `Ability9: morphling_ebb_and_flow`.

Facets (READ): `morphling_agi` (deprecated), `morphling_str` (deprecated).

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
