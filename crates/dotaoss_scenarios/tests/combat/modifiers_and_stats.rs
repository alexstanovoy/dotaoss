//! Auras, barriers & restoration stacking, talents, stats, modifier funnel,
//! applied modifiers, spawn modifiers, negative MR, min attack speed, and heal-amp stacking.

use dotaoss_core::{NeutralKind, hero_def, rules};
use dotaoss_proto::{
    AbilityId, AbilitySlot, ControlKind, CreepSide, CreepTier, DamageKind, EffectId, Fixed, HeroId,
    ItemId, ModifierSpec, Order, RejectReason, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SpawnCategory, SpawnModifier,
    SpawnSelector, TestServer, arena_east, arena_offset, offset,
};

#[test]
fn fountain_aura_mends_allies_over_20s_lingers_and_melts_enemies() {
    let (mut s, [rad, dire]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    let rad_fnt = s.fountain_pos(Team::Radiant);
    s.hero(rad).at(offset(rad_fnt, 150, 150)).level(10);
    s.hero(dire).at(ARENA_EAST);

    // 5%/s takes ~18s, not 1s.
    s.wait_for_effect(rad, EffectId::FOUNTAIN, 1.s());
    s.hero(rad).set_pools(10, 10);
    let (hp_start, max_hp) = (s.view(rad).hp, s.view(rad).max_hp);
    s.advance(1.s());
    assert!(s.view(rad).hp > hp_start && s.view(rad).hp < max_hp / 2);
    s.advance(19.s());
    assert_eq!(s.view(rad).hp, max_hp);

    // Invulnerable hero still receives fountain aura.
    s.hero(rad).invulnerable(true);
    s.advance(500.ms());
    s.expect_effect(rad, EffectId::FOUNTAIN);
    s.hero(rad).invulnerable(false);

    // Allied creep & courier receive fountain aura; combat Ward does NOT.
    let creep = s.spawn_demo_melee_creep(rad, Team::Radiant, offset(rad_fnt, 180, 120));
    let courier = s.courier_unit(rad);
    s.unit(courier).at(offset(rad_fnt, 120, 180));
    let veno = s.spawn_created_hero(rad, HeroId::VENOMANCER, false, offset(rad_fnt, 200, 100));
    s.unit(veno)
        .level(6)
        .learn(AbilityId::PLAGUE_WARD, 1)
        .cast_on(AbilityId::PLAGUE_WARD, offset(rad_fnt, 240, 140))
        .until_cast();
    s.advance(600.ms());
    s.expect_effect(creep, EffectId::FOUNTAIN);
    s.expect_effect(courier, EffectId::FOUNTAIN);
    let ward = s.require_unit(rad, |u| u.kind == UnitKind::WardCombat);
    s.expect_no_effect(ward, EffectId::FOUNTAIN);

    // Stepping out keeps fountain linger for ~3s, then drops it.
    s.hero(rad).at(ARENA_WEST);
    s.advance(1.5.s());
    s.expect_effect(rad, EffectId::FOUNTAIN);
    s.wait_for_effect_end(rad, EffectId::FOUNTAIN, 3.s());

    // Enemy hero outside fountain takes 0 damage; stepping inside melts it.
    s.measure(dire, |s| s.advance(1.s()))
        .damaged(dire)
        .assert_none();
    let dmg_in = s
        .measure(dire, |s| {
            s.hero(dire).at(offset(rad_fnt, 200, 200));
            s.wait_for_damage_on(dire, dire, 1.5.s());
        })
        .damaged(dire)
        .total();
    assert!(dmg_in > 0);
}

#[test]
fn tower_protection_aura_tiers_bound_radius_enemy_exclusion_and_banish() {
    let (mut s, [rad, ally, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(6),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(150)
            .level(6)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::PUDGE).east(500).level(6),
    ])
    .build();

    let base_arm = s.view(rad).armor;
    let rad_t1_pos = s.unit_view(s.tower(rad, Team::Radiant, 1, 1)).pos;
    let rad_t2_pos = s.unit_view(s.tower(rad, Team::Radiant, 1, 2)).pos;

    // 900u + hero bound radius gets +3 near T1; enemy never gets it.
    s.hero(rad).at(offset(rad_t1_pos, 0, 910));
    s.hero(dire).at(offset(rad_t1_pos, 200, 0));
    s.advance(1.s());
    s.expect_effect(rad, EffectId::GUARDED);
    assert_eq!(s.view(rad).armor - base_arm, Fixed::from_int(3));
    s.expect_no_effect(dire, EffectId::GUARDED);

    // Banished hero loses Tower Protection.
    s.hero(ally)
        .at(offset(rad_t1_pos, 0, 700))
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, rad)
        .until_cast();
    s.advance(700.ms());
    s.expect_no_effect(rad, EffectId::GUARDED);
    s.wait_for_status_end(rad, StatusFlags::OUT_OF_GAME, 4.5.s());

    // T2 grants +5 armor.
    s.hero(rad).at(offset(rad_t2_pos, 200, 0));
    s.advance(1.s());
    assert_eq!(s.view(rad).armor - base_arm, Fixed::from_int(5));
}

#[test]
fn buckler_vladmir_assault_headdress_pipe_and_flagbearer_auras() {
    let (mut s, [rad, ally, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(6),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).east(120).level(6),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(6)
            .item("item_nullifier"),
    ])
    .build();

    // Buckler armor suppressed by Vladmir's (+1 in 7.42a); Assault (+5) adds on top (+6, not +7).
    let ally_arm0 = s.view(ally).armor;
    s.hero(rad).item("item_buckler");
    s.advance(500.ms());
    assert!(s.view(ally).armor > ally_arm0);
    s.hero(rad).item("item_vladmir");
    s.advance(500.ms());
    assert_eq!(s.view(ally).armor - ally_arm0, Fixed::from_int(1));
    s.hero(rad).item("item_assault");
    s.advance(500.ms());
    assert_eq!(s.view(ally).armor - ally_arm0, Fixed::from_int(6));

    // Headdress heals allied hero but skips ordinary lane creeps.
    let lane_creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_offset(120, 120));
    let (creep_regen0, ally_regen0) = (s.unit_view(lane_creep).hp_regen, s.view(ally).hp_regen);
    s.hero(rad).item("item_headdress");
    s.advance(500.ms());
    assert!(s.view(ally).hp_regen > ally_regen0);
    assert_eq!(s.unit_view(lane_creep).hp_regen, creep_regen0);

    // Pipe active magic barrier blocks magic damage until enemy Nullifier dispels it.
    s.hero(rad)
        .item("item_pipe")
        .refresh_hero(true, true)
        .use_item("item_pipe")
        .until_cast();
    let hp0 = s.view(ally).hp;
    s.hero(dire).damage_on(ally, 200, DamageKind::Magical);
    assert_eq!(s.view(ally).hp, hp0);
    s.hero(dire).use_item_on("item_nullifier", ally).until_hit();
    s.advance(200.ms());
    let hp_after_dispel = s.view(ally).hp;
    s.hero(dire).damage_on(ally, 200, DamageKind::Magical);
    assert!(s.view(ally).hp < hp_after_dispel);

    // Flagbearer Inspiration gives magic resist to nearby allied creeps only, not heroes.
    s.set_game_time(1200);
    let _fb = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepFlagbearer,
        CreepTier::Normal,
        arena_offset(0, 400),
    );
    let ally_creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_offset(120, 400));
    s.advance(500.ms());
    assert!(s.unit_view(ally_creep).magic_resist > Fixed::ZERO);
    s.expect_no_effect(ally, EffectId::INSPIRED);
}

#[test]
fn banished_hero_emits_auras_and_harmful_aura_linger_ignores_status_resist() {
    let (mut s, [sf, od, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(7)
            .learn(AbilityId::PRESENCE, 4)
            .item("item_radiance"),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(-150)
            .level(6)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .build();

    s.set_status_resist(foe, 5_000, 30.s());
    s.wait_for_effect(foe, EffectId::ARMOR_BROKEN, 1.s());
    s.measure(sf, |s| {
        s.hero(od)
            .cast_on(AbilityId::ASTRAL_IMPRISONMENT, sf)
            .until_cast();
        s.advance(1.2.s());
    })
    .damaged(foe)
    .by_item("item_radiance")
    .assert_any();
    s.expect_effect(foe, EffectId::ARMOR_BROKEN);
    s.wait_for_status_end(sf, StatusFlags::OUT_OF_GAME, 4.5.s());

    // Presence aura lingers full ~0.5s regardless of 50%+ status resistance.
    s.hero(foe).at(arena_east(3000));
    s.advance(350.ms());
    s.expect_effect(foe, EffectId::ARMOR_BROKEN);
    s.wait_for_effect_end(foe, EffectId::ARMOR_BROKEN, 1.s());
}

#[test]
fn barriers_fifo_post_amp_hp_removal_bypass_buff_retention_and_lifesteal() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).items([
            "item_solar_crest",
            "item_glimmer_cape",
            "item_pipe",
            "item_soul_ring",
        ]),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(10)
            .item(ItemId::MORBID_MASK),
    ])
    .build();

    // 1. Solar Crest physical barrier absorbs attack -> Morbid Mask gains 0 lifesteal.
    s.hero(rad)
        .use_item_on("item_solar_crest", rad)
        .until_cast();
    s.hero(foe).set_pools(50, 100);
    let (rad_hp0, foe_hp0) = (s.view(rad).hp, s.view(foe).hp);
    s.hero(foe).attack(rad).until_hit().stop();
    assert_eq!(s.view(rad).hp, rad_hp0);
    assert!(s.view(foe).hp - foe_hp0 <= 10);

    // 2. Breaking Solar Crest barrier preserves its armor buff.
    let arm_with_crest = s.view(rad).armor;
    s.hero(foe).damage_on(rad, 900, DamageKind::Physical);
    assert!(s.view(rad).hp < rad_hp0);
    assert_eq!(s.view(rad).armor, arm_with_crest);

    // 3. Glimmer + Pipe magic barriers: Soul Ring HP removal & physical bypass; Glimmer buff stays on break.
    s.hero(rad).set_pools(100, 100);
    let hp_before_sr = s.view(rad).hp;
    s.hero(rad)
        .use_item_on(ItemId::GLIMMER_CAPE, rad)
        .until_cast()
        .use_item("item_pipe")
        .until_cast()
        .use_item("item_soul_ring")
        .until_cast();
    assert!(s.view(rad).hp <= hp_before_sr - 150);
    let hp_pre_phys = s.view(rad).hp;
    s.hero(foe).damage_on(rad, 200, DamageKind::Physical);
    assert!(s.view(rad).hp < hp_pre_phys);
    s.hero(foe)
        .damage_on(rad, 1000, DamageKind::Magical)
        .damage_on(rad, 1000, DamageKind::Magical);
    s.expect_effect(rad, EffectId(212));
}

#[test]
fn restoration_reductions_stack_multiplicatively_and_signed_add_with_sange() {
    let measure_mek = |with_frost: bool, with_sange: bool| -> i32 {
        let mut axe = Seat::rad(HeroId::AXE).level(20).item("item_mekansm");
        if with_sange {
            axe = axe.item(ItemId::SANGE);
        }
        let (mut s, [healer, enemy]) = TestServer::arena([
            axe,
            Seat::dire(HeroId::SHADOW_FIEND)
                .east(200)
                .item(ItemId::ORB_OF_FROST)
                .item("item_shivas_guard"),
        ])
        .facing_each_other()
        .build();
        s.wait_for_effect(healer, EffectId(117), 1.s());
        s.hero(healer).set_pools(40, 100);
        if with_frost {
            s.hero(enemy).attack(healer).until_hit().stop();
            s.wait_for_effect(healer, EffectId::FROST, 1.s());
        }
        let hp0 = s.view(healer).hp;
        s.hero(healer).use_item("item_mekansm").until_cast();
        s.view(healer).hp - hp0
    };
    let heal_shiva = measure_mek(false, false);
    let heal_shiva_frost = measure_mek(true, false);
    let heal_with_sange = measure_mek(true, true);
    assert!(heal_shiva_frost < heal_shiva);
    assert!(heal_with_sange > heal_shiva_frost);
}

#[test]
fn talent_level_gates_free_points_attribute_bonus_privacy_and_level_27_unlock() {
    let (mut s, [sf, ally, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(9),
        Seat::rad(HeroId::SVEN).east(120),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .facing_each_other()
    .build();

    s.hero(sf)
        .try_order(Order::LearnTalent {
            talent: TalentSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // Level 10: talents cost 0 skill points; visible enemies see learned talents without
    // private learnability flags; sibling locked until 27.
    s.hero(sf).level(10).talent(TalentSlot::of::<0>());
    assert!(s.view_of(sf).has_talent(sf, TalentSlot::of::<0>()));
    assert!(s.view_of(ally).has_talent(sf, TalentSlot::of::<0>()));
    assert!(s.view_of(dire).has_talent(sf, TalentSlot::of::<0>()));
    let sf_slot = s.view_of(sf).seat_player(sf).expect("sf seat").slot;
    let dire_sf_talents = s
        .view_of(dire)
        .as_view()
        .talents
        .iter()
        .find(|row| row.slot == sf_slot)
        .copied()
        .expect("visible enemy sees SF's learned talents");
    assert_eq!(dire_sf_talents.may_learn, None);
    assert_eq!(dire_sf_talents.may_learn_attribute_bonus, None);
    s.hero(sf)
        .try_order(Order::LearnTalent {
            talent: TalentSlot::of::<1>(),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // Learning a talent mid-cast-point does not cancel the cast.
    s.hero(sf).level(15).learn(AbilityId::RAZE_NEAR, 1);
    let mark = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR);
    s.advance(100.ms());
    assert!(s.view(sf).is_casting());
    s.hero(sf).talent(TalentSlot::of::<2>());
    assert!(s.view(sf).is_casting());
    s.wait_until(1.s(), "Shadowraze finishes after mid-cast talent", |s| {
        s.events_for(sf)
            .since(mark)
            .casts()
            .ability(AbilityId::RAZE_NEAR)
            .any()
    });

    // Attribute bonus (+2 all stats = +40 HP at 20 HP/STR); L27 unlocks sibling; visible to allies
    // while dead and withheld from enemies once fallen.
    let hp_pre = s.view(sf).max_hp;
    s.hero(sf).level_attribute();
    assert_eq!(s.view(sf).max_hp, hp_pre + 40);
    s.hero(sf).level(27).talent(TalentSlot::of::<1>());
    assert!(s.view_of(sf).has_talent(sf, TalentSlot::of::<1>()));
    s.hero(sf).suicide();
    assert!(s.view_of(ally).has_talent(sf, TalentSlot::of::<0>()));
    assert!(!s.view_of(dire).has_talent(sf, TalentSlot::of::<0>()));
}

/// The bonus ranks `seat`'s hero has, and whether a point of its own could buy one more.
fn attribute_bonus(s: &TestServer, seat: SeatHandle) -> (u8, bool) {
    let view = s.view_of(seat);
    let slot = view.seat_player(seat).expect("own seat").slot;
    view.as_view()
        .talents
        .iter()
        .find(|row| row.slot == slot)
        .map(|row| {
            let open = row.may_learn_attribute_bonus == Some(true);
            (row.attribute_bonus, open)
        })
        .expect("own talents")
}

/// Raises `seat`'s hero to `level` by experience, as a match does.
fn earn_level(s: &mut TestServer, seat: SeatHandle, level: u8) {
    let threshold = |level: u8| rules::XP_THRESHOLDS[usize::from(level) - 1];
    let from = threshold(s.view(seat).level);
    s.hero(seat)
        .experience(u32::try_from(threshold(level) - from).expect("a level above"));
    assert_eq!(s.view(seat).level, level);
}

/// The point of hero levels 15 to 17 and 19 to 22 goes into the Attribute Bonus by itself, even
/// with abilities left to learn. In matches of real players each of those levels brings a rank, on
/// top of any bought before, until all seven are there, and unspent points gather from 23 on.
#[test]
fn levels_earned_past_fourteen_put_their_points_into_the_attribute_bonus() {
    let (mut s, [sven, twin, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(14)
            .learn(AbilityId::STORM_BOLT, 4)
            .learn(AbilityId::GODS_STRENGTH, 2),
        Seat::rad(HeroId::SVEN).offset(0, 300).level(22),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    assert_eq!(attribute_bonus(&s, sven), (0, true));
    for (level, ranks) in [
        (15, 1),
        (16, 2),
        (17, 3),
        (18, 3),
        (19, 4),
        (20, 5),
        (21, 6),
        (22, 7),
    ] {
        earn_level(&mut s, sven, level);
        assert_eq!(attribute_bonus(&s, sven).0, ranks, "level {level}");
    }
    let gained = rules::ATTRIBUTE_BONUS_POINTS * 7;
    let (earned, bare) = (s.view(sven).attributes, s.view(twin).attributes);
    assert_eq!(attribute_bonus(&s, twin).0, 0);
    assert_eq!(earned.strength.to_int() - bare.strength.to_int(), gained);
    assert_eq!(earned.agility.to_int() - bare.agility.to_int(), gained);

    // The eight points left over at 14 and the one of level 18 are still the player's to spend.
    s.hero(sven).order(Order::Learn {
        slot: AbilitySlot::of::<2>(),
    });
    earn_level(&mut s, sven, 23);
    assert_eq!(attribute_bonus(&s, sven).0, 7);
}

/// Experience enough for many levels at once brings the rank of each level it passes, and leaves
/// the point of level 18 to the player.
#[test]
fn levels_earned_at_once_bring_every_attribute_rank_they_pass() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(14),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    spend_points(&mut s, sven, AbilityId::STORM_BOLT, 4);
    spend_points(&mut s, sven, AbilityId::GREAT_CLEAVE, 4);
    spend_points(&mut s, sven, AbilityId::WARCRY, 4);
    spend_points(&mut s, sven, AbilityId::GODS_STRENGTH, 2);
    assert_eq!(attribute_bonus(&s, sven), (0, false), "no point is left");
    earn_level(&mut s, sven, 22);
    assert_eq!(attribute_bonus(&s, sven), (7, false));
    spend_points(&mut s, sven, AbilityId::GODS_STRENGTH, 1);
}

/// Ranks bought early count towards the seven: once those are there, the points of the levels
/// left stay the player's.
#[test]
fn levels_earned_past_a_full_attribute_bonus_keep_their_points() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(14),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    spend_points(&mut s, sven, AbilityId::STORM_BOLT, 4);
    spend_points(&mut s, sven, AbilityId::GREAT_CLEAVE, 4);
    spend_points(&mut s, sven, AbilityId::WARCRY, 1);
    spend_points(&mut s, sven, AbilityId::GODS_STRENGTH, 2);
    for _ in 0..3 {
        s.hero(sven).level_attribute();
    }
    assert_eq!(attribute_bonus(&s, sven), (3, false), "no point is left");
    for (level, ranks) in (15..=22).zip([4, 5, 6, 6, 7, 7, 7, 7]) {
        earn_level(&mut s, sven, level);
        assert_eq!(attribute_bonus(&s, sven).0, ranks, "level {level}");
    }
    // The points of 18, 20, 21, and 22.
    spend_points(&mut s, sven, AbilityId::WARCRY, 3);
    spend_points(&mut s, sven, AbilityId::GODS_STRENGTH, 1);
}

/// Puts `points` of the hero's own into `ability`, one rank each.
#[track_caller]
fn spend_points(s: &mut TestServer, seat: SeatHandle, ability: AbilityId, points: u8) {
    for rank in 1..=points {
        let slot = s.view(seat).ability_slot(ability);
        let (_, outcome) = s.hero(seat).try_order_with_parity(Order::Learn { slot });
        assert!(outcome.is_accepted(), "point {rank} into {ability:?}");
    }
}

/// Invoker has no Attribute Bonus: every level's point stays his to put into an orb.
#[test]
fn levels_earned_past_fourteen_leave_invoker_his_points() {
    let (mut s, [invoker, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(14)
            .learn(AbilityId::QUAS, 7),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    for level in 15..=22 {
        earn_level(&mut s, invoker, level);
        assert_eq!(attribute_bonus(&s, invoker), (0, false), "level {level}");
    }
}

#[test]
fn shadow_fiend_742a_talent_tree_effects() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(30).skills(&[
            (AbilityId::RAZE_NEAR, 4),
            (AbilityId::FEAST_OF_SOULS, 4),
            (AbilityId::PRESENCE, 4),
            (AbilityId::REQUIEM, 3),
        ]),
        Seat::dire(HeroId::PUDGE).east(200).level(10),
    ])
    .build();

    // 1. Presence talent cuts extra armor & magic resist.
    s.wait_for_effect(foe, EffectId::ARMOR_BROKEN, 1.s());
    let (arm0, mr0) = (s.view(foe).armor, s.view(foe).magic_resist);
    s.hero(sf).talent("special_bonus_unique_nevermore_3");
    s.advance(200.ms());
    assert!(s.view(foe).armor < arm0 && s.view(foe).magic_resist < mr0);

    // 2. Raze-procs-attack talent lands physical attack on Shadowraze.
    s.measure(sf, |s| {
        s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
        s.advance(150.ms());
    })
    .damaged(foe)
    .kind(DamageKind::Physical)
    .assert_none();

    s.hero(sf)
        .talent("special_bonus_unique_nevermore_7")
        .talent("special_bonus_unique_nevermore_raze_procsattacks")
        .refresh_hero(true, true);
    s.measure(sf, |s| {
        s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
        s.advance(400.ms());
    })
    .damaged(foe)
    .kind(DamageKind::Physical)
    .assert_any();

    // 3. Feast of Souls heal-per-soul + cast-speed talent.
    s.hero(sf)
        .talent("special_bonus_unique_nevermore_frenzy_heal_per_soul")
        .talent("special_bonus_unique_nevermore_frenzy_castspeed")
        .refresh_hero(true, true);
    for i in 0..6 {
        let _ = s.spawn_demo_melee_creep(
            sf,
            Team::Dire,
            arena_offset(180 + (i % 3) * 20, ((i / 3) - 1) * 25),
        );
    }
    s.hero(sf).face_toward(arena_east(200));
    for _ in 0..3 {
        s.hero(sf)
            .refresh_hero(true, true)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast();
    }
    s.hero(sf)
        .refresh_hero(true, true)
        .set_pools(40, 100)
        .cast(AbilityId::FEAST_OF_SOULS)
        .until_cast();
    let t0 = s.game_time();
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    assert!(s.game_time() - t0 < 480.ms(), "Feast shortens cast point");
    let hp_pre_end = s.view(sf).hp;
    s.advance(8.5.s());
    assert!(s.view(sf).hp >= hp_pre_end + 80);
}

#[test]
fn hero_stats_attributes_regen_courier_items_and_slow_haste_bounds() {
    let (mut s, [sf, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .facing_each_other()
    .build();

    let (v1_ms, v1_min_dmg, base_mr) = (
        s.view(sf).move_speed,
        s.view(sf).attack_damage_min,
        s.view(sf).magic_resist,
    );
    assert_eq!(s.view(sf).max_hp, 580);
    assert_eq!(s.view(sf).max_mana, 267);
    assert_eq!(v1_ms, Fixed::from_int(305));

    // Iron Branch, Blades of Attack, Butterfly, SnY stat projections.
    s.hero(sf).item(ItemId::IRON_BRANCH);
    let v_branch_dmg = s.view(sf).attack_damage;
    assert!(s.view(sf).attack_damage_min > v1_min_dmg);
    assert!(s.view(sf).magic_resist > base_mr);
    s.hero(sf)
        .item("item_blades_of_attack")
        .item(ItemId::BUTTERFLY)
        .item(ItemId::SANGE_AND_YASHA);
    assert!(s.view(sf).attack_damage > v_branch_dmg);
    assert!(s.view(sf).evasion > Fixed::ZERO && s.view(sf).status_resist > Fixed::ZERO);

    // Courier carrying stat item gains zero hero stat bonuses.
    let courier = s.courier_unit(sf);
    let (c_hp0, c_ms0) = (s.unit_view(courier).max_hp, s.unit_view(courier).move_speed);
    let rad_fnt = s.fountain_pos(Team::Radiant);
    s.unit(courier).at(rad_fnt);
    s.hero(sf).set_gold(5000);
    s.unit(courier).buy("item_ogre_axe");
    assert_eq!(
        (s.unit_view(courier).max_hp, s.unit_view(courier).move_speed),
        (c_hp0, c_ms0)
    );

    // ModifierSpec MIN_SCALE / MAX_SCALE vs regular items capped at 550 MS.
    s.hero(sf).apply_modifier(
        sf,
        ModifierSpec {
            move_speed: ModifierSpec::MIN_SCALE,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    assert!(s.view(sf).move_speed > Fixed::from_int(50) && s.view(sf).move_speed < v1_ms);
    s.hero(sf).apply_modifier(
        sf,
        ModifierSpec {
            move_speed: ModifierSpec::MAX_SCALE,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    assert!(s.view(sf).move_speed > Fixed::from_int(550));
    s.hero(sf).clear_modifiers(sf);
    for key in [
        "item_travel_boots_2",
        "item_wind_waker",
        "item_yasha",
        "item_wind_lace",
    ] {
        s.hero(sf).item(key);
    }
    assert!(s.view(sf).move_speed <= Fixed::from_int(550) && s.view(sf).move_speed > v1_ms);

    // Level 30 and HP regeneration up to max_hp.
    s.hero(sf).level(30);
    assert!(s.view(sf).max_hp > 1800 && s.view(sf).level == 30);
    s.hero(sf).set_pools(90, 90);
    let hp_damaged = s.view(sf).hp;
    s.advance(3.s());
    assert!(s.view(sf).hp > hp_damaged && s.view(sf).hp <= s.view(sf).max_hp);
}

#[test]
fn creep_upgrades_super_mega_tiers_and_bounties_scale_with_match_clock() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .facing_each_other()
    .build();

    s.start_game();
    s.spawn_creeps();
    let find_dire_hp = |s: &TestServer, kind: UnitKind| {
        s.view_of(rad)
            .units()
            .find(|u| u.team == Team::Dire && u.kind == kind)
            .map(|u| u.max_hp)
    };
    let early_hp = find_dire_hp(&s, UnitKind::CreepMelee).expect("early melee creep");
    s.kill_creeps(CreepSide::Dire);

    s.set_game_time(905);
    s.spawn_creeps();
    let late_melee_hp = find_dire_hp(&s, UnitKind::CreepMelee).expect("15m melee creep");
    let late_fb_hp = find_dire_hp(&s, UnitKind::CreepFlagbearer);
    let super_melee = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Super,
        arena_east(250),
    );
    let mega_melee = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Mega,
        arena_east(300),
    );
    assert!(late_melee_hp > early_hp);
    if let Some(fb_hp) = late_fb_hp {
        assert_eq!(fb_hp, late_melee_hp);
    }
    assert!(s.unit_view(super_melee).max_hp > late_melee_hp);
    assert!(s.unit_view(mega_melee).max_hp > s.unit_view(super_melee).max_hp);
}

#[test]
fn soul_ring_survives_enemy_dispel_and_deducts_temp_mana_on_expiry() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(25)
            .item("item_soul_ring")
            .pools(100, 30),
        Seat::dire(HeroId::PUDGE).east(300).item("item_nullifier"),
    ])
    .build();

    let mp0 = s.view(rad).mana;
    s.hero(rad).use_item("item_soul_ring").until_cast();
    let mp_after_sr = s.view(rad).mana;
    assert!(mp_after_sr >= mp0 + 165, "Soul Ring adds +170 temp mana");
    s.hero(dire).use_item_on("item_nullifier", rad).until_hit();
    s.advance(200.ms());
    s.expect_effect(rad, EffectId(192));
    s.wait_for_effect_end(rad, EffectId(192), 11.s());
    assert!(s.view(rad).mana < mp_after_sr - 100);
}

#[test]
fn shadow_strike_delivers_initial_hit_and_four_dot_ticks() {
    let (mut s, [qop, victim]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(7)
            .learn(AbilityId::SHADOW_STRIKE, 4),
        Seat::dire(HeroId::PUDGE).east(350).level(20),
    ])
    .build();
    let beats = s
        .measure(qop, |s| {
            s.hero(qop)
                .cast_on(AbilityId::SHADOW_STRIKE, victim)
                .until_hit();
            s.advance(16.5.s());
        })
        .damaged(victim)
        .by_ability(AbilityId::SHADOW_STRIKE)
        .count();
    assert_eq!(beats, 5, "7.42a Shadow Strike deals initial + 4 DoT ticks");
}

#[test]
fn spiked_carapace_stun_attaches_dormantly_through_brief_spell_immunity() {
    let (mut s, [nyx, lina]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(7)
            .learn(AbilityId::SPIKED_CARAPACE, 4),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(7)
            .learn(AbilityId::DRAGON_SLAVE, 1),
    ])
    .facing_each_other()
    .build();

    s.hero(nyx).cast(AbilityId::SPIKED_CARAPACE).until_cast();
    s.hero(lina)
        .spell_immune(1400.ms())
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(400.ms());
    s.expect_no_status(lina, StatusFlags::STUNNED);
    s.wait_for_status(lina, StatusFlags::STUNNED, 1.6.s());
}

#[test]
fn applied_modifier_scales_damage_resist_status_resist_costs_cooldowns_and_pools() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(AbilityId::RAZE_NEAR, 4)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(10)
            .item("item_nullifier"),
    ])
    .facing_each_other()
    .build();

    // 1. Nominal spec changes nothing and emits no wire effect.
    let (hp0, ms0, eff0) = (
        s.view(rad).max_hp,
        s.view(rad).move_speed,
        s.view(rad).effects.len(),
    );
    s.hero(rad)
        .apply_modifier(rad, ModifierSpec::NOMINAL, 5.s());
    assert_eq!(
        (
            s.view(rad).max_hp,
            s.view(rad).move_speed,
            s.view(rad).effects.len()
        ),
        (hp0, ms0, eff0)
    );

    // 2. 200% magic_damage, 50% mana_cost_rate, 50% cooldown_rate survive enemy Nullifier.
    let dagon_plain = s
        .hero(rad)
        .use_item_on(ItemId::DAGON, dire)
        .until_hit_on(dire)
        .damaged(dire)
        .by_item(ItemId::DAGON)
        .total();
    s.hero(rad).apply_modifier(
        rad,
        ModifierSpec {
            magic_damage: 20_000,
            cooldown_rate: 5_000,
            mana_cost_rate: 5_000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    s.hero(dire).use_item_on("item_nullifier", rad).until_hit();
    s.hero(rad).refresh_hero(true, true);
    let mp0 = s.view(rad).mana;
    let dagon_amped = s
        .hero(rad)
        .use_item_on(ItemId::DAGON, dire)
        .until_hit_on(dire)
        .damaged(dire)
        .by_item(ItemId::DAGON)
        .total();
    // Dagon 1 deals 400. Scale before mitigation, then round each packet up once.
    let kept = 10_000 - s.view(dire).magic_resist_bp();
    assert_eq!(dagon_plain, (400 * kept + 9999) / 10_000);
    assert_eq!(dagon_amped, (800 * kept + 9999) / 10_000);
    assert!(mp0 - s.view(rad).mana <= 80);
    assert!(s.view(rad).item_cooldown(ItemId::DAGON) < 20.s());

    // 3. 100% magic resist clamps at full immunity.
    s.hero(dire).apply_modifier(
        dire,
        ModifierSpec {
            magic_resist: ModifierSpec::MAX_RESIST,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let zero_dmg = s
        .measure(rad, |s| {
            s.hero(rad)
                .refresh_hero(true, true)
                .use_item_on(ItemId::DAGON, dire)
                .until_hit();
        })
        .damaged(dire)
        .by_item(ItemId::DAGON)
        .total();
    assert_eq!(zero_dmg, 0);
    s.hero(dire).clear_modifiers(dire);

    // 4. Max HP/mana scaling keeps full pools full, preserves partial fraction, never kills on shrink.
    s.hero(rad).clear_modifiers(rad).set_pools(100, 100);
    let max_hp0 = s.view(rad).max_hp;
    s.hero(rad).apply_modifier(
        rad,
        ModifierSpec {
            max_hp: 20_000,
            max_mana: 20_000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    assert_eq!(s.view(rad).hp, s.view(rad).max_hp);
    assert!(s.view(rad).max_hp >= max_hp0 + 180);
    s.hero(rad).set_pools(50, 50).clear_modifiers(rad);
    // Half the health is kept as the maximum shrinks back: half the new maximum, rounded.
    assert_eq!(s.view(rad).hp, s.view(rad).max_hp / 2);
    s.hero(rad).set_pools(1, 1).apply_modifier(
        rad,
        ModifierSpec {
            max_hp: ModifierSpec::MIN_SCALE,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    assert!(s.is_alive(rad) && s.view(rad).hp >= 1);

    // 5. 50% status resistance halves 2.0s stun to ~1.0s.
    s.set_status_resist(dire, 5_000, 10.s());
    let t0 = s.game_time();
    s.hero(rad).control(dire, ControlKind::Stun, 2.s());
    s.wait_for_status_end(dire, StatusFlags::STUNNED, 2.5.s());
    let dur = s.game_time() - t0;
    assert!((850.ms()..=1150.ms()).contains(&dur));
}

#[test]
fn spawn_modifiers_seed_selected_teams_kinds_waves_camps_structures_and_survive_respawn_and_clear()
{
    let double_hp = ModifierSpec {
        max_hp: 20_000,
        ..ModifierSpec::NOMINAL
    };
    let timed_speed = ModifierSpec {
        move_speed: 12_000,
        ..ModifierSpec::NOMINAL
    };

    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .fixed_respawn(1.s())
        .spawn_modifiers(vec![
            SpawnModifier::match_long(
                SpawnSelector::category(SpawnCategory::Hero).with_team(Team::Radiant),
                double_hp,
            ),
            SpawnModifier::timed(
                SpawnSelector::category(SpawnCategory::Hero).with_team(Team::Radiant),
                timed_speed,
                5.s(),
            ),
            SpawnModifier::match_long(
                SpawnSelector::kind(UnitKind::CreepMelee).with_team(Team::Radiant),
                double_hp,
            ),
            SpawnModifier::match_long(
                SpawnSelector::category(SpawnCategory::Structure).with_team(Team::Radiant),
                double_hp,
            ),
            SpawnModifier::match_long(
                SpawnSelector::category(SpawnCategory::NeutralCreep),
                double_hp,
            ),
        ])
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();

    assert!(s.view(rad).max_hp >= s.view(dire).max_hp + 180);
    assert!(s.view(rad).move_speed > s.view(dire).move_speed);

    // ClearModifiers cheat does not remove trusted spawn modifiers.
    s.hero(rad).clear_modifiers(rad);
    assert!(s.view(rad).max_hp >= s.view(dire).max_hp + 180);

    // Timed speed lifts after 5.0s, then restarts fresh on respawn with full HP.
    s.advance(5.5.s());
    assert_eq!(s.view(rad).move_speed, s.view(dire).move_speed);
    s.hero(rad).suicide();
    s.wait_for_respawn(rad, 3.s());
    assert_eq!(s.view(rad).hp, s.view(rad).max_hp);
    assert!(s.view(rad).max_hp >= s.view(dire).max_hp + 180);
    assert!(s.view(rad).move_speed > s.view(dire).move_speed);

    // Radiant tower got 2x max HP (3600 vs Dire T1 1800).
    let rad_t1 = s.tower(rad, Team::Radiant, 1, 1);
    let dire_t1 = s.tower(rad, Team::Dire, 1, 1);
    assert_eq!(s.unit_view(rad_t1).max_hp, s.unit_view(dire_t1).max_hp * 2);

    // Exact kind selector seeds Radiant Melee (1100) but not Radiant Ranged (300).
    s.create_creeps(rad, false, arena_offset(0, 300));
    let rad_melee = s.require_unit(rad, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::CreepMelee
    });
    let rad_ranged = s.require_unit(rad, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::CreepRanged
    });
    assert_eq!(s.unit_view(rad_melee).max_hp, 1100);
    assert_eq!(s.unit_view(rad_ranged).max_hp, 300);

    // Neutral camp fill seeds neutral creeps with 2x max HP.
    let (kobold, _) = s.spawn_camp_neutral(rad, NeutralKind::Kobold);
    assert!(s.full_view().unit(kobold.id()).unwrap().max_hp >= 400);
}

#[test]
fn negative_magic_resistance_is_not_clamped_at_minus_100_pct() {
    let (mut s, [et, pugna, sky, aa, sven]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .east(150)
            .level(7)
            .skills(&[
                (AbilityId::ANCESTRAL_SPIRIT, 1),
                (AbilityId::NATURAL_ORDER, 4),
            ])
            .refresh(),
        Seat::rad(HeroId::PUGNA)
            .level(7)
            .learn(AbilityId::DECREPIFY, 4)
            .refresh(),
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .east(-150)
            .level(7)
            .learn(AbilityId::ANCIENT_SEAL, 4)
            .refresh(),
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .offset(0, 150)
            .level(7)
            .learn(AbilityId::ICE_VORTEX, 4)
            .refresh(),
        Seat::dire(HeroId::SVEN).east(220),
    ])
    .build();
    let sven_pos = s.view(sven).pos;
    s.hero(et).cast_on(AbilityId::ANCESTRAL_SPIRIT, sven_pos);
    s.hero(pugna).cast_on(AbilityId::DECREPIFY, sven);
    s.hero(sky).cast_on(AbilityId::ANCIENT_SEAL, sven);
    s.hero(aa).cast_on(AbilityId::ICE_VORTEX, sven_pos);
    s.wait_until(2.s(), "Sven MR drops below -100%", |s| {
        s.view(sven).magic_resist < Fixed::from_int(-1)
    });
}

#[test]
fn minimum_attack_speed_floors_at_base_minus_80() {
    // Min AS = max(10, BaseAS + max(IAS, -80)) -> Lifestealer (BaseAS=120) floors at 40.
    assert_eq!(
        hero_def(HeroId::LIFE_STEALER).unwrap().unit.attack_speed,
        120
    );
    let (mut s, [ls, ench]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER),
        Seat::dire(HeroId::ENCHANTRESS)
            .east(120)
            .level(18)
            .learn(AbilityId::UNTOUCHABLE, 3)
            .item("item_shivas_guard"),
    ])
    .build();
    s.hero(ls).attack(ench);
    s.wait_until(
        1.5.s(),
        "Untouchable + Shiva floors Lifestealer at 40 AS",
        |s| s.view(ls).attack_speed == Fixed::from_int(40),
    );
}

#[test]
fn incoming_heal_amp_stacks_diminishingly_with_health_restoration() {
    let (mut s, [omni, axe, _lion]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(7)
            .learn(AbilityId::PURIFICATION, 4)
            .item("item_holy_locket"),
        Seat::rad(HeroId::AXE).east(150).item("item_sange"),
        Seat::dire(HeroId::LION).at(Vec2::from_ints(2000, 14000)),
    ])
    .passive()
    .build();

    // Wait for Holy Locket passive 10s charge generation.
    s.wait_until(12.s(), "Holy Locket gains at least 1 charge", |s| {
        s.view(omni).item_charges("item_holy_locket") >= 1
    });
    s.hero(axe).set_pools(20, 100);
    s.hero(omni)
        .use_item_on("item_holy_locket", axe)
        .until_effect(axe, EffectId::HOLY_LOCKET_BUFF);

    // 300 * 1.10 (Locket outgoing) = 330; diminishing 1 + (1 - 0.84*0.85) = 1.286 -> 424 HP (not 440).
    let healed = s
        .measure(omni, |s| {
            s.hero(omni)
                .cast_on(AbilityId::PURIFICATION, axe)
                .until_cast();
            s.advance(1.s());
        })
        .heals()
        .on(axe)
        .by(AbilityId::PURIFICATION)
        .total();
    assert_eq!(healed, 424);
}
