//! Causal, protocol-only E2E tests for Anti-Mage.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags,
    TalentSlot, Vec2,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, dist_units, offset};

use dotaoss_scenarios::helpers::{ab_dmg, ab_hits, duel, fx, pduel, vs_pudge};

fn am(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::ANTIMAGE, dx, lvl, skills)
}

fn stacked_resistance(bp: i32, pct: i32) -> i32 {
    10_000 - (10_000 - bp) * (100 - pct) / 100
}

#[test]
fn antimage_base_stats_innate_persecutor_and_stat_talents() {
    let (mut s, [a, foe]) = am(150, 1, &[]);
    let v = s.view(a);
    let bat = ((i64::from(v.attack_time.millis()) * i64::from(v.attack_speed) + 50) / 100) as i32;
    assert_eq!(
        (
            v.max_hp,
            v.max_mana,
            v.attack_damage_min,
            v.move_speed,
            v.attack_range,
            v.magic_resist_bp()
        ),
        (620, 219, 54, fx(315), fx(150), 2650)
    );
    assert_eq!(bat, 1400);

    // No slow >=60% mana; slows at 30% (basic dispellable); stronger at 0% & with L15R; Break suppresses.
    s.hero(foe).set_pools(100, 70);
    s.hero(a).attack(foe).until_hit().stop();
    s.expect_no_effect(foe, Ef::PERSECUTOR_SLOW);

    let ms0 = s.view(foe).move_speed;
    s.hero(foe)
        .item("item_soul_booster")
        .item(ItemId::LOTUS_ORB)
        .set_pools(100, 30);
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::PERSECUTOR_SLOW)
        .stop();
    let ms_half = s.view(foe).move_speed;
    assert!(ms_half < ms0);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.expect_no_effect(foe, Ef::PERSECUTOR_SLOW);

    s.hero(foe).set_pools(100, 0);
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::PERSECUTOR_SLOW)
        .stop();
    let ms_zero = s.view(foe).move_speed;
    assert!(ms_zero < ms_half);

    s.wait_effect_end(foe, Ef::PERSECUTOR_SLOW);
    s.hero(a).level(15).talent(TalentSlot(3));
    s.hero(foe).refresh().set_pools(100, 0);
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::PERSECUTOR_SLOW)
        .stop();
    assert!(s.view(foe).move_speed < ms_zero);

    s.wait_effect_end(foe, Ef::PERSECUTOR_SLOW);
    s.hero(foe).set_pools(100, 100);
    s.break_passives(a, 5.s());
    s.hero(foe).set_pools(100, 0);
    s.hero(a).attack(foe).until_hit();
    s.expect_no_effect(foe, Ef::PERSECUTOR_SLOW);
}

#[test]
fn antimage_mana_break_scepter_empowered_illusions_bkb_and_talent() {
    let (mut s, [a, foe, ab]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)]),
        Seat::dire(HeroId::PUDGE).east(150),
        Seat::dire(HeroId::ABADDON)
            .east(450)
            .learn(Ab::APHOTIC_SHIELD, 1),
    ])
    .build();
    let fmax = s.view(foe).max_mana;
    s.hero(a).attack(foe).until_hit().stop();
    // Mana Break burns 40 + 4.5%. One stop order regenerates more than 0.015, less than one.
    assert_eq!(fmax - s.view(foe).mana, 40 + fmax * 45 / 1000);

    // BKB blocks Mana Break & Persecutor.
    s.hero(foe).set_pools(100, 40).spell_immune(2.s());
    let mp_bkb = s.view(foe).mana;
    s.hero(a).attack(foe).until_hit().stop();
    assert!(s.view(foe).mana >= mp_bkb);
    s.expect_no_effect(foe, Ef::PERSECUTOR_SLOW);
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);

    // Scepter Empowered Mana Break: +20% max mana burn + undispellable mana lock (suppressed by BKB).
    s.hero(a).hold().talent(TalentSlot(0)).scepter();
    s.hero(foe).hold().refresh().item("item_arcane_boots");
    s.hero(ab).hold();
    s.hero(a)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(100))
        .until_effect(a, Ef::EMPOWERED_MANA_BREAK)
        .hold();
    s.hero(foe).set_pools(100, 100);
    let (fmax2, mp0) = (s.view(foe).max_mana, s.view(foe).mana);
    s.hero(a).attack(foe).until_hit().hold();
    s.expect_no_effect(a, Ef::EMPOWERED_MANA_BREAK);
    s.expect_effect(foe, Ef::EMPOWERED_MANA_BREAK_DEBUFF);
    // No regeneration during mana lock. Flooring remaining mana rounds the burn up.
    assert_eq!(mp0 - s.view(foe).mana, 40 + (fmax2 * 26 + 99) / 100);

    s.hero(ab).cast_on(Ab::APHOTIC_SHIELD, foe).until_cast();
    s.expect_effect(foe, Ef::EMPOWERED_MANA_BREAK_DEBUFF);
    assert_eq!(s.view(foe).mana_regen, Fixed::ZERO);
    let locked = s.view(foe).mana;
    s.hero(foe).use_item("item_arcane_boots").until_cast();
    assert_eq!(s.view(foe).mana, locked);
    s.hero(foe)
        .refresh_hero(true, false)
        .spell_immune(1.s())
        .use_item("item_arcane_boots")
        .until_cast();
    assert!(s.view(foe).mana > locked);

    // Manta illusion burns 25% of normal Scepter Mana Break.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    let ill = s.spawn_manta_illusions(a)[0];
    s.hero(a).at(arena_east(-2000));
    s.hero(foe).set_pools(100, 100);
    let mp_i = s.view(foe).mana;
    s.unit(ill).attack(foe).until_hit().stop();
    // 25% potency on the 6% burn. The one order of regen cannot cross the fractional remainder.
    assert_eq!(mp_i - s.view(foe).mana, (40 * 100 + fmax2 * 6 + 399) / 400);
}

#[test]
fn empowered_mana_break_on_a_two_thousand_mana_foe_deals_sixty_five_percent_of_the_burn() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)])
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items(["item_soul_booster"; 5])
            .refresh(),
    ])
    .build();
    let fmax = s.view(foe).max_mana;
    assert_eq!(fmax, 75 + 16 * 12 + 5 * 425);
    s.hero(a)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(100))
        .until_effect(a, Ef::EMPOWERED_MANA_BREAK);
    let (armor, m) = (s.view(foe).armor, s.checkpoint());
    s.hero(a).attack(foe).until_hit().stop();
    let dealt = ab_hits(&s, a, m, foe, Ab::MANA_BREAK)[0];
    let burn = fx(40) + fx(fmax).mul_ratio(260, 1000);
    assert_eq!(
        dealt,
        dotaoss_core::Damage::whole(burn.scale_pct(65).to_int())
            .mitigate(DamageKind::Physical, armor, 0)
            .ceil()
    );
}

#[test]
fn antimage_blink_clamp_disjoint_and_cast_range_talent() {
    let mid = Vec2::from_ints(8192, 8192);
    let (mut s, [a, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .at(mid)
            .level(20)
            .learn(Ab::ANTIMAGE_BLINK, 4)
            .held(),
        Seat::dire(HeroId::SVEN)
            .at(offset(mid, -600, -600))
            .learn(Ab::STORM_BOLT, 1)
            .held(),
    ])
    .build();
    let p0 = s.view(a).pos;
    s.hero(a)
        .cast_on(Ab::ANTIMAGE_BLINK, offset(p0, 50, 50))
        .until_cast();
    let p1 = s.view(a).pos;
    // Both diagonal components truncate in Q16.16, so the irrational projection falls short of 200.
    assert_eq!(dist_units(p0, p1), 200 - 1);

    // L4 max range clamp (1100u) + disjoints Storm Bolt; L20R +125 range (1225u).
    s.hero(a).refresh().hold();
    s.hero(sven)
        .at(offset(p1, -450, -450))
        .hold()
        .cast_on(Ab::STORM_BOLT, a)
        .until_launched();
    let hp0 = s.view(a).hp;
    s.hero(a)
        .cast_on(Ab::ANTIMAGE_BLINK, offset(p1, 2000, 2000))
        .until_cast();
    // Both diagonal components truncate in Q16.16, so the irrational projection falls short of 1100.
    assert_eq!(dist_units(p1, s.view(a).pos), 1100 - 1);
    s.wait_for_no_projectiles(a, 2.s());
    assert_eq!(s.view(a).hp, hp0);

    s.hero(a).at(mid).talent(TalentSlot(5)).refresh().hold();
    let p3 = s.view(a).pos;
    s.hero(a)
        .cast_on(Ab::ANTIMAGE_BLINK, offset(p3, 2000, 2000))
        .until_cast();
    // Both diagonal components truncate in Q16.16, so the irrational projection falls short of 1225.
    assert_eq!(dist_units(p3, s.view(a).pos), 1225 - 1);
}

#[test]
fn antimage_counterspell_passive_active_reflect_talents_and_shard_illusion() {
    let (mut s, [a, _, lion, pa]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(12)
            .learn(Ab::HEX, 4),
        Seat::dire(HeroId::PHANTOM_ASSASSIN)
            .east(300)
            .level(12)
            .learn(Ab::PHANTOM_STRIKE, 4),
    ])
    .build();
    let mr0 = s.view(a).magic_resist_bp();
    s.hero(a).level(25).max_abilities();
    let l4_mr = s.view(a).magic_resist_bp();
    assert!(l4_mr > mr0);

    s.hero(a).talent(TalentSlot(2));
    let tal_mr = s.view(a).magic_resist_bp();
    s.break_passives(a, 5.s());
    let brk_mr = s.view(a).magic_resist_bp();
    assert!(l4_mr == stacked_resistance(brk_mr, 35) && tal_mr == stacked_resistance(brk_mr, 45));
    s.wait_status_end(a, StatusFlags::BROKEN);

    // L10R (+25% reflected duration -> 4.0s Hex) + Shard + Linken's priority.
    s.hero(a)
        .talent(TalentSlot(1))
        .shard()
        .item(ItemId::LINKENS_SPHERE)
        .cast(Ab::COUNTERSPELL)
        .until_effect(a, Ef::COUNTERSPELL);
    s.hero(lion).cast_on(Ab::HEX, a).until_cast();
    s.expect_no_effect(a, Ef::LION_VOODOO);
    s.expect_effect(lion, Ef::LION_VOODOO);
    assert!(s.view(a).item_ready(ItemId::LINKENS_SPHERE));
    assert_eq!(s.view(lion).effect_duration(Ef::LION_VOODOO), Some(4.s()));

    let real_am = |s: &TestServer, v: SeatHandle| {
        let pos = s.view(a).pos;
        s.view_of(v)
            .units()
            .find(|u| u.hero == Some(HeroId::ANTIMAGE) && u.pos == pos)
            .unwrap()
            .id
    };
    s.hold_all(&[a, pa, lion]);
    let am_pa = real_am(&s, pa);
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, am_pa).until_cast();

    // Shard illusions capped at 8; ResetHero despawns them.
    s.hero(lion).items(&[ItemId::HEART; 3]).spell_immune(20.s());
    s.wait_effect_end(lion, Ef::LION_VOODOO);
    s.wtf(true);
    for _ in 0..12 {
        s.hero(lion).set_pools(100, 100);
        s.hero(a).cast(Ab::COUNTERSPELL);
        let am_l = real_am(&s, lion);
        s.hero(lion).cast_on(Ab::HEX, am_l).until_cast().refresh();
    }
    assert_eq!(s.illusions_of(a).len(), 8);
    s.hero(a).reset_hero();
    assert!(s.illusions_of(a).is_empty());
}

#[test]
fn mana_void_keeps_fractional_missing_mana_through_resistance() {
    let (mut s, [a, foe]) = am(150, 10, &[(Ab::MANA_BREAK, 4), (Ab::MANA_VOID, 1)]);
    let (mr_bp, max_mp) = (s.view(foe).magic_resist_bp(), s.view(foe).max_mana);
    s.hero(a).attack(foe).until_hit().stop();
    let loss = fx(max_mp - s.view(foe).mana).mul_ratio(10_000 - mr_bp, 10_000);
    let exp = (loss.raw + Fixed::ONE.raw - 1) / Fixed::ONE.raw;
    let dealt = s
        .hero(a)
        .cast_on(Ab::MANA_VOID, foe)
        .until_hit_on(foe)
        .amounts_on(foe)[0];
    assert_eq!(dealt, exp);
}

#[test]
fn antimage_mana_void_ministun_aoe_bkb_single_widening_linkens_lotus_and_talents() {
    let (mut s, [a, foe, nbr, wide, out]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(25)
            .max_abilities()
            .item("item_gungir")
            .talent(TalentSlot(4))
            .talent(TalentSlot(6)),
        Seat::dire(HeroId::PUDGE).east(400).pools(100, 0),
        Seat::dire(HeroId::PUDGE).offset(400, 400),
        Seat::dire(HeroId::SVEN).offset(400, 560),
        Seat::dire(HeroId::LION).offset(400, 620),
    ])
    .build();
    for u in [foe, nbr, wide, out] {
        s.hero(a).control(u, ControlKind::Root, 6.s());
    }
    s.hero(nbr).spell_immune(4.s());
    let (f0, n0, w0, o0) = (
        s.view(foe).hp,
        s.view(nbr).hp,
        s.view(wide).hp,
        s.view(out).hp,
    );
    s.hero(a).cast_on(Ab::MANA_VOID, foe).until_hit();
    s.expect_status(foe, StatusFlags::STUNNED);
    assert!(
        s.view(foe).hp < f0 - 150
            && s.view(nbr).hp < n0 - 30
            && s.view(wide).hp < w0 - 100
            && s.view(out).hp >= o0
    );
    let cd = s.view(a).ability_cooldown_remaining(Ab::MANA_VOID);
    assert!(cd >= 19.5.s() && cd <= 20.1.s());

    // Linken's blocks; Lotus reflects onto AM; ResetHero clears CD.
    s.hero(a).refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MANA_VOID, foe).until_cast();
    assert_eq!(ab_dmg(&s, a, m, foe, Ab::MANA_VOID), 0);

    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(a).refresh().set_pools(100, 40);
    s.hero(foe).refresh_hero(false, true);
    s.activate_lotus(foe);
    assert!(
        s.hero(a)
            .cast_on(Ab::MANA_VOID, foe)
            .until_hit_on(a)
            .damage_on(a)
            > 0
    );
    s.hero(a).reset_hero();
    assert_eq!(s.view(a).ability_cooldown_remaining(Ab::MANA_VOID), 0.s());
}

#[test]
fn antimage_empowered_mana_break_blocks_arcane_blink_mana_gain() {
    let (mut s, [a, lina]) = duel(HeroId::ANTIMAGE, HeroId::LINA, 250, 18, &[]);
    s.hero(a).max_abilities().scepter().refresh();
    s.hero(lina).item("item_arcane_blink");
    s.hero(a)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(140))
        .until_cast()
        .attack(lina)
        .until_effect(lina, Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .stop();
    let mp0 = s.view(lina).mana;
    assert!(s.view(lina).max_mana - mp0 > 20);
    s.advance(3.1.s());
    s.expect_effect(lina, Ef::EMPOWERED_MANA_BREAK_DEBUFF);
    let dest = arena_east(400);
    s.hero(lina)
        .face_toward(dest)
        .use_item_on("item_arcane_blink", dest)
        .until_cast();
    assert_eq!((s.view(lina).pos, s.view(lina).mana), (dest, mp0));
}

#[test]
fn antimage_mana_void_mini_stuns_all_enemies_in_aoe() {
    let (mut s, [a, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(6).learn(Ab::MANA_VOID, 1),
        Seat::dire(HeroId::SVEN).east(200).pools(100, 50),
        Seat::dire(HeroId::AXE).east(340).pools(100, 50),
    ])
    .build();
    s.hero(a).cast_on(Ab::MANA_VOID, sven);
    s.wait_status(sven, StatusFlags::STUNNED);
    s.expect_status(axe, StatusFlags::STUNNED);
}

#[test]
fn antimage_mana_void_reflects_only_once_against_lotus_orb() {
    let (mut s, [a, axe]) = pduel(HeroId::ANTIMAGE, HeroId::AXE, 250, 18, &[]);
    s.hero(a).max_abilities().set_pools(100, 40);
    s.hero(axe)
        .level(18)
        .max_abilities()
        .item(ItemId::LOTUS_ORB)
        .set_pools(100, 20);
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let m = s.checkpoint();
    s.hero(a).cast_on(Ab::MANA_VOID, axe).until_damage_on(a);
    s.advance(1.s());
    let hits = s
        .events_for(a)
        .since(m)
        .damaged(a)
        .by(Ab::MANA_VOID)
        .positive()
        .amounts();
    assert_eq!(hits.len(), 1, "{hits:?}");
}

#[test]
fn skills_extra_counterspell_is_dispellable_as_its_data_defines() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [am, _]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_true();
    s.dispel(am, true, true);
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_false();
}

#[test]
fn skills_extra_counterspell_shard_illusion_attacks_and_expires() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [am, ogre]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::OGRE_MAGI)
            .learn(Ab::FIREBLAST, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(ogre).cast_on(Ab::FIREBLAST, am).until_cast();
    s.advance(1.s());
    s.observe_damage(ogre).by_attack().assert_gt(0);
    s.advance(5.s());
    let expired = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(expired, ogre)
        .by_attack()
        .assert_eq(0);
}
