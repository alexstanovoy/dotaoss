//! Facts about a unit that Dota answers from its own numbers: base statistics, bounties, modifiers, damage clocks,
//! stun and blink estimates, talents.

#![allow(
    clippy::float_arithmetic,
    reason = "the API answers in the engine's floating-point seconds and units"
)]

use crate::engine::{Args, Lua, LuaError, Value, Vm};
use dotaoss_core::rules;
use dotaoss_proto::{Attributes, EntityId, StatusFlags, TalentSlot, UnitKind, UnitView};

use crate::{
    BindingError,
    api::{
        CALL_FUEL,
        abilities::{self, Identity},
        context::{ApiContext, register_named_units, register_unit},
        globals::{boolean, bounded_integer, fixed_f64, integer, seconds},
        null_handles::unit_or_null,
        unit_reads::base_definition,
    },
    state::{State, UnitStatistics},
    vector,
};

/// Health Dota's regeneration formula pays each second for each point of strength.
const HEALTH_REGEN_PER_STRENGTH: f64 = 0.1;
/// Mana Dota's regeneration formula pays each second for each point of intelligence.
const MANA_REGEN_PER_INTELLIGENCE: f64 = 0.05;
/// Ability slots a unit can hold, for pricing a walk over them.
const ABILITY_SLOTS: u64 = 32;
/// Talents in a tier: Dota's bot API names one by a level (tier) and a side.
const TALENT_SIDES: i64 = 2;
/// Tiers of talents: levels 10, 15, 20 and 25.
const TALENT_TIERS: i64 = 4;
/// Items whose attacks bash.
const BASH_ITEMS: [&str; 2] = ["item_basher", "item_abyssal_blade"];
/// Where the Dota modifier that grants the fountain's regeneration is named.
const FOUNTAIN_AURA: &str = "modifier_fountain_aura_buff";

#[derive(Clone, Copy)]
enum Damaged {
    AnyHero,
    Creep,
    Tower,
}

#[derive(Clone, Copy)]
enum Disable {
    Stun,
    Slow,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_units(
        lua,
        context,
        &[
            "GetBaseDamage",
            "GetBaseHealthRegen",
            "GetBaseManaRegen",
            "GetHealthRegenPerStr",
            "GetManaRegenPerInt",
            "GetAcquisitionRange",
            "GetBountyGoldMin",
            "GetBountyGoldMax",
            "GetBountyXP",
            "GetRemainingLifespan",
            "IsFort",
            "IsBlockDisabled",
            "IsEvadeDisabled",
            "IsUnableToMiss",
            "IsSpeciallyDeniable",
            "IsSpeciallyUndeniable",
            "HasMinistunOnAttack",
            "UsingItemBreaksInvisibility",
        ],
        sheet,
    )?;
    register_unit(lua, context, "GetVelocity", velocity)?;
    register_unit(lua, context, "GetModifierList", modifier_list)?;
    register_unit(
        lua,
        context,
        "GetModifierAuxiliaryUnits",
        modifier_auxiliary_units,
    )?;
    register_unit(lua, context, "GetAbilityTarget", ability_target)?;
    register_unit(lua, context, "GetNearbyShrines", nearby_shrines)?;
    register_unit(lua, context, "GetTalent", talent)?;
    register_unit(lua, context, "GetGroundHeight", ground_height)?;
    register_unit(lua, context, "HasBlink", has_blink)?;
    register_unit(lua, context, "HasSilence", has_silence)?;
    register_unit(lua, context, "GetStunDuration", stun_duration)?;
    register_unit(lua, context, "GetSlowDuration", slow_duration)?;
    register_unit(lua, context, "TimeSinceDamagedByAnyHero", damaged_any_hero)?;
    register_unit(lua, context, "TimeSinceDamagedByCreep", damaged_creep)?;
    register_unit(lua, context, "TimeSinceDamagedByTower", damaged_tower)?;
    register_unit(lua, context, "TimeSinceDamagedByHero", damaged_by_hero)?;
    register_unit(lua, context, "TimeSinceDamagedByPlayer", damaged_by_player)
}

/// The statistics a body or a hero's remembered body tells, and the level it is at.
fn statistics_of(state: &State, id: EntityId) -> Option<(UnitStatistics, u8)> {
    let level = state
        .player(id)
        .map(|player| player.level)
        .or_else(|| state.unit(id).map(|unit| unit.level))?;
    state
        .unit(id)
        .map(UnitStatistics::from)
        .or_else(|| state.player(id).and_then(|player| player.statistics))
        .map(|statistics| (statistics, level))
}

/// A regeneration told per tick, as per second. The tick amount is a 16.16 number, which cannot hold a third of a
/// hit point exactly; Dota's own figures have at most three decimals, so the rounding to three recovers them.
fn per_second(per_tick: dotaoss_proto::Fixed) -> f64 {
    (fixed_f64(per_tick) * f64::from(rules::TICKS_PER_SECOND) * 1000.0).round() / 1000.0
}

fn sheet(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        16 + (snapshot.units.len() + snapshot.players.len()) as u64
            + 8 * rules::INVENTORY_SLOTS as u64,
    )?;
    let body = state.unit(id);
    let known = statistics_of(&state, id);
    let value = match name {
        "GetHealthRegenPerStr" => Value::Number(HEALTH_REGEN_PER_STRENGTH),
        "GetManaRegenPerInt" => Value::Number(MANA_REGEN_PER_INTELLIGENCE),
        "IsFort" => Value::Boolean(body.is_some_and(|unit| unit.kind == UnitKind::Ancient)),
        "IsBlockDisabled" | "IsEvadeDisabled" => {
            Value::Boolean(body.is_some_and(|unit| unit.statuses.bits & StatusFlags::BROKEN != 0))
        }
        "IsUnableToMiss" | "IsSpeciallyDeniable" | "IsSpeciallyUndeniable" => Value::Boolean(false),
        "HasMinistunOnAttack" => {
            Value::Boolean(!state.workshop_layout && body.is_some_and(has_ministun))
        }
        "UsingItemBreaksInvisibility" => Value::Boolean(
            body.is_some_and(|unit| unit.statuses.bits & StatusFlags::INVISIBLE != 0),
        ),
        "GetRemainingLifespan" => Value::Number(body.map_or(-1.0, lifespan)),
        _ => {
            let Some((statistics, level)) = known else {
                return vm.results(&[Value::Number(0.0)]);
            };
            Value::Number(number(&state, id, body, statistics, level, name))
        }
    };
    vm.results(&[value])
}

fn number(
    state: &State,
    id: EntityId,
    body: Option<&UnitView>,
    statistics: UnitStatistics,
    level: u8,
    name: &str,
) -> f64 {
    let definition = base_definition(state, id);
    let is_hero = body.map_or_else(
        || state.player(id).is_some(),
        |unit| unit.kind == UnitKind::Hero,
    );
    // Only a hero's attributes pay for damage and regeneration; a body told to the seat as any other unit has none.
    let attributes = if is_hero {
        statistics.attributes
    } else {
        Attributes::default()
    };
    match name {
        "GetBaseDamage" => definition.map_or(0.0, |definition| {
            let least = dotaoss_core::white_damage_least(definition, level, attributes);
            f64::from(least) + fixed_f64(dotaoss_core::base_damage_variance(definition))
        }),
        "GetBaseHealthRegen" => {
            definition.map_or(0.0, |definition| per_second(definition.hp_regen))
                + HEALTH_REGEN_PER_STRENGTH * fixed_f64(attributes.strength)
        }
        "GetBaseManaRegen" => {
            // Dota counts the fountain's share of maximum mana in this figure, and no other aura or item.
            let fountain = body.is_some_and(in_fountain);
            definition.map_or(0.0, |definition| per_second(definition.mana_regen))
                + MANA_REGEN_PER_INTELLIGENCE * fixed_f64(attributes.intelligence)
                + if fountain {
                    f64::from(statistics.max_mana) * f64::from(rules::FOUNTAIN_HEAL_MANA_PCT)
                        / 100.0
                } else {
                    0.0
                }
        }
        "GetAcquisitionRange" => {
            definition.map_or(0.0, |definition| f64::from(definition.acquisition))
        }
        "GetBountyGoldMin" | "GetBountyGoldMax" | "GetBountyXP"
            if body.is_some_and(is_building) =>
        {
            0.0
        }
        "GetBountyGoldMin" | "GetBountyGoldMax" => {
            if is_hero {
                f64::from(dotaoss_core::hero_bounty(i32::from(level), 0, false))
            } else {
                definition.map_or(0.0, |definition| {
                    f64::from(if name == "GetBountyGoldMin" {
                        definition.bounty_gold.min
                    } else {
                        definition.bounty_gold.max
                    })
                })
            }
        }
        "GetBountyXP" => {
            if is_hero {
                // The host is not told a hero's experience: the least its level can hold.
                let held = rules::XP_THRESHOLDS
                    .get(usize::from(level.max(1)) - 1)
                    .copied()
                    .unwrap_or(0);
                f64::from(dotaoss_core::hero_kill_xp(held, 0, i32::from(level)))
            } else {
                definition.map_or(0.0, |definition| f64::from(definition.bounty_xp))
            }
        }
        _ => unreachable!("registered unit fact"),
    }
}

/// A structure's own unit data holds no bounty, whatever the match pays for destroying it (Dota: `0` for a tower and
/// the ancient; the barracks follow by the same rule and were not read).
fn is_building(unit: &UnitView) -> bool {
    matches!(
        unit.kind,
        UnitKind::Tower | UnitKind::Ancient | UnitKind::Barracks
    )
}

fn in_fountain(unit: &UnitView) -> bool {
    unit.effects.iter().any(|effect| {
        dotaoss_core::effect_def(effect.id)
            .is_some_and(|definition| definition.key == FOUNTAIN_AURA)
    })
}

/// Whether the unit's attacks stun for an instant: a carried bash item or a bash ability it has learned.
fn has_ministun(unit: &UnitView) -> bool {
    use dotaoss_proto::AbilityId as A;
    let item = unit
        .items
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| item.mute_left().is_zero())
        .filter_map(|item| dotaoss_core::item_def(item.id))
        .any(|definition| BASH_ITEMS.contains(&definition.key));
    item || unit.abilities.iter().any(|ability| {
        ability.level.is_some_and(|level| level > 0)
            && matches!(
                ability.id,
                A::BASH_OF_THE_DEEP | A::TIME_LOCK | A::GREATER_BASH
            )
    })
}

/// Seconds a unit with a limited life has left; `-1` for one that lives on.
fn lifespan(unit: &UnitView) -> f64 {
    unit.effects
        .iter()
        .filter(|effect| {
            dotaoss_core::effect_def(effect.id).is_some_and(|definition| definition.ends_its_wearer)
        })
        .filter_map(|effect| effect.time.map(|time| time.left))
        .min()
        .map_or(-1.0, |ticks| seconds(ticks.count()))
}

fn velocity(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64)?;
    let estimate = state
        .visible_unit(id)
        .and_then(|known| known.velocity)
        .filter(|estimate| estimate.elapsed_ticks > 0);
    let per_second = |component: dotaoss_proto::Fixed, ticks: u32| {
        fixed_f64(component) * f64::from(rules::TICKS_PER_SECOND) / f64::from(ticks)
    };
    let [x, y] = estimate.map_or([0.0; 2], |estimate| {
        [
            per_second(estimate.delta.x, estimate.elapsed_ticks),
            per_second(estimate.delta.y, estimate.elapsed_ticks),
        ]
    });
    let value = context.vectors.value(vm, [x, y, 0.0])?;
    vm.results(&[value])
}

fn modifier_list(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let table = vm.new_table()?;
    let Some(unit) = state.known_unit(id).filter(|_| state.askable(id)) else {
        return vm.results(&[Value::Table(table)]);
    };
    vm.charge_fuel(8 * unit.unit.effects.len() as u64)?;
    for (index, modifier) in crate::api::modifiers::active_modifiers(&state, &unit.unit).enumerate()
    {
        let Some(key) = modifier.name else {
            continue;
        };
        let name = vm.new_string(key.as_bytes())?;
        vm.raw_set(table, Value::Number((index + 1) as f64), name)?;
    }
    vm.results(&[Value::Table(table)])
}

/// The units a modifier is responsible for. The host's views do not tie a body to the modifier that made it.
fn modifier_auxiliary_units(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
) -> Result<usize, LuaError> {
    let _ = context.receiver(vm, args)?;
    let _ = bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
    vm.charge_fuel(CALL_FUEL)?;
    let table = vm.new_table()?;
    vm.results(&[Value::Table(table)])
}

/// The unit the receiver uses an ability or item on, from the order to the end of the cast. Dota tells it of the
/// asking bot and its allies, never of an enemy, and none for a cast at a point or during a channel. The views do
/// not carry it: the host knows it of the units this team's scripts order.
fn ability_target(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    vm.charge_fuel(CALL_FUEL)?;
    let target = state
        .visible_unit(id)
        .filter(|known| {
            known.unit.team == state.team
                && !known
                    .unit
                    .action
                    .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::Channel)
        })
        .and_then(|known| state.seat_index(known.unit.owner?))
        .and_then(|index| state.bots[index].actions.for_unit(id)?.use_target())
        .filter(|&target| state.askable(target));
    let value = state.handle(vm, target)?;
    vm.results(&[value])
}

/// Shrines of the map around the receiver: Dota 7.42a has none, and the host builds none.
fn nearby_shrines(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let _ = context.receiver(vm, args)?;
    let _ = vector::number(vm, args, 1)?;
    let _ = boolean(vm, args, 2)?;
    vm.charge_fuel(CALL_FUEL)?;
    let table = vm.new_table()?;
    vm.results(&[Value::Table(table)])
}

/// `GetTalent(tier, side)`: the talent a hero's tree holds at a tier (1 to 4) and side (0 or 1). Dota 7.42a answers
/// one slot early (its tier-one first side is `nil`); the host answers the tree as named.
fn talent(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let tier = integer(vm, args, 1)?;
    let side = integer(vm, args, 2)?;
    let mut state = context.state.borrow_mut();
    vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
    let in_tree = (1..=TALENT_TIERS).contains(&tier) && (0..TALENT_SIDES).contains(&side);
    let identity = in_tree
        .then(|| u8::try_from((tier - 1) * TALENT_SIDES + side).ok())
        .flatten()
        .and_then(TalentSlot::new)
        .map(|slot| Identity::Talent { unit: id, slot })
        .filter(|&identity| abilities::valid(&state, identity));
    let value = abilities::handle(vm, &mut state, identity)?;
    vm.results(&[value])
}

/// The height of the ground under the receiver, in map units. The map tells whole levels of ground, 128 units apart:
/// Dota's fountain, three levels up, stands at 384 and its lanes at 256.
fn ground_height(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + snapshot.units.len() as u64)?;
    let height = state.askable_position(id).map_or(0.0, |at| {
        128.0 * f64::from(snapshot.statics.ground_tier(at))
    });
    vm.results(&[Value::Number(height)])
}

/// Whether an ability or item of the unit is what `wanted` names, and (with `available`) can be used now.
fn can_use(unit: &UnitView, available: bool, wanted: impl Fn(&str) -> bool) -> bool {
    can_use_ability_only(unit, available, &wanted)
        || unit
            .items
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .enumerate()
            .any(|(slot, item)| {
                item.as_ref().is_some_and(|item| {
                    dotaoss_core::item_def(item.id).is_some_and(|definition| wanted(definition.key))
                        && (!available
                            || u8::try_from(slot)
                                .ok()
                                .and_then(dotaoss_proto::ItemSlot::new)
                                .is_some_and(|slot| {
                                    dotaoss_bot_sdk::estimate::fully_castable(
                                        dotaoss_core::admission::item_readiness(unit, slot, item),
                                    )
                                }))
                })
            })
}

fn can_use_ability_only(unit: &UnitView, available: bool, wanted: impl Fn(&str) -> bool) -> bool {
    unit.abilities.iter().any(|view| {
        view.level.is_some_and(|level| level > 0)
            && dotaoss_core::ability_def(view.id).is_some_and(|definition| wanted(definition.key))
            && (!available
                || dotaoss_bot_sdk::estimate::fully_castable(
                    dotaoss_core::admission::ability_readiness(unit, view),
                ))
    })
}

fn workshop_blink_key(key: &str) -> bool {
    matches!(key, "antimage_blink" | "queenofpain_blink")
}

fn workshop_silence_key(key: &str) -> bool {
    matches!(
        key,
        "death_prophet_silence"
            | "disruptor_static_storm"
            | "doom_bringer_doom"
            | "drow_ranger_wave_of_silence"
            | "earth_spirit_geomagnetic_grip"
            | "night_stalker_crippling_fear"
            | "puck_waning_rift"
            | "riki_smoke_screen"
            | "silencer_global_silence"
    )
}

fn has_blink(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    has_kind(
        context,
        vm,
        args,
        |key| key.contains("blink"),
        workshop_blink_key,
    )
}

/// How a single learned ability contributes to Dota 7.42a's `GetStunDuration` / `GetSlowDuration`.
#[derive(Clone, Copy)]
enum DisableSpec {
    Key(&'static str),
    Sum(&'static str, &'static str),
    Mid(&'static str, &'static str),
    StrAgiLerp(&'static str, &'static str),
    Const(f64),
}

fn disable_spec(kind: Disable, key: &str) -> Option<DisableSpec> {
    use DisableSpec as S;
    match kind {
        Disable::Stun => Some(match key {
            "alchemist_unstable_concoction" => S::Key("max_stun"),
            "ancient_apparition_cold_feet" => S::Key("stun_duration"),
            "axe_berserkers_call" => S::Key("duration"),
            "bane_fiends_grip" => S::Key("AbilityChannelTime"),
            "batrider_flaming_lasso" => S::Key("duration"),
            "beastmaster_primal_roar" => S::Key("duration"),
            "chaos_knight_chaos_bolt" => S::Key("stun_max"),
            "crystal_maiden_frostbite" => S::Key("duration"),
            "doom_bringer_infernal_blade" => S::Key("ministun_duration"),
            "dragon_knight_dragon_tail" => S::Key("stun_duration"),
            "earthshaker_fissure" => S::Key("stun_duration"),
            "elder_titan_echo_stomp" => S::Sum("initial_stun_duration", "sleep_duration"),
            "faceless_void_chronosphere" => S::Key("duration"),
            "gyrocopter_homing_missile" => S::Key("stun_duration"),
            "kunkka_torrent" => S::Key("stun_duration"),
            "legion_commander_duel" => S::Key("duration"),
            "leshrac_split_earth" => S::Key("duration"),
            "lion_impale" => S::Key("duration"),
            "luna_lucent_beam" => S::Key("stun_duration"),
            "magnataur_reverse_polarity" => S::Key("hero_stun_duration"),
            "medusa_stone_gaze" => S::Key("stone_duration"),
            "meepo_earthbind" => S::Key("duration"),
            "mirana_arrow" => S::Mid("arrow_min_stun", "arrow_max_stun"),
            "morphling_adaptive_strike_agi" => S::StrAgiLerp("stun_min", "stun_max"),
            "naga_siren_song_of_the_siren" => S::Key("duration"),
            "nyx_assassin_impale" => S::Key("duration"),
            "obsidian_destroyer_astral_imprisonment" => S::Key("prison_duration"),
            "ogre_magi_fireblast" => S::Key("stun_duration"),
            "oracle_fortunes_end" => S::Key("maximum_purge_duration"),
            "puck_dream_coil" => S::Key("coil_stun_duration"),
            "pudge_dismember" => S::Key("AbilityChannelTime"),
            "rattletrap_hookshot" => S::Key("duration"),
            "rubick_telekinesis" => S::Key("lift_duration"),
            "sandking_burrowstrike" => S::Key("burrow_duration"),
            "shadow_demon_disruption" => S::Key("disruption_duration"),
            "shadow_shaman_shackles" => S::Key("channel_time"),
            "skeleton_king_hellfire_blast" => S::Key("blast_stun_duration"),
            "sven_storm_bolt" => S::Key("bolt_stun_duration"),
            "tiny_avalanche" => S::Key("total_duration"),
            "tusk_snowball" => S::Key("stun_duration"),
            "vengefulspirit_magic_missile" => S::Key("magic_missile_stun"),
            "visage_stone_form_self_cast" | "visage_summon_familiars_stone_form" => {
                S::Key("stun_duration")
            }
            "warlock_rain_of_chaos" => S::Key("stun_duration"),
            "windrunner_shackleshot" => S::Key("stun_duration"),
            "winter_wyvern_winters_curse" => S::Key("duration"),
            _ => return None,
        }),
        Disable::Slow => Some(match key {
            "abyssal_underlord_pit_of_malice" => S::Key("ensnare_duration"),
            "axe_battle_hunger" => S::Key("duration"),
            "batrider_sticky_napalm" => S::Key("duration"),
            "brewmaster_cinder_brew" => S::Key("duration"),
            "bristleback_viscous_nasal_goo" => S::Key("goo_duration"),
            "crystal_maiden_crystal_nova" => S::Key("duration"),
            "dazzle_poison_touch" => S::Key("duration"),
            "disruptor_kinetic_field" => S::Key("duration"),
            "drow_ranger_frost_arrows" => S::Key("AbilityDuration"),
            "elder_titan_earth_splitter" => S::Key("slow_duration"),
            "ember_spirit_searing_chains" => S::Key("duration"),
            "faceless_void_time_dilation" => S::Key("duration"),
            "furion_sprout" => S::Key("duration"),
            "huskar_life_break" => S::Key("AbilityDuration"),
            "jakiro_dual_breath" => S::Key("AbilityDuration"),
            "leshrac_lightning_storm" => S::Key("slow_duration"),
            "lich_frost_nova" => S::Key("AbilityDuration"),
            "life_stealer_open_wounds" => S::Key("duration"),
            "lion_voodoo" => S::Key("duration"),
            "magnataur_skewer" => S::Key("slow_duration"),
            "medusa_stone_gaze" => S::Key("duration"),
            "naga_siren_ensnare" => S::Key("duration"),
            "night_stalker_void" => S::Key("duration_day"),
            "ogre_magi_ignite" => S::Key("duration"),
            "phantom_assassin_stifling_dagger" => S::Key("duration"),
            "phoenix_icarus_dive" => S::Key("burn_duration"),
            "primal_beast_uproar" => S::Key("slow_duration"),
            "pugna_decrepify" => S::Key("AbilityDuration"),
            "riki_smoke_screen" => S::Const(1.0),
            "shadow_demon_demonic_purge" => S::Key("AbilityDuration"),
            "shredder_chakram" => S::Const(5.0),
            "silencer_curse_of_the_silent" => S::Key("duration"),
            "slark_pounce" => S::Key("leash_duration"),
            "sniper_shrapnel" => S::Key("duration"),
            "storm_spirit_electric_vortex" => S::Key("AbilityDuration"),
            "terrorblade_reflection" => S::Key("illusion_duration"),
            "tidehunter_gush" => S::Key("AbilityDuration"),
            "treant_overgrowth" => S::Key("duration"),
            "troll_warlord_whirling_axes_ranged" => S::Key("axe_slow_duration"),
            "undying_tombstone" => S::Key("duration"),
            "ursa_earthshock" => S::Key("AbilityDuration"),
            "venomancer_venomous_gale" => S::Key("duration"),
            "viper_poison_attack" => S::Key("duration"),
            "visage_grave_chill" => S::Key("chill_duration"),
            "warlock_upheaval" => S::Key("duration"),
            "winter_wyvern_arctic_burn" => S::Key("duration"),
            _ => return None,
        }),
    }
}

fn eval_disable(
    unit: &UnitView,
    id: dotaoss_proto::AbilityId,
    level: u8,
    spec: DisableSpec,
) -> f64 {
    let val = |key: &str| {
        dotaoss_bot_sdk::ability_value(id, level, key)
            .filter(|duration| duration.0 > 0)
            .map_or(0.0, |duration| f64::from(duration.0) / 1000.0)
    };
    match spec {
        DisableSpec::Key(key) => val(key),
        DisableSpec::Sum(a, b) => val(a) + val(b),
        DisableSpec::Mid(a, b) => (val(a) + val(b)) * 0.5,
        DisableSpec::StrAgiLerp(lo, hi) => {
            let min = val(lo);
            let max = val(hi);
            let str_raw = unit.attributes.strength.raw.max(1);
            let agi_raw = unit.attributes.agility.raw.max(1);
            let share = (f64::from(str_raw) / f64::from(agi_raw) - 0.5).clamp(0.0, 1.0);
            min + (max - min) * share
        }
        DisableSpec::Const(seconds) => seconds,
    }
}

fn is_silence_key(key: &str) -> bool {
    key.contains("silence")
        || matches!(
            key,
            "bloodseeker_blood_bath"
                | "disruptor_static_storm"
                | "doom_bringer_doom"
                | "earth_spirit_geomagnetic_grip"
                | "grimstroke_ink_creature"
                | "huskar_inner_fire"
                | "kez_talon_toss"
                | "muerta_the_calling"
                | "night_stalker_crippling_fear"
                | "puck_waning_rift"
                | "riki_smoke_screen"
                | "silencer_last_word"
                | "skywrath_mage_ancient_seal"
                | "item_orchid"
                | "item_bloodthorn"
        )
}

fn has_silence(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    has_kind(context, vm, args, is_silence_key, workshop_silence_key)
}

fn has_kind(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    wanted: impl Fn(&str) -> bool,
    workshop_wanted: impl Fn(&str) -> bool,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let available = boolean(vm, args, 1)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        16 + (snapshot.units.len() + snapshot.players.len()) as u64
            + 16 * rules::INVENTORY_SLOTS as u64,
    )?;
    let answer = state
        .known_unit(id)
        .filter(|_| state.askable(id))
        .is_some_and(|known| {
            if state.workshop_layout {
                can_use_ability_only(&known.unit, available, workshop_wanted)
            } else {
                can_use(&known.unit, available, wanted)
            }
        });
    vm.results(&[Value::Boolean(answer)])
}

fn stun_duration(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    disable_duration(context, vm, args, Disable::Stun)
}

fn slow_duration(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    disable_duration(context, vm, args, Disable::Slow)
}

/// The seconds of stun or slow the unit's abilities could land: the sum of each learned ability's
/// stun or slow duration key. Dota answers `-1` for anything that is not a hero.
fn disable_duration(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    kind: Disable,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let available = boolean(vm, args, 1)?;
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        16 + (snapshot.units.len() + snapshot.players.len()) as u64 + 32 * ABILITY_SLOTS,
    )?;
    let value = match state.known_unit(id).filter(|_| state.askable(id)) {
        Some(known) if known.unit.kind == UnitKind::Hero => {
            let unit = &known.unit;
            unit.abilities
                .iter()
                .filter(|view| {
                    !available
                        || view.passive
                        || dotaoss_bot_sdk::estimate::fully_castable(
                            dotaoss_core::admission::ability_readiness(unit, view),
                        )
                })
                .filter_map(|view| {
                    let level = view.level.filter(|&level| level > 0)?;
                    let key = dotaoss_core::ability_def(view.id)?.key;
                    let spec = disable_spec(kind, key)?;
                    Some(eval_disable(unit, view.id, level, spec))
                })
                .fold(0.0_f64, f64::max)
        }
        Some(_) => -1.0,
        None => 0.0,
    };
    vm.results(&[Value::Number(value)])
}

fn damaged_any_hero(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    since_damage(context, vm, args, Damaged::AnyHero)
}

fn damaged_creep(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    since_damage(context, vm, args, Damaged::Creep)
}

fn damaged_tower(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    since_damage(context, vm, args, Damaged::Tower)
}

/// Seconds since the receiver last took damage from the kind of source: what the engine clock reads when it
/// never has, and `-1` for anything that is not a hero.
fn since_damage(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    from: Damaged,
) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let source = match from {
        Damaged::AnyHero => dotaoss_bot_sdk::DamageSource::Hero(None),
        Damaged::Creep => dotaoss_bot_sdk::DamageSource::Creep,
        Damaged::Tower => dotaoss_bot_sdk::DamageSource::Tower,
    };
    answer_since(context, vm, id, source)
}

fn answer_since(
    context: &ApiContext,
    vm: &mut Vm,
    id: EntityId,
    source: dotaoss_bot_sdk::DamageSource,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(16 + (snapshot.units.len() + snapshot.players.len()) as u64)?;
    let value = match state.known_unit(id).filter(|_| state.askable(id)) {
        Some(known) if known.unit.kind == UnitKind::Hero => {
            let last = known.recent_damage.last(source).unwrap_or(0);
            seconds(snapshot.tick.saturating_sub(last))
        }
        Some(_) => -1.0,
        None => 0.0,
    };
    vm.results(&[Value::Number(value)])
}

fn damaged_by_hero(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let attacker = unit_or_null(context, vm, args, 1)?;
    let slot = attacker.and_then(|attacker| {
        let state = context.state.borrow();
        state
            .player(attacker)
            .map(|player| player.slot)
            .or_else(|| state.unit(attacker).and_then(|unit| unit.owner))
    });
    match slot {
        Some(slot) => answer_since(
            context,
            vm,
            id,
            dotaoss_bot_sdk::DamageSource::Hero(Some(slot)),
        ),
        None => vm.results(&[Value::Number(0.0)]),
    }
}

fn damaged_by_player(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let id = context.receiver(vm, args)?;
    let pid = bounded_integer(vm, args, 1, i32::MIN, i32::MAX)?;
    let slot = {
        let state = context.state.borrow();
        let snapshot = state.snapshot(vm)?;
        vm.charge_fuel(16 + snapshot.players.len() as u64)?;
        snapshot
            .players
            .iter()
            .find(|row| crate::api::players::engine_id(snapshot, row.slot) == Some(pid))
            .map(|row| row.slot)
    };
    match slot {
        Some(slot) => answer_since(
            context,
            vm,
            id,
            dotaoss_bot_sdk::DamageSource::Hero(Some(slot)),
        ),
        None => vm.results(&[Value::Number(0.0)]),
    }
}
