//! What a soul out in Nothl Projection takes along of its body's items and attributes, and what
//! its body takes back: cooldowns, charges, the Town Portal Scroll, Refresher Orb, Black King Bar.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

use super::nothl_soul;

const WAND: &str = "item_magic_wand";
const URN: &str = "item_urn_of_shadows";
const SCROLL: &str = "item_tpscroll";
const BKB: &str = "item_black_king_bar";
const FOUNTAIN: Vec2 = Vec2::from_ints(2200, 2200);

/// A Dazzle of level 18 who knows everything and carries `items`, with a Lina `lina_x` to his east.
fn dazzle_with(items: &[&str], lina_x: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut dazzle = Seat::rad(HeroId::DAZZLE).level(18).skills(&[
        (Ab::POISON_TOUCH, 4),
        (Ab::SHALLOW_GRAVE, 4),
        (Ab::NOTHL_PROJECTION, 3),
    ]);
    for item in items {
        dazzle = dazzle.item(*item);
    }
    let lina = Seat::dire(HeroId::LINA)
        .east(lina_x)
        .level(6)
        .learn(Ab::DRAGON_SLAVE, 1);
    TestServer::arena([dazzle, lina]).passive().build()
}

/// Sends the soul of `dazzle` 250 to his east and lets it come to a stand.
fn project(s: &mut TestServer, dazzle: SeatHandle) -> UnitHandle {
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    let soul = nothl_soul(s, dazzle);
    s.advance(1.2.s());
    soul
}

fn call_back(s: &mut TestServer, soul: UnitHandle, dazzle: SeatHandle) {
    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_effect_end(dazzle, Ef::NOTHL_PROJECTION_BODY);
    s.advance(100.ms());
}

/// Has `lina` cast Dragon Slave away from everybody, `times` over.
fn cast_nearby(s: &mut TestServer, lina: SeatHandle, away: Vec2, times: u8) {
    for _ in 0..times {
        s.hero(lina)
            .refresh_hero(true, true)
            .cast_on(Ab::DRAGON_SLAVE, away)
            .until_cast();
        s.advance(100.ms());
    }
}

#[test]
fn nothl_projection_soul_waits_on_the_town_portal_scroll_its_body_read() {
    let (mut s, [dazzle, _]) = dazzle_with(&[], 1500);
    s.hero(dazzle)
        .item(SCROLL)
        .refresh_hero(true, true)
        .use_item_on(SCROLL, FOUNTAIN)
        .until_cast();
    s.advance(300.ms());
    s.hero(dazzle).stop();
    s.advance(100.ms());
    let owed = s.observe(dazzle).item(SCROLL).cooldown;
    owed.assert_in(Interval::data("80s, used 0.4s ago", 79.5.s()..=79.8.s()));
    let soul = project(&mut s, dazzle);
    s.observe(soul)
        .item(SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "the scroll's wait, some 2 s further on",
            owed.value() - 3.s()..=owed.value(),
        ));
}

#[test]
fn nothl_projection_return_leaves_the_scroll_and_the_cooldown_the_soul_used() {
    let (mut s, [dazzle, _]) = dazzle_with(&[], 1500);
    s.hero(dazzle)
        .item(SCROLL)
        .item(SCROLL)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let soul = project(&mut s, dazzle);
    s.observe(soul).item(SCROLL).charges.assert_eq(3);
    s.unit(soul).use_item_on(SCROLL, FOUNTAIN).until_cast();
    s.advance(3.4.s());
    s.observe(soul).item(SCROLL).charges.assert_eq(2);
    let owed = s.observe(soul).item(SCROLL).cooldown;
    owed.assert_in(Interval::data("80s, used 3.4s ago", 76.5.s()..=76.8.s()));
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle).item(SCROLL).charges.assert_eq(2);
    s.observe(dazzle)
        .item(SCROLL)
        .cooldown
        .assert_in(Interval::data(
            "the soul's wait on the scroll, a second further on",
            owed.value() - 2.s()..=owed.value(),
        ));
}

/// The scroll a soul reads is its body's. Live Dota 7.42a (build 7029) is WRONG about the last one:
/// it carries over what is left in the soul's bag, and of a stack that is gone nothing is left, so
/// the body keeps the scroll, ready to be read again.
#[test]
fn nothl_projection_soul_reads_the_last_scroll_of_its_body() {
    let (mut s, [dazzle, _]) = dazzle_with(&[], 1500);
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(dazzle).item(SCROLL).charges.assert_eq(1);
    let soul = project(&mut s, dazzle);
    s.unit(soul).use_item_on(SCROLL, FOUNTAIN).until_cast();
    s.advance(3.4.s());
    s.observe(soul).item(SCROLL).has.assert_false();
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle)
        .item(SCROLL)
        .has
        .expect_dota_bug(
            "dota-742a-7029-nothl-soul-reads-its-last-scroll-for-free",
            "live Dota 7029 leaves the body the scroll its soul has used up",
        )
        .assert_false();
}

/// A scroll that reaches the body while its soul is out stays: of two and one more the soul reads one.
/// Live Dota 7.42a (build 7029) is WRONG here as it is about a Magic Wand.
#[test]
fn nothl_projection_body_keeps_the_scroll_it_gets_while_its_soul_is_out() {
    let (mut s, [dazzle, _]) = dazzle_with(&[], 1500);
    s.hero(dazzle).item(SCROLL).refresh_hero(true, true);
    s.advance(100.ms());
    let soul = project(&mut s, dazzle);
    s.hero(dazzle).item(SCROLL);
    s.advance(100.ms());
    s.observe(dazzle).item(SCROLL).charges.assert_eq(3);
    s.observe(soul).item(SCROLL).charges.assert_eq(2);
    s.unit(soul).use_item_on(SCROLL, FOUNTAIN).until_cast();
    s.advance(3.4.s());
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle)
        .item(SCROLL)
        .charges
        .expect_dota_bug(
            "dota-742a-7029-nothl-body-loses-the-charges-it-gathers",
            "live Dota 7029 puts the soul's 1 charge in the place of the body's 3",
        )
        .assert_eq(2);
}

/// Lina casts within 1200 of the body and beyond the reach of the soul's Wand. Live Dota 7.42a
/// (build 7029) is WRONG here: the soul's count takes the place of the body's, and the charges the
/// hero's own Wand has gathered in the meantime are lost.
#[test]
fn nothl_projection_body_keeps_the_wand_charges_it_gathers_while_its_soul_is_out() {
    let (mut s, [dazzle, lina]) = dazzle_with(&[WAND], -1100);
    cast_nearby(&mut s, lina, arena_east(-2000), 2);
    s.observe(dazzle).item(WAND).charges.assert_eq(2);
    let soul = project(&mut s, dazzle);
    cast_nearby(&mut s, lina, arena_east(-2000), 3);
    s.observe(dazzle).item(WAND).charges.assert_eq(5);
    s.observe(soul).item(WAND).charges.assert_eq(2);
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle)
        .item(WAND)
        .charges
        .expect_dota_bug(
            "dota-742a-7029-nothl-body-loses-the-charges-it-gathers",
            "live Dota 7029 puts the soul's 2 charges in the place of the body's 5",
        )
        .assert_eq(5);
}

#[test]
fn nothl_projection_return_takes_the_charges_the_soul_spent_off_those_of_its_body() {
    let (mut s, [dazzle, lina]) = dazzle_with(&[WAND], -1100);
    cast_nearby(&mut s, lina, arena_east(-2000), 4);
    let soul = project(&mut s, dazzle);
    s.unit(soul).use_item(WAND).until_cast();
    s.advance(100.ms());
    s.observe(soul).item(WAND).charges.assert_eq(0);
    cast_nearby(&mut s, lina, arena_east(-2000), 3);
    s.observe(dazzle).item(WAND).charges.assert_eq(7);
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle)
        .item(WAND)
        .charges
        .expect_dota_bug(
            "dota-742a-7029-nothl-body-loses-the-charges-it-gathers",
            "live Dota 7029 puts the soul's 0 charges in the place of the body's 7",
        )
        .assert_eq(3);
    s.observe(dazzle)
        .item(WAND)
        .cooldown
        .assert_in(Interval::data(
            "the soul's Wand, 15 s, used some 2 to 4 s ago",
            10.s()..=13.5.s(),
        ));
}

/// A cast both see fills both Wands, and counts once.
#[test]
fn nothl_projection_return_counts_a_cast_both_bodies_saw_once() {
    let (mut s, [dazzle, lina]) = dazzle_with(&[WAND], 600);
    cast_nearby(&mut s, lina, arena_east(1500), 4);
    let soul = project(&mut s, dazzle);
    cast_nearby(&mut s, lina, arena_east(1500), 3);
    s.observe(soul).item(WAND).charges.assert_eq(7);
    s.unit(soul).use_item(WAND).until_cast();
    s.advance(100.ms());
    cast_nearby(&mut s, lina, arena_east(1500), 2);
    s.observe(soul).item(WAND).charges.assert_eq(2);
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle).item(WAND).charges.assert_eq(2);
}

/// A soul's Wand fills by what it sees itself, and what it gathers is its body's in the end.
#[test]
fn nothl_projection_return_brings_the_charges_only_the_soul_gathered() {
    let (mut s, [dazzle, lina]) = dazzle_with(&[WAND], 1350);
    let soul = project(&mut s, dazzle);
    cast_nearby(&mut s, lina, arena_east(2300), 3);
    s.observe(dazzle).item(WAND).charges.assert_eq(0);
    s.observe(soul).item(WAND).charges.assert_eq(3);
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle).item(WAND).charges.assert_eq(3);
}

/// Dazzle with an Urn of Shadows, a Sven 600 to his east, a Lion beside Sven and a Lina behind.
fn dazzle_with_urn() -> (TestServer, [SeatHandle; 4]) {
    TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(18)
            .learn(Ab::NOTHL_PROJECTION, 3)
            .item(URN),
        Seat::dire(HeroId::SVEN).east(600),
        Seat::dire(HeroId::LION).offset(600, 300),
        Seat::dire(HeroId::LINA).east(-400),
    ])
    .passive()
    .build()
}

/// Of the two bodies the nearer to a death has its Urn charged, and the soul brings back its own.
#[test]
fn nothl_projection_soul_nearer_to_a_death_takes_its_urn_charges_and_brings_them_back() {
    let (mut s, [dazzle, sven, lion, _]) = dazzle_with_urn();
    let soul = project(&mut s, dazzle);
    s.kill_credited(dazzle, sven);
    s.wait_death(sven);
    s.advance(100.ms());
    s.observe(dazzle).item(URN).charges.assert_eq(0);
    s.observe(soul).item(URN).charges.assert_eq(2);
    s.unit(soul).use_item_on(URN, lion).until_cast();
    s.advance(100.ms());
    s.observe(soul).item(URN).charges.assert_eq(1);
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle).item(URN).charges.assert_eq(1);
}

/// The hero has 2 charges, his body gathers one of a death beside it, his soul one of another, and
/// spends one: 3 are left. Live Dota 7.42a (build 7029) is WRONG here as it is about a Magic Wand.
#[test]
fn nothl_projection_body_nearer_to_a_death_keeps_its_urn_charge_beside_those_of_its_soul() {
    let (mut s, [dazzle, sven, lion, lina]) = dazzle_with_urn();
    s.kill_credited(dazzle, sven);
    s.wait_death(sven);
    s.advance(100.ms());
    s.observe(dazzle).item(URN).charges.assert_eq(2);
    let soul = project(&mut s, dazzle);
    s.unit(soul).use_item_on(URN, lion).until_cast();
    s.kill_credited(dazzle, lina);
    s.wait_death(lina);
    s.advance(100.ms());
    s.observe(dazzle).item(URN).charges.assert_eq(3);
    s.observe(soul).item(URN).charges.assert_eq(1);
    s.kill_credited(dazzle, lion);
    s.wait_death(lion);
    s.advance(100.ms());
    s.observe(dazzle).item(URN).charges.assert_eq(3);
    s.observe(soul).item(URN).charges.assert_eq(2);
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle)
        .item(URN)
        .charges
        .expect_dota_bug(
            "dota-742a-7029-nothl-body-loses-the-charges-it-gathers",
            "live Dota 7029 puts the soul's 2 charges in the place of the body's 3",
        )
        .assert_eq(3);
}

#[test]
fn nothl_projection_body_rises_from_an_aegis_with_the_waits_and_charges_of_its_soul() {
    let (mut s, [dazzle, lina]) = dazzle_with(&[WAND, "item_blink", "item_aegis"], -1100);
    cast_nearby(&mut s, lina, arena_east(-2000), 5);
    let soul = project(&mut s, dazzle);
    s.unit(soul).cast_on(Ab::SHALLOW_GRAVE, dazzle).until_cast();
    s.unit(soul).use_item(WAND).until_cast();
    s.unit(soul)
        .use_item_on("item_blink", arena_east(400))
        .until_cast();
    s.wait_effect_end(dazzle, Ef::SHALLOW_GRAVE);
    s.kill_credited(lina, dazzle);
    s.wait_death(dazzle);
    s.advance(100.ms());
    s.observe(soul).alive.assert_false();
    s.advance(5.2.s());
    s.observe(dazzle).alive.assert_true();
    s.observe(dazzle).item(WAND).charges.assert_eq(0);
    s.observe(dazzle)
        .item(WAND)
        .cooldown
        .assert_in(Interval::data(
            "the soul's Wand, 15 s, used some 11 s ago",
            3.s()..=5.s(),
        ));
    s.observe(dazzle)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "the soul's Blink Dagger, 15 s, used some 11 s ago",
            3.s()..=5.s(),
        ));
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_in(Interval::data(
            "the soul's Shallow Grave, 18 s, cast some 11 s ago",
            6.s()..=8.s(),
        ));
}

/// The soul carries Refresher Orb at its body's wait and may use it. What that readies is the
/// soul's: the body waits on for the longer of the two, and on the Orb.
#[test]
fn nothl_projection_souls_refresher_orb_readies_the_soul_and_not_its_body() {
    let (mut s, [dazzle, _]) = dazzle_with(&["item_refresher"], 1500);
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_effect(dazzle, Ef::SHALLOW_GRAVE);
    let soul = project(&mut s, dazzle);
    s.observe(soul)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_in(Interval::data(
            "18s, less the soul's 1.2s and the orders' ticks",
            16.4.s()..=16.8.s(),
        ));
    s.unit(soul).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(soul)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_eq(0.ms());
    call_back(&mut s, soul, dazzle);
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_in(Interval::data(
            "the hero's own Shallow Grave, 18 s, still runs",
            12.s()..=16.s(),
        ));
    s.observe(dazzle)
        .item("item_refresher")
        .cooldown
        .assert_in(Interval::data(
            "the soul's Refresher Orb, 180 s",
            177.s()..=180.s(),
        ));
}

/// A soul stays out for the second of `min_duration`. Live Dota 7.42a (build 7029) is WRONG here:
/// Refresher Orb readies End Projection with the rest, and the soul may turn back at once.
#[test]
fn nothl_projection_soul_stays_out_for_its_first_second_whatever_refresher_orb_readies() {
    let (mut s, [dazzle, _]) = dazzle_with(&["item_refresher"], 1500);
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(250))
        .until_cast();
    let soul = nothl_soul(&mut s, dazzle);
    s.advance(200.ms());
    s.unit(soul).use_item("item_refresher").until_cast();
    s.observe(soul)
        .ability(Ab::NOTHL_PROJECTION_END)
        .cooldown
        .expect_dota_bug(
            "dota-742a-7029-nothl-soul-turns-back-early-with-refresher",
            "live Dota 7029 has Refresher Orb ready End Projection within its first second",
        )
        .assert_in(Interval::data(
            "1s, begun 0.2s ago and two orders' ticks",
            700.ms()..=800.ms(),
        ));
    s.advance(1.s());
    s.observe(soul)
        .ability(Ab::NOTHL_PROJECTION_END)
        .cooldown
        .assert_eq(0.ms());
}

/// Making the soul's body raises it to its hero's level, and with that come the attribute points
/// the levels without an ability give by themselves: three by level 18, whatever the hero learned.
#[test]
fn nothl_projection_soul_has_the_attribute_points_of_its_level() {
    let (mut s, [dazzle, _]) = dazzle_with(&[], 1500);
    let soul = project(&mut s, dazzle);
    s.observe(dazzle).max_hp.assert_eq(1360);
    s.observe(dazzle).max_mana.assert_eq(1059);
    s.observe(soul).max_hp.assert_eq(1360 + 6 * 20);
    s.observe(soul).max_mana.assert_eq(1059 + 6 * 12);
}

/// The soul's Black King Bar is a copy of its body's, as worn as that was when the soul went out:
/// after the hero's first use, of 9 s, the soul's lasts 8 s. It wears down the copy alone, and the
/// hero's next lasts 8 s as well.
#[test]
fn nothl_projection_souls_black_king_bar_wears_down_a_copy_of_its_bodys() {
    let (mut s, [dazzle, _]) = dazzle_with(&[BKB], 1500);
    s.hero(dazzle).use_item(BKB).until_cast();
    s.advance(8.6.s());
    s.observe(dazzle).debuff_immune.assert_true();
    s.advance(0.8.s());
    s.observe(dazzle).debuff_immune.assert_false();
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());

    let soul = project(&mut s, dazzle);
    s.unit(soul).use_item(BKB).until_cast();
    s.advance(7.6.s());
    s.observe(soul).debuff_immune.assert_true();
    s.observe(dazzle).debuff_immune.assert_false();
    s.advance(0.8.s());
    s.observe(soul).debuff_immune.assert_false();
    s.wait_effect_end(dazzle, Ef::NOTHL_PROJECTION_BODY);

    s.hero(dazzle).refresh_hero(true, true);
    s.advance(500.ms());
    s.hero(dazzle).use_item(BKB).until_cast();
    s.advance(7.6.s());
    s.observe(dazzle).debuff_immune.assert_true();
    s.advance(0.8.s());
    s.observe(dazzle).debuff_immune.assert_false();
}

/// Over a hundred attacks at one in ten: a soul's Skull Basher never stuns, as a Tempest Double's
/// does not.
#[test]
fn nothl_projection_souls_skull_basher_never_stuns() {
    let (mut s, [dazzle, axe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(25)
            .learn(Ab::NOTHL_PROJECTION, 3)
            .items([
                "item_basher",
                "item_hyperstone",
                "item_hyperstone",
                "item_moon_shard",
                "item_moon_shard",
            ]),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(30)
            .items([ItemId::HEART; 4])
            .held()
            .no_auto_attack(),
    ])
    .build();
    for _ in 0..3 {
        s.hero(dazzle).refresh_hero(true, true);
        s.hero(axe).refresh_hero(true, true);
        s.advance(100.ms());
        let soul = project(&mut s, dazzle);
        let mark = s.checkpoint();
        s.unit(soul).attack(axe);
        for _ in 0..40 {
            s.advance(250.ms());
            s.observe(axe).stunned.assert_false();
        }
        s.observe_damage_since(mark, axe)
            .by_attack()
            .assert_in(Interval::data(
                "over ten hits; how fast is `nothl_projection_soul_attacks_with_the_speed_of_its_moon_shard`'s",
                1000..=4400,
            ));
        s.unit(soul).stop();
        call_back(&mut s, soul, dazzle);
    }
}

/// Past `leash_start` the soul is drawn back by 50 a second and 1.5 for every unit it is over, and
/// a soul walking away stands still where that matches its speed.
#[test]
fn nothl_projection_leash_draws_harder_by_one_and_a_half_for_every_unit() {
    let (mut s, [dazzle, _]) = dazzle_with(&[], -1500);
    let soul = project(&mut s, dazzle);
    s.unit(soul).move_to(arena_east(4000));
    s.advance(7.s());
    s.observe(soul).move_speed.assert_eq(super::fx(305));
    // 1600 and (305 - 50) / 1.5 over: 1770, less the 10 its last tick drew it back.
    s.observe(soul)
        .pos
        .assert_outside(ARENA_WEST, super::fx(1752));
    s.observe(soul).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "the leash holds a walking soul",
            super::fx(0)..=super::fx(1772),
        ),
    );
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
}

#[test]
#[ignore = "pv3 RED: a soul goes out without its body's Moon Shard, where Dota's takes it along and attacks with its 140 speed (live act 524..530 damage; dotaoss 348)"]
fn nothl_projection_soul_attacks_with_the_speed_of_its_moon_shard() {
    // Dota 7029: the soul carries `modifier_item_moon_shard` and strikes every 1.7 / 3.15 s, six
    // times in the three seconds that begin with a hit. Here it strikes every 1.7 / 1.75 s, four
    // times. Lina is ranged: a melee hero blocks some of every other attack.
    let (mut s, [dazzle, lina]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(25)
            .learn(Ab::NOTHL_PROJECTION, 3)
            .item("item_moon_shard"),
        Seat::dire(HeroId::LINA)
            .east(600)
            .level(20)
            .items([ItemId::HEART; 4]),
    ])
    .passive()
    .build();
    let soul = project(&mut s, dazzle);
    let start = s.checkpoint();
    s.unit(soul).attack(lina).until_hit_on(lina);
    // Control: one hit of it is right.
    s.observe_damage_since(start, lina)
        .by_attack()
        .assert_in(Interval::data(
            "146..=152 against 11.73 armor, rounded up on live",
            85..=90,
        ));
    s.advance(3.s());
    s.observe_damage_since(start, lina)
        .by_attack()
        .assert_in(Interval::data("6 hits of them", 510..=540));
}
