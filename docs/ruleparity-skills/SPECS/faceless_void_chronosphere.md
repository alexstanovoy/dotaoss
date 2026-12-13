# Chronosphere — Dota 7.42a / build 6997

Ability key: `faceless_void_chronosphere`. Source READ: `scripts/npc/heroes/npc_dota_hero_faceless_void.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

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

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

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

Declared hero slots (READ): `Ability1: faceless_void_time_walk`, `Ability2: faceless_void_time_dilation`, `Ability3: faceless_void_time_lock`, `Ability4: faceless_void_time_walk_reverse`, `Ability5: faceless_void_distortion_field`, `Ability6: faceless_void_chronosphere`.

Facets (READ): `faceless_void_temporal_impunity` (deprecated), `faceless_void_chronosphere` (deprecated), `faceless_void_time_zone` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `faceless_void_time_walk` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_DIRECTIONAL \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES; SpellImmunityType=SPELL_IMMUNITY_ALLIES_YES; AbilityCastPoint=0.3; AbilityCastRange=0; AbilityManaCost=40; HasScepterUpgrade=1` |
| `faceless_void_time_dilation` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.1; AbilityCooldown=24 21 18 15; AbilityManaCost=90; HasShardUpgrade=1` |
| `faceless_void_time_lock` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_YES_STRONG; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL` |
| `faceless_void_time_walk_reverse` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES \| DOTA_ABILITY_BEHAVIOR_SHOW_IN_GUIDES; SpellImmunityType=SPELL_IMMUNITY_ALLIES_YES; AbilityCastPoint=0; AbilityCastRange=0; AbilityCooldown=0.5; AbilityManaCost=0; MaxLevel=1` |
| `faceless_void_distortion_field` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=1; Innate=1` |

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

RAN `skills_chronosphere_freezes_allies_and_exempts_enemy_faceless_void`: Chronosphere stuns an allied Sven, leaves its caster unstunned, and leaves an enemy Faceless Void unstunned inside the same sphere.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 3/3 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Placement | After the cast point create the sphere at the chosen point for duration, with radius modified by the explicit radius talent and AoE increases. The effect continues as a ground region rather than following the caster. |
| Each update | Freeze eligible intersecting units/buildings in the region. Region membership includes the target’s hull; testing only its center loses valid edge targets. Refresh membership as units enter and leave rather than applying one permanent cast-time victim list. |
| Exemptions | Faceless Void is exempt from every owner’s Chronosphere, including enemy spheres. The casting Void and appropriate owned units are exempt from its freeze. Exact ward/courier/creep-hero exceptions remain individually UNVERIFIED. |
| Caster state | Inside his sphere, Void uses the data-defined 1000 movement-speed override rather than adding 1000 to base speed. That movement-speed implementation discrepancy is already catalogued and excluded from new findings. |
| Vision/end | Reveal hidden enemies caught in the sphere and provide its listed vision. On leaving/expiry remove only the sphere-owned state; do not erase unrelated disables. Debuff immunity, invulnerability, projectiles, time-dependent modifiers and item cooldown clocks require explicit cases beyond the baseline freeze tests. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_rules_chronosphere_radius_talent_reaches_a_six_hundred_unit_target` | RAN: A 600-unit target stays outside the base sphere and is frozen when the +125 radius talent is learned. The paired fixture __2 checks the talent. 1/1 recorded assertions pass; `scratch/verify-4-dota.json`. |
| `skills_rules_chronosphere_radius_talent_reaches_a_six_hundred_unit_target__2` | RAN: paired setup, 1/1 assertions pass; `scratch/verify-4-dota.json`. |

## Verified discrepancy

RAN `skills_dotaoss_bug_chronosphere_includes_the_targets_hull`: an enemy centered 510 units away intersects the 500-radius sphere and is frozen in Dota. A 600-unit outside control stays unfrozen. Both assertions pass (`scratch/verify-4-dota.json`); DotaOSS fails the intersecting target check (`scratch/chrono-edge-2-dotaoss-red.log`). Root READ: `crates/dotaoss_server/src/game/systems/faceless_void.rs:509` uses center-only membership and omits target hull reach.
