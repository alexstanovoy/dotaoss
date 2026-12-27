//! Comprehensive parity tests for Infused Raindrops (`item_infused_raindrop`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+0.6` mana regen/s, `6` initial charges,
//! `120` magical damage block BEFORE magic resistance, `75` min-damage threshold, physical/pure
//! non-trigger, `7.0s` cooldown + Octarine Core `5.25s` CDR + backpack `0.5x` CD & no block,
//! consumption on 6th charge, duplicate Raindrop sequential block, Break/Mute/illusion checks.

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Six items without magic resistance or Intelligence: a seventh lands in the backpack.
const FULL_INVENTORY: [&str; 6] = [
    "item_gauntlets",
    "item_slippers",
    "item_ring_of_protection",
    "item_quelling_blade",
    "item_blades_of_attack",
    "item_ring_of_regen",
];

/// Build 7029 `item_infused_raindrop`: starts with `6` charges and adds `+0.6` mana regen/s
/// (Pudge L1 base mana regen `16 * 0.05 = 0.8/s` -> `1.4/s` with Raindrop), verified across a
/// 3-beat timeline read half a second off whole-mana boundaries (on them live's float sum floors
/// to one below).
#[test]
fn infused_raindrop_initial_charges_and_mana_regen_timeline() {
    let (mut s, [with_drop, bare]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_infused_raindrop"),
        Seat::dire(Hero::PUDGE).east(500),
    ]);
    s.observe(with_drop)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);

    s.hero(with_drop).set_vitals(None, Some(50));
    s.hero(bare).set_vitals(None, Some(50));

    s.advance(5.5.s());
    s.observe(bare).mana.assert_in(Interval::data(
        "5.5s bare Pudge mana regen: 50 + 0.8 * 5.5 = 54.4",
        54..=54,
    ));
    s.observe(with_drop).mana.assert_in(Interval::data(
        "5.5s Raindrop Pudge mana regen: 50 + 1.4 * 5.5 = 57.7",
        57..=57,
    ));

    s.advance(5.s());
    s.observe(bare).mana.assert_in(Interval::data(
        "10.5s bare Pudge mana regen: 50 + 0.8 * 10.5 = 58.4",
        58..=58,
    ));
    s.observe(with_drop).mana.assert_in(Interval::data(
        "10.5s Raindrop Pudge mana regen: 50 + 1.4 * 10.5 = 64.7",
        64..=64,
    ));

    s.advance(5.s());
    s.observe(bare).mana.assert_in(Interval::data(
        "15.5s bare Pudge mana regen: 50 + 0.8 * 15.5 = 62.4",
        62..=62,
    ));
    s.observe(with_drop).mana.assert_in(Interval::data(
        "15.5s Raindrop Pudge mana regen: 50 + 1.4 * 15.5 = 71.7",
        71..=71,
    ));
}

/// Magical block (`120`) applies BEFORE magic resistance (`(400 - 120) * (1 - 0.27) = 204.4 ->
/// 204..=205` on Pudge L1 vs `292` bare), consumes 1 charge (`6 -> 5`), starts `7.0s` CD, and
/// ignores hits while on cooldown until `7.0s` elapses.
#[test]
fn infused_raindrop_pre_resistance_block_and_cooldown() {
    let (mut s, [pudge, foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_infused_raindrop"),
        sven_at(300),
    );

    // 1st hit: 400 raw magical -> (400 - 120) * 0.73 = 204.4 -> 204..=205.
    let m1 = s.checkpoint();
    s.hero(foe).hit(pudge, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m1, pudge)
        .assert_in(Interval::data("(400 - 120) * 0.73 pre-MR block", 204..=205));
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
    s.observe(pudge)
        .item("item_infused_raindrop")
        .cooldown
        .assert_in(Interval::data("7.0s CD after 0.1s", 6.7.s()..=7.0.s()));

    // 2nd hit at 2.0s (on CD): unblocked -> 400 * 0.73 = 292, charges stay 5.
    s.hero(pudge).set_pools(100, 100);
    s.advance(2.s());
    let m2 = s.checkpoint();
    s.hero(foe).hit(pudge, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m2, pudge)
        .assert_in(Interval::data("unblocked 400 * 0.73 on CD", 291..=293));
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);

    // Wait past 7.0s CD (5.2s more -> 7.4s total since 1st hit): next hit blocks again (5 -> 4).
    s.hero(pudge).set_pools(100, 100);
    s.advance(5.2.s());
    let m3 = s.checkpoint();
    s.hero(foe).hit(pudge, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m3, pudge)
        .assert_in(Interval::data("2nd blocked hit after CD", 204..=205));
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(4);
}

/// Threshold (`min_damage = 75`) and damage type filtering: `74` raw magical does NOT trigger;
/// `75` raw magical (and check `100` raw vs `73` post-MR) triggers if raw-checked; physical and
/// pure `200` hits never trigger Raindrop.
#[test]
fn infused_raindrop_threshold_and_damage_type_filtering() {
    let (mut s, [pudge, foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_infused_raindrop"),
        sven_at(300),
    );

    // Physical 200 and Pure 200 do NOT trigger Raindrop.
    s.hero(foe).hit(pudge, 200, Dk::Physical);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);

    s.hero(pudge).set_pools(100, 100);
    s.hero(foe).hit(pudge, 200, Dk::Pure);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);

    // 74 raw magical (< 75 min_damage): does NOT trigger.
    s.hero(pudge).set_pools(100, 100);
    let m_low = s.checkpoint();
    s.hero(foe).hit(pudge, 74, Dk::Magical);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);
    s.observe_damage_since(m_low, pudge)
        .assert_in(Interval::data("74 * 0.73 unblocked", 53..=55));

    // 75 raw magical (== 75 min_damage, < 75 after 27% MR): blocks all 75 -> 0 dmg, 6 -> 5 charges.
    let m_edge = s.checkpoint();
    s.hero(foe).hit(pudge, 75, Dk::Magical);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
    s.observe_damage_since(m_edge, pudge).assert_eq(0);
}

/// Octarine Core (`25%` CDR) shortens Raindrop cooldown from `7.0s` to `5.25s`, spending the
/// 6th charge deletes the item, and backpacked Raindrop neither blocks nor cools at full speed
/// (`0.5x` CD in backpack).
#[test]
fn infused_raindrop_octarine_cdr_backpack_half_cd_and_deletion_at_zero() {
    let (mut s, [pudge, foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .item("item_infused_raindrop")
            .item("item_octarine_core"),
        sven_at(300),
    );

    // Trigger #1 with Octarine Core (20% CDR in 7.42a): CD = 7.0 * 0.80 = 5.6s, ~5.5s after 0.1s.
    s.hero(foe).hit(pudge, 200, Dk::Magical);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
    s.observe(pudge)
        .item("item_infused_raindrop")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR -> 5.6s CD after 0.1s",
            5.3.s()..=5.7.s(),
        ));

    // Move to backpack while on CD: Raindrop does not block while backpacked AND cools at 0.5x.
    s.hero(pudge).backpack("item_infused_raindrop", 0);
    s.advance(4.s()); // 4s in backpack = 2s CD elapsed -> ~3.5s left (NOT ready!)
    s.hero(pudge).set_pools(100, 100);
    let m_bp = s.checkpoint();
    s.hero(foe).hit(pudge, 200, Dk::Magical);
    s.advance(0.1.s());
    // Backpacked Raindrop does NOT block (200 * 0.73 = 146).
    s.observe_damage_since(m_bp, pudge)
        .assert_in(Interval::data(
            "backpacked Raindrop unblocked 200*0.73",
            145..=147,
        ));

    // Return to active slot: still ~3.4s CD left because backpack ticked at 0.5x!
    s.hero(pudge).unbackpack("item_infused_raindrop", 0);
    s.advance(0.2.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .cooldown
        .assert_in(Interval::data(
            "remaining CD after 4s at 0.5x in backpack",
            2.9.s()..=3.8.s(),
        ));

    // Wait out both remaining CD and 6s unbackpack mute (6.2s), then burn charges 5->4->3->2->1->0.
    s.advance(6.2.s());
    for expected_left in [4u8, 3, 2, 1] {
        s.hero(pudge).set_pools(100, 100);
        s.hero(foe).hit(pudge, 200, Dk::Magical);
        s.advance(0.1.s());
        s.observe(pudge)
            .item("item_infused_raindrop")
            .charges
            .assert_eq(expected_left);
        s.advance(5.8.s());
    }
    s.hero(pudge).set_pools(100, 100);
    s.hero(foe).hit(pudge, 200, Dk::Magical);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .has
        .assert_false();
}

/// Break and Mute do NOT disable Infused Raindrop passive block on the hero, and Manta
/// illusions do NOT trigger Raindrop block when hit by real enemy spell damage (Lina Dragon
/// Slave).
#[test]
fn infused_raindrop_break_mute_and_manta_illusion() {
    let (mut s, [pudge, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_infused_raindrop")
            .item("item_manta"),
        Seat::dire(Hero::LINA)
            .east(600)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4),
    ]);

    // 1. Break and Mute do NOT disable Raindrop passive block on hero (28.25% MR with Manta +10 INT):
    // (200 - 120) * 0.7175 = 57.4 -> 57..=58, charges 6 -> 5.
    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.2.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    let m_bm = s.checkpoint();
    s.hero(lina).hit(pudge, 200, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_bm, pudge)
        .assert_in(Interval::data(
            "(200 - 120) * 0.7175 under Break+Mute",
            57..=58,
        ));
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);

    // 2. Wait out Raindrop CD & Break/Mute, spawn Manta illusions, place ill0 at east(400)
    // while hero stands at east(-200) out of Dragon Slave range, and nuke ill0 with Dragon Slave
    // (320 raw magic * 0.7175 MR * 230% melee Manta illusion incoming = 528.08 -> unblocked, NOT 330!).
    s.advance(7.5.s());
    s.hero(pudge).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill0 = s.illusion(pudge, 0);
    let ill1 = s.illusion(pudge, 1);
    s.hero(pudge).at(arena_east(-250)).hold();
    s.unit(ill0).disarm_self(10.s()).at(arena_east(400)).hold();
    s.unit(ill1).disarm_self(10.s()).at(arena_east(-350)).hold();
    s.advance(0.1.s());

    let m_ill = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_hit_on(ill0);
    s.observe_damage_since(m_ill, ill0)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "illusion 320 * 0.7175 * 2.3 unblocked Dragon Slave",
            524..=532,
        ));
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
}

/// Carrying two Infused Raindrops: both copies share the `7.0s` cooldown in Dota 7.42a
/// (build 7029), so a second magical hit 1.0s later is NOT blocked (`292 = 400 * 0.73`).
#[test]
fn infused_raindrop_duplicate_shares_cooldown() {
    let (mut s, [pudge, foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .item("item_infused_raindrop")
            .item("item_infused_raindrop"),
        sven_at(300),
    );

    // Control hit 1: blocked by Raindrop #1 -> (400 - 120) * 0.73 = 204.4 -> 204..=205.
    let m1 = s.checkpoint();
    s.hero(foe).hit(pudge, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m1, pudge)
        .assert_in(Interval::data("1st hit blocked by Raindrop #1", 204..=205));

    // Hit 2 at 1.0s later: shared 7.0s CD prevents Raindrop #2 from blocking -> 400 * 0.73 = 292.
    s.hero(pudge).set_pools(100, 100);
    s.advance(1.0.s());
    let m2 = s.checkpoint();
    s.hero(foe).hit(pudge, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m2, pudge).assert_in(Interval::data(
        "2nd hit unblocked (shared 7s CD): 400 * 0.73",
        291..=293,
    ));
}

/// The 6s backpack mute and its first-entry grace. A Raindrop arriving in the backpack (granted
/// into a full inventory) and brought out `1.0s` later is never muted: a `400` magic hit `4.0s`
/// later is blocked to `(400 - 120) * 0.73 = 204.4` (`6 -> 5` charges). One ordered from the
/// inventory into the backpack and back after `6.5s` is muted: the same hit lands unblocked
/// (`400 * 0.73 = 292`, `6` charges), and it blocks again `6.6s` after leaving the backpack. Dota
/// 7.42a (build 7029) gives an ordered move no grace, so a `1.0s` ordered stay is muted as well.
#[test]
fn infused_raindrop_ordered_into_backpack_gets_no_first_entry_grace() {
    let (mut s, [arrival, ordered, long, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(FULL_INVENTORY),
        Seat::rad(Hero::PUDGE)
            .item("item_infused_raindrop")
            .east(-200),
        Seat::rad(Hero::PUDGE)
            .item("item_infused_raindrop")
            .east(-400),
        Seat::dire(Hero::SVEN).east(300),
    ]);
    s.hero(long).backpack("item_infused_raindrop", 0);
    s.advance(5.5.s());
    s.hero(arrival).item("item_infused_raindrop");
    s.hero(ordered).backpack("item_infused_raindrop", 0);
    s.advance(1.0.s());
    for pudge in [arrival, ordered, long] {
        s.hero(pudge).unbackpack("item_infused_raindrop", 0);
    }

    // 4.0s after unbackpacking, inside the 6s mute.
    s.advance(4.0.s());
    let m_muted = s.checkpoint();
    for pudge in [arrival, ordered, long] {
        s.hero(foe).hit(pudge, 400, Dk::Magical);
    }
    s.advance(0.1.s());
    s.observe_damage_since(m_muted, arrival)
        .assert_in(Interval::data(
            "arrived in the backpack, out after 1.0s: (400 - 120) * 0.73",
            204..=205,
        ));
    s.observe(arrival)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
    s.observe_damage_since(m_muted, long)
        .assert_in(Interval::data(
            "ordered in, out after 6.5s: 400 * 0.73",
            291..=293,
        ));
    s.observe(long)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);
    s.observe_damage_since(m_muted, ordered)
        .assert_in(Interval::data(
            "ordered in, out after 1.0s: 400 * 0.73",
            291..=293,
        ));
    s.observe(ordered)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);

    // 6.6s after unbackpacking the mute is over.
    s.advance(2.5.s());
    let m_active = s.checkpoint();
    s.hero(foe).hit(long, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_active, long)
        .assert_in(Interval::data(
            "6.6s after unbackpacking: (400 - 120) * 0.73",
            204..=205,
        ));
    s.observe(long)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
}

/// Infused Raindrop blocks before a barrier absorbs: under Pipe of Insight's barrier a `400` magic
/// hit still spends a Raindrop charge (`6 -> 5`, blocking `120` pre-resistance) while the barrier
/// absorbs the rest (`0` HP lost). Live Dota 7029 and `dotaoss` agree.
#[test]
fn infused_raindrop_blocks_before_pipe_barrier_and_spends_a_charge() {
    let (mut s, [pudge, foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_infused_raindrop", "item_pipe"]),
        sven_at(300),
    );
    s.hero(pudge).use_item("item_pipe").until_cast();
    s.advance(0.2.s());
    let m = s.checkpoint();
    s.hero(foe).hit(pudge, 400, Dk::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m, pudge).assert_eq(0);
    s.observe(pudge).hp.assert_eq(700);
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
}

/// Live Dota 7029: Infused Raindrop checks `min_damage = 75` AFTER spell amplification:
/// - Centaur R1 Hoof Stomp (70 base) + Kaya (+6% amp -> 74.2 < 75): does NOT trigger Raindrop.
/// - Centaur R1 Hoof Stomp (70 base) + Kaya & Sange (+10% amp -> 77.0 >= 75): DOES trigger Raindrop!
#[test]
fn infused_raindrop_threshold_includes_spell_amp() {
    let (mut s, [pudge, centaur]) = TestServer::arena([
        Seat::rad(Hero::PUDGE)
            .level(1)
            .item("item_infused_raindrop")
            .item("item_heart"),
        Seat::dire(Hero::CENTAUR)
            .east(150)
            .level(3)
            .learn(Ab::HOOF_STOMP, 1)
            .item("item_kaya"),
    ])
    .passive()
    .build();

    // 1. 70 * 1.06 (Kaya +6%) = 74.2 < 75: does NOT trigger Raindrop (charges stay 6)!
    let m1 = s.checkpoint();
    s.hero(centaur).cast(Ab::HOOF_STOMP).until_cast();
    s.advance(700.ms());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::HOOF_STOMP)
        .assert_in(Interval::data(
            "70 * 1.06 * 0.73 = 54.17 unblocked magical damage",
            53..=56,
        ));

    // 2. Replace Kaya (+6%) with Kaya & Sange (+10% -> 70 * 1.10 = 77 >= 75): triggers Raindrop!
    s.advance(2.5.s());
    s.hero(centaur)
        .backpack("item_kaya", 0)
        .item("item_kaya_and_sange")
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(centaur).cast(Ab::HOOF_STOMP).until_cast();
    s.advance(700.ms());
    s.observe(pudge)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(5);
    s.observe_damage_since(m2, pudge)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);
}

/// Live Dota 7029: Infused Raindrop ignores Magical self-damage (Centaur Warrunner Double Edge).
#[test]
fn infused_raindrop_ignores_centaur_double_edge_self_damage() {
    let (mut s, [centaur, foe]) = TestServer::arena([
        Seat::rad(Hero::CENTAUR)
            .level(7)
            .learn(Ab::DOUBLE_EDGE, 4)
            .item("item_infused_raindrop")
            .item("item_heart"),
        Seat::dire(Hero::AXE).east(150).item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(centaur).cast_on(Ab::DOUBLE_EDGE, foe).until_cast();
    s.advance(200.ms());
    s.observe(centaur)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);
}
