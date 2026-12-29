use super::objective::{cast_verdict, interaction_verdict};
use super::*;
use crate::TargetFlags;
use dotaoss_proto::{
    ActionPhase, Angle, AttackTarget, Attributes, Beat, CastRates, CooldownView, DamageKind,
    EffectView, GameSpan, HeroId, Inflictor, MapId, NeutralEquipmentView, OwnAbilityView,
    OwnItemView, OwnNeutralView, OwnPlayerView, OwnUnitView, RadarView, RulePreset, RuneKind,
    ScanView, SeenBy, StockView, Team, Tick, UnitActionView, UnitUpgrades, Vec2,
};

fn dummy_body(mana: i32, casting: bool) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        barriers: Vec::new(),
        id: EntityId::new(1, 1),
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos: Vec2::ZERO,
        facing: Angle::default(),
        hp: 500,
        max_hp: 500,
        mana,
        max_mana: 500,
        move_speed: Fixed::from_int(300),
        attack_damage: 50,
        attack_damage_min: 50,
        attack_damage_max: 50,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        action: casting.then_some(UnitActionView {
            began: Tick::ZERO,
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::ZERO,
            inflictor: Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
        }),
        seen_by: None,
        attack_range: Fixed::from_int(500),
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(500),
        attack_speed: Fixed::from_int(100),
        armor: Fixed::from_int(2),
        magic_resist: Fixed::from_ratio(25, 100),
        collision: Fixed::from_int(27),
        bound: Fixed::from_int(24),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(HeroId::SHADOW_FIEND),
        owner: Some(SlotId::of::<0>()),
        level: 1,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        is_illusion: false,
        neutral: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        template: None,
        summoned_by: None,
        own: Some(OwnUnitView {
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            ..Default::default()
        }),
    }
}

fn sample_ability_slot(
    id: AbilityId,
    level: u8,
    max_level: u8,
    passive: bool,
    learnable: Option<bool>,
) -> AbilityView {
    AbilityView {
        id,
        level: Some(level),
        max_level,
        aim: Aim::Own,
        passive,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: None,
            mana_cost: 50,
            range: Some(200),
            learnable: learnable.unwrap_or(false),
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    }
}

fn sample_learn_player(unit: EntityId) -> PlayerView {
    PlayerView {
        slot: SlotId::of::<0>(),
        team: Team::Radiant,
        hero: HeroId::SHADOW_FIEND,
        unit: Some(unit),
        level: 1,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: Some(Tick::new(1)),
        bought_back_at: None,
        abandoned: false,
        connected: true,
        own: Some(OwnPlayerView {
            gold: 600,
            stash: Some(vec![None; 6]),
            ..Default::default()
        }),
    }
}

fn ready_item(id: ItemId) -> ItemView {
    let def = item_def(id).expect("item definition");
    ItemView {
        id,
        level: 1,
        charges: (def.charges > 0).then_some(def.charges),
        mode: None,
        aim: def.aim,
        owner: SlotId::of::<0>(),
        dispenser: None,
        rune: None,
        expires_in: None,
        on: None,
        own: Some(OwnItemView {
            cooldown: None,
            mute_left: Ticks::ZERO,
            mana_cost: def.mana_cost,
            range: Some(def.cast_range),
            recharge_left: Ticks::ZERO,
            selling: false,
            locked: false,
            disassembly: None,
            sell_price: None,
            rune_left: None,
        }),
    }
}

/// A hero in the channel of the Town Portal Scroll it carries, with a Black King Bar, a
/// Shiva's Guard and a Blink Dagger in its bag.
fn reading_a_scroll() -> UnitView {
    let item = |key| crate::item_by_key(key).expect("a known item");
    let mut unit = dummy_body(500, false);
    unit.town_portal = Some(ready_item(ItemId::TOWN_PORTAL_SCROLL));
    unit.items[0] = Some(ready_item(item("item_black_king_bar")));
    unit.items[1] = Some(ready_item(item("item_shivas_guard")));
    unit.items[2] = Some(ready_item(ItemId::BLINK_DAGGER));
    unit.set_active_item(Some(ItemSlot::TOWN_PORTAL));
    unit.action = Some(UnitActionView {
        began: Tick::ZERO,
        phase: ActionPhase::Channel,
        phase_zero: Beat::ZERO,
        inflictor: None,
    });
    unit
}

#[test]
fn only_a_teleport_channel_makes_orders_wait_for_it() {
    let reading = reading_a_scroll();
    assert!(crate::channels_teleport(&reading));
    assert_eq!(
        crate::teleport_halt_mode(&reading),
        QueueMode::ReplaceQueued
    );

    let mut last_scroll_sold = reading_a_scroll();
    last_scroll_sold.town_portal = None;
    assert!(crate::channels_teleport(&last_scroll_sold));

    let mut hammer = reading_a_scroll();
    hammer.items[3] = Some(ready_item(ItemId::METEOR_HAMMER));
    hammer.set_active_item(Some(ItemSlot::of::<3>()));
    assert!(!crate::channels_teleport(&hammer));
    assert_eq!(crate::teleport_halt_mode(&hammer), QueueMode::Now);

    let mut standing = reading_a_scroll();
    standing.action = None;
    standing.set_active_item(None);
    assert!(!crate::channels_teleport(&standing));

    for (ability, teleport) in [
        (AbilityId::KEEN_TELEPORT, true),
        (AbilityId::TWIN_GATE_WARP, true),
        (AbilityId::FREEZING_FIELD, false),
    ] {
        let mut channelling = dummy_body(500, false);
        channelling.action = Some(UnitActionView {
            began: Tick::ZERO,
            phase: ActionPhase::Channel,
            phase_zero: Beat::ZERO,
            inflictor: Some(Inflictor::Ability(ability)),
        });
        assert_eq!(
            crate::channels_teleport(&channelling),
            teleport,
            "{ability:?}"
        );
    }
}

#[test]
fn what_goes_off_beside_a_teleport_or_ends_it_does_not_wait_for_it() {
    let use_slot = |slot| Order::Use {
        slot,
        target: Target::None,
    };
    let cast_slot = |slot| Order::Cast {
        slot,
        target: Target::None,
    };
    let mut reading = reading_a_scroll();
    reading.abilities = [
        AbilityId::ROT,
        AbilityId::BLADE_FURY,
        AbilityId::BORROWED_TIME,
        AbilityId::HOOF_STOMP,
    ]
    .map(|ability| sample_ability_slot(ability, 1, 4, false, None))
    .to_vec();
    for (order, waits) in [
        (use_slot(ItemSlot::of::<0>()), true),
        (use_slot(ItemSlot::of::<1>()), false),
        (use_slot(ItemSlot::of::<2>()), true),
        (cast_slot(AbilitySlot::of::<0>()), false),
        (cast_slot(AbilitySlot::of::<1>()), false),
        (cast_slot(AbilitySlot::of::<2>()), false),
        (cast_slot(AbilitySlot::of::<3>()), true),
        (
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::ZERO),
            },
            true,
        ),
        (
            Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
            false,
        ),
    ] {
        assert_eq!(
            crate::waits_for_teleport(&reading, &order),
            waits,
            "{order:?}"
        );
    }
}

fn shop_view(map: &MapDef) -> WorldView {
    let mut hero = dummy_body(300, true);
    hero.pos = map.fountains[0];
    hero.abilities = vec![sample_ability_slot(AbilityId::RAZE_NEAR, 1, 4, false, None)];
    hero.items[0] = Some(ready_item(ItemId::BLINK_DAGGER));
    let mut player = sample_learn_player(hero.id);
    player.set_gold(Some(10_000));
    let mut courier = dummy_body(0, false);
    courier.id = EntityId::new(2, 1);
    courier.kind = UnitKind::Courier;
    courier.hero = None;
    courier.pos = map.secret_shops[0].pos;
    courier.abilities = crate::COURIER_ABILITIES
        .map(|id| sample_ability_slot(id, 1, 1, false, None))
        .into();
    WorldView {
        viewer: Some(player.team),
        units: vec![hero, courier],
        players: vec![player],
        ..Default::default()
    }
}

fn spec(id: AbilityId) -> TargetSpec {
    let def = crate::ability_def(id).expect("ability");
    TargetSpec::of_ability(def)
}

const ALLY: TargetFacts = TargetFacts {
    self_target: false,
    allied: true,
    illusion: Some(false),
    invulnerable: Some(false),
    untargetable: Some(false),
    debuff_immune: Some(false),
    magic_immune: Some(false),
    steal_history: Some(false),
    has_mana: Some(true),
};

#[test]
fn unknown_reason_discriminants_match_abi_table() {
    assert_eq!(UnknownReason::HostilitySight as u8, 0);
    assert_eq!(UnknownReason::RootState as u8, 1);
    assert_eq!(UnknownReason::DynamicGround as u8, 2);
    assert_eq!(UnknownReason::RoundedMana as u8, 3);
    assert_eq!(UnknownReason::QueueState as u8, 4);
    assert_eq!(UnknownReason::PurchaseHistory as u8, 5);
    assert_eq!(UnknownReason::HiddenState as u8, 6);
    assert_eq!(UnknownReason::MalformedView as u8, 7);
}

#[test]
fn an_invulnerable_ally_is_refused_unless_the_data_flags_it() {
    let invulnerable = TargetFacts {
        invulnerable: Some(true),
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::SHALLOW_GRAVE), invulnerable),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert_eq!(
        admit_target(spec(AbilityId::BLOODLUST), invulnerable),
        Verdict::Legal
    );
}

#[test]
fn untargetable_units_are_refused_for_other_targets_and_allowed_for_self() {
    let dagon = TargetSpec::of_item(crate::item_def(ItemId::DAGON_5).expect("dagon 5"));
    let enemy_untargetable = TargetFacts {
        allied: false,
        untargetable: Some(true),
        ..ALLY
    };
    assert_eq!(
        admit_target(dagon, enemy_untargetable),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    let glimmer = TargetSpec::of_item(crate::item_def(ItemId::GLIMMER_CAPE).expect("glimmer"));
    let self_untargetable = TargetFacts {
        self_target: true,
        untargetable: Some(true),
        ..ALLY
    };
    assert_eq!(admit_target(glimmer, self_untargetable), Verdict::Legal);
}

#[test]
fn not_magic_immune_allies_refuses_a_courier_and_never_an_ally_under_black_king_bar() {
    let bkb = TargetFacts {
        debuff_immune: Some(true),
        ..ALLY
    };
    let courier = TargetFacts {
        magic_immune: Some(true),
        ..ALLY
    };
    for ability in [
        AbilityId::APHOTIC_SHIELD,
        AbilityId::PURIFYING_FLAMES,
        AbilityId::NIGHTMARE,
        AbilityId::FATES_EDICT,
        AbilityId::PRESS_THE_ATTACK,
    ] {
        let spec = spec(ability);
        assert!(spec.flags.has(TargetFlags::NOT_MAGIC_IMMUNE_ALLIES));
        assert_eq!(admit_target(spec, bkb), Verdict::Legal, "{ability:?}");
        assert_eq!(
            admit_target(spec, courier),
            Verdict::Illegal(RejectReason::WrongTargetKind),
            "{ability:?}"
        );
    }
}

#[test]
fn sunder_refuses_a_debuff_immune_unit_on_either_side() {
    for allied in [true, false] {
        let target = TargetFacts { allied, ..ALLY };
        let immune = TargetFacts {
            debuff_immune: Some(true),
            ..target
        };
        assert_eq!(
            admit_target(spec(AbilityId::SUNDER), target),
            Verdict::Legal
        );
        assert_eq!(
            admit_target(spec(AbilityId::SUNDER), immune),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
    }
}

#[test]
fn hidden_facts_give_unknown() {
    let hidden = TargetFacts {
        invulnerable: None,
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::SHALLOW_GRAVE), hidden),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
    let no_history = TargetFacts {
        steal_history: None,
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::SPELL_STEAL), no_history),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
}

#[test]
fn spell_steal_needs_a_stealable_spell() {
    assert_eq!(
        admit_target(spec(AbilityId::SPELL_STEAL), ALLY),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    let donor = TargetFacts {
        steal_history: Some(true),
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::SPELL_STEAL), donor),
        Verdict::Legal
    );
}

#[test]
fn mind_flare_requires_a_mana_pool() {
    let no_mana = TargetFacts {
        allied: false,
        has_mana: Some(false),
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::MIND_FLARE), no_mana),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    let with_mana = TargetFacts {
        allied: false,
        has_mana: Some(true),
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::MIND_FLARE), with_mana),
        Verdict::Legal
    );
}

#[test]
fn tricks_of_the_trade_is_rooted_by_its_code_and_relocate_is_not() {
    let tricks = crate::ability_def(AbilityId::TRICKS_OF_THE_TRADE).expect("tricks");
    let relocate = crate::ability_def(AbilityId::WISP_RELOCATE).expect("relocate");
    assert!(tricks.root_disables());
    assert!(!relocate.root_disables());
}

#[test]
fn proven_refusal_wins_over_uncertainty_in_either_order() {
    let unknown = Verdict::Unknown(UnknownReason::QueueState);
    let illegal = Verdict::Illegal(RejectReason::WrongTargetKind);
    assert_eq!(unknown.and(illegal), illegal);
    assert_eq!(illegal.and(unknown), illegal);
    assert_eq!(unknown.and(Verdict::Legal), unknown);
    assert_eq!(Verdict::Legal.and(unknown), unknown);
}

#[test]
fn learn_order_validates_slot_bounds_and_learnable_state() {
    let mut hero = dummy_body(300, false);
    hero.abilities = vec![
        sample_ability_slot(AbilityId::RAZE_NEAR, 0, 4, false, Some(true)),
        sample_ability_slot(AbilityId::NECROMASTERY, 4, 4, true, Some(false)),
        {
            let mut hidden = sample_ability_slot(AbilityId::REQUIEM, 0, 3, false, None);
            hidden.own = None;
            hidden
        },
        sample_ability_slot(AbilityId::EMPTY, 0, 0, true, None),
    ];
    let player = sample_learn_player(hero.id);
    let view = WorldView {
        tick: Tick::new(1),
        viewer: Some(Team::Radiant),
        units: vec![hero],
        players: vec![player.clone()],
        ..Default::default()
    };
    let map = crate::map_of(crate::DOTA_ID);
    let facts = Facts::new(
        &view,
        &player,
        map,
        crate::solo_mid_rules(map),
        Catalogue::FULL,
        false,
    );
    let check = |slot| {
        admit(
            &facts,
            None,
            Order::Learn {
                slot: AbilitySlot::new(slot).expect("ability slot"),
            },
            QueueMode::Now,
        )
    };
    assert_eq!(check(0), Verdict::Legal);
    assert_eq!(check(1), Verdict::Illegal(RejectReason::CannotLearn));
    assert_eq!(check(2), Verdict::Unknown(UnknownReason::HiddenState));
    assert_eq!(check(3), Verdict::Illegal(RejectReason::EmptySlot));
    assert_eq!(check(5), Verdict::Illegal(RejectReason::EmptySlot));
}

#[test]
fn grisgris_in_the_neutral_slot_can_be_consumed() {
    let mut hero = dummy_body(300, false);
    hero.neutral = Some(NeutralEquipmentView {
        artifact: Some(ItemId::GRISGRIS),
        enchantment: None,
        own: Some(OwnNeutralView {
            cooldown: None,
            mana_cost: 0,
            range: None,
            on: Some(false),
            crafted_tier: Some(1),
        }),
    });
    let player = sample_learn_player(hero.id);
    let view = WorldView {
        tick: Tick::new(1),
        viewer: Some(Team::Radiant),
        units: vec![hero],
        players: vec![player.clone()],
        ..WorldView::default()
    };
    let map = crate::map_of(crate::DOTA_ID);
    let facts = Facts::new(
        &view,
        &player,
        map,
        crate::solo_mid_rules(map),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            },
            QueueMode::Now,
        ),
        Verdict::Legal
    );
}

#[test]
fn ability_readiness_checks_root_only_for_root_sensitive_casts() {
    let root_blocked = crate::ABILITIES
        .iter()
        .find(|def| def.root_disables() && !def.passive && !def.hidden)
        .expect("root-disabled ability");
    let unblocked = crate::ABILITIES
        .iter()
        .find(|def| {
            !def.root_disables() && !def.passive && !def.hidden && !def.hidden_caster_control()
        })
        .expect("non-root-disabled ability");
    let mut unit = dummy_body(500, false);
    let ability = AbilityView {
        id: root_blocked.id,
        level: Some(1),
        max_level: root_blocked.max_level,
        aim: root_blocked.aim,
        passive: false,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: None,
            mana_cost: 50,
            range: Some(1000),
            learnable: false,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    };
    let mut free_ability = ability;
    free_ability.id = unblocked.id;
    assert_eq!(ability_readiness(&unit, &ability), Verdict::Legal);
    unit.statuses.bits |= StatusFlags::ROOTED;
    assert_eq!(ability_readiness(&unit, &free_ability), Verdict::Legal);
    assert_eq!(
        ability_readiness(&unit, &ability),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn ability_readiness_allows_castable_hidden_abilities_in_active_hud_slots() {
    let unit = dummy_body(500, false);
    let mk_view = |id: AbilityId| {
        let def = crate::ability_def(id);
        AbilityView {
            id,
            level: Some(1),
            max_level: def.map_or(1, |d| d.max_level),
            aim: def.map_or(Aim::Own, |d| d.aim),
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                cooldown: None,
                mana_cost: 50,
                range: Some(def.map_or(0, |d| d.range)),
                learnable: false,
                enabled: true,
                charges: 0,
                charge_restore: None,
            }),
        }
    };
    for castable_hidden in [
        AbilityId::FALCON_RUSH,
        AbilityId::COLD_SNAP,
        AbilityId::ATTRIBUTE_SHIFT_STR,
        AbilityId::MEEPO_PETRIFY,
    ] {
        assert!(
            crate::ability_def(castable_hidden).is_some_and(|d| d.hidden),
            "{castable_hidden:?} expected hidden in dotaoss_core"
        );
        assert_eq!(
            ability_readiness(&unit, &mk_view(castable_hidden)),
            Verdict::Legal,
            "{castable_hidden:?} in an active HUD slot must be castable"
        );
    }
    assert_eq!(
        ability_readiness(&unit, &mk_view(AbilityId::EMPTY)),
        Verdict::Illegal(RejectReason::EmptySlot)
    );
    assert_eq!(
        ability_readiness(&unit, &mk_view(AbilityId::CAPTURE)),
        Verdict::Illegal(RejectReason::EmptySlot)
    );
}

#[test]
fn check_use_neutral_and_consume_edda_enforce_control_slot_and_unit_kind() {
    let mut hero = dummy_body(500, false);
    hero.owner = Some(SlotId::of::<0>());
    hero.team = Team::Radiant;
    let mut courier = dummy_body(500, false);
    courier.id = EntityId::new(2, 1);
    courier.kind = UnitKind::Courier;
    courier.hero = None;
    courier.owner = Some(SlotId::of::<0>());
    courier.team = Team::Radiant;

    let mut player = sample_learn_player(hero.id);
    player.hero = HeroId::PUDGE;
    player.level = 6;

    let neutral_item = ready_item(ItemId::BLINK_DAGGER);

    let view_courier = WorldView {
        tick: Tick::new(10),
        viewer: Some(Team::Radiant),
        players: vec![player.clone()],
        units: vec![hero.clone(), courier.clone()],
        ..Default::default()
    };
    let facts = Facts::new(
        &view_courier,
        &player,
        crate::map_of(crate::DOTA_ID),
        crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        facts.check_use_neutral(
            Some(courier.id),
            Target::Pos(Vec2::from_ints(500, 500)),
            QueueMode::Now,
        ),
        Verdict::Illegal(RejectReason::EmptySlot),
        "courier cannot use hero neutral slot"
    );

    let mut infested_hero = hero.clone();
    infested_hero.neutral = Some(NeutralEquipmentView {
        artifact: Some(neutral_item.id),
        enchantment: None,
        own: Some(OwnNeutralView {
            cooldown: None,
            mana_cost: neutral_item.mana_cost(),
            range: neutral_item.range(),
            on: Some(true),
            crafted_tier: Some(1),
        }),
    });
    infested_hero.effects.push(EffectView {
        id: EffectId::INFEST,
        key: 0,
        time: None,
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    });
    let view_infest = WorldView {
        tick: Tick::new(10),
        viewer: Some(Team::Radiant),
        players: vec![player.clone()],
        units: vec![infested_hero],
        ..Default::default()
    };
    let facts_inf = Facts::new(
        &view_infest,
        &player,
        crate::map_of(crate::DOTA_ID),
        crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        facts_inf.check_use_neutral(None, Target::Pos(Vec2::from_ints(500, 500)), QueueMode::Now),
        Verdict::Illegal(RejectReason::Disabled),
        "check_use_neutral must enforce command_control (Infest)"
    );

    let mut edda_hero = hero;
    edda_hero.abilities = vec![sample_ability_slot(
        AbilityId::MEAT_HOOK,
        4,
        4,
        false,
        Some(false),
    )];
    let mut edda_item = neutral_item;
    edda_item.id = ItemId::ELDWURMS_EDDA;
    edda_item.aim = None;
    edda_hero.items = vec![None, None, None, None, None, None, Some(edda_item)];
    player.unit = Some(edda_hero.id);
    let view_edda = WorldView {
        tick: Tick::new(10),
        viewer: Some(Team::Radiant),
        players: vec![player.clone()],
        units: vec![edda_hero],
        ..Default::default()
    };
    let facts_edda = Facts::new(
        &view_edda,
        &player,
        crate::map_of(crate::DOTA_ID),
        crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit(
            &facts_edda,
            None,
            Order::ConsumeEdda {
                slot: AbilitySlot::of::<0>(),
            },
            QueueMode::Now,
        ),
        Verdict::Illegal(RejectReason::NotCastable),
        "ConsumeEdda must not search backpack slots"
    );
}

#[test]
fn shard_poison_attack_allows_enemy_structures() {
    let mut viper = dummy_body(500, false);
    viper.id = EntityId::new(1, 0);
    viper.hero = Some(HeroId::VIPER);
    viper.abilities = vec![{
        let mut ab = sample_ability_slot(AbilityId::POISON_ATTACK, 4, 4, false, Some(false));
        ab.aim = Aim::Unit;
        ab.set_mana_cost(Some(24));
        ab.set_range(Some(600));
        ab
    }];
    let mut enemy_tower = dummy_body(0, false);
    enemy_tower.id = EntityId::new(2, 0);
    enemy_tower.kind = UnitKind::Tower;
    enemy_tower.hero = None;
    enemy_tower.team = Team::Dire;
    let mut invuln_tower = enemy_tower.clone();
    invuln_tower.id = EntityId::new(3, 0);
    invuln_tower.statuses.bits |= StatusFlags::INVULNERABLE;
    let mut allied_tower = enemy_tower.clone();
    allied_tower.id = EntityId::new(4, 0);
    allied_tower.team = Team::Radiant;

    let check_for = |upgrades: Option<HeroUpgrades>, target: EntityId| {
        let mut player = sample_learn_player(viper.id);
        player.hero = HeroId::VIPER;
        player.level = 15;
        if let Some(upgrades) = upgrades {
            player.set_upgrades(Some(upgrades));
        } else {
            player.own = None;
        }
        let view = WorldView {
            tick: Tick::new(100),
            viewer: Some(Team::Radiant),
            players: vec![player.clone()],
            units: vec![
                viper.clone(),
                enemy_tower.clone(),
                invuln_tower.clone(),
                allied_tower.clone(),
            ],
            ..Default::default()
        };
        let facts = Facts::new(
            &view,
            &player,
            crate::map_of(crate::DOTA_ID),
            crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            false,
        );
        admit(
            &facts,
            None,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Unit(target),
            },
            QueueMode::Now,
        )
    };
    assert_eq!(
        check_for(Some(HeroUpgrades::default()), enemy_tower.id),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert_eq!(
        check_for(
            Some(HeroUpgrades {
                shard: true,
                ..Default::default()
            }),
            enemy_tower.id,
        ),
        Verdict::Unknown(UnknownReason::HostilitySight)
    );
    assert_eq!(
        check_for(
            Some(HeroUpgrades {
                shard: true,
                ..Default::default()
            }),
            invuln_tower.id,
        ),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert_eq!(
        check_for(
            Some(HeroUpgrades {
                shard: true,
                ..Default::default()
            }),
            allied_tower.id,
        ),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert!(matches!(
        check_for(None, enemy_tower.id),
        Verdict::Unknown(_)
    ));
}

#[test]
fn riki_smoke_screen_marks_ally_ability_and_item_targeting_unknown_while_self_stays_legal() {
    let mut caster = dummy_body(500, false);
    caster.id = EntityId::new(1, 0);
    caster.hero = Some(HeroId::ABADDON);
    caster.abilities = vec![{
        let mut ab = sample_ability_slot(AbilityId::APHOTIC_SHIELD, 1, 4, false, Some(false));
        ab.aim = Aim::Unit;
        ab.set_mana_cost(Some(95));
        ab.set_range(Some(500));
        ab
    }];
    let smoke = EffectView {
        id: EffectId::RIKI_SMOKE_SCREEN,
        key: 0,
        time: Some(CooldownView {
            left: Ticks::new(30),
            total: Ticks::new(30),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    };
    caster.effects = vec![smoke];
    let force_staff = crate::item_by_key("item_force_staff").expect("Force Staff");
    let mut fs = ready_item(force_staff);
    fs.aim = Some(Aim::Unit);
    fs.set_mana_cost(150);
    fs.set_range(Some(550));
    caster.items[0] = Some(fs);

    let mut ally = dummy_body(500, false);
    ally.id = EntityId::new(2, 0);
    ally.owner = Some(SlotId::of::<1>());
    ally.hero = Some(HeroId::AXE);
    ally.effects = vec![smoke];

    let mut player = sample_learn_player(caster.id);
    player.hero = HeroId::ABADDON;
    player.level = 6;
    player.set_upgrades(Some(HeroUpgrades::default()));
    let view = WorldView {
        tick: Tick::new(100),
        viewer: Some(Team::Radiant),
        players: vec![player.clone()],
        units: vec![caster.clone(), ally.clone()],
        ..Default::default()
    };
    let facts = Facts::new(
        &view,
        &player,
        crate::map_of(crate::DOTA_ID),
        crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
        Catalogue::FULL,
        false,
    );

    assert_eq!(
        admit(
            &facts,
            None,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Unit(caster.id),
            },
            QueueMode::Now,
        ),
        Verdict::Legal
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Unit(caster.id),
            },
            QueueMode::Now,
        ),
        Verdict::Legal
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Unit(ally.id),
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Unit(ally.id),
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
}

#[test]
fn cheats_reject_unbounded_dead_and_no_cheats_consistently() {
    let mut dead_player = sample_learn_player(EntityId::new(1, 1));
    dead_player.hero = HeroId::PUDGE;
    dead_player.unit = None;
    dead_player.set_stash(None);
    dead_player.deaths = 1;
    dead_player.respawn_left = Ticks::new(60);
    dead_player.seen_at = None;
    let view = WorldView::default();
    let facts_on = Facts::new(
        &view,
        &dead_player,
        crate::map_of(crate::DOTA_ID),
        crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
        Catalogue::FULL,
        true,
    );
    assert_eq!(dotaoss_proto::CheatHitDamage::new(0), None);
    let bad_hit =
        dotaoss_proto::encode_frame_to_vec(&(51u8, Target::None, 0u32, DamageKind::Pure, true))
            .expect("encode bad hit");
    assert_eq!(
        dotaoss_proto::decode_payload::<Cheat>(&bad_hit[dotaoss_proto::LEN_PREFIX..]),
        Err(dotaoss_proto::CodecError::Malformed)
    );
    for cheat in [
        Cheat::SetVitals {
            target: Target::None,
            vitals: dotaoss_proto::CheatVitals::Hp(dotaoss_proto::CheatHp::of::<100>()),
        },
        Cheat::SetFacing {
            target: Target::None,
            toward: Vec2::from_ints(100, 100),
        },
        Cheat::Dispel {
            target: Target::None,
            strong: false,
            buffs: false,
        },
        Cheat::Hit {
            target: Target::None,
            amount: dotaoss_proto::CheatHitDamage::of::<100>(),
            kind: DamageKind::Pure,
            attributed: true,
        },
    ] {
        assert_eq!(
            admit_cheat(&facts_on, None, &cheat),
            Verdict::Illegal(RejectReason::HeroDead),
            "{cheat:?}"
        );
    }
    let facts_off = Facts::new(
        &view,
        &dead_player,
        crate::map_of(crate::DOTA_ID),
        crate::rules_for(crate::DOTA_ID, RulePreset::SoloMid),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit_cheat(
            &facts_off,
            None,
            &Cheat::ReliableGold {
                amount: dotaoss_proto::CheatGold::of::<100>(),
            },
        ),
        Verdict::Illegal(RejectReason::NoCheats)
    );
}

/// What a healthy hero's seat is told of orders in a match that stands in a pause, by its own view or by `viewer`'s.
fn in_a_pause<T>(viewer: Option<Team>, ask: impl FnOnce(&Facts<'_>) -> T) -> T {
    let body = dummy_body(500, false);
    let player = sample_learn_player(body.id);
    let view = WorldView {
        viewer,
        units: vec![body],
        pause: Some(dotaoss_proto::PauseView {
            paused_by: Some(player.slot),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::new(150),
        }),
        ..WorldView::default()
    };
    let map = crate::map_of(crate::DOTA_ID);
    let rules = crate::solo_mid_rules(map);
    ask(&Facts::new(
        &view,
        &player,
        map,
        rules,
        Catalogue::FULL,
        true,
    ))
}

const PAUSED_ORDERS: [Order; 4] = [
    Order::Move {
        target: dotaoss_proto::NavTarget::Pos(Vec2::ZERO),
    },
    Order::Attack {
        target: AttackTarget::Unit(EntityId::new(9, 1)),
    },
    Order::Buy {
        item: ItemId::CIRCLET,
    },
    Order::LearnAttributeBonus,
];

#[test]
fn a_pause_refuses_unit_seat_and_cheat_orders_as_not_ready() {
    let not_ready = Verdict::Illegal(RejectReason::NotReady);
    for viewer in [None, Some(Team::Radiant)] {
        in_a_pause(viewer, |facts| {
            for order in PAUSED_ORDERS {
                for queue in [QueueMode::Now, QueueMode::Append, QueueMode::ReplaceQueued] {
                    let verdict = admit(facts, None, order, queue);
                    assert_eq!(verdict, not_ready, "{order:?} {queue:?}");
                }
                // Not even whether the seat drives the unit is asked.
                let another = Some(EntityId::new(9, 1));
                assert_eq!(admit(facts, another, order, QueueMode::Now), not_ready);
            }
            for order in [SeatOrder::Glyph, SeatOrder::Buyback] {
                assert_eq!(admit_seat(facts, order), not_ready, "{order:?}");
            }
            for cheat in [Cheat::RemoveHero, Cheat::MaxAbilities] {
                assert_eq!(admit_cheat(facts, None, &cheat), not_ready, "{cheat:?}");
            }
        });
    }
}

#[test]
fn a_query_prepared_in_a_pause_refuses_every_target_as_not_ready() {
    in_a_pause(Some(Team::Radiant), |facts| {
        for query in [
            TargetQuery::Move,
            TargetQuery::Attack,
            TargetQuery::Cast(AbilitySlot::of::<0>()),
            TargetQuery::Use(ItemSlot::of::<0>()),
            TargetQuery::Put(ItemSlot::of::<0>()),
            TargetQuery::Take,
        ] {
            let prepared = prepare(facts, None, query);
            let target = Target::Unit(EntityId::new(9, 1));
            let order = query.order(target).expect("a query of units");
            let verdict = prepared.check(target);
            assert_eq!(verdict, Verdict::Illegal(RejectReason::NotReady));
            assert_eq!(verdict, admit(facts, None, order, QueueMode::Now));
            assert!(!prepared.may_admit_unit(), "{query:?}");
        }
    });
}

#[test]
fn a_view_of_the_other_side_tells_nothing_in_a_pause_either() {
    let hidden = Verdict::Unknown(UnknownReason::HiddenState);
    in_a_pause(Some(Team::Dire), |facts| {
        for order in PAUSED_ORDERS {
            assert_eq!(admit(facts, None, order, QueueMode::Now), hidden);
        }
        assert_eq!(admit_seat(facts, SeatOrder::Glyph), hidden);
        assert_eq!(admit_cheat(facts, None, &Cheat::RemoveHero), hidden);
        let prepared = prepare(facts, None, TargetQuery::Move);
        assert_eq!(prepared.check(Target::Pos(Vec2::ZERO)), hidden);
    });
}

#[test]
fn scan_order_is_folded_into_admit_and_respects_pending_orders() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    let base = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let scan_order = dotaoss_proto::SeatOrder::Scan {
        at: dotaoss_proto::MapPos::clamped(map.fountains[1]),
    };
    assert_eq!(
        admit_seat(&base, scan_order),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    let ready_scan = ScanView {
        team: Team::Radiant,
        charges: 1,
        next_charge_in: None,
        radars: Vec::new(),
    };
    view.scans = vec![ready_scan.clone()];
    let with_scan = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    assert_eq!(admit_seat(&with_scan, scan_order), Verdict::Legal);

    view.scans = vec![ScanView {
        team: Team::Radiant,
        charges: 0,
        next_charge_in: Some(Ticks::new(100)),
        radars: Vec::new(),
    }];
    let no_charge = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit_seat(&no_charge, scan_order),
        Verdict::Illegal(RejectReason::NoScanCharge)
    );

    view.scans = vec![ScanView {
        team: Team::Radiant,
        charges: 1,
        next_charge_in: None,
        radars: vec![
            RadarView {
                at: Vec2::ZERO,
                ticks_left: Ticks::new(30),
                found: false,
            };
            dotaoss_proto::MAX_SCAN_RADARS
        ],
    }];
    let radar_cap = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit_seat(&radar_cap, scan_order),
        Verdict::Illegal(RejectReason::NoScanCharge)
    );

    let mut pending = PendingOrders::default();
    pending.push(PendingOrder::seat(1, scan_order));
    view.scans = vec![ready_scan];
    let with_pending = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_pending(&pending);
    assert_eq!(
        admit_seat(&with_pending, scan_order),
        Verdict::Unknown(UnknownReason::QueueState)
    );
    pending.settle_through(1);
    let settled = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_pending(&pending);
    assert_eq!(admit_seat(&settled, scan_order), Verdict::Legal);
}

#[test]
fn pending_orders_track_eviction_rejection_settlement_and_never_mask_illegal() {
    let mut pending = PendingOrders::default();
    for seq in 1..=(MAX_PENDING_ORDERS as u32 + 5) {
        pending.push(PendingOrder::seat(seq, dotaoss_proto::SeatOrder::Glyph));
    }
    assert_eq!(pending.len(), MAX_PENDING_ORDERS);
    assert_eq!(pending.iter().next().expect("oldest").seq, 6);
    assert!(pending.reject(6));
    assert!(!pending.reject(6));
    pending.settle_through(MAX_PENDING_ORDERS as u32 + 4);
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending.iter().next().expect("latest").seq,
        MAX_PENDING_ORDERS as u32 + 5
    );

    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    view.glyphs.push(dotaoss_proto::GlyphView {
        team: Team::Radiant,
        active_for: Ticks::ZERO,
        ready_after: Some(Ticks::new(300)),
        charges: Some(0),
    });
    let facts = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_pending(&pending);
    assert_eq!(
        admit_seat(&facts, dotaoss_proto::SeatOrder::Glyph),
        Verdict::Illegal(RejectReason::OnCooldown),
        "a proven server refusal must never be downgraded to QueueState by pending orders"
    );

    pending.clear();
    assert!(pending.is_empty());
}

fn assert_prepared_matches_fresh(view: &WorldView, map: &MapDef, malformed: bool) {
    let rules = crate::default_rules(map);
    let context = || Facts::new(view, &view.players[0], map, rules, Catalogue::FULL, false);
    let prepared = context();
    let compare = |unit, order: Order, queue| {
        let actual = prepared.admit(unit, order, queue);
        assert_eq!(
            actual,
            context().admit(unit, order, queue),
            "{unit:?} {order:?} {queue:?}"
        );
        if malformed {
            assert_eq!(actual, Verdict::Unknown(UnknownReason::MalformedView));
        }
    };
    for item in Catalogue::FULL.sold_items().chain([ItemId(u16::MAX)]) {
        compare(None, Order::Buy { item }, QueueMode::Now);
    }
    for unit in [None, Some(view.units[0].id), Some(view.units[1].id)] {
        for target in [
            Target::None,
            Target::Pos(map.fountains[1]),
            Target::Unit(view.units[0].id),
        ] {
            let nav_target = dotaoss_proto::NavTarget::try_from(target).expect("nav target");
            for queue in [QueueMode::Now, QueueMode::Append, QueueMode::ReplaceQueued] {
                for slot in 0..dotaoss_proto::limits::MAX_ABILITY_SLOTS as u8 {
                    compare(
                        unit,
                        Order::Cast {
                            slot: AbilitySlot::new(slot).expect("ability slot"),
                            target,
                        },
                        queue,
                    );
                }
                for slot in 0..=ItemSlot::NEUTRAL.index() {
                    compare(
                        unit,
                        Order::Use {
                            slot: ItemSlot::new(slot).expect("item slot"),
                            target,
                        },
                        queue,
                    );
                }
                compare(unit, Order::Move { target: nav_target }, queue);
            }
        }
    }
}

#[test]
fn prepared_facts_matches_fresh_verdicts_across_carriers_and_malformed_views() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    assert_prepared_matches_fresh(&view, map, false);

    view.units[1].hp = 0;
    assert_prepared_matches_fresh(&view, map, false);

    view.units.swap(0, 1);
    assert_prepared_matches_fresh(&view, map, true);
    view.units.swap(0, 1);
    view.units[0].bound.raw = -1;
    assert_prepared_matches_fresh(&view, map, true);
}

#[test]
fn prepared_matches_admit_exactly_across_actions_targets_and_fogged_omniscient_units() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    view.viewer = None;
    let mut visible_enemy = dummy_body(600, true);
    visible_enemy.id = EntityId::new(10, 1);
    visible_enemy.team = Team::Dire;
    visible_enemy.owner = Some(SlotId::of::<5>());
    visible_enemy.seen_by = Some(SeenBy {
        radiant: true,
        dire: true,
    });
    let mut fogged_enemy = visible_enemy.clone();
    fogged_enemy.id = EntityId::new(11, 1);
    fogged_enemy.seen_by = Some(SeenBy {
        radiant: false,
        dire: true,
    });
    for unit in &mut view.units {
        unit.seen_by = Some(SeenBy {
            radiant: true,
            dire: false,
        });
    }
    view.units[0].abilities.push(sample_ability_slot(
        AbilityId::LAGUNA_BLADE,
        1,
        3,
        false,
        None,
    ));
    let mut cd_spell = sample_ability_slot(AbilityId::LAGUNA_BLADE, 1, 3, false, None);
    cd_spell.set_cooldown_left(Ticks::new(120));
    view.units[0].abilities.push(cd_spell);
    view.units[0].items[1] = Some(ItemView {
        id: ItemId::TANGO,
        charges: Some(3),
        aim: Some(Aim::Tree),
        ..view.units[0].items[0].expect("blink")
    });
    view.units.push(visible_enemy);
    view.units.push(fogged_enemy);
    view.units.sort_by_key(|u| u.id);
    view.loot.push(LootView {
        id: EntityId::new(20, 1),
        item: ItemId::IRON_BRANCH,
        pos: map.fountains[0],
        charges: None,
        level: 1,
        seen_by: Some(SeenBy {
            radiant: true,
            dire: false,
        }),
    });
    view.runes.push(RuneView {
        id: EntityId::new(21, 1),
        kind: RuneKind::Haste,
        pos: map.fountains[0],
        expires_at: None,
        gold: None,
        seen_by: Some(SeenBy {
            radiant: true,
            dire: false,
        }),
    });

    let rules = crate::default_rules(map);
    let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
    assert_eq!(AbilitySlot::new(10), None);
    let queries = [
        TargetQuery::Move,
        TargetQuery::Attack,
        TargetQuery::Take,
        TargetQuery::Cast(AbilitySlot::of::<0>()),
        TargetQuery::Cast(AbilitySlot::of::<1>()),
        TargetQuery::Cast(AbilitySlot::of::<2>()),
        TargetQuery::Cast(AbilitySlot::of::<7>()),
        TargetQuery::Use(ItemSlot::of::<0>()),
        TargetQuery::Use(ItemSlot::of::<1>()),
        TargetQuery::Use(ItemSlot::of::<2>()),
        TargetQuery::Use(ItemSlot::NEUTRAL),
        TargetQuery::Put(ItemSlot::of::<0>()),
        TargetQuery::Put(ItemSlot::of::<2>()),
    ];
    let end = Vec2::from_ints(1, 0);
    let unknown_id = EntityId::new(999, 1);
    let targets = [
        Target::None,
        Target::Pos(map.fountains[1]),
        Target::Vector {
            start: map.fountains[0],
            end,
        },
        Target::Unit(unknown_id),
        Target::Unit(view.loot[0].id),
        Target::Unit(view.runes[0].id),
    ];

    for unit in [None, Some(view.units[0].id), Some(view.units[1].id)] {
        for query in queries {
            let prep = prepare(&facts, unit, query);
            for target in targets {
                let expected = query
                    .order(target)
                    .map_or(Verdict::Illegal(RejectReason::WrongTargetKind), |ord| {
                        admit(&facts, unit, ord, QueueMode::Now)
                    });
                let actual = prep.check(target);
                assert_eq!(
                    actual, expected,
                    "unit={unit:?} query={query:?} target={target:?}"
                );
                if matches!(target, Target::Unit(_)) && !prep.may_admit_unit() {
                    assert!(expected.is_illegal(), "false negative may_admit_unit");
                }
            }
            for mark in &view.units {
                let exp_u = query
                    .order(Target::Unit(mark.id))
                    .map_or(Verdict::Illegal(RejectReason::WrongTargetKind), |ord| {
                        admit(&facts, unit, ord, QueueMode::Now)
                    });
                let act_u = prep.check_unit(mark);
                assert_eq!(
                    act_u, exp_u,
                    "check_unit mismatch unit={unit:?} query={query:?} mark={:?}",
                    mark.id
                );
                if !prep.may_admit_unit() {
                    assert!(exp_u.is_illegal(), "false negative may_admit_unit on unit");
                }
                let exp_vu = query
                    .order(Target::VectorUnit { unit: mark.id, end })
                    .map_or(Verdict::Illegal(RejectReason::WrongTargetKind), |ord| {
                        admit(&facts, unit, ord, QueueMode::Now)
                    });
                let act_vu = prep.check_vector_unit(mark, end);
                assert_eq!(
                    act_vu, exp_vu,
                    "check_vector_unit mismatch unit={unit:?} query={query:?} mark={:?}",
                    mark.id
                );
                if !prep.may_admit_vector_unit() {
                    assert!(
                        exp_vu.is_illegal(),
                        "false negative may_admit_vector_unit on unit"
                    );
                }
            }
        }
    }
    // Fogged Dire hero in omniscient view must be rejected as UnknownTarget by Attack.
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(EntityId::new(11, 1)),
            },
            QueueMode::Now,
        ),
        Verdict::Illegal(RejectReason::UnknownTarget)
    );
}

#[test]
fn shared_control_rejects_an_out_of_range_seat_as_malformed() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    view.players[0].slot = SlotId::UNOWNED;
    view.units[0].set_controllable_by(Some(1));
    let facts = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(map.fountains[1]),
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
}

#[test]
fn courier_shop_access_follows_the_current_view() {
    let map = crate::map_of(MapId(0));
    let view = shop_view(map);
    let mut away = view.clone();
    away.units[1].pos = map.fountains[0];
    let rules = crate::default_rules(map);
    let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
    let order = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(admit(&facts, None, order, QueueMode::Now), Verdict::Legal);
    assert!(
        crate::courier_shop_access(
            &MapShop::new(map, &facts.rules()),
            view.units[1].pos,
            view.units[1].bound,
        )
        .secret
    );
    assert_eq!(admit(&facts, None, order, QueueMode::Now), Verdict::Legal);

    let away_facts = Facts::new(&away, &away.players[0], map, rules, Catalogue::FULL, false);
    assert_eq!(
        admit(&away_facts, None, order, QueueMode::Now),
        Verdict::Illegal(RejectReason::NotAtShop)
    );
    assert_eq!(admit(&facts, None, order, QueueMode::Now), Verdict::Legal);
}

#[test]
fn purchase_access_follows_the_current_rules() {
    let map = crate::map_of(MapId(0));
    let mut away = shop_view(map);
    away.units[1].pos = map.fountains[0];
    let mut rules = crate::default_rules(map);
    let facts = Facts::new(&away, &away.players[0], map, rules, Catalogue::FULL, false);
    let secret_item = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(
        admit(&facts, None, secret_item, QueueMode::Now),
        Verdict::Illegal(RejectReason::NotAtShop)
    );

    rules.universal_shop = true;
    let universal_facts = Facts::new(&away, &away.players[0], map, rules, Catalogue::FULL, false);
    assert_eq!(
        admit(&universal_facts, None, secret_item, QueueMode::Now),
        Verdict::Legal
    );

    let mut far_from_fountain = away.clone();
    far_from_fountain.units[0].pos.x = map.fountains[0].x + Fixed::from_int(2_000);
    far_from_fountain.units[1].pos = far_from_fountain.units[0].pos;
    let filler = away.units[0].items[0];
    far_from_fountain.players[0].set_stash(Some(vec![filler; crate::rules::STASH_SLOTS]));
    let mut wide_rules = crate::default_rules(map);
    wide_rules.shop_range = 2_500;
    let range_facts = Facts::new(
        &far_from_fountain,
        &far_from_fountain.players[0],
        map,
        wide_rules,
        Catalogue::FULL,
        false,
    );
    let home_item = Order::Buy {
        item: ItemId::CIRCLET,
    };
    assert_eq!(
        admit(&range_facts, None, home_item, QueueMode::Now),
        Verdict::Legal
    );
    wide_rules.shop_range = 100;
    let narrow_facts = Facts::new(
        &far_from_fountain,
        &far_from_fountain.players[0],
        map,
        wide_rules,
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit(&narrow_facts, None, home_item, QueueMode::Now),
        Verdict::Illegal(RejectReason::InventoryFull)
    );
}

#[test]
fn prepared_buy_prefix_matches_uncached_across_full_catalogue_and_stock() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    view.stock = vec![
        StockView {
            team: Team::Dire,
            item: ItemId::OBSERVER_WARD,
            left: 0,
            restock_left: Ticks::new(100),
        },
        StockView {
            team: Team::Radiant,
            item: ItemId::OBSERVER_WARD,
            left: 2,
            restock_left: Ticks::ZERO,
        },
        StockView {
            team: Team::Radiant,
            item: ItemId::SMOKE_OF_DECEIT,
            left: 0,
            restock_left: Ticks::new(300),
        },
    ];
    for gold in [0, 75, 500, 10_000] {
        view.players[0].set_gold(Some(gold));
        let rules = crate::default_rules(map);
        let prepared = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
        for item in Catalogue::FULL.sold_items() {
            let fresh = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
            assert_eq!(
                admit(&prepared, None, Order::Buy { item }, QueueMode::Now),
                admit(&fresh, None, Order::Buy { item }, QueueMode::Now),
                "gold={gold} item={item:?}"
            );
        }
    }
}

#[test]
fn buy_checks_payment_and_placement_before_relying_on_private_stock() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    let check = |view: &WorldView| {
        let facts = Facts::new(
            view,
            &view.players[0],
            map,
            crate::default_rules(map),
            Catalogue::FULL,
            false,
        );
        admit(
            &facts,
            None,
            Order::Buy {
                item: ItemId::SMOKE_OF_DECEIT,
            },
            QueueMode::Now,
        )
    };
    assert_eq!(check(&view), Verdict::Unknown(UnknownReason::HiddenState));
    view.players[0].set_gold(Some(0));
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::NotEnoughGold));
    view.players[0].set_gold(Some(10_000));
    view.stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::SMOKE_OF_DECEIT,
        left: 0,
        restock_left: Ticks::new(300),
    });
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::OutOfStock));
    let filler = view.units[0].items[0];
    view.units[0].items.fill(filler);
    view.players[0].set_stash(Some(vec![filler; crate::rules::STASH_SLOTS]));
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::InventoryFull));
}

#[test]
fn slot_hints_require_proven_resources_and_accept_a_stored_rune() {
    let mut ability = sample_ability_slot(AbilityId::MEAT_HOOK, 1, 4, false, None);
    ability.set_mana_cost(Some(1));
    assert_eq!(
        ability_resources(&ability, 1),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    assert_eq!(ability_resources(&ability, 2), Verdict::Legal);
    ability.set_mana_cost(Some(-1));
    assert_eq!(
        ability_resources(&ability, 100),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
    let mut bottle = ready_item(ItemId::BOTTLE);
    bottle.aim = Some(Aim::Own);
    bottle.charges = Some(0);
    bottle.rune = Some(RuneKind::Haste);
    bottle.own_mut().rune_left = Some(Ticks::new(100));
    assert_eq!(
        item_resources(&bottle, ItemSlot::of::<0>(), 0),
        Verdict::Legal
    );
    bottle.rune = None;
    assert_eq!(
        item_resources(&bottle, ItemSlot::of::<0>(), 0),
        Verdict::Illegal(RejectReason::NoCharges)
    );
}

#[test]
fn learned_meat_hook_only_blocks_readiness_during_the_hold() {
    let unit = pudge_with_hook();
    let bkb = crate::item_by_key("item_black_king_bar").expect("Black King Bar");
    for (bits, expected) in [
        (0, Verdict::Legal),
        (
            StatusFlags::STUNNED,
            Verdict::Illegal(RejectReason::Disabled),
        ),
        (
            StatusFlags::HEXED | StatusFlags::SILENCED | StatusFlags::MUTED,
            Verdict::Illegal(RejectReason::Disabled),
        ),
        (StatusFlags::CHANNELLING, Verdict::Legal),
    ] {
        let unit = UnitView {
            statuses: StatusFlags { bits },
            ..unit.clone()
        };
        assert_eq!(ability_readiness(&unit, &unit.abilities[0]), expected);
        for (slot, id) in [
            (ItemSlot::TOWN_PORTAL, ItemId::TOWN_PORTAL_SCROLL),
            (ItemSlot::of::<0>(), bkb),
            (ItemSlot::of::<1>(), ItemId::BLINK_DAGGER),
        ] {
            assert_eq!(
                item_readiness(&unit, slot, &ready_item(id)),
                expected,
                "{id:?}"
            );
        }
    }
}

/// Dota 7.42a: a stunned hero is given orders as any other, and carries them out when the stun
/// ends; a hexed one is refused them.
#[test]
fn a_stun_takes_the_orders_a_hex_refuses() {
    let hook = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::Pos(Vec2::from_ints(500, 0)),
    };
    let blink = Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::Pos(Vec2::from_ints(500, 0)),
    };
    for (bits, expected) in [
        (0, Verdict::Legal),
        (StatusFlags::STUNNED, Verdict::Legal),
        (
            StatusFlags::HEXED | StatusFlags::SILENCED | StatusFlags::MUTED,
            Verdict::Illegal(RejectReason::Disabled),
        ),
    ] {
        let mut unit = pudge_with_hook();
        unit.statuses.bits = bits;
        unit.items[0] = Some(ready_item(ItemId::BLINK_DAGGER));
        let player = sample_learn_player(unit.id);
        let view = WorldView {
            tick: Tick::new(1),
            viewer: Some(player.team),
            units: vec![unit],
            players: vec![player.clone()],
            ..WorldView::default()
        };
        let map = crate::map_of(crate::DOTA_ID);
        let rules = crate::solo_mid_rules(map);
        let facts = Facts::new(&view, &player, map, rules, Catalogue::FULL, false);
        for order in [hook, blink] {
            assert_eq!(
                admit(&facts, None, order, QueueMode::Now),
                expected,
                "{order:?} {bits:#x}"
            );
        }
    }
}

fn pudge_with_hook() -> UnitView {
    let mut unit = dummy_body(500, false);
    unit.hero = Some(HeroId::PUDGE);
    let hook = crate::ability_def(AbilityId::MEAT_HOOK).expect("Meat Hook");
    let mut ab = sample_ability_slot(hook.id, 1, hook.max_level, false, Some(false));
    ab.aim = hook.aim;
    ab.set_mana_cost(Some(crate::ability_mana_cost(hook.id, 1)));
    ab.set_range(Some(hook.range));
    unit.abilities.push(ab);
    unit
}

#[test]
fn an_item_projected_with_an_aim_is_usable_though_its_entry_has_none() {
    let unit = dummy_body(500, false);
    let mut chainmail = ready_item(ItemId::CHAINMAIL);
    assert_eq!(item_def(ItemId::CHAINMAIL).expect("Chainmail").aim, None);
    assert_eq!(
        item_readiness(&unit, ItemSlot::of::<0>(), &chainmail),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    chainmail.aim = Some(Aim::Unit);
    assert_eq!(
        item_readiness(&unit, ItemSlot::of::<0>(), &chainmail),
        Verdict::Legal
    );
}

fn warp() -> &'static AbilityDef {
    crate::ability_def(AbilityId::TWIN_GATE_WARP).expect("Twin Gate warp")
}

fn lamp() -> &'static AbilityDef {
    crate::ability_def(AbilityId::LAMP_USE).expect("lamp")
}

fn body_with_mana(mana: i32) -> UnitView {
    let mut unit = dummy_body(500, false);
    unit.mana = mana;
    unit.max_mana = mana.max(100);
    unit
}

fn effect(id: EffectId) -> EffectView {
    EffectView {
        id,
        key: 0,
        time: None,
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    }
}

#[test]
fn warp_costs_the_twin_gate_mana_and_a_lamp_costs_nothing() {
    assert_eq!(
        crate::ability_mana_cost(AbilityId::TWIN_GATE_WARP, 1),
        crate::WARP_MANA
    );
    assert_eq!(
        interaction_verdict(&body_with_mana(crate::WARP_MANA), warp(), false, true),
        Verdict::Legal
    );
    assert_eq!(
        interaction_verdict(&body_with_mana(crate::WARP_MANA - 1), warp(), false, true),
        Verdict::Illegal(RejectReason::NotEnoughMana)
    );
    assert_eq!(
        interaction_verdict(&body_with_mana(0), lamp(), false, true),
        Verdict::Legal
    );
}

#[test]
fn warp_mana_follows_the_shown_cost_rate() {
    let mut unit = body_with_mana(20);
    unit.set_rates(CastRates {
        cooldown_bp: crate::rules::NOMINAL_BP,
        item_cooldown_bp: crate::rules::NOMINAL_BP,
        mana_cost_bp: crate::rules::NOMINAL_BP / 2,
    });
    assert_eq!(
        interaction_verdict(&unit, warp(), false, true),
        Verdict::Legal
    );
    unit.set_rates(CastRates {
        cooldown_bp: crate::rules::NOMINAL_BP,
        item_cooldown_bp: crate::rules::NOMINAL_BP,
        mana_cost_bp: crate::rules::NOMINAL_BP * 2,
    });
    unit.mana = 59;
    assert_eq!(
        interaction_verdict(&unit, warp(), false, true),
        Verdict::Illegal(RejectReason::NotEnoughMana)
    );
}

#[test]
fn short_warp_mana_is_unknown_with_cheats_unless_a_cost_is_shown() {
    let unit = body_with_mana(10);
    assert_eq!(
        interaction_verdict(&unit, warp(), true, true),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
    let mut costed = unit;
    let mut ab = sample_ability_slot(AbilityId::RAZE_NEAR, 1, 4, false, Some(false));
    ab.set_mana_cost(Some(75));
    ab.set_range(Some(0));
    costed.abilities.push(ab);
    assert_eq!(
        interaction_verdict(&costed, warp(), true, true),
        Verdict::Illegal(RejectReason::NotEnoughMana)
    );
}

#[test]
fn a_poolless_body_cannot_prove_a_free_warp() {
    let mut unit = body_with_mana(0);
    unit.max_mana = 0;
    assert_eq!(
        interaction_verdict(&unit, warp(), false, true),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
}

#[test]
fn fear_disables_every_interaction_and_root_only_the_warp() {
    let mut feared = body_with_mana(100);
    feared.statuses.bits = StatusFlags::FEARED;
    assert_eq!(
        interaction_verdict(&feared, lamp(), false, true),
        Verdict::Illegal(RejectReason::Disabled)
    );
    assert_eq!(
        interaction_verdict(&feared, warp(), false, true),
        Verdict::Illegal(RejectReason::Disabled)
    );
    let mut rooted = body_with_mana(100);
    rooted.statuses.bits = StatusFlags::ROOTED;
    assert_eq!(
        interaction_verdict(&rooted, lamp(), false, true),
        Verdict::Legal
    );
    assert_eq!(
        interaction_verdict(&rooted, warp(), false, true),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn neither_silence_nor_a_stun_bars_an_interaction() {
    for bits in [StatusFlags::SILENCED, StatusFlags::STUNNED] {
        let mut unit = body_with_mana(100);
        unit.statuses.bits = bits;
        assert_eq!(
            interaction_verdict(&unit, lamp(), false, true),
            Verdict::Legal
        );
        assert_eq!(
            interaction_verdict(&unit, warp(), false, true),
            Verdict::Legal
        );
    }
}

/// The readiness of a hero's learned ability under the given statuses and effects.
fn readiness_under(id: AbilityId, bits: u32, effects: &[EffectId]) -> Verdict {
    let mut unit = dummy_body(500, false);
    unit.statuses.bits = bits;
    unit.effects = effects.iter().map(|&id| effect(id)).collect();
    let def = crate::ability_def(id).expect("a live ability");
    unit.abilities.push(sample_ability_slot(
        id,
        1,
        def.max_level,
        false,
        Some(false),
    ));
    ability_readiness(&unit, &unit.abilities[0])
}

/// Earth Spirit smashes himself out of his own Petrify, and out of no other stun.
#[test]
fn boulder_smash_is_ready_while_its_caster_petrifies_himself() {
    let smash = crate::ability_def(AbilityId::BOULDER_SMASH).expect("Boulder Smash");
    let mut unit = dummy_body(500, false);
    unit.statuses.bits = StatusFlags::STUNNED;
    unit.abilities.push(sample_ability_slot(
        smash.id,
        1,
        smash.max_level,
        false,
        Some(false),
    ));
    let readiness = |unit: &UnitView| ability_readiness(unit, &unit.abilities[0]);
    assert_eq!(readiness(&unit), Verdict::Illegal(RejectReason::Disabled));
    unit.effects.push(EffectView {
        caster: Some(unit.id),
        ..effect(EffectId::EARTH_SPIRIT_PETRIFIED)
    });
    assert_eq!(readiness(&unit), Verdict::Legal);
}

#[test]
fn silence_refuses_a_cast_by_name_unless_the_ability_ignores_it() {
    const SILENCED: Verdict = Verdict::Illegal(RejectReason::Silenced);
    assert_eq!(
        readiness_under(AbilityId::STORM_BOLT, StatusFlags::SILENCED, &[]),
        SILENCED
    );
    assert_eq!(
        readiness_under(
            AbilityId::STORM_BOLT,
            StatusFlags::SILENCED | StatusFlags::STUNNED,
            &[]
        ),
        SILENCED,
        "a stun holds only what would be cast once it is over"
    );
    let ignores = crate::ability_def(AbilityId::SPLIT_SHOT).expect("Split Shot");
    assert!(ignores.cast_while_silenced());
    assert_eq!(
        readiness_under(ignores.id, StatusFlags::SILENCED, &[]),
        Verdict::Legal
    );
}

/// A fear silences too: whether another silence bars what is cast through a fear is hidden.
#[test]
fn a_fear_leaves_what_is_cast_through_it_undecided() {
    let feared = StatusFlags::FEARED | StatusFlags::SILENCED;
    let through = crate::ability_def(AbilityId::BORROWED_TIME).expect("Borrowed Time");
    assert!(through.cast_while_stunned && !through.cast_while_silenced());
    assert_eq!(
        readiness_under(through.id, feared, &[]),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
    assert_eq!(
        readiness_under(AbilityId::STORM_BOLT, feared, &[]),
        Verdict::Illegal(RejectReason::Disabled)
    );
}

#[test]
fn an_illusion_casts_no_interaction() {
    let mut unit = body_with_mana(100);
    unit.effects.push(effect(EffectId::ILLUSION));
    assert_eq!(
        interaction_verdict(&unit, lamp(), false, true),
        Verdict::Illegal(RejectReason::NotCastable)
    );
}

#[test]
fn a_possibly_hexed_or_supernova_illusion_leaves_its_refusal_unnamed() {
    for hidden in [EffectId::LION_VOODOO, EffectId::SUPERNOVA_HIDING] {
        let mut unit = body_with_mana(100);
        unit.effects.push(effect(EffectId::ILLUSION));
        unit.effects.push(effect(hidden));
        assert_eq!(
            cast_verdict(&unit, warp()),
            Verdict::Unknown(UnknownReason::HiddenState),
            "{hidden:?}: the server may say Disabled before NotCastable"
        );
    }
    let mut possibly_hexed_short = body_with_mana(0);
    possibly_hexed_short
        .effects
        .push(effect(EffectId::LION_VOODOO));
    assert_eq!(
        interaction_verdict(&possibly_hexed_short, warp(), false, true),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
}

#[test]
fn a_unit_of_another_side_has_no_shown_rate_so_its_warp_cost_is_unknown() {
    for mana in [0, crate::WARP_MANA, 10_000] {
        assert_eq!(
            interaction_verdict(&body_with_mana(mana), warp(), true, false),
            Verdict::Unknown(UnknownReason::HiddenState),
            "mana {mana}"
        );
    }
    assert_eq!(
        interaction_verdict(&body_with_mana(0), lamp(), true, false),
        Verdict::Legal
    );
}

#[test]
fn pending_orders_settlement_requires_connection_and_exact_seen_and_survives_rejection() {
    use dotaoss_proto::{OrderSettlement, PlayerId};

    let mut pending = PendingOrders::default();
    assert!(pending.bind_connection(PlayerId(1)));
    assert!(!pending.bind_connection(PlayerId(1)));
    pending.push_at(
        PendingOrder::seat(1, dotaoss_proto::SeatOrder::Glyph),
        Tick::new(100),
    );
    assert!(pending.bind_connection(PlayerId(2)));
    assert!(pending.is_empty());
    pending.push_at(
        PendingOrder::seat(1, dotaoss_proto::SeatOrder::Glyph),
        Tick::new(100),
    );
    let mut settled = OrderSettlement {
        connection: Some(PlayerId(1)),
        sequence: 1,
        seen: Some(Tick::new(100)),
        tick: Tick::new(101),
    };
    assert_eq!(pending.settle_snapshot(Some(settled), Tick::new(101)), 0);
    settled.connection = Some(PlayerId(2));
    settled.seen = Some(Tick::new(99));
    assert_eq!(pending.settle_snapshot(Some(settled), Tick::new(101)), 0);
    settled.seen = Some(Tick::new(100));
    assert_eq!(pending.settle_snapshot(Some(settled), Tick::new(100)), 0);
    assert_eq!(pending.settle_snapshot(Some(settled), Tick::new(101)), 1);
    assert!(pending.is_empty());

    // Rejecting seq 3 before snapshot leaves (3, 102) matchable so seq 2 still settles cleanly.
    pending.push_at(
        PendingOrder::seat(2, dotaoss_proto::SeatOrder::Glyph),
        Tick::new(102),
    );
    pending.push_at(
        PendingOrder::unit(
            3,
            None,
            Order::Buy {
                item: ItemId::CIRCLET,
            },
            QueueMode::Now,
        ),
        Tick::new(102),
    );
    assert!(pending.reject(3));
    assert_eq!(pending.len(), 1);
    let batch_settled = OrderSettlement {
        connection: Some(PlayerId(2)),
        sequence: 3,
        seen: Some(Tick::new(102)),
        tick: Tick::new(103),
    };
    assert_eq!(
        pending.settle_snapshot(Some(batch_settled), Tick::new(103)),
        3
    );
    assert!(pending.is_empty());
}

#[test]
fn prepared_matches_admit_exactly_with_non_empty_pending_orders() {
    let map = crate::map_of(MapId(0));
    let rules = crate::default_rules(map);
    let mut view = shop_view(map);
    view.units[0].action = None;
    let hero_id = view.units[0].id;
    let courier_id = view.units[1].id;
    view.units[0].abilities = vec![
        sample_ability_slot(AbilityId::LAGUNA_BLADE, 1, 3, false, Some(false)),
        sample_ability_slot(AbilityId::SWASHBUCKLE, 1, 4, false, Some(false)),
    ];
    view.units[0].abilities[0].aim = Aim::Unit;
    view.units[0].abilities[0].set_mana_cost(Some(280));
    view.units[0].abilities[1].aim = Aim::Vector;
    view.units[0].abilities[1].set_mana_cost(Some(80));
    view.units[0].items[0] = Some(ready_item(ItemId::BLINK_DAGGER));
    view.units[0].town_portal = Some(ready_item(ItemId::TOWN_PORTAL_SCROLL));

    let mut enemy = dummy_body(400, false);
    enemy.id = EntityId::new(9, 1);
    enemy.team = Team::Dire;
    enemy.owner = Some(SlotId::of::<5>());
    enemy.pos = map.fountains[0];
    view.units.push(enemy.clone());
    view.units.sort_by_key(|u| u.id);

    let mut pending = PendingOrders::default();
    pending.bind_hero(Some(hero_id));
    pending.push(PendingOrder::unit(
        1,
        None,
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Unit(enemy.id),
        },
        QueueMode::Now,
    ));
    pending.push(PendingOrder::unit(
        2,
        None,
        Order::Buy {
            item: ItemId::CIRCLET,
        },
        QueueMode::Now,
    ));
    pending.push(PendingOrder::seat(3, dotaoss_proto::SeatOrder::Glyph));

    let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false)
        .with_pending(&pending);

    // P1-1 core regression: target-dependent UnknownReason must take precedence over QueueState!
    let laguna_prep = prepare(&facts, None, TargetQuery::Cast(AbilitySlot::of::<0>()));
    assert_eq!(
        laguna_prep.check_unit(&enemy),
        Verdict::Unknown(UnknownReason::HostilitySight)
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Unit(enemy.id),
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::HostilitySight)
    );
    let put_prep = prepare(&facts, None, TargetQuery::Put(ItemSlot::of::<0>()));
    assert_eq!(
        put_prep.check(Target::Pos(map.fountains[0])),
        Verdict::Unknown(UnknownReason::DynamicGround)
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Put {
                slot: ItemSlot::of::<0>(),
                target: dotaoss_proto::PutTarget::Pos(map.fountains[0]),
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::DynamicGround)
    );

    // Exhaustive exact Verdict + UnknownReason sweep across units, queries, and targets.
    let queries = [
        TargetQuery::Move,
        TargetQuery::Attack,
        TargetQuery::Cast(AbilitySlot::of::<0>()),
        TargetQuery::Cast(AbilitySlot::of::<1>()),
        TargetQuery::Cast(AbilitySlot::of::<5>()),
        TargetQuery::Use(ItemSlot::of::<0>()),
        TargetQuery::Use(ItemSlot::TOWN_PORTAL),
        TargetQuery::Use(ItemSlot::NEUTRAL),
        TargetQuery::Put(ItemSlot::of::<0>()),
        TargetQuery::Take,
    ];
    let targets = [
        Target::None,
        Target::Pos(map.fountains[0]),
        Target::Unit(hero_id),
        Target::Unit(courier_id),
        Target::Unit(enemy.id),
        Target::Unit(EntityId::new(999, 1)),
        Target::Vector {
            start: map.fountains[0],
            end: map.fountains[1],
        },
        Target::VectorUnit {
            unit: enemy.id,
            end: map.fountains[1],
        },
    ];
    for selector in [None, Some(hero_id), Some(courier_id), Some(enemy.id)] {
        for query in queries {
            let prep = prepare(&facts, selector, query);
            for target in targets {
                let expected = query
                    .order(target)
                    .map_or(Verdict::Illegal(RejectReason::WrongTargetKind), |ord| {
                        admit(&facts, selector, ord, QueueMode::Now)
                    });
                assert_eq!(
                    prep.check(target),
                    expected,
                    "selector={selector:?} query={query:?} target={target:?}"
                );
            }
            for unit in &view.units {
                let exp_unit = query
                    .order(Target::Unit(unit.id))
                    .map_or(Verdict::Illegal(RejectReason::WrongTargetKind), |ord| {
                        admit(&facts, selector, ord, QueueMode::Now)
                    });
                assert_eq!(
                    prep.check_unit(unit),
                    exp_unit,
                    "check_unit selector={selector:?} query={query:?} unit={:?}",
                    unit.id
                );
                let exp_vu = query
                    .order(Target::VectorUnit {
                        unit: unit.id,
                        end: map.fountains[1],
                    })
                    .map_or(Verdict::Illegal(RejectReason::WrongTargetKind), |ord| {
                        admit(&facts, selector, ord, QueueMode::Now)
                    });
                assert_eq!(
                    prep.check_vector_unit(unit, map.fountains[1]),
                    exp_vu,
                    "check_vector_unit selector={selector:?} query={query:?} unit={:?}",
                    unit.id
                );
            }
        }
    }
}

#[test]
fn craft_neutral_respects_body_resolution_and_acting_seat_control() {
    let map = crate::map_of(MapId(0));
    let rules = crate::default_rules(map);
    let mut view = shop_view(map);
    view.tick = Tick::new(20_000);
    view.clock.game = 20_000;
    view.viewer = None;
    let courier_id = view.units[1].id;
    let mut ally = dummy_body(500, false);
    ally.id = EntityId::new(5, 1);
    ally.team = Team::Radiant;
    ally.owner = Some(SlotId::of::<1>());
    ally.set_controllable_by(Some(0b11));
    let mut enemy = dummy_body(500, false);
    enemy.id = EntityId::new(6, 1);
    enemy.team = Team::Dire;
    enemy.owner = Some(SlotId::of::<2>());
    view.units.push(ally.clone());
    view.units.push(enemy.clone());
    view.units.sort_by_key(|u| u.id);
    let mut ally_player = view.players[0].clone();
    ally_player.slot = SlotId::of::<1>();
    ally_player.unit = Some(ally.id);
    view.players.push(ally_player);

    view.players[0].own_mut().neutral_offers = vec![NeutralOfferView {
        tier: 1,
        madstone: 10,
        madstone_cap: Some(15),
        crafted_tier: 0,
        recrafts: 0,
        offer_tier: Some(1),
        craft_cost: Some(5),
        artifacts: vec![ItemId::GRISGRIS],
        enchantments: vec![dotaoss_proto::NeutralEnchantmentView {
            item: ItemId::GRISGRIS,
            level: 1,
        }],
        selected_artifact: None,
        selected_enchantment: None,
    }];
    let order = Order::CraftNeutral {
        artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
        enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
    };
    let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false)
        .with_neutral_items(true);

    assert_eq!(admit(&facts, None, order, QueueMode::Now), Verdict::Legal);
    assert_eq!(
        admit(&facts, Some(courier_id), order, QueueMode::Now),
        Verdict::Legal
    );
    assert_eq!(
        admit(&facts, Some(enemy.id), order, QueueMode::Now),
        Verdict::Illegal(RejectReason::NotYourUnit)
    );
    assert_eq!(
        admit(&facts, Some(ally.id), order, QueueMode::Now),
        Verdict::Unknown(UnknownReason::HiddenState),
        "delegated shared ally hero must not consult issuer's own NeutralOfferView"
    );

    // Seat with no spawned hero (respawn_left == 0, unit == None) yields HeroDead when omniscient
    // and Unknown(HiddenState) when projected.
    let mut no_hero = view.clone();
    no_hero.players[0].unit = None;
    let omni_no_hero = Facts::new(
        &no_hero,
        &no_hero.players[0],
        map,
        rules,
        Catalogue::FULL,
        false,
    )
    .with_neutral_items(true);
    assert_eq!(
        admit(&omni_no_hero, None, order, QueueMode::Now),
        Verdict::Illegal(RejectReason::HeroDead)
    );
    no_hero.viewer = Some(Team::Radiant);
    let proj_no_hero = Facts::new(
        &no_hero,
        &no_hero.players[0],
        map,
        rules,
        Catalogue::FULL,
        false,
    )
    .with_neutral_items(true);
    assert_eq!(
        admit(&proj_no_hero, None, order, QueueMode::Now),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
}

#[test]
fn safety_edges_slot_shift_demo_team_item_vector_aim_and_pending_asymmetries() {
    // 1. Slot >= 16 must never overflow `1u16 << slot.index()` in `controls()`.
    let map = crate::map_of(MapId(0));
    let rules = crate::default_rules(map);
    let mut view = shop_view(map);
    view.units[0].set_controllable_by(Some(u16::MAX));
    assert_eq!(SlotId::new(16), None);
    view.players[0].slot = SlotId::UNOWNED;
    let facts255 = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
    assert!(!facts255.controls(&view.units[0]));

    // 2. Team::Demo and Team::Neutral both fail Scan & Glyph with NotYourUnit.
    for team in [Team::Neutral, Team::Demo] {
        let mut v = shop_view(map);
        v.viewer = Some(team);
        v.players[0].team = team;
        let f = Facts::new(&v, &v.players[0], map, rules, Catalogue::FULL, false);
        assert_eq!(
            admit_seat(
                &f,
                dotaoss_proto::SeatOrder::Scan {
                    at: dotaoss_proto::MapPos::clamped(Vec2::ZERO),
                }
            ),
            Verdict::Illegal(RejectReason::NotYourUnit),
            "scan for {team:?}"
        );
        assert_eq!(
            admit_seat(&f, dotaoss_proto::SeatOrder::Glyph),
            Verdict::Illegal(RejectReason::NotYourUnit),
            "glyph for {team:?}"
        );
    }

    // 3. Pin `may_admit_vector_unit` for Use: no item definition uses `Aim::Vector`.
    for def in &crate::ITEMS {
        assert_ne!(
            def.aim,
            Some(Aim::Vector),
            "item {:?} gained Aim::Vector; update Prepared::may_admit_vector_unit",
            def.id
        );
    }

    // 4. Pending asymmetries closed: Buy -> Buyback, ChooseUpgrade/Learn -> Buy, Buy -> same-body Use.
    let mut buy_view = shop_view(map);
    buy_view.players[0].respawn_left = Ticks::new(100);
    buy_view.players[0].set_gold(Some(5_000));
    buy_view.players[0].set_buyback(Some(dotaoss_proto::BuybackView {
        ready_at: Tick::ZERO,
        respawn_penalty: Ticks::ZERO,
    }));
    buy_view.players[0].set_kit(Some(dotaoss_proto::Kit {
        abilities: Vec::new(),
        items: vec![None; 9],
        town_portal: None,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 600,
        max_mana: 400,
        recap: None,
    }));
    let mut p_buy = PendingOrders::default();
    p_buy.bind_hero(buy_view.players[0].unit);
    p_buy.push(PendingOrder::unit(
        1,
        None,
        Order::Buy {
            item: ItemId::CIRCLET,
        },
        QueueMode::Now,
    ));
    let f_bb = Facts::new(
        &buy_view,
        &buy_view.players[0],
        map,
        rules,
        Catalogue::FULL,
        false,
    )
    .with_pending(&p_buy);
    assert_eq!(
        admit_seat(&f_bb, dotaoss_proto::SeatOrder::Buyback),
        Verdict::Unknown(UnknownReason::QueueState)
    );

    let mut live = shop_view(map);
    live.units[0].items[0] = Some(ready_item(ItemId::BLINK_DAGGER));
    let mut p_learn = PendingOrders::default();
    p_learn.push(PendingOrder::unit(
        1,
        None,
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
        QueueMode::Now,
    ));
    let f_learn_buy = Facts::new(&live, &live.players[0], map, rules, Catalogue::FULL, false)
        .with_pending(&p_learn);
    assert_eq!(
        admit(
            &f_learn_buy,
            None,
            Order::Buy {
                item: ItemId::CIRCLET
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::QueueState)
    );
    let f_buy_use = Facts::new(&live, &live.players[0], map, rules, Catalogue::FULL, false)
        .with_pending(&p_buy);
    assert_eq!(
        admit(
            &f_buy_use,
            None,
            Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(map.fountains[0]),
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::QueueState)
    );

    // Illegal is strictly snapshot-relative: pending Sell never rescues NotEnoughGold on Buy.
    let mut broke = shop_view(map);
    broke.players[0].set_gold(Some(0));
    let mut p_sell = PendingOrders::default();
    p_sell.push(PendingOrder::unit(
        1,
        None,
        Order::Sell {
            slot: ItemSlot::of::<0>(),
        },
        QueueMode::Now,
    ));
    let f_broke = Facts::new(
        &broke,
        &broke.players[0],
        map,
        rules,
        Catalogue::FULL,
        false,
    )
    .with_pending(&p_sell);
    assert_eq!(
        admit(
            &f_broke,
            None,
            Order::Buy {
                item: ItemId::CIRCLET
            },
            QueueMode::Now,
        ),
        Verdict::Illegal(RejectReason::NotEnoughGold)
    );
}

#[test]
fn prepared_buy_stock_overflow_and_first_report_dedup_match_uncached_reference() {
    let map = crate::map_of(MapId(0));
    let rules = crate::default_rules(map);
    let mut view = shop_view(map);
    view.players[0].set_gold(Some(50_000));

    // Build 40 (> INLINE_STOCK_CAP = 32) distinct Radiant stock entries plus conflicting duplicates.
    let sold_items: Vec<ItemId> = Catalogue::FULL
        .sold_items()
        .filter(|&item| item != ItemId::OBSERVER_WARD && item != ItemId::SMOKE_OF_DECEIT)
        .take(40)
        .collect();
    assert!(sold_items.len() > super::purchase::INLINE_STOCK_CAP);
    let mut stock = Vec::new();
    for (idx, &item) in sold_items.iter().enumerate() {
        stock.push(StockView {
            team: Team::Radiant,
            item,
            left: u8::from(idx % 2 == 0),
            restock_left: Ticks::ZERO,
        });
    }
    // Duplicate reports later in the list with opposite `left` values: first report must win!
    stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::OBSERVER_WARD,
        left: 0,
        restock_left: Ticks::new(100),
    });
    stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::OBSERVER_WARD,
        left: 3,
        restock_left: Ticks::ZERO,
    });
    stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::SMOKE_OF_DECEIT,
        left: 2,
        restock_left: Ticks::ZERO,
    });
    stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::SMOKE_OF_DECEIT,
        left: 0,
        restock_left: Ticks::new(100),
    });

    // Test both inline (<= 32 with duplicates) and overflow (> 32 with duplicates).
    for (label, rows) in [
        ("inline_dedup", stock[40..].to_vec()),
        ("overflow_dedup", stock),
    ] {
        view.stock = rows;
        let shop = MapShop::new(map, &rules);
        let ctx =
            crate::view_purchase_context(&view, &view.players[0], &shop, rules.universal_shop);
        let prepared = PreparedBuy::build(&view, &view.players[0], ctx);
        let uncached_stock = |id: ItemId| {
            view.stock
                .iter()
                .take(dotaoss_proto::limits::MAX_VIEW_STOCK)
                .find(|entry| entry.team == Team::Radiant && entry.item == id)
                .map(|entry| entry.left)
        };
        for item in Catalogue::FULL.sold_items() {
            assert_eq!(
                prepared.stock_left(&view, Team::Radiant, item),
                uncached_stock(item),
                "{label}: stock_left mismatch for {item:?}"
            );
        }
        let facts = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
        assert_eq!(
            admit(
                &facts,
                None,
                Order::Buy {
                    item: ItemId::OBSERVER_WARD
                },
                QueueMode::Now,
            ),
            Verdict::Illegal(RejectReason::OutOfStock),
            "{label}: first report (left=0) must win over duplicate (left=3)"
        );
        assert_eq!(
            admit(
                &facts,
                None,
                Order::Buy {
                    item: ItemId::SMOKE_OF_DECEIT
                },
                QueueMode::Now,
            ),
            Verdict::Legal,
            "{label}: first report (left=2) must win over duplicate (left=0)"
        );
    }

    // Charged TP scroll away from shop may hold hidden free_charges (`Unsellable` before
    // `NotAtShop`), so `Sell` reports `Unknown(PurchaseHistory)` rather than guessing `NotAtShop`.
    let mut away_tp = shop_view(map);
    away_tp.units[0].pos = Vec2::from_ints(7_000, 7_000);
    let mut tp = ready_item(ItemId::TOWN_PORTAL_SCROLL);
    tp.charges = Some(1);
    away_tp.units[0].town_portal = Some(tp);
    let away_facts = Facts::new(
        &away_tp,
        &away_tp.players[0],
        map,
        rules,
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        admit(
            &away_facts,
            None,
            Order::Sell {
                slot: ItemSlot::TOWN_PORTAL
            },
            QueueMode::Now,
        ),
        Verdict::Unknown(UnknownReason::PurchaseHistory)
    );
}
