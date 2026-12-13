# Duel — Dota 7.42a / build 6997

Ability key: `legion_commander_duel`. Source READ: `scripts/npc/heroes/npc_dota_hero_legion_commander.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_ENEMY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityUnitTargetFlags` | `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES  /  DOTA_UNIT_TARGET_FLAG_NOT_CREEP_HERO` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `FightRecapLevel` | `2` |
| `HasScepterUpgrade` | `1` |
| `AbilityCastPoint` | `0.3 0.3 0.3 0.3` |
| `AbilityManaCost` | `80 100 120` |
| `AbilityModifierSupportValue` | `3.0` |
| `AbilityValues.duration.value` | `4.0 4.5 5.0` |
| `AbilityValues.duration.special_bonus_unique_legion_commander_duel_duration` | `+0.75` |
| `AbilityValues.AbilityCastRange` | `200` |
| `AbilityValues.reward_damage` | `10 20 30` |
| `AbilityValues.trigger_pta_on_victory.value` | `0` |
| `AbilityValues.trigger_pta_on_victory.special_bonus_scepter` | `+1` |
| `AbilityValues.duel_refresh_on_victory.value` | `0` |
| `AbilityValues.duel_refresh_on_victory.special_bonus_unique_legion_commander_duel_refresh_on_victory` | `+25` |
| `AbilityValues.damage_reduction_pct.value` | `0` |
| `AbilityValues.AbilityCooldown` | `60 55 50` |
| `AbilityValues.team_duel.value` | `0` |
| `AbilityValues.team_duel.special_bonus_scepter` | `0` |
| `AbilityValues.team_duel_damage_pct.value` | `0` |
| `AbilityValues.team_duel_damage_pct.special_bonus_scepter` | `0` |
| `AbilityValues.team_duel_radius.value` | `0` |
| `AbilityValues.team_duel_radius.special_bonus_scepter` | `0` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `legion_commander_overwhelming_odds` | `radius.value=600`; `radius.special_bonus_shard=+100`; `radius.affected_by_aoe_increase=1`; `damage=40 70 100 130`; `damage_per_hero.value=40 70 100 130`; `damage_per_hero.special_bonus_unique_legion_commander_4=+35`; `damage_per_unit=14 16 18 20`; `bonus_armor_heroes=0`; `bonus_armor_creeps=0`; `bonus_attack_speed_creeps=0`; `bonus_attack_speed.value=50 75 100 125`; `bonus_attack_speed.special_bonus_unique_legion_commander_overwhelming_odds_attack_speed=+30`; `duration=6.0`; `slow_duration=0.3`; `movement_slow=100`; `AbilityCooldown.value=18`; `shield_counts_non_hero_damage=0`; `shield_per_damage_pct.special_bonus_shard=+50`; `shield_per_damage_pct.RequiresShard=1`; `shield_duration.special_bonus_shard=+6`; `shield_duration.RequiresShard=1` |
| `legion_commander_press_the_attack` | `duration.value=5.0`; `move_speed.value=13 16 19 22`; `move_speed.special_bonus_scepter=+12`; `hp_regen.value=24 36 48 60`; `hp_regen.special_bonus_unique_legion_commander_6=+40`; `radius.value=0`; `radius.special_bonus_scepter=+500`; `radius.affected_by_aoe_increase=1`; `immunity_duration.special_bonus_unique_legion_commander_8=1.5`; `immunity_resist.special_bonus_unique_legion_commander_8=40` |
| `legion_commander_moment_of_courage` | `trigger_attacks.value=7 6 5 4`; `trigger_attacks.special_bonus_unique_legion_commander_3=-1`; `buff_duration=1.0`; `secondary_attack_damage=100`; `hp_leech_percent.value=55 65 75 85`; `crit_mult.value=0`; `crit_mult.special_bonus_unique_legion_commander_moment_of_courage_crit=+180` |
| `legion_commander_outfight_them` | `radius=1200`; `duration=6.0`; `armor.value=1`; `armor.hero_levelup=+0.1`; `armor.special_bonus_unique_legion_commander_outfight_them_armor=+1`; `ally_factor=50` |
| `legion_commander_intimidate` | `hp_cost_perc=0`; `angle=120`; `radius.value=600`; `radius.affected_by_aoe_increase=1`; `slow_duration=1.0`; `damage=0`; `movement_slow=100`; `debuff_duration.value=4`; `debuff_duration.hero_levelup=+0.1`; `reduction.value=20`; `reduction.hero_levelup=+1`; `stuns.value=0`; `stuns.special_bonus_scepter=0`; `grants_restore_amp.value=0`; `grants_restore_amp.special_bonus_scepter=0` |

Declared hero slots (READ): `Ability1: legion_commander_overwhelming_odds`, `Ability2: legion_commander_press_the_attack`, `Ability3: legion_commander_moment_of_courage`, `Ability4: legion_commander_outfight_them`, `Ability5: generic_hidden`, `Ability6: legion_commander_duel`.

Facets (READ): `legion_commander_stonehall_plate` (deprecated), `legion_commander_spoils_of_war` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `legion_commander_overwhelming_odds` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_NO_TARGET \| DOTA_ABILITY_BEHAVIOR_IGNORE_BACKSWING; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.3 0.3 0.3 0.3; AbilityCastRange=0; AbilityManaCost=90 105 120 135; HasShardUpgrade=1` |
| `legion_commander_press_the_attack` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_FRIENDLY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; AbilityUnitTargetFlags=DOTA_UNIT_TARGET_FLAG_NOT_MAGIC_IMMUNE_ALLIES; SpellImmunityType=SPELL_IMMUNITY_ALLIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityCastPoint=0.2; AbilityCastRange=700; AbilityCooldown=16.0 15.0 14.0 13.0; AbilityManaCost=90; HasScepterUpgrade=1` |
| `legion_commander_moment_of_courage` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; AbilityCooldown=0.3` |
| `legion_commander_outfight_them` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE \| DOTA_ABILITY_BEHAVIOR_FORCE_NO_INNATE_UI \| DOTA_ABILITY_BEHAVIOR_HIDDEN; MaxLevel=1; Innate=1` |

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

RAN `skills_duel_mutes_both_and_taunts_only_the_challenged_target`: Duel mutes both participants. Its challenged target is silenced and taunted; Legion Commander is neither silenced nor taunted.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 6/6 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission | Target a legal enemy hero. The Duel effect pierces debuff immunity, subject to ordinary targeting and spell-block rules. |
| Start | Cancel prior actions and force both participants to attack each other for duration. Mute both participants. Silence and taunt the challenged target; the initiating Legion Commander is not generally silenced or taunted. |
| During | Reject ordinary movement/retarget commands that would replace the forced duel. Keep legal initiating-caster abilities available; item use remains muted. Follow the challenged target’s status-resistance rule for the shared deadline, not two independently drifting duels. |
| End/reward | End on timeout, qualifying participant death or separation of 2000 units. A surviving winner of a qualifying hero Duel receives permanent reward_damage; do not grant rewards for every illusion/copy or secondary linked death. |
| Scepter/talents | A victorious Scepter Legion Commander triggers Press the Attack around herself. Apply the explicit cooldown/reward talents from the data table. Exact Duel/Overwhelming Odds permission, reflected-duel participant roles, simultaneous death, linked clones, banish and Aegis remain UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.
