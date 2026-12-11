# Infest — Dota 7.42a / build 6997

Ability key: `life_stealer_infest`. Source READ: `scripts/npc/heroes/npc_dota_hero_life_stealer.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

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

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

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

Active kit slots (READ): `Ability1: life_stealer_rage`, `Ability2: life_stealer_open_wounds`, `Ability3: life_stealer_feast`, `Ability4: life_stealer_ghoul_frenzy`, `Ability5: generic_hidden`, `Ability6: life_stealer_infest`, `Ability7: life_stealer_consume`.

Facets (READ): `life_stealer_maxhp_gain` (deprecated), `life_stealer_rage` (deprecated), `life_stealer_rage_dispell` (deprecated), `life_stealer_fleshfeast` (deprecated), `life_stealer_gorestorm` (deprecated).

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
