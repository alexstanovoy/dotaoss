//! How the server tells an effect where Dota keeps it otherwise: who laid it, what laid it, and
//! whether it shows a count.

use dotaoss_proto::{AbilityId, BarrierView, EffectId, EffectView, Inflictor, ItemId};

/// What lays an effect whose own ability or item Dota has no longer, or never names: a clarity is
/// gone as soon as it is drunk, and a spiderling's poison is told as nothing's.
fn untold_cause(modifier: &str) -> Option<Inflictor> {
    let item = match modifier {
        "modifier_clarity_potion" => ItemId::CLARITY,
        "modifier_flask_healing" => ItemId::HEALING_SALVE,
        "modifier_foragers_health_buff" => ItemId::FORAGERS_HEALTH,
        "modifier_item_blood_grenade_debuff" => ItemId::BLOOD_GRENADE,
        "modifier_item_dustofappearance" => ItemId::DUST_OF_APPEARANCE,
        "modifier_item_polliwog_charm_buff" => ItemId::POLLIWOG_CHARM,
        "modifier_item_royale_with_cheese" => ItemId::ROYALE_WITH_CHEESE,
        "modifier_smoke_of_deceit" => ItemId::SMOKE_OF_DECEIT,
        "modifier_tango_heal" => ItemId::TANGO,
        _ => {
            return Some(Inflictor::Ability(match modifier {
                "modifier_broodmother_poison_sting_debuff"
                | "modifier_broodmother_spawn_spiderite_debuff" => AbilityId::SPAWN_SPIDERLINGS,
                "modifier_dazzle_nothl_projection_soul_debuff" => AbilityId::NOTHL_PROJECTION,
                "modifier_elder_titan_natural_order_magic_resistance" => AbilityId::NATURAL_ORDER,
                "modifier_undying_tombstone_zombie_deathstrike_slow_counter"
                | "modifier_undying_tombstone_zombie_deathlust" => AbilityId::TOMBSTONE,
                "modifier_warlock_golem_permanent_immolation" => AbilityId::CHAOTIC_OFFERING,
                _ => return None,
            }));
        }
    };
    Some(Inflictor::Item(item))
}

/// How the server shows what a modifier of Dota's does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// By the effect of its name.
    ByItsName,
    /// By another effect.
    By(EffectId),
    /// By the effect of its name once there is something to count.
    OnceCounted,
    /// By nothing: Dota has the passive itself lie on whoever holds it, or parts one effect in two.
    ByNothing,
}

pub(crate) fn shown(modifier: &str) -> Shown {
    match modifier {
        "modifier_chen_zealot_buff" => Shown::By(EffectId::ANOINT),
        "modifier_forest_troll_high_priest_heal_amp_bonus" => Shown::By(EffectId::HOLY_LOCKET_BUFF),
        "modifier_lycan_summon_wolves_health" => Shown::By(EffectId::LYCAN_WOLF),
        "modifier_arc_warden_runic_infusion"
        | "modifier_axe_battle_hunger_self_movespeed"
        | "modifier_axe_culling_blade_permanent"
        | "modifier_juggernaut_bladeform"
        | "modifier_legion_commander_duel_damage_boost"
        | "modifier_legion_commander_moment_of_courage"
        | "modifier_life_stealer_feast"
        | "modifier_lina_fiery_soul"
        | "modifier_lion_finger_of_death_kill_counter"
        | "modifier_mars_dauntless_effect"
        | "modifier_nevermore_necromastery"
        | "modifier_primal_beast_uproar"
        | "modifier_pudge_innate_graft_flesh"
        | "modifier_rubick_curiosity"
        | "modifier_silencer_brain_drain" => Shown::OnceCounted,
        "modifier_dawnbreaker_luminosity"
        | "modifier_furion_spirit_of_the_forest"
        | "modifier_illusion_damage"
        | "modifier_kez_katana"
        | "modifier_miniboss_radiance"
        | "modifier_phantom_lancer_illusory_armaments"
        | "modifier_ringmaster_dark_carnival_souvenirs" => Shown::ByNothing,
        _ => Shown::ByItsName,
    }
}

/// Whether a modifier's time is what is left of its wearer's life: the server has one effect for
/// that, on all that a spell or an item raises for a while, and Dota one for each of these.
pub(crate) fn is_a_lifetime(modifier: &str) -> bool {
    matches!(
        modifier,
        "modifier_brewmaster_primal_split_duration"
            | "modifier_clinkz_burning_army"
            | "modifier_demonic_conversion"
            | "modifier_earth_spirit_stone_thinker"
            | "modifier_item_buff_ward"
            | "modifier_juggernaut_healing_ward_aura"
            | "modifier_keeper_of_the_light_will_o_wisp_aura"
            | "modifier_phoenix_sun"
            | "modifier_pugna_nether_ward"
            | "modifier_radigull_egg"
            | "modifier_rattletrap_cog"
            | "modifier_shadow_shaman_serpent_ward"
            | "modifier_skeleton_king_bone_guard_summon"
            | "modifier_tinker_turret"
            | "modifier_weaver_swarm"
    )
}

/// Whether the server has an effect come of no one: of the map, or of what the unit is.
fn comes_of_no_one(effect: &str) -> bool {
    matches!(
        effect,
        "modifier_arc_warden_tempest_double"
            | "modifier_backdoor_protection_active"
            | "modifier_creep_haste"
            | "modifier_creep_slow"
            | "modifier_furbolg_enrage_attack_speed"
            | "modifier_naga_siren_eelskin"
            | "modifier_stacked_neutral"
            | "modifier_watch_tower_invulnerable"
    )
}

/// Whether the server names nothing as what an effect is of: it is what its hero is born with.
fn is_told_without_cause(effect: &str) -> bool {
    matches!(
        effect,
        "modifier_axe_one_man_army"
            | "modifier_earthshaker_slugger"
            | "modifier_item_grisgris_counter"
            | "modifier_razor_unstable_current"
            | "modifier_tidehunter_kraken_shell"
    )
}

/// Whether the server tells no time of an effect that Dota tells one of: it ends with its wearer, or
/// with what laid it.
fn is_told_without_time(effect: &str) -> bool {
    matches!(
        effect,
        "modifier_demonic_conversion"
            | "modifier_death_prophet_exorcism"
            | "modifier_pugna_nether_ward"
            | "modifier_shadow_shaman_serpent_ward"
            | "modifier_skeleton_king_bone_guard_summon"
            | "modifier_slark_dark_pact"
            | "modifier_visage_gravekeepers_cloak_aura"
    )
}

/// Whether the count of an effect in Dota is a number of its spell's own, a share or a sum or the
/// blows left to strike, which the server keeps with the spell and does not show.
fn is_told_without_count(effect: &str) -> bool {
    matches!(
        effect,
        "modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter"
            | "modifier_faceless_void_time_dilation_slow"
            | "modifier_frogmen_water_bubble"
            | "modifier_grimstroke_ink_creature_debuff"
            | "modifier_gyrocopter_afterburner"
            | "modifier_gyrocopter_flak_cannon"
            | "modifier_hoodwink_sharpshooter_windup"
            | "modifier_keeper_of_the_light_radiant_bind"
            | "modifier_kez_katana_bleed"
            | "modifier_marci_unleash_flurry"
            | "modifier_monkey_king_quadruple_tap_bonuses"
            | "modifier_naga_siren_eelskin"
            | "modifier_obsidian_destroyer_equilibrium_buff_counter"
            | "modifier_obsidian_destroyer_equilibrium_debuff_counter"
            | "modifier_primal_beast_uproar_slow"
            | "modifier_razor_plasma_field_slow"
            | "modifier_razor_static_link_buff"
            | "modifier_razor_static_link_debuff"
            | "modifier_snapfire_lil_shredder_buff"
            | "modifier_stacked_neutral"
            | "modifier_storm_spirit_galvanized"
            | "modifier_templar_assassin_inner_peace"
            | "modifier_treant_living_armor"
            | "modifier_treant_natures_guise_invis"
            | "modifier_visage_gravekeepers_cloak"
    )
}

/// Whether the server tells the count of an effect while it is none.
fn is_told_as_none(effect: &str) -> bool {
    matches!(
        effect,
        "modifier_skeleton_king_bone_guard" | "modifier_slardar_bash_active"
    )
}

/// Puts an effect that a modifier of Dota's shows into the server's terms.
pub(crate) fn told_as_the_server_does(effect: EffectView, modifier: &str) -> EffectView {
    let key = effect.id.key().unwrap_or_default();
    let is_timed = !is_told_without_time(key);
    EffectView {
        time: effect.time.filter(|_| is_timed),
        caster: effect.caster.filter(|_| !comes_of_no_one(key)),
        inflictor: effect
            .inflictor
            .or_else(|| untold_cause(modifier))
            .filter(|_| !is_told_without_cause(key)),
        stacks: effect
            .stacks
            .or_else(|| is_told_as_none(key).then_some(0))
            .filter(|_| !is_told_without_count(key)),
        ..effect
    }
}

/// Counts in an effect that is a barrier what is left of it. A Refraction counts its charges.
/// Pairs independent stacking barriers 1-to-1 with matching effects in order.
pub(crate) fn count_what_barriers_have_left(effects: &mut [EffectView], barriers: &[BarrierView]) {
    let mut used = vec![false; barriers.len()];
    for effect in effects {
        if effect.id == EffectId::REFRACTION_ABSORB {
            continue;
        }
        if let Some((idx, barrier)) = barriers
            .iter()
            .enumerate()
            .find(|&(idx, barrier)| !used[idx] && barrier.effect == Some(effect.id))
        {
            used[idx] = true;
            effect.stacks = Some(barrier.remaining);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{BarrierKind, CooldownView, EntityId, Ticks};

    fn effect(id: EffectId) -> EffectView {
        EffectView {
            id,
            key: 0,
            time: Some(CooldownView {
                left: Ticks::new(30),
                total: Ticks::new(60),
            }),
            stacks: Some(4),
            caster: Some(EntityId::new(7, 1)),
            inflictor: None,
            effective_controls: 0,
        }
    }

    fn id(key: &str) -> EffectId {
        EffectId::from_key(key).unwrap_or_else(|| panic!("no effect {key}"))
    }

    #[test]
    fn a_passive_is_shown_by_nothing_or_by_what_it_has_counted() {
        for (modifier, expected) in [
            ("modifier_kez_katana", Shown::ByNothing),
            ("modifier_pudge_innate_graft_flesh", Shown::OnceCounted),
            (
                "modifier_lycan_summon_wolves_health",
                Shown::By(id("modifier_lycan_summon_wolves")),
            ),
            ("modifier_stunned", Shown::ByItsName),
        ] {
            assert_eq!(shown(modifier), expected, "{modifier}");
        }
        let uncounted = EffectView {
            stacks: None,
            ..effect(id("modifier_slardar_bash_active"))
        };
        let told = told_as_the_server_does(uncounted, "modifier_slardar_bash_active");
        assert_eq!(told.stacks, Some(0));
    }

    #[test]
    fn what_lasts_as_long_as_its_wearer_tells_no_time_of_its_own() {
        for (key, timed) in [
            ("modifier_demonic_conversion", false),
            ("modifier_rattletrap_cog", true),
        ] {
            let told = told_as_the_server_does(effect(id(key)), key);
            assert_eq!(told.time.is_some(), timed, "{key}");
        }
    }

    #[test]
    fn a_potion_that_is_gone_is_still_what_heals() {
        for (modifier, shown, item) in [
            (
                "modifier_clarity_potion",
                "modifier_clarity_potion",
                ItemId::CLARITY,
            ),
            (
                "modifier_item_polliwog_charm_buff",
                "modifier_flask_healing",
                ItemId::POLLIWOG_CHARM,
            ),
        ] {
            let told = told_as_the_server_does(effect(id(shown)), modifier);
            assert_eq!(told.inflictor, Some(Inflictor::Item(item)), "{modifier}");
        }
    }

    #[test]
    fn an_effect_of_the_map_is_no_one_s_and_a_layer_of_the_cloak_is_not_counted() {
        let backdoor = effect(id("modifier_backdoor_protection_active"));
        let told = told_as_the_server_does(backdoor, "modifier_backdoor_protection_active");
        assert_eq!(told.caster, None);
        assert_eq!(told.stacks, Some(4));
        let cloak = effect(id("modifier_visage_gravekeepers_cloak"));
        let told = told_as_the_server_does(cloak, "modifier_visage_gravekeepers_cloak");
        assert_eq!(told.stacks, None);
        assert_eq!(told.caster, cloak.caster);
    }

    #[test]
    fn a_barrier_counts_what_is_left_of_it_and_a_refraction_its_charges() {
        let shield = id("modifier_abaddon_aphotic_shield");
        let barrier = |effect| BarrierView {
            kind: BarrierKind::All,
            remaining: 130,
            maximum: 200,
            effect: Some(effect),
            inflictor: None,
        };
        let refraction = EffectId::REFRACTION_ABSORB;
        let mut effects = [effect(shield), effect(refraction)];
        count_what_barriers_have_left(&mut effects, &[barrier(shield), barrier(refraction)]);
        assert_eq!(effects.map(|effect| effect.stacks), [Some(130), Some(4)]);
    }

    #[test]
    fn every_effect_named_here_is_one_the_server_has() {
        let source = include_str!("effect_terms.rs");
        let terms = &source[source.find("fn comes_of_no_one").expect("the terms")..];
        let terms = &terms[..terms.find("/// Puts an effect").expect("their end")];
        let named = terms
            .split('"')
            .filter(|word| word.starts_with("modifier_"));
        for key in named {
            assert!(EffectId::from_key(key).is_some(), "{key}");
        }
    }
}
