//! Comprehensive protocol-only causal E2E tests for Weaver (`npc_dota_hero_weaver`).
//!
//! Verified against live Dota 7.42a (`build 7029`).

mod dotaoss_only;

use dotaoss_proto::{
    AbilityId as Ab, AttackTarget, EffectId as Ef, HeroId, Inflictor, ItemId, Order,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, fixed};

fn me() -> Seat {
    Seat::rad(Hero::WEAVER)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn pudge_base_armor() -> Fixed {
    // Pudge L1: 0 base armor + 13 agility / 6.
    Fixed::from_ratio(13, 6)
}

// =============================================================================
// 1. Base Stats, Level Growth, and Innate (Threads of Fate)
// =============================================================================

/// Build 7029 `npc_dota_hero_weaver`:
/// L1: STR 16 (HP 200 + 320 = 520), AGI 17 (armor 1 + 17/6, dmg 37..43 + 17 = 54..60 avg 57),
/// INT 20 (mana 75 + 240 = 315), MS 275.
/// L10 (+9 levels): STR 16 + 18.9 = 34.9 (floor 34 -> HP 880), AGI 17 + 29.7 = 46.7
/// (armor uses unfloored AGI: 1 + 46.7/6 = 8.7833; attack dmg uses floor 46 -> avg 86),
/// INT 20 + 18 = 38 (mana 75 + 456 = 531).
#[test]
fn weaver_base_stats_and_level_growth() {
    let (mut s, [w, _foe]) = duel(me(), lina_at(600));
    s.observe(w).max_hp.assert_eq(520);
    s.observe(w).max_mana.assert_eq(315);
    s.observe(w)
        .armor
        .assert_eq(fixed!(1) + Fixed::from_ratio(17, 6));
    s.observe(w).move_speed.assert_eq(fixed!(275));
    s.observe(w).attack_damage.assert_eq(57);

    s.hero(w).level(10);
    s.observe(w).max_hp.assert_eq(880);
    s.observe(w).max_mana.assert_eq(531);
    // 1 + (17 + 9 * 3.3) / 6 = 8.78333... (Q16.16 1-LSB rounding between 8.78330 and 8.78334).
    s.observe(w).armor.assert_in(Interval::data(
        "L10 armor 1 + 46.7/6 Q16.16 rounding",
        Fixed::from_ratio(87_830, 10_000)..=Fixed::from_ratio(87_835, 10_000),
    ));
    s.observe(w).attack_damage.assert_eq(86);
}

/// Threads of Fate setup distance (`thread_setup_distance = 700`) and setup time (`1.25s`):
/// - Enemy outside 700u never starts a thread.
/// - Moving outside 700u before 1.25s cancels setup (no damage bonus or slow).
/// - Staying within 700u for 1.25s establishes the thread (+10% damage, 100% slow for 0.4s -> 100 MS).
#[test]
fn weaver_threads_of_fate_setup_distance_cancel_and_establish() {
    let (mut s, [w, foe]) = arena_facing([me().held().no_auto_attack(), lina_at(400).passive()]);

    // Outside 700u: standing nearby does not establish a thread.
    s.hero(foe).at(arena_east(900));
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(57);

    // Hit within 700u, then move foe to 760u mid-setup (0.6s < 1.25s): setup cancels.
    s.hero(foe).at(arena_east(400));
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(0.6.s());
    s.observe(w).attack_damage.assert_eq(57);
    s.hero(foe).at(arena_east(760));
    s.advance(0.9.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(57);

    // Hit within 700u and stay for 1.25s: thread establishes (+10% dmg -> 62, 0.4s slow -> 100 MS).
    s.hero(foe).set_pools(100, 100).at(arena_east(400));
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.0.s());
    s.observe(w).attack_damage.assert_eq(57);
    s.advance(0.4.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(foe).has_effect(Ef::SHUKUCHI_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(100));
    s.observe(w).attack_damage.assert_eq(62);

    // Slow expires after 0.4s (checking at 0.55s after establish -> 1.95s post-hit).
    s.advance(0.55.s());
    s.observe(foe).has_effect(Ef::SHUKUCHI_SLOW).assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(290));
}

/// Threads of Fate L10L talent (`+5%` -> `+15%`), break distance (`890 + 10*level`),
/// and Break disabling Weaver's innate damage bonus.
#[test]
fn weaver_threads_of_fate_talent_break_distance_and_break() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10)
            .talent(TalentSlot::of::<0>())
            .held()
            .no_auto_attack(),
        lina_at(400).passive(),
    ]);
    // L10 base avg dmg 86. With L10L (+15%): 86 + floor(86*15/100) = 86 + 12 = 98.
    s.observe(w).attack_damage.assert_eq(86);

    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.4.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(98);

    // L10 break distance = 890 + 10*10 = 990: stays intact at 950u, breaks at 1050u.
    s.hero(foe).at(arena_east(950));
    s.advance(0.4.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(98);

    s.hero(foe).at(arena_east(1050));
    s.advance(0.8.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(86);

    // Break BEFORE attacking prevents starting a new Threads of Fate link.
    s.hero(foe).set_pools(100, 100).at(arena_east(400));
    s.break_passives(w, 2.s());
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.4.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(86);
}

/// Live Dota 7029: applying Break to Weaver does NOT remove an already-established Threads of Fate
/// link or its damage bonus (`98` stays `98` during Break).
#[test]
fn weaver_threads_of_fate_existing_thread_persists_through_break() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10)
            .talent(TalentSlot::of::<0>())
            .held()
            .no_auto_attack(),
        lina_at(400).passive(),
    ]);
    // Control (passes in both engines): established L10+L10L thread gives 98 avg damage.
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.4.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(98);

    // Break on Weaver: live Dota keeps the existing thread's 98 avg damage for the whole 2s Break
    // (read early, mid and late, so a delayed recompute cannot pass as persistence).
    s.break_passives(w, 2.s());
    s.advance(0.1.s());
    s.observe(w).attack_damage.assert_eq(98);
    s.advance(0.9.s());
    s.observe(w).broken.assert_true();
    s.observe(w).attack_damage.assert_eq(98);
    s.advance(0.8.s());
    s.observe(w).broken.assert_true();
    s.observe(w).attack_damage.assert_eq(98);
}

/// Threads of Fate stacks additively across two enemy heroes (+20%) and ignores lane creeps.
#[test]
fn weaver_threads_of_fate_stacks_across_two_heroes_and_ignores_creeps() {
    let (mut s, [w, foe1, foe2]) = arena_passive([
        me().level(7).learn(Ab::SHUKUCHI, 4),
        lina_at(120),
        Seat::dire(Hero::SVEN).at(ARENA_WEST + Vec2::from_ints(0, 120)),
    ]);
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, ARENA_WEST + Vec2::from_ints(0, -120));
    s.advance(50.ms());
    s.unit(creep).hold();

    // L7 Weaver: AGI 36 -> base avg dmg 76 (73..79).
    s.observe(w).attack_damage.assert_eq(76);

    // Shukuchi hits both enemy heroes and the melee creep within 175u.
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(1.5.s());
    s.observe(foe1)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(foe2)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(creep)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();

    // Two established threads: +20% of the average base damage, 76 + 15 = 91.
    s.observe(w).attack_damage.assert_eq(91);
}

/// Threads of Fate lingers for `death_linger_duration` (5s) when a threaded enemy dies,
/// both after establishment and during setup.
#[test]
fn weaver_threads_of_fate_death_linger_duration() {
    let (mut s, [w, foe1, foe2]) = arena_passive([
        me().level(6).learn(Ab::SHUKUCHI, 3),
        lina_at(120),
        axe_at(500),
    ]);
    // L6 Weaver: AGI 33 -> base avg dmg 73; +10% = 80.
    s.observe(w).attack_damage.assert_eq(73);

    // Kill foe1 after thread establishes: +10% bonus lingers for 5s, then expires.
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(1.5.s());
    s.observe(w).attack_damage.assert_eq(80);
    s.deal_damage(w, foe1, 5000, Dk::Pure);
    s.wait_death(foe1);
    s.advance(2.5.s());
    s.observe(w).attack_damage.assert_eq(80);
    s.advance(3.0.s());
    s.observe(w).attack_damage.assert_eq(73);

    // Kill foe2 mid-setup (0.4s after Shukuchi hit): +10% bonus lingers for 5s then expires.
    s.hero(w).refresh_hero(true, true);
    s.hero(foe2).at(arena_east(120));
    s.advance(0.1.s());
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(0.4.s());
    s.observe(w).attack_damage.assert_eq(73);
    s.deal_damage(w, foe2, 5000, Dk::Pure);
    s.wait_death(foe2);
    s.advance(0.2.s());
    s.observe(w).attack_damage.assert_eq(80);
    s.advance(5.2.s());
    s.observe(w).attack_damage.assert_eq(73);
}

/// Live Dota 7029: the thread (`modifier_weaver_threads_of_fate_established`) lasts 7.25s after the
/// hit (`1.25s` setup + `6.0s` established), then expires and Weaver is back to 86 damage.
/// `dotaoss` never expires it (still established and 94 at 7.7s).
#[test]
fn weaver_threads_of_fate_expires_after_six_seconds_established() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10).held().no_auto_attack(),
        lina_at(400).passive(),
    ]);
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();

    // Control (passes in both engines): at 1.5s, thread is established and grants +10% dmg (94).
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(94);

    // After 6.2s more (7.7s total > 1.25s + 6.0s): live Dota expires thread and drops dmg to 86.
    s.advance(6.2.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(86);
}

/// Live Dota 7029: `Threads of Fate` debuff is basic-dispellable (removed by Basic Dispel,
/// immediately dropping Weaver's +10% attack damage bonus). `dotaoss` marks it undispellable.
#[test]
fn weaver_threads_of_fate_is_basic_dispellable() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10).held().no_auto_attack(),
        lina_at(400).passive(),
    ]);
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();

    // Control (passes in both engines): thread established at 1.5s grants +10% dmg (94).
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(94);

    // Basic dispel removes the thread in live Dota 7029 (dotaoss keeps it).
    s.dispel(foe, false, false);
    s.advance(0.1.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(86);
}

/// Live Dota 7029: learning L10L (`+5%` Threads damage) mid-thread does NOT retroactively increase
/// an already-established thread's bonus (`94` stays `94` until a new thread establishes for `98`).
#[test]
fn weaver_threads_of_fate_talent_snapshots_on_establish() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10).held().no_auto_attack(),
        lina_at(400).passive(),
    ]);
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();

    // Control (passes in both engines): established thread without talent gives +10% (94).
    s.advance(1.5.s());
    s.observe(w).attack_damage.assert_eq(94);

    // Learning L10L mid-thread keeps 94 in live Dota 7029 for the rest of the thread.
    s.hero(w).talent(TalentSlot::of::<0>());
    s.advance(0.2.s());
    s.observe(w).attack_damage.assert_eq(94);
    s.advance(1.5.s());
    s.observe(w).attack_damage.assert_eq(94);
    s.advance(2.5.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(94);
}

// =============================================================================
// 2. The Swarm (Q)
// =============================================================================

/// The Swarm rank sweep (ranks 1..4):
/// - Mana: 110 / 105 / 100 / 95
/// - Cooldown: 44 / 36 / 28 / 20s
/// - Physical damage: 18 / 23 / 28 / 33 (armor -1 applies before damage)
/// - Attack interval: 1.2 / 1.05 / 0.9 / 0.75s (verified across 3 bites)
/// - Armor reduction: -1 per bite stacking
#[test]
fn weaver_the_swarm_rank_sweep_mana_cd_damage_interval_and_armor() {
    let cases: [(u8, i32, u64, i32, u64); 4] = [
        (1, 110, 44, 18, 1200),
        (2, 105, 36, 23, 1050),
        (3, 100, 28, 28, 900),
        (4, 95, 20, 33, 750),
    ];
    let (mut s, [w, foe]) = duel(me().level(7), pudge_at(250));
    // L7 Weaver max mana = 75 + 32*12 = 459.
    let max_mana = 459;

    for (_rank, mana_cost, cd_s, raw_dmg, interval_ms) in cases {
        s.hero(w).learn(Ab::THE_SWARM, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(0.1.s());

        let mark = s.checkpoint();
        s.hero(w)
            .cast_on(Ab::THE_SWARM, arena_east(250))
            .until_cast();
        s.observe(w).mana.assert_eq(max_mana - mana_cost);
        s.observe(w)
            .ability(Ab::THE_SWARM)
            .cooldown
            .assert_eq(cd_s.s());

        s.wait_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
        let beetle = s.summoned(w, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);

        // First bite reduces Pudge armor from 13/6 to 7/6 and deals raw_dmg / 1.07.
        s.advance(100.ms());
        s.observe(foe)
            .armor
            .assert_eq(pudge_base_armor() - fixed!(1));
        let expected_d1 = (raw_dmg * 100 + 53) / 107;
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::THE_SWARM)
            .assert_in(Interval::data(
                "Swarm first bite after -1 armor",
                (expected_d1 - 1)..=(expected_d1 + 1),
            ));

        // Second bite after attack_rate interval -> -2 armor.
        s.advance(interval_ms.ms());
        s.observe(foe)
            .armor
            .assert_eq(pudge_base_armor() - fixed!(2));

        // Third bite after another interval -> -3 armor.
        s.advance(interval_ms.ms());
        s.observe(foe)
            .armor
            .assert_eq(pudge_base_armor() - fixed!(3));

        s.hero(foe).destroy(beetle);
        s.wait_effect_end(foe, Ef::WEAVER_SWARM_DEBUFF);
    }
}

/// The Swarm applies -1 armor BEFORE its first physical damage bite, and scales with Kaya (+6% spell amp).
/// Rank 4: 33 * 1.06 = 34.98; Pudge armor 13/6 - 1 = 7/6 (mult 1/1.07) -> 34.98 / 1.07 = 32.69 -> 33.
#[test]
fn weaver_the_swarm_armor_order_and_kaya_spell_amp() {
    let (mut s, [w, foe]) = duel(
        me().level(7).learn(Ab::THE_SWARM, 4).item(Item::KAYA),
        pudge_at(200),
    );
    let mark = s.checkpoint();
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(200))
        .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    s.advance(100.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::THE_SWARM)
        .assert_eq(33);
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(1));
}

/// The Swarm talents:
/// - L15L (`special_bonus_unique_weaver_4`): +1 attack to destroy beetle (R4: 5 -> 6 hero attacks).
/// - L20L (`special_bonus_unique_weaver_3`): +0.5 armor reduction per bite (-1.0 -> -1.5 per bite).
#[test]
fn weaver_the_swarm_talents_armor_reduction_and_destroy_attacks() {
    let (mut s, [w, foe, hitter]) = arena_facing([
        me().level(20)
            .learn(Ab::THE_SWARM, 4)
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .passive(),
        pudge_at(200).passive(),
        // Start hitter behind Weaver so no second Swarm beetle latches onto hitter.
        // L1 Lina (BAT 1.6, 121 AS -> 1.32s/attack, 0.54s attack point, 1000 proj speed).
        Seat::dire(Hero::LINA).east(-350).held().no_auto_attack(),
    ]);
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(200))
        .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    let beetle = s.summoned(w, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);

    // First bite: -1.5 armor; second bite (0.75s later): -3.0 armor.
    s.advance(100.ms());
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - Fixed::from_ratio(3, 2));
    s.advance(750.ms());
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(3));

    // Move hitter to east(500) (300u east of Pudge -> 0.30s flight) and continuously attack beetle.
    // 5 hits land by ~6.1s (beetle alive with 6 destroy_attacks = 5 base + 1 L15L), 6th kills at ~7.4s.
    s.hero(hitter).at(arena_east(500));
    s.advance(100.ms());
    s.hero(hitter).attack(beetle);
    s.advance(6.6.s());
    s.observe(beetle).alive.assert_true();
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_true();

    s.wait_death(beetle);
    s.hero(hitter).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_false();
    s.observe(foe).armor.assert_eq(pudge_base_armor());
}

/// The Swarm lifecycle:
/// - Refresher double-cast cannot latch a second beetle onto an already-Swarmed host.
/// - Latched beetle survives Weaver's death and keeps ticking.
/// - Destroying the beetle immediately clears the debuff and restores armor.
#[test]
fn weaver_the_swarm_lifecycle_single_host_owner_death_and_destroy() {
    let (mut s, [w, foe]) = duel(
        me().level(18)
            .learn(Ab::THE_SWARM, 4)
            .item("item_refresher"),
        pudge_at(200),
    );
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(200))
        .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    let beetle = s.summoned(w, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);

    // Refresher second cast cannot latch a second beetle onto Pudge.
    s.hero(w).use_item("item_refresher").until_cast();
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(200))
        .until_cast();
    s.advance(1.5.s());
    // Elapsed ~1.8s since first latch (bites at 0s, 0.75s, 1.5s -> 3 stacks, not 6).
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(3));

    // Kill Weaver via suicide (no kill XP to foe): latched beetle survives and continues biting.
    s.hero(w).suicide();
    s.wait_death(w);
    s.advance(0.8.s());
    s.observe(beetle).alive.assert_true();
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(4));

    // Destroying the beetle removes the debuff immediately.
    s.hero(foe).destroy(beetle);
    s.wait_effect_end(foe, Ef::WEAVER_SWARM_DEBUFF);
    s.observe(foe).armor.assert_eq(pudge_base_armor());
}

/// The Swarm interactions in Dota 7.42a:
/// - Beetles latch onto BKB (Debuff Immune) targets and deal physical damage, while BKB suppresses
///   the armor reduction (`2.1667` unchanged, damage `33 / 1.13 = 29..30`).
/// - Swarm debuff is undispellable even by Strong Dispel.
#[test]
fn weaver_the_swarm_interactions_bkb_and_undispellable() {
    let (mut s, [w, foe]) = duel(
        me().level(7).learn(Ab::THE_SWARM, 4),
        pudge_at(200).item("item_black_king_bar"),
    );

    // BKB active before Swarm arrives: beetle still latches and deals physical damage,
    // while BKB suppresses Swarm's armor reduction.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mark = s.checkpoint();
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(200))
        .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_true();
    s.observe(foe).armor.assert_eq(pudge_base_armor());
    // R4 raw 33 on unsuppressed Pudge armor 13/6 (/1.13 = 29.2 -> 29..30).
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::THE_SWARM)
        .assert_in(Interval::data(
            "Swarm R4 physical damage vs 13/6 armor",
            29..=30,
        ));

    // Strong dispel does NOT remove Swarm debuff.
    s.dispel(foe, true, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_true();
}

/// The Swarm Shard (`shard_cooldown_reduction = 2` is a leftover KV): in live Dota 7029 a latched
/// beetle killed by an enemy hero's attacks (5 pips at R4) does NOT refund The Swarm's cooldown, so
/// the cooldown read 4.0s after the cast is exactly `20 - 4 = 16s`. `dotaoss` subtracts 2s per
/// beetle death (`14s`). The kill is a real attack kill: a cheat `ForceKill` (no attacker) would not
/// prove anything about an on-death refund.
#[test]
fn weaver_the_swarm_shard_does_not_reduce_cooldown_on_beetle_death() {
    let (mut s, [w, foe, hitter]) = arena_passive([
        me().level(7).learn(Ab::THE_SWARM, 4).shard(),
        pudge_at(200),
        Seat::dire(Hero::LINA).east(450).items([
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
        ]),
    ]);
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(200))
        .until_cast();
    // Control (passes in both engines): R4 Swarm enters its full 20s cooldown on the cast tick.
    s.observe(w)
        .ability(Ab::THE_SWARM)
        .cooldown
        .assert_eq(20.s());
    s.advance(0.6.s());
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_true();
    let beetle = s.summoned(w, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);

    // Lina's attacks pop the latched beetle (5 hero hits at R4) well before the 4.0s read.
    s.hero(hitter).attack(beetle);
    s.advance(3.4.s());
    s.observe(beetle).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_false();
    // RED: live Dota 7029 refunds nothing (16s left, read up to one 30 Hz frame early on Dota's
    // float clock); dotaoss refunds 2s (14s left).
    s.observe(w)
        .ability(Ab::THE_SWARM)
        .cooldown
        .assert_in(Interval::data(
            "20s cooldown minus 4.0s elapsed, within one frame",
            (16.s() - 34.ms())..=16.s(),
        ));
}

/// Weaver and a Pudge 400 units east of him, both told to hold, with a rank 4 beetle on Pudge.
/// Pudge faces `arena_east(facing_east)`, and his Hearts let him outlast the whole ride.
fn swarmed_and_holding(facing_east: i32) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [w, foe]) = arena_of([
        me().level(7)
            .learn(Ab::THE_SWARM, 4)
            .held()
            .no_auto_attack(),
        pudge_at(400)
            .facing(arena_east(facing_east))
            .items([Item::HEART, Item::HEART, Item::HEART])
            .held()
            .no_auto_attack(),
    ]);
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(400))
        .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    let beetle = s.summoned(w, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);
    (s, w, foe, beetle)
}

/// A beetle rides its host without shoving it: a host told to hold stands on its spot for the whole
/// ride.
#[test]
fn weaver_the_swarm_beetle_does_not_push_a_host_that_holds_its_ground() {
    let (mut s, _w, foe, beetle) = swarmed_and_holding(900);
    s.advance(3.s());
    // Control: the beetle is riding and has bitten, so it has been on the host all along.
    s.observe(beetle).alive.assert_true();
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_true();
    s.observe(foe).pos.assert_eq(arena_east(400));
}

/// A latched beetle stands 64 units in front of its host, in the direction the host faces.
#[test]
fn weaver_the_swarm_beetle_stands_64_units_in_front_of_its_host() {
    let (mut s, _w, foe, beetle) = swarmed_and_holding(900);
    s.advance(200.ms());
    // Control: the same latch has bitten once.
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(1));
    s.observe(beetle).pos.assert_eq(arena_east(464));
}

/// Rank 4 beetles bite every 0.75 seconds (`attack_rate`), which is 22.5 frames: a frame lost at
/// every bite costs the host's attacker one bite in every 45. Fifteen seconds hold bites 0 to 20.
#[test]
fn weaver_the_swarm_rank_4_beetle_bites_21_times_in_15_seconds() {
    let (mut s, _w, foe, _beetle) = swarmed_and_holding(900);
    // Control: the first bite lands with the latch and the second within a frame of 0.75 seconds.
    s.advance(900.ms());
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(2));
    s.advance(14.267.s());
    s.observe(foe)
        .armor
        .assert_eq(pudge_base_armor() - fixed!(21));
}

/// The host may turn on its own beetle: a hero's five attacks destroy a rank 4 one.
#[test]
fn weaver_the_swarm_host_destroys_its_own_beetle_with_five_attacks() {
    // Face west toward Weaver so separation nudges the beetle behind the host.
    let (mut s, _w, foe, beetle) = swarmed_and_holding(0);
    s.advance(500.ms());
    s.hero(foe).attack(beetle);
    s.advance(1.s());
    // Control: one attack does not destroy it.
    s.observe(beetle).alive.assert_true();
    // Four more at Pudge's 1.5 seconds an attack.
    s.advance(9.s());
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_false();
}

// =============================================================================
// 3. Shukuchi (W)
// =============================================================================

/// Shukuchi rank sweep (ranks 1..4):
/// - Mana: 65 at all ranks
/// - Cooldown: 15 / 12 / 9 / 6s
/// - Magical damage: 100 / 130 / 160 / 190 (on Pudge 26.6% MR -> 73 / 95 / 117 / 139)
/// - Fade time: 0.25s (phased immediately, not invisible at 0.15s, invisible at 0.35s)
/// - Duration: 4.0s (active at 3.7s, ended at 4.2s)
/// - Hits each enemy once per cast
#[test]
fn weaver_shukuchi_rank_sweep_mana_cd_damage_fade_and_duration() {
    let cases: [(u8, u64, i32); 4] = [(1, 15, 73), (2, 12, 95), (3, 9, 117), (4, 6, 139)];
    let (mut s, [w, foe]) = duel(me().level(7), pudge_at(120));
    let max_mana = 459;

    for (_rank, cd_s, expected_dmg) in cases {
        s.hero(w).learn(Ab::SHUKUCHI, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(0.1.s());

        let mark = s.checkpoint();
        s.hero(w).cast(Ab::SHUKUCHI).until_cast();
        s.observe(w).mana.assert_eq(max_mana - 65);
        s.observe(w)
            .ability(Ab::SHUKUCHI)
            .cooldown
            .assert_in(Interval::data(
                "Shukuchi CD on cast",
                (cd_s.s() - 150.ms())..=cd_s.s(),
            ));
        s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
        s.observe(w).phased.assert_true();

        // Fade time 0.25s: not invisible at 0.15s, invisible at 0.35s.
        s.advance(150.ms());
        s.observe(w).invisible.assert_false();
        s.advance(200.ms());
        s.observe(w).invisible.assert_true();

        // Single damage instance per cast.
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SHUKUCHI)
            .assert_eq(expected_dmg);
        s.advance(0.5.s());
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SHUKUCHI)
            .assert_eq(expected_dmg);

        // Duration 4.0s: active at 3.7s, gone at 4.2s.
        s.advance(2.85.s());
        s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
        s.advance(0.5.s());
        s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_false();
        s.observe(w).invisible.assert_false();
    }
}

/// Shukuchi speed override, unslowable behavior, 550 cap, and talents (L10R +50 MS -> 600,
/// L15R +90 dmg -> 280 raw / 205 on Pudge, L25R -3s CD -> 3s at R4).
#[test]
fn weaver_shukuchi_speed_unslowable_cap_and_talents() {
    let (mut s, [w, foe]) = duel(
        me().level(25)
            .learn(Ab::SHUKUCHI, 4)
            .items([Item::TRAVEL_BOOTS, Item::YASHA]),
        pudge_at(120).item("item_diffusal_blade"),
    );

    // Apply Diffusal slow, then drop it so Pudge INT returns to 16 (MR 26.6%).
    s.hero(foe)
        .use_item_on("item_diffusal_blade", w)
        .until_effect(w, Ef::DIFFUSAL_BLADE_SLOW);
    s.hero(foe)
        .drop_item("item_diffusal_blade", arena_east(120));
    s.advance(100.ms());

    // Shukuchi overrides Diffusal slow and caps at 550 MS even with Travel Boots + Yasha.
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.observe(w).move_speed.assert_eq(fixed!(550));
    s.wait_effect_end(w, Ef::WEAVER_SHUKUCHI);

    // Learn L10R (+50 Shukuchi MS), L15R (+90 dmg), and L25R (-3s CD), then cast Shukuchi.
    s.hero(w)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.observe(w).move_speed.assert_eq(fixed!(600));
    s.observe(w).ability(Ab::SHUKUCHI).cooldown.assert_eq(3.s());
    s.advance(200.ms());
    // 280 * 0.734 = 205.52 -> 205 on Pudge.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SHUKUCHI)
        .assert_eq(205);
}

/// Live Dota 7029: learning L10R (`+50` Shukuchi MS) while Shukuchi is active does NOT change
/// the active buff's speed (stays 550); the next cast has 600 MS. `dotaoss` live-updates it to 600.
#[test]
fn weaver_shukuchi_l10r_talent_snapshots_on_cast() {
    let (mut s, [w, _foe]) = duel(me().level(10).learn(Ab::SHUKUCHI, 4), lina_at(500));

    // Control (passes in both engines): active Shukuchi without talent has 550 MS.
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.observe(w).move_speed.assert_eq(fixed!(550));

    // Learning L10R mid-Shukuchi keeps 550 in live Dota 7029 for the rest of the 4s buff
    // (dotaoss jumps to 600).
    s.hero(w).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(w).move_speed.assert_eq(fixed!(550));
    s.advance(1.5.s());
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
    s.observe(w).move_speed.assert_eq(fixed!(550));
    s.advance(1.5.s());
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
    s.observe(w).move_speed.assert_eq(fixed!(550));
}

/// Shukuchi interactions:
/// - Kaya (+6% spell amp) scales damage; Gleipnir (+60 AoE: 175 -> 235) extends hit radius.
/// - BKB reduces Shukuchi magical damage by 60% (148 -> 59).
/// - Shukuchi buff is undispellable.
/// - Silence blocks Shukuchi; Root allows Shukuchi; `IGNORE_CHANNEL` keeps Meteor Hammer channeling.
#[test]
fn weaver_shukuchi_kaya_gleipnir_bkb_dispel_silence_root_and_channel() {
    let (mut s, [w, foe]) = duel(
        me().level(7)
            .learn(Ab::SHUKUCHI, 4)
            .item(Item::KAYA)
            .item("item_meteor_hammer"),
        pudge_at(210).item("item_black_king_bar"),
    );

    // At 210u (> 175u base radius), Shukuchi deals 0 damage.
    let m0 = s.checkpoint();
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::SHUKUCHI)
        .assert_eq(0);

    // Shukuchi buff is undispellable.
    s.dispel(w, true, true);
    s.advance(100.ms());
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
    s.wait_effect_end(w, Ef::WEAVER_SHUKUCHI);

    // Gleipnir (+60 AoE -> 235u > 210u) lets Shukuchi hit at 210u with Kaya +6% amp (148).
    s.hero(w).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHUKUCHI)
        .assert_eq(148);
    s.wait_effect_end(w, Ef::WEAVER_SHUKUCHI);

    // BKB applies 60% MR (148 * 0.40 = 59 damage).
    s.hero(w).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::SHUKUCHI)
        .assert_eq(59);
    s.wait_effect_end(w, Ef::WEAVER_SHUKUCHI);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // Silence blocks Shukuchi; Root allows Shukuchi.
    s.hero(w).refresh_hero(true, true);
    s.hero(foe).control(w, ControlKind::Silence, 1.5.s());
    s.hero(w).try_cast(Ab::SHUKUCHI).allow_rejected();
    s.advance(200.ms());
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_false();
    s.wait_status_end(w, Sf::SILENCED);

    s.hero(w).root_self(1.5.s());
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
    s.wait_effect_end(w, Ef::WEAVER_SHUKUCHI);

    // IGNORE_CHANNEL: casting Shukuchi mid Meteor Hammer channel does NOT interrupt the channel.
    s.hero(w).refresh_hero(true, true);
    s.hero(w).use_item_on("item_meteor_hammer", arena_east(210));
    s.advance(0.6.s());
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();
    s.wait_status(foe, Sf::STUNNED);
    s.observe(foe).stunned.assert_true();
}

/// Shukuchi Shard (`SHUKUCHI_GEMINATE_MARK`):
/// - Damaging enemies in Shukuchi marks them for 4.6s.
/// - Exiting Shukuchi via attacking another target fires a delayed (0.2s) Geminate strike on
///   marked targets within 1200u and consumes the mark, while ignoring marked targets beyond 1200u.
#[test]
fn weaver_shukuchi_shard_mark_strike_and_1200_radius() {
    let (mut s, [w, foe, far]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::SHUKUCHI, 4), (Ab::GEMINATE_ATTACK, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        lina_at(300).passive(),
        sven_at(100).passive(),
    ]);
    let creep = s.spawn_demo_melee_creep(w, Team::Dire, ARENA_WEST + Vec2::from_ints(0, 120));
    s.advance(50.ms());
    s.unit(creep).hold();

    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.wait_status(w, Sf::INVISIBLE);
    s.observe(creep)
        .has_effect(Ef::SHUKUCHI_GEMINATE_MARK)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::SHUKUCHI_GEMINATE_MARK)
        .assert_true();

    // Move Sven outside 1200u mark radius before exiting Shukuchi.
    s.hero(far).at(arena_east(1300));
    s.advance(100.ms());

    // Attack Lina to exit Shukuchi: strikes creep (120u <= 1200u) and NOT Sven (1300u > 1200u).
    let mark = s.checkpoint();
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.observe(w).invisible.assert_false();

    s.advance(0.6.s());
    // L7 Weaver (73..79) + R4 Geminate (+65) = 138..144 on 2-armor creep (/1.12) = 123..129.
    s.observe_damage_since(mark, creep)
        .assert_in(Interval::data(
            "Shard Shukuchi Geminate strike on 2-armor creep",
            121..=131,
        ));
    s.observe_damage_since(mark, far).assert_eq(0);
}

/// Shukuchi Shard: natural expiry of Shukuchi (after 4.0s without attacking) also fires the
/// delayed Geminate strike on marked targets within 1200u (with active +10% Threads of Fate bonus).
#[test]
fn weaver_shukuchi_shard_mark_triggers_on_natural_expiry() {
    let (mut s, [w, foe]) = duel(
        me().level(7)
            .skills(&[(Ab::SHUKUCHI, 4), (Ab::GEMINATE_ATTACK, 4)])
            .shard(),
        lina_at(100),
    );
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.wait_status(w, Sf::INVISIBLE);
    s.observe(foe)
        .has_effect(Ef::SHUKUCHI_GEMINATE_MARK)
        .assert_true();

    // Let Shukuchi expire naturally (4.0s) and measure post-expiry Shard strike.
    // By t=1.25s Threads of Fate (+10% base dmg) has established on Lina:
    // L7 Weaver (73..79 * 1.10 = 80..86) + R4 Geminate (+65) = 145..151 on Lina (/1.21) = 120..126.
    s.advance(3.4.s());
    let mark = s.checkpoint();
    s.wait_effect_end(w, Ef::WEAVER_SHUKUCHI);
    s.advance(0.6.s());
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "Shard Shukuchi expiry Geminate strike with Threads of Fate on Lina",
        119..=127,
    ));
}

// =============================================================================
// 4. Geminate Attack (E)
// =============================================================================

/// Live Dota 7029: `weaver_geminate_attack` starts with autocast ON when learned so a regular
/// attack immediately procs Geminate Attack.
#[test]
fn weaver_geminate_attack_autocast_starts_enabled_on_learn() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(7)
            .learn(Ab::GEMINATE_ATTACK, 4)
            .held()
            .no_auto_attack(),
        lina_at(300).passive(),
    ]);
    // Control (passes in both engines): ability is learned at rank 4 with 0s cooldown.
    s.observe(w).ability(Ab::GEMINATE_ATTACK).level.assert_eq(4);
    s.observe(w)
        .ability(Ab::GEMINATE_ATTACK)
        .cooldown
        .assert_eq(0.s());

    // Autocast is ON by default (live Dota 7029).
    s.observe(w).ability(Ab::GEMINATE_ATTACK).on.assert_true();
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.observe(w)
        .ability(Ab::GEMINATE_ATTACK)
        .cooldown
        .assert_in(Interval::data(
            "autocast Geminate enters 3s CD",
            2.0.s()..=3.s(),
        ));
}

/// Geminate Attack rank sweep (ranks 1..4) via manual cast:
/// - Cooldown: 9 / 7 / 5 / 3s
/// - Delay: 0.25s
/// - Bonus damage: +20 / +35 / +50 / +65 (on ranged Lina, armor 3.5 -> /1.21, zero melee block)
#[test]
fn weaver_geminate_attack_rank_sweep_cd_delay_and_bonus_damage() {
    let cases: [(u8, u64, i32); 4] = [(1, 9, 20), (2, 7, 35), (3, 5, 50), (4, 3, 65)];
    let (mut s, [w, foe]) = arena_facing([
        me().level(7).held().no_auto_attack(),
        lina_at(300).passive(),
    ]);
    // L7 Weaver: attack dmg 73..79; ranged Lina armor 3.5 -> mult 1/1.21.
    for (_rank, cd_s, bonus_dmg) in cases {
        // Move Lina beyond Threads of Fate break distance (960u at L7) so prior rank does not add +10% dmg.
        s.hero(foe).at(arena_east(1200));
        s.advance(0.6.s());
        s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
        s.hero(w)
            .learn(Ab::GEMINATE_ATTACK, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(w).cast_on(Ab::GEMINATE_ATTACK, foe).until_cast();
        s.hero(w).stop();
        s.observe(w)
            .ability(Ab::GEMINATE_ATTACK)
            .cooldown
            .assert_in(Interval::data(
                "Geminate CD after manual cast",
                (cd_s.s() - 0.6.s())..=cd_s.s(),
            ));

        // Wait for main projectile (~0.33s) + 0.25s delay + extra projectile (~0.33s).
        s.advance(1.0.s());
        // Total raw = (73..79) + (73..79 + bonus_dmg), divided by 1.21.
        let lo = (146 + bonus_dmg) * 100 / 121 - 2;
        let hi = (158 + bonus_dmg) * 100 / 121 + 2;
        s.observe_damage_since(mark, foe).assert_in(Interval::data(
            "main + Geminate extra attack on Lina",
            lo..=hi,
        ));
    }
}

/// Geminate Attack talents:
/// - L20R (`special_bonus_unique_weaver_2`): +60 Geminate bonus damage (65 -> 125 at R4).
/// - L25L (`special_bonus_unique_weaver_5`): +1 Geminate Attack (2 extra attacks at 0.25s and 0.50s).
#[test]
fn weaver_geminate_attack_talents_bonus_damage_and_extra_attack() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::GEMINATE_ATTACK, 4)
            .talent(TalentSlot::of::<5>())
            .talent(TalentSlot::of::<6>())
            .held()
            .no_auto_attack(),
        lina_at(300).item("item_heart").passive(),
    ]);
    // L25 Weaver: AGI 96 -> attack dmg 133..139.
    // Lina armor 3.5 (/1.21): main = 110..115; each extra (+125 -> 258..264) = 213..218.
    let mark = s.checkpoint();
    s.hero(w).cast_on(Ab::GEMINATE_ATTACK, foe).until_cast();
    s.hero(w).stop();

    // Timeline from cast launch (300u / 900 = 0.33s flight):
    // - t=0.45s: main landed (~110..115), 1st extra in flight (launched at 0.25s, lands at ~0.58s)
    // - t=0.70s: main + 1st extra landed (~323..333), 2nd extra in flight (launched at 0.50s, lands at ~0.83s)
    // - t=1.05s: main + 2 extra attacks landed (~536..552)
    s.advance(0.45.s());
    s.observe_damage_since(mark, foe)
        .assert_in(Interval::data("main attack only", 108..=118));
    s.advance(0.25.s());
    s.observe_damage_since(mark, foe)
        .assert_in(Interval::data("main + 1st extra attack (+125)", 320..=338));
    s.advance(0.35.s());
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "main + 2 extra attacks (+125 each)",
        532..=556,
    ));
}

/// Geminate Attack `bonus_potency` (15%) amplifies `apply_effectiveness` item procs:
/// Diffusal Blade burns 40 mana on main attack + 46 mana (+15%) on Geminate extra attack = 86 total.
#[test]
fn weaver_geminate_attack_bonus_potency_diffusal_mana_burn() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(7)
            .learn(Ab::GEMINATE_ATTACK, 4)
            .item("item_diffusal_blade")
            .held()
            .no_auto_attack(),
        lina_at(300).passive(),
    ]);
    // Lina L1 max mana = 411 (regen 1.4/s). Main burns 40, Geminate (+15%) burns 46 -> 86 total;
    // over 1.0s Lina regens ~1.4 mana -> 411 - 86 + 1 = 325..327.
    s.observe(foe).mana.assert_eq(411);
    s.hero(w).cast_on(Ab::GEMINATE_ATTACK, foe).until_cast();
    s.hero(w).stop();
    s.advance(1.0.s());
    s.observe(foe).mana.assert_in(Interval::data(
        "411 - (40 + 46) burn + ~1.4 regen over 1s",
        325..=327,
    ));
}

/// Geminate Attack interactions:
/// - Pierces BKB (`SPELL_IMMUNITY_ENEMIES_YES`).
/// - Disabled by Break (`IsBreakable = 1`).
/// - Illusions do NOT proc Geminate Attack.
#[test]
fn weaver_geminate_attack_bkb_break_and_illusions() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(7)
            .learn(Ab::GEMINATE_ATTACK, 4)
            .item("item_manta")
            .held()
            .no_auto_attack(),
        lina_at(300).item("item_black_king_bar").passive(),
    ]);

    // Break prevents Geminate Attack from triggering.
    s.break_passives(w, 2.s());
    s.hero(w)
        .try_cast_on(Ab::GEMINATE_ATTACK, foe)
        .allow_rejected();
    s.advance(0.8.s());
    s.observe(w)
        .ability(Ab::GEMINATE_ATTACK)
        .cooldown
        .assert_eq(0.s());
    s.wait_status_end(w, Sf::BROKEN);

    // Pierces BKB.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(w).cast_on(Ab::GEMINATE_ATTACK, foe).until_cast();
    s.hero(w).stop();
    s.observe(w)
        .ability(Ab::GEMINATE_ATTACK)
        .cooldown
        .assert_in(Interval::data(
            "Geminate pierces BKB and starts 3s CD",
            2.0.s()..=3.s(),
        ));
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // Manta illusion does not proc Geminate Attack.
    s.hero(w).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(w).use_item("item_manta").until_cast();
    s.advance(0.2.s());
    let ill = s.illusion(w, 0);
    s.hero(w).at(arena_east(-350)).stop();
    s.unit(ill).stop();
    s.advance(100.ms());
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(0.6.s());
    s.observe(ill)
        .ability(Ab::GEMINATE_ATTACK)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7029: Weaver's Aghanim's Shard only upgrades Shukuchi (`HasShardUpgrade = 1`),
/// NOT Geminate Attack (`shard_beetle_search_range` in KV is inactive). Proccing Geminate Attack
/// does NOT fire extra attacks at Swarmed hosts (`~105` Swarm-only damage over 1.8s).
/// `dotaoss` erroneously fires a free Geminate strike at Swarmed hosts within 1200u (`~220` dmg).
#[test]
fn weaver_geminate_attack_shard_does_not_strike_swarmed_hosts() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::THE_SWARM, 4), (Ab::GEMINATE_ATTACK, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        // Place Lina behind Weaver (-300u) so Swarm cast east only latches onto host at +900u.
        Seat::dire(Hero::LINA).east(-300).passive(),
    ]);
    let host = s.spawn_demo_melee_creep(w, Team::Dire, arena_east(700));
    s.advance(50.ms());
    s.unit(host).hold();

    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(700))
        .until_effect(host, Ef::WEAVER_SWARM_DEBUFF);

    let mark = s.checkpoint();
    s.hero(w).cast_on(Ab::GEMINATE_ATTACK, foe).until_cast();
    s.hero(w).stop();
    s.advance(1.8.s());

    // Control (passes in both engines): primary target Lina takes full main + Geminate damage.
    s.observe_damage_since(mark, foe)
        .assert_in(Interval::data("main + R4 Geminate on Lina", 170..=196));
    // Live Dota 7029: Swarmed creep takes ONLY Swarm ticks (~95..115), NO Shard Geminate strike.
    // dotaoss adds an extra Geminate strike (~220+ total).
    s.observe_damage_since(mark, host).assert_in(Interval::data(
        "Swarm ticks only on Swarmed creep (no Shard Geminate)",
        85..=125,
    ));
}

// =============================================================================
// 5. Time Lapse (R) & Scepter Ally Time Lapse
// =============================================================================

/// Time Lapse rank sweep (ranks 1..3) + Scepter -10s CD reduction:
/// - Mana cost: 150 / 75 / 0 (verified by setting mana below cost on R1/R2 and checking R3 works at 0 mana)
/// - Cooldown: 70 / 55 / 40s (Scepter: 60 / 45 / 30s)
/// - Shared cooldown with `weaver_time_lapse_ally`
#[test]
fn weaver_time_lapse_rank_sweep_mana_cd_and_scepter_cdr() {
    let cases: [(u8, i32, u64); 3] = [(1, 150, 70), (2, 75, 55), (3, 0, 40)];
    let (mut s, [w, _foe]) = duel(me().level(18), lina_at(600));

    for (rank, mana_cost, base_cd) in cases {
        s.hero(w).learn(Ab::TIME_LAPSE, 1).refresh_hero(true, true);
        s.advance(0.1.s());

        // Verify mana threshold: at (mana_cost - 10) mana, cast is rejected; at full mana, cast succeeds.
        if mana_cost > 0 {
            s.hero(w).set_vitals(None, Some(mana_cost - 10));
            s.hero(w).try_cast(Ab::TIME_LAPSE).expect_any_rejected();
            s.hero(w).refresh_hero(false, true);
            s.advance(0.1.s());
        } else {
            s.hero(w).set_vitals(None, Some(0));
        }

        s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
        s.observe(w)
            .ability(Ab::TIME_LAPSE)
            .cooldown
            .assert_in(Interval::data(
                &format!("Time Lapse R{rank} CD"),
                (base_cd.s() - 150.ms())..=base_cd.s(),
            ));
    }

    // Scepter reduces R3 CD from 40s to 30s.
    s.hero(w).scepter().refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
    s.advance(100.ms());
    s.observe(w)
        .ability(Ab::TIME_LAPSE)
        .cooldown
        .assert_in(Interval::data("Scepter R3 CD 30s", 29.7.s()..=30.s()));
}

/// Time Lapse rewinds position, HP, and mana to 5 seconds prior, applies Strong Dispel,
/// and disjoints incoming projectiles (Sven Storm Bolt launched from 600u away).
#[test]
fn weaver_time_lapse_rewinds_pos_hp_mana_dispels_and_disjoints() {
    let (mut s, [w, sven]) = duel(
        me().level(6).learn(Ab::TIME_LAPSE, 1),
        sven_at(200)
            .learn(Ab::STORM_BOLT, 1)
            .item("item_diffusal_blade"),
    );

    // Plateau 1: ARENA_WEST, 100% HP (720 at L6), 60% mana (~261 of 435).
    s.hero(w).set_pools(100, 60);
    s.advance(1.5.s());
    let hp_before = s.observe(w).hp;

    // Move to east(800) (600u from Sven at east(200)), drop HP to 30%, refill mana to 100%, wait 4.0s.
    s.hero(w).at(arena_east(800)).set_pools(30, 100);
    s.advance(4.0.s());

    // Apply Diffusal slow, then Sven casts Storm Bolt from 600u (0.6s flight > 0.3s Time Lapse cast point).
    s.hero(sven)
        .use_item_on("item_diffusal_blade", w)
        .until_effect(w, Ef::DIFFUSAL_BLADE_SLOW);
    s.hero(sven).cast_on(Ab::STORM_BOLT, w).until_cast();
    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();

    // Rewound to ARENA_WEST, HP restored to Plateau 1, mana rewound to ~60%, slow dispelled, bolt disjointed.
    s.observe(w).pos.assert_eq(ARENA_WEST);
    (hp_before - s.observe(w).hp).assert_in(Interval::data("rewound to Plateau 1 HP", -15..=15));
    s.observe(w)
        .mana
        .assert_in(Interval::data("rewound to Plateau 1 ~60% mana", 250..=285));
    s.observe(w)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.advance(1.0.s());
    s.observe(w).stunned.assert_false();
}

/// Time Lapse rewinds HP in BOTH directions (up AND down) under Ancient Apparition's Ice Blast,
/// without dispelling Ice Blast.
#[test]
fn weaver_time_lapse_rewinds_hp_both_directions_under_ice_blast() {
    let (mut s, [w, aa]) = duel(
        me().level(12).learn(Ab::TIME_LAPSE, 2),
        dire(Hero::ANCIENT_APPARITION, 800)
            .level(6)
            .learn(Ab::ICE_BLAST, 1),
    );
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(0.3.s());
    s.hero(aa)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(w, Ef::ICE_BLAST);

    // 90% HP 5s ago -> 45% HP now -> Time Lapse restores HP UP despite Ice Blast.
    s.hero(w).set_pools(90, 100);
    let hp_high = s.observe(w).hp;
    s.advance(5.1.s());
    s.hero(w).at(arena_east(450)).set_pools(45, 100);
    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
    s.observe(w).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(w).pos.assert_eq(ARENA_WEST);
    (hp_high - s.observe(w).hp).assert_in(Interval::data(
        "rewound UP to 90% under Ice Blast",
        -50..=80,
    ));

    // Refresh both; 45% HP 5s ago -> 90% HP now -> Time Lapse rewinds HP DOWN.
    s.hero(w).refresh_hero(true, true);
    s.hero(aa).refresh_hero(true, true);
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(0.3.s());
    s.hero(aa)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(w, Ef::ICE_BLAST);

    s.hero(w).set_pools(45, 100);
    let hp_low = s.observe(w).hp;
    s.advance(5.1.s());
    s.hero(w).at(arena_east(450)).set_pools(90, 100);
    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
    s.observe(w).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(w).pos.assert_eq(ARENA_WEST);
    (hp_low - s.observe(w).hp).assert_in(Interval::data(
        "rewound DOWN to 45% under Ice Blast",
        -50..=80,
    ));
}

/// Time Lapse counts only living history across Aegis death/respawn:
/// dying with Aegis and immediately casting Time Lapse rewinds to 5 living seconds prior.
#[test]
fn weaver_time_lapse_rewinds_to_living_history_after_aegis() {
    let (mut s, [w, foe]) = duel(
        me().level(6).learn(Ab::TIME_LAPSE, 1).item(Item::AEGIS),
        lina_at(1000),
    );
    s.hero(w).set_pools(50, 100);
    let hp_half = s.observe(w).hp;
    s.advance(5.1.s());

    // Move away and die with Aegis (5s reincarnation delay).
    s.hero(w).at(arena_east(450));
    s.deal_damage(foe, w, 10_000, Dk::Pure);
    s.wait_death(w);
    s.advance(5.3.s());
    s.observe(w).alive.assert_true();
    s.observe(w).pos.assert_outside(ARENA_WEST, fixed!(300));

    // Time Lapse rewinds back to ARENA_WEST and ~50% living HP (ignoring dead time).
    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
    s.observe(w).pos.assert_eq(ARENA_WEST);
    (hp_half - s.observe(w).hp).assert_in(Interval::data(
        "rewound to living 50% HP + 5s regen",
        -40..=10,
    ));
}

/// Time Lapse can be cast while Rooted by Rod of Atos and clears the Root via Strong Dispel.
#[test]
fn weaver_time_lapse_castable_while_rooted_and_dispels_atos() {
    let (mut s, [w, foe]) = duel(
        me().level(6).learn(Ab::TIME_LAPSE, 1),
        lina_at(500).item("item_rod_of_atos"),
    );
    s.advance(1.s());
    s.hero(foe)
        .use_item_on("item_rod_of_atos", w)
        .until_effect(w, Ef::ROD_OF_ATOS_DEBUFF);
    s.observe(w).rooted.assert_true();

    s.hero(w).cast(Ab::TIME_LAPSE).until_cast();
    s.observe(w).rooted.assert_false();
    s.observe(w)
        .has_effect(Ef::ROD_OF_ATOS_DEBUFF)
        .assert_false();
}

/// Scepter Ally Time Lapse:
/// - Cast range 500 (700 with Aether Lens +200).
/// - Rewinds ally's pos/HP, strong-dispels a stunned ally, spends Weaver's mana (150 at R1),
///   and shares cooldown (60s at R1 with Scepter) with self Time Lapse.
#[test]
fn weaver_time_lapse_scepter_ally_rewind_strong_dispel_range_and_shared_cd() {
    let (mut s, [w, foe, ally]) = arena_passive([
        me().level(6).learn(Ab::TIME_LAPSE, 1).scepter(),
        lina_at(900),
        Seat::rad(Hero::SVEN).east(200),
    ]);
    // L6 Weaver with Aghanim's Blessing (no bonus stats): max_mana = 75 + 30*12 = 435.
    s.observe(w).max_mana.assert_eq(435);
    let ally_hp0 = s.observe(ally).hp;

    s.advance(5.1.s());
    s.hero(ally).at(arena_east(400)).set_pools(20, 100);
    s.hero(foe).stun(ally, 3.s());
    s.observe(ally).stunned.assert_true();

    // Cast Time Lapse Ally on stunned Sven (400u <= 500u).
    s.hero(w).cast_on(Ab::TIME_LAPSE_ALLY, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).pos.assert_eq(arena_east(200));
    (ally_hp0 - s.observe(ally).hp).assert_in(Interval::data("ally HP rewound to full", -5..=5));
    s.observe(ally).stunned.assert_false();
    s.observe(w).mana.assert_eq(435 - 150);
    // Dota hands the shared cooldown on to the other spell with its next think of 0.1 seconds, so both
    // are read half a second after the cast.
    s.advance(400.ms());
    s.observe(w)
        .ability(Ab::TIME_LAPSE)
        .cooldown
        .assert_in(Interval::data(
            "Shared R1 Scepter CD 60s, 0.5 s in, one think late",
            59.4.s()..=59.7.s(),
        ));
    s.observe(w)
        .ability(Ab::TIME_LAPSE_ALLY)
        .cooldown
        .assert_in(Interval::data(
            "Ally R1 Scepter CD 60s, 0.5 s in, one think late",
            59.4.s()..=59.7.s(),
        ));

    // Aether Lens (+200 cast range -> 700u) lets Weaver cast Ally Time Lapse from 650u without walking.
    s.hero(w).item("item_aether_lens").refresh_hero(true, true);
    s.hero(ally).at(arena_east(650));
    s.advance(0.1.s());
    s.hero(w).cast_on(Ab::TIME_LAPSE_ALLY, ally).until_cast();
    s.observe(w).pos.assert_eq(ARENA_WEST);
}

/// Preserved coverage from legacy combined test: Windrunner Tailwind grants +35% MS (not +35 flat).
#[test]
fn weaver_preserved_windrunner_tailwind_percent_move_speed() {
    let (mut s, [wr, axe]) = arena_passive([
        Seat::rad(Hero::WINDRUNNER).level(13).max_abilities(),
        axe_at(250),
    ]);
    s.observe(wr).move_speed.assert_eq(fixed!(285));
    s.hero(wr)
        .cast_on(Ab::SHACKLESHOT, axe)
        .until_effect(wr, Ef::TAILWIND);
    s.observe(wr)
        .move_speed
        .assert_eq(Fixed::from_ratio(285 * 135, 100));
}

// =============================================================================
// Meta-review probes
// =============================================================================

/// Threads of Fate: a second hit on an already-threaded hero renews its 6s established thread. The
/// first hit's thread (established 1.25s..7.25s) is renewed by a hit at ~5s, so live Dota 7029
/// still shows the 94 thread damage at ~8s and ~11s. `dotaoss` passes only because its threads
/// never expire (`weaver_threads_of_fate_expires_after_six_seconds_established`): this guards that
/// fix against dropping renewals.
#[test]
fn weaver_threads_of_fate_second_hit_renews_established_thread() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10).held().no_auto_attack(),
        lina_at(400).item("item_heart").passive(),
    ]);
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.5.s());
    s.observe(w).attack_damage.assert_eq(94);
    s.advance(3.4.s());
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(2.9.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(94);
    s.advance(3.0.s());
    s.observe(w).attack_damage.assert_eq(94);
}

/// Live Dota 7029: when a Swarmed host turns invisible (Shadow Blade), the latched Swarm beetle
/// immediately detaches and dies, clearing `WEAVER_SWARM_DEBUFF`.
#[test]
fn weaver_the_swarm_beetle_detaches_when_host_turns_invisible() {
    let (mut s, [w, foe]) = duel(
        me().level(7).learn(Ab::THE_SWARM, 4),
        pudge_at(300).item("item_heart").item("item_invis_sword"),
    );

    // Control: while host remains visible, beetle latches and stays attached past 1.0s.
    s.hero(w)
        .cast_on(Ab::THE_SWARM, arena_east(300))
        .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_true();

    // Probe: host activates Shadow Blade (0.3s fade) -> invisibility detaches the Swarm beetle.
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    s.observe(foe).invisible.assert_true();
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_false();
}

/// Live Dota 7029: item damage (such as Dagon 1) does NOT trigger Weaver's Threads of Fate
/// innate, whereas Weaver's own hero ability damage (Shukuchi) establishes the thread after 1.25 s.
#[test]
fn weaver_threads_of_fate_ignores_item_damage_like_dagon() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(10)
            .learn(Ab::SHUKUCHI, 4)
            .item("item_dagon")
            .held()
            .no_auto_attack(),
        lina_at(400).items(["item_heart", "item_heart"]).passive(),
    ]);

    // L10 Weaver + Dagon 1 (+6 all stats -> AGI 52, avg base dmg = 40 + 52 = 92; +10% = 101).
    s.observe(w).attack_damage.assert_eq(92);

    // Probe: Dagon 1 (item damage) does NOT establish Threads of Fate.
    s.hero(w).use_item_on("item_dagon", foe).until_cast();
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
    s.observe(w).attack_damage.assert_eq(92);

    // Control: hero ability damage (Shukuchi pass-through) DOES establish Threads of Fate (+10% dmg -> 101).
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.hero(w).move_to(arena_east(420));
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.observe(w).attack_damage.assert_eq(101);
}

/// Live Dota 7029: activating an item (Phase Boots or Dagon) during Shukuchi immediately breaks
/// Shukuchi invisibility and ends `WEAVER_SHUKUCHI`.
#[test]
fn weaver_shukuchi_breaks_when_using_items() {
    let (mut s, [w, foe]) = duel(
        me().level(7)
            .learn(Ab::SHUKUCHI, 4)
            .items(["item_phase_boots", "item_dagon"]),
        lina_at(400).item("item_heart"),
    );

    // Control: after Shukuchi 0.25s fade time, Weaver is invisible and wears WEAVER_SHUKUCHI.
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(400.ms());
    s.observe(w).invisible.assert_true();
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_true();

    // Probe 1: activating Phase Boots breaks Shukuchi!
    s.hero(w).use_item("item_phase_boots").until_cast();
    s.advance(100.ms());
    s.observe(w).invisible.assert_false();
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_false();

    // Probe 2: casting Dagon 1 also breaks Shukuchi!
    s.hero(w).refresh_hero(true, true);
    s.hero(w).cast(Ab::SHUKUCHI).until_cast();
    s.advance(400.ms());
    s.observe(w).invisible.assert_true();
    s.hero(w).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(w).invisible.assert_false();
    s.observe(w).has_effect(Ef::WEAVER_SHUKUCHI).assert_false();
}

/// Live Dota 7029: Scepter `weaver_time_lapse_ally` can target both Lone Druid AND Lone Druid's
/// Spirit Bear (Creep-Hero).
#[test]
fn weaver_time_lapse_ally_works_on_spirit_bear() {
    let (mut s, [w, ld, _foe]) = arena_passive([
        me().level(18).learn(Ab::TIME_LAPSE, 3).scepter(),
        Seat::rad(Hero::LONE_DRUID).east(200),
        lina_at(1000),
    ]);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(300)).hold();
    s.advance(100.ms());

    // Control: Time Lapse Ally works on Lone Druid himself.
    s.hero(w).cast_on(Ab::TIME_LAPSE_ALLY, ld).until_cast();
    s.observe(w)
        .ability(Ab::TIME_LAPSE_ALLY)
        .cooldown
        .assert_in(Interval::data(
            "R3 Scepter Time Lapse 30s CD on Lone Druid",
            29.5.s()..=30.05.s(),
        ));

    // Probe: Time Lapse Ally ALSO casts on Lone Druid's Spirit Bear and enters 30s CD.
    s.hero(w).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(w).cast_on(Ab::TIME_LAPSE_ALLY, bear).until_cast();
    s.observe(w)
        .ability(Ab::TIME_LAPSE_ALLY)
        .cooldown
        .assert_in(Interval::data(
            "R3 Scepter Time Lapse 30s CD on Spirit Bear",
            29.4.s()..=30.05.s(),
        ));
}

/// Live Dota 7029: Geminate Attack passive/autocast still triggers while Weaver is Silenced.
#[test]
fn weaver_geminate_attack_autocast_procs_while_silenced() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(7)
            .learn(Ab::GEMINATE_ATTACK, 4)
            .held()
            .no_auto_attack(),
        lina_at(350).item("item_heart").passive(),
    ]);
    s.hero(foe).control(w, ControlKind::Silence, 3.s());
    s.advance(100.ms());
    s.observe(w).silenced.assert_true();

    let mark = s.checkpoint();
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.1.s());
    s.observe(w)
        .ability(Ab::GEMINATE_ATTACK)
        .cooldown
        .assert_in(Interval::data(
            "Geminate Attack 2.5s CD triggered while silenced",
            1.0.s()..=2.2.s(),
        ));
    // L7 Weaver (avg ~77) + R4 Geminate (+55 bonus) -> 2 hits on 3.5-armor Lina (~173 total).
    s.observe_damage_since(mark, foe)
        .total()
        .assert_in(Interval::data(
            "Main attack + Geminate bonus attack while silenced",
            150..=195,
        ));
}

/// Live Dota 7029: Geminate Attack's delayed bonus strike reports `weaver_geminate_attack` as
/// its damage inflictor (while the main attack reports `__attack__`).
#[test]
fn weaver_geminate_attack_bonus_strike_reports_geminate_inflictor() {
    let (mut s, [w, foe]) = arena_facing([
        me().level(7)
            .learn(Ab::GEMINATE_ATTACK, 4)
            .held()
            .no_auto_attack(),
        lina_at(350).item("item_heart").passive(),
    ]);

    let mark = s.checkpoint();
    s.hero(w).attack(foe).until_hit_on(foe);
    s.hero(w).stop();
    s.advance(1.1.s());

    // Control: both hits land and deal ~173 total physical damage in both engines.
    s.observe_damage_since(mark, foe)
        .total()
        .assert_in(Interval::data(
            "Main attack + R4 Geminate total damage (~173)",
            150..=195,
        ));
    // Probe: the delayed bonus strike attributes ~105..120 damage to `weaver_geminate_attack` on
    // live 7029 (dotaoss attributes both hits to `__attack__` and 0 to `weaver_geminate_attack`).
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::GEMINATE_ATTACK)
        .assert_in(Interval::data(
            "Geminate bonus strike inflictor damage (~110)",
            90..=135,
        ));
}

#[test]
#[ignore = "pv3 RED: a thread that holds slows only once"]
fn a_thread_of_fate_that_holds_slows_again_every_six_seconds() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(6),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(weaver).attack(foe);
    s.wait_effect(foe, Ef::SHUKUCHI_SLOW);
    s.wait_effect_end(foe, Ef::SHUKUCHI_SLOW);
    // Weaver's attacks keep the thread; the slow comes back six seconds after the first.
    s.advance(5.0.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
    s.wait_for_effect(foe, Ef::SHUKUCHI_SLOW, 1.5.s());
}

#[test]
#[ignore = "pv3 RED: a dispel leaves a thread being tied alone"]
fn a_dispel_undoes_a_thread_of_fate_still_being_tied() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(6),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(weaver).attack(foe).until_hit();
    s.hero(weaver).stop();
    // The thread is tied 1.25 seconds after the hit.
    s.advance(500.ms());
    s.basic_dispel_debuffs(foe);
    s.advance(900.ms());
    s.observe(foe).has_effect(Ef::SHUKUCHI_SLOW).assert_false();
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Weaver's illusion ties no thread"]
fn an_illusion_of_weaver_ties_a_thread_of_fate_of_its_own() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(6).item("item_manta"),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let image = s.spawn_manta_illusions(weaver)[0];
    let ordered = s.checkpoint();
    s.unit(image).attack(foe);
    s.advance(3.0.s());
    // Control: the illusion's attacks land.
    s.observe_damage_since(ordered, foe)
        .by_attack()
        .assert_gt(0);
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: status resistance shortens the thread"]
fn a_resisting_hero_is_held_by_a_thread_of_fate_for_its_whole_six_seconds() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(6),
        Seat::dire(HeroId::SVEN).east(350).items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.set_status_resist(foe, 5000, 30.0.s());
    s.hero(weaver).attack(foe).until_hit().stop();
    s.wait_effect(foe, Ef::THREADS_OF_FATE_ESTABLISHED);
    s.advance(5.0.s());
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Weaver ties no thread to a Spirit Bear"]
fn a_thread_of_fate_is_tied_to_a_spirit_bear_as_to_a_hero() {
    let bear_ability = dotaoss_core::ABILITIES
        .iter()
        .find(|ability| ability.key == "lone_druid_spirit_bear")
        .map(|ability| ability.id)
        .unwrap();
    let (mut s, [weaver, druid]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(6),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .max_abilities()
            .offset(1200, 1200),
    ])
    .passive()
    .build();
    s.hero(druid).cast(bear_ability).until_cast();
    let bear = s.wait_spawn(druid, "Spirit Bear", |unit| {
        unit.summoned_by == Some(Inflictor::Ability(bear_ability))
    });
    s.unit(bear).at(arena_east(350)).hold();
    s.hero(weaver).attack(bear).until_hit().stop();
    s.advance(2.5.s());
    s.observe(bear)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: an ally hurts a beetle in full health"]
fn an_ally_cannot_strike_a_healthy_swarm_beetle() {
    let (mut s, [weaver, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(18).learn(Ab::THE_SWARM, 4),
        Seat::rad(HeroId::SVEN).level(18).offset(300, 200),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(400)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(900))
        .until_cast();
    s.advance(1.0.s());
    let beetle = s.summoned(weaver, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);
    let full = s.unit_view(beetle).hp;
    assert_eq!(full, s.unit_view(beetle).max_hp);
    s.hero(ally)
        .try_order(Order::Attack {
            target: AttackTarget::Unit(beetle.id()),
        })
        .allow_rejected();
    s.advance(2.0.s());
    assert_eq!(s.unit_view(beetle).hp, full);
}

#[test]
#[ignore = "pv3 RED: a beetle is worth nothing"]
fn killing_a_swarm_beetle_pays_its_bounty() {
    let (mut s, [weaver, _host, killer]) = TestServer::arena([
        Seat::dire(HeroId::WEAVER).level(18).learn(Ab::THE_SWARM, 4),
        Seat::rad(HeroId::SVEN)
            .level(10)
            .east(400)
            .items([ItemId::HEART; 2]),
        Seat::rad(HeroId::SVEN).level(20).offset(460, 100),
    ])
    .passive()
    .build();
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(900))
        .until_cast();
    s.advance(1.0.s());
    let beetle = s.summoned(weaver, Ab::THE_SWARM, "npc_dota_weaver_swarm", 0);
    let before = s.player(killer).gold();
    s.hero(killer).attack(beetle);
    s.wait_until(10.0.s(), "the beetle dies", |s| {
        s.try_unit_view(beetle).is_none_or(|unit| unit.hp <= 0)
    });
    s.advance(200.ms());
    let after = s.player(killer).gold();
    assert!(after >= before + 32, "32 to 34 gold: {before} to {after}");
}

#[test]
#[ignore = "pv3 RED: the swarm sees nothing until it latches on"]
fn a_flying_swarm_shows_an_enemy_before_it_reaches_him() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(18).learn(Ab::THE_SWARM, 4),
        Seat::dire(HeroId::SVEN).east(1800).item(ItemId::HEART),
    ])
    .with_fog()
    .passive()
    .night()
    .build();
    s.advance(200.ms());
    assert!(!s.can_see_seat(weaver, foe));
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(900))
        .until_cast();
    s.wait_until(4.0.s(), "the swarm shows him", |s| {
        s.can_see_seat(weaver, foe)
    });
    // It flies 750 a second and sees over 300 around: he is in sight well before it is on him.
    s.observe(foe)
        .has_effect(Ef::WEAVER_SWARM_DEBUFF)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: the burn of Radiance does not hold a thread"]
fn radiance_holds_an_established_thread_of_fate() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER).level(18).item("item_radiance"),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(400)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.hero(weaver).attack(foe).until_hit().stop();
    s.wait_effect(foe, Ef::THREADS_OF_FATE_ESTABLISHED);
    let held = s.checkpoint();
    s.advance(9.0.s());
    // Control: the burn went on and he struck no more.
    s.observe_damage_since(held, foe).by_attack().assert_eq(0);
    s.observe_damage_since(held, foe).assert_gt(0);
    s.observe(foe)
        .has_effect(Ef::THREADS_OF_FATE_ESTABLISHED)
        .assert_true();
}

/// A beetle on his back does not hold a hero up. The Thread of Fate it ties does, for 0.4 s.
#[test]
#[ignore = "pv3 RED: a beetle of the Swarm holds its host up (live it has no collision)"]
fn a_swarm_beetle_does_not_hold_its_host_up() {
    let walked = |swarmed: bool| {
        let (mut s, [weaver, foe]) = TestServer::arena([
            Seat::rad(HeroId::WEAVER).level(7).learn(Ab::THE_SWARM, 4),
            Seat::dire(HeroId::PUDGE)
                .level(15)
                .east(400)
                .facing(arena_east(900))
                .items([ItemId::HEART; 2]),
        ])
        .passive()
        .build();
        if swarmed {
            s.hero(weaver)
                .cast_on(Ab::THE_SWARM, arena_east(400))
                .until_effect(foe, Ef::WEAVER_SWARM_DEBUFF);
        }
        s.advance(1.s());
        let from = s.view(foe).pos;
        s.hero(foe).move_to(arena_east(2400));
        s.advance(3.s());
        (s.view(foe).pos.x - from.x).to_int()
    };
    let alone = walked(false);
    Interval::data(
        "the way he makes alone, less 0.4 s at the slowest pace",
        alone - 85..=alone - 55,
    )
    .assert_contains(walked(true), "the way with a beetle");
}
