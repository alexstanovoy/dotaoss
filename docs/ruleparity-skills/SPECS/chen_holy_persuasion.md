# Holy Persuasion — Dota 7.42a / build 6997

Ability key: `chen_holy_persuasion`. Source READ: `scripts/npc/heroes/npc_dota_hero_chen.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET  /  DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_BOTH` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.3` |
| `AbilityCastRange` | `600` |
| `AbilityCooldown` | `15` |
| `AbilityManaCost` | `110 130 150 170` |
| `AbilityValues.max_units` | `1 2 3 4` |
| `AbilityValues.level_req` | `3 4 5 6` |
| `AbilityValues.gold_pct` | `25 50 75 100` |
| `AbilityValues.current_hp_pct_tooltip.value` | `0` |
| `AbilityValues.creep_ability_level.value` | `0` |
| `AbilityValues.creep_ability_level.special_bonus_shard` | `=2` |
| `AbilityValues.unsummon_time` | `3.0` |
| `AbilityValues.unsummon_cooldown_reduction` | `12.0` |
| `AbilityValues.teleport_delay` | `6 5 4 3` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `chen_penitence` | `duration=5 6 7 8`; `speed=1400`; `bonus_movement_speed.value=-12 -18 -24 -30`; `bonus_movement_speed.special_bonus_unique_chen_8=-15`; `bonus_attack_speed=20 40 60 80`; `damage.value=60 120 180 240`; `damage.special_bonus_unique_chen_11=+75`; `self_attack_range_bonus=0` |
| `chen_test_of_faith` | `damage_min.value=50 100 150 200`; `damage_max.value=100 200 300 400`; `heal_min.value=25 50 75 100`; `heal_max.value=50 100 150 200` |
| `chen_divine_favor` | `armor=0`; `heal_rate=1.5 3 4.5 6`; `aura_radius.value=1200`; `aura_radius.affected_by_aoe_increase=1`; `AbilityCastRange=1200`; `duration=6`; `bonus_armor=5 10 15 20`; `heal_amp.value=5 10 15 20`; `heal_amp.special_bonus_unique_chen_divine_favor_healing=+15`; `creep_bonus=1` |
| `chen_test_of_faith_teleport` | `hero_teleport_delay.value=6.0 5.0 4.0 3.0` |
| `chen_martyrdom` | `speed=1000`; `current_hp_pct=20.0`; `base_value=25`; `heal_factor=50` |
| `chen_hand_of_god` | `AbilityCooldown.value=150 130 110`; `AbilityCooldown.special_bonus_scepter=-40`; `heal_amount.value=200 300 400`; `hot_duration=10`; `heal_per_second.value=20 30 40`; `ancient_creeps_scepter.special_bonus_shard=1 2 3`; `does_purge.special_bonus_unique_chen_12=+1`; `full_heal_on_chen_and_creeps.special_bonus_unique_chen_2==1`; `AbilityChannelTime.special_bonus_scepter==6`; `debuff_immune_radius.special_bonus_scepter==800`; `debuff_immune_radius.affected_by_aoe_increase=1`; `debuff_immune_resist.special_bonus_scepter=60`; `nearby_hot_boost.special_bonus_scepter=200` |
| `chen_zealot` | `zealots=1`; `AbilityCooldown.value=60`; `AbilityCooldown.hero_levelup=-1`; `health_min.value=400`; `health_min.hero_levelup=+50`; `health_min.special_bonus_unique_chen_4=+1300`; `movement_speed_bonus.value=5`; `movement_speed_bonus.hero_levelup=2`; `damage_bonus.value=5`; `damage_bonus.hero_levelup=2`; `damage_bonus.special_bonus_unique_chen_5=+12`; `damage.hero_levelup=2`; `damage.special_bonus_unique_chen_zealot=+25%`; `bonus_hp.value=0`; `bonus_hp.special_bonus_unique_chen_zealot=+25` |

Active kit slots (READ): `Ability1: chen_penitence`, `Ability2: chen_holy_persuasion`, `Ability3: chen_divine_favor`, `Ability4: chen_zealot`, `Ability5: generic_hidden`, `Ability6: chen_hand_of_god`.

Facets (READ): `chen_centaur_convert` (deprecated), `chen_wolf_convert` (deprecated), `chen_hellbear_convert` (deprecated), `chen_troll_convert` (deprecated), `chen_satyr_convert` (deprecated), `chen_frog_convert` (deprecated).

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
