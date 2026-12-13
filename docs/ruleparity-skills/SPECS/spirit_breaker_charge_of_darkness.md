# Charge of Darkness — Dota 7.42a / build 6997

Ability key: `spirit_breaker_charge_of_darkness`. Source READ: `scripts/npc/heroes/npc_dota_hero_spirit_breaker.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET  /  DOTA_ABILITY_BEHAVIOR_DONT_ALERT_TARGET  /  DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_ENEMY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO  /  DOTA_UNIT_TARGET_BASIC` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_NO` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `1` |
| `AbilityCastPoint` | `0.1` |
| `AbilityCastRange` | `0` |
| `AbilityManaCost` | `80 90 100 110` |
| `AbilityModifierSupportValue` | `.30` |
| `AbilityValues.movement_speed.value` | `275 325 375 425` |
| `AbilityValues.movement_speed.special_bonus_unique_spirit_breaker_increased_charge_speed` | `+50` |
| `AbilityValues.stun_duration` | `1.3 1.6 1.9 2.2` |
| `AbilityValues.bash_radius.value` | `275 275 275 275` |
| `AbilityValues.bash_radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.vision_radius.value` | `400 400 400 400` |
| `AbilityValues.vision_radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.vision_duration` | `0.94 0.94 0.94 0.94` |
| `AbilityValues.AbilityCooldown.value` | `22 19 16 13` |
| `AbilityValues.AbilityCooldown.special_bonus_unique_spirit_breaker_4` | `-4` |
| `AbilityValues.out_of_world_time` | `0` |
| `AbilityValues.guaranteed_bash_time` | `0` |
| `AbilityValues.reveal_charge` | `0` |
| `AbilityValues.windup_time` | `1.5` |
| `AbilityValues.min_movespeed_bonus_pct` | `25` |
| `AbilityValues.linger_time_min` | `0` |
| `AbilityValues.linger_time_max` | `0` |
| `AbilityValues.charge_for_max_linger` | `0` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `spirit_breaker_bulldoze` | `movement_speed=8 12 16 20`; `status_resistance=40 50 60 70`; `duration=7`; `damage_barrier.value=0`; `damage_barrier.special_bonus_unique_spirit_breaker_shield=+375`; `AbilityCooldown.value=22 20 18 16`; `AbilityCooldown.special_bonus_unique_spirit_breaker_2=-3` |
| `spirit_breaker_empowering_haste` | `bonus_movespeed_pct_self.value=8 12 16 20`; `bonus_movespeed_pct_allies.value=4 6 8 10`; `aura_radius.value=1200`; `bonus_movespeed_pct_extra.value=3 4 5 6`; `duration.value=6` |
| `spirit_breaker_greater_bash` | `AbilityCooldown.value=1.2`; `AbilityCooldown.special_bonus_unique_spirit_breaker_1=-0.3`; `chance_pct.value=17`; `bonus_chance_pct.value=0`; `bonus_chance_pct.special_bonus_facet_spirit_breaker_bulls_hit=+17`; `bonus_chance_duration.value=0`; `bonus_chance_duration.special_bonus_facet_spirit_breaker_bulls_hit=10.0`; `damage.value=24 28 32 36`; `damage.special_bonus_unique_spirit_breaker_3=+20`; `duration=0.9 1.1 1.3 1.5`; `knockback_duration.value=0.5`; `cascading_bash_cooldown.value=0`; `cascading_bash_cooldown.special_bonus_scepter=0.6`; `cascading_bashes_damage_multiplier.value=0`; `cascading_bashes_damage_multiplier.special_bonus_scepter=25`; `cascading_bashes_creep_penalty.value=0`; `cascading_bashes_creep_penalty.special_bonus_scepter=20`; `cascading_bashes_nether_strike_additional_cooldown.value=0`; `cascading_bashes_nether_strike_additional_cooldown.special_bonus_scepter=0.6`; `cascading_bashes_hero_hitbox.value=0`; `cascading_bashes_hero_hitbox.special_bonus_scepter=185`; `cascading_bashes_creep_hitbox.value=0`; `cascading_bashes_creep_hitbox.special_bonus_scepter=100`; `knockback_distance.value=143 152 158 162`; `knockback_distance.special_bonus_scepter=+50`; `knockback_height.value=50`; `knockback_height.special_bonus_scepter=+30`; `bonus_knockback_multiplier.value=2.0`; `bonus_knockback_multiplier.special_bonus_scepter=+1.0`; `bonus_movespeed_pct=17`; `movespeed_duration=3`; `creep_multiplier=1` |
| `spirit_breaker_nether_strike` | `damage.value=150 250 350`; `damage.CalculateSpellDamageTooltip=1`; `fade_time=1.0 1.0 1.0`; `shard_bonus_damage.special_bonus_shard=0`; `shard_break_duration.special_bonus_shard=0.0`; `shard_spell_immune_duration.special_bonus_shard=0.0`; `knockback_amp.special_bonus_facet_spirit_breaker_imbalanced=+100`; `knockback_amp_duration.special_bonus_facet_spirit_breaker_imbalanced=+6` |
| `spirit_breaker_planar_pocket` | `radius.value=900`; `radius.affected_by_aoe_increase=1`; `duration=6`; `magic_resistance=50`; `break_distance=900` |
| `spirit_breaker_knockback_amp` | `knockback_amp=20` |
| `spirit_breaker_herd_mentality` | `xp_gain_rate=50` |
| `spirit_breaker_bull_rush` | `hero_duration=2.0`; `creep_duration=1.0`; `hero_movespeed_percent.value=8`; `hero_movespeed_percent.special_bonus_unique_bull_rush_movement_increase=+8`; `creep_movespeed_percent.value=2`; `creep_movespeed_percent.special_bonus_unique_bull_rush_movement_increase=+2` |

Declared hero slots (READ): `Ability1: spirit_breaker_charge_of_darkness`, `Ability2: spirit_breaker_bulldoze`, `Ability3: spirit_breaker_greater_bash`, `Ability4: spirit_breaker_planar_pocket`, `Ability5: spirit_breaker_bull_rush`, `Ability6: spirit_breaker_nether_strike`.

Facets (READ): `spirit_breaker_bull_rush` (deprecated), `spirit_breaker_imbalanced` (deprecated), `spirit_breaker_bulls_hit` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `spirit_breaker_bulldoze` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityManaCost=30 40 50 60` |
| `spirit_breaker_greater_bash` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_YES_STRONG; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; HasScepterUpgrade=1` |
| `spirit_breaker_planar_pocket` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_BOTH; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES_STRONG; AbilityCastPoint=0.0 0.0 0.0 0.0; AbilityCastRange=700; AbilityCooldown=30; AbilityManaCost=100; MaxLevel=1` |
| `spirit_breaker_bull_rush` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; SpellDispellableType=SPELL_DISPELLABLE_NO; MaxLevel=1; Innate=1` |
| `spirit_breaker_nether_strike` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; AbilityUnitTargetFlags=DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES; AbilityType=ABILITY_TYPE_ULTIMATE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_YES; SpellDispellableType=SPELL_DISPELLABLE_YES_STRONG; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=1.0; AbilityCastRange=700; AbilityCooldown=75 55 35; AbilityManaCost=125 150 175; HasScepterUpgrade=1` |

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

RAN `skills_stop_cancels_charge_of_darkness`: The Charge of Darkness modifier is present while charging and is removed by Stop.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 2/2 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission | Target a visible legal enemy hero/basic unit. Root prevents starting the charge. The order is global within the map; cast range zero is the global-targeting declaration, not a zero-distance melee spell. |
| Start | After the cast point, attach the charge marker, reveal/share the marked target’s location and begin movement at min_movespeed_bonus_pct of the listed movement-speed bonus. |
| During | Ramp the bonus linearly to movement_speed over windup_time. Traverse terrain, trees, cliffs and units without normal walking/pathing collision. Keep Bull Rush stack durations paused while charging. |
| Contact | Apply Greater Bash to eligible passed-through enemies when the carried kit supplies it. On the primary target, apply the charge stun even without a learned Greater Bash. Damage and knockback come from the corresponding Bash rule, not an invented flat charge hit. |
| Retarget/end | On target death choose the nearest eligible enemy near its death location; otherwise terminate when no target remains. Stop and qualifying interrupts cancel the charge. Clean up the target marker and return to ordinary movement on exit. |
| Cooldown/vision | The live cooldown is active during the charge and restarts at its end; the contrary deferred-display implementation is already catalogued. The charge indicator is allied information. Exact target-retarget visibility filtering, invisibility, banish, lingering vision and hostile reflection timing remain UNVERIFIED here. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.
