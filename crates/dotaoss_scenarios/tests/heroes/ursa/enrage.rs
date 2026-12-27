//! Ursa Enrage ranks, 80% DR (Pure), 50%+25% SR, Strong Dispel, Scepter stunned/taunted/backpack,
//! Refresher duration stacking, and IMMEDIATE Earthshock/Enrage mid-TP Scroll tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_offset, item};

use super::fx;

#[test]
fn enrage_ranks_cd_80pct_pure_dr_l15l_status_resist_strong_dispel_undispellable_and_scepter() {
    let (mut s, [ursa, qop, lion, axe, dispeller]) = TestServer::arena([
        Seat::rad(HeroId::URSA).level(18).held().no_auto_attack(),
        Seat::dire(HeroId::QUEEN_OF_PAIN)
            .east(300)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(250, 180))
            .level(10)
            .skills(&[(Ab::EARTH_SPIKE, 4), (Ab::HEX, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(130)
            .level(10)
            .learn(Ab::BERSERKERS_CALL, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .at(arena_offset(250, -180))
            .level(6)
            .learn(Ab::DEMONIC_PURGE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1..R3: 0 mana, CD 60/45/30s; wait each rank's duration (4/4.5/5s) out so R3 is fresh!
    for (cd_lo, cd_hi, dur) in [(59.2, 60.1, 4.4), (44.2, 45.1, 4.9), (29.2, 30.1, 0.0)] {
        s.hero(ursa)
            .learn(Ab::URSA_ENRAGE, 1)
            .refresh_hero(true, true);
        s.set_mana(ursa, 200);
        s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
        s.observe(ursa)
            .mana
            .assert_in(Interval::data("Enrage costs 0 mana", 198..=203));
        s.observe(ursa)
            .ability(Ab::URSA_ENRAGE)
            .cooldown
            .assert_in(Interval::data("Enrage rank CD", cd_lo.s()..=cd_hi.s()));
        if dur > 0.0 {
            s.advance(dur.s());
        }
    }

    // 80% DR against Pure damage (QoP Sonic Wave R1 325 Pure -> 65 under Enrage!) + Undispellable (Demonic Purge)!
    s.hero(dispeller)
        .cast_on(Ab::DEMONIC_PURGE, ursa)
        .until_cast();
    s.advance(150.ms());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_true();
    let m_pure = s.checkpoint();
    s.hero(qop).cast_on(Ab::SONIC_WAVE, ARENA_WEST).until_cast();
    s.advance(1.8.s());
    s.observe_damage_since(m_pure, ursa)
        .by(Ab::SONIC_WAVE)
        .assert_in(Interval::data(
            "Enrage 80% DR on 325 Pure Sonic Wave: live 14 x ceil(4.64) = 70, dotaoss 13 x 5 = 65 until RED sonic_wave_deals_its_damage_in_14_beats",
            65..=70,
        ));

    // Wait fresh R3 Enrage (5s) + Demonic Purge off; snap back to ARENA_WEST (Sonic Wave pushed Ursa).
    s.advance(5.5.s());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_pools(100, 100);

    // Without Scepter, cannot cast Enrage while Stunned (Earth Spike)!
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ursa).until_cast();
    s.wait_status(ursa, StatusFlags::STUNNED);
    s.hero(ursa).try_cast(Ab::URSA_ENRAGE).allow_rejected();
    s.advance(250.ms());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
    s.hero(ursa).hold(); // cancel any queued order before stun expires
    s.advance(2.5.s());

    // With physical Scepter item (CD 30 -> 18s!) + L15L (+25% SR -> 75% SR!):
    // Castable while Stunned (Strong-Dispels stun!)!
    s.hero(ursa)
        .item(item("item_ultimate_scepter"))
        .talent("special_bonus_unique_ursa_8")
        .refresh_hero(true, true);
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ursa).until_cast();
    s.wait_status(ursa, StatusFlags::STUNNED);
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.observe(ursa).stunned.assert_false();
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_true();
    s.observe(ursa)
        .ability(Ab::URSA_ENRAGE)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R3 Enrage 18s CD",
            17.3.s()..=18.1.s(),
        ));

    // 75% Status Resistance cuts Lion Hex R4 (3.2s) to ~0.8s: hexed at 0.3s, cleared by 1.2s!
    s.hero(lion).cast_on(Ab::HEX, ursa).until_cast();
    s.advance(300.ms());
    s.observe(ursa).hexed.assert_true();
    s.advance(900.ms());
    s.observe(ursa).hexed.assert_false();

    // Wait Enrage (5.0s) completely off, then verify Scepter Enrage is castable while Taunted (Axe Berserker's Call)!
    s.advance(4.2.s());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_pools(100, 100);
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.advance(100.ms());
    s.observe(ursa).taunted.assert_true();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_true();

    // Backpacking Scepter while Stunned disables casting Enrage while Stunned!
    s.advance(5.5.s());
    s.hero(ursa)
        .move_item_to(item("item_ultimate_scepter"), ItemSlot::of::<6>());
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .set_pools(100, 100);
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ursa).until_cast();
    s.wait_status(ursa, StatusFlags::STUNNED);
    s.hero(ursa).try_cast(Ab::URSA_ENRAGE).allow_rejected();
    s.advance(250.ms());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
}

#[test]
fn enrage_refresher_recast_stacks_duration_additively() {
    // Live Dota 7029: single R3 Enrage lasts 5.0s (control: expired at 5.5s), while casting
    // R3 Enrage twice via Refresher Orb stacks duration additively to 10.0s (still active at 7.5s,
    // expired by 10.6s)!
    // dotaoss: refreshes duration to 5.0s (already expired at 7.5s)!
    let (mut s, [ursa, _]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .items([item("item_refresher")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: single R3 Enrage active at 4.2s, expired by 5.5s.
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.advance(4.2.s());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_true();
    s.advance(1.3.s());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();

    // Double cast via Refresher Orb: 5.0s + 5.0s = 10.0s!
    s.hero(ursa).refresh_hero(true, true);
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(ursa).use_item(item("item_refresher")).until_cast();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.advance(7.5.s());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_true();
    s.advance(3.2.s());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
}

#[test]
fn enrage_immediate_cast_mid_tp_scroll_channel_completes_tp() {
    // Live Dota 7029: bare TP Scroll (control) and TP Scroll with IMMEDIATE Enrage issued mid-channel
    // BOTH complete teleport to Radiant Fountain (outside 500u of ARENA_WEST).
    let (mut s, [ursa, _]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .items([ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: bare TP Scroll completes to Radiant Fountain!
    s.hero(ursa).refresh_hero(true, true);
    s.hero(ursa)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722));
    s.advance(3.6.s());
    s.observe(ursa).pos.assert_outside(ARENA_WEST, fx(500));

    // Part 2: start TP Scroll, then issue IMMEDIATE Enrage mid-channel -> TP still completes!
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ursa)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722));
    s.advance(500.ms());
    s.hero(ursa).try_cast(Ab::URSA_ENRAGE).allow_rejected();
    s.advance(100.ms());
    // Live Dota 7029 drops the IMMEDIATE order during the channel: no Enrage, no cooldown.
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
    s.observe(ursa)
        .ability(Ab::URSA_ENRAGE)
        .cooldown
        .assert_eq(0.s());
    s.advance(3.1.s());
    s.observe(ursa).pos.assert_outside(ARENA_WEST, fx(500));
}

#[test]
fn earthshock_immediate_cast_mid_tp_scroll_channel_completes_tp() {
    // Live Dota 7029: bare TP Scroll (control) and TP Scroll with IMMEDIATE Earthshock issued
    // mid-channel BOTH complete teleport to Radiant Fountain (outside 500u of ARENA_WEST).
    let (mut s, [ursa, _]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(6)
            .learn(Ab::EARTHSHOCK, 4)
            .items([ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: bare TP Scroll completes to Radiant Fountain!
    s.hero(ursa).refresh_hero(true, true);
    s.hero(ursa)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722));
    s.advance(3.6.s());
    s.observe(ursa).pos.assert_outside(ARENA_WEST, fx(500));

    // Part 2: start TP Scroll, then issue IMMEDIATE Earthshock mid-channel -> TP still completes!
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ursa)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722));
    s.advance(500.ms());
    s.hero(ursa).try_cast(Ab::EARTHSHOCK).allow_rejected();
    s.advance(100.ms());
    // Live Dota 7029 drops the IMMEDIATE order during the channel: Earthshock never went on cooldown.
    s.observe(ursa)
        .ability(Ab::EARTHSHOCK)
        .cooldown
        .assert_eq(0.s());
    s.advance(3.1.s());
    s.observe(ursa).pos.assert_outside(ARENA_WEST, fx(500));
}

#[test]
fn ursa_scepter_enrage_rejected_under_hex_and_silence() {
    // Live Dota 7029: Scepter Enrage is castable while Stunned (control), but NOT while Hexed or Silenced.
    let (mut s, [ursa, lion]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(18)
            .skills(&[(Ab::EARTH_SPIKE, 4), (Ab::HEX, 4)])
            .item(item("item_orchid"))
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // 1. Hex blocks Scepter Enrage.
    s.hero(lion).cast_on(Ab::HEX, ursa).until_cast();
    s.advance(100.ms());
    s.observe(ursa).hexed.assert_true();
    s.hero(ursa).try_cast(Ab::URSA_ENRAGE).allow_rejected();
    s.advance(150.ms());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
    s.observe(ursa).hexed.assert_true();
    s.hero(ursa).hold();
    s.advance(3.5.s());

    // 2. Silence (Orchid) blocks Scepter Enrage.
    s.hero(lion).use_item_on("item_orchid", ursa).until_cast();
    s.advance(100.ms());
    s.observe(ursa).silenced.assert_true();
    s.hero(ursa).try_cast(Ab::URSA_ENRAGE).allow_rejected();
    s.advance(150.ms());
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_false();
    s.observe(ursa).silenced.assert_true();
    s.hero(ursa).hold();
    s.advance(5.2.s());

    // 3. Control: Stun (Earth Spike) allows Scepter Enrage and Strong-Dispels the stun.
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ursa).until_cast();
    s.wait_status(ursa, StatusFlags::STUNNED);
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.observe(ursa).has_effect(Ef::URSA_ENRAGE).assert_true();
    s.observe(ursa).stunned.assert_false();
}
