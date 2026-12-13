# Morph — Dota 7.42a / build 6997

Ability key: `morphling_replicate`. Source READ: `scripts/npc/heroes/npc_dota_hero_morphling.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_CUSTOM` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_CUSTOM` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `HasScepterUpgrade` | `1` |
| `AbilityCastRange` | `700 850 1000` |
| `AbilityCastPoint` | `0.25` |
| `AbilityCooldown` | `125 90 55` |
| `AbilityManaCost` | `50` |
| `AbilityValues.duration.value` | `24` |
| `AbilityValues.duration.special_bonus_unique_morphling_8` | `+12` |
| `AbilityValues.scepter_echo_count.value` | `0` |
| `AbilityValues.scepter_echo_count.special_bonus_scepter` | `+2` |
| `AbilityValues.scepter_echo_cast_delay.value` | `0` |
| `AbilityValues.scepter_echo_cast_delay.special_bonus_scepter` | `0.2` |
| `AbilityValues.scepter_echo_damage_outgoing_pct.value` | `0` |
| `AbilityValues.scepter_echo_damage_outgoing_pct.special_bonus_scepter` | `+50` |
| `AbilityValues.scepter_echo_damage_falloff_pct.special_bonus_scepter` | `+25` |
| `AbilityValues.scepter_echo_damage_second_tooltip_only.special_bonus_scepter` | `+25` |
| `AbilityValues.scepter_echo_min_model_scale.special_bonus_scepter` | `0.25` |
| `AbilityValues.scepter_echo_appear_distance.special_bonus_scepter` | `150` |
| `AbilityValues.scepter_echo_visible_duration.special_bonus_scepter` | `0.75` |
| `AbilityValues.scepter_echo_retarget_radius.special_bonus_scepter` | `450` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `morphling_waveform` | `speed=1250`; `width.value=200`; `width.affected_by_aoe_increase=1`; `AbilityCharges.value=0`; `AbilityCastRange.value=700 775 850 925`; `AbilityCastRange.special_bonus_unique_morphling_1=+250`; `AbilityCooldown.value=21 18 15 12`; `AbilityCooldown.special_bonus_unique_morphling_waveform_cooldown=-40%`; `process_procs.value=0`; `process_procs.special_bonus_unique_morphling_4=+1` |
| `morphling_adaptive_strike_agi` | `AbilityCooldown.value=17 14 11 8`; `AbilityCooldown.special_bonus_unique_morphling_7=-3`; `damage_base.value=50 70 90 110`; `damage_base.CalculateSpellDamageTooltip=1`; `damage_min.value=0.5`; `damage_min.CalculateSpellDamageTooltip=0`; `damage_max.value=1.0 1.5 2.0 2.5`; `damage_max.CalculateSpellDamageTooltip=0`; `stun_min.value=0.5`; `stun_max.value=1.4 1.8 2.2 2.6`; `knockback_min.value=50`; `knockback_max.value=350`; `knockback_duration.value=0.5`; `projectile_speed=1150`; `extra_targets.value=0` |
| `morphling_morph_agi` | `points_per_tick=1`; `morph_rate.value=4 8 12 16`; `mana_cost.value=10`; `mana_cost.special_bonus_shard=-50%`; `castable_while_stunned.value=0`; `castable_while_stunned.special_bonus_shard=+1` |
| `morphling_morph_str` | `points_per_tick=1`; `morph_rate.value=4 8 12 16`; `mana_cost.value=10`; `mana_cost.special_bonus_shard=-50%`; `castable_while_stunned.value=0`; `castable_while_stunned.special_bonus_shard=+1` |
| `morphling_syntropy` | `slow_duration=3`; `attack_range_bonus=75 125 175 225`; `movement_slow_max=20 25 30 35`; `movement_slow_min=10`; `attack_slow_max=35 45 55 65`; `attack_slow_min=10`; `AbilityManaCost=10 12 14 16` |
| `morphling_flow` | `agi_per_one_spell_amp=4`; `one_percent_tooltip=1`; `spell_amp_tooltip.dynamic_value=true` |
| `morphling_hybrid` | `illusion_damage_out_pct.value=-50 -50 -50`; `illusion_damage_out_pct.CalculateSpellDamageTooltip=0`; `tooltip_illusion_damage_out_pct.value=50 50 50`; `tooltip_illusion_damage_out_pct.CalculateSpellDamageTooltip=0`; `illusion_incoming_dmg_pct_tooltip.value=100 100 100`; `illusion_damage_in_pct.value=0 0 0`; `illusion_damage_in_pct.CalculateSpellDamageTooltip=0`; `illusion_damage_out_pct_scepter.value=-20`; `illusion_damage_out_pct_scepter.CalculateSpellDamageTooltip=0`; `duration.value=20` |
| `morphling_accumulation` | `percent_to_increment=50.0`; `bonus_primary_stat_per_level_of_attributes=3`; `bonus_int_per_level_of_attributes=0` |
| `morphling_ebb_and_flow` | `swell_up_duration=1.5`; `swell_down_duration=1.0`; `swell_duration.value=5.2`; `swell_duration.hero_levelup=+0.3`; `max_swell_duration.value=2.7`; `max_swell_duration.hero_levelup=+0.3`; `model_scale=40`; `stats_pct.value=25`; `attack_range_per_agi=25`; `move_speed_per_agi=15`; `cast_range_per_str=25`; `slow_resist_per_str=25`; `model_scale_min=0`; `model_scale_max=20` |

Declared hero slots (READ): `Ability1: morphling_waveform`, `Ability2: morphling_adaptive_strike_agi`, `Ability3: generic_hidden`, `Ability4: morphling_morph_agi`, `Ability5: morphling_morph_str`, `Ability6: morphling_replicate`, `Ability7: morphling_morph_replicate`, `Ability8: generic_hidden`, `Ability9: morphling_ebb_and_flow`.

Facets (READ): `morphling_agi` (deprecated), `morphling_str` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `morphling_waveform` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_ROOT_DISABLES \| DOTA_ABILITY_BEHAVIOR_OVERSHOOT; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.25; AbilityManaCost=115` |
| `morphling_adaptive_strike_agi` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.25; AbilityCastRange=600 675 750 825; AbilityManaCost=40 50 60 70` |
| `morphling_morph_agi` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_TOGGLE; AbilityCooldown=0.0; HasShardUpgrade=1` |
| `morphling_morph_str` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_TOGGLE; AbilityCooldown=0.0; HasShardUpgrade=1` |
| `morphling_morph_replicate` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_HIDDEN \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_MOVEMENT \| DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK \| DOTA_ABILITY_BEHAVIOR_IMMEDIATE \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING; AbilityType=ABILITY_TYPE_ULTIMATE; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityCastPoint=0.0; AbilityCooldown=2; AbilityManaCost=0` |
| `morphling_ebb_and_flow` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; SpellDispellableType=SPELL_DISPELLABLE_NO; MaxLevel=1; Innate=1` |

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

## Verified runtime rule

RAN `skills_dotaoss_bug_morph_copies_the_donors_base_movement_speed`: Morph replaces base movement speed with the donor’s and keeps Ebb and Flow’s attribute bonus. At level 6, agility = 33 + 5 × 4.2 = 54 and the movement bonus = 54 × 15% = 8.1. Copying Sven changes 285 + 8.1 to 325 + 8.1. Both checkpoints use a 0.001 epsilon solely for fixed/float rounding. Live Dota passes both assertions; DotaOSS keeps 293.1 and fails the second (`scratch/minimal-2-dota.json`, `scratch/minimal-2-dotaoss-red.log`). Root: `crates/dotaoss_server/src/game/systems/stats.rs:2728` changes primary attribute, projectile speed and attack range without replacing base movement speed.

## Executed baseline contract

RAN `skills_morph_copies_learned_basics_without_the_ultimate`: Morph obtains the donor’s learned rank-one Warcry and does not obtain God’s Strength (the observation contract uses level zero for an absent ability).

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 2/2 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission | Target a different enemy hero. Self and allied targets are not valid normal Morph targets. A successful cast copies the chosen form; it is not an illusion summon and does not replace Morphling’s player identity, inventory or ordinary health/mana pools. |
| Copy | Take the donor’s currently learned basic abilities at their current ranks and the donor’s primary-attribute identity. Keep Morphling’s own attributes and Ebb and Flow. The donor’s ultimate is not part of the copied basic kit. Copy upgraded-only abilities only when Morphling owns the required upgrade. |
| Body | Use the donor’s base attack form, including base attack range, attack projectile and base movement speed. Apply Morphling’s continuing body bonuses once, rather than copying the donor’s item bonuses or applying a copied passive twice. |
| Toggle | Morph Replicate switches between the original and copied ability layouts while the original Morph duration continues. Keep each form’s spent cooldowns and charges across a toggle; toggling is not a refresh. |
| End | Duration expiry or Morphling’s death restores his original form. The donor’s subsequent death or skill changes must not silently replace the stored copied kit. Exact recast history, death/respawn cleanup and companion-action preservation require separate oracle cases. |
| Scepter | Echo eligible copied unit-targeted casts scepter_echo_count times, spaced by scepter_echo_cast_delay. Echo i uses first-effect potency minus i times the falloff. Prefer another eligible unit near the original target, otherwise reuse the original target. Apply the echo’s potency to damage, healing and duration. Point/no-target casts do not produce these unit-targeted echoes. |
| Interactions | Morph does not reflect from Lotus Orb. Linken’s spell block, enemy debuff immunity, illusion/clone/double donor eligibility, per-spell echo exclusions, Invoker orbs and Kez stance/companion layouts are distinct cases; rows without a named scenario below remain UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_morph_ignores_lotus_reflection` | RAN: Morph supplies Warcry to Morphling without giving the donor Morphling’s learned Waveform through Lotus reflection. 2/2 recorded assertions pass; `scratch/extras-1-dota.json`. |

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_morph_toggling_keeps_copied_spell_cooldowns` | RAN both engines: Returning to Morphling and back after the data-defined 2-second toggle cooldown preserves the copied Warcry cooldown. Live 4/4 assertions pass; `scratch/edges-final-dota.json`. |
