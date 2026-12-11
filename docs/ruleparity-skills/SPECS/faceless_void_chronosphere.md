# Chronosphere — Dota 7.42a / build 6997

Ability key: `faceless_void_chronosphere`. Source READ: `scripts/npc/heroes/npc_dota_hero_faceless_void.txt` in the installed build’s `pak01_dir.vpk`.

Status: READ data; runtime rules and interaction matrix await scenario verification. Unverified statements below are explicitly labelled.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_AOE  /  DOTA_ABILITY_BEHAVIOR_POINT` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `2` |
| `AbilityCastRange` | `500` |
| `AbilityCastPoint` | `0.35 0.35 0.35` |
| `AbilityCooldown` | `155 145 135` |
| `AbilityManaCost` | `125 200 275` |
| `AbilityModifierSupportBonus` | `50` |
| `AbilityValues.radius.value` | `500` |
| `AbilityValues.radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.radius.special_bonus_unique_faceless_void_2` | `+125` |
| `AbilityValues.duration.value` | `3.75 4.25 4.75` |
| `AbilityValues.vision_radius.value` | `475` |
| `AbilityValues.vision_radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.bonus_attack_speed.value` | `0` |
| `AbilityValues.bonus_attack_speed.special_bonus_unique_faceless_void` | `+80` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the slot list below is authoritative for the kit. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `faceless_void_time_walk` | `speed=3000`; `range.value=650 700 750 800`; `range.special_bonus_unique_faceless_void_8=+125`; `AbilityCooldown.value=21 16 11 6`; `AbilityCooldown.special_bonus_unique_faceless_void_5=-1.0`; `backtrack_duration.value=2.0`; `backtrack_duration.special_bonus_unique_faceless_void_7=+0.5`; `backtrack_time_walk_duration.value=0`; `backtrack_time_walk_duration.special_bonus_facet_faceless_void_temporal_impunity=+1`; `dodge_chance_pct=100`; `radius.special_bonus_scepter=+325`; `radius.affected_by_aoe_increase=1` |
| `faceless_void_distortion_field` | `attack_projectile_slow=40`; `slow_distance_max.value=500`; `slow_distance_max.affected_by_aoe_increase=1`; `friendly_hero_distance=1200` |
| `faceless_void_backtrack` | `dodge_chance_pct=20` |
| `faceless_void_time_walk_reverse` | `buff_duration=3000`; `speed=3000` |
| `faceless_void_time_lock` | `duration=0.5`; `duration_creep=0.5`; `chance_pct=12 16 20 24`; `bonus_damage.value=18 22 26 30`; `bonus_damage.special_bonus_unique_faceless_void_3=+35`; `delay=0.4` |
| `faceless_void_time_dilation` | `radius.value=700`; `radius.affected_by_aoe_increase=1`; `duration=6 7 8 9`; `slow.value=4 5 6 7`; `slow.special_bonus_shard=+5`; `attack_slow.value=4 5 6 7`; `attack_slow.special_bonus_shard=+13`; `cooldown_percentage=30 40 50 60`; `base_damage=0`; `damage_per_stack.value=9 10 11 12`; `damage_per_stack.special_bonus_unique_faceless_void_6=+6`; `self_movespeed_tooltip.value=0`; `self_movespeed_tooltip.special_bonus_shard==9 =10 =11 =12`; `self_attackspeed_tooltip.value=0`; `self_attackspeed_tooltip.special_bonus_shard==17 =18 =19 =20`; `self_buff.special_bonus_shard=+1` |
| `faceless_void_time_zone` | `radius.value=350`; `radius.affected_by_aoe_increase=1`; `duration.value=3.5`; `vision_radius.value=350`; `vision_radius.affected_by_aoe_increase=1`; `bonus_attack_speed.value=0`; `bonus_move_speed.value=50`; `bonus_cast_speed.value=50`; `bonus_turn_speed.value=50`; `bonus_projectile_speed.value=40`; `yaw=45`; `cooldown_acceleration.value=200` |
| `special_bonus_unique_faceless_void_4` | `dodge_chance_pct.value=20` |

Active kit slots (READ): `Ability1: faceless_void_time_walk`, `Ability2: faceless_void_time_dilation`, `Ability3: faceless_void_time_lock`, `Ability4: faceless_void_time_walk_reverse`, `Ability5: faceless_void_distortion_field`, `Ability6: faceless_void_chronosphere`.

Facets (READ): `faceless_void_temporal_impunity` (deprecated), `faceless_void_chronosphere` (deprecated), `faceless_void_time_zone` (deprecated).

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
