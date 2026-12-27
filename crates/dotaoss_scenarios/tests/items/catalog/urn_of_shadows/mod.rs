//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Urn of Shadows (`item_urn_of_shadows` + `item_recipe_urn_of_shadows`).
//!
//! Build 7029 KV: cost `875` (`item_sobi_mask` 175 + `item_ring_of_protection` 175 +
//! `item_circlet` 155 + `item_recipe_urn_of_shadows` 370), `AbilityCastRange = 750`,
//! `AbilityCooldown = 10.0`, `AbilitySharedCooldown = "urn"`, `AbilityManaCost = 0`,
//! `DONT_PROC_OTHER_ABILITIES`, `mana_regen = 1.0`, `bonus_all_stats = 2`, `bonus_armor = 2`,
//! `soul_radius = 1500` (`affected_by_aoe_increase = 1`), `soul_initial_charge = 2`,
//! `soul_additional_charges = 1`, `soul_heal_amount = 30`, `soul_damage_amount = 25`,
//! `duration = 8.0`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, fixed};

/// Passive stats (`+2` all stats = `+40` HP / `+24` mana / `+0.333` armor, `+2` armor, `+1.0`
/// mana regen), charge gain (`0` outside `1500u`, `+2` from 0 charges within `1500u`, `+1` when
/// non-empty, `0` charges rejects cast), Soul Release ally heal (`30 HP/s` for `8s`, broken by
/// enemy hero attack), and enemy DoT (`25` magical/s for `8s` -> `by_item`, no Magic Stick charge).
#[test]
fn urn_of_shadows_stats_charges_ally_heal_enemy_dot_timeline_and_no_stick() {
    // L1 Mars: STR 23 (660 HP), AGI 18 (3.0 armor), INT 21 (327 mana).
    // With Urn (+2 all stats, +2 armor): HP 700, mana 351, armor 3 + 2 + 2/6 = 5.3333.
    // Separate Dire sacrifice (`sac`) dies at 1550u (> 1500u) and 500u (<= 1500u) so target `sven`
    // never dies/respawns and never gets fountain invulnerability!
    let (mut s, [mars, ally, sven, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_urn_of_shadows"),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::SVEN).east(400).item("item_magic_stick"),
        Seat::dire(HeroId::PUDGE).east(1550),
    ])
    .passive()
    .build();

    // 1. Passive stats and 0 initial charges (casting at 0 charges rejected).
    s.observe(mars).max_hp.assert_eq(700);
    s.observe(mars).max_mana.assert_eq(351);
    s.observe(mars).armor.assert_eq(Fixed::from_ratio(16, 3));
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(0);
    s.hero(mars)
        .try_use_item_on("item_urn_of_shadows", ally)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::URN_HEAL).assert_false();

    // 2. Enemy hero death outside 1500u (at 1550u): 0 charges gained!
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(0);

    // 3. Enemy hero death inside 1500u (at 500u): 0 -> +2 charges; 2nd death -> +1 (= 3 charges)!
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(500)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);

    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(500)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(3);

    // 4. Soul Release on enemy Sven (16 INT -> 27.0% MR -> 0.73 mult):
    // spends 1 charge (3 -> 2), enters 10s CD, grants 0 Magic Stick charges, deals 25 magical/s
    // over 8s (`200 * 0.73 = 146` total -> check live exact value!).
    let m_dot = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_urn_of_shadows", sven)
        .until_cast();
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);
    s.observe(mars)
        .item("item_urn_of_shadows")
        .cooldown
        .assert_in(Interval::data("Urn 10s CD", 9.5.s()..=10.0.s()));
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_true();
    s.observe(sven)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Mid-beat at +3.5s (3-4 ticks * 18.25).
    s.advance(3.5.s());
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_true();
    s.observe_damage_since(m_dot, sven)
        .by_item("item_urn_of_shadows")
        .assert_in(Interval::data(
            "Mid-beat Urn DoT at 3.5s (3-4 ticks * 18.25)",
            54..=76,
        ));

    // Past 8.0s expiry (+5.0s -> 8.5s): debuff gone, 8 ticks of ceil(25 * 0.73 = 18.25) = 19 -> 152!
    s.advance(5.s());
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_false();
    s.observe_damage_since(m_dot, sven)
        .by_item("item_urn_of_shadows")
        .assert_in(Interval::data(
            "Full 8s Urn DoT: 8 * ceil(25 * 0.73) = 8 * 19 = 152",
            151..=153,
        ));

    // 5. Soul Release on injured ally: heals 30 HP/s; enemy hero attack cancels URN_HEAL!
    s.advance(1.8.s());
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(mars)
        .use_item_on("item_urn_of_shadows", ally)
        .until_cast();
    s.observe(ally).has_effect(Ef::URN_HEAL).assert_true();
    s.advance(3.5.s());
    s.observe(ally).has_effect(Ef::URN_HEAL).assert_true();
    s.observe(ally).hp.assert_in(Interval::data(
        "Urn heal on ally after 3.5s: 200 + 3.5*30 (~105) + regen (~9) = ~314",
        305..=328,
    ));

    s.hero(sven).at(arena_east(300)).attack(ally).until_hit();
    s.hero(sven).hold();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::URN_HEAL).assert_false();

    // 6. Drop loses +2 all stats and +2 armor immediately.
    s.hero(mars).drop_item("item_urn_of_shadows", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).armor.assert_eq(fixed!(3));
}

/// Urn of Shadows Linken's Sphere (ignored), Lotus Orb (not reflected — `DONT_PROC_OTHER_ABILITIES`),
/// Basic dispel, Mute vs Silence, and backpack `0.5×` cooldown ticking.
#[test]
fn urn_of_shadows_linkens_lotus_dispel_mute_silence_and_backpack() {
    let (mut s, [mars, sven, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_urn_of_shadows"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb"),
        Seat::dire(HeroId::PUDGE).east(550),
    ])
    .passive()
    .build();

    // Earn 2 charges on Urn via `sac` death.
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);

    // 1. Cast Urn on Sven with Linken's Sphere: ignores Linken's (Linken's CD stays 0, URN_DAMAGE applies!).
    s.hero(mars)
        .use_item_on("item_urn_of_shadows", sven)
        .until_cast();
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_true();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());

    // Basic dispel removes Urn damage debuff immediately.
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_false();

    // 2. Backpacked Urn ticks 10s CD at 0.5x (~7.9s left after 4s)!
    s.hero(mars).backpack("item_urn_of_shadows", 0);
    s.advance(4.s());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Urn ticks 10s CD at 0.5x (~7.9s left after 4s)",
            7.4.s()..=8.3.s(),
        ));
    s.hero(mars).unbackpack("item_urn_of_shadows", 0);
    s.advance(6.2.s());

    // 3. Mute blocks Urn; Silence allows Urn, and Lotus Orb does NOT reflect Urn!
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_urn_of_shadows", sven)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_false();

    s.advance(2.1.s());
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.hero(mars)
        .use_item_on("item_urn_of_shadows", sven)
        .until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::URN_DAMAGE).assert_true();
    s.observe(mars).has_effect(Ef::URN_DAMAGE).assert_false();
}

/// Urn of Shadows and Spirit Vessel share the `"urn"` cooldown: casting the Urn puts a charged
/// Spirit Vessel on the Urn's `10s`, so the Vessel cannot be cast while it runs (live 7029 reads
/// the shared wait one `0.1s` step low).
#[test]
fn urn_of_shadows_puts_spirit_vessel_on_its_10s_shared_cooldown() {
    let (mut s, [mars, foe1, foe2, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_urn_of_shadows"),
        Seat::dire(HeroId::SVEN).east(400),
        Seat::dire(HeroId::LINA).east(550),
        Seat::dire(HeroId::PUDGE).east(750),
    ])
    .passive()
    .build();

    // The Urn fills on the first death in range, the Vessel added after it on the second.
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.hero(mars).item("item_spirit_vessel");
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(750)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);
    s.observe(mars)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(2);

    s.hero(mars)
        .use_item_on("item_urn_of_shadows", foe1)
        .until_cast();
    s.observe(foe1).has_effect(Ef::URN_DAMAGE).assert_true();
    s.observe(mars)
        .item("item_urn_of_shadows")
        .cooldown
        .assert_eq(10.s());

    s.advance(500.ms());
    s.observe(mars)
        .item("item_spirit_vessel")
        .cooldown
        .assert_in(Interval::data(
            "Urn's 10s - 0.5s, read one 0.1s step low on live",
            9.4.s()..=9.5.s(),
        ));
    s.hero(mars)
        .try_use_item_on("item_spirit_vessel", foe2)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe2)
        .has_effect(Ef::SPIRIT_VESSEL_DAMAGE)
        .assert_false();
}

/// Tempest Double copies Urn of Shadows, as it copies the Ogre Axe beside it.
#[test]
fn urn_of_shadows_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_urn_of_shadows", true);
}

#[test]
fn urn_of_shadows_grants_charges_to_each_allied_player_holder() {
    let (mut s, [far_ally, near_ally, sac]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_urn_of_shadows"),
        Seat::rad(HeroId::SVEN)
            .east(2200)
            .item("item_urn_of_shadows"),
        Seat::dire(HeroId::LION).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: when near_ally is outside 1500u, far_ally (at 400u) gains +2 charges on enemy death.
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(far_ally)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);
    s.observe(near_ally)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(0);

    // When both allied players stand within 1500u, both gain charges (+2 from empty, +1 from non-empty).
    s.hero(near_ally).at(arena_east(200)).hold();
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(400)).suicide();
    s.advance(200.ms());
    s.observe(near_ally)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);
    s.observe(far_ally)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(3);
}

#[test]
fn urn_of_shadows_and_spirit_vessel_on_two_allies_both_gain_charges() {
    let (mut s, [vessel_ally, urn_ally, sac]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_spirit_vessel"),
        Seat::rad(HeroId::SVEN)
            .east(2200)
            .item("item_urn_of_shadows"),
        Seat::dire(HeroId::LION).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: when urn_ally is outside 1500u, vessel_ally (at 400u) gains +2 charges.
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(vessel_ally)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(2);
    s.observe(urn_ally)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(0);

    // When both stand within 1500u, both allied players gain charges (Vessel 2 -> 3, Urn 0 -> 2).
    s.hero(urn_ally).at(arena_east(200)).hold();
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(400)).suicide();
    s.advance(200.ms());
    s.observe(urn_ally)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);
    s.observe(vessel_ally)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(3);
}
