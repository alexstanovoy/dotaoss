# Tempest Double — Dota 7.42a / build 6997

Ability key: `arc_warden_tempest_double`. Source READ: `scripts/npc/heroes/npc_dota_hero_arc_warden.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_POINT` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `FightRecapLevel` | `2` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.15` |
| `AbilityValues.AbilityCastRange.value` | `700` |
| `AbilityValues.AbilityCooldown.value` | `60 55 50` |
| `AbilityValues.bounty_gold.value` | `100` |
| `AbilityValues.bounty_gold.hero_levelup` | `+10` |
| `AbilityValues.bounty_xp.value` | `100` |
| `AbilityValues.bounty_xp.hero_levelup` | `+10` |
| `AbilityValues.duration` | `18 21 24` |
| `AbilityValues.max_blind_chance` | `35.0` |
| `AbilityValues.max_slow` | `35.0` |
| `AbilityValues.has_debuff.value` | `1` |
| `AbilityValues.rune_duration.value` | `0` |
| `AbilityValues.rune_duration.special_bonus_shard` | `=12` |
| `AbilityValues.invis_rune.value` | `0` |
| `AbilityValues.invis_rune.special_bonus_shard` | `+1` |
| `AbilityValues.arcane_rune.value` | `0` |
| `AbilityValues.arcane_rune.special_bonus_shard` | `+1` |
| `AbilityValues.haste_rune.value` | `0` |
| `AbilityValues.haste_rune.special_bonus_shard` | `+1` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `arc_warden_scepter` | `tooltip_scepter_cooldown.special_bonus_scepter=60`; `tooltip_scepter_manacost.special_bonus_scepter=100` |
| `arc_warden_flux` | `duration.value=6.0`; `duration.special_bonus_scepter=+2.0`; `search_radius=225`; `think_interval=0.5`; `damage_per_second.value=15 30 45 60`; `damage_per_second.special_bonus_scepter=+50%`; `move_speed_slow_pct.value=20 25 30 35`; `move_speed_slow_pct.special_bonus_unique_arc_warden_4=+20`; `AbilityCastRange.value=625 700 775 850`; `AbilityCastRange.special_bonus_unique_arc_warden_5=+200`; `applies_silence.value=0`; `applies_silence.special_bonus_scepter=1` |
| `arc_warden_magnetic_field` | `radius.value=300`; `radius.affected_by_aoe_increase=1`; `knockback_enemies.value=0`; `duration.value=4 5 6 7`; `attack_speed_bonus.value=30 60 90 120`; `attack_speed_bonus.special_bonus_unique_arc_warden_3=+25`; `evasion_chance.value=100`; `AbilityCooldown.value=20 19 18 17`; `AbilityCooldown.special_bonus_unique_arc_warden_9=-4`; `affects_buildings.value=0`; `rune_pull_strength.value=100`; `rune_pull_max_speed_as_multiplier_of_pull_strength.value=4.0`; `rune_pull_falloff_multiplier.value=3.0`; `rune_pull_radius.value=800 1200 1600 2000`; `rune_activate_radius_buffer.value=30` |
| `arc_warden_spark_wraith` | `radius.value=375`; `radius.affected_by_aoe_increase=1`; `duration.value=16`; `duration.special_bonus_unique_arc_warden_7=+30`; `move_speed_slow_pct=100`; `base_activation_delay.value=1.5`; `spark_damage_base.value=100 170 240 310`; `spark_damage_base.special_bonus_unique_arc_warden=+240`; `wraith_speed_base.value=550`; `ministun_duration.value=0.7 0.8 0.9 1.0`; `think_interval=0.2`; `wraith_vision_radius.value=300`; `wraith_vision_radius.affected_by_aoe_increase=1`; `wraith_vision_duration=3.34`; `maximum_targets.value=1`; `second_wraith_damage_pct.value=0`; `second_wraith_speed_pct.value=0`; `creep_damage_bonus_pct=0` |
| `arc_warden_tempest_recall` | `restore_pct=50` |
| `arc_warden_runic_infusion` | `regeneration_effect=0`; `duration=0`; `water_bounty_rune_duration_pct=67`; `bonus_stacks_per_rune_pickup.value=1`; `all_attribute_bonus_per_stack.value=1.5`; `all_attribute_bonus_per_stack.special_bonus_unique_arc_warden_8=+0.5` |

Declared hero slots (READ): `Ability1: arc_warden_flux`, `Ability2: arc_warden_magnetic_field`, `Ability3: arc_warden_spark_wraith`, `Ability4: arc_warden_runic_infusion`, `Ability5: generic_hidden`, `Ability6: arc_warden_tempest_double`.

Facets (READ): `arc_warden_order` (deprecated), `arc_warden_disorder` (deprecated), `arc_warden_runed_replica` (deprecated), `arc_warden_power_capture` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `arc_warden_flux` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.3 0.3 0.3 0.3; AbilityCooldown=16.0; AbilityManaCost=75; HasScepterUpgrade=1` |
| `arc_warden_magnetic_field` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING \| DOTA_ABILITY_BEHAVIOR_CAN_SELF_CAST; SpellImmunityType=SPELL_IMMUNITY_ALLIES_YES; AbilityCastPoint=0.3; AbilityCastRange=900; AbilityManaCost=60 70 80 90` |
| `arc_warden_spark_wraith` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_AOE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.3; AbilityCastRange=2000; AbilityCooldown=4.0 4.0 4.0 4.0; AbilityManaCost=80` |
| `arc_warden_runic_infusion` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_SKIP_FOR_KEYBINDS \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; MaxLevel=1; Innate=1` |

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

RAN `skills_tempest_double_uses_its_own_copied_black_king_bar`: Tempest Double receives the source’s Black King Bar and can activate that independent copy. The double becomes debuff immune; Arc Warden does not.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 3/3 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Creation | Create one controllable duplicate of the caster’s hero at the targeted point, with the same learned kit, inventory eligibility, upgrades and current health/mana. Recasting replaces the previous double. The double is a hero-like copy rather than an ordinary illusion. |
| Items and spells | The double can use copied combat items and spells on its own cooldowns. Do not copy most consumables or drop-on-death items as usable duplicates. Bottle is excluded. The double cannot create a Tempest Double or use Refresher Orb. |
| During | Maintain the double for duration. Its age produces the listed slow and miss penalty up to max_slow/max_blind_chance. The penalty is age-based, rather than the obsolete distance-from-source penalty. |
| Shard | At creation give the double Haste, Arcane and Invisibility rune bonuses for rune_duration. Rune invisibility still has its two-second fade; these synthetic rune bonuses do not grant Runic Infusion pickup stacks. |
| Death/end | Expiry or death removes the copy. Its configured gold/XP bounty is level-derived. It must not be credited as an ordinary permanent hero kill for every kill-stack mechanic; individual bounty, Duel, Finger and Urn interactions remain UNVERIFIED. |
| Open classification | The installed game gives the level-18 copy six extra attribute points beyond its source. A normal passing intended-copy regression is tagged for a Dota-bug ruling; this is not silently incorporated into the intended copy algorithm. Inventory synchronization after creation, consumed upgrades, Midas, shared item exceptions and hidden deaths remain individually UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_tempest_double_copies_boots_but_not_bottle` | RAN: The duplicate carries Boots and excludes Bottle. 2/2 recorded assertions pass; `scratch/extras-1-dota.json`. |
| `skills_extra_tempest_double_shard_grants_invisibility_and_haste` | RAN: After Invisibility Rune’s two-second fade, the Shard double is invisible and moves at 550; its source stays visible. 3/3 recorded assertions pass; `scratch/extras-2-dota.json`. |

## Pending Dota-bug ruling

RAN `skills_dota_bug_tempest_double_does_not_gain_free_attributes`: DotaOSS passes the normal intended-copy test. Live Dota passes the source controls (1340 max HP, 891 max mana) and produces two tagged expected failures on the copy (1460 HP, 963 mana). Evidence: `scratch/double-1-dotaoss.log`, `scratch/double-1-dota.json`. The extra attributes may involve automatic attribute leveling during duplicate construction; the exact engine cause and whether this is a valid-gameplay discrepancy versus a fixture artifact remain UNVERIFIED. Classification was submitted for the coordinator’s ruling.

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_tempest_double_survives_the_originals_death` | RAN both engines: The actual double remains alive when its original Arc Warden dies. Live 2/2 assertions pass; `scratch/edges-dota.json`. |
