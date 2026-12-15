//! Black-box causal end-to-end tests for Doom (`npc_dota_hero_doom_bringer`, Dota 7.42a).

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason, StatusFlags,
    TalentSlot, Team,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset};

fn doom_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

#[test]
fn doom_bringer_l1_stats_and_innate_match_742_vpk() {
    let (mut s, [doom, foe]) = doom_duel(1, &[], HeroId::PUDGE, 150);
    let v = s.view(doom);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(24),
            Fixed::from_int(15),
            Fixed::from_int(15)
        )
    );
    assert_eq!(
        (v.max_hp, v.max_mana, v.move_speed, v.attack_range),
        (680, 255, Fixed::from_int(290), Fixed::from_int(175))
    );
    s.hero(doom).attack(foe).until_hit();
    s.expect_effect(foe, Ef::LVL_PAIN_DEBUFF);
}

#[test]
fn devour_consumes_neutral_steals_ability_respects_alt_cast_and_pays_bonus_gold() {
    let (mut s, [doom, _]) = doom_duel(
        7,
        &[
            (Ab::DEVOUR, 4),
            (Ab::SCORCHED_EARTH, 1),
            (Ab::INFERNAL_BLADE, 1),
            (Ab::DOOM, 1),
        ],
        HeroId::PUDGE,
        500,
    );
    s.start_game();

    let stomp = NeutralAbility::WarStomp.id();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
    assert!(s.try_unit_view(centaur).is_none());
    s.expect_effect(doom, Ef::DEVOUR);
    assert_eq!(s.view(doom).ability_level(stomp), Some(1));

    // Alt-cast keeps previously stolen War Stomp when devouring another neutral.
    s.hero(doom).toggle_auto(Ab::DEVOUR).refresh();
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(150));
    s.hero(doom).cast_on(Ab::DEVOUR, kobold).until_cast();
    assert!(s.view(doom).try_ability(stomp).is_some());

    // Stolen neutral abilities auto-level at 15:00 (-> 2) and 30:00 (-> 3).
    for (time_s, expected_lvl) in [(15 * 60 + 5, 2), (30 * 60 + 5, 3)] {
        s.set_game_time(time_s);
        s.wait_until(1.s(), "stolen neutral auto-levels", |s| {
            s.view(doom).ability_level(stomp) == Some(expected_lvl)
        });
    }

    // Bonus gold (+140 at L4) pays out when digestion completes (66s).
    let gold_before = s.player(doom).gold();
    s.wait_for_effect_end(doom, Ef::DEVOUR, 70.s());
    assert!(s.player(doom).gold() >= gold_before + 140);
}

#[test]
fn devour_shard_widens_and_amplifies_only_the_stolen_spell() {
    let measure = |with_shard: bool| -> (i32, i32) {
        // Foe at 240u: inside War Stomp (250u radius) and Scorched Earth (600u).
        let (mut s, [doom, foe]) = doom_duel(
            7,
            &[(Ab::DEVOUR, 4), (Ab::SCORCHED_EARTH, 4), (Ab::DOOM, 1)],
            HeroId::PUDGE,
            240,
        );
        if with_shard {
            s.hero(doom).shard();
        }
        let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_offset(0, 150));
        s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
        let log = s.measure(doom, |s| {
            s.hero(doom).cast(NeutralAbility::WarStomp.id()).until_hit();
            s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
            s.advance(1.2.s());
        });
        (
            log.damaged(foe)
                .by_ability(NeutralAbility::WarStomp.id())
                .total(),
            log.damaged(foe).by_ability(Ab::SCORCHED_EARTH).total(),
        )
    };
    let ((stomp_base, scorched_base), (stomp_shard, scorched_shard)) =
        (measure(false), measure(true));
    assert!(stomp_base > 0 && scorched_base > 0);
    // Shard amplifies stolen War Stomp by +40%, leaving Scorched Earth unchanged.
    assert!(stomp_shard * 100 >= stomp_base * 135 && stomp_shard * 100 <= stomp_base * 145);
    assert_eq!(scorched_shard, scorched_base);
}

#[test]
fn scorched_earth_buffs_speed_regen_and_damages_enemies_through_bkb() {
    let (mut s, [doom, foe]) = doom_duel(7, &[(Ab::SCORCHED_EARTH, 4)], HeroId::PUDGE, 300);
    s.hero(foe).level(10).spell_immune(6.s());
    let (ms_before, regen_before) = (s.view(doom).move_speed, s.view(doom).hp_regen);

    let mark = s.checkpoint();
    s.hero(doom)
        .cast(Ab::SCORCHED_EARTH)
        .until_effect(doom, Ef::SCORCHED_EARTH);
    assert_eq!(s.view(doom).move_speed, ms_before.mul_ratio(110, 100));
    assert!(s.view(doom).hp_regen > regen_before);
    s.wait_for_damage_on(doom, foe, 1.5.s());
    s.expect_damaged_by(doom, mark, foe, Ab::SCORCHED_EARTH);
}

#[test]
fn scorched_earth_pulses_every_second_after_cast_and_none_on_cast() {
    let (mut s, [doom, _]) = doom_duel(7, &[(Ab::SCORCHED_EARTH, 1)], HeroId::PUDGE, 2500);
    let creep = s.spawn_demo_melee_creep(doom, Team::Dire, arena_east(300));
    s.unit(creep).disarm_self(10.s());

    let log = s.measure(doom, |s| {
        s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
        s.advance(4.15.s());
    });
    let cast_time = log
        .casts()
        .ability(Ab::SCORCHED_EARTH)
        .first_time()
        .unwrap();
    let q = log.damaged_unit(creep.id()).by_ability(Ab::SCORCHED_EARTH);
    assert_eq!(q.amounts(), vec![20, 20, 20, 20]);
    for (idx, t) in q.times().into_iter().enumerate() {
        assert_eq!(
            dotaoss_scenarios::frames(t - cast_time),
            (idx as i32 + 1) * 30
        );
    }
}

#[test]
fn doom_burns_immediately_on_commit_then_every_second() {
    let (mut s, [doom, foe]) = doom_duel(12, &[(Ab::DOOM, 1)], HeroId::PUDGE, 300);
    s.hero(foe).level(18);

    let log = s.measure(doom, |s| {
        s.hero(doom).cast_on(Ab::DOOM, foe).until_cast();
        s.advance(3.2.s());
    });
    let cast_time = log.casts().ability(Ab::DOOM).first_time().unwrap();
    let q = log.damaged(foe).by_ability(Ab::DOOM);
    let amounts = q.amounts();
    assert!(amounts.len() == 4 && amounts.iter().all(|&a| a == amounts[0] && a > 0));
    for (idx, t) in q.times().into_iter().enumerate() {
        assert_eq!(dotaoss_scenarios::frames(t - cast_time), idx as i32 * 30);
    }
}

#[test]
fn infernal_blade_applies_ministun_and_max_hp_pct_magical_burn() {
    let (mut s, [doom, foe]) = doom_duel(7, &[(Ab::INFERNAL_BLADE, 4)], HeroId::PUDGE, 150);
    s.hero(foe).level(15);
    let hp_before = s.view(foe).hp;

    s.hero(doom)
        .cast_on(Ab::INFERNAL_BLADE, foe)
        .until_effect(foe, Ef::INFERNAL_BLADE_BURN);
    s.expect_status(foe, StatusFlags::STUNNED);
    s.hero(doom).stop();
    s.wait_effect_end(foe, Ef::INFERNAL_BLADE_BURN);
    assert!(hp_before - s.view(foe).hp > 250);
}

#[test]
fn doom_pierces_bkb_silences_prevents_healing_deals_pure_dot_and_scepter_self_aura() {
    let (mut s, [doom, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(25)
            .learn(Ab::DOOM, 3)
            .talent(TalentSlot(7)),
        Seat::dire(HeroId::PUDGE).level(18).east(300).pools(60, 100),
        Seat::dire(HeroId::SVEN).east(350).item("item_mekansm"),
    ])
    .build();
    s.hero(foe).spell_immune(10.s());
    let mark = s.checkpoint();

    s.hero(doom)
        .cast_on(Ab::DOOM, foe)
        .until_effect(foe, Ef::DOOM);
    s.expect_status(foe, StatusFlags::SILENCED);
    s.expect_status(foe, StatusFlags::MUTED);

    let hp_pre_heal = s.view(foe).hp;
    s.hero(ally).use_item("item_mekansm").until_cast();
    assert!(s.view(foe).hp <= hp_pre_heal, "Doom prevents healing");
    s.advance(2.2.s());
    assert!(s.ability_damage_since(doom, mark, Ab::DOOM, foe) >= 100);

    // Scepter self-cast creates Doom aura around Doom without silencing Doom himself.
    s.hero(doom).scepter().refresh();
    let creep = s.spawn_demo_melee_creep(doom, Team::Dire, arena_east(150));
    s.hero(doom)
        .cast_on(Ab::DOOM, doom)
        .until_effect(doom, Ef::DOOM_AURA_SELF);
    s.expect_no_status(doom, StatusFlags::SILENCED);
    s.wait_effect(creep, Ef::DOOM);
}

#[test]
fn infernal_blade_ministun_activates_when_debuff_immunity_ends() {
    let (mut s, [doom, foe]) = doom_duel(7, &[(Ab::INFERNAL_BLADE, 4)], HeroId::PUDGE, 150);
    s.hero(foe).spell_immune(0.65.s());
    s.hero(doom)
        .cast_on(Ab::INFERNAL_BLADE, foe)
        .until_effect(foe, Ef::STUNNED);
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    s.expect_no_status(foe, StatusFlags::STUNNED);
    s.wait_until(1.s(), "Infernal Blade stun activates after BKB", |s| {
        !s.view(foe).is_debuff_immune() && s.view(foe).is_stunned()
    });
}

#[test]
fn doom_orders_reject_allies_and_require_scepter_to_target_self() {
    let (mut s, [doom, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(18).learn(Ab::DOOM, 3),
        Seat::rad(HeroId::PUDGE).east(100),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .build();

    for target in [ally, doom] {
        s.hero(doom)
            .try_cast_on(Ab::DOOM, target)
            .expect_rejected(RejectReason::WrongTargetKind);
    }
    s.hero(doom).scepter();
    s.hero(doom)
        .try_cast_on(Ab::DOOM, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(doom).try_cast_on(Ab::DOOM, doom).expect_accepted();
}

#[test]
fn lvl_pain_bursts_after_two_and_a_half_seconds_and_boosts_damage_and_radius_at_level_six() {
    let simulate = |level: u8| -> (i32, bool) {
        let (mut s, [doom, foe, nearby]) = TestServer::arena([
            Seat::rad(HeroId::DOOM_BRINGER).level(12).learn(Ab::DOOM, 1),
            Seat::dire(HeroId::PUDGE).level(level).east(150).passive(),
            Seat::dire(HeroId::PUDGE)
                .level(10)
                .offset(150, 105)
                .passive(),
        ])
        .build();
        let nearby_hp0 = s.view(nearby).hp;
        let mark = s.checkpoint();
        s.hero(doom).attack(foe).until_hit().stop();
        s.expect_effect(foe, Ef::LVL_PAIN_DEBUFF);
        s.hero(doom).damage_on(foe, 100, DamageKind::Pure);
        s.wait_effect_end(foe, Ef::LVL_PAIN_DEBUFF);
        let burst = s.ability_damage_since(doom, mark, Ab::LVL_PAIN, foe);
        assert!(burst > 0);
        (burst, s.view(nearby).hp < nearby_hp0)
    };

    let ((base, base_splash), (boosted, boosted_splash)) = (simulate(5), simulate(6));
    assert!(boosted > base && !base_splash && boosted_splash);
}

#[test]
fn lvl_pain_respects_break_and_expires_after_its_caster_dies() {
    let (mut s, [doom, foe]) = doom_duel(1, &[], HeroId::PUDGE, 150);
    s.hero(doom).break_passives(1.s());
    s.expect_status(doom, StatusFlags::BROKEN);
    s.hero(doom).attack(foe).until_hit().stop();
    s.expect_no_effect(foe, Ef::LVL_PAIN_DEBUFF);

    s.wait_status_end(doom, StatusFlags::BROKEN);
    s.hero(doom).attack(foe).until_hit().stop();
    s.expect_effect(foe, Ef::LVL_PAIN_DEBUFF);

    // Debuff survives caster death and expires on its 2.5s timer.
    s.hero(foe).destroy(doom);
    s.wait_death(doom);
    s.expect_effect(foe, Ef::LVL_PAIN_DEBUFF);
    s.wait_effect_end(foe, Ef::LVL_PAIN_DEBUFF);
}

#[test]
fn devour_respects_neutral_creep_level_cap_and_helm_dominated_protection() {
    let (mut s, [doom, foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).learn(Ab::DEVOUR, 1),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_helm_of_the_dominator"),
    ])
    .build();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(180));

    // Rank-1 Devour (cap 4) refuses level-5 Centaur Conqueror.
    s.hero(doom)
        .try_cast_on(Ab::DEVOUR, centaur)
        .allow_rejected();
    s.advance(0.6.s());
    assert!(s.try_unit_view(centaur).is_some() && s.view(doom).ability_ready(Ab::DEVOUR));

    s.hero(foe)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast();
    s.wait_until(1.s(), "foe dominates kobold", |s| {
        s.unit_view(kobold).team == Team::Dire
    });
    s.hero(doom)
        .try_cast_on(Ab::DEVOUR, kobold)
        .allow_rejected();
    s.advance(0.6.s());
    assert!(s.try_unit_view(kobold).is_some() && s.view(doom).ability_ready(Ab::DEVOUR));
}

#[test]
fn devour_with_shard_still_enforces_ordinary_neutral_creep_level_cap() {
    let (mut s, [doom, _]) = doom_duel(1, &[(Ab::DEVOUR, 1)], HeroId::PUDGE, 500);
    s.hero(doom).shard();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(180));
    let dragon = s.spawn_demo_neutral_at(doom, NeutralKind::BlackDragon, arena_east(210));

    s.hero(doom)
        .try_cast_on(Ab::DEVOUR, centaur)
        .allow_rejected();
    s.advance(0.6.s());
    assert!(s.try_unit_view(centaur).is_some() && s.view(doom).ability_ready(Ab::DEVOUR));

    s.hero(doom).cast_on(Ab::DEVOUR, dragon).until_cast();
    assert!(s.try_unit_view(dragon).is_none());
    s.hero(doom)
        .refresh()
        .cast_on(Ab::DEVOUR, kobold)
        .until_cast();
    assert!(s.try_unit_view(kobold).is_none());
}

#[test]
fn an_infernal_blade_paid_from_soul_ring_mana_is_not_taken_again_when_the_grant_lapses() {
    let (mut s, [doom, foe]) = doom_duel(7, &[(Ab::INFERNAL_BLADE, 4)], HeroId::PUDGE, 150);
    s.hero(doom)
        .item("item_soul_ring")
        .set_pools(100, 30)
        .toggle_auto(Ab::INFERNAL_BLADE);
    s.hero(foe).level(15);

    // Rank-4 Infernal Blade costs 35 mana -> Soul Ring grant (170) has 135 unspent on lapse.
    s.hero(doom)
        .use_item("item_soul_ring")
        .until_effect(doom, Ef::SOUL_RING_BUFF)
        .attack(foe)
        .until_effect(foe, Ef::INFERNAL_BLADE_BURN)
        .stop();
    s.wait_until(11.s(), "Soul Ring nears expiry", |s| {
        s.view(doom)
            .effect_remaining(Ef::SOUL_RING_BUFF)
            .is_none_or(|rem| rem <= 70.ms())
    });
    let mana_before = s.view(doom).mana;
    s.wait_effect_end(doom, Ef::SOUL_RING_BUFF);
    let dropped = mana_before - s.view(doom).mana;
    assert_eq!(dropped, 170 - 35);
}

#[test]
fn a_doomed_hero_may_be_denied_strictly_below_a_quarter_of_its_health_while_doomed() {
    let (mut s, [doom, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .learn(Ab::DOOM, 1)
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .level(18)
            .east(300)
            .pools(24, 100)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(380),
    ])
    .build();

    let try_deny = |s: &mut TestServer| {
        s.measure(ally, |s| {
            s.hero(ally).attack(foe);
            s.advance(0.8.s());
        })
        .damaged(foe)
        .by_source_seat(ally)
        .total()
    };
    assert_eq!(try_deny(&mut s), 0, "without Doom, cannot deny 24% HP");
    s.hero(doom).cast_on(Ab::DOOM, foe).until_cast();
    s.hero(foe).set_pools(28, 100);
    assert_eq!(
        try_deny(&mut s),
        0,
        "above 25% HP while Doomed, cannot deny"
    );
    s.hero(foe).set_pools(24, 100);
    let res = s.hero(ally).attack(foe).until_hit_on(foe);
    assert!(res.damaged(foe).by_source_seat(ally).total() > 0);
}

#[test]
fn doom_lvl_pain_still_detonates_after_doom_dies() {
    let (mut s, [doom, axe]) = TestServer::arena_duel_at(HeroId::DOOM_BRINGER, HeroId::AXE, 90);
    s.hero(doom)
        .attack(axe)
        .until_effect(axe, Ef::LVL_PAIN_DEBUFF);
    let mark = s.checkpoint();
    s.hero(doom).suicide();
    s.wait_until(3.5.s(), "Lvl? Pain detonates after Doom dies", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(Ab::LVL_PAIN)
            .any()
    });
}

#[test]
fn doom_ultimate_applies_basic_dispel_on_cast() {
    let (mut s, [doom, lich]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(6).learn(Ab::DOOM, 1),
        Seat::dire(HeroId::LICH)
            .east(250)
            .learn(Ab::FROST_SHIELD, 1),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_effect(lich, Ef::LICH_FROST_SHIELD);
    s.hero(doom)
        .cast_on(Ab::DOOM, lich)
        .until_effect(lich, Ef::DOOM);
    s.expect_no_effect(lich, Ef::LICH_FROST_SHIELD);
}

#[test]
fn doom_blocks_healing_even_with_restoration_amplification() {
    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::SANGE_AND_YASHA)
            .item("item_mekansm")
            .pools(40, 100),
    ])
    .passive()
    .build();
    s.hero(doom)
        .cast_on(Ab::DOOM, axe)
        .until_effect(axe, Ef::DOOM);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(healed, 0);
}

/// Known Dota 7.42a bug: Doom fails to auto-level already-devoured neutral creep abilities at
/// 15:00 and 30:00 in Dota 7.42a. `DotaOSS` enforces the intended Patch 7.35 auto-level rule.
#[test]
fn dota_bug_doom_devoured_neutral_abilities_auto_level() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [doom, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-doom-devour-neutral-autolevel",
        "Doom already-devoured neutral abilities auto-level at 15:00/30:00 (Dota 7.42a fails to upgrade)",
    )
    .build();
    s.start_game();
    let stomp = NeutralAbility::WarStomp.id();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
    s.observe(doom).ability(stomp).level.assert_eq(1);

    for (time_s, expected_lvl) in [(15 * 60 + 5, 2u8), (30 * 60 + 5, 3u8)] {
        s.set_game_time(time_s);
        s.wait_until(1.s(), "stolen neutral auto-levels", |s| {
            s.view(doom).ability_level(stomp) == Some(expected_lvl)
        });
        s.observe(doom).ability(stomp).level.assert_eq(expected_lvl);
    }
}

/// Known Dota 7.42a bug: Scorched Earth lands no damage pulses on an enemy hero inside its
/// radius, although the stock ability data and the 7.42 patch notes give every rank nonzero
/// damage. `DotaOSS` enforces the intended rule: every enemy inside the radius takes the pulses.
#[test]
fn dota_bug_scorched_earth_damages_enemy_heroes_in_its_radius() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [doom, sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::SCORCHED_EARTH, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.advance(2.s());
    s.observe(doom)
        .ability(Ab::SCORCHED_EARTH)
        .cooldown
        .assert_gt(0.ms());

    s.observe_damage(sven)
        .by_ability(Ab::SCORCHED_EARTH)
        .expect_dota_bug(
            "dota-742a-scorched-earth-enemy-damage",
            "Scorched Earth must damage the enemy hero standing in its radius",
        )
        .assert_gt(0);
}
