use dotaoss_core::{Odds, rules};
use dotaoss_proto::{
    AbilityId, AbilityView, Attributes, EffectId, EffectView, Fixed, HeroId, HeroUpgrades, ItemId,
    ItemView, NeutralEnchantmentView, NeutralEquipmentView, SlotId, TalentSlot, Talents, Ticks,
    UnitKind,
};

use super::*;
use crate::catalogue::catalogue;
use crate::kit::tests::{equipped_stat_item, stub_ability};
use crate::modifiers::UnitModifierFlags;

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_hero_derived_stats(
    body: impl Into<DerivedUnit>,
    is_ranged: bool,
    is_illusion: bool,
    is_night: bool,
    attributes: Attributes,
    base_armor_s2: Option<f32>,
    base_mr_pct_s2: Option<f32>,
    base_ms_s2: i32,
    base_vision_s2: i32,
    bat_s2: Option<f32>,
    items: &[Option<ItemView>],
    neutral: Option<NeutralEquipmentView>,
    talents: Option<Talents>,
    upgrades: HeroUpgrades,
    mut mod_flags: UnitModifierFlags,
    effects: &[EffectView],
) -> DerivedStats {
    mod_flags.upgrades = upgrades;
    let modifiers: Vec<_> = effects
        .iter()
        .filter_map(|effect| {
            Some(StatModifier {
                name: dotaoss_core::effect_def(effect.id)?.key,
                stacks: effect.stacks.unwrap_or(0),
                // An effect without a time has been on for a while.
                elapsed: effect
                    .time
                    .map_or(3_000, |time| time.total.count() - time.left.count()),
                ticks_left: effect.time.map(|time| time.left.count()),
                ticks_total: effect.time.map(|time| time.total.count()),
                ..StatModifier::default()
            })
        })
        .collect();
    compute_derived_stats(
        StatInputs {
            body: body.into(),
            level: 1,
            is_ranged,
            is_illusion,
            is_night,
            attributes,
            base_armor_s2,
            base_mr_pct_s2,
            base_ms_s2,
            base_range: Fixed::ZERO,
            base_vision_s2,
            base_true_sight: 0,
            bat_s2,
            items,
            neutral,
            talents,
            abilities: &[],
            hidden_abilities: &[],
            mod_flags,
            source: SourceStatFacts::default(),
        },
        &modifiers,
    )
}

fn talent_named(hero: HeroId, key: &str) -> Talents {
    let keys = dotaoss_core::hero_talent_keys(hero).expect("a hero with talents");
    let slot = keys.iter().position(|&held| held == key).expect("its own");
    let slot = TalentSlot::new(slot as u8).expect("a talent slot");
    Talents::default()
        .with(slot)
        .expect("the first of its tier")
}

#[test]
fn gem_passive_works_while_active_reveal_is_on_cooldown() {
    let item = ItemView {
        id: ItemId::GEM_OF_TRUE_SIGHT,
        charges: None,
        mode: None,
        on: None,
        aim: None,
        owner: SlotId::of::<0>(),
        dispenser: None,
        rune: None,
        expires_in: None,
        level: 1,
        own: Some(dotaoss_proto::OwnItemView {
            cooldown: Some(dotaoss_proto::CooldownView {
                left: Ticks::new(35),
                total: Ticks::new(35),
            }),
            recharge_left: Ticks::ZERO,
            mute_left: Ticks::ZERO,
            mana_cost: 0,
            range: Some(0),
            selling: false,
            locked: false,
            disassembly: None,
            sell_price: None,
            rune_left: None,
        }),
    };
    assert!(carried_stats(&[Some(item)], None, false, false, 0).1);
    assert!(!carried_stats(&[Some(item)], None, false, true, 0).1);
}

#[test]
fn a_bauble_strengthens_all_that_the_enchantment_gives() {
    let worn = |artifact: &str, enchantment: &str| {
        let item = |key| dotaoss_core::item_by_key(key).expect("a known item");
        let neutral = NeutralEquipmentView {
            artifact: Some(item(artifact)),
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: item(enchantment),
                level: 3,
            }),
            own: Some(dotaoss_proto::OwnNeutralView {
                on: Some(true),
                ..dotaoss_proto::OwnNeutralView::default()
            }),
        };
        carried_stats(&[], Some(neutral), true, false, 1).0
    };
    let mystical = |artifact| worn(artifact, "item_enhancement_mystical").mana_cost_cut_bp;
    assert_eq!(mystical("item_harmonizer"), 1_500);
    assert_eq!(mystical("item_enchanters_bauble"), 1_650);
    let alert = worn("item_enchanters_bauble", "item_enhancement_alert");
    assert_eq!(alert.ranged_range, 88);
}

#[test]
fn upgraded_bauble_preserves_fractional_fleetfooted_movement_speed() {
    let enchanted = NeutralEquipmentView {
        artifact: Some(dotaoss_core::ENCHANTERS_BAUBLE),
        enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
            item: ItemId(224),
            level: 1,
        }),
        own: Some(dotaoss_proto::OwnNeutralView {
            on: Some(true),
            ..dotaoss_proto::OwnNeutralView::default()
        }),
    };
    let (_, _, speed) = carried_stats(&[], Some(enchanted), false, false, 2);
    assert_eq!(speed, Fixed::from_ratio(667, 4));
}

#[test]
fn broken_regalia_does_not_contribute_carried_damage() {
    let mut neutral = NeutralEquipmentView {
        artifact: Some(ItemId(214)),
        enchantment: None,
        own: Some(dotaoss_proto::OwnNeutralView {
            on: Some(false),
            ..dotaoss_proto::OwnNeutralView::default()
        }),
    };
    assert_eq!(
        carried_stats(&[], Some(neutral), false, false, 0)
            .0
            .outgoing_damage_pct,
        0
    );
    neutral.set_active(true);
    // item_divine_regalia: outgoing_damage 25 (%).
    assert_eq!(
        carried_stats(&[], Some(neutral), false, false, 0)
            .0
            .outgoing_damage_pct,
        25
    );
}

fn stat_inputs<'a>(body: DerivedUnit) -> StatInputs<'a> {
    StatInputs {
        body,
        level: 1,
        is_ranged: false,
        is_illusion: false,
        is_night: false,
        attributes: Attributes::ZERO,
        base_armor_s2: Some(0.0),
        base_mr_pct_s2: Some(0.0),
        base_ms_s2: 325,
        base_range: Fixed::ZERO,
        base_vision_s2: 1800,
        base_true_sight: 0,
        bat_s2: Some(1.7),
        items: &[],
        neutral: None,
        talents: None,
        abilities: &[],
        hidden_abilities: &[],
        mod_flags: UnitModifierFlags::default(),
        source: SourceStatFacts::default(),
    }
}

#[test]
fn lane_creep_under_kobold_speed_aura_gains_twelve_percent_movement_speed() {
    let inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepMelee,
        def: Some(&dotaoss_core::MELEE_CREEP),
    });
    let aura = StatModifier {
        name: "modifier_kobold_taskmaster_speed_aura_bonus",
        level: 1,
        ..StatModifier::default()
    };
    let derived = compute_derived_stats(inputs, &[aura]);
    assert_eq!(derived.move_speed, Fixed::from_int(364));
}

#[test]
fn mud_golem_death_passive_does_not_slow_its_wearer() {
    let mut inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepNeutral,
        def: None,
    });
    inputs.base_ms_s2 = 370;
    let passive = StatModifier {
        name: "modifier_mud_golem_rock_destroy",
        self_cast: true,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs, &[passive]).move_speed,
        Fixed::from_int(370)
    );
}

#[test]
fn a_boar_is_not_slowed_by_the_poison_it_gives() {
    let speed = |poison| {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::Summon,
            def: None,
        });
        inputs.base_ms_s2 = 320;
        compute_derived_stats(inputs, &[poison]).move_speed
    };
    let mut poison = StatModifier {
        name: "modifier_beastmaster_boar_poison",
        self_cast: true,
        ..StatModifier::default()
    };
    assert_eq!(speed(poison), Fixed::from_int(320));
    poison.name = "modifier_beastmaster_boar_poison_effect";
    poison.self_cast = false;
    assert_eq!(speed(poison), Fixed::from_int(288));
}

#[test]
fn a_forged_spirit_attacks_as_far_as_the_quas_it_was_made_of() {
    let units = &dotaoss_core::heroes::FORGED_SPIRIT_UNITS;
    for by_exort in units {
        let range = Fixed::from_int(by_exort[3].attack_range);
        assert_eq!(forged_spirit_range(by_exort[3].max_hp), range);
    }
    assert!(forged_spirit_range(units[0][0].max_hp) > Fixed::from_int(200));
    assert_ne!(units[0][0].attack_range, units[6][0].attack_range);
}

#[test]
fn roshan_shrugs_off_a_quarter_of_a_slow() {
    let mut inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::Roshan,
        def: None,
    });
    inputs.base_ms_s2 = 270;
    let devotion = StatModifier {
        name: "modifier_roshan_devotion_aura",
        self_cast: true,
        level: 1,
        ..StatModifier::default()
    };
    let slow = StatModifier {
        name: "modifier_item_witch_blade_slow",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::WITCH_BLADE)),
        caster_team_is_enemy: true,
        level: 1,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs, &[devotion, slow]).move_speed,
        Fixed::from_ratio(3510, 16),
    );
}

#[test]
fn enemy_mud_golem_burst_slows_a_living_golem() {
    let inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepNeutral,
        def: None,
    });
    let slow = StatModifier {
        name: "modifier_mud_golem_rock_destroy",
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs, &[slow]).move_speed,
        Fixed::from_ratio(975, 4),
    );
}

#[test]
fn zealot_uses_the_persuaders_level_for_any_recipient() {
    let creep = || {
        stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepNeutral,
            def: None,
        })
    };
    let zealot = StatModifier {
        name: "modifier_chen_zealot_creep",
        caster: Some(CasterFacts {
            hero: HeroId::CHEN,
            talents: Talents::default(),
            level: 12,
            scepter: false,
            shard: false,
        }),
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(creep(), &[]).move_speed,
        Fixed::from_int(325)
    );
    assert_eq!(
        compute_derived_stats(creep(), &[zealot]).move_speed,
        Fixed::from_int(354)
    );
}

#[test]
fn an_immune_unit_keeps_disapproval_in_the_source_without_its_slow() {
    let slow = StatModifier {
        name: "modifier_ogre_seal_pup_disapproval",
        level: 3,
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    let base = stat_inputs(HeroId::TINY.into());
    let immune = StatInputs {
        source: SourceStatFacts {
            debuff_immune: true,
            ..SourceStatFacts::default()
        },
        ..stat_inputs(HeroId::TINY.into())
    };
    assert_eq!(
        compute_derived_stats(base, &[slow]).move_speed,
        Fixed::from_int(325).scale_pct(81)
    );
    assert_eq!(
        compute_derived_stats(immune, &[slow]).move_speed,
        Fixed::from_int(325)
    );
}

#[test]
fn brewed_up_storm_stance_uses_the_replicated_stance() {
    let inputs = || stat_inputs(HeroId::BREWMASTER.into());
    let storm = StatModifier {
        name: "modifier_brewmaster_drunken_brawler_passive",
        level: 4,
        self_cast: true,
        brew_stance: Some(1),
        ..StatModifier::default()
    };
    let brewed = StatModifier {
        name: "modifier_brewmaster_drunken_brawler_brewed_up",
        self_cast: true,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs(), &[brewed]).move_speed,
        Fixed::from_int(325)
    );
    assert_eq!(
        compute_derived_stats(inputs(), &[storm]).move_speed,
        Fixed::from_ratio(715, 2)
    );
    assert_eq!(
        compute_derived_stats(inputs(), &[storm, brewed]).move_speed,
        Fixed::from_ratio(1625, 4)
    );
}

#[test]
fn liquid_courage_changes_speed_only_once_triggered_and_by_what_it_tells() {
    let speed = |told, ticks_left| {
        let courage = StatModifier {
            name: "modifier_brewmaster_liquid_courage_passive",
            level: 1,
            self_cast: true,
            told_pace: Some(told * 100),
            ticks_left,
            ticks_total: ticks_left.map(|_| 150),
            ..StatModifier::default()
        };
        compute_derived_stats(stat_inputs(HeroId::BREWMASTER.into()), &[courage]).move_speed
    };
    assert_eq!(speed(0, None), Fixed::from_int(325), "the passive waits");
    assert_eq!(speed(30, Some(140)), Fixed::from_ratio(845, 2));
    assert_eq!(speed(-10, Some(110)), Fixed::from_ratio(585, 2));
}

/// The speed of an Axe of 325 under one modifier, invisible or in the river or neither.
fn speed_under(modifier: StatModifier<'_>, source: SourceStatFacts) -> Fixed {
    let inputs = StatInputs {
        source,
        ..stat_inputs(HeroId::AXE.into())
    };
    compute_derived_stats(inputs, &[modifier]).move_speed
}

#[test]
fn a_modifier_that_tells_its_speed_change_changes_it_by_that() {
    for (name, told, speed) in [
        ("modifier_smoke_of_deceit", 25, Fixed::from_ratio(1625, 4)),
        ("modifier_smoke_of_deceit", 0, Fixed::from_int(325)),
        (
            "modifier_monkey_king_spring_slow",
            -40,
            Fixed::from_int(195),
        ),
        ("modifier_underlord_portal_buff", 12, Fixed::from_int(364)),
    ] {
        let modifier = StatModifier {
            name,
            level: 1,
            told_pace: Some(told * 100),
            caster_team_is_enemy: told < 0,
            ..StatModifier::default()
        };
        assert_eq!(
            speed_under(modifier, SourceStatFacts::default()),
            speed,
            "{name} at {told}%"
        );
    }
}

/// How fast a hero of 325 moves under `modifier`, laid on it by an enemy, and at what armor.
fn under_an_enemys(modifier: StatModifier<'_>) -> DerivedStats {
    let modifier = StatModifier {
        level: modifier.level.max(1),
        caster_team_is_enemy: true,
        ..modifier
    };
    compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[modifier])
}

#[test]
fn an_illusions_skadi_slows_by_the_share_it_works_with() {
    let slow = |effectiveness| {
        under_an_enemys(StatModifier {
            name: "modifier_item_skadi_slow",
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
            effectiveness,
            ..StatModifier::default()
        })
    };
    let (none, whole, fifth) = (
        under_an_enemys(StatModifier::default()),
        slow(None),
        slow(Some(2_000)),
    );
    let lost = |stats: &DerivedStats| none.move_speed.raw - stats.move_speed.raw;
    assert!(lost(&whole) > 0);
    assert_eq!(lost(&fifth), lost(&whole) / 5);
    let lost = |stats: &DerivedStats| none.attack_speed - stats.attack_speed;
    assert_eq!(lost(&whole), 25);
    assert_eq!(lost(&fifth), 5);
}

#[test]
fn a_slow_that_tells_its_own_strength_slows_by_that() {
    for (name, told, speed) in [
        ("modifier_windrunner_powershot_slow", -2_890, 7_110),
        ("modifier_keeper_of_the_light_radiant_bind", -3_800, 6_200),
        // Thirteen percent of its own at the first rank, and what attacks have added.
        ("modifier_dazzle_poison_touch", -1_250, 7_450),
        // A haste, and with an enemy's name on it only here.
        ("modifier_kunkka_ghost_ship_damage_absorb", 2_450, 12_450),
    ] {
        let slowed = under_an_enemys(StatModifier {
            name,
            told_pace: Some(told),
            ..StatModifier::default()
        });
        assert_eq!(
            slowed.move_speed,
            Fixed::from_int(325).mul_ratio(speed, 10_000),
            "{name}"
        );
    }
}

#[test]
fn the_river_carries_by_as_much_as_its_modifier_tells() {
    let river = StatModifier {
        name: "modifier_path_movespeed",
        told_pace: Some(4_436),
        self_cast: true,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[river]).move_speed,
        Fixed::from_int(325) + Fixed::from_ratio(4_436, 100)
    );
}

#[test]
fn silver_edge_holds_whoever_it_struck_to_two_hundred() {
    let struck = StatModifier {
        name: "modifier_silver_edge_debuff",
        level: 1,
        ..StatModifier::default()
    };
    let haste = StatModifier {
        name: "modifier_rune_haste",
        ..StatModifier::default()
    };
    let speed = |modifiers: &[StatModifier<'_>]| {
        compute_derived_stats(stat_inputs(HeroId::AXE.into()), modifiers).move_speed
    };
    assert_eq!(speed(&[struck]), Fixed::from_int(200));
    assert_eq!(speed(&[struck, haste]), Fixed::from_int(200));
}

#[test]
fn corrosive_weaponry_slows_by_a_share_a_stack() {
    let slowed = under_an_enemys(StatModifier {
        name: "modifier_alchemist_corrosive_weaponry_debuff",
        level: 2,
        stacks: 10,
        ..StatModifier::default()
    });
    assert_eq!(slowed.move_speed, Fixed::from_int(325).scale_pct(70));

    // Rank 1 (2.5% per stack) at 7 stacks truncates to whole percent (17%, not 17.5%) matching dotaoss_sim.
    let rank1_cap = under_an_enemys(StatModifier {
        name: "modifier_alchemist_corrosive_weaponry_debuff",
        level: 1,
        stacks: 7,
        ..StatModifier::default()
    });
    assert_eq!(rank1_cap.move_speed, Fixed::from_int(325).scale_pct(83));
    assert_eq!(rank1_cap.damage.whole.base_bp, -1_700);
}

#[test]
fn nasal_goo_slows_and_strips_armor_by_its_base_and_by_a_share_a_stack() {
    let none = under_an_enemys(StatModifier::default());
    let slowed = under_an_enemys(StatModifier {
        name: "modifier_bristleback_viscous_nasal_goo",
        level: 4,
        stacks: 2,
        ..StatModifier::default()
    });
    assert_eq!(
        slowed.move_speed,
        Fixed::from_int(325).scale_pct(100 - 12 - 2 * 12)
    );
    assert_eq!(slowed.armor, none.armor - Fixed::from_int(4 + 2 * 4));
}

#[test]
fn a_chakram_slows_more_the_more_health_its_victim_misses() {
    let speed = |health| {
        let inputs = StatInputs {
            source: SourceStatFacts {
                health: (Fixed::from_int(health), Fixed::from_int(1_000)),
                ..SourceStatFacts::default()
            },
            ..stat_inputs(HeroId::AXE.into())
        };
        let chakram = StatModifier {
            name: "modifier_shredder_chakram_debuff",
            level: 1,
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        compute_derived_stats(inputs, &[chakram]).move_speed
    };
    assert_eq!(speed(1_000), Fixed::from_int(325).scale_pct(95));
    assert_eq!(speed(880), Fixed::from_int(325).scale_pct(85));
}

#[test]
fn a_psionic_trap_slows_by_how_long_it_had_charged_and_not_by_how_long_ago_it_went_off() {
    let speed = |charged, elapsed| {
        under_an_enemys(StatModifier {
            name: "modifier_templar_assassin_trap_slow",
            charged: Some(charged),
            elapsed,
            ticks_left: Some(150 - elapsed),
            ticks_total: Some(150),
            ..StatModifier::default()
        })
        .move_speed
    };
    assert_eq!(speed(0, 100), Fixed::from_int(325).scale_pct(80));
    assert_eq!(speed(105, 0), Fixed::from_int(325).scale_pct(50));
    assert_eq!(speed(105, 100), speed(105, 0));
}

#[test]
fn a_trickster_satyrs_purge_wears_off_by_steps() {
    let speed = |left| {
        under_an_enemys(StatModifier {
            name: "modifier_satyr_trickster_purge",
            ticks_left: Some(left),
            ticks_total: Some(120),
            ..StatModifier::default()
        })
        .move_speed
    };
    for (left, slow) in [(100, 80), (90, 64), (60, 48), (30, 32), (10, 16)] {
        let slowed = Fixed::from_int(325).scale_pct(100 - slow);
        assert_eq!(speed(left), slowed.max(Fixed::from_int(100)));
    }
}

#[test]
fn a_meteor_burns_and_slows_by_its_items_number() {
    let slowed = under_an_enemys(StatModifier {
        name: "modifier_item_meteor_hammer_burn",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::METEOR_HAMMER)),
        ..StatModifier::default()
    });
    assert_eq!(slowed.move_speed, Fixed::from_int(325).scale_pct(85));
}

#[test]
fn a_charge_out_of_a_rift_goes_at_the_speed_it_tells() {
    for name in [
        "modifier_chaos_knight_armageddon_charge",
        "modifier_chaos_knight_armageddon_formation",
    ] {
        let charge = StatModifier {
            name,
            level: 1,
            self_cast: true,
            told_pace: Some(84_600),
            ..StatModifier::default()
        };
        assert_eq!(
            stats_wearing(HeroId::CHAOS_KNIGHT, &[charge]).move_speed,
            Fixed::from_int(846),
            "{name}"
        );
    }
}

#[test]
fn a_refraction_and_a_jingu_mastery_strike_for_more_than_the_entity_tells() {
    let untold = |hero, name, stacks| {
        let stats = stats_wearing(hero, &[worn_by_itself(name, 4, stacks)]);
        assert_eq!(stats.damage.untold, stats.damage.whole);
        stats.damage.untold.points
    };
    let refraction = "modifier_templar_assassin_refraction_damage";
    assert_eq!(untold(HeroId::TEMPLAR_ASSASSIN, refraction, 3), 60);
    assert_eq!(untold(HeroId::TEMPLAR_ASSASSIN, refraction, 0), 0);
    let jingu = "modifier_monkey_king_quadruple_tap_bonuses";
    assert!(untold(HeroId::MONKEY_KING, jingu, 4) > 100);
}

#[test]
fn what_the_entity_tells_of_a_heros_damage_is_not_counted_twice() {
    let empowered = worn_by_itself("modifier_magnataur_empower", 4, 0);
    let damage = stats_wearing(HeroId::MAGNATAUR, &[empowered]).damage;
    assert!(damage.whole.base_bp > 0);
    assert_eq!(damage.untold, crate::attack_damage::DamageGain::default());
}

#[test]
fn a_soldier_of_wukong_runs_to_its_place_at_a_pace_of_its_own() {
    let soldier = worn_by_itself("modifier_monkey_king_fur_army_soldier", 1, 0);
    let slowed = worn_by_itself("modifier_drow_ranger_multishot", 1, 0);
    let stats = stats_wearing(HeroId::MONKEY_KING, &[soldier, slowed]);
    assert_eq!(stats.move_speed, Fixed::from_int(700));
}

/// How much faster a modifier makes a hero, and an illusion of his.
fn hastened(hero: HeroId, modifier: StatModifier<'_>) -> [Fixed; 2] {
    [false, true].map(|is_illusion| {
        let speed = |modifiers: &[_]| {
            let inputs = StatInputs {
                is_illusion,
                ..stat_inputs(hero.into())
            };
            compute_derived_stats(inputs, modifiers).move_speed
        };
        speed(&[modifier]) - speed(&[])
    })
}

#[test]
fn an_illusion_of_nyx_runs_as_fast_as_he_does() {
    let scarab = worn_by_itself("modifier_nyx_assassin_scarab_metabolism", 1, 0);
    let [hero, illusion] = hastened(HeroId::NYX_ASSASSIN, scarab);
    assert!(hero > Fixed::ZERO);
    assert_eq!(illusion, hero);
}

#[test]
fn berserkers_sabatons_hasten_a_hero_and_no_illusion_of_his() {
    let active = StatModifier {
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::BERSERKERS_SABATONS)),
        ..worn_by_itself("modifier_item_berserkers_sabatons_active", 1, 0)
    };
    let [hero, illusion] = hastened(HeroId::CHAOS_KNIGHT, active);
    assert!(hero > Fixed::ZERO);
    assert_eq!(illusion, Fixed::ZERO);
}

#[test]
fn marcis_flurry_attacks_faster_than_any_other_can() {
    let flurry = StatModifier {
        name: "modifier_marci_unleash_flurry",
        level: 1,
        self_cast: true,
        stacks: 5,
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(stat_inputs(HeroId::MARCI.into()), &[flurry]);
    assert!(
        stats.attack_speed > rules::MAX_ATTACK_SPEED,
        "{}",
        stats.attack_speed
    );
}

/// A hero that holds `ability`, at rank `level`.
fn holding<'a>(hero: HeroId, held: &'a [AbilityView; 1]) -> StatInputs<'a> {
    StatInputs {
        abilities: held,
        ..stat_inputs(hero.into())
    }
}

#[test]
fn slow_resistance_of_a_passive_takes_its_share_off_a_slow() {
    let slow = StatModifier {
        name: "modifier_item_meteor_hammer_burn",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::METEOR_HAMMER)),
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    let kept = |hero, ability, level, broken| {
        let held = [AbilityView {
            level: Some(1),
            ..stub_ability(ability)
        }];
        let inputs = StatInputs {
            level,
            source: SourceStatFacts {
                health: (Fixed::from_int(500), Fixed::from_int(2_050)),
                ..SourceStatFacts::default()
            },
            attributes: Attributes {
                strength: Fixed::from_int(50),
                agility: Fixed::ZERO,
                intelligence: Fixed::ZERO,
            },
            mod_flags: UnitModifierFlags {
                passives_disabled: broken,
                ..UnitModifierFlags::default()
            },
            ..holding(hero, &held)
        };
        let speed = compute_derived_stats(inputs, &[slow]).move_speed;
        // Of the fifteen percent of the slow, in hundredths of a percent.
        let lost = i64::from(Fixed::from_int(325).raw - speed.raw) * 10_000;
        (lost + lost.signum()) / i64::from(Fixed::from_int(325).raw)
    };
    // A quarter less, and one more each level.
    assert_eq!(
        kept(HeroId::MAGNATAUR, AbilityId::SOLID_CORE, 6, false),
        1_050
    );
    assert_eq!(
        kept(HeroId::MAGNATAUR, AbilityId::SOLID_CORE, 6, true),
        1_500
    );
    // A tenth, and three quarters of a percent for each hundred of its health.
    for broken in [false, true] {
        let kept = kept(HeroId::PRIMAL_BEAST, AbilityId::COLOSSAL, 6, broken);
        assert_eq!(kept, 1_125);
    }
}

#[test]
fn passives_that_reach_further_lengthen_the_range() {
    let range = |hero, ability, ranged| {
        let held = [AbilityView {
            level: Some(4),
            ..stub_ability(ability)
        }];
        let inputs = StatInputs {
            is_ranged: ranged,
            base_range: Fixed::from_int(500),
            ..holding(hero, &held)
        };
        compute_derived_stats(inputs, &[]).attack_range.to_int() - 500
    };
    use dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES_V as PSI;
    assert_eq!(
        range(HeroId::TEMPLAR_ASSASSIN, AbilityId::PSI_BLADES, true),
        PSI.bonus_attack_range.at(3).int()
    );
    assert_eq!(
        range(HeroId::TEMPLAR_ASSASSIN, AbilityId::PSI_BLADES, false),
        0
    );
    assert!(range(HeroId::SNIPER, AbilityId::TAKE_AIM, true) > 0);
}

#[test]
fn what_a_hero_swings_or_eats_lengthens_its_range_and_a_flare_cuts_it() {
    let range = |name, stacks| {
        let modifier = StatModifier {
            name,
            level: 1,
            stacks,
            ..StatModifier::default()
        };
        let inputs = StatInputs {
            base_range: Fixed::from_int(150),
            ..stat_inputs(HeroId::AXE.into())
        };
        compute_derived_stats(inputs, &[modifier]).attack_range
    };
    assert_eq!(range("modifier_item_boots", 0), Fixed::from_int(150));
    assert_eq!(
        range("modifier_tiny_tree_grab", 5).to_int(),
        dotaoss_core::heroes::tiny::data::TINY_TREE_GRAB_V
            .attack_range
            .first()
            .int()
    );
    assert_eq!(
        range("modifier_earthshaker_enchant_totem", 0).to_int(),
        150 + rules::ENCHANT_TOTEM_BONUS_RANGE
    );
    assert_eq!(
        range("modifier_tidehunter_leviathans_catch_stacks", 7),
        Fixed::from_int(164)
    );
    assert_eq!(
        range("modifier_tinker_warp_grenade", 0),
        Fixed::from_int(90)
    );
}

#[test]
fn talents_hasten_attacks_inside_a_chronosphere_and_on_an_open_wound() {
    for (hero, name, talent, more) in [
        (
            HeroId::FACELESS_VOID,
            "modifier_faceless_void_chronosphere_speed",
            "special_bonus_unique_faceless_void",
            80,
        ),
        (
            HeroId::LIFE_STEALER,
            "modifier_life_stealer_open_wounds_attack_speed_bonus",
            "special_bonus_unique_lifestealer_4",
            50,
        ),
    ] {
        let speed = |talents| {
            let inputs = StatInputs {
                talents: Some(talents),
                ..stat_inputs(hero.into())
            };
            let modifier = StatModifier {
                name,
                level: 1,
                self_cast: true,
                ..StatModifier::default()
            };
            compute_derived_stats(inputs, &[modifier]).attack_speed
        };
        let learned = talent_named(hero, talent);
        assert_eq!(speed(learned) - speed(Talents::default()), more, "{name}");
    }
}

#[test]
fn what_lets_magic_through_lowers_the_magic_resistance_told() {
    let base = under_an_enemys(StatModifier::default()).magic_resist;
    let item = |key| dotaoss_core::item_by_key(key).map(dotaoss_proto::Inflictor::Item);
    for (name, inflictor, effectiveness, more) in [
        ("modifier_nevermore_presence", None, None, 110),
        ("modifier_ghost_state", item("item_ghost"), None, 130),
        (
            "modifier_item_ethereal_blade_ethereal",
            item("item_ethereal_blade"),
            None,
            130,
        ),
        (
            "modifier_necrolyte_ghost_shroud_active",
            Some(dotaoss_proto::Inflictor::Ability(AbilityId::GHOST_SHROUD)),
            None,
            120,
        ),
        (
            "modifier_devastator_debuff",
            item("item_devastator"),
            None,
            115,
        ),
        (
            "modifier_devastator_debuff",
            item("item_devastator"),
            Some(2_000),
            103,
        ),
    ] {
        let laid = under_an_enemys(StatModifier {
            name,
            level: 4,
            inflictor,
            effectiveness,
            ..StatModifier::default()
        });
        let taken = |resist: Fixed| i64::from((Fixed::ONE - resist).raw);
        let ratio = taken(laid.magic_resist) * 1_000 / taken(base);
        assert!((ratio - more * 10).abs() <= 1, "{name}: {ratio}");
    }
}

#[test]
fn shadow_fiends_presence_takes_armor_by_its_rank() {
    let armor = |level| {
        under_an_enemys(StatModifier {
            name: "modifier_nevermore_presence",
            level,
            ..StatModifier::default()
        })
        .armor
    };
    let own = under_an_enemys(StatModifier::default()).armor;
    assert_eq!(own - armor(1), Fixed::from_ratio(5, 2));
    assert_eq!(own - armor(4), Fixed::from_int(7));
}

#[test]
fn vengeful_spirit_gets_the_speed_treads_give_a_melee_hero() {
    let treads = [Some(equipped_stat_item(ItemId::POWER_TREADS))];
    let gained = |hero: HeroId| {
        let speed = |items| {
            let inputs = StatInputs {
                items,
                is_ranged: true,
                ..stat_inputs(hero.into())
            };
            compute_derived_stats(inputs, &[]).move_speed
        };
        speed(&treads) - speed(&[])
    };
    assert_eq!(gained(HeroId::LUNA), Fixed::from_int(45));
    assert_eq!(gained(HeroId::VENGEFUL_SPIRIT), Fixed::from_int(55));
}

#[test]
fn underlord_walks_to_his_gate_at_a_quarter_of_his_speed() {
    let channel = StatModifier {
        name: "modifier_underlord_portal_warp_channel",
        level: 1,
        self_cast: true,
        ..StatModifier::default()
    };
    // Below the least any slow leaves.
    assert_eq!(
        speed_under(channel, SourceStatFacts::default()),
        Fixed::from_ratio(325, 4)
    );
}

#[test]
fn immunity_to_debuffs_holds_a_surges_trail_off() {
    let speed = |debuff_immune| {
        speed_under(
            StatModifier {
                name: "modifier_dark_seer_surge_trail",
                level: 4,
                inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::SURGE)),
                caster_team_is_enemy: true,
                caster: Some(CasterFacts {
                    hero: HeroId::DARK_SEER,
                    talents: Talents::default(),
                    level: 15,
                    scepter: false,
                    shard: true,
                }),
                ..StatModifier::default()
            },
            SourceStatFacts {
                debuff_immune,
                ..SourceStatFacts::default()
            },
        )
    };
    assert_eq!(speed(false), Fixed::from_int(325).scale_pct(65));
    assert_eq!(speed(true), Fixed::from_int(325));
}

/// The stats of a hero of level 20 that holds `ability` at rank `rank`, under `modifiers`.
fn passive_of(
    hero: HeroId,
    ability: AbilityId,
    rank: u8,
    broken: bool,
    modifiers: &[StatModifier<'_>],
) -> DerivedStats {
    let held = [AbilityView {
        level: Some(rank),
        ..stub_ability(ability)
    }];
    let inputs = StatInputs {
        level: 20,
        mod_flags: UnitModifierFlags {
            passives_disabled: broken,
            ..UnitModifierFlags::default()
        },
        ..holding(hero, &held)
    };
    compute_derived_stats(inputs, modifiers)
}

#[test]
fn dragon_blood_armors_by_level_and_half_again_in_the_form_of_a_dragon() {
    let armor = |rank, broken, modifiers: &[StatModifier<'_>]| {
        let (hero, ability) = (HeroId::DRAGON_KNIGHT, AbilityId::DRAGON_BLOOD);
        passive_of(hero, ability, rank, broken, modifiers).armor
    };
    let form = StatModifier {
        name: "modifier_dragon_knight_dragon_form",
        level: 1,
        self_cast: true,
        ..StatModifier::default()
    };
    let none = armor(0, false, &[]);
    assert_eq!(armor(1, false, &[]) - none, Fixed::from_int(12));
    let in_form = armor(1, false, &[form]) - armor(0, false, &[form]);
    assert_eq!(in_form, Fixed::from_int(18));
    assert_eq!(armor(1, true, &[]), none);
}

#[test]
fn momentum_makes_armor_of_the_speed_elder_titan_gains() {
    let armor = |rank, modifiers: &[StatModifier<'_>]| {
        let (hero, ability) = (HeroId::ELDER_TITAN, AbilityId::MOMENTUM);
        passive_of(hero, ability, rank, false, modifiers).armor
    };
    let hastened = StatModifier {
        name: "modifier_smoke_of_deceit",
        told_pace: Some(2_000),
        level: 1,
        ..StatModifier::default()
    };
    assert_eq!(armor(1, &[]), armor(0, &[]));
    // A fifth more than 325, at 7% and half a percent a level.
    assert_eq!(
        armor(1, &[hastened]) - armor(0, &[hastened]),
        Fixed::from_int(65).mul_ratio(17, 100)
    );
}

#[test]
fn troll_warlord_makes_armor_of_his_attack_speed() {
    let armor = |rank, modifiers: &[StatModifier<'_>]| {
        let (hero, ability) = (HeroId::TROLL_WARLORD, AbilityId::SWITCH_STANCE);
        passive_of(hero, ability, rank, false, modifiers).armor
    };
    let quick = StatModifier {
        name: "modifier_item_assault_positive",
        level: 1,
        ..StatModifier::default()
    };
    let gained = |rank| armor(rank, &[quick]) - armor(rank, &[]);
    assert_eq!(gained(1) - gained(0), Fixed::from_int(1));
}

#[test]
fn counterspell_and_corrosive_skin_resist_magic_by_rank() {
    for (hero, ability, percent) in [
        (HeroId::ANTIMAGE, AbilityId::COUNTERSPELL, 35),
        (HeroId::VIPER, AbilityId::CORROSIVE_SKIN, 25),
    ] {
        let taken = |rank, broken| {
            let stats = passive_of(hero, ability, rank, broken, &[]);
            i64::from((Fixed::ONE - stats.magic_resist).raw)
        };
        let share = taken(4, false) * 1_000 / taken(0, false);
        assert!((share - (1_000 - percent * 10)).abs() <= 1, "{share}");
        assert_eq!(taken(4, true), taken(0, false));
    }
}

#[test]
fn a_storm_and_a_shards_smoke_take_armor() {
    let own = under_an_enemys(StatModifier::default()).armor;
    let storm = under_an_enemys(StatModifier {
        name: "modifier_razor_eye_of_the_storm_armor",
        stacks: 6,
        ..StatModifier::default()
    });
    assert_eq!(own - storm.armor, Fixed::from_int(6));
    let smoke = |shard| {
        let caster = CasterFacts {
            hero: HeroId::RIKI,
            talents: Talents::default(),
            level: 15,
            scepter: false,
            shard,
        };
        under_an_enemys(StatModifier {
            name: "modifier_riki_smoke_screen",
            caster: Some(caster),
            ..StatModifier::default()
        })
        .armor
    };
    assert_eq!(own - smoke(false), Fixed::ZERO);
    assert_eq!(own - smoke(true), Fixed::from_int(5));
}

/// Dota 7.42a: 6.17 less 20 comes to -15.68 with a Metamorphic Mandible on, not to -9.68.
#[test]
fn a_share_of_all_armor_is_not_taken_of_what_is_taken_off() {
    let storm = StatModifier {
        name: "modifier_razor_eye_of_the_storm_armor",
        stacks: 40,
        ..StatModifier::default()
    };
    let mandible = StatModifier {
        name: "modifier_metamorphic_mandible_active",
        inflictor: dotaoss_core::item_by_key("item_metamorphic_mandible")
            .map(dotaoss_proto::Inflictor::Item),
        ..StatModifier::default()
    };
    let armor = |worn: &[StatModifier]| {
        let inputs = StatInputs {
            base_armor_s2: Some(10.0),
            ..stat_inputs(HeroId::AXE.into())
        };
        compute_derived_stats(inputs, worn).armor
    };
    assert_eq!(armor(&[]), Fixed::from_int(10));
    assert_eq!(armor(&[mandible]), Fixed::from_int(7));
    assert_eq!(armor(&[mandible, storm]), Fixed::from_int(7 - 40));
}

#[test]
fn a_mana_drain_slows_an_enemy_and_hastens_an_ally() {
    let speed = |of_an_enemy, mana| {
        let inputs = StatInputs {
            source: SourceStatFacts {
                current_mana: Fixed::from_int(mana),
                ..SourceStatFacts::default()
            },
            ..stat_inputs(HeroId::AXE.into())
        };
        let drain = StatModifier {
            name: "modifier_lion_mana_drain",
            level: 1,
            caster_team_is_enemy: of_an_enemy,
            ..StatModifier::default()
        };
        compute_derived_stats(inputs, &[drain]).move_speed
    };
    let base = Fixed::from_int(325);
    assert_eq!(speed(true, 100), base.scale_pct(85));
    assert_eq!(speed(true, 0), base.scale_pct(70));
    assert_eq!(speed(false, 100), base.mul_ratio(1_075, 1_000));
}

#[test]
fn what_a_spell_leaves_on_its_own_caster_does_not_slow_him() {
    for name in [
        "modifier_undying_bite",
        "modifier_treant_natures_grasp_damage",
    ] {
        let speed = |self_cast| {
            speed_under(
                StatModifier {
                    name,
                    level: 1,
                    self_cast,
                    caster_team_is_enemy: !self_cast,
                    ..StatModifier::default()
                },
                SourceStatFacts::default(),
            )
        };
        assert_eq!(speed(true), Fixed::from_int(325), "{name}");
        assert!(speed(false) < Fixed::from_int(325), "{name}");
    }
}

#[test]
fn stone_gaze_slows_by_one_of_its_two_modifiers() {
    let speed = |name| {
        let gaze = StatModifier {
            name,
            level: 3,
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        speed_under(gaze, SourceStatFacts::default())
    };
    assert_eq!(
        speed("modifier_medusa_stone_gaze_facing"),
        Fixed::from_int(325)
    );
    assert!(speed("modifier_medusa_stone_gaze_slow") < Fixed::from_int(325));
}

#[test]
fn bull_rush_hastens_by_what_its_intrinsic_modifier_tells_in_all() {
    let rush = |name, told_pace| StatModifier {
        name,
        level: 1,
        self_cast: true,
        stacks: 2,
        told_pace,
        ..StatModifier::default()
    };
    let one = rush("modifier_spirit_breaker_bull_rush", None);
    let idle = rush("modifier_spirit_breaker_bull_rush_intrinsic", Some(0));
    let all = rush("modifier_spirit_breaker_bull_rush_intrinsic", Some(600));
    let fast = rush("modifier_spirit_breaker_bull_rush_intrinsic", Some(10_000));
    let speed = |modifiers: &[StatModifier<'_>]| {
        compute_derived_stats(stat_inputs(HeroId::AXE.into()), modifiers).move_speed
    };
    assert_eq!(speed(&[one, one]), Fixed::from_int(325));
    assert_eq!(speed(&[all, one, one]), Fixed::from_int(325).scale_pct(106));

    // Idle Bull Rush intrinsic (0% bonus) must not lift the 550 MS cap; active Bull Rush does.
    let mut boosted = stat_inputs(HeroId::AXE.into());
    boosted.base_ms_s2 = 600;
    assert_eq!(
        compute_derived_stats(boosted, &[idle]).move_speed,
        Fixed::from_int(550)
    );
    assert_eq!(
        compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[fast]).move_speed,
        Fixed::from_int(650)
    );
}

#[test]
fn take_aim_slows_sniper_and_lends_him_range() {
    let aim = StatModifier {
        name: "modifier_sniper_take_aim_bonus",
        level: 4,
        self_cast: true,
        ..StatModifier::default()
    };
    let still = compute_derived_stats(stat_inputs(HeroId::SNIPER.into()), &[]);
    let aiming = compute_derived_stats(stat_inputs(HeroId::SNIPER.into()), &[aim]);
    assert_eq!(aiming.move_speed, still.move_speed.scale_pct(35));
    assert!(aiming.attack_range > still.attack_range);
}

#[test]
fn shrapnel_slows_whoever_stands_in_it() {
    let shrapnel = StatModifier {
        name: "modifier_sniper_shrapnel_slow",
        level: 4,
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    assert_eq!(
        speed_under(shrapnel, SourceStatFacts::default()),
        Fixed::from_int(325).scale_pct(75)
    );
}

#[test]
fn a_kez_with_his_sai_strikes_sooner_and_nearer() {
    let with = |ability| {
        let mut inputs = stat_inputs(HeroId::KEZ.into());
        let held = [stub_ability(ability)];
        inputs.abilities = &held;
        inputs.bat_s2 = Some(1.9);
        inputs.base_range = Fixed::from_int(225);
        let stats = compute_derived_stats(inputs, &[]);
        (stats.attack_time, stats.attack_range)
    };
    let (katana_time, katana_range) = with(AbilityId::ECHO_SLASH);
    let (sai_time, sai_range) = with(AbilityId::FALCON_RUSH);
    assert_eq!(katana_range - sai_range, Fixed::from_int(75));
    assert_eq!(sai_time * 19 / 15, katana_time);
}

#[test]
fn a_meepo_with_clones_gets_his_share_of_what_the_items_give() {
    let hyperstone = dotaoss_core::item_by_key("item_hyperstone").expect("an item");
    let hyperstone = [Some(equipped_stat_item(hyperstone))];
    let attack_speed = |rank: u8, items: &[Option<ItemView>]| {
        let together = [AbilityView {
            level: Some(rank),
            ..stub_ability(AbilityId::DIVIDED_WE_STAND)
        }];
        let inputs = StatInputs {
            abilities: &together,
            items,
            ..stat_inputs(HeroId::MEEPO.into())
        };
        compute_derived_stats(inputs, &[]).attack_speed
    };
    let quickened = |rank| attack_speed(rank, &hyperstone) - attack_speed(rank, &[]);
    assert_eq!(quickened(0), 60);
    assert_eq!(quickened(1), 30);
    assert_eq!(quickened(3), 15);
}

#[test]
fn dust_slows_only_whom_it_reveals() {
    let dust = StatModifier {
        name: "modifier_item_dustofappearance",
        level: 1,
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    let speed = |hides| {
        let source = SourceStatFacts {
            hides,
            ..SourceStatFacts::default()
        };
        speed_under(dust, source)
    };
    assert_eq!(speed(false), Fixed::from_int(325));
    assert_eq!(speed(true), Fixed::from_int(260));
}

#[test]
fn battle_hunger_slows_only_who_turns_from_axe() {
    let speed = |faces_away| {
        let hunger = StatModifier {
            name: "modifier_axe_battle_hunger",
            level: 1,
            caster_team_is_enemy: true,
            faces_away,
            ..StatModifier::default()
        };
        speed_under(hunger, SourceStatFacts::default())
    };
    assert_eq!(speed(false), Fixed::from_int(325));
    assert_eq!(speed(true), Fixed::from_int(325).scale_pct(84));
}

#[test]
fn glimmer_cape_adds_its_flat_speed_once_faded() {
    let cape = dotaoss_core::item_by_key("item_glimmer_cape").expect("the cape");
    let Some(dotaoss_core::UseSpec::Invisibility(spec)) =
        dotaoss_core::item_def(cape).map(|def| def.effect)
    else {
        panic!("the cape hides its target");
    };
    let speed = |elapsed, hides| {
        let glimmer = StatModifier {
            name: "modifier_item_glimmer_cape_fade",
            level: 1,
            inflictor: Some(dotaoss_proto::Inflictor::Item(cape)),
            elapsed,
            ..StatModifier::default()
        };
        speed_under(
            glimmer,
            SourceStatFacts {
                hides,
                ..SourceStatFacts::default()
            },
        )
    };
    assert_eq!(speed(0, false), Fixed::from_int(325));
    assert_eq!(
        speed(0, true),
        Fixed::from_int(325),
        "already-invisible wearer must not gain +20 MS at elapsed = 0 before Glimmer fade completes"
    );
    assert_eq!(
        speed(3, true),
        Fixed::from_int(325),
        "already-invisible wearer must not gain +20 MS at 0.1s before Glimmer fade completes"
    );
    assert_eq!(
        speed(spec.fade_ticks, false),
        Fixed::from_int(325),
        "visible wearer re-fading after breaking Glimmer invisibility must not keep +20 MS"
    );
    assert_eq!(speed(spec.fade_ticks, true), Fixed::from_int(345));
}

#[test]
fn the_ash_legion_shield_slows_its_user_and_not_the_allies_it_shields() {
    let speed = |self_cast| {
        let shield = StatModifier {
            name: "modifier_item_ash_legion_shield",
            level: 1,
            self_cast,
            ..StatModifier::default()
        };
        speed_under(shield, SourceStatFacts::default())
    };
    assert_eq!(speed(false), Fixed::from_int(325));
    assert_eq!(speed(true), Fixed::from_int(305));
}

#[test]
fn the_polliwog_charm_hastens_in_water_alone() {
    let speed = |in_water| {
        let charm = StatModifier {
            name: "modifier_item_polliwog_charm_buff",
            level: 1,
            ..StatModifier::default()
        };
        let source = SourceStatFacts {
            in_water,
            ..SourceStatFacts::default()
        };
        speed_under(charm, source)
    };
    assert_eq!(speed(false), Fixed::from_int(325));
    assert_eq!(speed(true), Fixed::from_ratio(715, 2));
}

#[test]
fn a_hexed_hero_walks_as_slow_as_what_it_was_turned_into() {
    for (name, speed) in [
        ("modifier_lion_voodoo", 120),
        ("modifier_shadow_shaman_voodoo", 100),
    ] {
        let hex = StatModifier {
            name,
            level: 4,
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        assert_eq!(
            speed_under(hex, SourceStatFacts::default()),
            Fixed::from_int(speed),
            "{name}"
        );
    }
}

#[test]
fn fervor_quickens_attacks_by_its_stacks() {
    let attack_speed = |stacks| {
        let fervor = StatModifier {
            name: "modifier_troll_warlord_fervor",
            level: 4,
            stacks,
            self_cast: true,
            ..StatModifier::default()
        };
        compute_derived_stats(stat_inputs(HeroId::TROLL_WARLORD.into()), &[fervor]).attack_speed
    };
    let idle = attack_speed(0);
    assert_eq!(attack_speed(1) - idle, 30);
    assert_eq!(attack_speed(10) - idle, 300);
}

#[test]
fn strafe_quickens_clinkz_and_his_archers_by_a_share_of_it() {
    let strafe = StatModifier {
        name: "modifier_clinkz_strafe",
        level: 4,
        ..StatModifier::default()
    };
    let quickened = |inputs: fn() -> StatInputs<'static>| {
        compute_derived_stats(inputs(), &[strafe]).attack_speed
            - compute_derived_stats(inputs(), &[]).attack_speed
    };
    let clinkz = quickened(|| stat_inputs(HeroId::CLINKZ.into()));
    let archer = quickened(|| {
        stat_inputs(DerivedUnit::Other {
            kind: UnitKind::Summon,
            def: Some(&dotaoss_core::RANGED_CREEP),
        })
    });
    assert!(archer > 0);
    assert!(archer < clinkz, "{archer} is a share of {clinkz}");
}

#[test]
fn switching_to_the_sai_hastens_kez() {
    let speed = |talent: Option<&str>| {
        let mut inputs = stat_inputs(HeroId::KEZ.into());
        inputs.talents = talent.map(|key| talent_named(HeroId::KEZ, key));
        let flutter = StatModifier {
            name: "modifier_kez_switch_weapons_flutter_sai",
            level: 1,
            self_cast: true,
            ..StatModifier::default()
        };
        compute_derived_stats(inputs, &[flutter]).move_speed
    };
    assert_eq!(speed(None), Fixed::from_int(364));
    assert_eq!(
        speed(Some("special_bonus_unique_kez_switch_weapons_swap_bonus")),
        Fixed::from_ratio(767, 2)
    );
}

#[test]
fn stonefeather_satchel_gives_speed_as_feathers_and_armor_as_stones() {
    let worn = |feathers| {
        let mut inputs = stat_inputs(HeroId::KEZ.into());
        inputs.neutral = Some(NeutralEquipmentView {
            artifact: Some(dotaoss_core::STONEFEATHER_SATCHEL),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView {
                on: Some(feathers),
                ..dotaoss_proto::OwnNeutralView::default()
            }),
        });
        let stats = compute_derived_stats(inputs, &[]);
        (stats.move_speed, stats.armor)
    };
    let (fast, soft) = worn(true);
    let (slow, hard) = worn(false);
    assert_eq!(fast - slow, Fixed::from_int(15));
    assert_eq!(hard - soft, Fixed::from_int(5));
}

#[test]
fn an_effect_of_two_sides_helps_an_ally_and_hinders_an_enemy() {
    for name in [
        "modifier_warlock_shadow_word",
        "modifier_abaddon_mist_coil_effect",
    ] {
        let speed = |caster_team_is_enemy| {
            let laid = StatModifier {
                name,
                level: 4,
                caster_team_is_enemy,
                caster: Some(CasterFacts {
                    hero: HeroId::WARLOCK,
                    talents: talent_named(HeroId::WARLOCK, "special_bonus_unique_warlock_7"),
                    level: 12,
                    scepter: false,
                    shard: false,
                }),
                ..StatModifier::default()
            };
            compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[laid]).move_speed
        };
        assert!(speed(true) < Fixed::from_int(325), "{name} slows an enemy");
        assert!(
            speed(false) > Fixed::from_int(325),
            "{name} hastens an ally"
        );
    }
}

#[test]
fn rank_three_archer_aura_contributes_move_speed_only() {
    let creep = || {
        stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepMelee,
            def: Some(&dotaoss_core::MELEE_CREEP),
        })
    };
    let aura = StatModifier {
        name: "modifier_necronomicon_archer_aura",
        caster_ability_rank: Some(3),
        ..StatModifier::default()
    };
    let control = compute_derived_stats(creep(), &[]);
    let affected = compute_derived_stats(creep(), &[aura]);
    assert_eq!(affected.move_speed, Fixed::from_ratio(1417, 4));
    assert_eq!(affected.attack_speed, control.attack_speed);
}

#[test]
fn spirit_bear_uses_its_own_movement_and_armor_talents() {
    let inputs = || {
        stat_inputs(DerivedUnit::SpiritBear {
            level: 1,
            needs_attributes: false,
        })
    };
    let control = compute_derived_stats(inputs(), &[]);
    let trained = compute_derived_stats(
        StatInputs {
            talents: Some(
                Talents::default()
                    .with(TalentSlot::of::<1>())
                    .expect("valid talent slot")
                    .with(TalentSlot::of::<2>())
                    .expect("valid talent slot"),
            ),
            ..inputs()
        },
        &[],
    );
    assert_eq!(trained.move_speed, control.move_speed + Fixed::from_int(15));
    assert_eq!(trained.armor, control.armor + Fixed::from_int(4));
}

#[test]
fn assault_aura_adds_armor_and_attack_speed_to_lane_creeps() {
    let mut inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepMelee,
        def: Some(&dotaoss_core::MELEE_CREEP),
    });
    inputs.base_armor_s2 = Some(2.0);
    let aura = StatModifier {
        name: "modifier_item_assault_positive_armor",
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[aura]);
    assert_eq!(stats.armor, Fixed::from_int(7));
    assert_eq!(stats.attack_speed, 130);
}

#[test]
fn pipe_aura_multiplies_lane_creep_magic_damage_taken() {
    let mut inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepMelee,
        def: Some(&dotaoss_core::MELEE_CREEP),
    });
    inputs.base_mr_pct_s2 = Some(25.0);
    let aura = StatModifier {
        name: "modifier_item_pipe_aura",
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[aura]);
    assert_eq!(stats.magic_resist, Fixed::from_ratio(31, 100));
}

/// The stats of a level 1 hero who wears these.
fn stats_wearing(hero: HeroId, modifiers: &[StatModifier<'_>]) -> DerivedStats {
    compute_derived_stats(stat_inputs(hero.into()), modifiers)
}

fn worn_by_itself(name: &str, level: u8, stacks: u32) -> StatModifier<'_> {
    StatModifier {
        name,
        level,
        stacks,
        self_cast: true,
        ..StatModifier::default()
    }
}

#[test]
fn natures_guise_speeds_treant_up_once_and_only_by_a_tree() {
    let learned = worn_by_itself("modifier_treant_natures_guise", 1, 0);
    let walking = |stacks| worn_by_itself("modifier_treant_natures_guise_tree_walking", 1, stacks);
    let speed = |modifiers: &[_]| stats_wearing(HeroId::TREANT, modifiers).move_speed;
    let bare = speed(&[]);
    assert_eq!(speed(&[learned]), bare);
    assert_eq!(speed(&[learned, walking(1)]), bare);
    assert_eq!(speed(&[learned, walking(2)]), bare.scale_pct(110));
}

#[test]
fn moonlight_shadow_speeds_up_who_has_faded_revealed_or_not() {
    let shadow = worn_by_itself("modifier_mirana_moonlight_shadow", 2, 0);
    let faded = StatModifier {
        inflictor: Some(dotaoss_proto::Inflictor::Ability(
            AbilityId::MOONLIGHT_SHADOW,
        )),
        ..worn_by_itself("modifier_invisible", 1, 0)
    };
    let speed = |modifiers: &[_]| stats_wearing(HeroId::MIRANA, modifiers).move_speed;
    assert_eq!(speed(&[shadow]), speed(&[]));
    assert_eq!(speed(&[shadow, faded]), speed(&[]).scale_pct(112));
}

#[test]
fn cloak_and_dagger_keeps_bonus_move_speed_when_revealed() {
    let speed = |hero: HeroId, hides, modifiers: &[StatModifier<'_>]| {
        let inputs = StatInputs {
            talents: Some(Talents { bits: 1 }),
            source: SourceStatFacts {
                hides,
                ..SourceStatFacts::default()
            },
            ..stat_inputs(hero.into())
        };
        compute_derived_stats(inputs, modifiers).move_speed
    };
    let base = Fixed::from_int(325);
    let cloak = StatModifier {
        inflictor: Some(dotaoss_proto::Inflictor::Ability(
            AbilityId::CLOAK_AND_DAGGER,
        )),
        ..worn_by_itself("modifier_invisible", 1, 0)
    };
    assert_eq!(speed(HeroId::RIKI, true, &[cloak]), base.scale_pct(110));
    assert_eq!(speed(HeroId::RIKI, false, &[cloak]), base.scale_pct(110));
    assert_eq!(speed(HeroId::RIKI, false, &[]), base);
}

#[test]
fn a_nyx_out_of_vendetta_keeps_none_of_the_shards_speed() {
    let nyx = StatModifier {
        caster: Some(CasterFacts {
            hero: HeroId::NYX_ASSASSIN,
            talents: Talents { bits: 0 },
            level: 18,
            scepter: false,
            shard: true,
        }),
        ..worn_by_itself("modifier_nyx_assassin_vendetta_fast", 2, 0)
    };
    let vendetta = StatModifier {
        name: "modifier_nyx_assassin_vendetta",
        ..nyx
    };
    let speed = |modifiers: &[_]| stats_wearing(HeroId::NYX_ASSASSIN, modifiers).move_speed;
    assert_eq!(speed(&[nyx]), speed(&[]));
    assert_eq!(
        speed(&[vendetta, nyx]),
        Fixed::from_int(rules::MAX_MOVE_SPEED)
    );
}

/// The share of its speed an Axe keeps under what an enemy laid, or a friend.
fn pace_kept(friend: bool, modifiers: &[StatModifier<'_>]) -> i32 {
    let laid: Vec<_> = modifiers
        .iter()
        .map(|modifier| StatModifier {
            self_cast: false,
            caster_team_is_enemy: !friend,
            ..*modifier
        })
        .collect();
    let speed = |modifiers: &[_]| stats_wearing(HeroId::AXE, modifiers).move_speed.raw;
    (i64::from(speed(&laid)) * 1_000 / i64::from(speed(&[]))) as i32
}

#[test]
fn decrepify_and_demonic_purge_slow_no_friend() {
    let decrepify = worn_by_itself("modifier_pugna_decrepify", 1, 0);
    assert_eq!(pace_kept(false, &[decrepify]), 550);
    assert_eq!(pace_kept(true, &[decrepify]), 1_000);
    let purge = StatModifier {
        ticks_left: Some(75),
        ticks_total: Some(150),
        elapsed: 75,
        ..worn_by_itself("modifier_shadow_demon_purge_slow", 1, 0)
    };
    assert_eq!(pace_kept(false, &[purge]), 400);
    assert_eq!(pace_kept(true, &[purge]), 1_000);
}

#[test]
fn open_wounds_ebb_step_by_step() {
    let after = |seconds: u32| {
        let wounds = StatModifier {
            elapsed: seconds * 30 + 1,
            ticks_total: Some(210),
            ticks_left: Some(209 - seconds * 30),
            ..worn_by_itself("modifier_life_stealer_open_wounds", 1, 0)
        };
        pace_kept(false, &[wounds])
    };
    let kept: Vec<i32> = (0..7).map(after).collect();
    assert_eq!(kept, [500, 500, 600, 700, 800, 900, 900]);
}

#[test]
fn plasma_field_upheaval_a_plague_and_a_hunters_mark_slow_as_they_tell() {
    let plasma = worn_by_itself("modifier_razor_plasma_field_slow", 4, 24);
    assert_eq!(pace_kept(false, &[plasma]), 760);
    let upheaval = StatModifier {
        source_damage: Some(42),
        ..worn_by_itself("modifier_warlock_upheaval", 4, 0)
    };
    assert_eq!(pace_kept(false, &[upheaval]), 580);
    let plague = worn_by_itself("modifier_venomancer_noxious_plague_secondary", 1, 0);
    assert_eq!(pace_kept(false, &[plague]), 500);
    let marked = worn_by_itself("modifier_hoodwink_hunters_mark", 1, 0);
    assert_eq!(pace_kept(false, &[marked]), 750);
}

#[test]
fn each_blow_of_a_tombstone_zombie_slows_and_so_does_a_bite() {
    let blow = worn_by_itself("modifier_undying_tombstone_zombie_deathstrike_slow", 2, 0);
    assert_eq!(pace_kept(false, &[blow]), 950);
    assert_eq!(pace_kept(false, &[blow; 3]), 850);
    let bitten = worn_by_itself("modifier_undying_bite_zombie", 1, 0);
    assert_eq!(pace_kept(false, &[bitten]), 750);
}

#[test]
fn drow_ranger_walks_slower_while_she_shoots_a_multishot() {
    let shooting = worn_by_itself("modifier_drow_ranger_multishot", 1, 0);
    let speed = |modifiers: &[_]| stats_wearing(HeroId::DROW_RANGER, modifiers).move_speed;
    assert_eq!(speed(&[shooting]), speed(&[]).scale_pct(65));
}

#[test]
fn whoever_drafts_berserkers_rage_runs_faster_with_a_melee_weapon() {
    let rage = worn_by_itself("modifier_troll_warlord_berserkers_rage", 4, 0);
    let gained = |is_ranged| {
        let speed = |modifiers: &[_]| {
            let inputs = StatInputs {
                is_ranged,
                ..stat_inputs(HeroId::PUDGE.into())
            };
            compute_derived_stats(inputs, modifiers).move_speed
        };
        speed(&[rage]) - speed(&[])
    };
    assert_eq!(gained(false), Fixed::from_int(30));
    assert_eq!(gained(true), Fixed::ZERO);
}

#[test]
fn ebb_and_flow_speed_grows_and_stops_with_the_rest_of_the_speed() {
    let morphling = |modifiers: &[_]| {
        let inputs = StatInputs {
            attributes: Attributes {
                agility: Fixed::from_int(200),
                ..Attributes::ZERO
            },
            ..stat_inputs(HeroId::MORPHLING.into())
        };
        compute_derived_stats(inputs, modifiers).move_speed
    };
    let flow = worn_by_itself("modifier_morphling_ebb_and_flow_intrinsic", 1, 0);
    let gained = morphling(&[flow]) - morphling(&[]);
    assert!(gained > Fixed::ZERO);
    let smoke = StatModifier {
        told_pace: Some(2_500),
        ..worn_by_itself("modifier_smoke_of_deceit", 1, 0)
    };
    assert_eq!(
        morphling(&[flow, smoke]) - morphling(&[smoke]),
        gained.scale_pct(125)
    );
    let haste = worn_by_itself("modifier_rune_haste", 1, 0);
    assert_eq!(morphling(&[flow, haste]), morphling(&[haste]));
}

#[test]
fn whoever_holds_a_tether_moves_at_the_others_speed_quickened_by_his_own_hastes() {
    let haste = StatModifier {
        told_pace: Some(1_500),
        ..worn_by_itself("modifier_smoke_of_deceit", 1, 0)
    };
    let hold = |speed, modifiers: &[_]| {
        let pace = stats_wearing(HeroId::WISP, modifiers).pace;
        pace.tethered_to(Fixed::from_int(speed))
    };
    assert_eq!(hold(400, &[]), Fixed::from_int(400));
    // Not slower than he is without a boot on.
    assert_eq!(hold(200, &[]), Fixed::from_int(325));
    assert_eq!(hold(400, &[haste]), Fixed::from_int(460));
    assert_eq!(hold(520, &[haste]), Fixed::from_int(rules::MAX_MOVE_SPEED));
}

#[test]
fn some_spells_set_a_speed_whatever_else_would_change_it() {
    let haste = StatModifier {
        told_pace: Some(2_500),
        ..worn_by_itself("modifier_smoke_of_deceit", 1, 0)
    };
    for (name, speed) in [
        ("modifier_treant_super_bloom", Fixed::from_int(345)),
        ("modifier_phoenix_sun_ray", Fixed::ZERO),
        ("modifier_pangolier_gyroshell", Fixed::from_ratio(1, 1_000)),
        (
            "modifier_primal_beast_onslaught_movement_adjustable",
            Fixed::from_ratio(1, 1_000),
        ),
    ] {
        let spell = worn_by_itself(name, 1, 0);
        let told = stats_wearing(HeroId::TREANT, &[haste, spell]).move_speed;
        assert_eq!(told, speed, "{name}");
    }
}

#[test]
fn a_solar_crest_does_half_as_much_for_who_used_it() {
    let crest = |self_cast| StatModifier {
        name: "modifier_item_solar_crest_armor_addition",
        inflictor: Some(dotaoss_proto::Inflictor::Item(
            dotaoss_core::item_by_key("item_solar_crest").expect("the item"),
        )),
        self_cast,
        ..StatModifier::default()
    };
    let bare = stats_wearing(HeroId::LION, &[]);
    let on = |self_cast| {
        let stats = stats_wearing(HeroId::LION, &[crest(self_cast)]);
        (
            stats.move_speed,
            stats.attack_speed - bare.attack_speed,
            stats.armor - bare.armor,
        )
    };
    let speed = |tenths| bare.move_speed.mul_ratio(tenths, 1_000);
    assert_eq!(on(false), (speed(1_150), 60, Fixed::from_int(5)));
    assert_eq!(on(true), (speed(1_075), 30, Fixed::from_ratio(5, 2)));
}

#[test]
fn corrosive_weaponry_does_not_slow_who_is_immune() {
    let speed = |debuff_immune| {
        let inputs = StatInputs {
            source: SourceStatFacts {
                debuff_immune,
                ..SourceStatFacts::default()
            },
            ..stat_inputs(HeroId::AXE.into())
        };
        let corroded = StatModifier {
            caster_team_is_enemy: true,
            self_cast: false,
            ..worn_by_itself("modifier_alchemist_corrosive_weaponry_debuff", 4, 2)
        };
        compute_derived_stats(inputs, &[corroded]).move_speed
    };
    assert!(speed(false) < Fixed::from_int(325));
    assert_eq!(speed(true), Fixed::from_int(325));
}

#[test]
fn skadi_takes_a_share_of_attack_speed() {
    let quick = |modifiers: &[_]| {
        let inputs = StatInputs {
            attributes: Attributes {
                agility: Fixed::from_int(300),
                ..Attributes::ZERO
            },
            ..stat_inputs(HeroId::LUNA.into())
        };
        compute_derived_stats(inputs, modifiers).attack_speed
    };
    let skadi = StatModifier {
        name: "modifier_item_skadi_slow",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    assert_eq!(quick(&[skadi]), quick(&[]) * 3 / 4);
    let of_an_illusion = StatModifier {
        effectiveness: Some(5_000),
        ..skadi
    };
    assert_eq!(quick(&[of_an_illusion]), quick(&[]) * 88 / 100);
}

#[test]
fn upheaval_quickens_allies_by_what_it_tells() {
    let upheaval = StatModifier {
        source_damage: Some(48),
        self_cast: false,
        ..worn_by_itself("modifier_warlock_upheaval_ally", 4, 0)
    };
    let attack_speed = |modifiers: &[_]| stats_wearing(HeroId::SLARK, modifiers).attack_speed;
    assert_eq!(attack_speed(&[upheaval]) - attack_speed(&[]), 48);
}

#[test]
fn enchantress_and_hers_attack_quicker_with_her_talent() {
    let aura = |learned| StatModifier {
        caster: Some(CasterFacts {
            hero: HeroId::ENCHANTRESS,
            talents: if learned {
                talent_named(
                    HeroId::ENCHANTRESS,
                    "special_bonus_unique_enchantress_enchant_attackspeed",
                )
            } else {
                Talents { bits: 0 }
            },
            level: 15,
            scepter: false,
            shard: false,
        }),
        ..worn_by_itself("modifier_enchantress_enchant_intrinsic_aura", 1, 0)
    };
    let attack_speed = |learned| stats_wearing(HeroId::ENCHANTRESS, &[aura(learned)]).attack_speed;
    assert_eq!(attack_speed(true) - attack_speed(false), 30);
}

#[test]
fn afterburner_adds_a_point_of_speed_for_each_stack() {
    let speed = |stacks| {
        let afterburner = worn_by_itself("modifier_gyrocopter_afterburner", 1, stacks);
        stats_wearing(HeroId::GYROCOPTER, &[afterburner]).move_speed
    };
    assert_eq!(speed(17), speed(0) + Fixed::from_int(17));
}

#[test]
fn saltwater_shiv_takes_from_its_victim_what_it_gives_slark() {
    let shiv = |self_cast| StatModifier {
        self_cast,
        ..worn_by_itself("modifier_slark_saltwater_shiv_effect", 4, 0)
    };
    let speed = |modifiers: &[_]| stats_wearing(HeroId::SLARK, modifiers).move_speed;
    let bare = speed(&[]);
    assert_eq!(speed(&[shiv(true)]), bare + Fixed::from_int(16));
    assert_eq!(speed(&[shiv(false)]), bare - Fixed::from_int(16));
}

#[test]
fn each_wex_orb_quickens_invoker_and_the_learned_orb_itself_does_not() {
    let orb = worn_by_itself("modifier_invoker_wex_instance", 7, 0);
    let learned = worn_by_itself("modifier_invoker_wex_intrinsic", 7, 0);
    let attack_speed = |modifiers: &[_]| stats_wearing(HeroId::INVOKER, modifiers).attack_speed;
    let bare = attack_speed(&[]);
    assert_eq!(attack_speed(&[learned]), bare);
    let one = attack_speed(&[learned, orb]) - bare;
    assert!(one > 0);
    assert_eq!(attack_speed(&[learned, orb, orb, orb]) - bare, 3 * one);
}

#[test]
fn alacrity_is_as_strong_as_the_wex_it_was_invoked_with() {
    let gain = |wex| {
        let alacrity = StatModifier {
            orb_levels: Some([1, wex, 1]),
            ..worn_by_itself("modifier_invoker_alacrity", 1, 0)
        };
        stats_wearing(HeroId::INVOKER, &[alacrity]).attack_speed
            - stats_wearing(HeroId::INVOKER, &[]).attack_speed
    };
    assert_eq!(gain(1), 10);
    assert_eq!(gain(4), 46);
}

#[test]
fn crude_shortens_the_time_between_attacks() {
    let crude = crate::catalogue::catalogue()
        .item_by_key("item_enhancement_crude")
        .expect("Crude is an enhancement");
    let time = |enchantment| {
        let mut inputs = stat_inputs(HeroId::SVEN.into());
        inputs.neutral = Some(NeutralEquipmentView {
            artifact: Some(dotaoss_core::STONEFEATHER_SATCHEL),
            enchantment,
            own: Some(dotaoss_proto::OwnNeutralView {
                on: Some(false),
                ..dotaoss_proto::OwnNeutralView::default()
            }),
        });
        compute_derived_stats(inputs, &[]).attack_time
    };
    let crude = dotaoss_proto::NeutralEnchantmentView {
        item: crude,
        level: 1,
    };
    let attack_speed = stats_wearing(HeroId::SVEN, &[]).attack_speed;
    let at_base = |ms| dotaoss_core::attack_duration(ms, Fixed::from_int(attack_speed));
    assert_eq!(time(None), at_base(1_700));
    assert_eq!(time(Some(crude)), at_base(1_581));
}

#[test]
fn a_hero_that_drafts_an_ability_of_the_sai_keeps_his_own_attack_time_and_range() {
    let falcon_rush = [stub_ability(AbilityId::FALCON_RUSH)];
    let stance = StatModifier {
        name: "modifier_kez_sai",
        ..StatModifier::default()
    };
    let stats = |abilities, modifiers: &[StatModifier<'_>]| {
        let inputs = StatInputs {
            abilities,
            bat_s2: Some(1.8),
            base_range: Fixed::from_int(425),
            is_ranged: true,
            ..stat_inputs(HeroId::WEAVER.into())
        };
        let stats = compute_derived_stats(inputs, modifiers);
        (stats.attack_time, stats.attack_range)
    };
    let own = stats(&[], &[]);
    assert_eq!(stats(&falcon_rush, &[]), own);
    assert_eq!(stats(&[], &[stance]), own);
}

#[test]
fn a_drafted_kez_in_his_sai_alone_attacks_at_their_pace() {
    let stance = |name| stats_wearing(HeroId::KEZ, &[worn_by_itself(name, 1, 0)]).attack_time;
    assert!(stance("modifier_kez_sai") < stance("modifier_kez_katana"));
}

#[test]
fn an_innate_off_the_bar_still_lifts_windrangers_speed_limit() {
    let tailwind = AbilityView {
        level: Some(1),
        ..stub_ability(AbilityId::TAILWIND)
    };
    let mut inputs = stat_inputs(HeroId::WINDRUNNER.into());
    inputs.base_ms_s2 = 900;
    inputs.hidden_abilities = std::slice::from_ref(&tailwind);
    assert_eq!(
        compute_derived_stats(inputs, &[]).move_speed,
        Fixed::from_int(600)
    );
}

#[test]
fn intelligence_adds_to_the_base_magic_resistance_that_others_multiply() {
    let resist_under = |auras: &[StatModifier<'_>]| {
        let mut inputs = stat_inputs(HeroId::PUCK.into());
        inputs.base_mr_pct_s2 = Some(25.0);
        inputs.attributes.intelligence = Fixed::from_int(80);
        compute_derived_stats(inputs, auras).magic_resist
    };
    assert_eq!(resist_under(&[]), Fixed::from_ratio(35, 100));
    let pipe = StatModifier {
        name: "modifier_item_pipe_aura",
        ..StatModifier::default()
    };
    // 1 - (1 - 0.35) * (1 - 0.08)
    assert_eq!(resist_under(&[pipe]), Fixed::from_ratio(402, 1000));
}

#[test]
fn courier_at_level_five_moves_at_330() {
    let mut inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::Courier,
        def: Some(&dotaoss_core::COURIER),
    });
    inputs.base_ms_s2 = 290;
    inputs.level = 5;
    let derived = compute_derived_stats(inputs, &[]);
    assert_eq!(derived.move_speed, Fixed::from_int(330));
}

#[test]
fn lina_fiery_soul_stacks_apply_fractional_speed_and_attack_speed() {
    let mut inputs = stat_inputs(HeroId::LINA.into());
    inputs.base_ms_s2 = 290;
    let fiery_soul = StatModifier {
        name: "modifier_lina_fiery_soul",
        level: 2,
        stacks: 7,
        ..StatModifier::default()
    };
    let derived = compute_derived_stats(inputs, &[fiery_soul]);
    assert_eq!(derived.move_speed, Fixed::from_ratio(32_045, 100));
    assert_eq!(derived.attack_speed, 198);
}

/// The attack speed a hero gains from one modifier that `caster` laid.
fn attack_speed_gained(name: &str, caster: CasterFacts) -> i32 {
    let modifier = StatModifier {
        name,
        level: 4,
        caster: Some(caster),
        ..StatModifier::default()
    };
    let speed = |modifiers: &[StatModifier<'_>]| {
        compute_derived_stats(stat_inputs(HeroId::LINA.into()), modifiers).attack_speed
    };
    speed(&[modifier]) - speed(&[])
}

#[test]
fn a_siphon_of_a_death_prophet_with_a_scepter_steals_attack_speed() {
    let death_prophet = |scepter| CasterFacts {
        hero: HeroId::DEATH_PROPHET,
        talents: Talents::default(),
        level: 25,
        scepter,
        shard: false,
    };
    let own = "modifier_death_prophet_spirit_siphon";
    assert_eq!(attack_speed_gained(own, death_prophet(true)), 120);
    assert_eq!(attack_speed_gained(own, death_prophet(false)), 0);
    // Its victim loses as much, down to the least an attack speed may be.
    let slow = "modifier_death_prophet_spirit_siphon_slow";
    assert!(attack_speed_gained(slow, death_prophet(true)) <= -80);
    assert_eq!(attack_speed_gained(slow, death_prophet(false)), 0);
}

#[test]
fn shadow_strike_tracker_buff_does_not_unconditionally_add_attack_speed() {
    let queen = |talents| CasterFacts {
        hero: HeroId::QUEEN_OF_PAIN,
        talents,
        level: 25,
        scepter: false,
        shard: false,
    };
    let buff = "modifier_queenofpain_shadow_strike_buff";
    let talent = "special_bonus_unique_queen_of_pain_1";
    let talents = talent_named(HeroId::QUEEN_OF_PAIN, talent);
    assert_eq!(attack_speed_gained(buff, queen(talents)), 0);
    assert_eq!(attack_speed_gained(buff, queen(Talents::default())), 0);
}

/// The speed of a hero of 300 with these modifiers on it.
fn move_speed_under(modifiers: &[StatModifier<'_>]) -> i32 {
    let mut inputs = stat_inputs(HeroId::LINA.into());
    inputs.base_ms_s2 = 300;
    compute_derived_stats(inputs, modifiers).move_speed.to_int()
}

/// One modifier a hero laid, or a summon of that hero's.
fn laid_by(hero: HeroId, summon: bool, name: &'static str) -> StatModifier<'static> {
    StatModifier {
        name,
        level: 1,
        caster: Some(CasterFacts {
            hero,
            talents: Talents::default(),
            level: 25,
            scepter: false,
            shard: true,
        }),
        laid_by_summon: summon,
        ..StatModifier::default()
    }
}

#[test]
fn a_curse_of_the_forest_slows_once_for_each_that_lays_it() {
    let of = |summon, name| laid_by(HeroId::FURION, summon, name);
    // Dota also lays one modifier that counts the others, whoever laid them.
    let count = of(false, "modifier_furion_curse_of_the_forest");
    let prophets = of(false, "modifier_furion_curse_of_the_forest_instance");
    let treants = of(true, "modifier_furion_curse_of_the_forest_instance");
    assert_eq!(move_speed_under(&[count]), 300);
    assert_eq!(move_speed_under(&[count, prophets]), 270);
    assert_eq!(move_speed_under(&[count, treants]), 285);
    assert_eq!(move_speed_under(&[count, treants, treants, prophets]), 240);
}

#[test]
fn the_roars_of_a_druid_and_his_bear_add_up_on_whom_they_frighten() {
    let roar = |summon| {
        let name = "modifier_lone_druid_savage_roar";
        StatModifier {
            caster_team_is_enemy: true,
            ..laid_by(HeroId::LONE_DRUID, summon, name)
        }
    };
    assert_eq!(move_speed_under(&[roar(false)]), 360);
    assert_eq!(move_speed_under(&[roar(true)]), 360);
    assert_eq!(move_speed_under(&[roar(false), roar(true)]), 420);
}

#[test]
fn nothing_slows_whom_a_dead_shot_frightens_nor_whom_a_box_holds() {
    let by_muerta = |name| laid_by(HeroId::MUERTA, false, name);
    let slow = by_muerta("modifier_muerta_the_calling_aura_slow");
    let fear = by_muerta("modifier_muerta_dead_shot_fear");
    let boxed = laid_by(
        HeroId::RINGMASTER,
        false,
        "modifier_ringmaster_the_box_buff",
    );
    assert!(move_speed_under(&[slow]) < 300);
    assert_eq!(move_speed_under(&[slow, fear]), 300);
    assert_eq!(move_speed_under(&[slow, boxed]), 300);
}

#[test]
fn an_archer_aura_hastens_the_steps_of_a_hero_and_not_its_attacks() {
    let aura = StatModifier {
        name: "modifier_necronomicon_archer_aura",
        caster_ability_rank: Some(3),
        ..StatModifier::default()
    };
    let speeds = |modifiers: &[StatModifier<'_>]| {
        let stats = compute_derived_stats(stat_inputs(HeroId::LINA.into()), modifiers);
        (stats.move_speed, stats.attack_speed)
    };
    let (bare, hastened) = (speeds(&[]), speeds(&[aura]));
    assert!(hastened.0 > bare.0);
    assert_eq!(hastened.1, bare.1);
}

#[test]
fn a_supercharged_lina_gains_from_every_stack_of_fiery_soul() {
    let gained = |stacks| {
        let fiery_soul = StatModifier {
            name: "modifier_lina_fiery_soul",
            level: 4,
            stacks,
            ..StatModifier::default()
        };
        let bare = compute_derived_stats(stat_inputs(HeroId::LINA.into()), &[]);
        let fiery = compute_derived_stats(stat_inputs(HeroId::LINA.into()), &[fiery_soul]);
        fiery.attack_speed - bare.attack_speed
    };
    // Supercharged lets her hold 12, five more than she may without.
    assert_eq!(gained(12) * 7, gained(7) * 12);
    assert!(gained(7) > 0);
}

#[test]
fn largo_speed_talent_applies_fractional_percentage_to_allies() {
    let inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepMelee,
        def: Some(&dotaoss_core::MELEE_CREEP),
    });
    let modifier = StatModifier {
        name: "modifier_largo_song_speed_burst",
        level: 1,
        caster: Some(CasterFacts {
            hero: HeroId::LARGO,
            talents: talent_named(HeroId::LARGO, "special_bonus_unique_largo_7"),
            level: 25,
            scepter: false,
            shard: false,
        }),
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[modifier]);
    assert_eq!(stats.move_speed, Fixed::from_ratio(3926, 10));
}

#[test]
fn level_four_tether_haste_applies_to_a_dominated_neutral() {
    let mut inputs = stat_inputs(DerivedUnit::Other {
        kind: UnitKind::CreepNeutral,
        def: None,
    });
    inputs.base_ms_s2 = 370;
    let modifier = StatModifier {
        name: "modifier_wisp_tether_haste",
        level: 4,
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[modifier]);
    assert_eq!(stats.move_speed, Fixed::from_ratio(2072, 5));
}

#[test]
fn morphling_agility_adds_speed_and_ranged_attack_range() {
    let mut inputs = stat_inputs(HeroId::MORPHLING.into());
    inputs.attributes.agility = Fixed::from_int(80);
    inputs.base_ms_s2 = 285;
    inputs.base_range = Fixed::from_int(350);
    inputs.is_ranged = true;
    let innate = StatModifier {
        name: "modifier_morphling_ebb_and_flow_intrinsic",
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[innate]);
    assert_eq!(stats.move_speed, Fixed::from_int(297));
    assert_eq!(stats.attack_range, Fixed::from_int(370));
}

#[test]
fn chaos_knight_armageddon_stacks_carry_the_recorded_speed_bonus() {
    let inputs = stat_inputs(HeroId::CHAOS_KNIGHT.into());
    let modifier = StatModifier {
        name: "modifier_chaos_knight_armageddon",
        stacks: 22,
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[modifier]);
    assert_eq!(stats.move_speed, Fixed::from_int(347));
}

#[test]
fn centaur_horsepower_replaces_the_boots_bonus_when_stronger() {
    let mut inputs = stat_inputs(HeroId::CENTAUR.into());
    let boots = [Some(equipped_stat_item(ItemId::BOOTS))];
    inputs.items = &boots;
    inputs.attributes.strength = Fixed::from_int(200);
    inputs.base_ms_s2 = 295;
    let innate = StatModifier {
        name: "modifier_centaur_horsepower",
        ..StatModifier::default()
    };
    let stats = compute_derived_stats(inputs, &[innate]);
    assert_eq!(
        stats.move_speed,
        Fixed::from_int(295) + Fixed::from_int(200) * Fixed::from_ratio(40, 100)
    );
}

#[test]
fn carried_dragon_lance_adds_build_6997_ranged_attack_range() {
    let mut inputs = stat_inputs(HeroId::DROW_RANGER.into());
    let items = [Some(equipped_stat_item(ItemId::DRAGON_LANCE))];
    inputs.is_ranged = true;
    inputs.base_range = Fixed::from_int(625);
    inputs.items = &items;
    let derived = compute_derived_stats(inputs, &[]);
    assert_eq!(derived.attack_range, Fixed::from_int(755));
}

#[test]
fn learned_drow_attack_range_talent_adds_seventy_five_range() {
    let mut inputs = stat_inputs(HeroId::DROW_RANGER.into());
    let keys = dotaoss_core::hero_talent_keys(HeroId::DROW_RANGER).unwrap();
    let index = keys
        .iter()
        .position(|key| *key == "special_bonus_attack_range_75")
        .unwrap();
    inputs.talents = Some(
        Talents::default()
            .with(TalentSlot::new(index as u8).expect("valid talent slot"))
            .expect("valid talent slot"),
    );
    inputs.is_ranged = true;
    inputs.base_range = Fixed::from_int(625);
    let derived = compute_derived_stats(inputs, &[]);
    assert_eq!(derived.attack_range, Fixed::from_int(700));
}

#[test]
fn troll_melee_stance_uses_melee_range_and_base_attack_time() {
    let mut inputs = stat_inputs(HeroId::TROLL_WARLORD.into());
    let stance = [AbilityView {
        on: true,
        ..stub_ability(AbilityId::SWITCH_STANCE)
    }];
    inputs.abilities = &stance;
    inputs.is_ranged = true;
    inputs.base_range = Fixed::from_int(500);
    let modifier = StatModifier {
        name: "modifier_troll_warlord_switch_stance",
        ..StatModifier::default()
    };
    let derived = compute_derived_stats(inputs, &[modifier]);
    assert_eq!(derived.attack_range, Fixed::from_int(150));
    assert_eq!(derived.attack_time, 1400);
}

#[test]
fn bat_ms_preserves_exact_milliseconds_without_30hz_quantization() {
    let derived = compute_hero_derived_stats(
        HeroId::ANTIMAGE,
        false,
        false,
        false,
        Attributes::ZERO,
        Some(0.0),
        Some(25.0),
        310,
        1800,
        Some(1.45),
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[],
    );
    assert_eq!(
        derived.attack_time, 1450,
        "1.45s BAT at 100 AS must yield 1450ms, not 30Hz-quantized 1466ms"
    );
}

#[test]
fn source_disperser_buff_reaches_the_speed_cap_at_application() {
    let inputs = stat_inputs(HeroId::RIKI.into());
    let suppress = StatModifier {
        name: "modifier_disperser_movespeed_buff",
        ticks_left: Some(120),
        ticks_total: Some(120),
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::DISPERSER)),
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs, &[suppress]).move_speed,
        Fixed::from_int(rules::MAX_MOVE_SPEED)
    );
}

#[test]
fn cloak_speed_requires_rikis_own_invisibility_and_applies_once() {
    let inputs = || StatInputs {
        source: SourceStatFacts {
            hides: true,
            ..SourceStatFacts::default()
        },
        talents: Some(Talents { bits: 1 }),
        ..stat_inputs(HeroId::RIKI.into())
    };
    let cloak = StatModifier {
        name: "modifier_invisible",
        self_cast: true,
        inflictor: Some(dotaoss_proto::Inflictor::Ability(
            AbilityId::CLOAK_AND_DAGGER,
        )),
        ..StatModifier::default()
    };
    let other = StatModifier {
        inflictor: None,
        ..cloak
    };
    assert_eq!(
        compute_derived_stats(inputs(), &[other]).move_speed,
        Fixed::from_int(325)
    );
    assert_eq!(
        compute_derived_stats(inputs(), &[cloak, cloak]).move_speed,
        Fixed::from_ratio(715, 2)
    );
}

#[test]
fn demon_zeal_stats_come_from_the_recipient_buff() {
    let inputs = || stat_inputs(HeroId::TERRORBLADE.into());
    let buff = StatModifier {
        name: "modifier_terrorblade_demon_zeal",
        inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::DEMON_ZEAL)),
        ..StatModifier::default()
    };
    let carrier = StatModifier {
        name: "modifier_terrorblade_demon_zeal_aura",
        ..buff
    };
    let before = compute_derived_stats(inputs(), &[carrier]);
    let during = compute_derived_stats(inputs(), &[carrier, buff]);
    assert_eq!(before.move_speed, Fixed::from_int(325));
    assert_eq!(during.move_speed, before.move_speed + Fixed::from_int(60));
    assert_eq!(during.attack_speed, before.attack_speed + 90);
}

#[test]
fn mischief_increases_monkey_kings_walk_speed_by_eight_percent() {
    let mut inputs = stat_inputs(HeroId::MONKEY_KING.into());
    inputs.base_ms_s2 = 300;
    let disguise = StatModifier {
        name: "modifier_monkey_king_transform",
        self_cast: true,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs, &[disguise]).move_speed,
        Fixed::from_int(324)
    );
}

#[test]
fn immaterial_grants_thirty_percent_evasion_at_rank_two() {
    let mut inputs = stat_inputs(HeroId::PHANTOM_ASSASSIN.into());
    let abilities = [AbilityView {
        level: Some(2),
        ..stub_ability(AbilityId::IMMATERIAL)
    }];
    inputs.abilities = &abilities;
    let derived = compute_derived_stats(inputs, &[]);
    assert_eq!(derived.evasion, Odds::percent(30).fraction());
}

#[test]
fn a_naga_evades_the_more_the_more_of_her_stand_near() {
    let evasion = |nagas, key: Option<&str>| {
        let eelskin = StatModifier {
            name: "modifier_naga_siren_eelskin",
            level: 1,
            // Dota counts her and the illusions near her.
            stacks: nagas,
            caster: Some(CasterFacts {
                hero: HeroId::NAGA_SIREN,
                talents: key.map_or_else(Talents::default, |key| {
                    talent_named(HeroId::NAGA_SIREN, key)
                }),
                level: 20,
                scepter: false,
                shard: false,
            }),
            ..StatModifier::default()
        };
        let inputs = stat_inputs(HeroId::NAGA_SIREN.into());
        compute_derived_stats(inputs, &[eelskin]).evasion
    };
    // Each is worth 5%, and a tenth of one more for a level of hers.
    assert_eq!(evasion(1, None), Odds::percent(7).fraction());
    assert_eq!(evasion(4, None), Odds::percent(28).fraction());
    let talent = "special_bonus_unique_naga_siren_eelskin_evasion";
    assert_eq!(evasion(4, Some(talent)), Odds::percent(40).fraction());
}

#[test]
fn hidden_equilibrium_uses_the_mana_talent_while_its_carrier_is_present() {
    let inputs = || StatInputs {
        talents: Some(
            Talents::default()
                .with(TalentSlot::of::<2>())
                .expect("valid talent slot"),
        ),
        source: SourceStatFacts {
            current_mana: Fixed::from_int(3_456),
            ..SourceStatFacts::default()
        },
        ..stat_inputs(HeroId::OBSIDIAN_DESTROYER.into())
    };
    let carrier = StatModifier {
        name: "modifier_obsidian_destroyer_equilibrium",
        self_cast: true,
        ..StatModifier::default()
    };
    assert_eq!(
        compute_derived_stats(inputs(), &[]).move_speed,
        Fixed::from_int(325)
    );
    assert_eq!(
        compute_derived_stats(inputs(), &[carrier]).move_speed,
        Fixed::from_int(325) + Fixed::from_ratio(3_456 * 8, 1_000)
    );
}

#[test]
fn insurmountable_converts_strength_to_status_resistance() {
    let mut inputs = stat_inputs(HeroId::TINY.into());
    inputs.attributes.strength = Fixed::from_int(60);
    let abilities = [stub_ability(AbilityId::TINY_INSURMOUNTABLE)];
    inputs.abilities = &abilities;
    let derived = compute_derived_stats(inputs, &[]);
    assert_eq!(derived.status_resist, Fixed::from_ratio(6, 100));
}

#[test]
fn grow_adds_movement_and_armor_and_reduces_attack_speed_at_rank_two() {
    let mut inputs = stat_inputs(HeroId::TINY.into());
    let abilities = [AbilityView {
        level: Some(2),
        ..stub_ability(AbilityId::TINY_GROW)
    }];
    inputs.abilities = &abilities;
    let before = compute_derived_stats(stat_inputs(HeroId::TINY.into()), &[]);
    let after = compute_derived_stats(inputs, &[]);
    assert_eq!(
        (after.move_speed, after.armor, after.attack_speed),
        (
            before.move_speed + Fixed::from_int(20),
            before.armor + Fixed::from_int(10),
            before.attack_speed * 65 / 100
        )
    );
}

#[test]
fn a_regular_illusion_has_eight_hundred_day_vision_and_four_hundred_night_vision() {
    let hero = HeroId::VOID_SPIRIT;
    let day = compute_derived_stats(
        StatInputs {
            is_illusion: true,
            base_vision_s2: 1800,
            ..stat_inputs(hero.into())
        },
        &[],
    );
    let night = compute_derived_stats(
        StatInputs {
            is_illusion: true,
            is_night: true,
            base_vision_s2: 800,
            ..stat_inputs(hero.into())
        },
        &[],
    );
    assert_eq!(
        (day.vision_radius, night.vision_radius),
        (Fixed::from_int(800), Fixed::from_int(400))
    );
}

#[test]
fn vision_radius_applies_carried_reduction_and_blind_effects() {
    let blind_effect = EffectView {
        effective_controls: 0,
        id: EffectId::RAVENS_VEIL_BLIND,
        key: 0,
        time: Some(dotaoss_proto::CooldownView {
            left: Ticks::new(90),
            total: Ticks::new(90),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
    };
    let blinded = compute_hero_derived_stats(
        HeroId::PUDGE,
        false,
        false,
        false,
        Attributes::ZERO,
        None,
        None,
        280,
        1800,
        None,
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[blind_effect],
    );
    assert_eq!(
        blinded.vision_radius,
        Fixed::from_int(900),
        "Raven's Veil blind must halve vision radius (1800 -> 900)"
    );

    let manic_id = catalogue()
        .item_by_key("item_enhancement_manic")
        .expect("item_enhancement_manic");
    let manic = compute_hero_derived_stats(
        HeroId::PUDGE,
        false,
        false,
        false,
        Attributes::ZERO,
        None,
        None,
        280,
        1800,
        None,
        &[],
        Some(NeutralEquipmentView {
            artifact: Some(manic_id),
            enchantment: Some(NeutralEnchantmentView {
                item: manic_id,
                level: 1,
            }),
            own: Some(dotaoss_proto::OwnNeutralView {
                on: Some(false),
                ..dotaoss_proto::OwnNeutralView::default()
            }),
        }),
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[],
    );
    // item_enhancement_manic: vision_reduce 20 (%).
    assert_eq!(
        manic.vision_radius,
        Fixed::from_int(1440),
        "carried vision_reduce_pct (Manic) cuts 1800 vision by 20%"
    );
}

#[test]
fn phase_boots_not_double_counted_and_slows_and_uncapped_haste_apply() {
    let phase_eff = EffectView {
        effective_controls: 0,
        id: EffectId::PHASE_BOOTS_ACTIVE,
        key: 0,
        time: Some(dotaoss_proto::CooldownView {
            left: Ticks::new(90),
            total: Ticks::new(90),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
    };
    let flags = UnitModifierFlags {
        phase_active: true,
        ..UnitModifierFlags::default()
    };
    let phased = compute_hero_derived_stats(
        HeroId::AXE,
        false,
        false,
        false,
        Attributes::ZERO,
        None,
        None,
        315,
        1800,
        None,
        &[],
        None,
        None,
        HeroUpgrades::default(),
        flags,
        &[phase_eff],
    );
    // Axe base MS is 315: 315 * 1.20 = 378 (not 315 * 1.40 = 441).
    assert_eq!(
        phased.move_speed,
        Fixed::from_int(378),
        "Phase Boots active must apply +20% once, not double-count to +40%"
    );

    let gale_eff = EffectView {
        effective_controls: 0,
        id: EffectId::VENOMANCER_VENOMOUS_GALE,
        key: 0,
        time: Some(dotaoss_proto::CooldownView {
            left: Ticks::new(225),
            total: Ticks::new(450),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
    };
    let slowed = compute_hero_derived_stats(
        HeroId::AXE,
        false,
        false,
        false,
        Attributes::ZERO,
        None,
        None,
        310,
        1800,
        None,
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[gale_eff],
    );
    assert!(
        slowed.move_speed < Fixed::from_int(275),
        "Venomous Gale must slow hero below 275 MS, got {:?}",
        slowed.move_speed
    );

    let charge_eff = EffectView {
        effective_controls: 0,
        id: EffectId::CHARGE_OF_DARKNESS,
        key: 0,
        time: None,
        stacks: None,
        caster: None,
        inflictor: None,
    };
    let charging = compute_hero_derived_stats(
        HeroId::SPIRIT_BREAKER,
        false,
        false,
        false,
        Attributes::ZERO,
        None,
        None,
        295,
        1800,
        None,
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[charge_eff],
    );
    assert!(
        charging.move_speed > Fixed::from_int(550),
        "Charge of Darkness must exceed the 550 MS normal cap, got {:?}",
        charging.move_speed
    );
}

#[test]
fn a10_unenchanted_neutral_artifact_does_not_add_boots_move_speed() {
    let base = compute_hero_derived_stats(
        HeroId::LEGION_COMMANDER,
        false,
        false,
        false,
        Attributes::ZERO,
        Some(0.0),
        Some(25.0),
        330,
        1800,
        Some(1.7),
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[],
    );
    let unenchanted = NeutralEquipmentView {
        artifact: Some(ItemId(214)), // item_divine_regalia (+25% damage, +0 MS)
        enchantment: None,
        own: Some(dotaoss_proto::OwnNeutralView {
            on: Some(false),
            ..dotaoss_proto::OwnNeutralView::default()
        }),
    };
    let with_neutral = compute_hero_derived_stats(
        HeroId::LEGION_COMMANDER,
        false,
        false,
        false,
        Attributes::ZERO,
        Some(0.0),
        Some(25.0),
        330,
        1800,
        Some(1.7),
        &[],
        Some(unenchanted),
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[],
    );
    assert_eq!(
        with_neutral.move_speed, base.move_speed,
        "unenchanted neutral artifact must NOT fabricate ItemId(0) (item_boots, +45 MS)"
    );
}

#[test]
fn a11_largo_slowres_not_penalized_as_slow() {
    let base = compute_hero_derived_stats(
        HeroId::ANTIMAGE,
        false,
        false,
        false,
        Attributes::ZERO,
        Some(0.0),
        Some(25.0),
        310,
        1800,
        Some(1.4),
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[],
    );
    let slowres = EffectView {
        effective_controls: 0,
        id: EffectId::LARGO_DOUBLE_TIME_SLOWRES,
        key: 0,
        time: Some(dotaoss_proto::CooldownView {
            left: Ticks::new(60),
            total: Ticks::new(60),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
    };
    let derived = compute_hero_derived_stats(
        HeroId::ANTIMAGE,
        false,
        false,
        false,
        Attributes::ZERO,
        Some(0.0),
        Some(25.0),
        310,
        1800,
        Some(1.4),
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[slowres],
    );
    assert_eq!(
        derived.move_speed, base.move_speed,
        "modifier_largo_song_speed_burst_slowres must NOT apply a -20% slow penalty"
    );
    assert!(
        !derived.slowed,
        "modifier_largo_song_speed_burst_slowres must NOT set slowed"
    );

    let frost = EffectView {
        effective_controls: 0,
        id: EffectId::FROST,
        key: 0,
        time: Some(dotaoss_proto::CooldownView {
            left: Ticks::new(60),
            total: Ticks::new(60),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
    };
    let frosted = compute_hero_derived_stats(
        HeroId::ANTIMAGE,
        false,
        false,
        false,
        Attributes::ZERO,
        Some(0.0),
        Some(25.0),
        310,
        1800,
        Some(1.4),
        &[],
        None,
        None,
        HeroUpgrades::default(),
        UnitModifierFlags::default(),
        &[frost],
    );
    assert!(
        frosted.move_speed < Fixed::from_int(310),
        "Orb of Frost must slow movement speed"
    );
    assert!(
        frosted.slowed,
        "Orb of Frost must set derived.slowed so StatusFlags::SLOWED is propagated"
    );
}

#[test]
fn illusion_ignores_positive_and_negative_flat_armor_while_keeping_percentage_cuts() {
    let platemail = dotaoss_core::item_by_key("item_platemail").expect("platemail");
    let items = [Some(equipped_stat_item(platemail))];
    let mut base_inputs = stat_inputs(HeroId::SVEN.into());
    base_inputs.is_illusion = true;
    base_inputs.base_armor_s2 = Some(6.0);
    base_inputs.attributes.agility = Fixed::from_int(12); // +2.0 base armor -> 8.0 total base
    let bare = compute_derived_stats(base_inputs, &[]);
    assert_eq!(bare.armor, Fixed::from_int(8));

    // Positive flat armor (Platemail +10) and negative flat armor (Desolator -6, Corrosive Haze -20)
    // must all be suppressed on illusions, matching live Dota and dotaoss_sim.
    let deso = StatModifier {
        name: "modifier_desolator_buff",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::DESOLATOR)),
        ..StatModifier::default()
    };
    let haze = StatModifier {
        name: "modifier_slardar_amplify_damage",
        level: 3,
        ..StatModifier::default()
    };
    let mut flat_inputs = stat_inputs(HeroId::SVEN.into());
    flat_inputs.is_illusion = true;
    flat_inputs.base_armor_s2 = Some(6.0);
    flat_inputs.attributes.agility = Fixed::from_int(12);
    flat_inputs.items = &items;
    let with_flat = compute_derived_stats(flat_inputs, &[deso, haze]);
    assert_eq!(
        with_flat.armor, bare.armor,
        "illusion must suppress both positive and negative flat armor"
    );

    // Percentage armor cuts (Natural Order base armor cut, Metamorphic Mandible total_armor_pct)
    // still apply to illusions.
    let natural_order = StatModifier {
        name: "modifier_elder_titan_natural_order_armor",
        level: 4,
        ..StatModifier::default()
    };
    let mut pct_inputs = stat_inputs(HeroId::SVEN.into());
    pct_inputs.is_illusion = true;
    pct_inputs.base_armor_s2 = Some(6.0);
    pct_inputs.attributes.agility = Fixed::from_int(12);
    let with_no = compute_derived_stats(pct_inputs, &[natural_order]);
    assert!(
        with_no.armor < bare.armor,
        "illusion must still take percentage base armor reduction (bare={}, with_no={})",
        bare.armor,
        with_no.armor
    );
}

#[test]
fn vengeful_spirit_retribution_takes_melee_skadi_slow_through_break() {
    let retribution = [AbilityView {
        level: Some(1),
        ..stub_ability(AbilityId::RETRIBUTION)
    }];
    let skadi = StatModifier {
        name: "modifier_item_skadi_slow",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    let run = |hero: HeroId, abilities: &[AbilityView], broken: bool| {
        let mut inputs = stat_inputs(hero.into());
        inputs.is_ranged = true;
        inputs.base_ms_s2 = 300;
        inputs.abilities = abilities;
        inputs.mod_flags.passives_disabled = broken;
        compute_derived_stats(inputs, &[skadi]).move_speed
    };

    // Ranged hero without Retribution takes the -40% ranged Eye of Skadi slow (300 -> 180).
    assert_eq!(run(HeroId::LINA, &[], false), Fixed::from_int(180));
    // Vengeful Spirit with Retribution counts as melee for orb slows (-20% -> 240), unbroken or broken.
    assert_eq!(
        run(HeroId::VENGEFUL_SPIRIT, &retribution, false),
        Fixed::from_int(240)
    );
    assert_eq!(
        run(HeroId::VENGEFUL_SPIRIT, &retribution, true),
        Fixed::from_int(240)
    );
}

#[test]
fn tiny_insurmountable_resists_enemy_skadi_percentage_attack_slow() {
    let insurmountable = [AbilityView {
        level: Some(1),
        ..stub_ability(AbilityId::TINY_INSURMOUNTABLE)
    }];
    let skadi = StatModifier {
        name: "modifier_item_skadi_slow",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    let exact_as = |abilities: &[AbilityView]| {
        let mut inputs = stat_inputs(HeroId::TINY.into());
        inputs.attributes.strength = Fixed::from_int(171);
        inputs.attributes.agility = Fixed::ZERO;
        inputs.abilities = abilities;
        let stats = compute_derived_stats(inputs, &[skadi]);
        Fixed {
            raw: stats.attack_speed * Fixed::ONE.raw + i32::from(stats.attack_speed_fraction),
        }
    };

    // Without Insurmountable: Tiny base 85 AS * (100 - 25)% = 63.75.
    assert_eq!(exact_as(&[]), Fixed::from_ratio(6375, 100));
    // With Insurmountable at 171 STR (2565 bp slow resist -> keep 7435 bp):
    // 25 * 7435 / 10000 = 18% Skadi AS slow -> 85 * 82% = 69.7.
    assert_eq!(exact_as(&insurmountable), Fixed::from_ratio(697, 10));
}

#[test]
fn od_equilibrium_move_speed_adds_above_speed_floor_under_chilling_touch() {
    let equilibrium = [AbilityView {
        level: Some(4),
        ..stub_ability(AbilityId::EQUILIBRIUM)
    }];
    let chilling_slow = StatModifier {
        name: "modifier_chilling_touch_super_slow",
        level: 4,
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };
    let mut inputs = stat_inputs(HeroId::OBSIDIAN_DESTROYER.into());
    inputs.base_ms_s2 = 315;
    inputs.abilities = &equilibrium;
    inputs.talents = Some(talent_named(
        HeroId::OBSIDIAN_DESTROYER,
        "special_bonus_unique_outworld_devourer_3",
    ));
    inputs.source.current_mana = Fixed::from_int(1_635);

    // Chilling Touch (-100% MS) drives the fold to the 100 MS floor; Equilibrium adds
    // 1635 * 0.8% = +13.08 MS after the floor -> 113.08 MS (113 integer).
    let stats = compute_derived_stats(inputs, &[chilling_slow]);
    assert_eq!(
        stats.move_speed,
        Fixed::from_int(100) + Fixed::from_int(1_635).mul_ratio(800, 100_000)
    );
    assert_eq!(stats.move_speed.to_int(), 113);
}

#[test]
fn bitten_ranged_troll_warlord_does_not_gain_switch_stance_melee_bat() {
    let ranged_stance = [AbilityView {
        on: false,
        ..stub_ability(AbilityId::SWITCH_STANCE)
    }];
    let switch_mod = StatModifier {
        name: "modifier_troll_warlord_switch_stance",
        self_cast: true,
        ..StatModifier::default()
    };
    let wolf_bite = StatModifier {
        name: "modifier_lycan_wolf_bite",
        ..StatModifier::default()
    };

    let mut inputs = stat_inputs(HeroId::TROLL_WARLORD.into());
    inputs.is_ranged = true;
    inputs.base_range = Fixed::from_int(500);
    inputs.bat_s2 = Some(1.7);
    inputs.abilities = &ranged_stance;

    let bitten = compute_derived_stats(inputs, &[switch_mod, wolf_bite]);
    assert_eq!(
        bitten.attack_time, 1700,
        "Wolf Bite on ranged Troll Warlord must not trigger Switch Stance's 1.4s melee BAT"
    );
    assert_eq!(
        bitten.attack_range,
        Fixed::from_int(150),
        "Wolf Bite still converts attack range to melee (150)"
    );
}

#[test]
fn vengeful_spirit_in_centaur_cart_gets_ranged_cart_range_and_melee_skadi_slow() {
    let retribution = [AbilityView {
        level: Some(1),
        ..stub_ability(AbilityId::RETRIBUTION)
    }];
    let cart = StatModifier {
        name: "modifier_centaur_cart",
        level: 1,
        ..StatModifier::default()
    };
    let skadi = StatModifier {
        name: "modifier_item_skadi_slow",
        inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
        caster_team_is_enemy: true,
        ..StatModifier::default()
    };

    let mut venge_inputs = stat_inputs(HeroId::VENGEFUL_SPIRIT.into());
    venge_inputs.is_ranged = true;
    venge_inputs.base_ms_s2 = 300;
    venge_inputs.base_range = Fixed::from_int(400);
    venge_inputs.abilities = &retribution;
    let venge = compute_derived_stats(venge_inputs, &[cart, skadi]);
    assert_eq!(
        venge.attack_range,
        Fixed::from_int(400),
        "Vengeful Spirit still launches missiles so Centaur Cart must give +0 range, not +200"
    );
    assert_eq!(
        venge.move_speed,
        Fixed::from_int(240),
        "Vengeful Spirit still counts as melee for Eye of Skadi (-20% slow: 300 -> 240)"
    );

    let mut melee_inputs = stat_inputs(HeroId::AXE.into());
    melee_inputs.is_ranged = false;
    melee_inputs.base_range = Fixed::from_int(150);
    let melee = compute_derived_stats(melee_inputs, &[cart]);
    assert_eq!(
        melee.attack_range,
        Fixed::from_int(350),
        "actual melee passenger still receives +200 attack range in Centaur Cart"
    );
}

#[test]
fn consumed_moon_shard_night_vision_does_not_stack_with_carried_moon_shard() {
    let moon_shard = equipped_stat_item(dotaoss_core::MOON_SHARD_ITEM);
    let mut muted_moon_shard = moon_shard;
    muted_moon_shard.set_mute_left(Ticks::new(180));

    let night_vision = |items: &[Option<ItemView>], consumed: bool| {
        let mut inputs = stat_inputs(HeroId::ANTIMAGE.into());
        inputs.is_night = true;
        inputs.base_vision_s2 = 800;
        inputs.items = items;
        inputs.mod_flags.upgrades.moon_shard = consumed;
        compute_derived_stats(inputs, &[]).vision_radius
    };

    assert_eq!(night_vision(&[], true), Fixed::from_int(1000));
    assert_eq!(
        night_vision(&[Some(moon_shard)], false),
        Fixed::from_int(1200)
    );
    assert_eq!(
        night_vision(&[Some(moon_shard)], true),
        Fixed::from_int(1200),
        "carried Moon Shard (+400) supersedes consumed Moon Shard (+200) night vision"
    );
    assert_eq!(
        night_vision(&[Some(muted_moon_shard)], true),
        Fixed::from_int(1000),
        "muted carried Moon Shard does not block consumed Moon Shard night vision"
    );
}

#[test]
fn debuff_immune_slowed_uses_speed_sum_and_never_panics_for_any_registered_effect() {
    for def in &dotaoss_core::EFFECTS {
        for enemy in [false, true] {
            let mut inputs = stat_inputs(HeroId::ANTIMAGE.into());
            inputs.source.debuff_immune = true;
            inputs.mod_flags.has_slow = true;
            let modifier = StatModifier {
                name: def.key,
                level: 1,
                stacks: 1,
                ticks_total: Some(120),
                self_cast: !enemy,
                caster_team_is_enemy: enemy,
                ..StatModifier::default()
            };
            let _ = compute_derived_stats(inputs, &[modifier]);
        }
    }
    let mut suppressed = stat_inputs(HeroId::ANTIMAGE.into());
    suppressed.source.debuff_immune = true;
    suppressed.mod_flags.has_slow = true;
    assert!(
        !compute_derived_stats(suppressed, &[]).slowed,
        "debuff-immune unit with only mod_flags.has_slow and no speed-sum slow must not be slowed"
    );
}
