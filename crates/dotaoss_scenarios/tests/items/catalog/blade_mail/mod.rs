//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Blade Mail
//! (`item_blade_mail`) and its paid recipe (`item_recipe_blade_mail`).

mod legacy_non_vscript;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Blade Mail (`item_blade_mail`, 2350g = Broadsword 1000 + Splintmail 950 + Recipe 400):
/// +15 raw damage, +7 armor.
/// Passive Damage Return: returns 10 + 15% of incoming attack damage (Physical) to attacker;
/// non-stacking across 2x Blade Mail; ignores spells.
/// Active Damage Return (25s CD, 25 mana, 5.5s, `IMMEDIATE | IGNORE_CHANNEL`):
/// applies `modifier_item_blade_mail_reflect` (undispellable by basic dispel), returns 85% of
/// pre-reduction damage as the same damage type (Physical, Magical, Pure), stacks with passive on
/// attacks, never loops against enemy Blade Mail, and activates mid-TP without breaking channel.
#[test]
fn blade_mail_auto_combine_stats_passive_active_reflect_no_loop_and_ignore_channel() {
    let (mut s, [axe, lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(260))
            .item("item_heart")
            .item("item_relic")
            .item("item_blade_mail"),
        Seat::dire(HeroId::LINA)
            .level(6)
            .at(arena_offset(0, 260))
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Broadsword + Splintmail + Recipe Blade Mail -> Blade Mail.
    // L1 solo Axe: armor 3.0 -> +7 = 10.0; One Man Army adds STR from armor:
    // Control check: verify +7 armor delta and +15 raw damage.
    s.hero(axe)
        .item("item_broadsword")
        .item("item_splintmail")
        .item("item_recipe_blade_mail");
    s.advance(100.ms());
    s.observe(axe).item("item_blade_mail").has.assert_true();
    s.observe(axe)
        .item("item_recipe_blade_mail")
        .has
        .assert_false();
    s.observe(axe).armor.assert_eq(Fixed::from_int(10));

    // 1. Passive Damage Return on ranged attack from Lion (base 48..54 + Relic 55 + BM 15 = 118..124, avg 121).
    // Passive return = 10 + 15% of 118..124 = 27.7..28.6 Physical; on Lion (armor 3+7=10 -> mult 1 - 0.6/1.6 = 0.625):
    // 27.7..28.6 * 0.625 = 17.3..17.9 -> 17..18 dmg!
    let m_p1 = s.checkpoint();
    s.hero(lion).attack(axe).until_hit_on(axe);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_p1, lion)
        .by_item("item_blade_mail")
        .assert_in(Interval::data(
            "1x Blade Mail passive return on Lion (27.7..28.6 * 0.625)",
            17..=19,
        ));

    // 2. 2x Blade Mail passive does NOT stack (same 17..19 dmg back, NOT 35!).
    s.hero(axe).item("item_blade_mail");
    s.advance(100.ms());
    let m_p2 = s.checkpoint();
    s.hero(lion).attack(axe).until_hit_on(axe);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_p2, lion)
        .by_item("item_blade_mail")
        .assert_in(Interval::data(
            "2x Blade Mail passive return does NOT stack",
            17..=19,
        ));

    // 3. Passive does NOT return spell damage (Laguna Blade L1 = 450 Magical -> 0 returned when inactive).
    let m_sp0 = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, axe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_sp0, lina)
        .by_item("item_blade_mail")
        .assert_eq(0);

    // 4. Active Blade Mail: 25 mana, 25s CD, 5.5s duration, undispellable by basic dispel,
    // returns 85% pre-reduction Magical Laguna Blade (450 * 0.85 = 382.5; on L6 Lina MR = 25 + 48*0.125 = 31% -> 263.9 -> 263..265).
    s.hero(lina).refresh_hero(true, true);
    s.hero(axe).use_item("item_blade_mail").until_cast();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_true();
    s.observe(axe)
        .item("item_blade_mail")
        .cooldown
        .assert_in(Interval::data(
            "Blade Mail 25.0s CD after active",
            24.7.s()..=25.0.s(),
        ));
    // Basic dispel does NOT remove Blade Mail reflect!
    s.dispel(axe, false, true);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_true();

    // Reflected Laguna Blade (Lina Slow Burn splits 450 -> 360 instant + 90 DoT over 3s;
    // 85% reflected on L6 Lina 31% MR across 400ms = 246 in both Dota 7029 and dotaoss).
    let m_act_sp = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, axe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_act_sp, lina)
        .by_item("item_blade_mail")
        .assert_in(Interval::data(
            "Active Blade Mail reflects 85% of Laguna+Slow Burn on L6 Lina (246)",
            244..=248,
        ));

    // 5. Blade Mail vs Blade Mail (no infinite loop!): BOTH Axe and Lion have active Blade Mail!
    // Lion attacks Axe (118..124): Axe returns passive (10 + 15%) + active (85%) = 10 + 100% = 128..134 Physical
    // -> on Lion (10 armor, 0.625) = 80..84 dmg. Lion does NOT reflect that back onto Axe!
    s.hero(lion).use_item("item_blade_mail").until_cast();
    s.advance(100.ms());
    let m_loop = s.checkpoint();
    s.hero(lion).attack(axe).until_hit_on(axe);
    s.hero(lion).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_loop, lion)
        .by_item("item_blade_mail")
        .assert_in(Interval::data(
            "Active+passive attack return (10+100% of 118..124)*0.625 = 80..84",
            78..=86,
        ));
    s.observe_damage_since(m_loop, axe)
        .by_item("item_blade_mail")
        .assert_eq(0);

    // Duration expiry check: still active at ~3.0s, expired past 5.5s.
    s.advance(2.5.s());
    s.observe(axe)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_true();
    s.advance(2.8.s());
    s.observe(axe)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_false();

    // 6. Silence does NOT block Blade Mail, Mute DOES block Blade Mail, and IGNORE_CHANNEL lets
    // Blade Mail activate mid-TP Scroll without cancelling teleport!
    s.hero(axe).refresh_hero(true, true);
    s.hero(lion).control(axe, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.hero(axe).try_use_item("item_blade_mail").allow_rejected();
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_false();
    s.advance(1.5.s());

    // Mid-TP Scroll activation: Blade Mail activates AND TP completes to Radiant fountain!
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(axe).use_item("item_blade_mail").until_cast();
    s.observe(axe)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_true();
    s.advance(3.2.s());
    s.observe(axe).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes after Blade Mail IGNORE_CHANNEL activation: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
}

/// Blade Mail active reflection against a BKB (Debuff Immune) attacker:
/// - Magical spell from BKB Lina is blocked by BKB (0 reflected damage or 60% MR? Check live!).
/// - Physical attack from BKB attacker: test whether live Dota 7029 reflects Physical attack
///   damage through BKB (Debuff Immunity) vs blocking it!
#[test]
fn blade_mail_active_vs_bkb_attacker_and_backpack_cd() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blade_mail")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(260))
            .item("item_black_king_bar")
            .item("item_relic")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Pure damage reflection check (Cheat::Hit Pure = 200 -> 85% = 170 Pure back to Lion!).
    s.hero(axe).use_item("item_blade_mail").until_cast();
    s.advance(100.ms());
    let m_pure = s.checkpoint();
    s.hero(lion).hit(axe, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_pure, lion)
        .by_item("item_blade_mail")
        .assert_eq(170);

    // Backpack 0.5x CD tick rate: ~24.8s left -> 4.0s in backpack ticks only 2.0s (~22.8s left).
    s.hero(axe)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(4.s());
    s.observe(axe)
        .item("item_blade_mail")
        .cooldown
        .assert_in(Interval::data(
            "Blade Mail backpack 0.5x CD tick rate (~22.8s)",
            22.3.s()..=23.2.s(),
        ));
    s.hero(axe)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.2.s());

    // BKB (Debuff Immunity) blocks BOTH active and passive Blade Mail damage return in Dota 7.42a (0 dmg).
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).use_item("item_blade_mail").until_cast();
    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(lion).attack(axe).until_hit_on(axe);
    s.hero(lion).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_bkb, lion)
        .by_item("item_blade_mail")
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: dropping or backpacking Blade Mail mid-buff keeps reflecting active damage (live act 0 reflected; dotaoss 170)"]
fn blade_mail_active_stops_reflecting_when_dropped_or_backpacked() {
    let (mut s, [axe_kept, axe_drop, axe_bp, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blade_mail")
            .item("item_heart"),
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(arena_offset(0, 140))
            .item("item_blade_mail")
            .item("item_heart"),
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(arena_offset(0, -140))
            .item("item_blade_mail")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(260))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(axe_kept).use_item("item_blade_mail").until_cast();
    s.hero(axe_drop).use_item("item_blade_mail").until_cast();
    s.hero(axe_bp).use_item("item_blade_mail").until_cast();
    s.advance(100.ms());

    // Drop on axe_drop and backpack on axe_bp while BLADE_MAIL_REFLECT is still active.
    s.hero(axe_drop)
        .drop_item("item_blade_mail", arena_offset(-40, 140));
    s.hero(axe_bp)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(100.ms());

    // Control: keeping Blade Mail reflects 85% of 200 Pure damage (170).
    let m_kept = s.checkpoint();
    s.hero(lion)
        .hit(axe_kept, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_kept, lion)
        .by_item("item_blade_mail")
        .assert_eq(170);

    // Live Dota 7029: modifier_item_blade_mail_reflect stays, yet dropping or backpacking stops reflection (0).
    s.observe(axe_drop)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_true();
    let m_drop = s.checkpoint();
    s.hero(lion)
        .hit(axe_drop, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_drop, lion)
        .by_item("item_blade_mail")
        .assert_eq(0);

    s.observe(axe_bp)
        .has_effect(Ef::BLADE_MAIL_REFLECT)
        .assert_true();
    let m_bp = s.checkpoint();
    s.hero(lion)
        .hit(axe_bp, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_bp, lion)
        .by_item("item_blade_mail")
        .assert_eq(0);
}
