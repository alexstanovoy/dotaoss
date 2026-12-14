use super::objective::{cast_verdict, interaction_verdict};
use super::*;
use dotaoss_proto::{
    Angle, Attributes, CastView, DamageKind, EffectView, HeroId, MapId, NeutralEquipmentView,
    RulePreset, RuneKind, SeenBy, StockView, StoredRune, Vec2,
};

fn dummy_body(mana: i32, casting: bool) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id: EntityId {
            idx: 1,
            generation: 1,
        },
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
        cast: casting.then_some(CastView {
            ability: Some(AbilityId::RAZE_NEAR),
            goes_off_in: 5,
        }),
        queue: Vec::new(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        vision_grant: None,
        cast_rates: None,
        gathering: None,
        lit_for: None,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        seen_by: None,
        attack_range: Fixed::from_int(500),
        attack_time: 1700,
        attack_point: 500,
        attack_speed: 100,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        armor: Fixed::from_int(2),
        magic_resist: Fixed::from_ratio(25, 100),
        collision: Fixed::from_int(27),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(HeroId::SHADOW_FIEND),
        owner: Some(SlotId(0)),
        level: 1,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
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
        alternate_action: None,
        enabled: None,
        visible: true,
        id,
        level: Some(level),
        max_level,
        cooldown_left: 0,
        mana_cost: Some(50),
        range: Some(200),
        aim: Aim::Own,
        passive,
        on: false,
        learnable,
        charges: 0,
        charge_restore_left: 0,
        courier_role: None,
    }
}

fn sample_learn_player(unit: EntityId) -> PlayerView {
    PlayerView {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::SHADOW_FIEND,
        unit: Some(unit),
        level: 1,
        xp: 0,
        gold: Some(600),
        stash: Some(vec![None; 6]),
        kit: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: 0,
        creep_score: None,
        seen_at: Some(1),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: None,
        scepter_active: None,
        current_net_worth: None,
        courier_bag: None,
        courier_respawn_left: None,
        reliable_gold: None,
        abandoned: false,
        death_cost: None,
        death_time: None,
    }
}

fn ready_item(id: ItemId) -> ItemView {
    let def = item_def(id).expect("item definition");
    ItemView {
        alternate_action: None,
        id,
        charges: (def.charges > 0).then_some(def.charges),
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: def.mana_cost,
        range: def.cast_range,
        aim: def.aim,
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    }
}

fn shop_view(map: &MapDef) -> WorldView {
    let mut hero = dummy_body(300, true);
    hero.pos = map.fountains[0];
    hero.abilities = vec![sample_ability_slot(AbilityId::RAZE_NEAR, 1, 4, false, None)];
    hero.items[0] = Some(ItemView {
        alternate_action: None,
        id: ItemId::BLINK_DAGGER,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 1200,
        aim: Some(Aim::Point),
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    });
    let mut player = sample_learn_player(hero.id);
    player.gold = Some(10_000);
    let mut courier = dummy_body(0, false);
    courier.id.idx = 2;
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
fn a_debuff_immune_ally_is_refused_by_not_magic_immune_allies_but_aphotic_shield_takes_one() {
    let bkb = TargetFacts {
        debuff_immune: Some(true),
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::APHOTIC_SHIELD), bkb),
        Verdict::Legal
    );
    assert_eq!(
        admit_target(spec(AbilityId::PURIFYING_FLAMES), bkb),
        Verdict::Legal
    );
    assert_eq!(
        admit_target(spec(AbilityId::NIGHTMARE), bkb),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    let courier = TargetFacts {
        magic_immune: Some(true),
        ..ALLY
    };
    assert_eq!(
        admit_target(spec(AbilityId::APHOTIC_SHIELD), courier),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    assert_eq!(
        admit_target(spec(AbilityId::PURIFYING_FLAMES), courier),
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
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
        sample_ability_slot(AbilityId::REQUIEM, 0, 3, false, None),
        sample_ability_slot(AbilityId::EMPTY, 0, 0, true, None),
    ];
    let player = sample_learn_player(hero.id);
    let view = WorldView {
        tick: 1,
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
                slot: AbilitySlot(slot),
            },
            false,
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
        artifact: ItemId::GRISGRIS,
        enchantment: None,
        cooldown_left: 0,
        mana_cost: Some(0),
        active: false,
    });
    let player = sample_learn_player(hero.id);
    let view = WorldView {
        tick: 1,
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
            false,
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
        alternate_action: None,
        enabled: None,
        visible: true,
        id: root_blocked.id,
        level: Some(1),
        max_level: root_blocked.max_level,
        cooldown_left: 0,
        mana_cost: Some(50),
        range: Some(1000),
        aim: root_blocked.aim,
        passive: false,
        on: false,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: 0,
        courier_role: None,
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
            alternate_action: None,
            enabled: None,
            visible: true,
            id,
            level: Some(1),
            max_level: def.map_or(1, |d| d.max_level),
            cooldown_left: 0,
            mana_cost: Some(50),
            range: Some(def.map_or(0, |d| d.range)),
            aim: def.map_or(Aim::Own, |d| d.aim),
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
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
    hero.owner = Some(SlotId(0));
    hero.team = Team::Radiant;
    let mut courier = dummy_body(500, false);
    courier.id = EntityId {
        idx: 2,
        generation: 1,
    };
    courier.kind = UnitKind::Courier;
    courier.hero = None;
    courier.owner = Some(SlotId(0));
    courier.team = Team::Radiant;

    let mut player = sample_learn_player(hero.id);
    player.hero = HeroId::PUDGE;
    player.level = 6;

    let neutral_item = ready_item(ItemId::BLINK_DAGGER);

    let view_courier = WorldView {
        tick: 10,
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
            true,
            Some(courier.id),
            Target::Pos(Vec2::from_ints(500, 500)),
            false,
        ),
        Verdict::Illegal(RejectReason::EmptySlot),
        "courier cannot use hero neutral slot"
    );

    let mut infested_hero = hero.clone();
    infested_hero.neutral = Some(NeutralEquipmentView {
        artifact: neutral_item.id,
        enchantment: None,
        cooldown_left: 0,
        mana_cost: Some(neutral_item.mana_cost),
        active: true,
    });
    infested_hero.effects.push(EffectView {
        effective_controls: 0,
        id: EffectId::INFEST,
        ticks_left: None,
        stacks: None,
        caster: None,
        inflictor: None,
        ticks_total: None,
    });
    let view_infest = WorldView {
        tick: 10,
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
        facts_inf.check_use_neutral(true, None, Target::Pos(Vec2::from_ints(500, 500)), false),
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
        tick: 10,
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
                slot: AbilitySlot(0),
            },
            false,
        ),
        Verdict::Illegal(RejectReason::NotCastable),
        "ConsumeEdda must not search backpack slots"
    );
}

#[test]
fn shard_poison_attack_allows_enemy_structures() {
    let mut viper = dummy_body(500, false);
    viper.id = EntityId {
        idx: 1,
        generation: 0,
    };
    viper.hero = Some(HeroId::VIPER);
    viper.abilities = vec![AbilityView {
        aim: Aim::Unit,
        mana_cost: Some(24),
        range: Some(600),
        ..sample_ability_slot(AbilityId::POISON_ATTACK, 4, 4, false, Some(false))
    }];
    let mut enemy_tower = dummy_body(0, false);
    enemy_tower.id = EntityId {
        idx: 2,
        generation: 0,
    };
    enemy_tower.kind = UnitKind::Tower;
    enemy_tower.hero = None;
    enemy_tower.team = Team::Dire;
    let mut invuln_tower = enemy_tower.clone();
    invuln_tower.id.idx = 3;
    invuln_tower.statuses.bits |= StatusFlags::INVULNERABLE;
    let mut allied_tower = enemy_tower.clone();
    allied_tower.id.idx = 4;
    allied_tower.team = Team::Radiant;

    let check_for = |upgrades: Option<HeroUpgrades>, target: EntityId| {
        let mut player = sample_learn_player(viper.id);
        player.hero = HeroId::VIPER;
        player.level = 15;
        player.upgrades = upgrades;
        let view = WorldView {
            tick: 100,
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
                slot: AbilitySlot(0),
                target: Target::Unit(target),
            },
            false,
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
    caster.id = EntityId {
        idx: 1,
        generation: 0,
    };
    caster.hero = Some(HeroId::ABADDON);
    caster.abilities = vec![AbilityView {
        aim: Aim::Unit,
        mana_cost: Some(95),
        range: Some(500),
        ..sample_ability_slot(AbilityId::APHOTIC_SHIELD, 1, 4, false, Some(false))
    }];
    let smoke = EffectView {
        effective_controls: 0,
        id: EffectId::RIKI_SMOKE_SCREEN,
        ticks_left: Some(30),
        stacks: None,
        caster: None,
        inflictor: None,
        ticks_total: None,
    };
    caster.effects = vec![smoke];
    let force_staff = crate::item_by_key("item_force_staff").expect("Force Staff");
    caster.items[0] = Some(ItemView {
        aim: Some(Aim::Unit),
        mana_cost: 150,
        range: 550,
        ..ready_item(force_staff)
    });

    let mut ally = dummy_body(500, false);
    ally.id = EntityId {
        idx: 2,
        generation: 0,
    };
    ally.owner = Some(SlotId(1));
    ally.hero = Some(HeroId::AXE);
    ally.effects = vec![smoke];

    let mut player = sample_learn_player(caster.id);
    player.hero = HeroId::ABADDON;
    player.level = 6;
    player.upgrades = Some(HeroUpgrades::default());
    let view = WorldView {
        tick: 100,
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
                slot: AbilitySlot(0),
                target: Target::Unit(caster.id),
            },
            false,
        ),
        Verdict::Legal
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Unit(caster.id),
            },
            false,
        ),
        Verdict::Legal
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Cast {
                slot: AbilitySlot(0),
                target: Target::Unit(ally.id),
            },
            false,
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
    assert_eq!(
        admit(
            &facts,
            None,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Unit(ally.id),
            },
            false,
        ),
        Verdict::Unknown(UnknownReason::HiddenState)
    );
}

#[test]
fn cheats_reject_unbounded_dead_and_no_cheats_consistently() {
    let mut dead_player = sample_learn_player(EntityId {
        idx: 1,
        generation: 1,
    });
    dead_player.hero = HeroId::PUDGE;
    dead_player.unit = None;
    dead_player.stash = None;
    dead_player.deaths = 1;
    dead_player.respawn_left = 60;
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
    assert_eq!(
        admit(
            &facts_on,
            None,
            Order::Cheat {
                cheat: Cheat::Hit {
                    target: Target::None,
                    amount: 0,
                    kind: DamageKind::Pure,
                    attributed: true,
                },
            },
            false,
        ),
        Verdict::Illegal(RejectReason::BadCheat)
    );
    for cheat in [
        Cheat::SetVitals {
            target: Target::None,
            hp: Some(100),
            mana: None,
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
            amount: 100,
            kind: DamageKind::Pure,
            attributed: true,
        },
    ] {
        assert_eq!(
            admit(&facts_on, None, Order::Cheat { cheat }, false),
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
        admit(
            &facts_off,
            None,
            Order::Cheat {
                cheat: Cheat::ReliableGold { amount: 100 },
            },
            false,
        ),
        Verdict::Illegal(RejectReason::NoCheats)
    );
}

#[test]
fn scan_order_is_folded_into_admit_and_respects_pending_orders() {
    let map = crate::map_of(MapId(0));
    let view = shop_view(map);
    let base = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let scan_order = Order::Scan {
        at: map.fountains[1],
    };
    assert_eq!(
        admit(&base, None, scan_order, false),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    let ready_scan = ScanState::new(
        ScanLedger {
            charges: 1,
            next_charge: None,
        },
        0,
    );
    let with_scan = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_scan(Some(ready_scan));
    assert_eq!(admit(&with_scan, None, scan_order, false), Verdict::Legal);

    let empty_scan = ScanState::new(
        ScanLedger {
            charges: 0,
            next_charge: Some(100),
        },
        0,
    );
    let no_charge = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_scan(Some(empty_scan));
    assert_eq!(
        admit(&no_charge, None, scan_order, false),
        Verdict::Illegal(RejectReason::NoScanCharge)
    );

    let full_radars = ScanState::new(
        ScanLedger {
            charges: 1,
            next_charge: None,
        },
        dotaoss_proto::MAX_SCAN_RADARS,
    );
    let radar_cap = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_scan(Some(full_radars));
    assert_eq!(
        admit(&radar_cap, None, scan_order, false),
        Verdict::Illegal(RejectReason::NoScanCharge)
    );

    let mut pending = PendingOrders::new();
    pending.push(PendingOrder {
        seq: 1,
        seen: 0,
        unit: None,
        order: scan_order,
        queue: false,
    });
    let with_pending = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    )
    .with_scan(Some(ready_scan))
    .with_pending(&pending);
    assert_eq!(
        admit(&with_pending, None, scan_order, false),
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
    .with_scan(Some(ready_scan))
    .with_pending(&pending);
    assert_eq!(admit(&settled, None, scan_order, false), Verdict::Legal);
}

#[test]
fn pending_orders_track_eviction_rejection_settlement_and_never_mask_illegal() {
    let mut pending = PendingOrders::new();
    for seq in 1..=(MAX_PENDING_ORDERS as u32 + 5) {
        pending.push(PendingOrder {
            seq,
            seen: 0,
            unit: None,
            order: Order::Glyph,
            queue: false,
        });
    }
    assert_eq!(pending.len(), MAX_PENDING_ORDERS);
    assert_eq!(pending.as_slice()[0].seq, 6);
    assert!(pending.reject(6));
    assert!(!pending.reject(6));
    pending.settle_through(MAX_PENDING_ORDERS as u32 + 4);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending.as_slice()[0].seq, MAX_PENDING_ORDERS as u32 + 5);

    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    view.glyphs.push(dotaoss_proto::GlyphView {
        team: Team::Radiant,
        active_for: 0,
        ready_after: Some(300),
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
        admit(&facts, None, Order::Glyph, false),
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
    let compare = |unit, order, queue| {
        let actual = prepared.admit(unit, order, queue);
        assert_eq!(
            actual,
            context().admit(unit, order, queue),
            "{unit:?} {order:?} {queue}"
        );
        if malformed {
            assert_eq!(actual, Verdict::Unknown(UnknownReason::MalformedView));
        }
    };
    for item in Catalogue::FULL.sold_items().chain([ItemId(u16::MAX)]) {
        compare(None, Order::Buy { item }, false);
    }
    for unit in [None, Some(view.units[0].id), Some(view.units[1].id)] {
        for target in [
            Target::None,
            Target::Pos(map.fountains[1]),
            Target::Unit(view.units[0].id),
        ] {
            for queue in [false, true] {
                for slot in (0..dotaoss_proto::limits::MAX_ABILITY_SLOTS as u8).chain([u8::MAX]) {
                    compare(
                        unit,
                        Order::Cast {
                            slot: AbilitySlot(slot),
                            target,
                        },
                        queue,
                    );
                }
                for slot in (0..=ItemSlot::NEUTRAL.0).chain([u8::MAX]) {
                    compare(
                        unit,
                        Order::Use {
                            slot: ItemSlot(slot),
                            target,
                        },
                        queue,
                    );
                }
                compare(unit, Order::Move { target }, queue);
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
    visible_enemy.id = EntityId {
        idx: 10,
        generation: 1,
    };
    visible_enemy.team = Team::Dire;
    visible_enemy.owner = Some(SlotId(5));
    visible_enemy.seen_by = Some(SeenBy {
        radiant: true,
        dire: true,
    });
    let mut fogged_enemy = visible_enemy.clone();
    fogged_enemy.id = EntityId {
        idx: 11,
        generation: 1,
    };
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
    cd_spell.cooldown_left = 120;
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
        id: EntityId {
            idx: 20,
            generation: 1,
        },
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
        id: EntityId {
            idx: 21,
            generation: 1,
        },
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
    let queries = [
        TargetQuery::Move,
        TargetQuery::Attack,
        TargetQuery::Take,
        TargetQuery::Cast(AbilitySlot(0)),
        TargetQuery::Cast(AbilitySlot(1)),
        TargetQuery::Cast(AbilitySlot(2)),
        TargetQuery::Cast(AbilitySlot(10)),
        TargetQuery::Use(ItemSlot(0)),
        TargetQuery::Use(ItemSlot(1)),
        TargetQuery::Use(ItemSlot(2)),
        TargetQuery::Use(ItemSlot::NEUTRAL),
        TargetQuery::Put(ItemSlot(0)),
        TargetQuery::Put(ItemSlot(2)),
    ];
    let end = Vec2::from_ints(1, 0);
    let unknown_id = EntityId {
        idx: 999,
        generation: 1,
    };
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
                let expected = admit(&facts, unit, query.order(target), false);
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
                let exp_u = admit(&facts, unit, query.order(Target::Unit(mark.id)), false);
                let act_u = prep.check_unit(mark);
                assert_eq!(
                    act_u, exp_u,
                    "check_unit mismatch unit={unit:?} query={query:?} mark={:?}",
                    mark.id
                );
                if !prep.may_admit_unit() {
                    assert!(exp_u.is_illegal(), "false negative may_admit_unit on unit");
                }
                let exp_vu = admit(
                    &facts,
                    unit,
                    query.order(Target::VectorUnit { unit: mark.id, end }),
                    false,
                );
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
                target: Target::Unit(EntityId {
                    idx: 11,
                    generation: 1,
                }),
            },
            false,
        ),
        Verdict::Illegal(RejectReason::UnknownTarget)
    );
}

#[test]
fn shared_control_rejects_an_out_of_range_seat_as_malformed() {
    let map = crate::map_of(MapId(0));
    let mut view = shop_view(map);
    view.players[0].slot = SlotId(u8::MAX);
    view.units[0].controllable_by = Some(1);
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
                target: Target::Pos(map.fountains[1]),
            },
            false,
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
    let mut facts = Facts::new(
        &view,
        &view.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let order = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(admit(&facts, None, order, false), Verdict::Legal);
    assert!(
        crate::courier_shop_access(
            &MapShop::new(map, &facts.rules),
            view.units[1].pos,
            view.units[1].bound,
        )
        .secret
    );
    assert_eq!(admit(&facts, None, order, false), Verdict::Legal);

    facts.view = &away;
    assert_eq!(
        admit(&facts, None, order, false),
        Verdict::Illegal(RejectReason::NotAtShop)
    );
    facts.view = &view;
    assert_eq!(admit(&facts, None, order, false), Verdict::Legal);
}

#[test]
fn purchase_access_follows_the_current_rules() {
    let map = crate::map_of(MapId(0));
    let mut away = shop_view(map);
    away.units[1].pos = map.fountains[0];
    let mut facts = Facts::new(
        &away,
        &away.players[0],
        map,
        crate::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let secret_item = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(
        admit(&facts, None, secret_item, false),
        Verdict::Illegal(RejectReason::NotAtShop)
    );

    facts.rules.universal_shop = true;
    assert_eq!(admit(&facts, None, secret_item, false), Verdict::Legal);

    let mut far_from_fountain = away.clone();
    far_from_fountain.units[0].pos.x = map.fountains[0].x + Fixed::from_int(2_000);
    far_from_fountain.units[1].pos = far_from_fountain.units[0].pos;
    let filler = away.units[0].items[0];
    far_from_fountain.players[0].stash = Some(vec![filler; crate::rules::STASH_SLOTS]);
    let mut wide_rules = crate::default_rules(map);
    wide_rules.shop_range = 2_500;
    let mut range_facts = Facts::new(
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
    assert_eq!(admit(&range_facts, None, home_item, false), Verdict::Legal);
    range_facts.rules.shop_range = 100;
    assert_eq!(
        admit(&range_facts, None, home_item, false),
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
            max: 4,
            restock_left: 100,
        },
        StockView {
            team: Team::Radiant,
            item: ItemId::OBSERVER_WARD,
            left: 2,
            max: 4,
            restock_left: 0,
        },
        StockView {
            team: Team::Radiant,
            item: ItemId::SMOKE_OF_DECEIT,
            left: 0,
            max: 3,
            restock_left: 300,
        },
    ];
    for gold in [0, 75, 500, 10_000] {
        view.players[0].gold = Some(gold);
        let rules = crate::default_rules(map);
        let prepared = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
        for item in Catalogue::FULL.sold_items() {
            let fresh = Facts::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
            assert_eq!(
                admit(&prepared, None, Order::Buy { item }, false),
                admit(&fresh, None, Order::Buy { item }, false),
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
            false,
        )
    };
    assert_eq!(check(&view), Verdict::Unknown(UnknownReason::HiddenState));
    view.players[0].gold = Some(0);
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::NotEnoughGold));
    view.players[0].gold = Some(10_000);
    view.stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::SMOKE_OF_DECEIT,
        left: 0,
        max: 3,
        restock_left: 300,
    });
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::OutOfStock));
    let filler = view.units[0].items[0];
    view.units[0].items.fill(filler);
    view.players[0].stash = Some(vec![filler; crate::rules::STASH_SLOTS]);
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::InventoryFull));
}

#[test]
fn slot_hints_require_proven_resources_and_accept_a_stored_rune() {
    let mut ability = sample_ability_slot(AbilityId::MEAT_HOOK, 1, 4, false, None);
    ability.mana_cost = Some(1);
    assert_eq!(
        ability_resources(&ability, 1),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    assert_eq!(ability_resources(&ability, 2), Verdict::Legal);
    ability.mana_cost = Some(-1);
    assert_eq!(
        ability_resources(&ability, 100),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
    let mut bottle = ready_item(ItemId::BOTTLE);
    bottle.aim = Some(Aim::Own);
    bottle.charges = Some(0);
    bottle.rune = Some(StoredRune {
        kind: RuneKind::Haste,
        ticks_left: Some(100),
    });
    assert_eq!(item_resources(&bottle, ItemSlot(0), 0), Verdict::Legal);
    bottle.rune = None;
    assert_eq!(
        item_resources(&bottle, ItemSlot(0), 0),
        Verdict::Illegal(RejectReason::NoCharges)
    );
}

#[test]
fn learned_meat_hook_only_blocks_readiness_during_the_hold() {
    let mut unit = dummy_body(500, false);
    unit.hero = Some(HeroId::PUDGE);
    let hook = crate::ability_def(AbilityId::MEAT_HOOK).expect("Meat Hook");
    unit.abilities.push(AbilityView {
        mana_cost: Some(crate::ability_mana_cost(hook.id, 1)),
        range: Some(hook.range),
        aim: hook.aim,
        ..sample_ability_slot(hook.id, 1, hook.max_level, false, Some(false))
    });
    let bkb = crate::item_by_key("item_black_king_bar").expect("Black King Bar");
    for (bits, expected) in [
        (0, Verdict::Legal),
        (
            StatusFlags::STUNNED,
            Verdict::Illegal(RejectReason::Disabled),
        ),
        (StatusFlags::CHANNELLING, Verdict::Legal),
    ] {
        unit.statuses.bits = bits;
        assert_eq!(ability_readiness(&unit, &unit.abilities[0]), expected);
        for (slot, id) in [
            (ItemSlot::TOWN_PORTAL, ItemId::TOWN_PORTAL_SCROLL),
            (ItemSlot(0), bkb),
            (ItemSlot(1), ItemId::BLINK_DAGGER),
        ] {
            assert_eq!(
                item_readiness(&unit, slot, &ready_item(id)),
                expected,
                "{id:?}"
            );
        }
    }
}

#[test]
fn an_item_projected_with_an_aim_is_usable_though_its_entry_has_none() {
    let unit = dummy_body(500, false);
    let mut chainmail = ready_item(ItemId::CHAINMAIL);
    assert_eq!(item_def(ItemId::CHAINMAIL).expect("Chainmail").aim, None);
    assert_eq!(
        item_readiness(&unit, ItemSlot(0), &chainmail),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    chainmail.aim = Some(Aim::Unit);
    assert_eq!(
        item_readiness(&unit, ItemSlot(0), &chainmail),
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
        effective_controls: 0,
        id,
        ticks_left: None,
        stacks: None,
        caster: None,
        inflictor: None,
        ticks_total: None,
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
    unit.cast_rates = Some((crate::rules::NOMINAL_BP, crate::rules::NOMINAL_BP / 2));
    assert_eq!(
        interaction_verdict(&unit, warp(), false, true),
        Verdict::Legal
    );
    unit.cast_rates = Some((crate::rules::NOMINAL_BP, crate::rules::NOMINAL_BP * 2));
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
    costed.abilities.push(AbilityView {
        mana_cost: Some(75),
        range: Some(0),
        ..sample_ability_slot(AbilityId::RAZE_NEAR, 1, 4, false, Some(false))
    });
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
fn stun_fear_disables_every_interaction_and_root_only_the_warp() {
    for bits in [StatusFlags::STUNNED, StatusFlags::FEARED] {
        let mut unit = body_with_mana(100);
        unit.statuses.bits = bits;
        assert_eq!(
            interaction_verdict(&unit, lamp(), false, true),
            Verdict::Illegal(RejectReason::Disabled)
        );
        assert_eq!(
            interaction_verdict(&unit, warp(), false, true),
            Verdict::Illegal(RejectReason::Disabled)
        );
    }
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
fn silence_bars_no_interaction() {
    let mut unit = body_with_mana(100);
    unit.statuses.bits = StatusFlags::SILENCED;
    assert_eq!(
        interaction_verdict(&unit, lamp(), false, true),
        Verdict::Legal
    );
    assert_eq!(
        interaction_verdict(&unit, warp(), false, true),
        Verdict::Legal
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
