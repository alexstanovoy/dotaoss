# Spirit Bear — Dota 7.42a / build 6997

Ability key: `lone_druid_spirit_bear`. Source READ: `scripts/npc/heroes/npc_dota_hero_lone_druid.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_NO_TARGET` |
| `DisplayAdditionalHeroes` | `1` |
| `Innate` | `1` |
| `MaxLevel` | `1` |
| `AbilityCastPoint` | `0.5` |
| `AbilityManaCost` | `100` |
| `AbilityValues.AbilityCooldown.value` | `120.0` |
| `AbilityValues.bear_attack_leash_range_tooltip.dynamic_value` | `true` |
| `AbilityValues.bear_hp` | `1500` |
| `AbilityValues.bear_regen_tooltip` | `1.5` |
| `AbilityValues.bear_bat.value` | `1.5` |
| `AbilityValues.bear_armor.value` | `-1` |
| `AbilityValues.bear_armor.show_absolute_values` | `0` |
| `AbilityValues.backlash_damage.value` | `20.0` |
| `AbilityValues.bear_movespeed.value` | `310` |
| `AbilityValues.bear_magic_resistance.value` | `25` |
| `AbilityValues.bonus_bear_hp.value` | `0` |
| `AbilityValues.bonus_bear_armor.value` | `0` |
| `AbilityValues.damage_gain_per_druid_level` | `0` |
| `AbilityValues.hp_gain_per_druid_level` | `0` |
| `AbilityValues.scepter_gained_cooldown` | `6` |
| `AbilityValues.bear_attack_leash_range.value` | `1100` |
| `AbilityValues.strength_gain_tooltip` | `4.5` |
| `AbilityValues.agility_gain_tooltip` | `4.5` |
| `AbilityValues.intelligence_gain_tooltip` | `0.5` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `lone_druid_gift_bearer` | `reroll=1` |
| `lone_druid_bear_necessities` | `item_slots=3`; `bonus_stat_percent=45 55 65 75` |
| `lone_druid_rabid` | `bonus_attack_speed.value=20 30 40 50`; `bonus_move_speed=10 15 20 25`; `rabid_duration=25` |
| `lone_druid_spirit_link` | `bonus_movement_speed_druid.value=15 30 45 60`; `bonus_movement_speed_bear.value=20 40 60 80`; `lifesteal_percent.value=15 30 45 60`; `creep_lifesteal_penalty=40`; `lifesteal_both_ways=1`; `duration=20`; `active_bonus=35`; `AbilityCooldown.value=0`; `AbilityManaCost.value=0` |
| `lone_druid_spirit_bear_spirit_link` | `bonus_movement_speed_druid.value=15 30 45 60`; `bonus_movement_speed_bear.value=20 40 60 80`; `lifesteal_percent.value=15 30 45 60`; `creep_lifesteal_penalty=40`; `lifesteal_both_ways=1`; `duration=20`; `active_bonus=35`; `AbilityCooldown.value=0`; `AbilityManaCost.value=0` |
| `lone_druid_savage_roar` | `radius.value=350`; `radius.special_bonus_unique_lone_druid_savage_roar_aoe=+125`; `radius.affected_by_aoe_increase=1`; `bonus_speed=20`; `duration=1.1 1.4 1.7 2.0`; `only_affects_player_units=1`; `shard_radius.special_bonus_shard=700`; `shard_radius.affected_by_aoe_increase=1`; `shard_movement_speed_pct.special_bonus_shard=10`; `shard_attack_speed.special_bonus_shard=40`; `shard_duration.special_bonus_shard=4.0`; `AbilityCooldown.value=29 26 23 20`; `AbilityCooldown.special_bonus_unique_lone_druid_4=-4` |
| `lone_druid_savage_roar_bear` | `radius.value=375`; `radius.affected_by_aoe_increase=1`; `radius.special_bonus_unique_lone_druid_savage_roar_aoe=+150`; `bonus_speed=20`; `duration=1.1 1.4 1.7 2.0`; `only_affects_player_units=1` |
| `lone_druid_true_form` | `bonus_armor.value=10 15 20`; `bonus_hp.value=500 1000 1500`; `bonus_hp.special_bonus_facet_lone_druid_unbearable=-100%`; `bonus_attack_damage.value=50 90 130`; `bonus_attack_damage.CalculateSpellDamageTooltip=0`; `bonus_attack_damage.DamageTypeTooltip=DAMAGE_TYPE_PHYSICAL`; `attack_speed_pct.special_bonus_facet_lone_druid_unbearable=+15`; `duration.value=25`; `duration.special_bonus_unique_lone_druid_2=+5`; `transformation_time=1.933`; `AbilityCooldown.value=60 55 50`; `transform_bear.value=0`; `transform_bear.special_bonus_facet_lone_druid_unbearable=1`; `bonus_slow_resistance.value=0`; `bonus_slow_resistance.special_bonus_unique_lone_druid_8=+70` |
| `lone_druid_true_form_druid` | `transformation_time.value=1.933` |
| `lone_druid_true_form_battle_cry` | `bonus_damage.value=70 100 130`; `bonus_armor.value=10 15 20`; `cry_duration.value=5`; `range.value=1000` |
| `lone_druid_spirit_bear_return` | `AbilityChannelTime.value=3.0`; `AbilityChannelTime.special_bonus_unique_lone_druid_spirit_bear_return_cd=-0.5`; `AbilityCooldown.value=30.0`; `AbilityCooldown.special_bonus_unique_lone_druid_spirit_bear_return_cd==0.2`; `channel_tooltip.value=3`; `channel_tooltip.special_bonus_unique_lone_druid_spirit_bear_return_cd=-1.0` |
| `lone_druid_spirit_bear_summon_druid` | `AbilityCooldown.value=120.0`; `summon_health_pct.value=100`; `summon_mana_pct.value=100`; `summon_lockout.value=0.5`; `bonus_attack_leash_range.value=200`; `attack_leash_range_tooltip.value=1300` |
| `lone_druid_spirit_bear_entangle` | `entangle_duration.value=1.2 1.6 2.0 2.4`; `entangle_duration.special_bonus_unique_lone_druid_entangle_duration=+0.6`; `damage.value=90`; `damage.special_bonus_unique_lone_druid_1=+20`; `spirit_bear_counters_applied_tooltip=1`; `counter_duration=7 8 9 10`; `hits_required.value=5` |
| `lone_druid_entangle` | `AbilityCooldown.value=20 19 18 17`; `active_radius.value=350`; `active_radius.affected_by_aoe_increase=1`; `active_radius.special_bonus_scepter=+100`; `counter_duration=7 8 9 10`; `lone_druid_counters_applied_tooltip=1`; `hits_required.value=5`; `hits_incremented_on_active.value=2`; `lone_druid_buff_duration.value=10`; `nostack_protection.value=1`; `nostack_protection.special_bonus_scepter==0`; `root_heroes_on_cast.value=0`; `root_heroes_on_cast.special_bonus_scepter=1`; `entangle_duration.value=1.2 1.6 2.0 2.4`; `entangle_duration.special_bonus_unique_lone_druid_entangle_duration=+0.6`; `damage.value=90`; `damage.special_bonus_unique_lone_druid_1=+20` |
| `lone_druid_spirit_bear_defender` | `damage_share.value=30` |
| `lone_druid_spirit_bear_fetch` | `duration=2.5`; `drag_distance=200`; `break_distance=425`; `damage=300`; `self_slow=0`; `AbilityCooldown=30`; `tick_rate=0.5` |
| `lone_druid_spirit_bear_demolish` | `bonus_building_damage.value=20`; `bonus_building_damage.special_bonus_unique_lone_druid_spirit_bear_demolish=+15`; `bonus_damage_against_entangled.special_bonus_unique_lone_druid_spirit_bear_damage_against_entangled=15` |

Declared hero slots (READ): `Ability1: lone_druid_entangle`, `Ability2: lone_druid_spirit_link`, `Ability3: lone_druid_savage_roar`, `Ability4: lone_druid_spirit_bear`, `Ability5: generic_hidden`, `Ability6: lone_druid_true_form`, `Ability9: generic_hidden`.

Facets (READ): `lone_druid_bear_with_me`, `lone_druid_unbearable`, `lone_druid_bear_necessities`, `lone_druid_lone_druid` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `lone_druid_entangle` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_AOE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.3; AbilityCastRange=700; AbilityManaCost=60; HasScepterUpgrade=1` |
| `lone_druid_spirit_link` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE` |
| `lone_druid_savage_roar` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityCastPoint=0.1; AbilityManaCost=50; HasShardUpgrade=1` |
| `lone_druid_true_form` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET; AbilityType=ABILITY_TYPE_ULTIMATE; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityCastPoint=0 0 0; AbilityManaCost=80` |
| `lone_druid_spirit_bear_spirit_link` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE` |
| `lone_druid_spirit_bear_return` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES \| DOTA_ABILITY_BEHAVIOR_CHANNELLED; AbilityCastPoint=0; AbilityManaCost=0; MaxLevel=1` |
| `lone_druid_spirit_bear_summon_druid` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET; AbilityCastPoint=0.5; AbilityManaCost=100; MaxLevel=1` |
| `lone_druid_spirit_bear_entangle` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL` |
| `lone_druid_spirit_bear_defender` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE` |
| `lone_druid_spirit_bear_fetch` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_RUNE_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY \| DOTA_UNIT_TARGET_TEAM_FRIENDLY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC \| DOTA_UNIT_TARGET_CUSTOM; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.2 0.2 0.2 0.2; AbilityCastRange=200; AbilityManaCost=75; MaxLevel=1` |
| `lone_druid_spirit_bear_demolish` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=1; Innate=1` |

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

RAN `skills_spirit_bear_starts_with_1500_health_and_310_speed`: The level-one Spirit Bear has 1500 maximum HP, 300 maximum mana and 310 movement speed. All three are recorded assertions against the actual summoned bear.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 3/3 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Summon | The innate is a no-target summon with the listed cast point/cost/cooldown. Summon the bear beside Lone Druid. Resummoning a living bear relocates and fills its pools; recreating a dead bear preserves the retained inventory/state that the rule carries through death. |
| Body | Use bear_hp, bear_bat, bear_armor, bear_movespeed and bear_magic_resistance. The bear starts without base attributes and gains the listed Strength/Agility/Intelligence per druid level. It is a creep hero with its own inventory and talents, not an illusion or a second independent player. |
| Link/leash | The bear tracks the druid’s level and gets Spirit Link/Entangling Claws/Savage Roar behavior from the corresponding learned kit. Beyond bear_attack_leash_range it cannot attack. Its death deals backlash_damage percent of the druid’s max health. |
| Return | Return channels for its listed time, then relocates to the druid. Root/interrupt/death boundaries must cancel or invalidate the correct channel without refilling pools as resummon would. |
| Inventory | Carry normal eligible combat items. Copy the druid’s neutral item with an independent cooldown. Bear-specific talents and upgrades belong to the bear. Moving Scepter between the pair starts scepter_gained_cooldown unless the shop exception applies. |
| Scepter rescue | With a ready Scepter on the nearby living bear, a fatal hit stores Lone Druid’s spirit rather than awarding a normal death. Drop Rapier/Gem on going down. After summon_lockout the bear may restore the druid with summon_health_pct/summon_mana_pct; killing the storing bear kills the druid too. |
| Stored state | The saved body remains alive and protected, but the stored spirit is not conventionally stunned. Do not infer its complete status mask from another banish effect. Other stored-body flags, exact ability/item permissions, shared cooldowns, neutral inheritance and full bounty/XP treatment still need individual verification. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_bear_receives_a_scepter_and_starts_its_six_second_cooldown` | RAN: A real item transfer to the nearby bear starts the Scepter cooldown; it later becomes ready. 3/3 recorded assertions pass; `scratch/bear-3-dota.json`. |
| `skills_bear_stored_spirit_is_invulnerable` | RAN: A ready bear Scepter saves the druid from fatal Brain Sap; the stored body remains alive and invulnerable. 2/2 recorded assertions pass; `scratch/bear-3-dota.json`. |

## Verified discrepancy

RAN `skills_dotaoss_bug_spirit_bear_does_not_stun_the_stored_druid`: the saved druid is alive with stunned=false in Dota (2/2 assertions pass, `scratch/stored-1-dota.json`), while DotaOSS fails at stunned=true (`scratch/stored-1-dotaoss-red.log`). Root READ: `crates/dotaoss_server/src/game/systems/lone_druid.rs:269` explicitly adds STUNNED to the stored-spirit modifier.

UNVERIFIED leash execution: a dedicated beyond-1100 / return-near probe could not establish the positive control because the live fixture’s bear stayed disarmed. No gameplay bug is accepted from this probe; see the report’s fixture limits.
