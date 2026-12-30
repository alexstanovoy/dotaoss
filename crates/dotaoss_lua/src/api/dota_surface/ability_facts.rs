//! Ability and item facts the base ability surface lacks.

use crate::engine::{Args, Lua, LuaError, Value, Vm};

use crate::{
    BindingError,
    api::{
        abilities::{self, Identity},
        context::{ApiContext, register_abilities, register_named_abilities},
    },
};

/// Sorted ability keys for which Dota 7.42a (build 6997, 127-hero sweep) answers `IsStealable() == false`.
const NOT_STEALABLE: [&str; 87] = [
    "ancient_apparition_chilling_touch",
    "bane_nightmare_end",
    "batrider_sticky_napalm_application_damage",
    "brewmaster_drunken_brawler",
    "bristleback_bristleback",
    "chaos_knight_armageddon",
    "chaos_knight_armageddons_flank_end",
    "chen_divine_favor",
    "chen_zealot",
    "clinkz_searing_arrows",
    "crystal_maiden_freezing_field_stop",
    "dawnbreaker_converge",
    "dazzle_through_the_realm",
    "doom_bringer_infernal_blade",
    "drow_ranger_frost_arrows",
    "earth_spirit_stone_caller",
    "enchantress_impetus",
    "faceless_void_time_walk_reverse",
    "huskar_burning_spear",
    "invoker_exort",
    "invoker_invoke",
    "invoker_quas",
    "invoker_wex",
    "jakiro_liquid_fire",
    "jakiro_liquid_ice",
    "kez_switch_weapons",
    "kunkka_tidebringer",
    "largo_song_double_time",
    "largo_song_fight_song",
    "largo_song_good_vibrations",
    "lich_death_charge",
    "marci_special_delivery",
    "mars_bulwark",
    "medusa_split_shot",
    "meepo_divided_we_stand",
    "meepo_fling_release",
    "monkey_king_mischief",
    "monkey_king_transfiguration",
    "monkey_king_untransform",
    "morphling_morph_replicate",
    "morphling_replicate",
    "muerta_gunslinger",
    "naga_siren_reel_in",
    "naga_siren_rip_tide",
    "naga_siren_song_of_the_siren_cancel",
    "obsidian_destroyer_arcane_orb",
    "omniknight_hammer_of_purity",
    "oracle_diviners_deck",
    "phantom_lancer_phantom_edge",
    "phoenix_sun_ray_stop",
    "phoenix_sun_ray_toggle_move",
    "puck_ethereal_jaunt",
    "pugna_oblivion_savant",
    "rattletrap_jetpack_toggle",
    "ringmaster_empty_souvenir",
    "ringmaster_funhouse_mirror",
    "ringmaster_strongman_tonic",
    "ringmaster_summon_unicycle",
    "ringmaster_tame_the_beasts_crack",
    "ringmaster_whoopee_cushion",
    "rubick_empty1",
    "rubick_empty2",
    "rubick_fade_bolt",
    "rubick_hidden1",
    "rubick_hidden2",
    "rubick_hidden3",
    "rubick_hidden4",
    "rubick_hidden5",
    "rubick_telekinesis",
    "rubick_telekinesis_land",
    "rubick_telekinesis_land_self",
    "shadow_demon_shadow_poison_release",
    "silencer_glaives_of_wisdom",
    "slark_saltwater_shiv",
    "snapfire_spit_creep",
    "spectre_dispersion",
    "spectre_reality",
    "techies_focused_detonate",
    "techies_minefield_sign",
    "tinker_rearm",
    "troll_warlord_switch_stance",
    "viper_poison_attack",
    "visage_stone_form_self_cast",
    "windrunner_focusfire_cancel",
    "wisp_spirits_in",
    "wisp_spirits_out",
    "zuus_lightning_hands",
];

/// Sorted non-toggle ability keys for which Dota 7.42a (build 6997, 127-hero sweep) answers
/// `ProcsMagicStick() == false` (all `Behavior::TOGGLE` abilities also answer `false`).
const NO_MAGIC_STICK: [&str; 78] = [
    "alchemist_unstable_concoction_throw",
    "ancient_apparition_chilling_touch",
    "ancient_apparition_ice_blast_release",
    "bloodseeker_bloodrage",
    "brewmaster_drunken_brawler",
    "centaur_hoof_stomp",
    "clinkz_searing_arrows",
    "crystal_maiden_freezing_field_stop",
    "dawnbreaker_converge",
    "dazzle_nothl_projection_end",
    "dazzle_through_the_realm",
    "doom_bringer_infernal_blade",
    "drow_ranger_frost_arrows",
    "earth_spirit_stone_caller",
    "elder_titan_move_spirit",
    "elder_titan_return_spirit",
    "ember_spirit_fire_remnant",
    "enchantress_impetus",
    "faceless_void_time_walk_reverse",
    "hoodwink_sharpshooter_release",
    "huskar_burning_spear",
    "invoker_exort",
    "invoker_invoke",
    "invoker_quas",
    "invoker_wex",
    "jakiro_liquid_fire",
    "jakiro_liquid_ice",
    "keeper_of_the_light_illuminate_end",
    "kez_kazurai_katana",
    "kez_shodo_sai_parry_cancel",
    "kez_switch_weapons",
    "kunkka_tidebringer",
    "largo_song_double_time",
    "largo_song_fight_song",
    "largo_song_good_vibrations",
    "life_stealer_consume",
    "mars_bulwark",
    "monkey_king_mischief",
    "monkey_king_primal_spring_early",
    "monkey_king_tree_dance",
    "monkey_king_untransform",
    "morphling_morph_replicate",
    "naga_siren_song_of_the_siren_cancel",
    "nyx_assassin_burrow",
    "nyx_assassin_unburrow",
    "obsidian_destroyer_arcane_orb",
    "omniknight_hammer_of_purity",
    "pangolier_gyroshell_stop",
    "pangolier_rollup_stop",
    "phoenix_icarus_dive_stop",
    "phoenix_launch_fire_spirit",
    "phoenix_sun_ray_stop",
    "phoenix_sun_ray_toggle_move",
    "primal_beast_onslaught_release",
    "puck_ethereal_jaunt",
    "puck_phase_shift",
    "ringmaster_funhouse_mirror",
    "ringmaster_strongman_tonic",
    "ringmaster_summon_unicycle",
    "ringmaster_tame_the_beasts_crack",
    "ringmaster_whoopee_cushion",
    "rubick_telekinesis_land",
    "rubick_telekinesis_land_self",
    "shadow_demon_shadow_poison_release",
    "shredder_return_chakram",
    "silencer_glaives_of_wisdom",
    "slark_saltwater_shiv",
    "snapfire_spit_creep",
    "spectre_reality",
    "techies_focused_detonate",
    "techies_minefield_sign",
    "techies_reactive_tazer_stop",
    "templar_assassin_trap",
    "templar_assassin_trap_teleport",
    "tusk_launch_snowball",
    "viper_poison_attack",
    "visage_stone_form_self_cast",
    "wisp_tether_break",
];

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_named_abilities(
        lua,
        context,
        &[
            "CanBeDisassembled",
            "GetChannelledManaCostPerSecond",
            "GetInitialCharges",
            "GetSecondaryCharges",
            "IsCombineLocked",
            "IsOwnersManaEnough",
            "IsStealable",
            "IsStolen",
            "ProcsMagicStick",
        ],
        read,
    )?;
    register_abilities(lua, context, &[("GetCaster", caster)])
}

fn read(
    context: &ApiContext,
    vm: &mut Vm,
    args: Args,
    name: &'static str,
) -> Result<usize, LuaError> {
    let state = context.state.borrow();
    let snapshot = state.snapshot(vm)?;
    vm.charge_fuel(
        64 + crate::state::HANDLE_FUEL + (snapshot.units.len() + snapshot.players.len()) as u64,
    )?;
    let identity = abilities::identity(&state, vm.arg(args, 0))
        .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?;
    let item = match identity {
        Identity::Item { unit, slot, id } if state.holds_handle(unit) => {
            state.item(unit, slot).filter(|item| item.id == id)
        }
        _ => None,
    };
    let value = match name {
        "CanBeDisassembled" => {
            Value::Boolean(item.is_some_and(|item| item.disassembly().is_some()))
        }
        "IsCombineLocked" => Value::Boolean(item.is_some_and(|item| item.locked() == Some(true))),
        "GetInitialCharges" | "GetSecondaryCharges" => Value::Number(charges(
            identity,
            item.as_ref(),
            name == "GetInitialCharges",
        )),
        "IsOwnersManaEnough" => Value::Boolean(owner_mana_enough(&state, identity)),
        "IsStealable" => Value::Boolean(
            abilities::view(&state, identity)
                .is_none_or(|view| NOT_STEALABLE.binary_search(&view.key).is_err()),
        ),
        "ProcsMagicStick" => Value::Boolean(match identity {
            Identity::Item { .. } | Identity::GroundItem { .. } => false,
            Identity::Talent { .. } | Identity::AttributeBonus { .. } => true,
            _ => abilities::view(&state, identity).is_none_or(|view| {
                !dotaoss_core::ability_data(view.key)
                    .is_some_and(|row| row.behavior.has(dotaoss_core::Behavior::TOGGLE))
                    && NO_MAGIC_STICK.binary_search(&view.key).is_err()
            }),
        }),
        "GetChannelledManaCostPerSecond" => Value::Number(0.0),
        "IsStolen" => Value::Boolean(abilities::is_stolen(&state, identity)),
        _ => unreachable!("registered ability fact"),
    };
    vm.results(&[value])
}

/// What an item holds when bought, then what it holds besides; an ability holds none of either.
fn charges(identity: Identity, item: Option<&dotaoss_proto::ItemView>, initial: bool) -> f64 {
    let Some(def) = identity.item_id().and_then(dotaoss_core::item_def) else {
        return -1.0;
    };
    if initial {
        return f64::from(def.charges);
    }
    item.and_then(|item| item.dispenser)
        .map_or(0.0, |dispenser| {
            f64::from(if dispenser.sentry_active {
                dispenser.observers
            } else {
                dispenser.sentries
            })
        })
}

fn owner_mana_enough(state: &crate::state::State, identity: Identity) -> bool {
    let cost = abilities::view(state, identity).map_or(0, |view| view.mana_cost);
    state
        .unit(identity.owner())
        .is_none_or(|unit| unit.mana >= cost)
}

fn caster(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let owner = {
        let state = context.state.borrow();
        vm.charge_fuel(16 + crate::state::HANDLE_FUEL)?;
        abilities::identity(&state, vm.arg(args, 0))
            .ok_or_else(|| vm.arg_error(args, 0, "ability or item handle expected"))?
            .owner()
    };
    let value = context.unit_value(vm, Some(owner))?;
    vm.results(&[value])
}
