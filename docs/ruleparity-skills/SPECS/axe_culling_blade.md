# Culling Blade — Dota 7.42a / build 6997

Ability key: `axe_culling_blade`. Source READ: `scripts/npc/heroes/npc_dota_hero_axe.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_ENEMY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO  /  DOTA_UNIT_TARGET_BASIC` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `AbilityUnitDamageType` | `DAMAGE_TYPE_PURE` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_YES` |
| `TooltipSummaryProperties` | `damage;armor_per_stack;#DOTA_Tooltip_ability_axe_culling_blade___buff` |
| `FightRecapLevel` | `2` |
| `AbilityCastPoint` | `0.3` |
| `AbilityCooldown` | `80 75 70` |
| `AbilityManaCost` | `100 125 150` |
| `AbilityCastRange` | `175` |
| `AbilityValues.damage.value` | `275 375 475` |
| `AbilityValues.damage.special_bonus_unique_axe_5` | `+150` |
| `AbilityValues.speed_bonus.value` | `25` |
| `AbilityValues.speed_bonus.display_type` | `kBuffPercentage` |
| `AbilityValues.armor_bonus` | `10 15 20` |
| `AbilityValues.speed_duration.value` | `6` |
| `AbilityValues.speed_duration.special_bonus_unique_axe_culling_blade_speed_duration` | `+3` |
| `AbilityValues.speed_aoe.value` | `900` |
| `AbilityValues.speed_aoe.affected_by_aoe_increase` | `1` |
| `AbilityValues.charge_speed` | `1200` |
| `AbilityValues.armor_per_stack.value` | `1 1.5 2` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `axe_berserkers_call` | `radius.value=315`; `radius.special_bonus_unique_axe_2=+70`; `radius.affected_by_aoe_increase=1`; `bonus_armor.value=12 13 14 15`; `bonus_armor.special_bonus_unique_axe_7=+10`; `duration.value=2.1 2.4 2.7 3.0`; `applies_battle_hunger.special_bonus_shard=+1`; `bonus_attack_speed.value=0` |
| `axe_battle_hunger` | `duration.value=12.0`; `slow.value=16 19 22 25`; `slow.display_type=kDebuffPercentage`; `damage_per_second.value=12 16 20 24`; `damage_per_second.special_bonus_unique_axe=+8`; `damage_per_second.CalculateSpellDamageTooltip=1`; `speed_bonus.value=0`; `speed_bonus.special_bonus_unique_axe_8=+8`; `should_stack.special_bonus_shard=1` |
| `axe_counter_helix` | `damage.value=100 120 140 160`; `damage.special_bonus_unique_axe_4=+40`; `radius.value=275`; `radius.affected_by_aoe_increase=1`; `trigger_attacks.value=7 6 5 4`; `AbilityCooldown.value=0.3`; `AbilityCooldown.special_bonus_scepter=-0.3`; `debuff_duration.special_bonus_scepter=+7.0`; `damage_reduction.special_bonus_scepter=+12`; `damage_reduction.display_type=kDebuffPercentage`; `max_stacks.special_bonus_scepter=+5`; `attacks_increase_counter.special_bonus_scepter=1`; `helix_lifesteal.value=0`; `helix_lifesteal.special_bonus_unique_axe_helix_lifesteal=+30` |
| `axe_one_man_army` | `armor_pct_as_strength=50`; `current_max_str_bonus.dynamic_value=true`; `radius=700`; `bonus_linger_duration=3` |

Declared hero slots (READ): `Ability1: axe_berserkers_call`, `Ability2: axe_battle_hunger`, `Ability3: axe_counter_helix`, `Ability4: generic_hidden`, `Ability5: generic_hidden`, `Ability6: axe_culling_blade`, `Ability7: axe_one_man_army`.

Facets (READ): `axe_one_man_army` (deprecated), `axe_call_out` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `axe_berserkers_call` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_MOVEMENT; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityCastPoint=0.3; AbilityCooldown=18 16 14 12; AbilityManaCost=90 100 110 120; HasShardUpgrade=1` |
| `axe_battle_hunger` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_PURE; AbilityCastPoint=0.3 0.3 0.3 0.3; AbilityCastRange=600 700 800 900; AbilityCooldown=20 15 10 5; AbilityManaCost=50 60 70 80; HasShardUpgrade=1` |
| `axe_counter_helix` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; AbilityUnitDamageType=DAMAGE_TYPE_PURE; HasScepterUpgrade=1` |
| `axe_one_man_army` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_HIDDEN; SpellDispellableType=SPELL_DISPELLABLE_NO; MaxLevel=1; Innate=1` |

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

RAN `skills_culling_blade_executes_through_borrowed_time`: Culling Blade executes a 100-HP Abaddon through active Borrowed Time and immediately resets its own cooldown on that hero kill.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 2/2 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission | Use the targeted enemy hero/basic-unit order at AbilityCastRange and AbilityCastPoint. This rule pierces enemy debuff immunity; it does not make invulnerable/out-of-game targets universally legal. |
| Resolve | Compare current health to damage at the carried rank, including the listed talent. At or below the execution threshold, remove the target’s life through the execution path; above it, deal the listed pure damage through the normal damage pipeline. |
| Execution | Execution defeats ordinary death-prevention states such as Borrowed Time and Battle Trance. Shallow Grave and False Promise are further specified interactions, not reasons to turn execution into ordinary delayed damage. |
| Hero reward | On a qualifying hero execution, reset Culling Blade’s cooldown, grant the nearby allied movement/armor buff for speed_duration, and add the appropriate permanent armor_per_stack reward. |
| Exceptions | Illusion kills, Meepo linked deaths, Tempest Double bounties, Spirit Bear, reincarnation/Aegis, Linken’s/reflection ordering, exact threshold rounding and non-hero executions require their own reward/legality cases. Do not award a normal hero reward merely because a unit looks like a hero. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_culling_blade_executes_through_battle_trance` | RAN: Execution kills a low-health Troll through Battle Trance’s ordinary lethal-damage floor. 1/1 recorded assertions pass; `scratch/extras-1-dota.json`. |

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_culling_blade_executes_through_false_promise` | RAN both engines: A 100-HP enemy dies through active False Promise and Culling Blade’s cooldown resets to exactly zero. Live 3/3 assertions pass; `scratch/exact-zero-dota.json`. |
