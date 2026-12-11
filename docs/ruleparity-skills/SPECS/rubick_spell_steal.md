# Spell Steal — Dota 7.42a / build 6997

Ability key: `rubick_spell_steal`. Source READ: `scripts/npc/heroes/npc_dota_hero_rubick.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_ENEMY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES  /  DOTA_UNIT_TARGET_FLAG_NOT_CREEP_HERO` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `FightRecapLevel` | `1` |
| `HasScepterUpgrade` | `1` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.1 0.1 0.1` |
| `AbilityCooldown` | `16 10 4` |
| `AbilityManaCost` | `25 25 25` |
| `AbilityCastRange` | `1000 1000 1000` |
| `AbilityValues.cast_range_scepter.special_bonus_scepter` | `1400` |
| `AbilityValues.projectile_speed` | `1500` |
| `AbilityValues.stolen_debuff_amp` | `0` |
| `AbilityValues.stolen_mana_reduction.value` | `0` |
| `AbilityValues.stolen_mana_reduction.special_bonus_unique_rubick_6` | `+40` |
| `AbilityValues.stolen_spell_cooldown_percent.value` | `10 20 30` |
| `AbilityValues.spell_amp_percent.special_bonus_unique_rubick_5` | `30` |
| `AbilityValues.duration.value` | `180 240 300` |
| `AbilityValues.curiosity_steal_factor.value` | `1` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `rubick_telekinesis` | `lift_duration.value=0.95 1.2 1.45 1.7`; `stun_duration.value=0.9 1.1 1.3 1.5`; `radius.value=300 325 350 375`; `radius.affected_by_aoe_increase=1`; `max_land_distance.value=375 375 375 375`; `max_land_distance.special_bonus_shard=+225`; `fall_duration=0.3 0.3 0.3 0.3`; `shard_max_land_distance_bonus_pct.special_bonus_shard=50`; `shard_cooldown_reduction_pct.special_bonus_shard=0`; `shard_teammate_throw_delay.special_bonus_shard=0.5`; `AbilityCooldown.value=22 19 16 13`; `AbilityCooldown.special_bonus_unique_rubick_4=-2`; `landing_damage.special_bonus_unique_rubick_8=300` |
| `rubick_telekinesis_land` | `radius.value=300 325 350 375`; `radius.affected_by_aoe_increase=1` |
| `rubick_telekinesis_land_self` | `radius.value=300 325 350 375`; `radius.affected_by_aoe_increase=1` |
| `rubick_fade_bolt` | `damage=85 165 245 325`; `jump_damage_reduction_pct.value=6`; `jump_damage_reduction_pct.CalculateSpellDamageTooltip=0`; `jump_damage_reduction_pct.DamageTypeTooltip=DAMAGE_TYPE_NONE`; `damage_reduction.value=6 12 18 24`; `damage_reduction.special_bonus_unique_rubick_fade_bolt_spell_reduction=+12`; `damage_reduction.CalculateSpellDamageTooltip=0`; `damage_reduction.DamageTypeTooltip=DAMAGE_TYPE_NONE`; `duration=9.0`; `radius.value=440`; `radius.affected_by_aoe_increase=1`; `jump_delay=0.25 0.25 0.25 0.25`; `AbilityCooldown.value=16 14 12 10`; `AbilityCooldown.special_bonus_unique_rubick_3=-4`; `steals_damage=0` |
| `rubick_null_field` | `magic_damage_reduction_pct.value=10 14 18 22`; `radius.value=1200` |
| `rubick_arcane_supremacy` | `cast_range=50 100 150 200`; `spell_amp.value=9 13 17 21` |
| `rubick_might_and_magus` | `aoe_bonus=15`; `magic_resist_bonus=0`; `aoe_bonus_duration=20` |
| `rubick_curiosity` | `curiosity_per_spell_cast=2`; `curiosity_duration=20`; `curiosity_per_level=1`; `curiosity_attack_damage=1`; `curiosity_modifier_amp=0.3`; `curiosity_aoe_bonus=2`; `curiosity_per_kill=1`; `grace_period=3`; `curiosity_factor.value=0`; `curiosity_factor.special_bonus_unique_rubick_curiosity_factor=+1.5`; `charge_radius.value=1200`; `charge_radius.affected_by_aoe_increase=1`; `curiosity_permanent_gain.dynamic_value=true`; `current_debuff_amp.dynamic_value=true`; `current_aoe_bonus.dynamic_value=true` |

Active kit slots (READ): `Ability1: rubick_telekinesis`, `Ability2: rubick_fade_bolt`, `Ability3: rubick_arcane_supremacy`, `Ability4: rubick_empty1`, `Ability5: rubick_empty2`, `Ability6: rubick_spell_steal`, `Ability7: rubick_telekinesis_land`, `Ability8: rubick_hidden1`, `Ability9: rubick_hidden2`.

Facets (READ): `rubick_frugal_filch` (deprecated), `rubick_arcane_accumulation` (deprecated).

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
