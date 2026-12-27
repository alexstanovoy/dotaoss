//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Dagon 2 (`item_dagon_2`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Dagon 2 (`item_dagon_2`, 4100g = Dagon 1 3000 + `item_recipe_dagon` 1100):
/// - Auto-upgrades from `item_dagon` + `item_recipe_dagon`.
/// - Stats: +7 all stats (+140 HP, +84 mana), +210 HP (total +350 HP), +375 mana (total +459 mana),
///   +90 cast range bonus (`640 + 90 = 730u` effective range).
/// - Active Energy Burst: 500 Magical dmg (`363` on 27.375% MR L1 Lion), 140 mana, 24s CD,
///   ZERO innate spell lifesteal in 7.42a, instant-kills enemy illusions, shared `dagon` CD.
#[test]
fn dagon_2_upgrade_stats_nuke_range_illusion_kill_no_lifesteal_and_shared_cd() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(720)) // inside 640 + 90 = 730u Dagon 2 range!
            .item("item_heart")
            .item("item_manta"),
    ])
    .passive()
    .build();

    // Baseline L1 Lion: HP 560, Mana 303.
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);

    // Auto-upgrade from Dagon 1 + Dagon Recipe -> Dagon 2.
    s.hero(lion).item("item_dagon").item("item_recipe_dagon");
    s.advance(100.ms());
    s.observe(lion).item("item_dagon_2").has.assert_true();

    // +7 STR (+140 HP) + 210 HP = +350 HP -> 910; +7 INT (+84 mana) + 375 mana = +459 mana -> 762.
    s.observe(lion).max_hp.assert_eq(910);
    s.observe(lion).max_mana.assert_eq(762);

    // Damage caster to 500 HP first to verify ZERO innate spell lifesteal in 7.42a.
    s.set_hp(lion, 500);
    s.advance(100.ms());

    // Cast at 720u (inside 640 + 90 = 730u): casts WITHOUT walking from ARENA_WEST!
    let m_nuke = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_2", foe).until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    // Live can apply the nuke a frame after the cast is seen: read its effects once it has landed.
    s.advance(100.ms());
    // Foe L1 Lion + Manta (+10 INT -> 29 INT -> 28.625% MR): 500 * 0.71375 = 356.875 -> 356..=358 Magical damage.
    s.observe_damage_since(m_nuke, foe)
        .by_item("item_dagon_2")
        .assert_in(Interval::data(
            "Dagon 2 500 Magical vs 28.625% MR (Lion+Manta) = 356.875",
            356..=358,
        ));
    // Mana cost 140 (762 - 140 = 622, +4 ticks regen).
    s.observe(lion).mana.assert_in(Interval::data(
        "Dagon 2 costs 140 mana (762 - 140 = 622)",
        621..=626,
    ));
    // 24s CD.
    s.observe(lion)
        .item("item_dagon_2")
        .cooldown
        .assert_in(Interval::data("Dagon 2 24s CD", 23.5.s()..=24.0.s()));
    // Zero innate spell lifesteal: HP only ticks ~1-3 from base regen (NOT +54 from old 15% spell lifesteal!).
    s.observe(lion).hp.assert_in(Interval::data(
        "Dagon 2 has NO spell lifesteal in 7.42a",
        499..=505,
    ));

    // Shared `dagon` CD with another Dagon tier (Dagon 5).
    s.hero(lion).item("item_dagon_5");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_dagon_5")
        .cooldown
        .assert_in(Interval::data(
            "Shared dagon CD on newly added Dagon 5",
            22.8.s()..=24.0.s(),
        ));

    // Backpack 0.5x CD tick rate on Dagon 2: drop Dagon 5 first, backpack Dagon 2 for 6s -> drops ~3s.
    s.hero(lion).drop_item("item_dagon_5", arena_east(50));
    s.advance(200.ms());
    s.hero(lion).backpack("item_dagon_2", 0);
    s.advance(6.s());
    s.observe(lion)
        .item("item_dagon_2")
        .cooldown
        .assert_in(Interval::data(
            "Dagon 2 0.5x backpack CD (~23.4s - 3.0s = 20.4s)",
            19.6.s()..=21.2.s(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.2.s());

    // Instant-kills enemy illusion regardless of HP (Heart gives illusion 1000+ HP, Dagon 2 one-shots it!).
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).stop();
    s.advance(100.ms());
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(foe, 0);
    s.hero(lion).use_item_on("item_dagon_2", ill).until_cast();
    s.advance(200.ms());
    s.observe(ill).alive.assert_false();
}

/// Dagon 2's `+90` cast range bonus extends hero spells (Lion Earth Spike 650 -> 740) and does NOT
/// stack with Aether Lens (`max(90, 200) = 200`, so Earth Spike is 850u, not 940u).
#[test]
fn dagon_2_cast_range_extends_spells_and_does_not_stack_with_aether_lens() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(dotaoss_proto::AbilityId::EARTH_SPIKE, 1)
            .at(ARENA_WEST)
            .item("item_dagon_2"),
        Seat::dire(HeroId::PUDGE).east(720).item("item_heart"),
    ])
    .passive()
    .build();

    // Control: Dagon 2 (+90) lets Lion cast Earth Spike (650 + 90 = 740u) at 720u without walking.
    s.hero(lion)
        .cast_on(dotaoss_proto::AbilityId::EARTH_SPIKE, arena_east(720))
        .until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);

    // With Aether Lens (+200), non-stacking range is 650 + 200 = 850u (not 940u):
    // casting at 900u must walk ~50u east.
    s.hero(lion)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion)
        .cast_on(dotaoss_proto::AbilityId::EARTH_SPIKE, arena_east(900))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(50),
        Interval::data(
            "Dagon 2 + Aether Lens does not stack (850u, walked ~50u to cast at 900u)",
            dotaoss_proto::Fixed::ZERO..=dotaoss_proto::Fixed::from_int(30),
        ),
    );
    let _ = foe;
}

/// Dagon 2 instant-kills Chaos Knight's Phantasm illusion in Dota 7.42a (build 7029).
#[test]
fn dagon_2_instant_kills_chaos_knight_phantasm_illusion() {
    let (mut s, [lion, ck]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_2"),
        Seat::dire(HeroId::CHAOS_KNIGHT)
            .east(400)
            .level(18)
            .learn(dotaoss_proto::AbilityId::PHANTASM, 3)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    s.hero(ck)
        .cast(dotaoss_proto::AbilityId::PHANTASM)
        .until_cast();
    s.advance(700.ms());
    let strong_ill = s.illusion(ck, 0);
    // Control: Phantasm illusion is alive with >3000 HP.
    s.observe(strong_ill).alive.assert_true();

    let m = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon_2", strong_ill)
        .until_cast();
    s.advance(100.ms());
    s.observe(strong_ill).alive.assert_false();
    s.observe_damage_since(m, strong_ill)
        .by_item("item_dagon_2")
        .assert_in(Interval::data(
            "Dagon 2 instant-kills CK Phantasm illusion (3320)",
            3200..=3500,
        ));
}
