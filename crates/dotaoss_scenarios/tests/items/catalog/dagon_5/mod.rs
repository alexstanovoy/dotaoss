//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Dagon 5 (`item_dagon_5`).

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Dagon 5 (`item_dagon_5`, 7400g = Dagon 4 6300 + `item_recipe_dagon` 1100):
/// - Stats: +10 all stats (+200 HP, +120 mana), +240 HP (+440 total -> 1000), +450 mana (+570 total -> 873),
///   +180 cast range bonus (`640 + 180 = 820u` effective range).
/// - Active: 800 Magical dmg (`581` on 27.375% MR L1 Lion), 200 mana, 15s CD.
/// - Cast range non-stacking: two Dagon 5s stay at +180 (`820u`, NOT `1000u`);
///   Dagon 5 (+180) + Aether Lens (+200) takes max (+200 -> `840u`, NOT +380 -> `1020u`)!
/// - Manta illusions inherit +10 all stats, +240 HP, +450 mana.
#[test]
fn dagon_5_stats_nuke_range_aether_lens_non_stacking_duplicate_dagon_and_illusions() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(810)) // inside 640 + 180 = 820u Dagon 5 range!
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-upgrade from Dagon 4 + recipe -> Dagon 5.
    s.hero(lion).item("item_dagon_4").item("item_recipe_dagon");
    s.advance(100.ms());
    s.observe(lion).item("item_dagon_5").has.assert_true();

    // +10 STR (+200) + 240 = +440 HP -> 1000; +10 INT (+120) + 450 = +570 mana -> 873.
    s.observe(lion).max_hp.assert_eq(1000);
    s.observe(lion).max_mana.assert_eq(873);

    // 1. Cast at 810u (inside 640 + 180 = 820u): casts WITHOUT moving from ARENA_WEST!
    let m1 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    // Live can apply the nuke a frame after the cast is seen: read its effects once it has landed.
    s.advance(100.ms());
    // 800 * (1 - 0.27375) = 581.0: live 581, dotaoss 582 (Q16.16 MR, pinned by
    // `dagon_5_nuke_deals_exactly_581_to_l1_lion`).
    s.observe_damage_since(m1, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 800 Magical vs 27.375% MR = 581.0: spans live 581 / dotaoss 582, pinned by RED dagon_5_nuke_deals_exactly_581_to_l1_lion",
            581..=582,
        ));
    // Mana cost 200 (873 - 200 = 673, +4 ticks regen).
    s.observe(lion).mana.assert_in(Interval::data(
        "Dagon 5 costs 200 mana (873 - 200 = 673)",
        672..=677,
    ));
    s.observe(lion)
        .item("item_dagon_5")
        .cooldown
        .assert_in(Interval::data("Dagon 5 15s CD", 14.5.s()..=15.0.s()));

    // 2. Duplicate Dagon 5 does NOT stack cast range (still 640 + 180 = 820u, NOT 1000u!):
    //    target at 950u forces caster to walk east (> 50u) before firing.
    s.hero(lion).item("item_dagon_5").refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(950))
        .stop()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(97),
        Interval::data(
            "Walks in to its hull-widened reach: dotaoss 9 x 9.67u = 87u (820 + 48), live 11 x 9.67u = 106.3u (820 + 24); spans both, pinned by RED dagon_5_cast_range_reaches_hero_838u_away_without_walking",
            Fixed::ZERO..=Fixed::from_int(11),
        ),
    );

    // 3. Dagon 5 (+180) + Aether Lens (+200): max wins (+200 -> 840u, NOT +380 -> 1020u)!
    s.hero(lion)
        .at(ARENA_WEST)
        .stop()
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(835))
        .stop()
        .refresh_hero(true, true);
    s.advance(100.ms());
    // Inside 840u -> casts immediately from ARENA_WEST.
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);

    // Target at 970u (outside 840u, inside hypothetical 1020u) -> must walk east (> 50u)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(970))
        .stop()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(97),
        Interval::data(
            "Walks in to its hull-widened reach: dotaoss 9 x 9.67u = 87u (820 + 48), live 11 x 9.67u = 106.3u (820 + 24); spans both, pinned by RED dagon_5_cast_range_reaches_hero_838u_away_without_walking",
            Fixed::ZERO..=Fixed::from_int(11),
        ),
    );

    // 4. Manta illusions inherit Dagon 5's +10 all stats, +240 HP, +450 mana.
    // Drop each item 40u away, within reach of a standing hero, and let it land before the next
    // drop order: a drop that must walk first is replaced by the next unqueued order.
    s.hero(lion)
        .at(ARENA_WEST)
        .stop()
        .drop_item("item_dagon_5", arena_east(40));
    s.advance(400.ms());
    s.hero(lion).drop_item("item_aether_lens", arena_east(40));
    s.advance(400.ms());
    s.hero(lion).item("item_manta").refresh_hero(true, true);
    s.advance(100.ms());
    // L1 Lion (560 HP, 303 mana) + Dagon 5 (+440 HP, +570 mana) + Manta (+200 HP, +120 mana) = 1200 HP, 993 mana.
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1200);
    s.observe(ill).max_mana.assert_eq(993);
}

/// Live Dota 7.42a (`7029`): a unit-targeted item reaches its cast range plus ONE hero hull
/// (`24u`). Dagon 5 (`640 + 180 = 820u`) fires at a hero `838u` away without moving (live
/// `pos_dist = 0`); live walks only past `820 + 24 = 844u` (`850u` -> one `9.67u` step, `856u` ->
/// two, `866u` -> three; Force Staff's `850u` enemy range likewise walks from `880u`).
/// `dotaoss` walks toward the bare `820u` range (`walk.rs`) but admits the cast at both hulls
/// (`actions.rs::cast_hulls`, `820 + 2 x 24 = 868u`): it takes a spurious `9.67u` step at
/// `824..=868u` and stops short beyond (`38.7u` walked at `900u` vs live `58u`).
#[test]
#[ignore = "pv3 RED: Dagon 5 ordered on a hero 838u away walks first in dotaoss (live casts in place pos_dist=0; dotaoss pos=Vec2 { x: 13257.66665, y: 5000.00000 }, a 9.67u step)"]
fn dagon_5_cast_range_reaches_hero_838u_away_without_walking() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_5"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(810))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control (equal in both engines): 810u is inside the bare 820u range -> fires in place.
    s.hero(lion).face_toward(arena_east(900));
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);

    // 838u: past the bare 820u, inside 820 + 24 = 844u -> live still fires in place.
    s.hero(lion).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(838))
        .stop()
        .refresh_hero(true, true);
    s.hero(lion).face_toward(arena_east(900));
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);
}

/// Live Dota 7.42a (`7029`): Dagon 5 deals `800 x (1 - 0.27375) = 581.0` Magical to an L1 Lion
/// (`damage_taken.item_dagon_5 = 581`, HP `2160 -> 1579`; two batch-1 runs).
/// `dotaoss` stores the Lion's `27.375%` magic resistance as the Q16.16 `0.27369`: the nuke
/// deals `581.05`, which reads `582`. Control (equal in both engines): Dagon 4's
/// `700 x 0.72625 = 508.375` reads `509`.
#[test]
#[ignore = "pv3 RED: Dagon 5 nuke reads 582 on an L1 Lion in dotaoss (live damage_taken.item_dagon_5=581; dotaoss 582 from Q16.16 MR 0.27369)"]
fn dagon_5_nuke_deals_exactly_581_to_l1_lion() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_4"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(600))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control: Dagon 4 700 Magical -> 508.375 -> 509 in both engines.
    s.hero(lion).face_toward(arena_east(600));
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    // Live can apply the nuke a frame after the cast is seen; read once it has surely landed.
    s.advance(100.ms());
    s.observe_damage_since(m0, foe)
        .by_item("item_dagon_4")
        .assert_in(Interval::data(
            "Dagon 4 700 x (1 - 0.27375) = 508.375 -> 509",
            509..=509,
        ));

    // Upgrade to Dagon 5 and fire on the healed Lion: exactly 581.
    s.hero(lion)
        .item("item_recipe_dagon")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_5", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 800 x (1 - 0.27375) = 581.0",
            581..=581,
        ));
}
