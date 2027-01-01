//! Kinetic Field (E), Shard Kinetic Fence (D), and Static Storm (R) scenarios for Disruptor.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{disruptor_passive_vs_axe, fx, use_bkb};
use dotaoss_testkit::SeatHandle;

#[test]
fn disruptor_kinetic_field_all_ranks_mana_cd_formation_duration_l20r_and_gleipnir() {
    // Kinetic Field R1..R4:
    // mana: 70, cd: 20/18/16/14, cast_range: 900, radius: 350 (+60 Gleipnir = 410),
    // formation_time: 1.0s, duration: 2.6/3.2/3.8/4.4s (+1.0s L20R TalentSlot::of::<5>() -> 5.4s).
    // L20 Disruptor max_mana = 75 + floor(21 + 19*2.9)*12 = 75 + 76*12 = 987.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(20, &[], 350);
    s.observe(disr).max_mana.assert_eq(987);

    // 1. Rank mana & cooldown sweep R1..R4.
    for cd_s in [20u64, 18, 16, 14] {
        s.hero(disr)
            .learn(Ab::KINETIC_FIELD, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(disr)
            .cast_on(Ab::KINETIC_FIELD, arena_east(350))
            .until_cast();
        s.observe(disr)
            .mana
            .assert_in(Interval::data("Kinetic Field 70 mana from 987", 917..=921));
        s.observe(disr)
            .ability(Ab::KINETIC_FIELD)
            .cooldown
            .assert_in(Interval::data(
                "Kinetic Field rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
    }

    // 2. Formation time (1.0s) & R4 + L20R duration (4.4 + 1.0 = 5.4s):
    s.advance(6.0.s());
    s.hero(disr)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(350)).hold();
    s.advance(100.ms());
    s.hero(disr)
        .cast_on(Ab::KINETIC_FIELD, arena_east(350))
        .until_cast();
    s.advance(1.2.s()); // formed!
    s.hero(foe).move_to(arena_east(1200));
    s.advance(4.6.s()); // t = 5.8s (past bare 5.4s, inside L20R 6.4s!) -> STILL trapped!
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data("L20R +1s keeps foe trapped at t=5.8s", fx(0)..=fx(370)),
    );
    s.advance(1.5.s()); // t = 7.3s (past 6.4s expiry) -> escaped outside 420u!
    s.observe(foe).pos.assert_outside(arena_east(350), fx(420));

    // 3. Gleipnir (+60 -> 410u radius): enemy at 385u from center is trapped inside Gleipnir field!
    s.hero(disr).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_east(735)).hold(); // 385u east of center arena_east(350)
    s.advance(100.ms());
    s.hero(disr)
        .cast_on(Ab::KINETIC_FIELD, arena_east(350))
        .until_cast();
    s.advance(1.2.s());
    s.hero(foe).move_to(arena_east(1300));
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data(
            "Gleipnir 410u radius traps foe starting at 385u",
            fx(0)..=fx(430),
        ),
    );
}

#[test]
fn disruptor_kinetic_field_bkb_blink_force_staff_glimpse_and_firefly() {
    // 1. Force Staff cannot push trapped enemy out.
    // 2. Batrider Firefly (flying movement) is STILL blocked by Kinetic Field!
    // 3. Blink Dagger escapes Kinetic Field.
    // 4. BKB walks straight out of Kinetic Field.
    // 5. Glimpse teleports trapped prisoner out of Kinetic Field.
    let (mut s, [disr, foe, bat]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(18)
            .skills(&[(Ab::GLIMPSE, 4), (Ab::KINETIC_FIELD, 4)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::FORCE_STAFF)
            .item(ItemId::BLINK_DAGGER),
        Seat::dire(HeroId::BATRIDER)
            .east(450)
            .level(6)
            .skills(&[(Ab::FIREFLY, 1)]),
    ])
    .passive()
    .build();

    let center = arena_east(350);
    s.hero(disr).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(1.2.s());

    // Force Staff blocked inside ring.
    s.hero(foe).face_toward(arena_east(1000));
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_cast();
    s.advance(0.6.s());
    s.observe(foe).pos.assert_within(
        center,
        Interval::data("Force Staff cannot escape Kinetic Field", fx(0)..=fx(370)),
    );

    // Batrider Firefly is STILL blocked inside ring!
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.hero(bat).move_to(arena_east(1200));
    s.advance(1.5.s());
    s.observe(bat).pos.assert_within(
        center,
        Interval::data(
            "Firefly flying movement blocked by Kinetic Field",
            fx(0)..=fx(370),
        ),
    );

    // Blink Dagger escapes cleanly!
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(950))
        .until_cast();
    s.advance(0.3.s());
    s.observe(foe).pos.assert_outside(center, fx(500));

    // BKB walks straight out of fresh Kinetic Field!
    s.advance(4.0.s());
    s.hero(disr).refresh_hero(true, true);
    s.hero(foe).at(center).hold();
    s.advance(100.ms());
    s.hero(disr).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(1.2.s());
    use_bkb(&mut s, foe);
    s.hero(foe).move_to(arena_east(1100));
    s.advance(2.0.s());
    s.observe(foe).pos.assert_outside(center, fx(450));

    // Glimpse carries trapped prisoner out to 4s-old outside origin!
    s.advance(9.5.s());
    s.hero(disr).refresh_hero(true, true);
    let out_origin = arena_east(950);
    s.hero(foe).at(out_origin).hold();
    s.advance(4.5.s());
    s.hero(foe).at(center).hold();
    s.hero(disr).cast_on(Ab::KINETIC_FIELD, center).until_cast();
    s.advance(1.2.s());
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(1.6.s());
    s.observe(foe).pos.assert_within(
        out_origin,
        Interval::data(
            "Glimpse carried prisoner outside Kinetic Field",
            fx(0)..=fx(25),
        ),
    );
}

#[test]
fn disruptor_shard_kinetic_field_touch_repulsion_inward_and_lockout() {
    // Shard enables strike_on_touch on Kinetic Field:
    // touching the inner rim deals 1.5*INT Magical (76 at L18 INT=70), pushes trapped enemy inward,
    // and enforces a 3.0s per-victim lockout!
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(18, &[(Ab::KINETIC_FIELD, 4)], 550);
    s.hero(disr).shard().refresh_hero(true, true);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let field_center = arena_east(350);
    s.hero(disr)
        .cast_on(Ab::KINETIC_FIELD, field_center)
        .until_cast();
    s.advance(1.2.s());

    let m_field = s.checkpoint();
    s.hero(foe).move_to(arena_east(1000));
    s.advance(1.0.s());
    s.observe_damage_since(m_field, foe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_in(Interval::data(
            "Shard Field touch triggers 1.5*INT (~76)",
            74..=80,
        ));
    s.observe(foe).pos.assert_within(
        field_center,
        Interval::data("Shard Field pushed trapped enemy inward", fx(0)..=fx(320)),
    );

    // Within 3.0s lockout: stop cleanly, step back, stop cleanly, then touch rim again -> 0 additional Repulsion dmg!
    s.hero(foe).stop();
    s.advance(100.ms());
    s.hero(foe).move_to(field_center);
    s.advance(250.ms());
    s.hero(foe).stop();
    s.advance(100.ms());
    let m_lock = s.checkpoint();
    s.hero(foe).move_to(arena_east(1000));
    s.advance(0.9.s());
    s.observe_damage_since(m_lock, foe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_eq(0);
}

#[test]
fn disruptor_shard_kinetic_fence_vector_orientation_and_touch_damage() {
    // Vector-cast Kinetic Fence along X from (250, 0) toward (550, 0):
    // Positive control: Shard grants KINETIC_FENCE level 1 and enters 12s CD in both engines.
    // On live Dota 7029, the wall runs ALONG (250,0)->(550,0), blocking Axe walking north from (350,-220)
    // and dealing 77 Magical touch damage.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(18, &[(Ab::KINETIC_FIELD, 4)], 350);
    s.hero(disr).shard().refresh_hero(true, true);
    s.hero(foe)
        .at(offset(ARENA_WEST, 350, -220))
        .hold()
        .item(ItemId::HEART);
    s.advance(100.ms());

    s.observe(disr)
        .ability(Ab::KINETIC_FENCE)
        .level
        .assert_eq(1);
    let wall_start = offset(ARENA_WEST, 250, 0);
    let wall_dir = offset(ARENA_WEST, 550, 0);
    let m1 = s.checkpoint();
    s.hero(disr)
        .cast_vector(Ab::KINETIC_FENCE, wall_start, wall_dir)
        .until_cast();
    s.observe(disr)
        .ability(Ab::KINETIC_FENCE)
        .cooldown
        .assert_in(Interval::data(
            "Control: Kinetic Fence 12s CD",
            11.7.s()..=12.0.s(),
        ));
    s.advance(0.7.s());

    s.hero(foe).move_to(offset(ARENA_WEST, 350, 260));
    s.advance(1.2.s());
    s.observe(foe).pos.assert_within(
        offset(ARENA_WEST, 350, -140),
        Interval::data(
            "Fence blocks foe south of y=0 wall (live blocked)",
            fx(0)..=fx(160),
        ),
    );
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data(
            "Shard Fence touch damage (live 77)",
            74..=80,
        ));
}

#[test]
fn disruptor_static_storm_ranks_mana_cd_silence_and_radius_talents() {
    // Static Storm R1..R3:
    // mana: 125/175/225, cd: 100/85/70, radius: 550 (+75 L20L TalentSlot::of::<4>() -> 625, +60 Gleipnir -> 685),
    // duration: 6.0s, silences (does NOT mute without Scepter).
    // (Ramping damage over-damage bug in dotaoss is pinned in `disruptor_static_storm_ramping_damage_all_ranks_and_l15l`.)
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(20, &[], 350);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(disr).max_mana.assert_eq(987);

    for (mana, cd_s) in [(125i32, 100u64), (175, 85), (225, 70)] {
        s.hero(disr)
            .learn(Ab::STATIC_STORM, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        s.hero(disr)
            .cast_on(Ab::STATIC_STORM, arena_east(350))
            .until_cast();

        s.observe(disr).mana.assert_in(Interval::data(
            "Static Storm mana remaining from 987",
            (987 - mana)..=(987 - mana + 5),
        ));
        s.observe(disr)
            .ability(Ab::STATIC_STORM)
            .cooldown
            .assert_in(Interval::data(
                "Static Storm rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));

        s.advance(1.0.s());
        s.observe(foe).has_effect(Ef::STATIC_STORM).assert_true();
        s.observe(foe).silenced.assert_true();
        s.observe(foe).muted.assert_false();

        s.advance(5.6.s()); // t = 6.6s (past 6.0s duration + 0.5s aura linger)
        s.observe(foe).has_effect(Ef::STATIC_STORM).assert_false();
    }

    // L20L (+75 -> 625u radius): foe at 665u from center (east(1015)) is outside 625+24=649u bare,
    // and INSIDE 625+60+24=709u with Gleipnir!
    s.hero(disr)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(1015)).hold().set_pools(100, 100); // 665u from east(350)
    s.advance(100.ms());
    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.observe(foe).has_effect(Ef::STATIC_STORM).assert_false();

    s.advance(6.2.s());
    s.hero(disr).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.observe(foe).has_effect(Ef::STATIC_STORM).assert_true();
}

#[test]
fn disruptor_static_storm_ramping_damage_all_ranks_and_l15l() {
    // Ramping totals on L1 Axe (27.25% MR), a pulse every 0.3s. Live's last pulse races the end of the
    // storm: 19 pulses in 33 of 34 storms and 20 in one, as in dotaoss. R1 (200) 355 or 392, R2 (275) 489
    // or 540, R3 (350) 615 or 679, R3 + L15L (410) 718 or 793. The reads at 1.05s and 3.15s stay off the
    // pulses.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(20, &[], 350);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    for (cd_s, t1_lo, t1_hi, t3_lo, t3_hi, tot_lo, tot_hi) in [
        (100u64, 11i32, 13i32, 104i32, 106i32, 355i32, 392i32),
        (85, 16, 18, 144, 146, 489, 540),
        (70, 20, 22, 179, 181, 615, 679),
    ] {
        s.hero(disr)
            .learn(Ab::STATIC_STORM, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(disr)
            .cast_on(Ab::STATIC_STORM, arena_east(350))
            .until_cast();
        // Positive control: rank cooldown & silence match in both engines.
        s.observe(disr)
            .ability(Ab::STATIC_STORM)
            .cooldown
            .assert_in(Interval::data(
                "Control: Static Storm CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));

        // Mid-beat reads on the 0.3s pulse grid (pulses = 20 over duration = 6.0s): 1.05s and 3.15s.
        s.advance(1050.ms());
        s.observe(foe).silenced.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STATIC_STORM)
            .assert_in(Interval::data(
                "t=1.05s early ramp damage (live act 12/17/21 in 2 runs)",
                t1_lo..=t1_hi,
            ));

        s.advance(2100.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STATIC_STORM)
            .assert_in(Interval::data(
                "t=3.15s mid ramp damage (live act 105/145/180 in 2 runs)",
                t3_lo..=t3_hi,
            ));

        s.advance(4350.ms());
        s.observe(foe).has_effect(Ef::STATIC_STORM).assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STATIC_STORM)
            .assert_in(Interval::data(
                "the whole storm, 19 pulses or 20: the last races its end",
                tot_lo..=tot_hi,
            ));
    }

    // L15L (+60 -> 410 damage_max).
    s.hero(disr)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_l15 = s.checkpoint();
    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(7.5.s());
    s.observe_damage_since(m_l15, foe)
        .by_ability(Ab::STATIC_STORM)
        .assert_in(Interval::data(
            "the whole storm of 410, 19 pulses or 20: the last races its end",
            718..=793,
        ));
}

#[test]
fn disruptor_static_storm_scepter_mute_bkb_and_death() {
    // 1. Bare Static Storm silences (does NOT mute) -> foe1 CAN activate BKB inside storm;
    //    under BKB, silence suppressed while reduced Magical damage still lands.
    // 2. Scepter Static Storm silences AND mutes -> foe2 CANNOT activate BKB inside storm!
    // 3. Disruptor dying while Static Storm is active leaves Static Storm running on foe2.
    let (mut s, [disr, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(18)
            .skills(&[(Ab::STATIC_STORM, 3)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(1200)
            .level(1)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Bare Static Storm on foe1: can activate BKB while silenced, clearing silence and taking reduced dmg.
    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(0.4.s());
    s.observe(foe1).silenced.assert_true();
    s.observe(foe1).muted.assert_false();
    let m_bkb = s.checkpoint();
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(foe1, StatusFlags::DEBUFF_IMMUNE, 1.s());
    s.advance(1.5.s());
    s.observe(foe1).silenced.assert_false();
    s.observe_damage_since(m_bkb, foe1)
        .by_ability(Ab::STATIC_STORM)
        .assert_in(Interval::data(
            "BKB'd foe takes reduced Static Storm damage",
            28..=28,
        ));

    // 2. Scepter Static Storm on fresh foe2 (moved to east(350) after storm ends): silenced AND muted!
    s.advance(5.0.s());
    s.hero(foe1).at(arena_east(1400)).hold();
    s.hero(foe2).at(arena_east(350)).hold();
    s.hero(disr)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(0.4.s());
    s.observe(foe2).silenced.assert_true();
    s.observe(foe2).muted.assert_true();
    s.hero(foe2)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(200.ms());
    s.observe(foe2)
        .status(StatusFlags::DEBUFF_IMMUNE)
        .assert_false();

    // 3. Disruptor dying while Static Storm is active leaves Static Storm silencing & damaging foe2!
    let m_death = s.checkpoint();
    s.set_hp(disr, 10);
    s.hit(foe1, disr, 500, DamageKind::Pure);
    s.wait_death(disr);
    s.advance(2.5.s());
    s.observe(foe2).silenced.assert_true();
    s.observe(foe2).muted.assert_true();
    s.observe_damage_since(m_death, foe2)
        .by_ability(Ab::STATIC_STORM)
        .assert_in(Interval::data(
            "Static Storm keeps dealing damage after Disruptor dies",
            169..=169,
        ));
}

#[test]
fn disruptor_static_storm_scepter_drop_mid_storm_keeps_mute() {
    // Dropping Aghanim's Scepter mid-Static Storm keeps Mute (snapshotted at cast in both live and dotaoss).
    // L18 Disruptor max_mana = 915 (+10 INT = 120 + 175 flat Scepter mana = 1210).
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(18, &[(Ab::STATIC_STORM, 3)], 350);
    s.hero(disr).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(disr).max_mana.assert_eq(1210);

    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(0.4.s());
    s.observe(foe).muted.assert_true();

    // Drop Scepter and wait 1.0s (past any 0.5s aura linger): Scepter mute remains active!
    s.hero(disr)
        .drop_item("item_ultimate_scepter", offset(ARENA_WEST, -60, 0));
    s.advance(1.0.s());
    s.observe(disr).max_mana.assert_eq(915);
    s.observe(foe).silenced.assert_true();
    s.observe(foe).muted.assert_true();
}

#[test]
fn disruptor_static_storm_ends_immediately_on_leaving_radius() {
    // Verified on live Dota 7029: Static Storm silence has zero aura linger — once Force Staff pushes
    // an enemy outside the 550u radius, silence ends immediately (both live and dotaoss).
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(18, &[(Ab::STATIC_STORM, 3)], 830);
    s.hero(foe)
        .face_toward(arena_east(1500))
        .item(ItemId::FORCE_STAFF)
        .item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(disr)
        .cast_on(Ab::STATIC_STORM, arena_east(350))
        .until_cast();
    s.advance(0.4.s());
    s.observe(foe).silenced.assert_true();

    s.hero(foe)
        .use_item_on(ItemId::FORCE_STAFF, foe)
        .until_cast();
    s.advance(350.ms());
    s.observe(foe).pos.assert_outside(arena_east(350), fx(700));
    s.observe(foe).silenced.assert_false();
}

#[test]
fn disruptor_kinetic_field_stops_a_walker_at_its_rim() {
    let (mut s, [disr, lina]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(12)
            .learn(Ab::KINETIC_FIELD, 4),
        Seat::dire(HeroId::LINA).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(disr)
        .cast_on(Ab::KINETIC_FIELD, arena_east(400))
        .until_cast();
    s.advance(1.2.s());
    s.hero(lina).move_to(arena_offset(400, -1500));
    s.advance(2.5.s());
    // Control: she is still held.
    s.observe(lina).pos.assert_outside(arena_east(400), fx(300));
    s.observe(lina).pos.assert_within(
        arena_east(400),
        Interval::data("inside the radius of 350", fx(0)..=fx(350)),
    );
    s.observe(lina).pos.assert_within(
        arena_offset(400, -345),
        Interval::data("the rim", fx(0)..=fx(5)),
    );
}

/// A Lina in the middle, at 800, of a Kinetic Field that has just formed, and an ally of its
/// Disruptor.
fn fenced_in(ally: Seat) -> (TestServer, [SeatHandle; 2]) {
    let field = Ab::KINETIC_FIELD;
    let (mut s, [disruptor, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .offset(0, 250)
            .level(10)
            .learn(field, 4),
        ally,
        Seat::dire(HeroId::LINA).east(800).level(10),
    ])
    .passive()
    .build();
    s.hero(disruptor)
        .cast_on(field, arena_east(800))
        .until_cast();
    s.advance(1200.ms());
    (s, [ally, foe])
}

/// Dota's field stops those who walk, leap or are pushed; Vacuum draws its victims through.
#[test]
#[ignore = "pv3 RED: a Kinetic Field holds its captive against Vacuum"]
fn vacuum_draws_a_hero_out_of_a_kinetic_field() {
    let seer = Seat::rad(HeroId::DARK_SEER).level(10).learn(Ab::VACUUM, 4);
    let (mut s, [seer, foe]) = fenced_in(seer);
    s.hero(seer)
        .cast_on(Ab::VACUUM, arena_east(350))
        .until_cast();
    s.advance(800.ms());
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data("the middle of Vacuum", fx(0)..=fx(25)),
    );
}

/// Dota's Meat Hook draws its catch out of a Kinetic Field to Pudge.
#[test]
#[ignore = "pv3 RED: a Kinetic Field holds its captive against Meat Hook"]
fn meat_hook_draws_a_hero_out_of_a_kinetic_field() {
    let pudge = Seat::rad(HeroId::PUDGE).level(10).learn(Ab::MEAT_HOOK, 4);
    let (mut s, [pudge, foe]) = fenced_in(pudge);
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_cast();
    s.advance(1800.ms());
    // The field's near rim is at 450.
    s.observe(foe).pos.assert_within(
        arena_east(0),
        Interval::data("drawn past the rim", fx(0)..=fx(400)),
    );
}
