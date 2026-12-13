# False Promise — Dota 7.42a / build 6997

Ability key: `oracle_false_promise`. Source READ: `scripts/npc/heroes/npc_dota_hero_oracle.txt` in the installed build’s `pak01_dir.vpk`.

Status: data values are READ. Behavior is RAN only where a named executed scenario is cited; other runtime clauses and edge cases are UNVERIFIED.

## Cast and data values (READ)

| key | exact value |
|---|---|
| `AbilityType` | `ABILITY_TYPE_ULTIMATE` |
| `AbilityBehavior` | `DOTA_ABILITY_BEHAVIOR_UNIT_TARGET` |
| `AbilityUnitTargetTeam` | `DOTA_UNIT_TARGET_TEAM_FRIENDLY` |
| `AbilityUnitTargetType` | `DOTA_UNIT_TARGET_HERO` |
| `SpellImmunityType` | `SPELL_IMMUNITY_ALLIES_YES` |
| `SpellDispellableType` | `SPELL_DISPELLABLE_NO` |
| `AbilityCastRange` | `800 850 900` |
| `AbilityCastPoint` | `0.3` |
| `AbilityManaCost` | `125 175 225` |
| `AbilityValues.duration.value` | `7 8.5 10` |
| `AbilityValues.duration.special_bonus_unique_oracle` | `+1.5` |
| `AbilityValues.radius.value` | `400` |
| `AbilityValues.radius.affected_by_aoe_increase` | `1` |
| `AbilityValues.AbilityCooldown.value` | `110 85 60` |
| `AbilityValues.AbilityCooldown.special_bonus_unique_oracle_6` | `-20` |
| `AbilityValues.bonus_armor.special_bonus_unique_oracle_9` | `+8` |
| `AbilityValues.heal_amp_pct.value` | `100` |

## Related definitions and linked values (READ)

Presence in the data file does not establish membership in the active kit; the declared slot list below does not prove every live swap or upgrade gate. Runtime effects remain UNVERIFIED.

| ability | values |
|---|---|
| `oracle_fortunes_end` | `channel_time.value=2.5`; `damage.value=100 160 220 280`; `bolt_speed=1200`; `minimum_purge_duration.value=0.75`; `minimum_purge_duration.special_bonus_unique_oracle_2=+0.5`; `maximum_purge_duration.value=2.75`; `maximum_purge_duration.special_bonus_unique_oracle_2=+0.5`; `radius.value=350`; `radius.affected_by_aoe_increase=1`; `radius.special_bonus_unique_oracle_3=+100`; `damage_per_buff.value=0`; `heal_per_debuff.value=0`; `purge_constantly.special_bonus_unique_oracle_7==1` |
| `oracle_fates_edict` | `duration.value=3.5 4.0 4.5 5.0`; `magic_damage_resistance_pct_tooltip.value=100` |
| `oracle_purifying_flames` | `damage=90 180 270 360`; `heal_per_second=15 25 35 45`; `total_heal_tooltip=150 250 350 450`; `duration=10`; `tick_rate=0.1`; `damage_modifier.value=1`; `damage_modifier.special_bonus_unique_oracle_8=+25%`; `AbilityCooldown.value=2.5`; `AbilityCooldown.special_bonus_unique_oracle_5=-1` |
| `oracle_rain_of_destiny` | `radius.value=650`; `radius.affected_by_aoe_increase=1`; `duration=10`; `damage.value=30`; `damage.CalculateSpellDamageTooltip=1`; `tick_rate=1.0`; `heal_amp=15` |
| `oracle_diviners_deck` | `enabled.value=0`; `enabled.special_bonus_scepter=+1`; `duration=90`; `spell_amplification=40`; `gold_bonus_pct=100`; `int_bonus_pct=150`; `heal_amplification=40`; `barrier_amount=400`; `barrier_restore_time=7.0` |
| `oracle_clairvoyant_curse` | `spell_amplification=1.0` |
| `oracle_clairvoyant_cure` | `heal_amplification=0.75` |

Declared hero slots (READ): `Ability1: oracle_fortunes_end`, `Ability2: oracle_fates_edict`, `Ability3: oracle_purifying_flames`, `Ability4: oracle_rain_of_destiny`, `Ability5: oracle_diviners_deck`, `Ability6: oracle_false_promise`, `Ability7: oracle_prognosticate`.

Facets (READ): `oracle_facet_dmg`, `oracle_facet_heal`.

## Linked action cast declarations (READ)

Only keys present in the installed hero definitions are listed. Missing declarations and live swap/upgrade gates remain UNVERIFIED; these rows do not supply engine defaults.

| action | declarations |
|---|---|
| `oracle_fortunes_end` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET \| DOTA_ABILITY_BEHAVIOR_AOE \| DOTA_ABILITY_BEHAVIOR_CHANNELLED \| DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_BOTH; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0; AbilityCastRange=850; AbilityCooldown=18 14 10 6; AbilityManaCost=80` |
| `oracle_fates_edict` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_ENEMY \| DOTA_UNIT_TARGET_TEAM_FRIENDLY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; AbilityUnitTargetFlags=DOTA_UNIT_TARGET_FLAG_NOT_MAGIC_IMMUNE_ALLIES; SpellImmunityType=SPELL_IMMUNITY_ALLIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityCastPoint=0.3; AbilityCastRange=700; AbilityCooldown=14 12 10 8; AbilityManaCost=70` |
| `oracle_purifying_flames` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_UNIT_TARGET; AbilityUnitTargetTeam=DOTA_UNIT_TARGET_TEAM_FRIENDLY \| DOTA_UNIT_TARGET_TEAM_ENEMY; AbilityUnitTargetType=DOTA_UNIT_TARGET_HERO \| DOTA_UNIT_TARGET_BASIC; AbilityUnitTargetFlags=DOTA_UNIT_TARGET_FLAG_NOT_MAGIC_IMMUNE_ALLIES; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; SpellDispellableType=SPELL_DISPELLABLE_YES; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.10; AbilityCastRange=850; AbilityManaCost=60 65 70 75` |
| `oracle_rain_of_destiny` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_POINT \| DOTA_ABILITY_BEHAVIOR_AOE; SpellImmunityType=SPELL_IMMUNITY_ENEMIES_NO; AbilityUnitDamageType=DAMAGE_TYPE_MAGICAL; AbilityCastPoint=0.2; AbilityCastRange=650; AbilityCooldown=40; AbilityManaCost=150; MaxLevel=1` |
| `oracle_diviners_deck` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE; SpellDispellableType=SPELL_DISPELLABLE_NO; MaxLevel=1; HasScepterUpgrade=1` |
| `oracle_prognosticate` | `AbilityBehavior=DOTA_ABILITY_BEHAVIOR_PASSIVE \| DOTA_ABILITY_BEHAVIOR_SKIP_FOR_KEYBINDS \| DOTA_ABILITY_BEHAVIOR_INNATE_UI; MaxLevel=1; Innate=1` |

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

RAN `skills_false_promise_defers_lethal_damage_until_expiration`: A 1000 pure damage hit against the staged 100-HP ally does not kill during False Promise. The ally dies after the rank-one promise expires.

Native: passing (`scratch/basics-2-dotaoss.log`). Live Dota: 4/4 recorded assertions pass (`scratch/basics-2-dota.json`). This verifies only the listed contract; the remaining interaction matrix stays UNVERIFIED.

## State machine and interaction contract

The following clauses paraphrase the installed descriptions/notes and the candidate implementation contract. They are **UNVERIFIED except for the specific behaviors linked to RAN scenarios elsewhere in this file**; a data declaration alone is not an oracle result.

| stage / decision | rule |
|---|---|
| Admission/start | Select a legal allied hero, including a debuff-immune ally. At cast commitment apply a strong debuff dispel and attach the promise ledger for duration; the buff does not by itself make the hero invulnerable. |
| Damage | When damage is received, evaluate the ordinary mitigation/barrier pipeline at that time, then defer the remaining damage into the ledger. Preserve lethal versus nonlethal costs and relevant attacker/inflictor attribution. |
| Healing | Defer incoming healing and regeneration into the same promise ledger. Use the listed healing amplification; do not treat temporary visible health as already restored by deferred heals. |
| Settlement | At expiry compare amplified stored healing with stored damage. Heal a positive balance or apply the appropriate net damage; settlement must respect the intended nonlethal component. If the target is invulnerable/out of the game, settle when it is again vulnerable rather than dropping the ledger. |
| Persistence/interactions | Caster death, recast ledger merging, target death/execution, anti-heal, heal amplification, HP removal and barrier ordering need explicit cases. Holy Locket amplifying the positive settlement is already an open catalogued discrepancy, not a new finding. |
| Upgrade | The current Scepter provides Diviner’s Deck rather than an invented legacy False Promise upgrade. Its random card outcomes are not deterministic engine divergences merely because two seeded engines draw different cards. Talents and those card interactions remain individually UNVERIFIED. |

Facet resources may include legacy/deprecated entries. Selection and non-default facet behavior are UNVERIFIED by this scenario setup. Unlisted item/ability pairings remain UNVERIFIED rather than silently inheriting another spell’s exceptions.

## Additional executed interactions

| scenario | behavior and live result |
|---|---|
| `skills_extra_false_promise_accepts_a_debuff_immune_ally` | RAN: An active BKB ally receives False Promise and remains debuff immune. 2/2 recorded assertions pass; `scratch/extras-1-dota.json`. |

## Verified target-admission discrepancy

RAN `skills_dotaoss_bug_false_promise_refuses_an_invulnerable_ally`: an invulnerable allied Sven is not a legal False Promise target. Dota keeps the cooldown exactly zero; all three recorded assertions pass in `scratch/exact-zero-dota.json`. DotaOSS accepts the ally and fails the zero-cooldown assertion (`scratch/zero-cooldown-red-dotaoss.log`). Root READ: `crates/dotaoss_server/src/game/systems/oracle.rs:540` uses a custom allied-hero admission path without checking invulnerability.

## Additional admission and lifetime checks

| scenario | executed rule |
|---|---|
| `skills_edges_culling_blade_executes_through_false_promise` | RAN both engines: False Promise does not delay Culling Blade’s low-health execution. Live 3/3 assertions pass; `scratch/exact-zero-dota.json`. |
