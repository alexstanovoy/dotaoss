//! Comprehensive parity scenarios for Keen-Eyed (`item_enhancement_keen_eyed`, Tier 2 L1 &
//! Tier 3 L2 neutral enchantment, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): `intelligence` enchantment, `MaxLevel = 2`:
//! - Tier 2 L1 (`15:00`, craft cost `10`): `+100` cast range, `+1` mana regen, `-10%` max mana.
//! - Tier 3 L2 (`30:00`, craft cost `10`): `+120` cast range, `+2` mana regen, `-14%` max mana.
//!
//! Stacks additively with Aether Lens (`+225` cast range), does NOT extend attack range or
//! attack-orb cast range (e.g. Drow Ranger Frost Arrows).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn enhancement_keen_eyed_t2_l1_and_t3_l2_cast_range_mana_regen_max_mana_aether_break_mute() {
    // Compare L1 Lion with T2 L1 Keen-Eyed (item_brick) vs L1 Lion with T3 L2 Keen-Eyed (item_idol_of_screeauk).
    // L1 Lion: base max_mana 303, base mana_regen ~0.95/s.
    // T2 L1: max_mana = 303 * 0.90 = 272.7 -> 272; +100 cast range; +1.0 mana/s.
    // T3 L2: max_mana = 303 * 0.86 = 260.58 -> 260; +120 cast range; +2.0 mana/s.
    let (mut s, [l1, l2, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_rod_of_atos").neutral(
            2,
            "item_brick",
            Some(item("item_enhancement_keen_eyed")),
        ),
        Seat::rad(HeroId::LION)
            .east(-200)
            .item("item_rod_of_atos")
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_keen_eyed")),
            ),
        Seat::dire(HeroId::TIDEHUNTER).east(1180),
    ])
    .passive()
    .build();

    // Note: Rod of Atos grants +15 INT = +180 mana -> base 483 max mana!
    // T2 L1 (-10%): 483 * 0.90 = 434.7 -> 434; T3 L2 (-14%): 483 * 0.86 = 415.38 -> 415!
    s.observe(l1)
        .max_mana
        .assert_in(Interval::data("T2 L1: 483 * 0.90 = 434", 433..=436));
    s.observe(l2)
        .max_mana
        .assert_in(Interval::data("T3 L2: 483 * 0.86 = 415", 414..=417));

    // 1) T2 L1 (+100 cast range -> Rod of Atos 1100 + 100 = 1200 u): casts at 1180 u without moving!
    s.hero(l1).use_item_on("item_rod_of_atos", foe).until_cast();
    s.observe(l1).pos.assert_within(
        ARENA_WEST,
        Interval::data("T2 L1 casts Atos at 1180 u without moving", fx(0)..=fx(20)),
    );

    // 2) T3 L2 (+120 cast range -> Rod of Atos 1100 + 120 = 1220 u): move l1 clear of ARENA_WEST,
    //    place l2 at ARENA_WEST, cast at 1205 u without moving!
    s.hero(l1).at(arena_east(-300));
    s.hero(l2).at(ARENA_WEST);
    s.hero(foe).at(arena_east(1205));
    s.advance(100.ms());
    s.hero(l2).use_item_on("item_rod_of_atos", foe).until_cast();
    s.observe(l2).pos.assert_within(
        ARENA_WEST,
        Interval::data("T3 L2 casts Atos at 1205 u without moving", fx(0)..=fx(20)),
    );

    // 3) Stacks additively with Aether Lens (+225 -> +345 total -> Atos 1445 u): casts at 1420 u without moving!
    s.hero(l2).item("item_aether_lens").refresh_hero(true, true);
    s.hero(foe).at(arena_east(1420));
    s.advance(100.ms());
    s.hero(l2).use_item_on("item_rod_of_atos", foe).until_cast();
    s.observe(l2).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "T3 L2 + Aether Lens (+345) casts Atos at 1420 u without moving",
            fx(0)..=fx(20),
        ),
    );

    // 4) Mana regen: L1 (+1.0/s) vs L2 (+2.0/s) over 10 s!
    // Lion + Atos (+15 INT -> 34 INT -> 1.70/s) -> L1 = ~2.70/s (~27 in 10 s), L2 (with Aether +2.5) -> drop Aether first!
    s.hero(l2).drop_item("item_aether_lens", arena_east(-40));
    s.advance(100.ms());
    s.hero(l1).set_vitals(None, Some(100));
    s.hero(l2).set_vitals(None, Some(100));
    s.advance(10.s());
    s.observe(l1).mana.assert_in(Interval::data(
        "T2 L1 +1 mana regen (~2.7/s -> ~127)",
        124..=131,
    ));
    s.observe(l2).mana.assert_in(Interval::data(
        "T3 L2 +2 mana regen (~3.7/s -> ~137)",
        134..=141,
    ));

    // 5) Break & Mute do NOT disable Keen-Eyed -14% max mana or +120 cast range!
    s.hero(l2).break_passives(3.s()).mute(3.s());
    s.advance(100.ms());
    s.observe(l2).max_mana.assert_in(Interval::data(
        "T3 L2 -14% max mana persists while Broken & Muted",
        414..=417,
    ));
}

#[test]
fn enhancement_keen_eyed_does_not_extend_attack_orb_cast_range() {
    // L1 Drow Ranger: 625 attack range & 625 Frost Arrows cast range.
    // With T3 L2 Keen-Eyed (+120 cast range), Frost Arrows does NOT gain +120 range (must walk in from 710 u!).
    let (mut s, [drow, foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(1)
            .learn(AbilityId::FROST_ARROWS, 1)
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_keen_eyed")),
            ),
        Seat::dire(HeroId::TIDEHUNTER).east(710),
    ])
    .passive()
    .build();

    s.hero(drow)
        .cast_on(AbilityId::FROST_ARROWS, foe)
        .until_cast();
    // Drow had to walk east from ARENA_WEST to get within 625 u!
    s.observe(drow).pos.assert_outside(ARENA_WEST, fx(40));
}
