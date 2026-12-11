# False Promise — Dota 7.42a / build 6997

Ability key: `oracle_false_promise`. Source READ: `scripts/npc/heroes/npc_dota_hero_oracle.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_FRIENDLY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ALLIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityCastRange` | `800 850 900` |
| `AbilityCastPoint` | `0.3` |
| `AbilityManaCost` | `125 175 225` |
| `AbilityValues.duration.value` | `7 8.5 10` |
| `AbilityValues.duration.special_bonus_unique_oracle` | `+1.5` |
| `AbilityValues.radius.value` | `400` |
| `AbilityValues.radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.AbilityCooldown.value` | `110 85 60` |
| `AbilityValues.AbilityCooldown.special_bonus_unique_oracle_6` | `-20` |
| `AbilityValues.bonus_armor.special_bonus_unique_oracle_9` | `+8` |
| `AbilityValues.heal_amp_pct.value` | `100` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `oracle_fortunes_end` | `channel_time.value=2.5`; `damage.value=100 160 220 280`; `bolt_speed=1200`; `minimum_purge_duration.value=0.75`; `minimum_purge_duration.special_bonus_unique_oracle_2=+0.5`; `maximum_purge_duration.value=2.75`; `maximum_purge_duration.special_bonus_unique_oracle_2=+0.5`; `radius.value=350`; `radius.affected_by_aoe_increase=1`; `radius.special_bonus_unique_oracle_3=+100`; `damage_per_buff.value=0`; `heal_per_debuff.value=0`; `purge_constantly.special_bonus_unique_oracle_7==1` |
| `oracle_fates_edict` | `duration.value=3.5 4.0 4.5 5.0`; `magic_damage_resistance_pct_tooltip.value=100` |
| `oracle_purifying_flames` | `damage=90 180 270 360`; `heal_per_second=15 25 35 45`; `total_heal_tooltip=150 250 350 450`; `duration=10`; `tick_rate=0.1`; `damage_modifier.value=1`; `damage_modifier.special_bonus_unique_oracle_8=+25%`; `AbilityCooldown.value=2.5`; `AbilityCooldown.special_bonus_unique_oracle_5=-1` |
| `oracle_rain_of_destiny` | `radius.value=650`; `radius.affected_by_aoe_increase=1`; `duration=10`; `damage.value=30`; `damage.CalculateSpellDamageTooltip=1`; `tick_rate=1.0`; `heal_amp=15` |
| `oracle_diviners_deck` | `enabled.value=0`; `enabled.special_bonus_scepter=+1`; `duration=90`; `spell_amplification=40`; `gold_bonus_pct=100`; `int_bonus_pct=150`; `heal_amplification=40`; `barrier_amount=400`; `barrier_restore_time=7.0` |
| `oracle_clairvoyant_curse` | `spell_amplification=1.0` |
| `oracle_clairvoyant_cure` | `heal_amplification=0.75` |

Active kit slots (READ): `Ability1: oracle_fortunes_end`, `Ability2: oracle_fates_edict`, `Ability3: oracle_purifying_flames`, `Ability4: oracle_rain_of_destiny`, `Ability5: oracle_diviners_deck`, `Ability6: oracle_false_promise`, `Ability7: oracle_prognosticate`.

Facets (READ): `oracle_facet_dmg`, `oracle_facet_heal`.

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
