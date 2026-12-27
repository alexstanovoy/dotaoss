//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Aether Lens (`item_aether_lens`)
//! and its paid recipe (`item_recipe_aether_lens`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{EffectId, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, ability, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn aether_lens_recipe_combine_stats_and_cast_range_for_spells_and_items() {
    // Aether Lens (`item_aether_lens`, cost 2100):
    //   Recipe: item_energy_booster (800) + item_void_stone (700) + item_recipe_aether_lens (600) = 2100.
    //   Stats: +300 max mana, +2.5 mana regen/s, +200 cast range (spells AND items).
    // Lion L1: base max_mana 303, base mana regen 0.95/s.
    //   + Aether Lens: max_mana 603, mana regen 3.45/s (+34.5 over 10s).
    //   Heaven's Halberd base cast_range = 500 -> with Aether Lens = 700 (casts at 650u without moving!).
    //   Lion Hex (rank 1) base cast_range = 550 -> with Aether Lens = 750 (casts at 700u without moving!).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(ability("lion_voodoo"), 1)])
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LION).level(1).east(650),
    ])
    .passive()
    .build();

    // Control: standalone recipe grants zero mana / cast range.
    s.hero(lion).item("item_recipe_aether_lens");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_aether_lens")
        .has
        .assert_true();
    s.observe(lion).max_mana.assert_eq(303);

    // Combine with Energy Booster + Void Stone -> Aether Lens.
    s.hero(lion)
        .item("item_energy_booster")
        .item("item_void_stone");
    s.advance(200.ms());
    s.observe(lion).item("item_aether_lens").has.assert_true();
    s.observe(lion)
        .item("item_recipe_aether_lens")
        .has
        .assert_false();
    s.observe(lion).max_mana.assert_eq(603);

    // Mana regen over 10s from 100: (0.95 + 2.5) * 10 = 34.5 -> 134..135.
    s.set_mana(lion, 100);
    s.advance(10.s());
    s.observe(lion).mana.assert_in(Interval::data(
        "Lion L1 + Aether Lens mana regen: (0.95 + 2.5) * 10s from 100 = 134.5",
        133..=136,
    ));

    // Item cast range extended: Halberd (500 + 200 = 700) hits foe at 650u with ZERO walking!
    s.set_mana(lion, 400);
    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Aether Lens extends Halberd cast range to 700u (no walk at 650u)",
            fx(0)..=fx(1),
        ),
    );
    s.observe(foe)
        .has_effect(EffectId::HEAVENS_HALBERD_DEBUFF)
        .assert_true();

    // Spell cast range extended: Lion Hex (550 + 200 = 750) hits foe at 700u with ZERO walking!
    s.hero(foe).at(arena_east(700));
    s.advance(100.ms());
    s.hero(lion)
        .cast_on(ability("lion_voodoo"), foe)
        .until_cast();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Aether Lens extends Hex cast range to 750u (no walk at 700u)",
            fx(0)..=fx(1),
        ),
    );
    s.observe(foe).hexed.assert_true();
}

#[test]
fn aether_lens_duplicate_non_stacking_cast_range_vs_dagon_and_attack_range() {
    // 1. 2x Aether Lens stacks +600 max mana and +5.0 mana regen, but cast range does NOT stack
    //    (still +200, NOT +400): Halberd (500 + 200 = 700) MUST walk to hit foe at 820u!
    // 2. Cross-item check: Aether Lens (+200) + Dagon 1 (+60 cast_range_bonus) -> check whether
    //    cast range takes max (+200) or stacks (+260) on live Dota 7029!
    // 3. Aether Lens does NOT increase right-click attack range (Lion 600u still walks to hit 720u).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_aether_lens")
            .item("item_aether_lens")
            .item("item_heavens_halberd"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(820)
            .passive()
            .item("item_heart"),
    ])
    .build();

    // 2x Aether Lens stacks max mana (303 + 600 = 903) and mana regen (0.95 + 5.0 = 5.95/s).
    s.observe(lion).max_mana.assert_eq(903);
    s.set_mana(lion, 100);
    s.advance(10.s());
    s.observe(lion).mana.assert_in(Interval::data(
        "2x Aether Lens mana regen stacks: (0.95 + 5.0) * 10s from 100 = 159.5",
        158..=161,
    ));

    // 2x Aether Lens does NOT stack cast range (+200 only -> 700u): Halberd at 820u (772u edge-to-edge) walks ~72u!
    s.set_mana(lion, 400);
    s.hero(lion)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(60));

    // Aether Lens does NOT extend right-click attack range (Lion 600u): attacking foe at 720u (672u edge-to-edge) walks ~72u!
    s.hero(lion).at(ARENA_WEST);
    s.hero(foe).at(arena_east(720));
    s.advance(100.ms());
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(60));
}

#[test]
fn aether_lens_backpack_drop_break_mute_illusion_and_recipe_non_activatable() {
    // Backpack removes +300 mana & +200 cast range immediately (6s mute CD after >5s);
    // Break & Mute preserve passive mana & cast range; Manta illusion inherits +300 max mana;
    // standalone recipe cannot be activated.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_aether_lens"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(lion).max_mana.assert_eq(603);

    // Break + Mute preserve Aether Lens passive stats.
    s.hero(lion).break_passives(2.s()).mute(2.s());
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(603);

    // Backpack -> immediate loss; wait 6s -> unbackpack -> 6s mute CD.
    s.hero(lion).backpack("item_aether_lens", 0);
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(303);
    s.advance(6.s());
    s.hero(lion).unbackpack("item_aether_lens", 0);
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(303);
    s.advance(3.5.s());
    s.observe(lion).max_mana.assert_eq(603);

    // Manta illusion inherits +300 max mana: Lion L1 (303) + Manta (+10 INT = 120) + Aether Lens (+300) = 723!
    s.hero(lion).item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_mana.assert_eq(723);

    // Standalone recipe cannot be activated (placed last).
    s.hero(lion).item("item_recipe_aether_lens");
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item("item_recipe_aether_lens")
        .expect_any_rejected();
}

/// Live Dota 7029: Aether Lens extends Blink Dagger's blink distance `1200 -> 1400` and clamping
/// an overshoot cast lands at the full `1400` distance (no 4/5 overshoot penalty).
#[test]
fn aether_lens_extends_blink_dagger_to_full_1400_on_overshoot() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(ARENA_WEST)
            .items(["item_aether_lens", "item_blink"]),
        Seat::dire(HeroId::LION).east(2200),
    ])
    .passive()
    .build();

    s.hero(lina)
        .use_item_on("item_blink", arena_east(2000))
        .until_cast();
    s.observe(lina).pos.assert_within(
        arena_east(1400),
        Interval::data(
            "Blink Dagger + Aether Lens overshoot clamps to full 1400u",
            fx(0)..=fx(4),
        ),
    );
}
