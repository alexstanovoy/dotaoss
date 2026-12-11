# Divided We Stand — Dota 7.42a / build 6997

Ability key: `meepo_divided_we_stand`. Source READ: `scripts/npc/heroes/npc_dota_hero_meepo.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_PASSIVE` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_FRIENDLY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO  /  DOTA_UNIT_TARGET_BASIC` |
| `HasShardUpgrade` | `1` |
| `DisplayAdditionalHeroes` | `1` |
| `LevelsBetweenUpgrades` | `7` |
| `RequiredLevel` | `4` |
| `AbilityCastPoint` | `0.2` |
| `AbilityDamage` | `0` |
| `AbilityValues.tooltip_clones` | `1 2 3 4` |
| `AbilityValues.required_level.value` | `3` |
| `AbilityValues.levels_between_upgrades.value` | `7` |
| `AbilityValues.max_level.value` | `4` |
| `AbilityValues.dps_penalty_pct` | `50 66 75 80` |
| `AbilityValues.attribute_penalty_pct` | `0` |
| `AbilityValues.xp_penalty_pct` | `50 66 75 80` |
| `AbilityValues.xp_penalty_time` | `10.0` |
| `AbilityValues.AbilityCastRange.special_bonus_shard` | `250` |
| `AbilityValues.AbilityCooldown.special_bonus_shard` | `25 20 15 10` |
| `AbilityValues.AbilityManaCost.special_bonus_shard` | `40` |
| `AbilityValues.radius_tooltip.special_bonus_shard` | `+200` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `meepo_earthbind` | `duration=2.0`; `radius.value=220`; `radius.affected_by_aoe_increase=1`; `speed=1200`; `megameepo_net_offset.value=160`; `megameepo_net_offset.affected_by_aoe_increase=1`; `true_strike.special_bonus_unique_meepo_4=1`; `AbilityCooldown.value=16 14 12 10`; `AbilityCooldown.special_bonus_unique_meepo_3=-1.5` |
| `meepo_poof` | `cast_duration.value=1.5`; `cast_duration.special_bonus_unique_meepo_poof_cast_point=-.75`; `radius.value=400`; `radius.affected_by_aoe_increase=1`; `poof_damage.value=50 80 110 140`; `poof_damage.special_bonus_unique_meepo_2=+40` |
| `meepo_ransack` | `health_steal_heroes.value=7 10 13 16`; `health_steal_heroes.DamageTypeTooltip=DAMAGE_TYPE_PURE`; `health_steal_heroes.special_bonus_unique_meepo_6=+6` |
| `meepo_megameepo` | `radius.value=600`; `radius.affected_by_aoe_increase=1`; `duration=20`; `model_scale=0`; `damage_distribution_duration=6`; `end_knockback_duration=0.3`; `end_knockback_distance=400`; `end_knockback_height=0`; `stats_pct=25`; `poof_damage_factor=50` |
| `meepo_megameepo_fling` | `fling_damage=225`; `fling_radius.value=300`; `fling_radius.affected_by_aoe_increase=1`; `fling_movespeed=900`; `fling_slow_duration=3`; `movement_slow=-60` |
| `meepo_petrify` | `duration=4`; `hp_restore=50` |
| `meepo_pack_rat` | `pack_rat=1`; `cooldown_pct=50` |
| `meepo_sticky_fingers` | `bonus_choice=1` |
| `meepo_fling_release` | `fling_damage.value=100 150 200 250`; `fling_damage.DamageTypeTooltip=DAMAGE_TYPE_MAGICAL`; `impact_radius.value=200`; `impact_radius.affected_by_aoe_increase=1`; `movement_slow=-30 -40 -50 -60`; `fling_slow_duration=1.5 2.0 2.5 3`; `range=600 700 800 900`; `hold_duration=5`; `fling_movespeed=1000`; `vision_radius=300` |
| `meepo_geomancy` | `tree_radius=250`; `tree_regen=1`; `dirt_move_speed=2`; `water_move_slow=2`; `water_slow_duration=2` |

Active kit slots (READ): `Ability1: meepo_earthbind`, `Ability2: meepo_poof`, `Ability3: meepo_ransack`, `Ability4: meepo_petrify`, `Ability5: meepo_geomancy`, `Ability6: meepo_divided_we_stand`, `Ability7: meepo_fling_release`.

Facets (READ): `meepo_more_meepo` (deprecated), `meepo_codependent` (deprecated), `meepo_pack_rat`.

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
