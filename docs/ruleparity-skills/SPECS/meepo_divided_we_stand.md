# Divided We Stand — Dota 7.42a / build 6997

Ability key: `meepo_divided_we_stand`. Source READ: `scripts/npc/heroes/npc_dota_hero_meepo.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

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

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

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

Declared hero slots (READ): `Ability1: meepo_earthbind`, `Ability2: meepo_poof`, `Ability3: meepo_ransack`, `Ability4: meepo_petrify`, `Ability5: meepo_geomancy`, `Ability6: meepo_divided_we_stand`, `Ability7: meepo_fling_release`.

Facets (READ): `meepo_more_meepo` (deprecated), `meepo_codependent` (deprecated), `meepo_pack_rat`.

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `meepo_earthbind` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityCastPoint=0.3; AbilityCastRange=750 900 1050 1200; AbilityManaCost=70 80 90 100` |
| `meepo_poof` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_NORMAL_WHEN_STOLEN \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES \| DOTA_ABILITY_BEHAVIOR_ALT_CASTABLE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_FRIENDLY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=1.5; AbilityChannelTime=0.0; AbilityCooldown=12 10 8 6; AbilityManaCost=80` |
| `meepo_ransack` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; AbilityUnitDamageType=DAMAGE_TYPE_PURE; MaxLevel=4` |
| `meepo_petrify` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_SHOW_IN_GUIDES \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityCastPoint=0.2; AbilityCooldown=40; AbilityManaCost=125; MaxLevel=1` |
| `meepo_geomancy` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_HIDDEN; SpellDispellableType=SPELL_DISPELLABLE_NO; MaxLevel=1; Innate=1` |
| `meepo_fling_release` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_BOTH; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.2; AbilityCooldown=0; AbilityManaCost=0; MaxLevel=4` |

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

## Executed baseline contract

RAN `skills_a_meepo_clones_death_kills_the_main_body`: Killing an actual Divided We Stand clone kills the main Meepo body.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 2/2 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## Verified discrepancy: shared Geomancy bonuses

READ `DOTA_Tooltip_ability_meepo_geomancy_Description`: terrain bonuses stack and each Meepo supplies its bonus to the other bodies. With `dirt_move_speed = 2`, the main plus one clone on dry, treeless dirt give 305 × (1 + 2 × 0.02) = 317.2 movement speed.

RAN `skills_dotaoss_bug_geomancy_shares_each_clones_dirt_bonus`: native DotaOSS reports 311.1 and fails the expected 317.2 (epsilon 0.001 for float/fixed rounding only); live Dota passes its recorded assertion. Evidence: `scratch/geomancy-1-dotaoss-red.log`, `scratch/geomancy-1-dota.json`. Root READ: `crates/dotaoss_server/src/game/systems/stats.rs:1965` applies one wearer’s percentage and never sums the linked bodies’ contributions. This is independent of the known terrain-classification discrepancy: this scenario uses dry, treeless dirt.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Growth | Learn the ultimate at its defined required level and rank interval; maintain tooltip_clones additional bodies for the current rank. Clones follow the main’s level and learned kit rather than earning independent levels. |
| Items | Copies share normal eligible items and their item cooldowns, except Teleport Scrolls. Ability cooldowns are independent. Distribute the listed flat damage/attack speed/health/mana/regen/mana-burn/proc bonuses across the number of bodies using dps_penalty_pct; do not multiply a full item bonus per body. |
| Death | A lethal death of any linked Meepo kills the linked group and yields the appropriate single-player death accounting. Saves/reincarnation, Duel/Finger/Urn attribution and death location for XP are separate boundaries. |
| Experience | Determine how many Meepos have received experience within xp_penalty_time. Reduce earned experience proportionally using that recent-earner count, rather than permanently dividing by every living body regardless of participation. |
| Geomancy | Each body contributes its terrain bonus to the other linked bodies. Sum dirt bonuses; likewise distinguish tree regeneration and river slow contributions. A shared effect must not be reduced to checking only the current wearer’s terrain. |
| Shard | Divided We Stand becomes an allied-Meepo/creep pickup. Disarm the carrier and disable its passenger while carried. Throw through Fling Release at the listed range/speed, applying impact damage/slow. Share damage only when the passenger is a Meepo; drop an unthrown passenger after hold_duration. |
| Boundaries | Pack Rat/neutral inventory, full stat/proc division, clone spell-block, illusion recipients, carried units, true-strike talents, terrain boundaries and complete XP windows remain UNVERIFIED unless a named case below pins them. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_rules_meepo_clones_share_dagon_cooldown_with_the_main` | RAN: A clone carries the main’s Dagon; using the clone item puts both items on cooldown. 3/3 recorded assertions pass; `scratch/verify-4-dota.json`. |
