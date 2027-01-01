//! Skewer (`magnataur_skewer`), Horn Toss (`magnataur_horn_toss`), and
//! Reverse Polarity (`magnataur_reverse_polarity`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, offset,
};

use super::{fx, fxf};

#[test]
fn skewer_ranks_cd_slow_shard_range_talents_and_root() {
    // Skewer (`magnataur_skewer`):
    // - Ranks 1..=4: CD [22, 20, 18, 16]s, slow [20, 30, 40, 50]% for 3.25s, drags enemy hero.
    // - L10L (+1.25s slow -> 4.5s), L15L (-5s CD -> 11s), Shard (+300 range -> 1400u).
    // - BKB prevents dragging (pos unchanged).
    // - ROOT_DISABLES: Crystal Maiden Frostbite prevents casting Skewer (asserted LAST).
    let (mut s, [magnus, foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-400)
            .level(20)
            .learn(Ab::SKEWER, 1),
        Seat::dire(HeroId::PUDGE)
            .east(-280)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(-400, 250)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=4 CD, drag, and exact slow%.
    for (rank, expected_cd_s, slow_pct) in [
        (1_u8, 22_u64, 20.0_f32),
        (2, 20, 30.0),
        (3, 18, 40.0),
        (4, 16, 50.0),
    ] {
        if rank > 1 {
            s.hero(magnus).learn(Ab::SKEWER, 1);
        }
        s.hero(magnus).at(arena_offset(-400, 0)).refresh();
        s.hero(foe).at(arena_offset(-280, 0)).refresh();
        s.advance(100.ms());
        s.hero(magnus)
            .cast_on(Ab::SKEWER, arena_offset(200, 0))
            .until_cast();
        s.observe(magnus)
            .ability(Ab::SKEWER)
            .cooldown
            .assert_eq(DurationExt::s(expected_cd_s));
        s.advance(1.s());
        s.observe(foe)
            .has_effect(Ef::MAGNATAUR_SKEWER_SLOW)
            .assert_true();
        s.observe(foe)
            .move_speed
            .assert_eq(fxf(280.0 * (1.0 - slow_pct / 100.0)));
        s.advance(3.5.s());
    }

    // 2. BKB blocks Skewer drag (pos unchanged).
    s.hero(magnus).at(arena_offset(-400, 0)).refresh();
    s.hero(foe).at(arena_offset(-280, 0)).refresh();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(200, 0))
        .until_cast();
    s.advance(1.s());
    s.observe(foe).pos.assert_within(
        arena_offset(-280, 0),
        Interval::data("BKB blocks Skewer drag (0u moved)", fx(0)..=fx(5)),
    );

    // 3. L10L (+1.25s slow -> 4.5s), L15L (-5s CD -> 11s), Shard (+300 range -> 1400u).
    s.advance(10.s()); // wait past full 9s first-use BKB
    s.hero(magnus)
        .shard()
        .talent(TalentSlot::of::<0>()) // +1.25s slow duration
        .talent(TalentSlot::of::<2>()) // -5s Skewer CD
        .at(arena_offset(-400, 0))
        .refresh();
    s.hero(foe).at(arena_offset(-280, 0)).refresh();
    s.advance(100.ms());
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(1100, 0))
        .until_cast();
    s.observe(magnus)
        .ability(Ab::SKEWER)
        .cooldown
        .assert_eq(11.s());
    s.advance(1.8.s());
    s.observe(magnus).pos.assert_within(
        arena_offset(1000, 0),
        Interval::data(
            "Shard Skewer travels ~1400u east (-400 -> +1000)",
            fx(0)..=fx(50),
        ),
    );
    // Slow still active at +3.6s after landing (> 3.25s base, proves L10L +1.25s -> 4.5s)!
    s.advance(3.6.s());
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_SKEWER_SLOW)
        .assert_true();

    // 4. ROOT_DISABLES (LAST): Frostbite root prevents casting Skewer.
    s.hero(magnus).at(arena_offset(-400, 0)).refresh();
    s.advance(100.ms());
    s.hero(cm).cast_on(Ab::FROSTBITE, magnus).until_cast();
    s.observe(magnus).rooted.assert_true();
    s.hero(magnus)
        .try_cast_on(Ab::SKEWER, arena_offset(100, 0))
        .expect_any_rejected();
}

#[test]
fn skewer_bkb_target_takes_magical_damage_without_being_dragged() {
    // In Dota 7.42a, Skewering through a BKB'd enemy hero does NOT drag them (pos unchanged),
    // yet STILL deals Magical damage (~99 dmg vs L1 Pudge at R4), whereas dotaoss deals 0!
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-400)
            .level(10)
            .learn(Ab::SKEWER, 4),
        Seat::dire(HeroId::PUDGE)
            .east(-280)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Control without BKB: Pudge is dragged and damaged by Skewer.
    let m_ctrl = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(200, 0))
        .until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SKEWER)
        .assert_in(Interval::data(
            "Control: non-BKB R4 Skewer drag damage (dotaoss 300, live 315..=318: RED skewer_drag_drops_victim_170u_ahead_and_scales_distance_damage)",
            300..=320,
        ));

    // 2. Under BKB: Pudge stays at (-280, 0) yet takes ~99 Magical Skewer damage!
    s.advance(3.5.s());
    s.hero(magnus).at(arena_offset(-400, 0)).refresh();
    s.hero(foe).at(arena_offset(-280, 0)).refresh();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(200, 0))
        .until_cast();
    s.advance(1.s());
    s.observe(foe).pos.assert_within(
        arena_offset(-280, 0),
        Interval::data("BKB blocks Skewer drag (0u moved)", fx(0)..=fx(5)),
    );
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SKEWER)
        .assert_in(Interval::data(
            "BKB'd enemy still takes Magical Skewer damage (~99 on live vs 0 in dotaoss)",
            90..=108,
        ));
}

#[test]
fn skewer_drag_drops_victim_170u_ahead_and_scales_distance_damage() {
    // On live Dota 7029, Skewer drops dragged enemies ~170u in front of Magnus (at +340 at b15 and +370 at b1:
    // one 30u Skewer frame of jitter, vs dotaoss +300) and deals 315..=318 dmg on a 600u R4 Skewer vs L1 Pudge
    // (vs dotaoss 300).
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-400)
            .level(20)
            .learn(Ab::SKEWER, 4),
        Seat::dire(HeroId::PUDGE)
            .east(-280)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Magnus reaches ~(+170..+200, 0) after 600u Skewer from (-400, 0).
    let m = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(200, 0))
        .until_cast();
    s.advance(1.s());
    s.observe(magnus).pos.assert_within(
        arena_offset(185, 0),
        Interval::data(
            "Control: Magnus lands ~600u east of (-400, 0)",
            fx(0)..=fx(30),
        ),
    );
    // Live Dota 7029 drops Pudge at (+340..=+370, 0) (~170u ahead of Magnus; dotaoss +300 = 55u off) and deals 318 dmg!
    s.observe(foe).pos.assert_within(
        arena_offset(355, 0),
        Interval::data(
            "Live Skewer drops Pudge at (+340..=+370, 0) (~170u ahead of Magnus, +-1 frame of 30u)",
            fx(0)..=fx(20),
        ),
    );
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SKEWER)
        .assert_in(Interval::data(
            "Live R4 600u Skewer dmg = 315..=318 (vs dotaoss 300)",
            312..=324,
        ));
}

#[test]
fn skewer_kaya_backpack_mid_dash_spell_amp() {
    // Skewer deals damage at landing and reads spell amp dynamically on live Dota 7029:
    // - Control: carrying Kaya & Sange (+12% spell amp) through 800u R4 Skewer -> 354 dotaoss / 376 live.
    // - Backpacking Kaya & Sange mid-dash -> drops to unamped 338 on live, whereas dotaoss
    //   snapshots damage_amp_bp at cast and keeps dealing 354!
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-400)
            .level(10)
            .learn(Ab::SKEWER, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::PUDGE).east(-280).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Control: Kaya & Sange carried through 800u Skewer landing (spans [dotaoss 354, live 376]
    //    due to skewer_drag_drops_victim_170u_ahead_and_scales_distance_damage RED).
    let m_ctrl = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(400, 0))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SKEWER)
        .assert_in(Interval::data(
            "Control: 800u Skewer with carried Kaya & Sange (+12% amp)",
            350..=385,
        ));

    // 2. Backpack Kaya & Sange immediately after cast (mid-dash before landing) -> drops to unamped!
    s.advance(3.5.s());
    s.hero(magnus).at(arena_offset(-400, 0)).refresh();
    s.hero(foe).at(arena_offset(-280, 0)).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_offset(400, 0))
        .until_cast();
    s.hero(magnus).backpack("item_kaya_and_sange", 0);
    s.advance(1.2.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::SKEWER)
        .assert_in(Interval::data(
            "800u Skewer with Kaya & Sange backpacked mid-dash (live 338 vs dotaoss snapshotted 354)",
            332..=348,
        ));
}

#[test]
fn horn_toss_scepter_airborne_damage_landing_behind_stun_slow_and_bkb() {
    // Scepter Horn Toss (`magnataur_horn_toss`):
    // - CD 30s, mana 100, 325 Magical dmg (238 vs L1 Pudge) dealt WHILE AIRBORNE (at +266ms of 0.6s air).
    // - Tosses victim behind Magnus (~175u west), applies 0.75s landing stun + 2.0s 100% slow
    //   (`Ef::MAGNATAUR_HORN_TOSS_SLOW`, basic-dispellable, active after stun ends).
    // - BKB target still takes Magical damage (325*0.73*0.40 = 95), NOT tossed, NO slow!
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .facing(arena_east(500))
            .level(18)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(145)
            .item("item_black_king_bar")
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Cast Horn Toss facing east: airborne dmg & stun at +266ms, landed behind Magnus at +766ms.
    let m1 = s.checkpoint();
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    s.observe(magnus)
        .ability(Ab::HORN_TOSS)
        .cooldown
        .assert_eq(30.s());
    s.advance(266.ms());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::HORN_TOSS)
        .assert_eq(238);

    // At +766ms total, victim landed ~175u west of Magnus (-175, 0) and is stunned.
    s.advance(500.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).pos.assert_within(
        arena_offset(-175, 0),
        Interval::data("Horn Toss lands victim ~175u behind Magnus", fx(0)..=fx(50)),
    );
    // After 0.75s landing stun finishes (+1.566s total), victim is no longer stunned.
    s.advance(800.ms());
    s.observe(foe).stunned.assert_false();

    // 2. BKB target takes 95 Magical dmg, NOT moved, NO slow!
    s.advance(1.s());
    s.hero(foe).at(arena_east(145)).refresh();
    s.hero(magnus).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::HORN_TOSS)
        .assert_eq(95);
    s.observe(foe).pos.assert_within(
        arena_east(145),
        Interval::data("BKB blocks Horn Toss relocation (0u)", fx(0)..=fx(5)),
    );
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_HORN_TOSS_SLOW)
        .assert_false();
}

#[test]
fn horn_toss_does_not_apply_post_landing_slow() {
    // On live Dota 7029, Horn Toss deals 325 dmg while airborne and applies 0.75s stun after
    // landing at -175u, with NO post-landing slow (ms=280, modifier_magnataur_horn_toss_slow=false),
    // whereas dotaoss applies a 2.0s 100% slow (ms=100, modifier=true) on landing.
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .facing(arena_east(500))
            .level(18)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(145).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    // Control: airborne dmg (238) and landing at -175u match in both engines.
    s.advance(766.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::HORN_TOSS)
        .assert_eq(238);
    s.observe(foe).pos.assert_within(
        arena_offset(-175, 0),
        Interval::data(
            "Control: Horn Toss lands Pudge ~175u behind Magnus",
            fx(0)..=fx(50),
        ),
    );

    // After 0.75s landing stun ends (+1.566s total): live Pudge has full 280 MS and no slow debuff!
    s.advance(800.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_HORN_TOSS_SLOW)
        .assert_false();
}

#[test]
fn reverse_polarity_ranks_bkb_tp_interrupt_gleipnir_l15r_recast_and_l25l() {
    // Reverse Polarity (`magnataur_reverse_polarity`):
    // - Ranks 1..=3: dmg [100, 200, 300] -> [73, 146, 219] vs L1 Pudge, stun [2.5, 3.0, 3.5]s,
    //   CD 115s, mana [150, 225, 300].
    // - Pierces BKB: pulls BKB'd enemy hero, stuns, deals Magical dmg (88 at R3), AND interrupts
    //   a BKB'd TP Scroll channel!
    // - Strong dispel (LC Press the Attack) removes RP stun.
    // - Gleipnir (+60 AoE) widens pull_radius 430 -> 490 (hits hero at east(485); bare misses).
    // - L15R (TalentSlot::of::<3>()): +14 all stats per hero hit for 20s; Refresher recast stacks to +28!
    // - L25L (TalentSlot::of::<6>()): +0.8s stun (4.3s at R3: still stunned at +3.7s, ends by +4.6s).
    let (mut s, [magnus, foe, far_foe, dire_lc]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(25)
            .learn(Ab::REVERSE_POLARITY, 1),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_black_king_bar")
            .item("item_tpscroll")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(485).item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(580)
            .level(10)
            .learn(Ab::PRESS_THE_ATTACK, 4),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=3 damage, CD, and bare radius misses far_foe at east(485) (430+24=454 < 485).
    for (rank, expected_dmg) in [(1_u8, 73), (2, 146), (3, 219)] {
        if rank > 1 {
            s.hero(magnus).learn(Ab::REVERSE_POLARITY, 1);
        }
        s.hero(magnus).refresh();
        s.hero(foe).at(arena_east(350)).refresh();
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
        s.observe(magnus)
            .ability(Ab::REVERSE_POLARITY)
            .cooldown
            .assert_eq(115.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::REVERSE_POLARITY)
            .assert_eq(expected_dmg);
        s.observe(foe)
            .has_effect(Ef::MAGNATAUR_RP_STUN)
            .assert_true();
        if rank == 1 {
            s.observe_damage_since(m, far_foe).total().assert_eq(0);
            // Strong dispel (LC Press the Attack) removes RP stun!
            s.hero(dire_lc)
                .cast_on(Ab::PRESS_THE_ATTACK, foe)
                .until_cast();
            s.observe(foe)
                .has_effect(Ef::MAGNATAUR_RP_STUN)
                .assert_false();
        } else {
            s.advance(4.s());
        }
    }

    // 2. Gleipnir (+60 AoE -> 490u pull_radius) hits far_foe at east(485)!
    s.hero(magnus).item("item_gungir").refresh();
    s.hero(foe).at(arena_east(350)).refresh();
    s.hero(far_foe).at(arena_east(485)).refresh();
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
    s.observe_damage_since(m_gl, far_foe)
        .by_ability(Ab::REVERSE_POLARITY)
        .assert_eq(219);
    s.advance(4.s());

    // 3. BKB-piercing RP interrupts BKB'd enemy TP Scroll, grants L15R +14 all stats (+280 HP) &
    //    Refresher recast stacks +28 all stats (+560 HP), and L25L extends stun to 4.3s!
    s.hero(magnus)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>()) // +14 all stats per hero hit for 20s
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>()) // +0.8s RP stun (4.3s at R3)
        .refresh();
    s.hero(foe).at(arena_east(350)).refresh();
    s.hero(far_foe).at(arena_east(900)).refresh();
    s.advance(100.ms());
    // L25 Magnus + Gleipnir (+450 HP): 2160 + 450 = 2610 max HP.
    s.observe(magnus).max_hp.assert_eq(2610);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe)
        .use_item_on("item_tpscroll", arena_offset(-3500, 0));
    s.advance(300.ms());
    let m_tp = s.checkpoint();
    s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_RP_STUN)
        .assert_true();
    s.observe_damage_since(m_tp, foe)
        .by_ability(Ab::REVERSE_POLARITY)
        .assert_eq(88);
    // +14 STR -> +280 max HP (2610 -> 2890).
    s.observe(magnus)
        .has_effect(Ef::MAGNATAUR_RP_STATS)
        .assert_true();
    s.observe(magnus).max_hp.assert_eq(2890);

    // Recast RP: stacks second +14 all stats -> +28 STR (+560 max HP -> 3170)!
    s.hero(magnus).refresh();
    s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
    s.observe(magnus).max_hp.assert_eq(3170);

    // L25L 4.3s stun: still stunned at +3.7s (and TP was cancelled, so Pudge stayed near Magnus!).
    s.advance(3.7.s());
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_RP_STUN)
        .assert_true();
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BKB TP Scroll interrupted by RP; Pudge remains pulled near Magnus",
            fx(0)..=fx(260),
        ),
    );
    s.advance(1.s());
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_RP_STUN)
        .assert_false();
}

/// Horn Toss stuns the tossed victim during its 0.6s airborne arc and leaves no lingering slow
/// after landing (280 MS restored on landing).
#[test]
fn horn_toss_stuns_victim_airborne_and_leaves_no_post_landing_slow() {
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(200).held().no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.hero(magnus)
        .cast(Ab::HORN_TOSS)
        .until_effect(foe, Ef::MAGNATAUR_HORN_TOSS);
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_HORN_TOSS)
        .assert_true();
    s.observe(foe).stunned.assert_true();
    s.advance(800.ms());
    s.observe(foe).move_speed.assert_eq(fx(280));
}

#[test]
fn skewer_slow_lies_on_a_debuff_immune_enemy_it_passes() {
    // Black King Bar keeps the slow without force, but not off.
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(7)
            .learn(Ab::SKEWER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let cast = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_east(600))
        .until_cast();
    s.advance(1.s());
    // Control: Skewer went through him while he was immune.
    s.observe(foe).debuff_immune.assert_true();
    s.observe_damage_since(cast, foe)
        .by_ability(Ab::SKEWER)
        .assert_in(Interval::data("hurt by Skewer", 1..=600));
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_SKEWER_SLOW)
        .assert_true();
}

#[test]
fn skewer_travel_range_scales_with_aether_lens() {
    // Rank 4 Skewer travels 1100u bare; equipping Aether Lens (+200 cast range) extends max
    // Skewer travel distance to 1300u.
    let (mut s, [magnus, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(18).learn(Ab::SKEWER, 4),
        Seat::dire(HeroId::AXE).offset(0, 800),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control without Aether Lens: R4 Skewer aimed 1600u east stops at ~1100u.
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_east(1600))
        .until_cast();
    s.advance(1.6.s());
    s.observe(magnus).pos.assert_within(
        arena_east(1100),
        Interval::data("Control: bare R4 Skewer stops at 1100u", fx(0)..=fx(40)),
    );

    // Equip Aether Lens (+200 cast range), reset to ARENA_WEST, and Skewer 1600u east again:
    // travels ~1300u.
    s.hero(magnus)
        .at(ARENA_WEST)
        .hold()
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_east(1600))
        .until_cast();
    s.advance(1.8.s());
    s.observe(magnus).pos.assert_within(
        arena_east(1300),
        Interval::data("R4 Skewer + Aether Lens travels 1300u", fx(0)..=fx(40)),
    );
}

/// `mine` at the middle of the arena against a level 10 Lone Druid far off, whose Spirit Bear
/// stands `dx` to the east.
fn against_a_bear(mine: Seat, dx: i32) -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        mine,
        Seat::dire(HeroId::LONE_DRUID).offset(0, 1300).level(10),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(dx)).hold();
    s.advance(100.ms());
    (s, [me, druid], bear)
}

#[test]
#[ignore = "pv3 RED: Skewer passes a Spirit Bear by"]
fn skewer_drags_and_hurts_a_spirit_bear() {
    let magnus = Seat::rad(HeroId::MAGNATAUR).level(18).learn(Ab::SKEWER, 4);
    let (mut s, [magnus, _druid], bear) = against_a_bear(magnus, 200);
    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_east(700))
        .until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::SKEWER)
        .assert_gt(0);
    s.observe(bear).pos.assert_outside(arena_east(200), fx(300));
}

#[test]
#[ignore = "pv3 RED: The attributes of Reverse Polarity leave a Spirit Bear out of the count"]
fn reverse_polarity_attributes_count_a_spirit_bear() {
    let magnus = Seat::rad(HeroId::MAGNATAUR)
        .level(25)
        .learn(Ab::REVERSE_POLARITY, 3)
        .talent(TalentSlot::of::<3>());
    let (mut s, [magnus, _druid], bear) = against_a_bear(magnus, 200);
    s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
    s.advance(100.ms());
    // Control: the bear is caught.
    s.observe(bear).stunned.assert_true();
    s.observe(magnus)
        .has_effect(Ef::MAGNATAUR_RP_STATS)
        .assert_true();
}

/// Horn Toss of a Magnus who faces east on a Pudge `dx` east of him, 266 ms after it went off.
fn horn_toss_hurts_a_foe_at(dx: i32) -> (TestServer, SeatHandle) {
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(18)
            .scepter()
            .facing(arena_east(500)),
        Seat::dire(HeroId::PUDGE).east(dx).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    s.advance(266.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HORN_TOSS)
        .assert_eq(238);
    (s, foe)
}

#[test]
#[ignore = "pv3 RED: Horn Toss does not hurt a foe behind Magnus"]
fn horn_toss_hurts_a_foe_behind_magnus_without_lifting_him() {
    let (s, foe) = horn_toss_hurts_a_foe_at(-200);
    s.observe(foe).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Horn Toss lifts a foe who stands close behind Magnus"]
fn horn_toss_leaves_a_foe_close_behind_magnus_on_the_ground() {
    // Control: he is hurt as one before Magnus is.
    let (s, foe) = horn_toss_hurts_a_foe_at(-60);
    s.observe(foe).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: The Shard's Skewer counts one tree in half a second"]
fn skewer_with_the_shard_hurts_for_every_tree_it_fells() {
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(20)
            .learn(Ab::SKEWER, 4)
            .shard(),
        Seat::dire(HeroId::SVEN).east(200).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let (_, tree) = s.nearest_tree(ARENA_WEST);
    s.hero(magnus).at(offset(tree, -600, 0));
    s.hero(foe).at(offset(tree, -400, 0)).hold();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, offset(tree, 400, 0))
        .until_cast();
    s.advance(800.ms());
    // Live fells five trees here before the rush ends, at 40 magical damage each, 30 on Sven.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SKEWER)
        .assert_ge(4 * 29);
}

#[test]
#[ignore = "pv3 RED: The Shard's Skewer takes a slope that can be walked for a cliff"]
fn skewer_with_the_shard_over_a_walkable_slope_hits_no_cliff() {
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(20)
            .learn(Ab::SKEWER, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(200).level(20),
    ])
    .passive()
    .build();
    // The ground changes its height 600 east of here, can be walked all the way and has no tree
    // within 340.
    let start = Vec2::from_ints(9468, 2844);
    s.hero(magnus).at(start);
    s.hero(foe).at(offset(start, 200, 0)).hold();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, offset(start, 1000, 0))
        .until_cast();
    s.advance(1.s());
    // Control: he is still dragged along, so that Skewer's own damage is to come.
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SKEWER)
        .assert_eq(0);
}

fn golem_at(s: &mut TestServer, warlock: SeatHandle, east: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(900))
        .until_cast();
    s.advance(1500.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(east)).hold();
    golem
}

fn warlock() -> Seat {
    Seat::dire(HeroId::WARLOCK)
        .east(1500)
        .level(20)
        .learn(Ab::CHAOTIC_OFFERING, 3)
}

/// Live: the golem is carried 700 units and takes 310.
#[test]
#[ignore = "pv3 RED: Skewer carries a creep-hero (live a golem dragged 700; dotaoss passes it by)"]
fn skewer_drags_and_hurts_a_golem() {
    let (mut s, [magnus, warlock]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(18).learn(Ab::SKEWER, 4),
        warlock(),
    ])
    .passive()
    .build();
    let golem = golem_at(&mut s, warlock, 200);
    s.advance(1500.ms());
    let mark = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SKEWER, arena_east(700))
        .until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(mark, golem)
        .by_ability(Ab::SKEWER)
        .assert_gt(0);
}
