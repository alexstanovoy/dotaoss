//! Dota 7.42a (`build 7029`) parity tests for Desolator (`item_desolator`, 0g recipe).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn desolator_combine_stats_pre_hit_corruption_timeline_dispel_bkb_and_non_stacking() {
    // Desolator = 2x Mithril Hammer (1600) + Blight Stone (300) = 3500g:
    // - Passive: +55 damage.
    // - Corruption: -6 armor for 7.0s applied BEFORE the first hit deals damage, pierces BKB,
    //   Basic-dispellable, does NOT stack with Blight Stone / Orb of Corrosion / 2nd Deso.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Auto-combine from 2x Mithril Hammer + Blight Stone!
    s.hero(lion)
        .item("item_mithril_hammer")
        .item("item_mithril_hammer")
        .item("item_blight_stone");
    s.advance(100.ms());
    s.observe(lion).item("item_desolator").has.assert_true();
    s.observe(lion)
        .item("item_mithril_hammer")
        .has
        .assert_false();
    s.observe(lion).item("item_blight_stone").has.assert_false();
    // Lion L1 base avg dmg 51 (48..54) + 55 = 106 (103..109).
    s.observe(lion).attack_damage.assert_eq(106);

    // 1. Pre-hit Corruption on ranged target (no melee block):
    //    Foe Lion base armor = 3.00 -> after -6 = -3.00 (phys mult 1 + 0.18/1.18 = 1.15254).
    //    Pre-hit range: floor(103 * 1.15254) = 118 .. ceil(109 * 1.15254) = 126
    //    (post-hit at 3 armor would be 87..93 — completely disjoint!).
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));
    let m_hit = s.checkpoint();
    s.hero(lion).attack(foe).until_hit().hold();
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe(foe).armor.assert_eq(Fixed::from_int(-3));
    s.observe_damage_since(m_hit, foe)
        .total()
        .assert_in(Interval::data(
            "Desolator -6 armor applies BEFORE first hit (103..109 * 1.15254 at -3 armor)",
            118..=126,
        ));

    // 2. Non-stacking with Blight Stone (-2), Orb of Corrosion (-3), and 2nd Desolator:
    //    2x Desolator +55 dmg stacks (+110 -> 161), while armor drop stays -6 (3 -> -3)!
    s.hero(lion)
        .item("item_blight_stone")
        .item("item_orb_of_corrosion")
        .item("item_desolator");
    s.observe(lion).attack_damage.assert_eq(161);
    s.hero(lion).attack(foe).until_hit().hold();
    s.observe(foe).armor.assert_eq(Fixed::from_int(-3));

    // 3. Basic dispel cleanses Corruption immediately (armor returns to 3.00)!
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_false();
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));

    // 4. Pierces BKB (`SPELL_IMMUNITY_ENEMIES_YES`) + 7.0s timeline (active at +6.2s, expired at +7.3s)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(lion).attack(foe).until_hit().hold();
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe(foe).armor.assert_eq(Fixed::from_int(-3));
    s.advance(6200.ms());
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe(foe).armor.assert_eq(Fixed::from_int(-3));
    s.advance(1100.ms());
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_false();
    s.observe(foe).armor.assert_eq(Fixed::from_int(3));
}

#[test]
fn desolator_soul_stealer_kill_drop_backpack_miss_and_illusions() {
    // 1. Missed attack (Windrun 100% evasion) does NOT apply Corruption.
    // 2. Mute & Break do NOT disable Desolator +55 dmg or Corruption proc.
    // 3. Soul Stealer: +2 dmg on kill of corrupted enemy, drops & restores with backpack/drop.
    // 4. Manta illusion: does NOT inherit +55 bonus dmg; applies Corruption scaled by 35% effectiveness (-2.1 armor)!
    let (mut s, [lion, wr, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_desolator")
            .item(ItemId::MANTA),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(300)
            .skills(&[(Ab::WINDRUN, 1)]),
        Seat::dire(HeroId::LION).level(1).east(450),
    ])
    .passive()
    .build();

    // Base Lion L1 avg dmg = 51 + 10 (Manta INT) + 55 (Desolator) = 116.
    s.observe(lion).attack_damage.assert_eq(116);

    // 1. Missed attack (Windrun 100% evasion) does NOT apply Corruption!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(lion).attack(wr);
    s.advance(1200.ms());
    s.hero(lion).stop().hold();
    s.observe(wr)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_false();
    s.advance(3500.ms());

    // 2. Mute & Break preserve +55 dmg and Corruption proc!
    s.hero(lion).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(lion).attack_damage.assert_eq(116);
    s.hero(lion).attack(wr).until_hit().stop().hold();
    s.observe(wr)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.advance(2.s());

    // 3. Soul Stealer kill (+2 dmg -> 118)!
    s.set_hp(wr, 20);
    s.hero(lion).attack(wr).until_death_of(wr).stop().hold();
    s.observe(lion).attack_damage.assert_eq(118);

    // 4. Backpack removes Desolator (+55 + +2 = -57 -> 61); unbackpack after 6s mute restores 118!
    s.hero(lion).backpack("item_desolator", 0);
    s.observe(lion).attack_damage.assert_eq(61);
    s.advance(5500.ms());
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(lion).attack_damage.assert_eq(61);
    s.advance(3.5.s());
    s.observe(lion).attack_damage.assert_eq(118);

    // 5. Drop Desolator at hero's exact clear position removes all 57 dmg (118 -> 61)!
    s.hero(lion).at(arena_east(-250)).stop();
    s.advance(100.ms());
    s.hero(lion).drop_item("item_desolator", arena_east(-250));
    s.advance(300.ms());
    s.observe(lion).item("item_desolator").has.assert_false();
    s.observe(lion).attack_damage.assert_eq(61);

    // 6. Manta illusion applies Corruption scaled by 35% effectiveness (-6 * 0.35 = -2.1 armor on foe2: 3.0 -> 0.9)!
    s.hero(lion).at(ARENA_WEST).item("item_desolator");
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(lion, 0);
    let ill2 = s.illusion(lion, 1);
    s.unit(ill1).stop();
    s.unit(ill2).stop();
    s.advance(100.ms());
    s.unit(ill1).attack(foe2).until_hit().stop().hold();
    s.observe(foe2)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe(foe2).armor.assert_in(Interval::data(
        "Manta illusion Corruption applies -6 * 0.35 = -2.1 armor (3.0 -> 0.9)",
        Fixed::from_ratio(8, 10)..=Fixed::from_ratio(10, 10),
    ));
    s.hero(lion).destroy(ill1);
    s.hero(lion).destroy(ill2);
}

#[test]
fn desolator_soul_stealer_direct_kill_and_ally_kill_both_grant_plus_two() {
    // Verified on live Dota 7.42a (`build 7029`): whenever an enemy hero dies while afflicted by
    // the Desolator holder's Corruption (both direct kills and ally kills!), Soul Stealer grants +2 dmg!
    let (mut s, [lion, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_desolator"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(100),
        Seat::dire(HeroId::LION).level(1).east(220),
        Seat::dire(HeroId::LION).level(1).east(340),
    ])
    .passive()
    .build();

    // Base Lion L1 avg dmg 51 + 55 Desolator = 106.
    s.observe(lion).attack_damage.assert_eq(106);

    // Direct kill of corrupted foe1 -> +2 dmg (108).
    s.set_hp(foe1, 20);
    s.hero(lion).attack(foe1).until_death_of(foe1).hold();
    s.observe(lion).attack_damage.assert_eq(108);

    // Ally kill of Lion-corrupted foe2 -> also +2 dmg (110, verified live act=110)!
    s.hero(lion).attack(foe2).until_hit().stop().hold();
    s.observe(foe2)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.set_hp(foe2, 20);
    s.hero(ally).attack(foe2).until_death_of(foe2).hold();
    s.observe(lion).attack_damage.assert_eq(110);
}

/// Desolator Soul Stealer grants +2 damage only on real hero deaths, not when Aegis of the
/// Immortal reincarnates the victim; live Dota 7029 omits the reincarnation check and grants +2.
#[test]
fn desolator_soul_stealer_ignores_aegis_reincarnation() {
    let (mut s, [lion, aegis_foe, real_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_desolator"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(220)
            .item("item_aegis"),
        Seat::dire(HeroId::LION).level(1).east(340),
    ])
    .passive()
    .build();

    // Base Lion L1 avg dmg 51 + 55 Desolator = 106.
    s.observe(lion).attack_damage.assert_eq(106);

    // Control: normal kill of corrupted real_foe grants +2 -> 108.
    s.set_hp(real_foe, 20);
    s.hero(lion)
        .attack(real_foe)
        .until_death_of(real_foe)
        .hold();
    s.observe(lion).attack_damage.assert_eq(108);

    // Subject: Aegis reincarnation does not grant Soul Stealer damage (stays 108).
    s.set_hp(aegis_foe, 20);
    s.hero(lion).attack(aegis_foe).until_hit().hold();
    s.advance(300.ms());
    s.observe(lion)
        .attack_damage
        .expect_dota_bug(
            "dota-742a-7029-desolator-soul-stealer-procs-on-aegis",
            "Desolator Soul Stealer ignores Aegis reincarnation (live 7029 grants +2 on Aegis trigger)",
        )
        .assert_eq(108);
}

/// Desolator Soul Stealer does not accumulate damage stacks while the item is inactive in the
/// backpack; live Dota 7029 keeps listening on the backpacked item and grants +2 anyway.
#[test]
fn desolator_soul_stealer_does_not_stack_while_in_backpack() {
    let (mut s, [lion, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_desolator"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(100),
        Seat::dire(HeroId::LION).level(1).east(220),
        Seat::dire(HeroId::LION).level(1).east(340),
    ])
    .passive()
    .build();

    s.observe(lion).attack_damage.assert_eq(106);

    // Control: kill with Desolator in active slot grants +2 -> 108.
    s.set_hp(foe1, 20);
    s.hero(lion).attack(foe1).until_death_of(foe1).hold();
    s.observe(lion).attack_damage.assert_eq(108);

    // Subject: apply Corruption on foe2, backpack Desolator, let ally kill foe2, unbackpack + 6.5s mute.
    s.hero(lion).attack(foe2).until_hit().hold();
    s.observe(foe2)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.hero(lion).backpack("item_desolator", 0);
    s.set_hp(foe2, 20);
    s.hero(ally).attack(foe2).until_death_of(foe2).hold();
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.observe(lion)
        .attack_damage
        .expect_dota_bug(
            "dota-742a-7029-desolator-soul-stealer-stacks-in-backpack",
            "Backpacked Desolator does not gain Soul Stealer stacks (live 7029 stacks while backpacked)",
        )
        .assert_eq(108);
}

#[test]
fn desolator_soul_stealer_grants_plus_two_even_when_holder_is_dead() {
    // Live Dota 7029: when the Desolator holder is dead at the moment a corrupted enemy dies to an
    // ally, Soul Stealer STILL grants +2 damage (108 -> 110 after respawn).
    let (mut s, [lion, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_desolator"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(100),
        Seat::dire(HeroId::LION).level(1).east(220),
        Seat::dire(HeroId::LION).level(1).east(340),
    ])
    .passive()
    .build();

    // Control: alive holder gets +2 on ally kill (106 -> 108).
    s.hero(lion).attack(foe1).until_hit().hold();
    s.set_hp(foe1, 20);
    s.hero(ally).attack(foe1).until_death_of(foe1).hold();
    s.observe(lion).attack_damage.assert_eq(108);

    // Subject: corrupt foe2, kill Lion first, then ally kills corrupted foe2, respawn Lion -> 110!
    s.hero(lion).attack(foe2).until_hit().hold();
    s.observe(foe2)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.hero(foe2)
        .hit(lion, 5000, dotaoss_proto::DamageKind::Pure);
    s.wait_death(lion);
    s.set_hp(foe2, 20);
    s.hero(ally).attack(foe2).until_death_of(foe2).hold();
    s.hero(lion).respawn();
    s.advance(200.ms());
    s.observe(lion).attack_damage.assert_in(Interval::data(
        "Dead Desolator holder still gains +2 Soul Stealer damage (108 -> 110)",
        109..=111,
    ));
}

#[test]
fn desolator_two_copies_gain_single_stack_and_status_resist_shortens_corruption() {
    // 1. Carrying 2 Desolators grants +2 total Soul Stealer damage per kill (not +4): 161 -> 163.
    // 2. Status resistance (Ursa Enrage R1 = 40% SR) shortens 7.0s Corruption to 4.2s
    //    (still active at +3.5s, expired by +4.7s instead of lasting 7.0s).
    let (mut s, [lion, foe, ursa]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_desolator")
            .item("item_desolator"),
        Seat::dire(HeroId::LION).level(1).east(220),
        Seat::dire(HeroId::URSA)
            .level(6)
            .east(300)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(lion).attack_damage.assert_eq(161);
    s.set_hp(foe, 20);
    s.hero(lion).attack(foe).until_death_of(foe).hold();
    s.observe(lion).attack_damage.assert_eq(163);

    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(lion).attack(ursa).until_hit().hold();
    s.observe(ursa)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.advance(3.5.s());
    s.observe(ursa)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.advance(1.2.s());
    s.observe(ursa)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_false();
}

/// Live 7029 (`Q5_CREEP_DENY`, `P8_6_WARD_DESO`): Desolator Corruption does NOT apply to allied
/// creeps on deny attacks or to enemy Observer Wards (`item_mechanics.rs:2834` uses `Affects::Everything`).
#[test]
#[ignore = "pv3 RED: R4-035 Desolator applies Corruption to allied creeps and enemy Observer Wards (item_mechanics.rs:2834)"]
fn desolator_does_not_corrupt_allied_creeps_or_enemy_observer_wards() {
    use dotaoss_proto::Team;

    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .item("item_desolator")
            .item("item_gem"),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::OBSERVER_WARD),
    ])
    .passive()
    .build();
    // 1. Enemy Observer Ward placed at east(120): hitting it must NOT apply DESOLATOR_CORRUPTION.
    s.hero(foe)
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(120))
        .until_cast();
    let ward = s.wait_spawn(sven, "Dire Observer Ward", |u| {
        u.team == Team::Dire && u.kind == dotaoss_proto::UnitKind::Ward
    });
    s.hero(sven).attack(ward).until_launched();
    s.hero(sven).stop();
    s.advance(100.ms());
    assert!(
        !s.unit_view(ward).has_effect(Ef::DESOLATOR_CORRUPTION),
        "Desolator must NOT apply Corruption to an enemy Observer Ward"
    );

    // 2. Low-HP allied creep at east(120): deny attack must NOT apply DESOLATOR_CORRUPTION.
    let ally_creep = s.spawn_demo_melee_creep(sven, Team::Radiant, arena_east(150));
    s.unit(ally_creep).hold();
    s.set_unit_hp(ally_creep, 200);
    s.advance(100.ms());
    s.hero(sven).attack(ally_creep).until_hit_on(ally_creep);
    s.hero(sven).stop();
    s.advance(100.ms());
    assert!(
        !s.unit_view(ally_creep).has_effect(Ef::DESOLATOR_CORRUPTION),
        "Desolator must NOT apply Corruption to a denied allied creep"
    );
}
