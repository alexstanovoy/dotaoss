# Holy Persuasion — Dota 7.42a / build 6997

Ability key: `chen_holy_persuasion`. Source READ: `scripts/npc/heroes/npc_dota_hero_chen.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET  /  DOTA_ABILITY_BEHAVIOR_DONT_RESUME_ATTACK` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_BOTH` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ENEMIES_YES` |
| `HasShardUpgrade` | `1` |
| `AbilityCastPoint` | `0.3` |
| `AbilityCastRange` | `600` |
| `AbilityCooldown` | `15` |
| `AbilityManaCost` | `110 130 150 170` |
| `AbilityValues.max_units` | `1 2 3 4` |
| `AbilityValues.level_req` | `3 4 5 6` |
| `AbilityValues.gold_pct` | `25 50 75 100` |
| `AbilityValues.current_hp_pct_tooltip.value` | `0` |
| `AbilityValues.creep_ability_level.value` | `0` |
| `AbilityValues.creep_ability_level.special_bonus_shard` | `=2` |
| `AbilityValues.unsummon_time` | `3.0` |
| `AbilityValues.unsummon_cooldown_reduction` | `12.0` |
| `AbilityValues.teleport_delay` | `6 5 4 3` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `chen_penitence` | `duration=5 6 7 8`; `speed=1400`; `bonus_movement_speed.value=-12 -18 -24 -30`; `bonus_movement_speed.special_bonus_unique_chen_8=-15`; `bonus_attack_speed=20 40 60 80`; `damage.value=60 120 180 240`; `damage.special_bonus_unique_chen_11=+75`; `self_attack_range_bonus=0` |
| `chen_test_of_faith` | `damage_min.value=50 100 150 200`; `damage_max.value=100 200 300 400`; `heal_min.value=25 50 75 100`; `heal_max.value=50 100 150 200` |
| `chen_divine_favor` | `armor=0`; `heal_rate=1.5 3 4.5 6`; `aura_radius.value=1200`; `aura_radius.affected_by_aoe_increase=1`; `AbilityCastRange=1200`; `duration=6`; `bonus_armor=5 10 15 20`; `heal_amp.value=5 10 15 20`; `heal_amp.special_bonus_unique_chen_divine_favor_healing=+15`; `creep_bonus=1` |
| `chen_test_of_faith_teleport` | `hero_teleport_delay.value=6.0 5.0 4.0 3.0` |
| `chen_martyrdom` | `speed=1000`; `current_hp_pct=20.0`; `base_value=25`; `heal_factor=50` |
| `chen_hand_of_god` | `AbilityCooldown.value=150 130 110`; `AbilityCooldown.special_bonus_scepter=-40`; `heal_amount.value=200 300 400`; `hot_duration=10`; `heal_per_second.value=20 30 40`; `ancient_creeps_scepter.special_bonus_shard=1 2 3`; `does_purge.special_bonus_unique_chen_12=+1`; `full_heal_on_chen_and_creeps.special_bonus_unique_chen_2==1`; `AbilityChannelTime.special_bonus_scepter==6`; `debuff_immune_radius.special_bonus_scepter==800`; `debuff_immune_radius.affected_by_aoe_increase=1`; `debuff_immune_resist.special_bonus_scepter=60`; `nearby_hot_boost.special_bonus_scepter=200` |
| `chen_zealot` | `zealots=1`; `AbilityCooldown.value=60`; `AbilityCooldown.hero_levelup=-1`; `health_min.value=400`; `health_min.hero_levelup=+50`; `health_min.special_bonus_unique_chen_4=+1300`; `movement_speed_bonus.value=5`; `movement_speed_bonus.hero_levelup=2`; `damage_bonus.value=5`; `damage_bonus.hero_levelup=2`; `damage_bonus.special_bonus_unique_chen_5=+12`; `damage.hero_levelup=2`; `damage.special_bonus_unique_chen_zealot=+25%`; `bonus_hp.value=0`; `bonus_hp.special_bonus_unique_chen_zealot=+25` |

Declared hero slots (READ): `Ability1: chen_penitence`, `Ability2: chen_holy_persuasion`, `Ability3: chen_divine_favor`, `Ability4: chen_zealot`, `Ability5: generic_hidden`, `Ability6: chen_hand_of_god`.

Facets (READ): `chen_centaur_convert` (deprecated), `chen_wolf_convert` (deprecated), `chen_hellbear_convert` (deprecated), `chen_troll_convert` (deprecated), `chen_satyr_convert` (deprecated), `chen_frog_convert` (deprecated).

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `chen_penitence` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_PURE; AbilityCastPoint=0.3 0.3 0.3 0.3; AbilityCastRange=800; AbilityCooldown=20 17 14 11; AbilityManaCost=80 90 100 110` |
| `chen_divine_favor` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_FRIENDLY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; AbilityUnitTargetFlags=DOTA_UNIT_TARGET_FLAG_NOT_MAGIC_IMMUNE_ALLIES; SpellImmunityType=SPELL_IMMUNITY_ALLIES_YES; SpellDispellableType=SPELL_DISPELLABLE_NO; AbilityCastPoint=0.2; AbilityCooldown=20 18 16 14 ; AbilityManaCost=75` |
| `chen_zealot` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET; AbilityCastPoint=0.3; AbilityManaCost=0; MaxLevel=1; Innate=1` |
| `chen_hand_of_god` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_NO_TARGET; AbilityType=ABILITY_TYPE_ULTIMATE; SpellImmunityType=SPELL_IMMUNITY_ALLIES_YES; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityCastPoint=0.3 0.3 0.3; AbilityManaCost=200 300 400; HasScepterUpgrade=1` |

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

RAN `skills_holy_persuasion_converts_a_lane_creep_and_applies_its_modifier`: Rank-one Holy Persuasion at hero level one converts a normal enemy melee lane creep and applies modifier_chen_holy_persuasion. Mid-scenario unit creation must complete its native server tick before a dependent cast in the oracle.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 1/1 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission | Select an eligible enemy/neutral creep whose level does not exceed level_req. Shard permits Ancients; the Ancient quota depends on Hand of God’s rank. Treat Ancient and ordinary quotas separately. |
| Conversion | Keep the same unit entity, change team/control to Chen, apply its controlled-unit bonuses and fully restore its mana. Grant Chen gold_pct percent of the creep bounty. A full quota replaces the oldest unit in that quota group. |
| Controlled stats | Use Zealot’s current hero-level-scaled controlled health, movement and damage/spell bonuses. The health_min label versus absolute-health replacement behavior needs an explicit semantic ruling; this document does not turn that label alone into a new accepted bug. |
| Self recall | Casting on Chen queues his controlled creeps to teleport after teleport_delay and uses the reduced self/unsummon cooldown. Self-casting with no converts is a pre-existing catalogued cooldown bug and is not re-reported. |
| Dismissal | An owned convert can be dismissed globally after unsummon_time without qualifying hostile hero/unit damage. Damage during the relevant recall/dismissal window cancels or locks that unit’s action according to the rule; caster-versus-creep damage attribution remains UNVERIFIED. |
| Persistence | Converted units retain their identities, creep abilities and command legality. Shard upgrades some creep abilities. Owner death, stolen/overwritten custody, illusion/creep-hero eligibility, creep spell immunity, auras and exact bounty rounding remain UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_persuaded_creeps_survive_chens_death` | RAN both engines: The persuaded creep remains alive with Holy Persuasion after Chen dies. Live 3/3 assertions pass; `scratch/edges-dota.json`. |
