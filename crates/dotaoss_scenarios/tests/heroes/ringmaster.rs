//! Ringmaster (`npc_dota_hero_ringmaster`) Dota 7.42 behavioral E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind, EffectId as Ef, HeroId, ItemId, Order, RejectReason,
    StatusFlags, Target,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, arena_east};

use dotaoss_scenarios::helpers::{
    HOME, RIVER, arena, dmg_by, fx, home_at, home_dx, passive_arena, pt, solo_mid_passive,
};

fn rm() -> Seat {
    Seat::rad(HeroId::RINGMASTER).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn ringmaster_l1_stats_and_bar_within_max_ability_slots() {
    let (s, [rm, _]) = arena([rm(), pudge(300)]);
    let v = s.view(rm);
    assert_eq!(
        (
            v.move_speed,
            v.attack_range,
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence,
        ),
        (fx(310), fx(575), fx(21), fx(11), fx(25))
    );
    assert_eq!(
        v.ability_bar(),
        vec![
            Ab::TAME_THE_BEASTS,
            Ab::ESCAPE_ACT,
            Ab::IMPALEMENT_ARTS,
            Ab::EMPTY_SOUVENIR,
            Ab::WHEEL_OF_WONDER,
        ]
    );
}

#[test]
fn tame_the_beasts_channel_scaling_early_crack_bkb_and_talents() {
    let (mut s, [rm, foe]) = passive_arena([
        rm().level(20).learn(Ab::TAME_THE_BEASTS, 4),
        pudge(250).level(20).item("item_black_king_bar"),
    ]);

    // Early crack via TAME_THE_BEASTS_CRACK deals less damage than full channel and fears enemy.
    let (hp_start, foe_pos) = (s.view(foe).hp, s.view(foe).pos);
    let _ = s.hero(rm).cast_on(Ab::TAME_THE_BEASTS, foe_pos);
    s.wait_until(1.s(), "channeling Tame the Beasts", |s| {
        s.view(rm).is_channeling() && s.view(rm).try_ability(Ab::TAME_THE_BEASTS_CRACK).is_some()
    });
    let _ = s.hero(rm).cast(Ab::TAME_THE_BEASTS_CRACK);
    s.wait_until(0.5.s(), "crack resolves and fears enemy", |s| {
        s.view(rm).try_ability(Ab::TAME_THE_BEASTS).is_some()
            && s.view(foe).has_effect(Ef::RINGMASTER_WHIP_FEAR)
    });
    let early_dmg = hp_start - s.view(foe).hp;
    assert!(early_dmg > 0);

    // Full channel with L15L Debuff Immunity + L20L Whip Damage talent deals much more.
    s.advance(2.s());
    s.hero(rm)
        .talent("special_bonus_unique_ringmaster_whip_debuff_immunity")
        .talent("special_bonus_unique_ringmaster_whip_damage")
        .refresh_hero(true, true);
    s.hero(foe).at(home_dx(250)).stop();
    let (pos2, hp2) = (s.view(foe).pos, s.view(foe).hp);
    let _ = s.hero(rm).cast_on(Ab::TAME_THE_BEASTS, pos2);
    s.wait_until(0.6.s(), "L15L debuff immunity during channel", |s| {
        s.view(rm).has_effect(Ef::RINGMASTER_WHIP_CHANNEL)
            && s.view(rm).has_status(StatusFlags::DEBUFF_IMMUNE)
    });
    s.wait_for_channel_end(rm, 2.s());
    s.advance(100.ms());
    assert!(hp2 - s.view(foe).hp > early_dmg);

    // 7.42 BKB: magical damage lands mitigated, while fear is suppressed.
    s.advance(2.5.s());
    s.hero(rm).refresh_hero(true, true);
    s.hero(foe)
        .at(home_dx(250))
        .stop()
        .use_item("item_black_king_bar")
        .until_cast();
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    let (hp_bkb, pos3) = (s.view(foe).hp, s.view(foe).pos);
    let _ = s.hero(rm).cast_on(Ab::TAME_THE_BEASTS, pos3);
    s.wait_until(0.6.s(), "channeling on BKB foe", |s| {
        s.view(rm).is_channeling()
    });
    s.wait_for_channel_end(rm, 2.s());
    s.advance(100.ms());
    assert!(s.view(foe).hp < hp_bkb);
    s.expect_no_status(foe, StatusFlags::FEARED);
}

#[test]
fn escape_act_untargetability_mr_leash_scepter_explosion_and_reset_release() {
    let (mut s, [rm, foe, ally]) = arena([
        rm().level(25)
            .skills(&[(Ab::ESCAPE_ACT, 4), (Ab::IMPALEMENT_ARTS, 4)])
            .scepter()
            .talent("special_bonus_unique_ringmaster_the_box_strong_dispel_and_flying")
            .no_auto_attack(),
        pudge(200).level(15).learn(Ab::DISMEMBER, 1),
        Seat::rad(HeroId::PUDGE)
            .at(home_dx(150))
            .level(15)
            .no_auto_attack(),
    ]);
    s.hero(rm)
        .try_cast_on(Ab::ESCAPE_ACT, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // L25L strong dispels stun, grants +80% MR, untargetability, NOT invulnerable.
    let base_mr = s.view(ally).magic_resist;
    s.hero(foe).stun(ally, 3.s());
    assert!(s.view(ally).is_stunned());
    s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, ally)
        .until_effect(ally, Ef::RINGMASTER_ESCAPE_ACT);
    assert!(!s.view(ally).is_stunned());
    s.expect_no_status(ally, StatusFlags::INVULNERABLE);
    let keep = 10000 - dotaoss_core::magic_resist_bp(base_mr);
    assert_eq!(s.view(ally).magic_resist_bp(), 10000 - keep * 20 / 100);
    s.hero(foe)
        .try_cast_on(Ab::DISMEMBER, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    let boxed_hp = s.view(ally).hp;
    s.hero(ally).damage(100, DamageKind::Pure);
    s.advance(50.ms());
    assert!(s.view(ally).hp < boxed_hp);

    // Popping box past leash radius triggers Scepter explosion damaging nearby enemy.
    let pop_pos = s.view(ally).pos + pt(600, 0);
    s.hero(foe).at(pop_pos + pt(100, 0));
    let foe_hp = s.view(foe).hp;
    s.hero(ally).at(pop_pos);
    s.advance(150.ms());
    s.expect_no_effect(ally, Ef::RINGMASTER_ESCAPE_ACT);
    assert!(s.view(foe).hp < foe_hp);

    // ResetHero releases a boxed ally immediately.
    s.hero(rm).refresh_hero(true, true);
    s.hero(ally).at(home_dx(140));
    s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, ally)
        .until_effect(ally, Ef::RINGMASTER_ESCAPE_ACT);
    s.hero(rm).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(ally, Ef::RINGMASTER_ESCAPE_ACT);
}

#[test]
fn impalement_arts_penetrate_talent_and_spotlight_shard_burns_illusions() {
    let (mut s, [rm, foe1, foe2]) = passive_arena([
        rm().level(15)
            .learn(Ab::IMPALEMENT_ARTS, 4)
            .talent("special_bonus_unique_ringmaster_dagger_penetrates")
            .shard(),
        pudge(300).level(15).item(ItemId::MANTA),
        pudge(500).level(15),
    ]);
    for seat in [rm, foe1, foe2] {
        s.hero(seat).root_self(15.s());
    }

    // L15R penetrating dagger hits both aligned enemies and applies bleed.
    let (hp1, hp2, aim) = (s.view(foe1).hp, s.view(foe2).hp, s.view(foe2).pos);
    s.hero(rm).cast_on(Ab::IMPALEMENT_ARTS, aim).until_cast();
    s.wait_until(1.5.s(), "penetrating dagger hits both foes", |s| {
        s.view(foe1).has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
            && s.view(foe2).has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
    });
    assert!(s.view(foe1).hp < hp1 && s.view(foe2).hp < hp2);

    // Shard Spotlight reveals and burns illusions.
    assert!(s.view(rm).try_ability(Ab::SPOTLIGHT).is_some());
    let ill = s.spawn_manta_illusions(foe1)[0];
    let (ill_pos, ill_hp0) = (s.unit_view(ill).pos, s.unit_view(ill).hp);
    s.hero(rm)
        .cast_on(Ab::SPOTLIGHT, ill_pos - pt(420, 150))
        .until_cast();
    s.wait_until(1.5.s(), "Spotlight debuffs and burns illusion", |s| {
        s.try_unit_view(ill)
            .is_some_and(|u| u.has_effect(Ef::RINGMASTER_SPOTLIGHT_DEBUFF) && u.hp < ill_hp0)
    });
}

#[test]
fn wheel_of_wonder_rolls_mesmerizes_and_explodes() {
    let (mut s, [rm, foe]) = passive_arena([
        rm().level(18).learn(Ab::WHEEL_OF_WONDER, 3),
        pudge(350).level(20),
    ]);
    let hp0 = s.view(foe).hp;
    let aim = s.view(foe).pos + pt(120, 0);
    s.hero(rm).cast_on(Ab::WHEEL_OF_WONDER, aim).until_cast();
    s.advance(5.5.s());
    assert!(s.view(foe).hp < hp0 - 350);
}

#[test]
fn wheel_of_wonder_skips_bkb_then_mesmerizes_after_expiry() {
    let (mut s, [rm, foe]) = passive_arena([
        rm().level(18).learn(Ab::WHEEL_OF_WONDER, 3),
        pudge(920).level(20).item("item_black_king_bar"),
    ]);
    let wheel_pos = home_dx(1200);
    s.hero(foe)
        .face_toward(wheel_pos)
        .use_item("item_black_king_bar")
        .until_cast();
    // Wait until ~1.5s left on 9s BKB, then cast Wheel so it arms under BKB and persists past BKB.
    s.advance(7.s());
    s.hero(rm)
        .cast_on(Ab::WHEEL_OF_WONDER, wheel_pos)
        .until_cast();
    s.advance(1.2.s());
    s.expect_status(foe, StatusFlags::DEBUFF_IMMUNE);
    s.expect_no_effect(foe, Ef::RINGMASTER_WHEEL_MESMERIZE);
    s.expect_no_effect(foe, Ef::RINGMASTER_WHEEL_SLOW);
    s.expect_no_status(foe, StatusFlags::TAUNTED);

    let before_x = s.view(foe).pos.x;
    s.wait_until(3.5.s(), "Wheel mesmerizes foe once BKB expires", |s| {
        s.view(foe).has_effect(Ef::RINGMASTER_WHEEL_MESMERIZE)
            && s.view(foe).has_status(StatusFlags::PHASED)
    });
    s.expect_no_status(foe, StatusFlags::TAUNTED);
    s.advance(500.ms());
    assert!(s.view(foe).pos.x > before_x);
}

#[test]
fn queued_wheel_of_wonder_keeps_identity_when_shard_opens_spotlight() {
    let (mut s, [rm, _]) = arena([rm().level(18).learn(Ab::WHEEL_OF_WONDER, 3), pudge(400)]);
    let wheel_slot = s
        .view(rm)
        .abilities
        .iter()
        .position(|a| a.id == Ab::WHEEL_OF_WONDER)
        .expect("Wheel slot") as u8;
    s.hero(rm).move_to(home_at(0, 120));
    s.hero(rm).order_queued(Order::Cast {
        slot: AbilitySlot(wheel_slot),
        target: Target::Pos(home_dx(700)),
    });
    assert!(!s.view(rm).queue.is_empty());
    s.hero(rm).shard();
    s.advance(50.ms());
    assert_eq!(
        s.view(rm).abilities[usize::from(wheel_slot)].id,
        Ab::SPOTLIGHT
    );
    s.wait_until(2.s(), "queued Wheel casts (not Spotlight)", |s| {
        s.view(rm).ability_cooldown_remaining(Ab::WHEEL_OF_WONDER) > 0.ms()
    });
    assert_eq!(s.view(rm).ability_cooldown_remaining(Ab::SPOTLIGHT), 0.ms());
}

#[test]
fn dark_carnival_souvenirs_on_enemy_death_and_reset_teardown() {
    let (mut s, [rm, foe]) = arena([
        rm().level(6).skills(&[
            (Ab::TAME_THE_BEASTS, 1),
            (Ab::ESCAPE_ACT, 1),
            (Ab::IMPALEMENT_ARTS, 1),
            (Ab::WHEEL_OF_WONDER, 1),
        ]),
        pudge(250).level(1),
    ]);
    assert_eq!(s.view(rm).abilities[3].id, Ab::EMPTY_SOUVENIR);
    s.hero(foe).suicide();
    s.advance(100.ms());
    s.expect_effect(rm, Ef::RINGMASTER_SOUVENIR_CHARGES);
    assert_ne!(s.view(rm).abilities[3].id, Ab::EMPTY_SOUVENIR);
    s.hero(rm).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(rm, Ef::RINGMASTER_SOUVENIR_CHARGES);
}

#[test]
fn ringmaster_l4_tame_the_beasts_full_channel_deals_500_base_damage() {
    let (mut s, [rm, axe]) = arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(7)
            .learn(Ab::TAME_THE_BEASTS, 4),
        Seat::dire(HeroId::AXE).east(260),
    ]);
    let dmg = dmg_by(&mut s, rm, axe, Ab::TAME_THE_BEASTS, |s| {
        s.hero(rm)
            .cast_on(Ab::TAME_THE_BEASTS, arena_east(260))
            .until_cast();
        s.advance(2.s());
    });
    assert!(dmg >= 360, "L4 full-channel Tame post-MR dmg={dmg}");
}

#[test]
fn ringmaster_scepter_escape_act_skips_daggers_when_impalement_arts_is_unlearned() {
    let (mut s, [rm, axe]) = passive_arena([
        Seat::rad(HeroId::RINGMASTER)
            .scepter()
            .learn(Ab::ESCAPE_ACT, 1),
        Seat::dire(HeroId::AXE).east(450),
    ]);
    s.hero(rm).at(ARENA_WEST).root_self(10.s());
    s.hero(axe).root_self(10.s());
    let hp0 = s.view(axe).hp;
    s.hero(rm).cast_on(Ab::ESCAPE_ACT, rm).until_cast();
    s.advance(5.s());
    assert_eq!(s.view(axe).hp, hp0);
    s.expect_no_effect(axe, Ef::RINGMASTER_IMPALEMENT_BLEED);
}

/// S11-12: Ringmaster Wheel of Wonder does not slow, mesmerize, or prematurely detonate on BKB.
#[test]
fn ringmaster_wheel_of_wonder_does_not_slow_or_mesmerize_debuff_immune_enemy() {
    let (origin, axe_spot, wheel_spot) = (pt(9000, 9000), pt(9920, 9000), pt(10200, 9000));
    let (mut s, [rm, axe]) = arena([
        Seat::rad(HeroId::RINGMASTER)
            .at(origin)
            .level(6)
            .learn(Ab::WHEEL_OF_WONDER, 1),
        Seat::dire(HeroId::AXE)
            .at(axe_spot)
            .item("item_black_king_bar"),
    ]);
    s.start_game();
    s.hold_and_disarm_all(&[rm, axe], 15.s());

    let base_ms = s.view(axe).move_speed;
    s.hero(axe)
        .face_toward(wheel_spot)
        .use_item("item_black_king_bar")
        .until_cast();
    s.expect_status(axe, StatusFlags::DEBUFF_IMMUNE);

    let mark = s.checkpoint();
    s.hero(rm).face_toward(wheel_spot);
    let cast_time = s.game_time();
    s.hero(rm)
        .cast_on(Ab::WHEEL_OF_WONDER, wheel_spot)
        .until_cast();

    // 0.2s cast point + 1.0s roll (1200u @ 1200 u/s) + full 4.0s trap = ~5.2s (not ~4.2s premature).
    s.wait_until(6.s(), "Wheel of Wonder detonates on Axe", |s| {
        if s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE) {
            assert!(s.view(axe).move_speed >= base_ms && !s.view(axe).is_taunted());
        }
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Ab::WHEEL_OF_WONDER)
            .amounts()
            .into_iter()
            .any(|amt| amt >= 40)
    });
    // One order frame, 0.2s cast point, 1s travel and 4s trap.
    assert_eq!(
        dotaoss_scenarios::frames(s.game_time() - cast_time),
        1 + 6 + 30 + 120
    );
}

/// H3-049 (M10): `ringmaster_the_box` (Escape Act) has `SpellDispellableType = SPELL_DISPELLABLE_YES`.
#[test]
fn ringmaster_the_box_is_removable_by_basic_enemy_dispel() {
    let (mut s, [rm, axe, oracle]) = solo_mid_passive(
        36,
        [
            Seat::rad(HeroId::RINGMASTER)
                .at(RIVER)
                .level(15)
                .max_abilities(),
            Seat::rad(HeroId::AXE).at(RIVER + pt(120, 0)).level(15),
            Seat::dire(HeroId::ORACLE)
                .at(RIVER + pt(300, 0))
                .level(15)
                .max_abilities(),
        ],
    );
    s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, axe)
        .until_effect(axe, Ef::RINGMASTER_ESCAPE_ACT);
    s.hero(oracle).cast_on(Ab::FORTUNES_END, rm).until_cast();
    s.hero(oracle).stop();
    s.wait_effect_end(axe, Ef::RINGMASTER_ESCAPE_ACT);
    s.expect_no_effect(axe, Ef::RINGMASTER_ESCAPE_ACT);
}

#[test]
fn ringmaster_wheel_mesmerize_sets_phased_not_taunted() {
    let origin = dotaoss_proto::Vec2::from_ints(11_500, 2_500);
    let wheel_pos = dotaoss_proto::Vec2::from_ints(12_250, 2_500);
    let axe_pos = dotaoss_proto::Vec2::from_ints(12_250, 2_720);
    let (mut s, [rm, axe]) = dotaoss_testkit::TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .at(origin)
            .level(18)
            .learn(Ab::WHEEL_OF_WONDER, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).at(axe_pos).level(15),
    ])
    .passive()
    .build();

    s.hero(axe).face_toward(wheel_pos);
    s.advance(0.2.s());
    s.hero(rm).cast_on(Ab::WHEEL_OF_WONDER, wheel_pos);
    s.advance(1.8.s());

    s.observe(axe).silenced.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).disarmed.assert_true();
    s.observe(axe).phased.assert_true();
    s.observe(axe).taunted.assert_false();
}

/// [Track 1 / Hunter #5 + Run #2 C0082] Ringmaster Tame the Beasts fear sets `phased`.
///
/// - Dota `7.42a`: feared victims have `phased == true` alongside `silenced`, `muted`, `disarmed`.
/// - `DotaOSS`: applies `ModFlags::FEARED` without `ModFlags::PHASED`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/ringmaster.rs:351`.
#[test]
fn dotaoss_bug_ringmaster_tame_the_beasts_fear_sets_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [rm, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_ringmaster"))
            .level(18)
            .learn(ab("ringmaster_tame_the_beasts"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe")).east(250).level(18),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(rm)
        .cast_on(ab("ringmaster_tame_the_beasts"), arena_east(250));
    s.advance(1.5.s());

    s.observe(axe).silenced.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).disarmed.assert_true();
    s.observe(axe).phased.assert_true();
}

/// [Track 1 / batch4 p4_25 NEW] Ringmaster Wheel of Wonder knocks enemies sideways (perpendicular), NOT forward along its path.
///
/// - Dota `7.42a`: when Wheel of Wonder rolls through an enemy at `(8150, 5000)` on its way to
///   `min_range = 700` (`(8700, 5000)`), it knocks the enemy perpendicularly aside to `(8150, 5100)`
///   (559u from the wheel -> outside its 500u radius, 0 damage, 315 MS).
/// - `DotaOSS`: `ringmaster.rs:1549` computes `facing_towards(w.pos, at)` (directly forward along +X),
///   pushing the enemy forward into `(8250, 5000)` (450u from wheel -> inside 500u radius, -135 HP, 157.5 MS).
/// - Root cause: `crates/dotaoss_server/src/game/systems/ringmaster.rs:1549`.
#[test]
fn dotaoss_bug_ringmaster_wheel_of_wonder_knocks_enemies_sideways_not_forward() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;
    use dotaoss_testkit::arena_offset;

    let (mut s, [rm, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_ringmaster"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("ringmaster_wheel"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(150)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    let hp0 = s.observe(axe).hp;
    s.hero(rm).cast_on(ab("ringmaster_wheel"), arena_east(150));
    s.advance(3.5.s());

    (hp0 - s.observe(axe).hp).assert_eq(0);
    s.observe(axe).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(axe).pos.assert_eq(arena_offset(150, 100));
}
