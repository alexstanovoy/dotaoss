# Spell Steal — Dota 7.42a / build 6997

Ability key: `rubick_spell_steal`. Source READ: `scripts/npc/heroes/npc_dota_hero_rubick.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_ENEMY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES  /  DOTA_UNIT_TARGET_FLAG_NOT_CREEP_HERO` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `FightRecapLevel` | `1` |
| `HasScepterUpgrade` | `1` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.1 0.1 0.1` |
| `AbilityCooldown` | `16 10 4` |
| `AbilityManaCost` | `25 25 25` |
| `AbilityCastRange` | `1000 1000 1000` |
| `AbilityValues.cast_range_scepter.special_bonus_scepter` | `1400` |
| `AbilityValues.projectile_speed` | `1500` |
| `AbilityValues.stolen_debuff_amp` | `0` |
| `AbilityValues.stolen_mana_reduction.value` | `0` |
| `AbilityValues.stolen_mana_reduction.special_bonus_unique_rubick_6` | `+40` |
| `AbilityValues.stolen_spell_cooldown_percent.value` | `10 20 30` |
| `AbilityValues.spell_amp_percent.special_bonus_unique_rubick_5` | `30` |
| `AbilityValues.duration.value` | `180 240 300` |
| `AbilityValues.curiosity_steal_factor.value` | `1` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `rubick_telekinesis` | `lift_duration.value=0.95 1.2 1.45 1.7`; `stun_duration.value=0.9 1.1 1.3 1.5`; `radius.value=300 325 350 375`; `radius.affected_by_aoe_increase=1`; `max_land_distance.value=375 375 375 375`; `max_land_distance.special_bonus_shard=+225`; `fall_duration=0.3 0.3 0.3 0.3`; `shard_max_land_distance_bonus_pct.special_bonus_shard=50`; `shard_cooldown_reduction_pct.special_bonus_shard=0`; `shard_teammate_throw_delay.special_bonus_shard=0.5`; `AbilityCooldown.value=22 19 16 13`; `AbilityCooldown.special_bonus_unique_rubick_4=-2`; `landing_damage.special_bonus_unique_rubick_8=300` |
| `rubick_telekinesis_land` | `radius.value=300 325 350 375`; `radius.affected_by_aoe_increase=1` |
| `rubick_telekinesis_land_self` | `radius.value=300 325 350 375`; `radius.affected_by_aoe_increase=1` |
| `rubick_fade_bolt` | `damage=85 165 245 325`; `jump_damage_reduction_pct.value=6`; `jump_damage_reduction_pct.CalculateSpellDamageTooltip=0`; `jump_damage_reduction_pct.DamageTypeTooltip=DAMAGE_TYPE_NONE`; `damage_reduction.value=6 12 18 24`; `damage_reduction.special_bonus_unique_rubick_fade_bolt_spell_reduction=+12`; `damage_reduction.CalculateSpellDamageTooltip=0`; `damage_reduction.DamageTypeTooltip=DAMAGE_TYPE_NONE`; `duration=9.0`; `radius.value=440`; `radius.affected_by_aoe_increase=1`; `jump_delay=0.25 0.25 0.25 0.25`; `AbilityCooldown.value=16 14 12 10`; `AbilityCooldown.special_bonus_unique_rubick_3=-4`; `steals_damage=0` |
| `rubick_null_field` | `magic_damage_reduction_pct.value=10 14 18 22`; `radius.value=1200` |
| `rubick_arcane_supremacy` | `cast_range=50 100 150 200`; `spell_amp.value=9 13 17 21` |
| `rubick_might_and_magus` | `aoe_bonus=15`; `magic_resist_bonus=0`; `aoe_bonus_duration=20` |
| `rubick_curiosity` | `curiosity_per_spell_cast=2`; `curiosity_duration=20`; `curiosity_per_level=1`; `curiosity_attack_damage=1`; `curiosity_modifier_amp=0.3`; `curiosity_aoe_bonus=2`; `curiosity_per_kill=1`; `grace_period=3`; `curiosity_factor.value=0`; `curiosity_factor.special_bonus_unique_rubick_curiosity_factor=+1.5`; `charge_radius.value=1200`; `charge_radius.affected_by_aoe_increase=1`; `curiosity_permanent_gain.dynamic_value=true`; `current_debuff_amp.dynamic_value=true`; `current_aoe_bonus.dynamic_value=true` |

Declared hero slots (READ): `Ability1: rubick_telekinesis`, `Ability2: rubick_fade_bolt`, `Ability3: rubick_arcane_supremacy`, `Ability4: rubick_empty1`, `Ability5: rubick_empty2`, `Ability6: rubick_spell_steal`, `Ability7: rubick_telekinesis_land`, `Ability8: rubick_hidden1`, `Ability9: rubick_hidden2`.

Facets (READ): `rubick_frugal_filch` (deprecated), `rubick_arcane_accumulation` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `rubick_telekinesis` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES_STRONG; AbilityCastPoint=0.1 0.1 0.1 0.1; AbilityCastRange=550 575 600 625; AbilityManaCost=110; HasShardUpgrade=1` |
| `rubick_fade_bolt` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.1 0.1 0.1 0.1; AbilityCastRange=800 800 800 800; AbilityManaCost=110 125 140 155` |
| `rubick_arcane_supremacy` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE` |
| `rubick_empty1` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |
| `rubick_empty2` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |
| `rubick_telekinesis_land` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE \| DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL \| DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_MOVEMENT \| DOTA_ABILITY_BEHAVIOR_IGNORE_CHANNEL; MaxLevel=1` |
| `rubick_hidden1` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |
| `rubick_hidden2` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |
| `rubick_curiosity` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; MaxLevel=1; Innate=1` |
| `rubick_telekinesis_land_self` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE \| DOTA_ABILITY_BEHAVIOR_IGNORE_PSEUDO_QUEUE; MaxLevel=1` |
| `rubick_hidden3` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |
| `rubick_hidden4` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |
| `rubick_hidden5` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE; MaxLevel=0` |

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

RAN `skills_spell_steal_grants_the_last_cast_basic_at_the_donors_rank`: After the return projectile arrives, Spell Steal supplies the donor’s last cast Warcry at rank one.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 1/1 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| History | Remember each hero’s latest eligible ability cast. Item activations are not eligible spell history. Passive, innate, structural-copy and non-stealable actions need explicit exclusion handling; a companion action must resolve to the spell it belongs to rather than an unrelated kit bundle. |
| Commit and flight | A successful targeted cast sends the return projectile from the donor toward Rubick at projectile_speed. Store the selected spell and donor rank for that flight; grant it when the projectile arrives. |
| Grant | Without Scepter, replace the existing stolen spell. With Scepter, preserve up to two stolen spells and their companion controls. Use Rubick’s Shard/Scepter ownership for upgraded versions; the donor’s item inventory is not transferred. |
| Use | Use the stolen spell as Rubick’s spell, with its specified stolen cast-point policy and stolen-spell cooldown reduction. Preserve charge/cooldown history when a spell is replaced and stolen again, rather than refreshing by changing slots. |
| End | The stolen grant expires after duration or on Rubick’s death. Clean up companion actions and form-specific state with the grant. A projectile still in flight, donor death, repeated stealing of an already held spell and the exact history-retention count remain UNVERIFIED unless covered below. |
| Interactions | Spell Steal does not reflect, but ordinary spell block still applies. It can therefore be blocked by Counterspell without granting the reflector a stolen spell. Linken’s no-history ordering is a pre-existing catalogued bug. Item-only abilities, innate exclusions, invoked spells and long-channel exceptions need individual eligibility checks. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_counterspell_blocks_spell_steal_without_reflecting_it` | RAN: Reflection immunity does not imply ordinary spell-block immunity. 3/3 recorded assertions pass; `scratch/extras-2-dota.json`. |
| `skills_extra_spell_steal_keeps_two_spells_only_with_scepter` | RAN: The second steal replaces the old spell without Scepter and preserves both with Scepter. The paired fixture __2 checks the upgraded case. 3/3 recorded assertions pass; `scratch/extras-1-dota.json`. |
| `skills_extra_spell_steal_keeps_two_spells_only_with_scepter__2` | RAN: paired setup, 3/3 assertions pass; `scratch/extras-1-dota.json`. |

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_stolen_laser_uses_rubicks_scepter` | RAN both engines: Stolen Laser uses Rubick’s own Scepter. Without it Sven retains 680 max HP; with it the 9% reduction gives floor(680 × 0.91) = 618. Both parameter cases pass. Live 4/4 assertions pass; `scratch/edges-final-dota.json`. |
| `skills_edges_spell_steal_loses_the_stolen_spell_on_death` | RAN both engines: The stolen Warcry is present before Rubick dies and absent afterward. Live 3/3 assertions pass; `scratch/edges-final-dota.json`. |
