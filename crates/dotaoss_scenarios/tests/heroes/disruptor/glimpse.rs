//! Glimpse (W) ranks, cast range, distance damage scaling, talents (L15R, L25R), backtrack,
//! channel/TP interrupt, respawn reset, illusion kill, Linken's/Lotus/BKB/Eul's, and Kaya drop.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{disruptor_passive_vs_axe, disruptor_vs_axe, fx, use_bkb};
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;

#[test]
fn disruptor_glimpse_all_ranks_mana_cd_range_and_distance_damage() {
    // Glimpse R1..R4:
    // mana: 70/85/100/115, cd: 24/22/20/18, cast_range: 600/1000/1400/1800,
    // min_damage=25, max_damage=100/160/220/280, damage_to_distance_pct=20/25/30/35%.
    // L10 Disruptor max_mana = 639; L1 Axe MR = 26.8%..27.25% (mult ~0.73).
    // At dist = 0u (stationary): min_damage = 25 -> 18..19 Magical.
    // At dist = 600u: R1 120->cap 100 (73), R2 150 (110), R3 180 (131..132), R4 210 (153..154).
    // At dist = 1000u at R4: 350 -> cap 280 (204..205).
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[], 350);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Stationary dist = 0u at R1 -> min_damage = 25 (~18..19 Magical).
    s.hero(disr).learn(Ab::GLIMPSE, 1).refresh_hero(true, true);
    s.advance(0.4.s());
    let m_min = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.observe(disr)
        .mana
        .assert_in(Interval::data("R1 Glimpse 70 mana from 639", 568..=572));
    s.observe(disr)
        .ability(Ab::GLIMPSE)
        .cooldown
        .assert_in(Interval::data("R1 Glimpse 24s CD", 23.7.s()..=24.0.s()));
    s.advance(0.5.s());
    s.observe_damage_since(m_min, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_in(Interval::data(
            "Glimpse min_damage 25 at dist=0 (~18..19)",
            17..=20,
        ));

    // 2. Sweep R1..R4 at 600u backtrack distance (wait 4.5s at origin, move +600u, cast Glimpse).
    let origin = arena_east(350);
    for (rank, mana, cd_s, exp_dmg) in [
        (1u8, 70i32, 24u64, 73i32),
        (2, 85, 22, 110),
        (3, 100, 20, 132),
        (4, 115, 18, 154),
    ] {
        if rank > 1 {
            s.hero(disr).learn(Ab::GLIMPSE, 1);
        }
        s.hero(disr).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.hero(foe).at(origin).hold().set_pools(100, 100);
        s.advance(4.5.s());
        if rank == 1 {
            s.hero(disr).at(arena_east(450)).hold();
        }
        s.hero(foe).at(arena_east(950)).hold();
        s.advance(0.4.s());

        let m = s.checkpoint();
        s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
        s.observe(disr).mana.assert_in(Interval::data(
            "Glimpse rank mana remaining from 639",
            (639 - mana)..=(639 - mana + 4),
        ));
        s.observe(disr)
            .ability(Ab::GLIMPSE)
            .cooldown
            .assert_in(Interval::data(
                "Glimpse rank cooldown",
                (cd_s * 1000 - 300).ms()..=(cd_s * 1000).ms(),
            ));
        s.advance(1.5.s());
        s.observe(foe).pos.assert_within(
            origin,
            Interval::data("Glimpse returned to 4s origin", fx(0)..=fx(20)),
        );
        s.observe_damage_since(m, foe)
            .by_ability(Ab::GLIMPSE)
            .assert_in(Interval::data(
                "Glimpse 600u distance damage",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
    }

    // 3. R4 max_damage cap (280 raw -> ~204..205 Magical) at 1000u backtrack, cast from 1350u (tests R4 1800u range!).
    s.hero(disr).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).at(origin).hold().set_pools(100, 100);
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(1350)).hold();
    s.advance(0.4.s());
    let m_cap = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.observe(disr).pos.assert_eq(ARENA_WEST);
    s.advance(2.2.s());
    s.observe(foe).pos.assert_within(
        origin,
        Interval::data("R4 1000u Glimpse returned", fx(0)..=fx(20)),
    );
    s.observe_damage_since(m_cap, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_in(Interval::data(
            "R4 Glimpse capped at 280 raw (~204..205)",
            202..=208,
        ));
}

#[test]
fn disruptor_glimpse_cast_range_r1_vs_r4() {
    // R1 cast range = 600u: casting at 1100u walks ~500u east; R4 cast range = 1800u: casts from ARENA_WEST!
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[(Ab::GLIMPSE, 1)], 1100);
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.observe(disr).pos.assert_within(
        arena_east(460),
        Interval::data(
            "R1 walked ~450..500u east to enter 600u range",
            fx(0)..=fx(70),
        ),
    );

    s.hero(disr)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::GLIMPSE, 3)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.observe(disr).pos.assert_eq(ARENA_WEST);
}

#[test]
fn disruptor_glimpse_talents_l15r_damage_and_l25r_two_charges() {
    // L15R TalentSlot::of::<3>(): +300 max_damage (280 -> 580) & +15% dist pct (35% -> 50%).
    // At 1200u backtrack: 1200 * 50% = 600 -> capped at 580 raw -> ~422..425 Magical!
    // L25R TalentSlot::of::<7>(): +2 AbilityCharges -> starts at 2 charges, decrements 2 -> 1 -> 0, 3rd cast rejected!
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(25, &[(Ab::GLIMPSE, 4)], 200);
    s.hero(disr)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe).item(ItemId::HEART);
    s.advance(4.5.s());

    s.observe(disr).ability(Ab::GLIMPSE).charges.assert_eq(2);

    // Move foe 1200u east to east(1400), cast Glimpse -> 580 raw (~422..425 Magical) and 1 charge remaining!
    s.hero(foe).at(arena_east(1400)).hold();
    s.advance(0.4.s());
    let m = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.observe(disr).ability(Ab::GLIMPSE).charges.assert_eq(1);
    s.advance(2.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_in(Interval::data(
            "L15R Glimpse capped at 580 raw (~422..425)",
            420..=430,
        ));

    // Cast 2nd charge immediately -> 0 charges left, and 3rd cast is rejected!
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.observe(disr).ability(Ab::GLIMPSE).charges.assert_eq(0);
    s.hero(disr)
        .try_cast_on(Ab::GLIMPSE, foe)
        .expect_any_rejected();
}

#[test]
fn disruptor_glimpse_interrupts_tp_and_upheaval_on_arrival_only() {
    // Glimpse does NOT cancel Warlock Upheaval on cast; cancels it AND clears the Upheaval zone on arrival!
    // Also cancels enemy TP Scroll on arrival.
    let (mut s, [disr, warlock]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(18)
            .skills(&[(Ab::GLIMPSE, 4)]),
        Seat::dire(HeroId::WARLOCK)
            .east(300)
            .level(7)
            .skills(&[(Ab::UPHEAVAL, 1)])
            .item("item_tpscroll")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(warlock).refresh_hero(true, true);
    let origin = arena_east(300);
    s.advance(4.5.s());

    // Move Warlock 500u east to east(800) and start channeling Upheaval.
    s.hero(warlock)
        .at(arena_east(800))
        .hold()
        .cast_on(Ab::UPHEAVAL, arena_east(800));
    s.advance(0.6.s());
    // Cast Glimpse: 150ms into flight Warlock is still at east(800) (travel takes ~0.83s).
    s.hero(disr).cast_on(Ab::GLIMPSE, warlock).until_cast();
    s.advance(150.ms());
    s.observe(warlock).pos.assert_within(
        arena_east(800),
        Interval::data("still channeling before arrival", fx(0)..=fx(20)),
    );

    // After arrival (~1.2s): Warlock is back at origin AND Upheaval slow is gone at east(800)!
    s.advance(1.2.s());
    s.observe(warlock).pos.assert_within(
        origin,
        Interval::data("Glimpse arrived at origin", fx(0)..=fx(20)),
    );
    s.hero(disr).at(arena_east(800)).hold();
    s.advance(0.5.s());
    s.observe(disr).has_effect(Ef::UPHEAVAL).assert_false();

    // TP Scroll interrupted by Glimpse arrival!
    s.hero(disr).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(warlock).at(origin).hold();
    s.advance(4.5.s());
    s.hero(warlock)
        .at(arena_east(700))
        .hold()
        .use_item_on("item_tpscroll", arena_east(2200))
        .until_cast();
    s.advance(0.3.s());
    s.hero(disr).cast_on(Ab::GLIMPSE, warlock).until_cast();
    s.advance(3.5.s());
    s.observe(warlock).pos.assert_within(
        origin,
        Interval::data("TP cancelled and returned to origin", fx(0)..=fx(20)),
    );
}

#[test]
fn disruptor_glimpse_destroys_manta_illusion() {
    // Manta illusion is destroyed instantly by Glimpse!
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(18, &[(Ab::GLIMPSE, 4)], 300);
    s.hero(foe).item(ItemId::MANTA);
    s.advance(100.ms());

    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(foe, 0);
    let illu1 = s.illusion(foe, 1);
    s.unit(illu).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    s.observe(illu).alive.assert_true();

    s.hero(disr).cast_on(Ab::GLIMPSE, illu).until_cast();
    s.advance(200.ms());
    s.observe(illu).alive.assert_false();
}

#[test]
fn disruptor_glimpse_linkens_lotus_bkb_and_euls() {
    let (mut s, [disr, foe]) = disruptor_vs_axe(18, &[(Ab::GLIMPSE, 4)], 300);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item("item_cyclone")
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Linken's Sphere blocks Glimpse on real hero.
    s.hero(foe).at(arena_east(300)).hold();
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(800)).hold();
    s.advance(0.3.s());
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("Linken's blocked Glimpse", fx(0)..=fx(20)),
    );

    // 2. Lotus Orb reflects Glimpse onto Disruptor!
    s.hero(disr).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(4.5.s());
    s.hero(disr).at(arena_east(400)).hold();
    s.advance(0.3.s());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(1.5.s());
    s.observe(disr).pos.assert_within(
        ARENA_WEST,
        Interval::data("Lotus reflected Glimpse back to ARENA_WEST", fx(0)..=fx(25)),
    );

    // 3. BKB blocks Glimpse teleport & damage.
    s.hero(disr).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).hold();
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(800)).hold();
    s.advance(0.3.s());
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("BKB blocked Glimpse", fx(0)..=fx(20)),
    );
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_eq(0);

    // 4. Eul's Scepter cyclone (invulnerable) during Glimpse arrival dodges teleport & damage!
    s.advance(9.5.s());
    s.hero(disr).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).hold();
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(800)).hold();
    s.advance(0.3.s());
    let m_eul = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(200.ms());
    s.hero(foe).use_item_on("item_cyclone", foe).until_cast();
    s.advance(2.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("Eul's dodged Glimpse", fx(0)..=fx(20)),
    );
    s.observe_damage_since(m_eul, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_eq(0);
}

#[test]
fn disruptor_glimpse_kaya_drop_mid_travel_is_dynamic() {
    // L10 Disruptor max_mana = 639 (+192 Kaya = 831). Kaya = +6% spell amp.
    // R4 Glimpse at 1000u -> capped 280 raw: with Kaya = 216, without Kaya = 204.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[(Ab::GLIMPSE, 4)], 350);
    s.hero(disr).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(4.5.s());
    s.observe(disr).max_mana.assert_eq(831);

    // Positive control: keeping Kaya through arrival deals 216 in both engines!
    s.hero(foe).at(arena_east(1350)).hold();
    s.advance(0.4.s());
    let m_ctrl = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_in(Interval::data(
            "Control: Glimpse keeping Kaya deals ~216",
            214..=219,
        ));

    // Now cast Glimpse and drop Kaya immediately mid-travel:
    s.hero(disr).refresh_hero(true, true);
    s.hero(foe).at(arena_east(350)).hold().set_pools(100, 100);
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(1350)).hold();
    s.advance(0.4.s());
    let m = s.checkpoint();
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.hero(disr)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(400.ms());
    s.observe(disr).max_mana.assert_eq(639);
    s.advance(1.8.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_in(Interval::data(
            "Glimpse after dropping Kaya mid-travel (live 204)",
            202..=208,
        ));
}

#[test]
fn disruptor_glimpse_preserves_pre_death_history_after_immediate_respawn() {
    // Positive control: before death, Glimpse returns foe from east(700) to east(350) in both engines.
    // After dying at east(350) and respawning immediately (<4s), 4s-old position is still east(350):
    // live Dota 7029 pulls foe back to east(350), while dotaoss wipes pos_history in teardown_disruptor!
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(18, &[(Ab::GLIMPSE, 4)], 350);
    s.hero(foe).item(ItemId::HEART);
    let origin = arena_east(350);
    s.advance(4.5.s());

    // Control: Glimpse before death returns foe to origin in both engines.
    s.hero(foe).at(arena_east(700)).hold();
    s.advance(0.3.s());
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        origin,
        Interval::data(
            "Control: pre-death Glimpse returns to origin",
            fx(0)..=fx(25),
        ),
    );

    // Stay at origin for 4.5s, die, immediately respawn, move to east(700), and Glimpse!
    s.hero(disr).refresh_hero(true, true);
    s.advance(4.5.s());
    s.set_hp(foe, 10);
    s.hit(disr, foe, 500, DamageKind::Pure);
    s.wait_death(foe);
    s.hero(foe).respawn();
    s.advance(0.5.s());
    let respawn_spot = arena_east(700);
    s.hero(foe)
        .at(respawn_spot)
        .move_to(offset(respawn_spot, 30, 0));
    s.advance(0.3.s());
    s.hero(foe).hold();
    s.advance(0.1.s());
    s.hero(disr).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.advance(2.2.s());
    s.observe(foe).pos.assert_within(
        origin,
        Interval::data(
            "Post-respawn (<4s) Glimpse returns to pre-death origin on live",
            fx(0)..=fx(30),
        ),
    );
}

/// Dota counts the distance as Glimpse is cast: where its target goes while the glimpse is
/// under way changes nothing. 600 away at the cast is 210 of damage, 280 is the most.
#[test]
#[ignore = "pv3 RED: Glimpse counts the distance as it arrives"]
fn glimpse_deals_damage_for_the_distance_at_the_cast() {
    let (mut s, [disruptor, foe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(10).learn(Ab::GLIMPSE, 4),
        Seat::dire(HeroId::LINA).east(-300).level(10),
    ])
    .passive()
    .build();
    s.advance(5.s());
    s.hero(foe).at(arena_east(300)).hold();
    s.advance(500.ms());
    let mark = s.checkpoint();
    s.hero(disruptor).cast_on(Ab::GLIMPSE, foe).until_cast();
    s.hero(foe).at(arena_east(-250)).hold();
    s.advance(2.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::GLIMPSE)
        .assert_in(Interval::data(
            "35% of 600 = 210 on a level 10 Lina",
            139..=145,
        ));
}

/// Calls Lone Druid's bear, disarmed, to `at`.
fn bear_at(s: &mut TestServer, druid: SeatHandle, at: dotaoss_proto::Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).disarm_self(60.s());
    s.unit(bear).at(at).hold();
    bear
}

/// Dota remembers where a Spirit Bear was four seconds ago as it does a hero.
#[test]
#[ignore = "pv3 RED: Glimpse leaves a Spirit Bear where it stands"]
fn glimpse_sends_a_spirit_bear_back() {
    let (mut s, [disruptor, druid]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(10).learn(Ab::GLIMPSE, 4),
        Seat::dire(HeroId::LONE_DRUID).east(900).level(10),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, arena_east(600));
    s.advance(5.s());
    s.unit(bear).at(arena_east(100)).hold();
    s.advance(500.ms());
    s.hero(disruptor).cast_on(Ab::GLIMPSE, bear).until_cast();
    s.advance(2.s());
    s.observe(bear).pos.assert_within(
        arena_east(600),
        Interval::data("back where it was", fx(0)..=fx(60)),
    );
}
