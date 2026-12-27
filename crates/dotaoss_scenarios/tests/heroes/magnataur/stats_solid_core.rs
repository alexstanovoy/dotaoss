//! Base stats, Universal damage growth, Q16.16 precision, and Solid Core innate
//! (`magnataur_solid_core`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn magnataur_base_stats_level_1_and_per_level_growth() {
    // Base: Universal, STR 24 + 3.1, AGI 14 + 2.2, INT 20 + 2.1, armor 1, dmg 31..39 (mid 35), MS 305.
    // L1: HP 200+24*20=680, MP 75+20*12=315, ARM 1+14/6=3.333333, DMG 35+floor(58*0.45)=61.
    // L10: STR 51.9, AGI 33.8, INT 38.9 -> HP 1220, MP 531.
    // L11: STR 55.0, INT 41.0 -> HP 1300, MP 567.
    // L20: STR 82.9, AGI 55.8, INT 59.9 -> HP 1840, MP 783, DMG 124.
    // L30: STR 113.9, AGI 77.8, INT 80.9 -> HP 2460, MP 1035, DMG 157.
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(magnus).max_hp.assert_eq(680);
    s.observe(magnus).max_mana.assert_eq(315);
    s.observe(magnus).move_speed.assert_eq(fx(305));
    s.observe(magnus).attack_damage.assert_eq(61);
    s.observe(magnus).armor.assert_eq(Fixed::from_ratio(20, 6));

    s.hero(magnus).level(10);
    s.advance(100.ms());
    s.observe(magnus).max_hp.assert_eq(1220);
    s.observe(magnus).max_mana.assert_eq(531);

    s.hero(magnus).level(11);
    s.advance(100.ms());
    s.observe(magnus).max_hp.assert_eq(1300);
    s.observe(magnus).max_mana.assert_eq(567);

    s.hero(magnus).level(20);
    s.advance(100.ms());
    s.observe(magnus).max_hp.assert_eq(1840);
    s.observe(magnus).max_mana.assert_eq(783);
    s.observe(magnus).attack_damage.assert_eq(124);

    s.hero(magnus).level(30);
    s.advance(100.ms());
    s.observe(magnus).max_hp.assert_eq(2460);
    s.observe(magnus).max_mana.assert_eq(1035);
    s.observe(magnus).attack_damage.assert_eq(157);
}

#[test]
fn magnataur_universal_damage_floors_attributes_at_l10() {
    // Universal damage scaling: live Dota 7029 computes L10 Magnus midpoint attack_damage = 90
    // (35 + floor(floor(124.6)*0.45) = 35 + 55 = 90). L1 (61), L20 (124), and L30 (157) match
    // in both.
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // Controls: L1 = 61, L20 = 124, L30 = 157 in both engines.
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "L1 Magnus control attack_damage = 61",
        61..=61,
    ));

    s.hero(magnus).level(10);
    s.advance(100.ms());
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "L10 Magnus exact midpoint attack_damage = 90",
        90..=90,
    ));

    s.hero(magnus).level(20);
    s.advance(100.ms());
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "L20 Magnus control attack_damage = 124",
        124..=124,
    ));

    s.hero(magnus).level(30);
    s.advance(100.ms());
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "L30 Magnus control attack_damage = 157",
        157..=157,
    ));
}

#[test]
fn magnataur_exact_l20_and_l30_armor_q16_precision() {
    // AGI 14 + 2.2/lvl:
    // - L1 control: 1 + 14/6 = 3.333333 (exact in both engines).
    // - L20 (+19 * 2.2 = 41.8 -> AGI 55.8): 1 + 55.8/6 = 10.3 (live 10.300003, its float32 sum a little high).
    // - L30 (+29 * 2.2 = 63.8 -> AGI 77.8): 1 + 77.8/6 = 13.966667 (live 13.966666).
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(magnus).armor.assert_in(Interval::data(
        "L1 Magnus control armor 1+14/6 = 3.333333",
        Fixed::from_raw(218_452)..=Fixed::from_raw(218_455),
    ));

    s.hero(magnus).level(20);
    s.advance(100.ms());
    s.observe(magnus)
        .armor
        .assert_ratio(103, 10, "L20 Magnus armor 1 + 55.8/6 = 10.3");

    s.hero(magnus).level(30);
    s.advance(100.ms());
    s.observe(magnus).armor.assert_in(Interval::data(
        "L30 Magnus exact armor 1+77.8/6 = 13.96667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(915_319)..=Fixed::from_raw(915_320),
    ));
}

#[test]
fn magnataur_solid_core_innate_reports_level_1_at_spawn() {
    // Solid Core (`magnataur_solid_core`) is an innate active at level 1 from spawn.
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: unlearned Shockwave is level 0 in both engines.
    s.observe(magnus).ability(Ab::SHOCKWAVE).level.assert_eq(0);
    // Innate Solid Core reports level 1 at spawn on live Dota 7029.
    s.observe(magnus).ability(Ab::SOLID_CORE).level.assert_eq(1);
}

#[test]
fn solid_core_slow_resist_force_staff_concussive_grenade_and_break() {
    // Solid Core:
    // - 24% + 1%/lvl slow resistance: at L10 (34%), R4 Crystal Nova (-50% slow) -> -33% effective MS
    //   (305 * 67/100 = 204.35).
    // - 50% knockback reduction: Force Staff pushes 300u instead of 600u (CM stands north of the
    //   push lane so nothing blocks Magnus's landing!); Sniper Concussive Grenade pushes Magnus
    //   237.5u vs allied Sven 475u.
    // - Break disables BOTH slow resistance (full -50% -> 152.5 MS) and knockback reduction (600u).
    let (mut s, [magnus, sven, cm, sniper]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-300)
            .facing(arena_east(500))
            .level(10),
        Seat::rad(HeroId::SVEN).offset(-100, 300).level(10),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(-300, 200)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 4)
            .item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::SNIPER)
            .offset(-300, 300)
            .level(10)
            .shard(),
    ])
    .passive()
    .build();

    // 1. L10 Solid Core 34% slow resistance against R4 Crystal Nova (-50% slow -> -33% effective).
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_offset(-300, 0))
        .until_cast();
    s.advance(100.ms());
    s.observe(magnus)
        .move_speed
        .assert_eq(Fixed::from_int(305).mul_ratio(67, 100));

    // 2. Force Staff knockback halved: Magnus at (-300, 0) facing east -> pushed 300u east to (0, 0)!
    s.hero(cm)
        .use_item_on(ItemId::FORCE_STAFF, magnus)
        .until_cast();
    s.advance(1.s());
    s.observe(magnus).pos.assert_within(
        arena_offset(0, 0),
        Interval::data(
            "Solid Core halves Force Staff push (600 * 0.5 = 300u east)",
            fx(0)..=fx(15),
        ),
    );

    // 3. Break disables BOTH slow resistance and knockback reduction (full -50% MS and 600u push).
    s.advance(5.s());
    s.hero(magnus).at(arena_offset(-300, 0));
    s.hero(cm).refresh();
    s.apply_silver_edge_break(magnus);
    s.observe(magnus).broken.assert_true();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_offset(-300, 0))
        .until_cast();
    s.advance(100.ms());
    s.observe(magnus)
        .move_speed
        .assert_eq(Fixed::from_int(305).mul_ratio(50, 100));

    s.hero(cm)
        .use_item_on(ItemId::FORCE_STAFF, magnus)
        .until_cast();
    s.advance(1.s());
    s.observe(magnus).pos.assert_within(
        arena_offset(300, 0),
        Interval::data(
            "Broken Magnus takes full 600u Force Staff push east",
            fx(0)..=fx(15),
        ),
    );

    // 4. After Break ends, test Sniper Shard Concussive Grenade at (0, 300):
    //    Sven at (-100, 300) pushed 475u west -> (-575, 300);
    //    Magnus at (+100, 300) pushed 237.5u east -> (+337.5, 300)!
    s.advance(4.s());
    s.observe(magnus).broken.assert_false();
    s.hero(magnus).at(arena_offset(100, 300));
    s.advance(100.ms());
    s.hero(sniper)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_offset(0, 300))
        .until_cast();
    s.advance(1.2.s());
    s.observe(sven).pos.assert_within(
        arena_offset(-575, 300),
        Interval::data(
            "Sven takes full 475u Concussive Grenade knockback west",
            fx(0)..=fx(20),
        ),
    );
    s.observe(magnus).pos.assert_within(
        arena_offset(338, 300),
        Interval::data(
            "Solid Core halves Concussive Grenade knockback (237.5u east)",
            fx(0)..=fx(20),
        ),
    );
}

#[test]
fn magnataur_l10r_mana_regen_talent_increases_mana_recovery() {
    // L10R (TalentSlot::of::<1>()) grants +1.5 MP/s regen: compare same Magnus before vs after taking L10R!
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .learn(Ab::SHOCKWAVE, 4),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // 1. Bare L10 Magnus spends 100 mana, waits 4.0s -> ~441 mana (531 - 100 + 4*2.4 = 440.6).
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_offset(400, 0))
        .until_cast();
    s.advance(4.s());
    s.observe(magnus).mana.assert_in(Interval::data(
        "Bare L10 Magnus mana after 100 spend + 4.0s regen (~441)",
        439..=443,
    ));

    // 2. Take L10R (+1.5 MP/s -> 3.9/s), refresh, spend 100 mana, wait 4.0s -> ~447 mana (+6 more)!
    s.hero(magnus).talent(TalentSlot::of::<1>()).refresh();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_offset(400, 0))
        .until_cast();
    s.advance(4.s());
    s.observe(magnus).mana.assert_in(Interval::data(
        "L10R (+1.5 MP/s) Magnus mana after 100 spend + 4.0s (~447)",
        445..=449,
    ));
}

#[test]
fn solid_core_does_not_halve_self_or_ally_force_staff() {
    // Solid Core halves enemy Force Staff pushes on Magnus (300u), but self-cast and ally-cast
    // Force Staff push him the full 600u.
    let (mut s, [magnus, ally, enemy]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .item("item_force_staff"),
        Seat::rad(HeroId::LION)
            .offset(0, 200)
            .item("item_force_staff"),
        Seat::dire(HeroId::LION)
            .offset(0, -200)
            .item("item_force_staff"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Face Magnus east via a tiny step east before testing Force Staff pushes.
    s.hero(magnus).move_to(arena_east(400));
    s.advance(100.ms());
    s.hero(magnus).at(arena_east(0)).hold();
    s.advance(100.ms());

    // Control: enemy Force Staff push is halved by Solid Core (300u east).
    s.hero(enemy)
        .use_item_on("item_force_staff", magnus)
        .until_cast();
    s.advance(800.ms());
    s.observe(magnus).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Control: enemy Force Staff halved to 300u east",
            fx(0)..=fx(20),
        ),
    );

    // Self-cast Force Staff pushes Magnus the full 600u (300 -> 900 east).
    s.hero(magnus)
        .use_item_on("item_force_staff", magnus)
        .until_cast();
    s.advance(800.ms());
    s.observe(magnus).pos.assert_within(
        arena_east(900),
        Interval::data(
            "Self-cast Force Staff pushes full 600u east (300 -> 900)",
            fx(0)..=fx(20),
        ),
    );

    // Ally-cast Force Staff also pushes Magnus the full 600u (0 -> 600 east).
    s.hero(magnus).at(arena_east(0)).hold();
    s.advance(100.ms());
    s.hero(ally)
        .use_item_on("item_force_staff", magnus)
        .until_cast();
    s.advance(800.ms());
    s.observe(magnus).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Ally-cast Force Staff pushes full 600u east (0 -> 600)",
            fx(0)..=fx(20),
        ),
    );
}
