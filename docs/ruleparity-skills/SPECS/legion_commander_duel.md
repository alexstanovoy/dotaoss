# Duel — Dota 7.42a / build 6997

Ability key: `legion_commander_duel`. Source READ: `scripts/npc/heroes/npc_dota_hero_legion_commander.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_ENEMY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES  /  DOTA_UNIT_TARGET_FLAG_NOT_CREEP_HERO` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `2` |
| `HasScepterUpgrade` | `1` |
| `AbilityCastPoint` | `0.3 0.3 0.3 0.3` |
| `AbilityManaCost` | `80 100 120` |
| `AbilityModifierSupportValue` | `3.0` |
| `AbilityValues.duration.value` | `4.0 4.5 5.0` |
| `AbilityValues.duration.special_bonus_unique_legion_commander_duel_duration` | `+0.75` |
| `AbilityValues.AbilityCastRange` | `200` |
| `AbilityValues.reward_damage` | `10 20 30` |
| `AbilityValues.trigger_pta_on_victory.value` | `0` |
| `AbilityValues.trigger_pta_on_victory.special_bonus_scepter` | `+1` |
| `AbilityValues.duel_refresh_on_victory.value` | `0` |
| `AbilityValues.duel_refresh_on_victory.special_bonus_unique_legion_commander_duel_refresh_on_victory` | `+25` |
| `AbilityValues.damage_reduction_pct.value` | `0` |
| `AbilityValues.AbilityCooldown` | `60 55 50` |
| `AbilityValues.team_duel.value` | `0` |
| `AbilityValues.team_duel.special_bonus_scepter` | `0` |
| `AbilityValues.team_duel_damage_pct.value` | `0` |
| `AbilityValues.team_duel_damage_pct.special_bonus_scepter` | `0` |
| `AbilityValues.team_duel_radius.value` | `0` |
| `AbilityValues.team_duel_radius.special_bonus_scepter` | `0` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `legion_commander_overwhelming_odds` | `radius.value=600`; `radius.special_bonus_shard=+100`; `radius.affected_by_aoe_increase=1`; `damage=40 70 100 130`; `damage_per_hero.value=40 70 100 130`; `damage_per_hero.special_bonus_unique_legion_commander_4=+35`; `damage_per_unit=14 16 18 20`; `bonus_armor_heroes=0`; `bonus_armor_creeps=0`; `bonus_attack_speed_creeps=0`; `bonus_attack_speed.value=50 75 100 125`; `bonus_attack_speed.special_bonus_unique_legion_commander_overwhelming_odds_attack_speed=+30`; `duration=6.0`; `slow_duration=0.3`; `movement_slow=100`; `AbilityCooldown.value=18`; `shield_counts_non_hero_damage=0`; `shield_per_damage_pct.special_bonus_shard=+50`; `shield_per_damage_pct.RequiresShard=1`; `shield_duration.special_bonus_shard=+6`; `shield_duration.RequiresShard=1` |
| `legion_commander_press_the_attack` | `duration.value=5.0`; `move_speed.value=13 16 19 22`; `move_speed.special_bonus_scepter=+12`; `hp_regen.value=24 36 48 60`; `hp_regen.special_bonus_unique_legion_commander_6=+40`; `radius.value=0`; `radius.special_bonus_scepter=+500`; `radius.affected_by_aoe_increase=1`; `immunity_duration.special_bonus_unique_legion_commander_8=1.5`; `immunity_resist.special_bonus_unique_legion_commander_8=40` |
| `legion_commander_moment_of_courage` | `trigger_attacks.value=7 6 5 4`; `trigger_attacks.special_bonus_unique_legion_commander_3=-1`; `buff_duration=1.0`; `secondary_attack_damage=100`; `hp_leech_percent.value=55 65 75 85`; `crit_mult.value=0`; `crit_mult.special_bonus_unique_legion_commander_moment_of_courage_crit=+180` |
| `legion_commander_outfight_them` | `radius=1200`; `duration=6.0`; `armor.value=1`; `armor.hero_levelup=+0.1`; `armor.special_bonus_unique_legion_commander_outfight_them_armor=+1`; `ally_factor=50` |
| `legion_commander_intimidate` | `hp_cost_perc=0`; `angle=120`; `radius.value=600`; `radius.affected_by_aoe_increase=1`; `slow_duration=1.0`; `damage=0`; `movement_slow=100`; `debuff_duration.value=4`; `debuff_duration.hero_levelup=+0.1`; `reduction.value=20`; `reduction.hero_levelup=+1`; `stuns.value=0`; `stuns.special_bonus_scepter=0`; `grants_restore_amp.value=0`; `grants_restore_amp.special_bonus_scepter=0` |

Active kit slots (READ): `Ability1: legion_commander_overwhelming_odds`, `Ability2: legion_commander_press_the_attack`, `Ability3: legion_commander_moment_of_courage`, `Ability4: legion_commander_outfight_them`, `Ability5: generic_hidden`, `Ability6: legion_commander_duel`.

Facets (READ): `legion_commander_stonehall_plate` (deprecated), `legion_commander_spoils_of_war` (deprecated).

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
