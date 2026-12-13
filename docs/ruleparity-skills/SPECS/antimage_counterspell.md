# Counterspell — Dota 7.42a / build 6997

Ability key: `antimage_counterspell`. Source READ: `scripts/npc/heroes/npc_dota_hero_antimage.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_NO_TARGET  /  DOTA_ABILITY_BEHAVIOR_IMMEDIATE` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_YES` |
| `FightRecapLevel` | `1` |
| `IsBreakable` | `1` |
| `HasShardUpgrade` | `1` |
| `AbilityCastRange` | `0` |
| `AbilityCastPoint` | `0 0 0 0` |
| `AbilityManaCost` | `50` |
| `AbilityValues.magic_resistance.value` | `14 21 28 35` |
| `AbilityValues.magic_resistance.special_bonus_unique_antimage_4` | `+10` |
| `AbilityValues.magic_resistance.display_type` | `kBuffPercentage` |
| `AbilityValues.duration` | `1.3` |
| `AbilityValues.duration_illusion` | `4` |
| `AbilityValues.outgoing_damage` | `0` |
| `AbilityValues.incoming_damage` | `100` |
| `AbilityValues.does_reflect.value` | `1` |
| `AbilityValues.reflected_spell_amp.value` | `0` |
| `AbilityValues.reflected_spell_amp.display_type` | `kBuffPercentage` |
| `AbilityValues.AbilityCooldown.value` | `15 11 7 3` |
| `AbilityValues.heal_pct.value` | `0` |
| `AbilityValues.reflected_debuff_duration_pct.value` | `0` |
| `AbilityValues.reflected_debuff_duration_pct.special_bonus_unique_antimage_counterspell_reflect_duration` | `+25` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `antimage_mana_break` | `percent_damage_per_burn.value=65`; `percent_damage_per_burn.special_bonus_unique_antimage_mana_break_damage=+10`; `percent_damage_per_burn.display_type=kDebuffPercentage`; `mana_per_hit.value=25 30 35 40`; `mana_per_hit_pct.value=1.8 2.7 3.6 4.5`; `mana_per_hit_pct.special_bonus_scepter=+1.5`; `mana_per_hit_pct.display_type=kManaPercentage`; `illusion_percentage=25`; `empowered_max_burn_pct.value=0.0`; `empowered_max_burn_pct.special_bonus_scepter=+20.0`; `empowered_mana_break_debuff_duration.value=0`; `empowered_mana_break_debuff_duration.special_bonus_scepter=+6.0` |
| `antimage_persectur` | `move_slow_min.value=12`; `move_slow_min.hero_levelup=+0.5`; `move_slow_min.special_bonus_unique_antimage_5=+9`; `move_slow_max.value=24`; `move_slow_max.hero_levelup=+1`; `move_slow_max.special_bonus_unique_antimage_5=+18`; `mana_threshold=60`; `slow_duration=0.75`; `zero_tooltip=0` |
| `antimage_blink` | `AbilityCooldown.value=10.5 9 7.5 6`; `AbilityCooldown.special_bonus_unique_antimage=-1`; `AbilityCastRange.value=875 950 1025 1100`; `AbilityCastRange.special_bonus_unique_antimage_3=+125`; `min_blink_range=200`; `empowered_mana_break_duration.value=0`; `empowered_mana_break_duration.special_bonus_scepter=+5.0`; `empowered_max_burn_pct_tooltip.value=0.0`; `empowered_max_burn_pct_tooltip.special_bonus_scepter=+20.0`; `empowered_mana_break_debuff_duration_tooltip.value=0`; `empowered_mana_break_debuff_duration_tooltip.special_bonus_scepter=+6.0` |
| `antimage_spell_shield` | `spell_shield_resistance=20 30 40 50`; `scepter_cooldown=12` |
| `antimage_counterspell_ally` | `AbilityCooldown.value=3`; `duration=1.2`; `duration_illusion=4`; `outgoing_damage=-25`; `incoming_damage=100`; `does_reflect.value=1`; `reflected_spell_amp.value=0` |
| `antimage_mana_void` | `AbilityCooldown.value=100 85 70`; `AbilityCooldown.special_bonus_unique_antimage_2=-50`; `mana_void_damage_per_mana.value=1.0`; `mana_void_ministun.value=0.3`; `mana_void_ministun.special_bonus_unique_antimage_8=+0.8`; `mana_void_aoe_radius.value=400 450 500`; `mana_void_aoe_radius.affected_by_aoe_increase=1`; `thirst_enabled.value=0`; `thirst_range.value=0`; `thirst_range.affected_by_aoe_increase=1`; `threshold_pct.value=0`; `min_bonus_pct.value=0`; `max_bonus_pct.value=0`; `bonus_attack_damage.value=0`; `bonus_attack_damage.CalculateSpellDamageTooltip=0`; `bonus_attack_damage.DamageTypeTooltip=DAMAGE_TYPE_PHYSICAL`; `linger_duration.value=0` |
| `antimage_mana_overload` | `duration=7`; `outgoing_damage=-25`; `incoming_damage=100` |
| `antimage_mana_thirst` | `thirst_range.value=2000`; `thirst_range.affected_by_aoe_increase=1`; `threshold_pct.value=15`; `min_bonus_pct.value=60`; `max_bonus_pct.value=15`; `bonus_attack_damage.hero_levelup=+3`; `bonus_attack_damage.CalculateSpellDamageTooltip=0`; `bonus_attack_damage.DamageTypeTooltip=DAMAGE_TYPE_PHYSICAL`; `linger_duration.value=4.0` |

Declared hero slots (READ): `Ability1: antimage_mana_break`, `Ability2: antimage_blink`, `Ability3: antimage_counterspell`, `Ability4: generic_hidden`, `Ability5: antimage_persectur`, `Ability6: antimage_mana_void`.

Facets (READ): `antimage_magebanes_mirror` (deprecated), `antimage_mana_thirst` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `antimage_mana_break` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_PHYSICAL; HasScepterUpgrade=1` |
| `antimage_blink` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES \| DOTA_ABILITY_BEHAVIOR_OVERSHOOT; AbilityCastPoint=0.4 0.4 0.4 0.4; AbilityManaCost=60 55 50 45; HasScepterUpgrade=1` |
| `antimage_persectur` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; MaxLevel=1; Innate=1` |
| `antimage_mana_void` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_AOE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; AbilityType=ABILITY_TYPE_ULTIMATE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.3 0.3 0.3 0.3; AbilityCastRange=600; AbilityManaCost=100 150 200` |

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

RAN `skills_counterspell_reflects_fireblast_without_stunning_antimage`: Counterspell reflects Fireblast: Anti-Mage is unstunned and the original caster is stunned after impact.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 2/2 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Commit | No target and no cast point. Spend AbilityManaCost, start the rank cooldown, and attach the active reflection shell for duration. The passive magic-resistance component remains distinct from this timed shell. |
| During | For each eligible hostile unit-targeted spell, block its original effect and resolve an eligible reflection against its caster. Reflection eligibility and spell-block eligibility are separate decisions; an unreflectable spell can still be blocked. |
| End | Expiry or a permitted buff dispel removes the shell. Break disables the passive resistance, rather than cancelling an already active spell merely because the passive broke. |
| Shard | Each eligible reflected targeted spell creates an Anti-Mage fragment beside that spell’s caster. The fragment attacks that caster; lifetime is duration_illusion, outgoing multiplier is 100 + outgoing_damage percent, and incoming multiplier is 100 + incoming_damage percent. |
| Interactions | Reflection ownership must be tracked separately from original-cast side effects. In particular, the pre-existing Finger of Death / Finger Punch ownership discrepancy is outside this hunt. Item spells, tracking-projectile impact timing, caster death between cast and impact, multiple simultaneous shells and illusion caps remain individually UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_counterspell_is_dispellable_as_its_data_defines` | RAN: A strong positive-buff dispel removes the active Counterspell shell; this build’s data marks it dispellable. 2/2 recorded assertions pass; `scratch/extras-2-dota.json`. |
| `skills_extra_counterspell_shard_illusion_attacks_and_expires` | RAN: The reflected spell produces Shard illusion attacks on its original caster, and those attacks cease after the finite fragment lifetime. 2/2 recorded assertions pass; `scratch/extras-2-dota.json`. |
| `skills_extra_counterspell_blocks_spell_steal_without_reflecting_it` | RAN: Counterspell blocks Spell Steal without reflecting the previously cast Fade Bolt back onto Rubick’s kit. 3/3 recorded assertions pass; `scratch/extras-2-dota.json`. |
