# Battle Trance — Dota 7.42a / build 6997

Ability key: `troll_warlord_battle_trance`. Source READ: `scripts/npc/heroes/npc_dota_hero_troll_warlord.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_BOTH` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `2` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `MaxLevel` | `3` |
| `AbilityCastPoint` | `0.0 0.0 0.0` |
| `AbilityCastRange` | `525` |
| `AbilityManaCost` | `150` |
| `AbilityValues.trance_duration.value` | `6.5` |
| `AbilityValues.trance_duration.special_bonus_unique_troll_warlord` | `+1` |
| `AbilityValues.AbilityCooldown.value` | `90 80 70` |
| `AbilityValues.lifesteal` | `40 60 80` |
| `AbilityValues.attack_speed` | `140 170 200` |
| `AbilityValues.attack_speed_share_percent.value` | `0` |
| `AbilityValues.attack_speed_share_percent.special_bonus_unique_troll_warlord_battle_trance_movespeed` | `+100` |
| `AbilityValues.movement_speed.value` | `30` |
| `AbilityValues.status_resistance.value` | `15 20 25` |
| `AbilityValues.range.value` | `900` |
| `AbilityValues.range.affected_by_aoe_increase` | `1` |
| `AbilityValues.stack_limit_tooltip.value` | `0` |
| `AbilityValues.stack_limit_tooltip.special_bonus_facet_troll_warlord_bad_influence` | `+12` |
| `AbilityValues.ignore_attack_speed_limit.value` | `0` |
| `AbilityValues.ignore_attack_speed_limit.special_bonus_facet_troll_warlord_bad_influence` | `+1` |
| `AbilityValues.strong_dispel.special_bonus_unique_troll_warlord_4` | `=1` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `troll_warlord_rampage` | `attack_speed.value=70`; `status_resistance.value=25`; `duration.value=5` |
| `troll_warlord_berserkers_rage` | `bonus_move_speed.value=15 20 25 30`; `bonus_move_speed.special_bonus_unique_troll_warlord_2=+20`; `bonus_armor.var_type=FIELD_INTEGER`; `bonus_armor.value=0`; `bonus_range=350`; `base_attack_time=1.4`; `ensnare_chance=20`; `ensnare_duration=0.8 1.2 1.6 2.0`; `maim_chance=20`; `maim_duration=0.8 1.2 1.6 2.0`; `maim_slow=8 16 24 32`; `maim_attack_slow=8 16 24 32`; `maim_damage.value=10 15 20 25`; `maim_damage.CalculateSpellDamageTooltip=0` |
| `troll_warlord_switch_stance` | `bonus_range=350`; `base_attack_time=1.4`; `armor_per_interval=1.0`; `attack_speed_interval=30`; `armor_bonus_tooltip.dynamic_value=true` |
| `troll_warlord_innate_masterful` | `bonus_range_pct=15` |
| `troll_warlord_whirling_axes_ranged` | `axe_width.value=100`; `axe_width.affected_by_aoe_increase=1`; `axe_speed.value=1500.0`; `axe_range.value=950.0`; `axe_damage.value=60 80 100 120`; `axe_damage.special_bonus_unique_troll_warlord_3=+160`; `axe_slow_duration.value=2.5 3 3.5 4`; `axe_slow_duration.special_bonus_unique_troll_warlord_whirling_axes_debuff_duration=+2.5`; `movement_speed=40`; `axe_spread=25`; `axe_count=5`; `AbilityCooldown.value=9`; `AbilityCooldown.special_bonus_scepter=-5`; `AbilityManacost.value=50`; `AbilityManacost.special_bonus_scepter=-30`; `pierces_magic_immunity.special_bonus_unique_troll_warlord_6=+1` |
| `troll_warlord_whirling_axes_melee` | `damage.value=75 120 165 210`; `damage.special_bonus_unique_troll_warlord_3=+160`; `hit_radius.value=100`; `hit_radius.affected_by_aoe_increase=1`; `max_range.value=450.0`; `max_range.affected_by_aoe_increase=1`; `axe_movement_speed=1250`; `blind_duration.value=5`; `blind_duration.special_bonus_unique_troll_warlord_whirling_axes_debuff_duration=+2.5`; `blind_pct=60`; `whirl_duration=3.0`; `AbilityCooldown.value=9`; `AbilityCooldown.special_bonus_scepter=-5`; `AbilityManacost.value=50`; `AbilityManacost.special_bonus_scepter=-25`; `pierces_magic_immunity.value=0`; `pierces_magic_immunity.special_bonus_unique_troll_warlord_6=+1` |
| `troll_warlord_scepter` | `range.value=1200`; `duration.value=3` |
| `troll_warlord_fervor` | `attack_speed.value=15 20 25 30`; `attack_speed.special_bonus_unique_troll_warlord_5=+4`; `max_stacks.value=10`; `stack_limit_during_battle_trance.value=0`; `stack_limit_during_battle_trance.special_bonus_facet_troll_warlord_bad_influence=+12`; `extra_attack_chance_per_stack.special_bonus_shard=3`; `base_chance.special_bonus_shard=16`; `armor_per_stack.special_bonus_facet_troll_warlord_insensitive=+1.0`; `range_buffer.special_bonus_shard==175` |
| `dark_troll_warlord_ensnare` | `duration.value=1.75`; `net_speed.value=1500`; `neutral_chance_to_cast=50`; `neutral_cast_attempt_cooldown=8` |
| `dark_troll_warlord_raise_dead` | `duration=35.0`; `skeletons_created=3`; `skeletons_health=250 275 300 375`; `skeletons_damage=12 15 18 21`; `neutral_chance_to_cast=100`; `neutral_cast_attempt_cooldown=8` |

Declared hero slots (READ): `Ability1: troll_warlord_switch_stance`, `Ability2: troll_warlord_whirling_axes_ranged`, `Ability3: troll_warlord_whirling_axes_melee`, `Ability4: troll_warlord_fervor`, `Ability5: troll_warlord_berserkers_rage`, `Ability6: troll_warlord_battle_trance`.

Facets (READ): `troll_warlord_insensitive` (deprecated), `troll_warlord_bad_influence` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `troll_warlord_switch_stance` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_TOGGLE \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE \| DOTA_ABILITY_BEHAVIOR_IGNORE_SILENCE \| DOTA_ABILITY_BEHAVIOR_IGNORE_INVISIBLE; AbilityCastPoint=0.2; MaxLevel=1; Innate=1` |
| `troll_warlord_whirling_axes_ranged` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.2 0.2 0.2 0.2; AbilityCastRange=950; HasScepterUpgrade=1` |
| `troll_warlord_whirling_axes_melee` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.0; HasScepterUpgrade=1` |
| `troll_warlord_fervor` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellDispellableType=SPELL_DISPELLABLE_NO; HasShardUpgrade=1` |
| `troll_warlord_berserkers_rage` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; AbilityUnitDamageType=DAMAGE_TYPE_PHYSICAL; MaxLevel=4` |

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

RAN `skills_battle_trance_prevents_death_only_during_the_buff`: Battle Trance prevents death from the staged lethal pure hit during its buff; the same staged hit kills after the buff expires.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 5/5 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Start | Apply the basic debuff dispel and grant the listed attack speed, movement speed, status resistance and lifesteal for trance_duration. Establish the nonlethal health floor for the active state. |
| Target loop | Choose the closest eligible enemy within range, preferring heroes over non-heroes. Force attacks on that target; keep the target revealed to the caster’s team according to the vision rule. Reconsider target eligibility when the target dies, hides or leaves reach. |
| Control | Ordinary move/retarget commands do not replace the trance’s attack control. Troll may still use the abilities/items the current kit permits. Unslowability applies while attacking, not as an unconditional permanent movement rule. |
| Damage/end | Ordinary incoming damage cannot kill Troll during the buff. Culling Blade is an execution exception. Expiry removes the trance-owned control and its floor; a later lethal hit kills normally. |
| Dispels/boundaries | A strong positive-buff dispel does not remove the ultimate. Target switching, invisibility/true-sight immunity, invulnerable targets, lifesteal reductions, ally attack-speed sharing and complete talent/Scepter changes remain individually UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_battle_trance_survives_a_strong_buff_dispel` | RAN: A strong positive-buff dispel does not remove Battle Trance. 1/1 recorded assertions pass; `scratch/extras-1-dota.json`. |

## Verified target-lock status discrepancy

RAN `skills_dotaoss_bug_battle_trance_does_not_phase_without_an_eligible_target`: the nearby enemy is invulnerable, Battle Trance is active, and Troll’s phased flag stays false in Dota. Both live assertions pass (`scratch/admission-minimal-dota.json`); DotaOSS fails the phased assertion (`scratch/admission-minimal-dotaoss-red.log`). Root READ: `crates/dotaoss_server/src/game/systems/troll_warlord.rs:608` initially supplies `PHASED` and line 744 retains it when no eligible target is locked. Valid-target phasing and its exact transition boundaries remain separately UNVERIFIED.
