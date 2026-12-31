//! Shadow Realm (W) fade, untargetability, ramping damage timeline, Scepter, disjoint, and TP channel (build 7029).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::fx;

#[test]
fn shadow_realm_rank_sweep_mana_cd_duration_fade_phasing_and_l20r_talent() {
    // Build 7029: mana 80/90/100/110, CD 21/19/17/15s, duration 5.0s (+1.5s L20R -> 6.5s),
    // fade_time 0.3s (phased = false at 100ms, true at 450ms).
    let (mut s, [d, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    let expected: [(i32, u64); 4] = [(80, 21), (90, 19), (100, 17), (110, 15)];
    for (mana_cost, cd_secs) in expected {
        s.hero(d)
            .learn(Ab::SHADOW_REALM, 1)
            .refresh_hero(true, true);
        s.set_mana(d, 300);
        s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
        s.observe(d).mana.assert_in(Interval::data(
            "Shadow Realm mana cost",
            (300 - mana_cost - 1)..=(300 - mana_cost + 2),
        ));
        s.observe(d)
            .ability(Ab::SHADOW_REALM)
            .cooldown
            .assert_in(Interval::data(
                "Shadow Realm cooldown by rank",
                ((cd_secs * 1000) - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        // Fade time 0.3s: NOT phased at 100ms, phased at 450ms!
        s.advance(100.ms());
        s.observe(d).phased.assert_false();
        s.advance(350.ms());
        s.observe(d).phased.assert_true();
        s.wait_effect_end(d, Ef::SHADOW_REALM_BUFF);
        s.observe(d).phased.assert_false();
    }

    // L20R (+1.5s duration: 5.0s -> 6.5s): still active at 5.5s, ended at 6.9s!
    s.hero(d)
        .talent("special_bonus_unique_dark_willow_1")
        .refresh_hero(true, true);
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(5.5.s());
    s.observe(d).has_effect(Ef::SHADOW_REALM_BUFF).assert_true();
    s.advance(1.4.s());
    s.observe(d)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_false();
}

#[test]
fn shadow_realm_ramping_damage_timeline_range_and_scepter_backpack_swap() {
    // R4 max bonus Magical damage = 360 (reaches max after max_damage_duration = 3.0s).
    // Attack range = 475 + 600 = 1075u -> launches attack at foe at 950u without moving!
    // Dire L1 Lion (18 INT -> 26.8% MR -> 0.732 mult, Heart for HP):
    //   Full ramp (3.2s): 360 * 0.732 = 263 (262 after rounding) Magical bonus damage.
    //   Early ramp (0.5s + attack point): ~64 dmg.
    //   Mid ramp (1.5s + attack point): ~152 dmg.
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .skills(&[(Ab::SHADOW_REALM, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(950)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Full ramp (3.2s): ends Shadow Realm on launch, deals 262 bonus Magical damage!
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(3.2.s());
    let m_full = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).hold();
    s.observe(d)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_false();
    s.observe_damage_since(m_full, foe)
        .by(Ab::SHADOW_REALM)
        .assert_eq(262);

    // 2. Early ramp (0.5s) vs Mid ramp (1.5s) -> monotonically increasing bonus Magical damage!
    s.hero(d).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(500.ms());
    let m_early = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).hold();
    s.observe_damage_since(m_early, foe)
        .by(Ab::SHADOW_REALM)
        .assert_in(Interval::data(
            "Shadow Realm early ramp (~0.75s) bonus damage",
            52..=76,
        ));

    s.hero(d).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(1.5.s());
    let m_mid = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).hold();
    s.observe_damage_since(m_mid, foe)
        .by(Ab::SHADOW_REALM)
        .assert_in(Interval::data(
            "Shadow Realm mid ramp (~1.75s) bonus damage",
            136..=168,
        ));

    // 3. Aghanim's Scepter keeps Shadow Realm active across attacks (so +600 attack range persists
    //    throughout the attack and DW attacks 950u target from ARENA_WEST without moving at all)!
    s.hero(d)
        .at(ARENA_WEST)
        .hold()
        .item("item_ultimate_scepter")
        .refresh_hero(true, true)
        .cast(Ab::SHADOW_REALM)
        .until_cast();
    s.advance(1.5.s());
    let m_s1 = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).hold();
    s.observe(d).pos.assert_eq(ARENA_WEST);
    s.observe(d).has_effect(Ef::SHADOW_REALM_BUFF).assert_true();
    s.observe_damage_since(m_s1, foe)
        .by(Ab::SHADOW_REALM)
        .assert_in(Interval::data(
            "Scepter Shadow Realm attack 1 bonus damage",
            136..=168,
        ));

    // Backpacking Scepter mid-Shadow Realm -> next attack now ENDS Shadow Realm!
    s.hero(d)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(100.ms());
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).hold();
    s.observe(d)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_false();
}

#[test]
fn shadow_realm_disjoint_ally_untargetable_aoe_dispel_and_blink_dodge() {
    let (mut s, [d, lich, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .skills(&[(Ab::SHADOW_REALM, 4)])
            .items([ItemId::HEART, item("item_glimmer_cape")])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LICH)
            .east(-180)
            .skills(&[(Ab::FROST_SHIELD, 1)])
            .items([item("item_glimmer_cape")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(7)
            .skills(&[(Ab::DRAGON_SLAVE, 4)])
            .items([ItemId::HEART, ItemId::BLINK_DAGGER])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Disjoints incoming ranged attack projectile on cast.
    let m_disj = s.checkpoint();
    s.hero(foe).attack(d);
    s.advance(600.ms()); // Lina attack point ~0.5s, projectile in flight
    s.hero(foe).hold();
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_disj, d).by_attack().assert_eq(0);

    // 2. AoE spells (Dragon Slave) STILL damage Dark Willow in Shadow Realm (passive Glimmer +25% MR -> 137 dmg)!
    let m_aoe = s.checkpoint();
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_aoe, d)
        .by(Ab::DRAGON_SLAVE)
        .assert_eq(137);

    // 3. Blocks allied Frost Shield and allied Glimmer Cape; allows self Glimmer Cape!
    s.hero(lich)
        .try_cast_on(Ab::FROST_SHIELD, d)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(d)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();

    s.hero(lich)
        .try_use_item_on("item_glimmer_cape", d)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(d)
        .has_effect(Ef::GLIMMER_CAPE_FADE)
        .assert_false();

    s.hero(d)
        .use_item_on("item_glimmer_cape", d)
        .until_effect(d, Ef::GLIMMER_CAPE_FADE);

    // 4. Undispellable by Basic dispel.
    s.basic_dispel_buffs_on(foe, d);
    s.observe(d).has_effect(Ef::SHADOW_REALM_BUFF).assert_true();
    s.wait_effect_end(d, Ef::SHADOW_REALM_BUFF);

    // 5. Blink-disjointing a Shadow Realm attack wastes the buff (subsequent attack deals 0 SR bonus)!
    // Place Lina at east(900) (inside 1075u SR range; 900/1200 = 0.75s projectile flight).
    s.hero(foe).at(arena_east(900)).hold();
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(3.2.s());
    s.hero(d).attack(foe);
    s.advance(550.ms()); // past DW ~0.26s attack point + turn, projectile mid-flight (~0.45s remaining)
    s.hero(d).hold();
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1400))
        .until_cast();
    s.advance(700.ms());
    s.observe(d)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_false();

    s.hero(foe).at(arena_east(350)).hold();
    let m_next = s.checkpoint();
    s.hero(d).attack(foe).until_hit_on(foe);
    s.hero(d).hold();
    s.observe_damage_since(m_next, foe)
        .by(Ab::SHADOW_REALM)
        .assert_eq(0);
}

#[test]
fn shadow_realm_ignore_channel_does_not_interrupt_tp_scroll() {
    // Shadow Realm has DOTA_ABILITY_BEHAVIOR_IMMEDIATE | DOTA_ABILITY_BEHAVIOR_IGNORE_CHANNEL:
    // Casting Shadow Realm while channeling TP Scroll activates Shadow Realm AND lets TP complete!
    let (mut s, [d, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(7)
            .skills(&[(Ab::SHADOW_REALM, 4)])
            .items([ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.hero(d).refresh_hero(true, true);
    s.hero(d)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_east(-4000))
        .until_cast();
    s.advance(500.ms());
    s.hero(d).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(400.ms()); // past 0.3s fade
    s.observe(d).has_effect(Ef::SHADOW_REALM_BUFF).assert_true();
    s.advance(2.6.s());
    // TP completed (Dark Willow teleported far away) while Shadow Realm is STILL active!
    s.observe(d).pos.assert_outside(ARENA_WEST, fx(500));
    s.observe(d).has_effect(Ef::SHADOW_REALM_BUFF).assert_true();
}

#[test]
fn shadow_realm_lasts_its_whole_duration_after_the_fade() {
    // Dota 7029: `modifier_dark_willow_shadow_realm_fade_time` for 0.3 s, then the 5 s of
    // `modifier_dark_willow_shadow_realm_buff`: gone 5.3 s after the cast.
    let (mut s, [willow, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(20)
            .learn(Ab::SHADOW_REALM, 4),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.hero(willow).cast(Ab::SHADOW_REALM).until_cast();
    // Controls: there after the fade, gone half a second past its end.
    s.advance(450.ms());
    s.observe(willow)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_true();
    s.advance(4700.ms());
    s.observe(willow)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_true();
    s.observe(willow).phased.assert_true();
    s.advance(650.ms());
    s.observe(willow)
        .has_effect(Ef::SHADOW_REALM_BUFF)
        .assert_false();
}

#[test]
fn shadow_realm_remains_targetable_during_fade_delay() {
    // Live Dota 7029: Shadow Realm lays `modifier_dark_willow_shadow_realm_fade_time` for 0.3s
    // before entering `modifier_dark_willow_shadow_realm_buff`. During the 0.3s fade (+100ms),
    // Dark Willow is STILL targetable by enemy single-target spells (0.0s cast-point Lion Hex hits);
    // once the fade finishes (+500ms), Dark Willow is untargetable and enemy Hex cannot target her!
    let (mut s, [dw, lion]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .learn(Ab::SHADOW_REALM, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(6)
            .learn(Ab::HEX, 1),
    ])
    .passive()
    .build();

    // Control: after the 0.3s fade (+500ms), enemy Lion Hex cannot target Dark Willow!
    s.hero(dw).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(500.ms());
    s.hero(lion).try_cast_on(Ab::HEX, dw).allow_rejected();
    s.advance(100.ms());
    s.observe(dw).hexed.assert_false();

    // Wait for Shadow Realm to end & refresh both; now instant 0.0s Lion Hex at +100ms inside
    // the 0.3s fade lands and hexes Dark Willow on live Dota 7029!
    s.wait_effect_end(dw, Ef::SHADOW_REALM_BUFF);
    s.hero(dw).refresh_hero(true, true);
    s.hero(lion).refresh_hero(true, true);
    s.hero(dw).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(100.ms());
    s.hero(lion).try_cast_on(Ab::HEX, dw).allow_rejected();
    s.advance(100.ms());
    s.observe(dw).hexed.assert_true();
}

/// "Damage scales based on how long she remains under the effects of Shadow Realm": the ramp
/// starts once the 0.3 s fade has let her in, not at the cast.
#[test]
#[ignore = "pv3 RED: Shadow Realm's damage grows from the end of its fade (live 360 * time inside / 3 s; dotaoss counts from the cast, 0.3 s more)"]
fn shadow_realm_damage_ramps_from_the_end_of_the_fade() {
    let (mut s, [willow, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(10)
            .learn(Ab::SHADOW_REALM, 4),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(willow).cast(Ab::SHADOW_REALM).until_cast();
    s.wait_effect(willow, Ef::SHADOW_REALM_BUFF);
    let entered = s.game_time();
    s.advance(1.s());
    let mark = s.checkpoint();
    s.hero(willow).attack(foe).until_launched();
    let inside = s.game_time() - entered;
    s.hero(willow).hold();
    s.advance(800.ms());

    // 360 over 3 s, on 26.8% magic resistance; the reads are a tick apart at either end.
    let bonus = |held: Duration| (360.0 * held.as_secs_f64() / 3.0 * 0.732) as i32;
    let tick = 34.ms();
    s.observe_damage_since(mark, foe)
        .by(Ab::SHADOW_REALM)
        .assert_in(Interval::data(
            "360 * (time inside / 3 s) on Lion",
            bonus(inside - tick) - 1..=bonus(inside + tick) + 1,
        ));
}
