//! Exhaustive per-property causal E2E tests for Chaos Knight (`npc_dota_hero_chaos_knight`,
//! Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.observe_damage_since(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

mod chaos_bolt;
mod chaos_strike;
mod dotaoss_only;
mod legacy_non_vscript;
mod phantasm;
mod reality_rift;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, east, offset,
};

use dotaoss_scenarios::helpers::fx;

/// Standard passive 1v1 arena: Radiant Chaos Knight at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
/// Pudge L1 has 27% MR (16 INT), no armor-to-STR innate, clean 700 max HP.
pub(super) fn ck_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut c = Seat::rad(HeroId::CHAOS_KNIGHT);
    if lvl > 1 {
        c = c.level(lvl);
    }
    if !skills.is_empty() {
        c = c.skills(skills);
    }
    TestServer::arena([c, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

/// Active-attack 1v1 arena: Radiant Chaos Knight at `ARENA_WEST` vs Dire Pudge at `east(dx)`,
/// both held and `no_auto_attack`.
pub(super) fn ck_vs_pudge(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut c = Seat::rad(HeroId::CHAOS_KNIGHT).held().no_auto_attack();
    if lvl > 1 {
        c = c.level(lvl);
    }
    if !skills.is_empty() {
        c = c.skills(skills);
    }
    TestServer::arena([
        c,
        Seat::dire(HeroId::PUDGE).east(dx).held().no_auto_attack(),
    ])
    .facing_each_other()
    .build()
}

/// Exact magical damage taken by L1 Pudge (`25%` base MR + `16 INT * 0.125% = 27.00%` MR,
/// keep = `73/100`), rounded to wire integer.
pub(super) const fn pudge_l1_magic(raw: i32) -> i32 {
    (raw * 73 + 50) / 100
}

// =============================================================================
// Section A: Hero Base Stats, Level Growth, and L15L +10 STR Talent
// =============================================================================

#[test]
fn chaos_knight_base_stats_level_growth_and_l15l_strength_talent() {
    let (mut s, [ck, _pudge]) = ck_passive_vs_pudge(1, &[], 500);

    // L1 base stats (Dota 7.42a build 7029):
    // STR primary, STR 24 (+3.1), AGI 18 (+1.8), INT 18 (+1.2), base armor 2, MS 325.
    // HP = 200 + 24*20 = 680, Mana = 75 + 18*12 = 291, Armor = 2 + 18/6 = 5.0.
    // Attack damage = 37..47 + 24 = 61..71 -> avg 66.
    s.observe(ck).max_hp.assert_eq(680);
    s.observe(ck).max_mana.assert_eq(291);
    s.observe(ck).armor.assert_eq(fx(5));
    s.observe(ck).move_speed.assert_eq(fx(325));
    s.observe(ck).attack_damage.assert_eq(66);
    s.observe(ck).ability(Ab::ARMAGEDDON).level.assert_eq(1);
    s.observe(ck).ability(Ab::CHAOS_BOLT).level.assert_eq(0);

    // L10 (+9 level-ups):
    // STR = floor(24 + 9*3.1) = 51 -> HP = 200 + 51*20 = 1220, avg dmg = 42 + 51 = 93.
    // INT = floor(18 + 9*1.2) = 28 -> Mana = 75 + 28*12 = 411.
    s.hero(ck).level(10);
    s.advance(100.ms());
    s.observe(ck).max_hp.assert_eq(1220);
    s.observe(ck).max_mana.assert_eq(411);
    s.observe(ck).attack_damage.assert_eq(93);

    // L15 (+14 level-ups): STR = floor(24 + 14*3.1) = 67 -> HP = 1540, avg dmg = 109.
    // + L15L TalentSlot::of::<2>() (`special_bonus_strength_10`, +10 STR -> +200 HP = 1740, +10 dmg = 119).
    s.hero(ck).level(15);
    s.advance(100.ms());
    s.observe(ck).max_hp.assert_eq(1540);
    s.observe(ck).attack_damage.assert_eq(109);

    s.hero(ck).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.observe(ck).max_hp.assert_eq(1740);
    s.observe(ck).attack_damage.assert_eq(119);
}

#[test]
fn chaos_knight_l11_whole_strength_counts_whole_in_attack_damage() {
    // L11 STR is 24 + 10 * 3.1 = 55 exactly: 1300 HP and 42 + 55 = 97 damage. Dota is wrong here: it
    // adds f32(3.1) = 3.0999999 level by level, ends at 54.9999886 and loses the damage point (live
    // 96), though not the health.
    let (mut s, [ck, _pudge]) = ck_passive_vs_pudge(1, &[], 500);
    // L10: 24 + 9 * 3.1 = 51.9 -> 1220 HP, 42 + 51 = 93 dmg.
    s.hero(ck).level(10);
    s.advance(100.ms());
    s.observe(ck).max_hp.assert_eq(1220);
    s.observe(ck).attack_damage.assert_eq(93);
    s.hero(ck).level(11);
    s.advance(100.ms());
    s.observe(ck).max_hp.assert_eq(1300);
    s.observe(ck).attack_damage.assert_eq(97);
}

// =============================================================================
// Section B: Innate — Armageddon (`chaos_knight_armageddon` + `armageddons_flank_end`)
// =============================================================================

#[test]
#[ignore = "pv3 RED: Armageddon gains its speed evenly instead of 5 a second: move speed 1.5 s in \
            live 330, Rust 332.5"]
fn armageddon_gains_its_speed_5_at_a_time() {
    // `speed_per_second` 5 comes in whole steps, one for each second on the move.
    let (mut s, [ck, _]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .at(arena_east(-350))
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(1400))
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Control: 325 before he sets out.
    s.observe(ck).move_speed.assert_eq(fx(325));
    s.hero(ck).move_to(arena_east(1650));
    s.advance(1.5.s());
    s.observe(ck).move_speed.assert_eq(fx(330));
}

#[test]
fn armageddon_passive_walk_speed_cap_drain_attack_loss_teleport_and_break() {
    // 1. Passive Armageddon: builds +5 MS/s while walking up to max_bonus_speed (20 + 2*lvl),
    //    drains at 4x (20 MS/s) when stationary, lost immediately on attack, Break suppresses it!
    //    Use flat unobstructed ARENA_WEST -> east(1500) line!
    let (mut s, [ck, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .at(arena_east(-350))
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(1400))
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(ck).move_speed.assert_eq(fx(325));

    // Walk 1.5s -> builds ~7.5 MS (330..335).
    // Walk target at east(1650) (2000u > 5.8s walk) so CK is still moving at 5.0s!
    s.hero(ck).move_to(arena_east(1650));
    s.advance(1.5.s());
    s.observe(ck).move_speed.assert_in(Interval::data(
        "Armageddon MS after 1.5s walk",
        fx(330)..=fx(335),
    ));

    // Keep walking 3.5s more (5.0s total > 4.4s needed to hit L1 cap 22 -> 347 MS).
    s.advance(3.5.s());
    s.observe(ck).move_speed.assert_in(Interval::data(
        "Armageddon L1 MS cap ~347",
        fx(345)..=fx(348),
    ));

    // Stand still for 2.0s (> 22/20 = 1.1s drain): returns to base 325 MS!
    s.hero(ck).hold();
    s.advance(2.s());
    s.observe(ck).move_speed.assert_eq(fx(325));

    // Build MS again by walking 1.5s from east(-350) toward east(1650), then attack Pudge ->
    // attack immediately resets MS to 325!
    s.hero(ck).at(arena_east(-350)).move_to(arena_east(1650));
    s.advance(1.5.s());
    s.observe(ck).move_speed.assert_in(Interval::data(
        "Armageddon MS after 1.5s walk",
        fx(330)..=fx(335),
    ));
    s.hero(pudge).at(arena_east(250));
    s.hero(ck).attack(pudge).until_hit_on(pudge);
    s.hero(ck).hold();
    s.advance(100.ms());
    s.observe(ck).move_speed.assert_eq(fx(325));

    // Break suppresses Armageddon passive speed even while walking!
    s.hero(pudge).at(arena_east(1400));
    s.hero(ck)
        .at(arena_east(-350))
        .break_passives(3.s())
        .move_to(arena_east(1650));
    s.advance(1.5.s());
    s.observe(ck).move_speed.assert_eq(fx(325));
}

#[test]
fn armageddon_active_phantasm_gate_windup_charge_cancel_trees_root_and_bkb() {
    // 1. Before Phantasm: Armageddon active cannot be cast!
    let (mut s, [ck, pudge]) = ck_passive_vs_pudge(6, &[(Ab::PHANTASM, 1)], 400);
    s.hero(pudge).item(ItemId::HEART);
    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, arena_east(400))
        .allow_rejected();
    s.advance(0.6.s());
    s.observe(ck)
        .has_effect(Ef::ARMAGEDDON_WINDUP)
        .assert_false();
    s.observe(ck)
        .has_effect(Ef::ARMAGEDDON_CHARGE)
        .assert_false();

    // 2. Cast Phantasm -> unlocks Armageddon!
    //    Wait for 0.5s Phantasm invuln, hold all 3 illusions and place CK at ARENA_WEST (so Phantasm
    //    shuffle doesn't shift CK and illusions don't auto-attack Pudge during windup).
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let i0 = s.illusion(ck, 0);
    let i1 = s.illusion(ck, 1);
    let i2 = s.illusion(ck, 2);
    s.unit(i0).at(arena_east(-250)).hold();
    s.unit(i1).at(offset(ARENA_WEST, -250, 120)).hold();
    s.unit(i2).at(offset(ARENA_WEST, -250, -120)).hold();
    s.hero(ck).at(ARENA_WEST).set_vitals(None, Some(200));
    s.hero(pudge).item("item_black_king_bar");
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(ck)
        .cast_on(Ab::ARMAGEDDON, arena_east(800))
        .until_cast();
    // 50 mana cost!
    s.observe(ck)
        .mana
        .assert_in(Interval::data("Armageddon 50 mana cost + regen", 149..=153));
    // Stationary during 1.0s windup (0.5s after cast): still at ARENA_WEST, 0 damage to Pudge!
    s.advance(0.5.s());
    s.observe(ck).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m, pudge).assert_eq(0);

    // Wait for charge to launch and pass through BKB'd Pudge (another 1.5s -> total 2.0s):
    // CK moves far east and deals physical instant-attack damage through BKB!
    s.advance(1.5.s());
    s.observe(ck)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_proto::Fixed::from_int(300));
    s.observe_damage_since(m, pudge).assert_in(Interval::data(
        "Armageddon + illusions hit BKB'd Pudge",
        100..=600,
    ));

    // After Armageddon is spent, cannot cast again until Phantasm is recast!
    s.advance(0.8.s());
    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, arena_east(1000))
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(ck)
        .has_effect(Ef::ARMAGEDDON_WINDUP)
        .assert_false();

    // 3. Root disables Armageddon active (`ROOT_DISABLES`)!
    // Place CK away from illusions spawned near ARENA_WEST so placement never collides with an illusion.
    s.hero(ck)
        .at(arena_east(-250))
        .refresh_hero(true, true)
        .cast(Ab::PHANTASM)
        .until_cast();
    s.advance(0.7.s());
    s.hero(ck).control(ck, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.hero(ck)
        .try_cast_on(Ab::ARMAGEDDON, arena_east(400))
        .allow_rejected();
    s.advance(0.6.s());
    s.observe(ck)
        .has_effect(Ef::ARMAGEDDON_WINDUP)
        .assert_false();

    // 4. After Root ends, Stop during windup launches early, and Armageddon End cancels charge!
    s.advance(2.s());
    s.hero(ck)
        .cast_on(Ab::ARMAGEDDON, arena_east(800))
        .until_cast();
    s.advance(0.3.s());
    s.hero(ck).stop();
    s.advance(0.2.s());
    s.hero(ck).cast(Ab::ARMAGEDDON_END).until_cast();
    s.advance(0.2.s());
    s.observe(ck)
        .has_effect(Ef::ARMAGEDDON_CHARGE)
        .assert_false();
    s.observe(ck).move_speed.assert_eq(fx(325));
    let _ = (Duration::ZERO, east(ARENA_WEST, 0), Vec2::ZERO);
}

#[test]
fn armageddon_charge_decel_time_continues_moving_after_max_charge_time() {
    // Live Dota 7029 position timeline after the cast: still through the 1.0s windup, ~714 u/s from
    // ~1.5s to ~2.65s, then a `charge_decel_time = 0.5s` glide to rest past the 1200u target point
    // (east(1271) and east(1311) in two runs: live charge distance itself jitters by ~40u).
    let (mut s, [ck, _pudge]) = ck_passive_vs_pudge(6, &[(Ab::PHANTASM, 1)], 1500);
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let i0 = s.illusion(ck, 0);
    let i1 = s.illusion(ck, 1);
    let i2 = s.illusion(ck, 2);
    s.unit(i0).at(arena_east(-300)).hold();
    s.unit(i1).at(offset(ARENA_WEST, -300, 120)).hold();
    s.unit(i2).at(offset(ARENA_WEST, -300, -120)).hold();
    s.hero(ck).at(ARENA_WEST);
    s.advance(100.ms());

    s.hero(ck)
        .cast_on(Ab::ARMAGEDDON, arena_east(1200))
        .until_cast();
    // Control: the 1.0s windup holds CK on its spot.
    s.advance(500.ms());
    s.observe(ck).pos.assert_eq(ARENA_WEST);
    // Every phase is over by 4.0s after the cast.
    s.advance(3.5.s());
    s.observe(ck).pos.assert_outside(ARENA_WEST, fx(1200));
}

/// The base damage of Chaos Knight with more than all of it taken off, by Atrophy Aura, Anchor Smash
/// and Howl: what goes below nothing comes off his bonus damage, as live Dota 7.42a (`build 7029`)
/// has it.
pub(super) fn ck_under_atrophy_smash_and_howl(items: &[&'static str]) -> (TestServer, SeatHandle) {
    let (mut s, [ck, tide, _underlord, lycan]) = TestServer::arena([
        Seat::dire(HeroId::CHAOS_KNIGHT).items(items.iter().copied()),
        Seat::rad(HeroId::TIDEHUNTER)
            .offset(0, 150)
            .level(20)
            .learn(Ab::ANCHOR_SMASH, 4),
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .east(300)
            .level(20)
            .learn(Ab::ATROPHY_AURA, 4),
        Seat::rad(HeroId::LYCAN)
            .offset(-300, 0)
            .level(20)
            .learn(Ab::HOWL, 4),
    ])
    .passive()
    .build();
    s.advance(500.ms());
    s.hero(lycan).cast(Ab::HOWL).until_cast();
    s.hero(tide)
        .cast(Ab::ANCHOR_SMASH)
        .until_effect(ck, Ef::TIDEHUNTER_ANCHOR_SMASH);
    s.advance(100.ms());
    s.hero(ck).refresh_hero(true, true);
    (s, ck)
}

#[test]
fn chaos_knight_with_all_base_damage_taken_off_loses_the_rest_from_his_bonus() {
    let (s, ck) = ck_under_atrophy_smash_and_howl(&["item_rapier"]);
    s.observe(ck).attack_damage.assert_eq(343);
}

#[test]
fn chaos_knight_with_all_base_damage_taken_off_and_no_bonus_shows_less_than_nothing() {
    let (s, ck) = ck_under_atrophy_smash_and_howl(&[]);
    s.observe(ck).attack_damage.assert_eq(-7);
}

#[test]
#[ignore = "pv3 RED: Armageddon checks hit_radius only around Chaos Knight's centerline, leaving an off-center enemy at y=+190u unhit: live act 77..89 dmg (4/4 runs), dotaoss SOFT 0"]
fn armageddon_formation_illusions_strike_off_center_enemy() {
    // R3 Phantasm + Armageddon (`formation_spacing = 130`, `hit_radius = 150`). On live Dota 7.42a
    // (`build 7029`), Phantasm illusions flanking Chaos Knight strike an enemy standing off-center
    // at y=+190u (strictly outside CK's own 150u + 24u hull centerline hit radius). dotaoss only
    // queries `enemy_area_targets` around CK himself -> 0 damage.
    let (mut s, [ck, mid_foe, off_foe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .learn(Ab::PHANTASM, 3),
        Seat::dire(HeroId::AXE)
            .east(600)
            .level(15)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(600, 190)
            .level(15)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(700.ms());
    let i0 = s.illusion(ck, 0);
    let i1 = s.illusion(ck, 1);
    let i2 = s.illusion(ck, 2);
    s.unit(i0).at(offset(ARENA_WEST, -100, 160)).hold();
    s.unit(i1).at(offset(ARENA_WEST, -100, -160)).hold();
    s.unit(i2).at(offset(ARENA_WEST, -200, 160)).hold();
    s.hero(ck).at(ARENA_WEST);
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(ck)
        .cast_on(Ab::ARMAGEDDON, arena_east(1200))
        .until_cast();
    s.advance(5.0.s());

    // Positive control: enemy on CK's centerline (y=0) is struck in both engines.
    s.observe_damage_since(mk, mid_foe)
        .assert_in(Interval::data(
            "Centerline enemy at (600, 0) struck by Armageddon",
            100..=1200,
        ));
    // Off-center enemy at (600, +190) is struck by flanking illusions on live Dota 7029.
    s.observe_damage_since(mk, off_foe)
        .assert_in(Interval::data(
            "Off-center enemy at (600, +190) struck by flanking Armageddon illusions",
            50..=800,
        ));
}

#[test]
#[ignore = "pv3 RED: Armageddon freezes charge direction at cast time and ignores move orders: live steers north to (14283, 5354) (391u from east 1200), dotaoss holds y=5000 at (14335, 5000) (113u)"]
fn armageddon_steers_toward_a_move_order_during_the_charge() {
    // Live Dota 7.42a (`build 7029`): issuing a move order during Armageddon steers Chaos Knight
    // (`windup_turn_rate = 120`, `turn_rate = 25`), ending well north of the initial +X cast line.
    let (mut s, [ck, _foe]) = ck_passive_vs_pudge(18, &[(Ab::PHANTASM, 3)], 2000);
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(700.ms());
    let i0 = s.illusion(ck, 0);
    let i1 = s.illusion(ck, 1);
    let i2 = s.illusion(ck, 2);
    s.unit(i0).at(arena_east(-300)).hold();
    s.unit(i1).at(offset(ARENA_WEST, -300, 120)).hold();
    s.unit(i2).at(offset(ARENA_WEST, -300, -120)).hold();
    s.hero(ck).at(ARENA_WEST);
    s.advance(100.ms());

    s.hero(ck)
        .cast_on(Ab::ARMAGEDDON, arena_east(1200))
        .until_cast();
    // Positive control: Armageddon windup starts cleanly in both engines.
    s.advance(200.ms());
    s.observe(ck)
        .has_effect(Ef::ARMAGEDDON_WINDUP)
        .assert_true();
    // Order CK sharply north during windup/charge and measure at t+2.6s (end of charge).
    s.advance(600.ms());
    s.hero(ck).move_to(offset(ARENA_WEST, 600, 1200));
    s.advance(1.8.s());
    // Live steers north (+354u in +Y, 391u from east(1200)); dotaoss stays on y=5000 (113u away).
    s.observe(ck).pos.assert_outside(arena_east(1200), fx(300));
    s.observe(ck).pos.assert_outside(ARENA_WEST, fx(600));
}
