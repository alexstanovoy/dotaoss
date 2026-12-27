//! Comprehensive parity tests for Soul Ring (`item_soul_ring`) and its recipe
//! (`item_recipe_soul_ring`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+6` STR,
//! `+2` armor), `30s` CD (`24s` Octarine), `170` HP Removal cost (non-lethal floor at 1 HP, does
//! NOT mute Blink Dagger or cancel Healing Salve), `+170` temporary mana for `10s` (undispellable
//! by basic or strong dispel, deducts unspent temp mana on expiry, stacks on a recast, backpack
//! `0.5x` CD, controls), overflow that raises `max_mana` while it lasts, and `IMMEDIATE` mid-TP
//! Scroll deferral.

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// `item_recipe_soul_ring` grants zero stats alone and auto-combines with `item_ring_of_protection`
/// and two `item_gauntlets` into `item_soul_ring` (`+6` STR = `+120 HP` & `+6` dmg on Pudge, `+2`
/// armor), stripped on backpack and drop.
#[test]
fn soul_ring_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_soul_ring"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_soul_ring")
        .has
        .assert_true();
    s.observe(pudge).item("item_soul_ring").has.assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(13, 6));
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge)
        .item("item_ring_of_protection")
        .item("item_gauntlets")
        .item("item_gauntlets");
    s.advance(0.1.s());
    s.observe(pudge).item("item_soul_ring").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_soul_ring")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(820);
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(25, 6));
    s.observe(pudge).attack_damage.assert_eq(79);

    s.hero(pudge).backpack("item_soul_ring", 0);
    s.advance(0.1.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(13, 6));

    s.hero(pudge).unbackpack("item_soul_ring", 0);
    s.advance(6.2.s());
    s.observe(pudge).max_hp.assert_eq(820);
    s.hero(pudge).drop_item("item_soul_ring", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_soul_ring").has.assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
}

/// Sacrifice spends `170` HP Removal (non-lethal floor at 1 HP, does NOT trigger Blink Dagger 3s
/// damage lockout or break Healing Salve), grants `+170` temporary mana (overflowing `max_mana`)
/// for `10s`, is undispellable (basic & strong), and deducts unspent temporary mana upon expiry.
#[test]
fn soul_ring_hp_removal_non_lethal_blink_salve_temp_mana_and_expiry() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_soul_ring", "item_blink", "item_flask"]),
        sven_at(500),
    );

    // 1. Cast at 100 HP / full 267 mana with Healing Salve active:
    // non-lethal floor at 1 HP, Blink stays ready (0s CD), Salve keeps healing, mana overflows to 437!
    s.hero(pudge).set_vitals(Some(100), Some(267));
    s.hero(pudge).use_item_on("item_flask", pudge).until_cast();
    s.advance(0.2.s());
    s.hero(pudge).use_item("item_soul_ring").until_cast();

    s.observe(pudge).alive.assert_true();
    let at_cast = s.observe(pudge).hp;
    at_cast.clone().assert_in(Interval::data(
        "100 HP - 170 HP removal -> 1 HP floor + its < 1 HP regen fraction + up to 2 ticks of \
         35.6/s Salve and regen (live sees the cast a tick late)",
        1..=4,
    ));
    s.observe(pudge)
        .item("item_blink")
        .cooldown
        .assert_eq(0.s());
    s.observe(pudge)
        .item("item_soul_ring")
        .cooldown
        .assert_in(Interval::data("Soul Ring 30s CD", 29.7.s()..=30.0.s()));
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_true();
    s.observe(pudge).mana.assert_in(Interval::data(
        "267 + 170 temp mana overflow = 437",
        436..=438,
    ));

    // Salve kept ticking, not cancelled by Soul Ring HP removal.
    s.advance(1.s());
    (s.observe(pudge).hp - at_cast).assert_in(Interval::data(
        "1s of 30 Salve + 5.6 Pudge regen (2.5 + 31 STR * 0.1) = 35.6",
        35..=36,
    ));

    // Basic & strong dispel do NOT remove Soul Ring buff.
    s.hero(pudge).dispel(false, false);
    s.hero(pudge).dispel(true, false);
    s.advance(0.1.s());
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_true();

    // Still active at 9.5s; expired past 10.2s -> unspent temporary mana deducted back to max_mana (267).
    s.advance(8.2.s());
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_true();
    s.advance(0.9.s());
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_false();
    s.observe(pudge).mana.assert_eq(267);
}

/// Octarine Core reduces CD (`30s -> 24s`), backpack ticks CD at `0.5x`, and controls (Mute
/// blocks; Silence + Root allow).
#[test]
fn soul_ring_octarine_backpack_half_cd_and_controls() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_soul_ring", "item_octarine_core"]),
        sven_at(500),
    );

    // 1. Octarine 20% CDR -> 24s CD.
    s.hero(pudge).set_vitals(Some(900), Some(50));
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("50 + 170 temp mana = 220", 219..=222));
    s.observe(pudge)
        .item("item_soul_ring")
        .cooldown
        .assert_in(Interval::data(
            "30s * 0.8 Octarine CDR = 24s",
            23.7.s()..=24.0.s(),
        ));

    // 2. Backpack ticks remaining CD at 0.5x (wait 6s -> only ~3s elapses off 24s CD -> ~21s).
    s.hero(pudge).backpack("item_soul_ring", 0);
    s.advance(6.s());
    s.observe(pudge)
        .item("item_soul_ring")
        .cooldown
        .assert_in(Interval::data(
            "24s CD after 6s backpack (0.5x)",
            20.5.s()..=21.4.s(),
        ));

    // 3. Controls: Mute blocks; Silence + Root allow.
    s.hero(pudge).unbackpack("item_soul_ring", 0);
    s.advance(6.2.s());
    s.hero(pudge).refresh_hero(true, false).mute(2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_soul_ring")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_false();
    s.advance(2.0.s());
    s.hero(pudge)
        .control(pudge, dotaoss_proto::ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_true();
}

/// Refreshing and recasting Soul Ring while `SOUL_RING_BUFF` is active adds another `+170`
/// temporary mana, and takes none of the first `+170` back (`50 -> 220 -> 390`).
#[test]
fn soul_ring_recast_stacks_temporary_mana() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_soul_ring", "item_octarine_core"]),
        sven_at(500),
    );
    s.hero(pudge).set_vitals(Some(900), Some(50));
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("1st cast: 50 + 170 = 220", 219..=222));

    s.hero(pudge).refresh_hero(true, false);
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.observe(pudge).mana.assert_in(Interval::data(
        "2nd cast stacks +170 temp mana: 220 + 170 = 390",
        388..=393,
    ));
}

/// Two grants of temporary mana lapse apart, each `10s` after its own use, and each takes back
/// what it gave less all the mana spent since (live Dota 7.42a, `build 7029`): with a `120` mana
/// Meat Hook cast while both hold, both take back `50`, not `50` and `170`.
#[test]
fn soul_ring_grants_lapse_apart_and_each_counts_the_mana_spent() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .level(2)
            .learn(Ab::MEAT_HOOK, 1)
            .items(["item_soul_ring", "item_octarine_core"]),
        sven_at(1400),
    );
    s.hero(pudge).set_vitals(Some(900), Some(50));
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.advance(3.s());
    s.hero(pudge).refresh_hero(true, false);
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.observe(pudge).mana.assert_in(Interval::data(
        "50 + 170 + 170, and 3 s of 7 regenerated",
        409..=413,
    ));
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(-300))
        .until_cast();
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("Meat Hook costs 120", 292..=296));
    s.advance(6.0.s());
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("6 s of 7 regenerated", 334..=338));
    s.advance(0.6.s());
    s.observe(pudge).mana.assert_in(Interval::data(
        "the first takes back 170 - 120 = 50",
        288..=292,
    ));
    s.advance(2.4.s());
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("2.4 s of 7 regenerated", 304..=309));
    s.advance(0.6.s());
    s.observe(pudge).mana.assert_in(Interval::data(
        "the second takes back 50, not 170",
        258..=263,
    ));
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_false();
}

/// Soul Ring's `+170` temporary mana raises `max_mana` by exactly the overflow in live Dota 7.42a
/// (`build 7029`): Octarine Pudge (`267 + 450 = 717` max mana) casting at `650` mana ends at
/// `max_mana == 820` (`+103`), and at full mana at `887` (`+170`).
/// Controls: a cast at `50` mana (no overflow) leaves `max_mana` at `717`, and every raise ends
/// with the `10s` buff, in both engines.
#[test]
fn soul_ring_overflow_temporarily_raises_max_mana() {
    let (mut s, [low, mid, full, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_soul_ring", "item_octarine_core"]),
        Seat::rad(Hero::PUDGE)
            .east(200)
            .items(["item_soul_ring", "item_octarine_core"]),
        Seat::rad(Hero::PUDGE)
            .east(400)
            .items(["item_soul_ring", "item_octarine_core"]),
        sven_at(1400),
    ]);
    s.hero(low).set_vitals(Some(900), Some(50));
    s.hero(mid).set_vitals(Some(900), Some(650));
    s.hero(full).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(low).use_item("item_soul_ring").until_cast();
    s.hero(mid).use_item("item_soul_ring").until_cast();
    s.hero(full).use_item("item_soul_ring").until_cast();
    s.advance(0.2.s());

    // Control: 50 + 170 = 220 < 717 does not overflow.
    s.observe(low)
        .max_mana
        .assert_in(Interval::data("no overflow: 267 + 450", 717..=717));
    // His 6.8 mana a second is the point more than 650 the cast finds here and not on live.
    s.observe(mid).max_mana.assert_in(Interval::data(
        "650 + 170 = 820 overflows 717 by 103",
        820..=822,
    ));
    s.observe(full).max_mana.assert_in(Interval::data(
        "717 + 170 = 887 overflows 717 by 170",
        887..=887,
    ));

    // Control: the raise ends with the 10s buff.
    s.advance(10.s());
    s.observe(mid)
        .max_mana
        .assert_in(Interval::data("buff over: 267 + 450", 717..=717));
    s.observe(full)
        .max_mana
        .assert_in(Interval::data("buff over: 267 + 450", 717..=717));
}

/// The maximum the overflow raised stays raised while the mana is spent, and falls with the buff:
/// Lina at 843 casts at full mana for 1013, pays 120 of it and has 893 of 1013 left.
#[test]
fn soul_ring_overflow_stays_in_max_mana_while_mana_is_spent() {
    let (mut s, [lina, _foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item("item_soul_ring"),
        sven_at(1400),
    ]);
    s.observe(lina).max_mana.assert_eq(843);
    s.hero(lina).use_item("item_soul_ring").until_cast();
    s.advance(0.2.s());
    s.observe(lina).max_mana.assert_eq(1013);

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
        .until_cast();
    s.advance(0.2.s());
    s.observe(lina).mana.assert_eq(893);
    s.observe(lina).max_mana.assert_eq(1013);

    s.advance(10.s());
    s.observe(lina).max_mana.assert_eq(843);
}

/// Of two grants whose mana overflows, each makes its own room in `max_mana` and takes that room
/// alone when it lapses (live Dota 7.42a, `build 7029`): what overflowed `717` by `103` and then by
/// `170` more falls from `990` to `887`, and a first grant that found room enough takes none.
#[test]
fn soul_ring_grant_that_lapses_takes_its_own_room_in_max_mana() {
    let (mut s, [low, mid, full, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_soul_ring", "item_octarine_core"]),
        Seat::rad(Hero::PUDGE)
            .east(200)
            .items(["item_soul_ring", "item_octarine_core"]),
        Seat::rad(Hero::PUDGE)
            .east(400)
            .items(["item_soul_ring", "item_octarine_core"]),
        sven_at(1400),
    ]);
    s.hero(low).set_vitals(Some(900), Some(400));
    s.hero(mid).set_vitals(Some(900), Some(650));
    s.hero(full).refresh_hero(true, true);
    s.advance(0.1.s());
    for pudge in [low, mid, full] {
        s.hero(pudge).use_item("item_soul_ring").until_cast();
    }
    s.advance(3.s());
    for pudge in [low, mid, full] {
        s.hero(pudge).refresh_hero(true, false);
        s.hero(pudge).use_item("item_soul_ring").until_cast();
    }
    s.advance(0.2.s());
    let low_room = Interval::data("400 + 170 + 170 and 3 s of 6.8 regenerated", 760..=764);
    s.observe(low).max_mana.assert_in(low_room.clone());
    s.observe(mid)
        .max_mana
        .assert_in(Interval::data("650 + 170 + 170", 990..=992));
    s.observe(full).max_mana.assert_eq(1057);

    // The first grants are over, the second ones are not.
    s.advance(7.4.s());
    s.observe(low).max_mana.assert_in(low_room);
    s.observe(mid).max_mana.assert_eq(887);
    s.observe(full).max_mana.assert_eq(887);

    s.advance(3.s());
    for pudge in [low, mid, full] {
        s.observe(pudge).max_mana.assert_eq(717);
    }
}

/// A grant that lapses takes no more than what is left of its own mana, however much room it made:
/// Pudge at `729` spends `120` of the first `170`, fills up with a second grant, and has all of the
/// second one left when the first is over (live Dota 7.42a, `build 7029`).
#[test]
fn soul_ring_grant_that_lapses_leaves_the_mana_of_the_other() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .level(2)
            .learn(Ab::MEAT_HOOK, 1)
            .items(["item_soul_ring", "item_octarine_core"]),
        sven_at(1400),
    );
    s.hero(pudge).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(-300))
        .until_cast();
    s.advance(1.s()); // no item while the hook is out
    s.hero(pudge).refresh_hero(true, false);
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.advance(0.1.s());
    s.observe(pudge).mana.assert_in(Interval::data(
        "729 + 170 - 120 + 170, and 1 s of 7 regenerated",
        949..=958,
    ));

    s.advance(9.4.s());
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("less the 50 left of the first", 899..=908));
}

/// Dota's behaviour is wrong here: it caps the pool by a maximum that counts the first grant's room
/// at what is left of its mana, so a second Soul Ring gives Lina `50` of its `170`, and its lapse
/// takes back all `170`. In dotaoss every Soul Ring gives the mana that its lapse takes back.
#[test]
fn soul_ring_gives_all_its_mana_after_some_of_the_first_was_spent() {
    let (mut s, [lina, _foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item("item_soul_ring"),
        sven_at(1400),
    ]);
    s.hero(lina).use_item("item_soul_ring").until_cast();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
        .until_cast();
    s.advance(0.2.s());
    s.hero(lina).refresh_hero(true, false);
    s.hero(lina).use_item("item_soul_ring").until_cast();
    s.advance(0.1.s());
    s.observe(lina)
        .mana
        .expect_dota_bug(
            "dota-742a-7029-second-soul-ring-capped-by-stale-maximum",
            "a second Soul Ring gives 50 of its 170 mana once 120 of the first was spent",
        )
        .assert_in(Interval::data("843 + 170 - 120 + 170", 1063..=1065));
}

/// A second Soul Ring keeps the whole room of its `170` in `max_mana` once the first is over, though
/// it found `120` of the first one's room empty: Lina has `1013` until the second lapses, whatever
/// becomes of the mana, and `843` after it.
#[test]
fn soul_ring_room_of_the_second_holds_after_the_first_lapses() {
    let (mut s, [lina, _foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item("item_soul_ring"),
        sven_at(1400),
    ]);
    s.hero(lina).use_item("item_soul_ring").until_cast();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
        .until_cast();
    s.advance(3.s());
    s.hero(lina).refresh_hero(true, false);
    s.hero(lina).use_item("item_soul_ring").until_cast();

    let room_holds = |s: &TestServer| {
        s.observe(lina)
            .max_mana
            .expect_dota_bug(
                "dota-742a-7029-second-soul-ring-capped-by-stale-maximum",
                "a second Soul Ring gives 50 of its 170 mana, and makes no more room",
            )
            .assert_eq(1013);
    };
    // The first is over, the second is not.
    s.advance(7.4.s());
    room_holds(&s);
    s.hero(lina).set_vitals(None, Some(893));
    s.advance(0.1.s());
    room_holds(&s);
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(500))
        .until_cast();
    s.advance(0.1.s());
    room_holds(&s);

    s.advance(3.s());
    s.observe(lina)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_false();
    s.observe(lina).max_mana.assert_eq(843);
}

/// A second Soul Ring that finds the first one's room empty of mana that was burned, not spent, makes
/// room for no more than passes `1013`: the lapse of the first takes back all its `170`, and `853` of
/// `853` are left (live Dota 7.42a, `build 7029`).
#[test]
fn soul_ring_refills_the_empty_room_of_the_first_before_it_makes_more() {
    let (mut s, [lina, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).level(10).item("item_soul_ring"),
        sven_at(1400),
    ]);
    s.hero(lina).use_item("item_soul_ring").until_cast();
    s.hero(lina).set_vitals(None, Some(843));
    s.advance(3.s());
    s.hero(lina).refresh_hero(true, false);
    s.hero(lina).use_item("item_soul_ring").until_cast();
    s.advance(0.1.s());
    let regained = |least: i32| Interval::data("3 s of 3.3 regenerated", least + 9..=least + 11);
    s.observe(lina).mana.assert_in(regained(1013));
    s.observe(lina).max_mana.assert_in(regained(1013));

    // The first is over, the second is not.
    s.advance(7.2.s());
    s.observe(lina).mana.assert_in(regained(843));
    s.observe(lina).max_mana.assert_in(regained(843));

    s.advance(3.s());
    s.observe(lina).max_mana.assert_eq(843);
}

/// Soul Ring (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll channel: in live Dota 7.42a
/// (`build 7029`), Soul Ring is deferred during TP (`SOUL_RING_BUFF == false` mid-TP) and fires
/// after TP completes to Radiant fountain. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP
/// keep the channel in both engines.
#[test]
fn soul_ring_mid_tp_scroll_channel() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_soul_ring", "item_tpscroll"]),
        sven_at(500),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item("item_soul_ring")
        .allow_rejected();
    s.advance(0.2.s());
    // Mid-TP: Soul Ring stays deferred while TP channels.
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_false();
    s.advance(3.2.s());

    // Post-TP: TP completed to Radiant fountain and deferred Soul Ring fired.
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
    s.observe(pudge)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_true();
}

/// Meepo clones share Soul Ring's 30s cooldown with the main hero, and dropping Soul Ring keeps
/// an active `SOUL_RING_BUFF` running on the caster.
#[test]
fn soul_ring_drop_keeps_buff_and_meepo_clone_shares_cd() {
    let (mut s, [meepo, _foe]) = TestServer::arena([
        Seat::rad(Hero::MEEPO)
            .level(10)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .item("item_soul_ring")
            .item("item_soul_ring"),
        Seat::dire(Hero::LION).east(1200),
    ])
    .passive()
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.unit(clone).at(arena_east(-250)).hold();

    // 1. Main uses Soul Ring -> clone's Soul Ring shares 30s CD; dropping Soul Ring keeps 10s buff!
    s.hero(meepo).use_item("item_soul_ring").until_cast();
    s.advance(200.ms());
    s.observe(clone)
        .item("item_soul_ring")
        .cooldown
        .assert_in(Interval::data(
            "Clone shares Soul Ring 30s CD",
            29.s()..=30.s(),
        ));
    s.hero(meepo).drop_item("item_soul_ring", ARENA_WEST);
    s.advance(1.0.s());
    s.observe(meepo)
        .has_effect(Ef::SOUL_RING_BUFF)
        .assert_true();
}
