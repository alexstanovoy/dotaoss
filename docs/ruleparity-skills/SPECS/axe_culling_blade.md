# Culling Blade — Dota 7.42a / build 6997

Ability key: `axe_culling_blade`. Source READ: `scripts/npc/heroes/npc_dota_hero_axe.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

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

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `axe_berserkers_call` | `radius.value=315`; `radius.special_bonus_unique_axe_2=+70`; `radius.affected_by_aoe_increase=1`; `bonus_armor.value=12 13 14 15`; `bonus_armor.special_bonus_unique_axe_7=+10`; `duration.value=2.1 2.4 2.7 3.0`; `applies_battle_hunger.special_bonus_shard=+1`; `bonus_attack_speed.value=0` |
| `axe_battle_hunger` | `duration.value=12.0`; `slow.value=16 19 22 25`; `slow.display_type=kDebuffPercentage`; `damage_per_second.value=12 16 20 24`; `damage_per_second.special_bonus_unique_axe=+8`; `damage_per_second.CalculateSpellDamageTooltip=1`; `speed_bonus.value=0`; `speed_bonus.special_bonus_unique_axe_8=+8`; `should_stack.special_bonus_shard=1` |
| `axe_counter_helix` | `damage.value=100 120 140 160`; `damage.special_bonus_unique_axe_4=+40`; `radius.value=275`; `radius.affected_by_aoe_increase=1`; `trigger_attacks.value=7 6 5 4`; `AbilityCooldown.value=0.3`; `AbilityCooldown.special_bonus_scepter=-0.3`; `debuff_duration.special_bonus_scepter=+7.0`; `damage_reduction.special_bonus_scepter=+12`; `damage_reduction.display_type=kDebuffPercentage`; `max_stacks.special_bonus_scepter=+5`; `attacks_increase_counter.special_bonus_scepter=1`; `helix_lifesteal.value=0`; `helix_lifesteal.special_bonus_unique_axe_helix_lifesteal=+30` |
| `axe_one_man_army` | `armor_pct_as_strength=50`; `current_max_str_bonus.dynamic_value=true`; `radius=700`; `bonus_linger_duration=3` |

Active kit slots (READ): `Ability1: axe_berserkers_call`, `Ability2: axe_battle_hunger`, `Ability3: axe_counter_helix`, `Ability4: generic_hidden`, `Ability5: generic_hidden`, `Ability6: axe_culling_blade`, `Ability7: axe_one_man_army`.

Facets (READ): `axe_one_man_army` (deprecated), `axe_call_out` (deprecated).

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
