# Spirit Bear — Dota 7.42a / build 6997

Ability key: `lone_druid_spirit_bear`. Source READ: `scripts/npc/heroes/npc_dota_hero_lone_druid.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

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

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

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

Active kit slots (READ): `Ability1: lone_druid_entangle`, `Ability2: lone_druid_spirit_link`, `Ability3: lone_druid_savage_roar`, `Ability4: lone_druid_spirit_bear`, `Ability5: generic_hidden`, `Ability6: lone_druid_true_form`, `Ability9: generic_hidden`.

Facets (READ): `lone_druid_bear_with_me`, `lone_druid_unbearable`, `lone_druid_bear_necessities`, `lone_druid_lone_druid` (deprecated).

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
