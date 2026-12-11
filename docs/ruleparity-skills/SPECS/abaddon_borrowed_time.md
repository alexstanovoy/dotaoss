# Borrowed Time — Dota 7.42a / build 6997

Ability key: `abaddon_borrowed_time`. Source READ: `scripts/npc/heroes/npc_dota_hero_abaddon.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_NO_TARGET  /  DOTA_ABILITY_BEHAVIOR_IMMEDIATE  /  DOTA_ABILITY_BEHAVIOR_IGNORE_PSEUDO_QUEUE` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `2` |
| `IsBreakable` | `1` |
| `AbilityManaCost` | `0 0 0` |
| `AbilityValues.AbilityCooldown.value` | `85 75 65` |
| `AbilityValues.AbilityCooldown.special_bonus_unique_abaddon_borrowed_time_cd` | `-10` |
| `AbilityValues.hp_threshold` | `400` |
| `AbilityValues.duration.value` | `4.0 5.0 6.0` |
| `AbilityValues.duration.special_bonus_unique_abaddon_4` | `+2` |
| `AbilityValues.immolate_damage.special_bonus_unique_abaddon_immolation` | `+100` |
| `AbilityValues.immolate_aoe.special_bonus_unique_abaddon_immolation` | `+400` |
| `AbilityValues.immolate_aoe.affected_by_aoe_increase` | `1` |
| `AbilityValues.immolate_tick` | `.25` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `abaddon_death_coil` | `AbilityCastRange.value=625`; `AbilityCastRange.special_bonus_unique_abaddon_7=+125`; `self_damage_pct.value=40`; `missile_speed=1300`; `damage_heal.value=95 170 245 320`; `effect_radius.value=0`; `effect_radius.special_bonus_scepter=+400`; `effect_radius.affected_by_aoe_increase=1`; `perform_attack.value=0`; `perform_attack.special_bonus_scepter=1`; `potency.value=0`; `potency.special_bonus_scepter=80`; `damage_percentage_on_perform_attack.value=0`; `damage_percentage_on_perform_attack.special_bonus_scepter=+100`; `duration.value=0.7 0.8 0.9 1.0`; `movement_speed_pct.value=60` |
| `abaddon_aphotic_shield` | `AbilityCooldown.value=13 11 9 7`; `duration.value=12.0`; `radius.value=675`; `radius.affected_by_aoe_increase=1`; `damage_absorb.value=120 150 180 210`; `damage_absorb.special_bonus_unique_abaddon=+80`; `damage_absorb.DamageTypeTooltip=DAMAGE_TYPE_NONE`; `absorb_to_damage.value=0`; `absorb_to_damage.special_bonus_shard=75`; `absorb_damage_aoe.value=0`; `absorb_damage_aoe.special_bonus_shard=675`; `absorb_damage_aoe.affected_by_aoe_increase=1`; `absorb_damage_aoe.CalculateSpellDamageTooltip=0`; `absorb_damage_aoe.DamageTypeTooltip=DAMAGE_TYPE_NONE`; `AbilityCharges.value=0`; `AbilityCharges.special_bonus_unique_abaddon_2=+2`; `AbilityChargeRestoreTime.value=12 10 8 6` |
| `abaddon_withering_mist` | `min_heal_reduction_pct.value=10.0`; `min_heal_reduction_pct.special_bonus_unique_abaddon_6=+10`; `max_heal_reduction_pct.value=35.0`; `max_heal_reduction_pct.hero_levelup=+1.0`; `max_heal_reduction_pct.special_bonus_unique_abaddon_6=+10`; `duration=5.0` |
| `abaddon_frostmourne` | `curse_duration=3.0`; `curse_slow=10 15 20 25`; `curse_attack_speed.value=15 20 25 30`; `curse_attack_speed.special_bonus_unique_abaddon_3=+50`; `curse_self_attack_speed.value=22.5 30 37.5 45`; `curse_self_attack_speed.special_bonus_unique_abaddon_3=+75`; `curse_self_attack_speed_multiplier_tooltip_only=1.5`; `curse_dps.value=12 20 28 36`; `curse_dps.special_bonus_unique_abaddon_5=+20`; `tower_dps_penalty_pct=100`; `curse_interval=0.5` |

Active kit slots (READ): `Ability1: abaddon_death_coil`, `Ability2: abaddon_aphotic_shield`, `Ability3: abaddon_frostmourne`, `Ability4: abaddon_withering_mist`, `Ability5: generic_hidden`, `Ability6: abaddon_borrowed_time`.

Facets (READ): `abaddon_death_dude` (deprecated), `abaddon_mephitic_shroud` (deprecated), `abaddon_mists_of_fate` (deprecated).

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
