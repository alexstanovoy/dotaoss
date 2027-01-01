//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Slark (`npc_dota_hero_slark`).
//!
//! Covers:
//! - Base stats, L1/L11/L25 growth, Innate Essence Shift (`slark_essence_shift`: +3 AGI / -1 all stats
//!   per hit, L25L +1 AGI, L20R +20s duration, BKB pierce, undispellable, Break suppression,
//!   permanent +1 AGI steal on enemy death within 300u surviving Slark's death & respawn).
//! - Q — Dark Pact (`slark_dark_pact`): ranks 1..4 mana/CD/damage/timeline (`pulse_duration` 1.0s),
//!   L10R -0.75s CD, L15R +70 dmg, Kaya, Strong dispel on pulse, non-lethal 30% self-damage at 1 HP,
//!   cancels on caster death during delay, BKB 60%-reduced damage, Gleipnir +60 AoE, mid-delay Kaya probe.
//! - W — Pounce (`slark_pounce`): ranks 1..4 mana/CD/leash/Essence Shift stacks, L10L +0.5s leash,
//!   400u leash clamp, blocks Blink & Force Staff, BKB suppresses leash & allows Force Staff 600u,
//!   Root disables, Scepter 900u leap + 2 charges + 12s restore, perpendicular latch radius.
//! - E — Saltwater Shiv (`slark_saltwater_shiv`): ranks 1..4 mana/CD/4..16 MS steal, manual + autocast
//!   independent stacking, Basic dispel, missed attack under Laser blind does not apply, BKB probe.
//! - R — Shadow Dance (`slark_shadow_dance`) & Shard Depth Shroud (`slark_depth_shroud`):
//!   ranks 1..3 mana/CD/duration/Barracuda +20..40% MS & regen next to Gem True Sight, L15L +30 regen,
//!   L20L +100 AS, L25R +1.25s duration, undispellable, Shard Depth Shroud hides Slark & ally.

mod dark_pact;
mod dotaoss_only;
mod pounce;
mod saltwater_shiv;
mod shadow_dance_shroud;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::quiet;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, item};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn slark_passive_vs(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::SLARK).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).item(ItemId::HEART),
    ])
    .passive()
    .build()
}

#[test]
fn slark_base_stats_level_growth_and_essence_shift_innate() {
    // Base stats (Dota 7.42a build 7029):
    // STR 20 (+2.1), AGI 21 (+1.5), INT 16 (+1.9), base dmg 35..41 + 21 AGI = 56..62 (avg 59),
    // HP = 600, Mana = 267, MS = 300, armor = 21/6 = 3.5!
    let (mut s, [slark, _sven]) = slark_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(slark).max_hp.assert_eq(600);
    s.observe(slark).max_mana.assert_eq(267);
    s.observe(slark).move_speed.assert_eq(fx(300));
    s.observe(slark).attack_damage.assert_eq(59);

    // Level 25: AGI = 21 + 24*1.5 = 57 -> avg dmg = 38 + 57 = 95!
    s.hero(slark).level(25);
    s.advance(100.ms());
    s.observe(slark).attack_damage.assert_eq(95);
}

#[test]
fn slark_l11_exact_growth_probe() {
    // L11: STR 20+21=41 -> max_hp 1020, AGI 21+15=36 -> avg dmg 74, INT 16+19=35 -> max_mana 495!
    let (mut s, [slark, _sven]) = slark_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(slark).max_hp.assert_eq(600);
    s.observe(slark).max_mana.assert_eq(267);
    s.hero(slark).level(11);
    s.advance(100.ms());
    s.observe(slark).max_hp.assert_eq(1020);
    s.observe(slark).max_mana.assert_eq(495);
    s.observe(slark).attack_damage.assert_eq(74);
}

#[test]
fn slark_essence_shift_innate_level_is_1() {
    let (s, [slark, _sven]) = slark_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(slark).max_hp.assert_eq(600);
    s.observe(slark)
        .ability(Ab::ESSENCE_SHIFT)
        .level
        .assert_eq(1);
}

#[test]
fn essence_shift_steals_through_bkb_undispellable_break_talents_and_permanent_agi_steal() {
    // 1. Essence Shift pierces BKB (+3 AGI/hit -> +3 attack dmg on Slark, -1 all stats -> -20 max_hp on Sven),
    //    L25L TalentSlot::of::<6>() adds +1 AGI -> +4 AGI/hit, undispellable by Basic/Strong dispel, suppressed by Break!
    let (mut s, [slark, sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(25),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(10)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(slark).talent(TalentSlot::of::<6>()); // L25L +1 AGI -> +4 AGI/hit!
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    // L25 Slark base avg attack dmg = 95!
    s.observe(slark).attack_damage.assert_eq(95);

    // Land 1 attack through BKB -> Slark gains +4 AGI (+4 avg dmg -> 99)!
    s.hero(slark).attack(sven).until_hit_on(sven);
    s.hero(slark).hold();
    s.observe(slark).attack_damage.assert_eq(99);
    s.observe(slark)
        .has_effect(Ef::ESSENCE_SHIFT_BUFF)
        .assert_true();

    // Neither enemy purge on Slark nor Strong dispel on Sven removes Essence Shift!
    s.hero(slark).dispel(false, true);
    s.hero(sven).dispel(true, false);
    s.advance(100.ms());
    s.observe(slark).attack_damage.assert_eq(99);
    s.observe(sven)
        .has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        .assert_true();

    // Break suppresses gaining new Essence Shift stacks!
    s.hero(slark).break_passives(3.s());
    s.advance(100.ms());
    s.hero(slark).attack(sven).until_hit_on(sven);
    s.hero(slark).hold();
    s.observe(slark).attack_damage.assert_eq(99);

    // 2. Permanent +1 AGI steal on killing Essence-Shifted enemy hero within 300u:
    //    survives Slark's own death & respawn!
    let (mut s2, [slark2, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(1),
        Seat::dire(HeroId::AXE).east(120).level(1),
    ])
    .passive()
    .build();
    // L1 Slark avg dmg = 59! Hit Axe once to apply Essence Shift debuff, then kill Axe within 300u!
    s2.observe(slark2).attack_damage.assert_eq(59);
    s2.hero(slark2).attack(axe).until_hit_on(axe);
    s2.hero(slark2).hold();
    s2.observe(slark2).attack_damage.assert_eq(62); // +3 temp AGI
    s2.kill_credited(slark2, axe);
    s2.wait_death(axe);
    s2.observe(slark2)
        .has_effect(Ef::ESSENCE_SHIFT_PERMANENT)
        .assert_true();
    // Respawn Axe, kill & respawn Slark -> wait for temp L1 stack (12.5s) to expire -> exact 60 dmg (+1 perm AGI)!
    s2.hero(axe).respawn();
    s2.advance(0.2.s());
    s2.deal_damage(axe, slark2, 10_000, DamageKind::Pure);
    s2.wait_death(slark2);
    s2.hero(slark2).respawn();
    s2.advance(14.s());
    s2.observe(slark2).alive.assert_true();
    s2.observe(slark2)
        .has_effect(Ef::ESSENCE_SHIFT_PERMANENT)
        .assert_true();
    s2.observe(slark2).attack_damage.assert_eq(60);
    let _ = (ARENA_WEST, arena_east);
}

#[test]
#[ignore = "pv3 RED: Essence Shift leaves Slark as soon as it leaves a resistant victim (live both 84%; dotaoss Slark the whole time)"]
fn essence_shift_leaves_slark_as_soon_as_it_leaves_a_status_resistant_victim() {
    // Live: with 16% status resistance on the victim both halves last 84%, 50.4 s of 60 at level
    // 20. At level 1 that is 10.5 s of 12.5.
    let (mut s, [slark, axe]) = TestServer::arena([
        quiet(Seat::rad(HeroId::SLARK).level(1)),
        quiet(
            Seat::dire(HeroId::AXE)
                .east(120)
                .item(item("item_sange_and_yasha")),
        ),
    ])
    .build();
    s.observe(slark).attack_damage.assert_eq(59);
    s.hero(slark).attack(axe).until_hit_on(axe);
    s.hero(slark).hold();
    s.observe(slark).attack_damage.assert_eq(62);
    s.advance(11.5.s());
    // Control: the victim has his attributes back.
    s.observe(axe)
        .has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        .assert_false();
    s.observe(slark).attack_damage.assert_eq(59);
}
