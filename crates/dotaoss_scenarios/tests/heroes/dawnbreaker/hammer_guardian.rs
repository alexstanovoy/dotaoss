//! Celestial Hammer (`dawnbreaker_celestial_hammer`), Converge (`dawnbreaker_converge`),
//! Solar Guardian (`dawnbreaker_solar_guardian`), and Land (`dawnbreaker_land`) tests
//! for Dawnbreaker (`npc_dota_hero_dawnbreaker`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;
use dotaoss_proto::Team;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;

#[test]
fn celestial_hammer_ranks_damage_return_converge_cap_root_burn_slow_and_talents() {
    // Celestial Hammer: mana 100/110/120/130, CD 18/16/14/12s, range 700/900/1100/1300
    // (+80% L25L -> 2340), hammer_damage 50/80/110/140 (+40% L15R -> 196),
    // burn_damage 20/30/40/50 DPS (+40% L15R -> 70 DPS), move_slow 24/28/32/36% (Basic-dispellable),
    // L10L targets_allies grants ally +24/28/32/36% MS (0 heal).
    // Target: L1 Sven (MR 27% -> keep 0.73):
    //   R1 outbound: 50 * 0.73 = 36.5 -> 37; R4 outbound: 140 * 0.73 = 102.2 -> 102
    //   R4 + L15R (+40% = 196): 196 * 0.73 = 143.1 -> 143!
    let (mut s, [db, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(25)
            .learn(Ab::CELESTIAL_HAMMER, 1),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(250, 0)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(500)
            .items(["item_heart", "item_heart"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R1 outbound hit (37), CD 18s, Root disables Converge!
    let m1 = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.observe(db)
        .ability(Ab::CELESTIAL_HAMMER)
        .cooldown
        .assert_in(Interval::data("R1 Hammer CD 18s", 17.4.s()..=18.1.s()));
    s.advance(600.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_in(Interval::data("R1 Hammer outbound dmg 37", 35..=39));

    // Root blocks Converge!
    s.hero(foe).control(db, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.hero(db).try_cast(Ab::CONVERGE).allow_rejected();
    s.advance(200.ms());
    s.observe(db).pos.assert_within(
        ARENA_WEST,
        Interval::data("Rooted DB cannot Converge", fx(0)..=fx(16)),
    );
    s.wait_status_end(db, StatusFlags::ROOTED);
    s.advance(2.2.s());

    // 2. R1 Converge movement capped at hammer cast range (700u) when DB is 1500u away from hammer!
    s.hero(db).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.advance(700.ms());
    s.hero(db).at(arena_offset(1400, 0)).hold();
    s.advance(100.ms());
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    s.advance(1.5.s());
    // 1400 -> hammer at 700 (distance 700 -> midpoint 1050, travel 350u!).
    s.observe(db).pos.assert_within(
        arena_east(1050),
        Interval::data("Converge pulls DB to midpoint 1050", fx(0)..=fx(40)),
    );

    // 3. R4 + L10L (ally MS +36% -> 325*1.36 = 442) + L15R (+40% dmg -> 143 outbound) + fire trail slow (-36% -> 208) + Basic dispel!
    s.hero(db)
        .learn(Ab::CELESTIAL_HAMMER, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_offset(400, 0))
        .hold()
        .refresh_hero(true, true);
    s.hero(ally).at(arena_offset(250, 90)).hold();
    s.advance(100.ms());

    let m4 = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.observe(db)
        .ability(Ab::CELESTIAL_HAMMER)
        .cooldown
        .assert_in(Interval::data("R4 Hammer CD 12s", 11.4.s()..=12.1.s()));
    s.advance(400.ms());
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_in(Interval::data(
            "R4 + L15R (+40%) Hammer outbound dmg 143",
            139..=147,
        ));

    // Converge pulls DB across ally (250, 90) and leaves fire trail!
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    s.advance(500.ms());
    // Ally on L10L fire trail gains +36% MS (325 * 1.36 = 442)!
    s.observe(ally).move_speed.assert_eq(fx(442));
    // Enemy hit by return hammer + fire trail takes burn damage and -36% slow (325*0.64 = 208)!
    s.hero(foe).at(arena_offset(250, -90)).hold();
    s.advance(300.ms());
    s.observe(foe).move_speed.assert_eq(fx(208));
    // The return hit, the trail burn and its inflictor are pinned by
    // `celestial_hammer_fire_trail_burn_is_dealt_by_converge` and
    // `converge_trail_burns_enemy_on_hammer_path_during_return`.
}

#[test]
fn celestial_hammer_bkb_outbound_damage_and_fire_trail_slow_check() {
    // Outbound Hammer hits BKB enemy for 40% Magical dmg (140 * 0.73 * 0.40 = 41).
    // Check whether Celestial Hammer fire trail slow is blocked by BKB (MS stays 325)!
    let (mut s, [db, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(12)
            .learn(Ab::CELESTIAL_HAMMER, 4),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_out = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(650))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_out, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_in(Interval::data("R4 Hammer outbound vs BKB = 41", 39..=44));

    // Converge creates fire trail right under BKB Sven -> MS stays 325 (BKB blocks slow!).
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    s.advance(500.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));
}

#[test]
fn solar_guardian_ranks_solo_cast_channel_pulses_landing_stun_bkb_and_cancel() {
    // Solar Guardian: mana 150/200/250, CD 110/100/90s (-20s L15L -> 70s), channel 1.7s,
    // airtime 0.8s, pulse_interval 0.5s, base_damage 30/50/70, base_heal 45/70/95,
    // land_damage 130/160/190, land_stun 1.2/1.4/1.6s, radius 500 (+150 L20R -> 650).
    // 1. Solo cast around self (no ally needed) pulses damage and lands.
    // 2. Airborne flags: debuff_immune, silenced, muted, stunned, !invisible.
    // 3. Interrupting channel before takeoff cancels flight and landing (no stun/land dmg).
    // 4. L15L (-20s CD -> 70s) & L20R (+150 radius -> 650u hits foe at 600u!).
    let (mut s, [db, ally, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(600)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::SVEN).level(1).east(850).items([
            "item_black_king_bar",
            "item_heart",
            "item_heart",
        ]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(1200)
            .item("item_heart"),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R3 cast on ally at east(600) (foe at 850 = 250u from center, far_foe at 1200 = 600u > 500u):
    //    Channel 1.7s + airtime 0.8s = 2.5s total!
    s.set_hp(ally, 500);
    let ally_hp0 = s.observe(ally).hp;
    let m1 = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(600));
    // At t=2.0s (during 0.8s airtime after 1.7s channel): check airborne flags & CD!
    s.advance(2.0.s());
    s.observe(db)
        .ability(Ab::SOLAR_GUARDIAN)
        .cooldown
        .assert_in(Interval::data(
            "R3 Solar Guardian CD 90s (~88s left)",
            86.5.s()..=89.5.s(),
        ));
    s.observe(db).debuff_immune.assert_true();
    s.observe(db).silenced.assert_true();
    s.observe(db).muted.assert_true();
    s.observe(db).stunned.assert_true();
    s.observe(db).invisible.assert_false();
    // Wait for landing (t=2.8s): DB lands adjacent to ally at east(600), foe is stunned & damaged, far_foe untouched!
    s.advance(800.ms());
    s.observe(db).pos.assert_within(
        arena_east(600),
        Interval::data("DB lands adjacent to ally east(600)", fx(0)..=fx(100)),
    );
    s.observe(foe).stunned.assert_true();
    s.observe(far_foe).stunned.assert_false();
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_eq(0);
    // R3 pulses (5 * 70*0.73 = 255) + land (190*0.73 = 139) = ~394 (4..6 pulses + land)!
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_in(Interval::data(
            "R3 Solar Guardian pulses + land dmg on foe",
            330..=460,
        ));
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "R3 Solar Guardian heals ally (5 * 95 = ~475)",
        360..=580,
    ));
    s.wait_status_end(foe, StatusFlags::STUNNED);

    // 2. Interrupting channel with Stun cancels takeoff & landing!
    s.hero(db).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    let m_int = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(600));
    s.advance(500.ms());
    s.hero(foe).control(db, ControlKind::Stun, 1.s());
    s.advance(2.5.s());
    s.observe(db).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Stunned channel cancels Solar Guardian takeoff",
            fx(0)..=fx(24),
        ),
    );
    s.observe(foe).stunned.assert_false();
    // Only 1-2 pulses landed before stun (far below full land dmg).
    s.observe_damage_since(m_int, foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_in(Interval::data(
            "Cancelled channel deals only early pulse(s)",
            40..=160,
        ));

    // 3. L15L (-20s CD -> 70s) + L20R (+150 radius -> 650u hits far_foe at 600u!).
    s.hero(db)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_rad = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(600));
    s.advance(2.8.s());
    s.observe(db)
        .ability(Ab::SOLAR_GUARDIAN)
        .cooldown
        .assert_in(Interval::data(
            "R3 + L15L Solar Guardian CD 70s (~67s left)",
            66.0.s()..=69.0.s(),
        ));
    s.observe(far_foe).stunned.assert_true();
    s.observe_damage_since(m_rad, far_foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_in(Interval::data(
            "L20R 650u Solar Guardian hits far_foe at 600u",
            330..=460,
        ));
    // Let forced daytime expire so it never bleeds into a batch sibling.
    s.advance(9.5.s());
}

#[test]
fn solar_guardian_starts_cooldown_immediately_on_channel_start() {
    let (mut s, [db, _ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::rad(HeroId::SVEN)
            .east(400)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN)
            .east(550)
            .item("item_vitality_booster"),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // At t=200ms (after 0.1s cast point, during 1.7s channel): first pulse hit and 90s CD started.
    let mk = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(400));
    s.advance(200.ms());
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_in(Interval::data("Channel started & first pulse hit", 45..=60));
    s.observe(db)
        .ability(Ab::SOLAR_GUARDIAN)
        .cooldown
        .assert_in(Interval::data(
            "R3 Solar Guardian CD started on channel start",
            88.5.s()..=90.1.s(),
        ));
    s.hero(db).stop();
    s.advance(9.5.s());
}

#[test]
fn solar_guardian_land_stun_pierces_bkb() {
    // Non-Scepter Solar Guardian: lands in 2.5s (1.7s channel + 0.8s airtime),
    // landing stun PIERCES BKB (`pierces_immunity: true`), Magical damage deals 40% (~182)!
    let (mut s, [db, _ally, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::rad(HeroId::SVEN)
            .east(400)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(550).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(400));
    s.advance(2.8.s());
    s.observe(db)
        .has_effect(Ef::SOLAR_GUARDIAN_AIR)
        .assert_false();
    s.observe(db).pos.assert_within(
        arena_east(400),
        Interval::data("DB landed adjacent to ally east(400)", fx(0)..=fx(100)),
    );
    s.observe(bkb_foe).stunned.assert_true();
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_in(Interval::data(
            "BKB target takes 40% Solar Guardian Magical dmg (~182)",
            140..=220,
        ));
    s.advance(9.5.s());
}

#[test]
fn solar_guardian_scepter_does_not_extend_airtime_in_742a() {
    // Live Dota 7029: with Aghanim's Scepter, Solar Guardian still completes in 2.5s (1.7s channel
    // + 0.8s airtime) and lands at east(400) by t=2.8s, stunning bkb_foe!
    let (mut s, [db, _ally, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::SVEN)
            .east(400)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(550).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Solar Guardian enters airborne state at t=2.0s.
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(400));
    s.advance(2.0.s());
    s.observe(db)
        .has_effect(Ef::SOLAR_GUARDIAN_AIR)
        .assert_true();

    // At t=2.8s she has landed at east(400) and stunned bkb_foe.
    s.advance(800.ms());
    s.observe(db)
        .has_effect(Ef::SOLAR_GUARDIAN_AIR)
        .assert_false();
    s.observe(db).pos.assert_within(
        arena_east(400),
        Interval::data("Scepter DB lands in 2.5s in Dota 7.42a", fx(0)..=fx(100)),
    );
    s.observe(bkb_foe).stunned.assert_true();
    s.advance(9.5.s());
}

#[test]
fn solar_guardian_solo_cast_without_ally() {
    // Solo Dawnbreaker (no ally hero) can cast Solar Guardian around herself, pulsing and landing!
    let (mut s, [db, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(220)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // The pulse count and landing damage are pinned by
    // `solar_guardian_solo_cast_lands_six_pulses_and_landing_damage`.
    let m = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(100));
    s.advance(300.ms());
    // First R3 pulse (70 * 0.73 MR = 51.1 -> 52) hits as the channel starts.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_eq(52);
    s.advance(2.5.s());
    s.observe(foe).stunned.assert_true();
    s.advance(9.5.s());
}

#[test]
fn solar_guardian_solo_cast_lands_six_pulses_and_landing_damage() {
    // R3: base_damage 70 per 0.5s pulse, land_damage 190, on L1 Sven (MR 27%): 52 per pulse
    // (70 * 0.73 = 51.1, rounded up per hit) and 139 on landing (190 * 0.73 = 138.7).
    // Live Dota 7029 logs 52 / 104 / 104 / 156 / 156 / 208 / 260 / 260 / 451 every 0.3s.
    let (mut s, [db, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(220)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(100));
    s.advance(300.ms());
    // Control: the first pulse lands as the channel starts.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_eq(52);
    s.advance(2.7.s());
    s.observe(db)
        .has_effect(Ef::SOLAR_GUARDIAN_AIR)
        .assert_false();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SOLAR_GUARDIAN)
        .assert_eq(451);
    s.advance(9.5.s());
}

#[test]
fn celestial_hammer_fire_trail_burn_is_dealt_by_converge() {
    // R4 + L15R burn (50 * 1.4 = 70 DPS, 0.5s interval) on L1 Sven (MR 27%).
    let (mut s, [db, _ally, foe]) = converge_trail_arena();
    let m_burn = converge_onto_trail(&mut s, db, foe);
    // Control: the trail burns Sven for 52 over 1.3s.
    s.observe_damage_since(m_burn, foe).assert_eq(52);
    s.observe_damage_since(m_burn, foe)
        .by_ability(Ab::CONVERGE)
        .assert_eq(52);
    s.observe_damage_since(m_burn, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_eq(0);
}

#[test]
fn converge_trail_burns_enemy_on_hammer_path_during_return() {
    let (mut s, [db, _ally, foe]) = converge_trail_arena();
    let m_out = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.advance(400.ms());
    // Control: R4 + L15R outbound hit (196 * 0.73 = 143.1 -> 144).
    s.observe_damage_since(m_out, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_eq(144);
    let m_ret = s.checkpoint();
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    // The first burn comes a tick after the cast, and the second half a second after that.
    s.advance(550.ms());
    // Control: the returning hammer hits Sven again for 144.
    s.observe_damage_since(m_ret, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_eq(144);
    // 2 burn ticks (26 + 26) on top of the return hit.
    s.observe_damage_since(m_ret, foe).assert_eq(196);
}

/// Night arena for the Converge trail: L25 Dawnbreaker with R4 Celestial Hammer and its
/// L10L (ally MS), L15R (+40% damage), L20R and L20L talents, an allied Sven on the path and an
/// enemy Sven 400u east, right under the hammer's outbound path.
fn converge_trail_arena() -> (TestServer, [dotaoss_testkit::SeatHandle; 3]) {
    let (mut s, heroes) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(25)
            .learn(Ab::CELESTIAL_HAMMER, 4),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(250, 90)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .items(["item_heart", "item_heart"]),
    ])
    .night()
    .passive()
    .build();
    s.hero(heroes[0])
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    (s, heroes)
}

/// Throws the hammer past `foe`, converges, then moves `foe` onto the trail (250, -90) and
/// returns the checkpoint opened there, 1.3s before the caller reads it.
fn converge_onto_trail(
    s: &mut TestServer,
    db: dotaoss_testkit::SeatHandle,
    foe: dotaoss_testkit::SeatHandle,
) -> dotaoss_testkit::Checkpoint {
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.advance(400.ms());
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    s.advance(500.ms());
    s.hero(foe).at(arena_offset(250, -90)).hold();
    let m_burn = s.checkpoint();
    s.advance(300.ms());
    // On the trail: R4 fire trail slow -36% (325 * 0.64 = 208).
    s.observe(foe).move_speed.assert_eq(fx(208));
    s.advance(1.0.s());
    m_burn
}

#[test]
fn solar_guardian_flies_whatever_dawnbreaker_is_ordered_while_she_channels() {
    // Live, `modifier_dawnbreaker_solar_guardian_disable` holds her through the 1.7 s of the
    // channel and the 0.8 s of the flight: stop, hold, move, attack and another cast given
    // 0.6 s into it all leave her channelling, and she lands 2.5 s after the cast.
    let (mut s, [db, _ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::rad(HeroId::SVEN).east(1000),
        Seat::dire(HeroId::SVEN).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let landing = || Interval::data("the spot and the hulls of who stands by it", fx(0)..=fx(60));

    // Control: left alone, she lands where she aimed.
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(700));
    s.advance(3.2.s());
    s.observe(db).pos.assert_within(arena_east(700), landing());

    // Live: she lands there again. dotaoss: she stands where she was.
    s.hero(db).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.advance(500.ms());
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(700));
    s.advance(600.ms());
    s.hero(db).stop();
    s.advance(2.6.s());
    s.observe(db).pos.assert_within(arena_east(700), landing());
}

#[test]
fn solar_guardian_landing_leaves_an_ally_where_he_stands() {
    let (mut s, [db, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::rad(HeroId::SVEN).east(700),
        Seat::dire(HeroId::SVEN).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, arena_east(700));
    s.advance(3.2.s());
    // Control: she has landed on him.
    s.observe(db).pos.assert_within(
        arena_east(700),
        Interval::data("the two hulls and a step", fx(0)..=fx(60)),
    );
    s.observe(ally).pos.assert_eq(arena_east(700));
}

#[test]
fn converge_pull_completes_through_earth_spike_stun() {
    // Live Dota 7.42a: a standard stun (Lion Earth Spike) landing mid-Converge stuns Dawnbreaker
    // without cancelling her pull to the hammer midpoint.
    let (mut s, [db, lion]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .at(arena_east(-300))
            .level(25)
            .learn(Ab::CELESTIAL_HAMMER, 4)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LION)
            .level(18)
            .offset(100, 120)
            .learn(Ab::EARTH_SPIKE, 4)
            .items(["item_heart"; 2]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: uninterrupted Converge from east(-300) toward a 2340u throw pulls Dawnbreaker
    // to ~870u east (midpoint, 1170u traveled).
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(2040))
        .until_cast();
    s.advance(950.ms());
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    s.advance(1.5.s());
    s.observe(db).pos.assert_within(
        arena_east(870),
        Interval::data(
            "uninterrupted L25L Converge reaches hammer midpoint (~870u)",
            fx(0)..=fx(120),
        ),
    );

    // Reset, repeat the throw, and cast Earth Spike as Converge begins: Dawnbreaker is stunned
    // by Earth Spike yet still completes the pull to the ~870u midpoint.
    s.hero(db)
        .at(arena_east(-300))
        .hold()
        .refresh_hero(true, true);
    s.hero(lion)
        .at(arena_offset(100, 120))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(2040))
        .until_cast();
    s.advance(950.ms());
    s.hero(db).cast(Ab::CONVERGE);
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, db);
    s.advance(1.5.s());
    s.observe(db).stunned.assert_true();
    s.observe(db).pos.assert_within(
        arena_east(870),
        Interval::data(
            "stunned Converge still completes to hammer midpoint (~870u)",
            fx(0)..=fx(120),
        ),
    );
}

#[test]
fn celestial_hammer_throw_range_scales_with_aether_lens() {
    // Rank 4 Celestial Hammer base range is 1300u (hammer radius 200u reaches ~1500u).
    // Aether Lens (+200 cast range) extends throw distance to 1500u, reaching an enemy at 1560u
    // while still missing an enemy at 1760u.
    let (mut s, [db, near_foe, lens_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::CELESTIAL_HAMMER, 4),
        Seat::dire(HeroId::AXE).east(1250).items(["item_heart"; 2]),
        Seat::dire(HeroId::AXE).east(1560).items(["item_heart"; 2]),
        Seat::dire(HeroId::AXE).east(1760).items(["item_heart"; 2]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control without Aether Lens: hits near_foe (1250u) and misses lens_foe (1560u).
    let m0 = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(1800))
        .until_cast();
    s.advance(1.3.s());
    s.observe_damage_since(m0, near_foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_in(Interval::data(
            "R4 hammer hits 1250u (140 * 0.7275 = 101.85)",
            98..=105,
        ));
    s.observe_damage_since(m0, lens_foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_eq(0);

    // Wait for hammer return, equip Aether Lens (+200 cast range), and throw east again:
    // hammer now reaches lens_foe at 1560u while still missing far_foe at 1760u.
    s.advance(2.5.s());
    s.hero(db).item("item_aether_lens").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(1800))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m1, lens_foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_in(Interval::data(
            "R4 hammer + Aether Lens hits 1560u",
            98..=105,
        ));
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_eq(0);
}

/// Calls Lone Druid's bear, disarmed, to `at`.
fn bear_at(s: &mut TestServer, druid: SeatHandle, at: dotaoss_proto::Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).disarm_self(60.s());
    s.unit(bear).at(at).hold();
    bear
}

/// Tooltip: each pulse heals allies. Dota heals every allied unit, two pulses of 95 in 0.7 s.
#[test]
#[ignore = "pv3 RED: Solar Guardian heals heroes alone"]
fn solar_guardian_heals_allied_creeps_and_a_spirit_bear() {
    let (mut s, [dawn, druid]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::SOLAR_GUARDIAN, 3),
        Seat::rad(HeroId::LONE_DRUID).east(200).level(10),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, arena_offset(100, 150));
    let creep = s.spawn_demo_melee_creep(dawn, Team::Radiant, arena_offset(100, -150));
    s.unit(creep).hold();
    s.set_hp(bear, 100);
    s.set_hp(creep, 100);
    s.hero(dawn)
        .cast_on(Ab::SOLAR_GUARDIAN, arena_east(50))
        .until_cast();
    s.advance(700.ms());
    s.observe(creep).hp.assert_eq(290);
    s.observe(bear)
        .hp
        .assert_in(Interval::data("100 + 2 * 95 and its regen", 290..=300));
}

/// Dota's hammer flies on to where it was thrown though Dawnbreaker has died: 140 on Lina.
#[test]
#[ignore = "pv3 RED: Celestial Hammer vanishes as Dawnbreaker dies"]
fn celestial_hammer_flies_on_after_dawnbreaker_dies() {
    let (mut s, [dawn, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::CELESTIAL_HAMMER, 4),
        Seat::dire(HeroId::LINA).east(1000).level(10),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(dawn)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(1250))
        .until_cast();
    s.advance(100.ms());
    s.hero(dawn).suicide();
    s.advance(1.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::CELESTIAL_HAMMER)
        .assert_in(Interval::data("140 on a level 10 Lina", 92..=96));
}
