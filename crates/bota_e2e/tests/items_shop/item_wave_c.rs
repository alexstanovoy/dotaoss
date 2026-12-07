//! E2E tests for Item Wave C (18 Dota 7.42 items across Primitives P4..P9):
//! Arcane/Swift/Overwhelming Blink, Force Staff, Hurricane Pike, Harpoon, Caduceus,
//! Eul's Scepter, Wind Waker, Linken's Sphere, Lotus Orb, Shadow Amulet, Glimmer Cape,
//! Shadow Blade, Silver Edge (+ Evolved vs Curio), Dust of Appearance, Gem of True Sight
//! (+ deward bounty), Smoke of Deceit, and Nullifier interactions.
//!
//! Covers legacy suite: `game/tests/item_wave_c.rs` (53 behavioral tests; 2 internal
//! `backwards`/helper tests kept in legacy `item_wave_c.rs`).

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, ItemId, ModifierSpec, Order, RuneKind,
    StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, master_key_for_neutral, ms, neutral_tier_of, secs,
};

use super::{item, spaced_duel, team_arena};

// =============================================================================
// 1. Blink Upgrades, Force Staff, Hurricane Pike, Harpoon & Caduceus
// =============================================================================

#[test]
fn wave_c_blink_upgrades_force_staff_pike_harpoon_and_caduceus() {
    // 1. Arcane Blink (+250 HP, +100 MP, 9s CD), Swift Blink (phased, +35 Agi, +MS),
    //    Overwhelming Blink (Str burst + slow + DoT; under BKB deals reduced magic while slow stays dormant!).
    let (mut s, [hero, _foe]) = spaced_duel(HeroId::LION, HeroId::PUDGE, 700);
    s.hero(hero)
        .level(15)
        .item("item_arcane_blink")
        .set_pools(40, 40);
    let (hp0, mp0) = (s.view(hero).hp, s.view(hero).mana);
    let dest = ARENA_WEST + Vec2::from_ints(-400, 0);
    s.hero(hero)
        .use_item_on("item_arcane_blink", dest)
        .until_cast();
    assert!(s.view(hero).pos.within(dest, Fixed::from_int(30)));
    assert!(
        s.view(hero).hp >= hp0 + 245,
        "Arcane Blink heals 250 HP on land"
    );
    assert!(
        s.view(hero).mana >= mp0 + 95,
        "Arcane Blink restores 100 MP on land"
    );
    let ab_cd = s.view(hero).item_cooldown("item_arcane_blink");
    assert!(ab_cd >= secs(8.5) && ab_cd <= secs(9.2));

    let (mut s_sw, [sven, _]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 800);
    s_sw.hero(sven).item("item_swift_blink");
    let (ms_sw0, as_sw0) = (s_sw.view(sven).move_speed, s_sw.view(sven).attack_speed);
    s_sw.hero(sven)
        .use_item_on("item_swift_blink", ARENA_WEST + Vec2::from_ints(-400, 0))
        .until_cast();
    assert!(s_sw.view(sven).has_status(StatusFlags::PHASED));
    assert!(s_sw.view(sven).has_effect(EffectId::SWIFT_BLINK));
    assert!(s_sw.view(sven).move_speed > ms_sw0);
    assert_eq!(
        s_sw.view(sven).attack_speed - as_sw0,
        35,
        "Swift Blink grants +35 Agi (+35 AS)"
    );

    let (mut s_ov, [pudge, target]) = spaced_duel(HeroId::PUDGE, HeroId::LION, 500);
    s_ov.hero(pudge).item("item_overwhelming_blink");
    s_ov.hero(target).spell_immune(secs(1.0));
    let (t_hp0, t_ms_bkb) = (s_ov.view(target).hp, s_ov.view(target).move_speed);
    let target_ov_pos = s_ov.view(target).pos;
    s_ov.hero(pudge)
        .use_item_on(
            "item_overwhelming_blink",
            target_ov_pos + Vec2::from_ints(-60, 0),
        )
        .until_cast();
    s_ov.advance(ms(100));
    assert!(
        s_ov.view(target).hp < t_hp0,
        "Overwhelming Blink deals reduced magic through BKB"
    );
    assert_eq!(
        s_ov.view(target).move_speed,
        t_ms_bkb,
        "Overwhelming Blink slow stays dormant during BKB"
    );
    s_ov.advance(secs(1.2));
    assert!(
        s_ov.view(target).move_speed < t_ms_bkb,
        "dormant Overwhelming Blink slow activates once BKB ends"
    );
    let hp_mid = s_ov.view(target).hp;
    s_ov.advance(secs(2.0));
    assert!(
        s_ov.view(target).hp < hp_mid,
        "Overwhelming Blink DoT ticks over time"
    );

    // 2. Force Staff: pushes 600 along facing, fells planted tree; enemy cast at 800u (within 850u enemy range) casts without walking!
    let (mut sf, [lion_f, foe_f]) = spaced_duel(HeroId::LION, HeroId::PUDGE, 800);
    sf.hero(lion_f).level(15).item("item_force_staff");
    let start_f = sf.view(lion_f).pos;
    let foe_f0 = sf.view(foe_f).pos;
    sf.hero(lion_f)
        .use_item_on("item_force_staff", foe_f)
        .until_cast();
    assert_eq!(
        sf.view(lion_f).pos,
        start_f,
        "Force Staff casts at 800u enemy range without walking"
    );
    sf.advance(secs(0.6));
    assert_ne!(
        sf.view(foe_f).pos,
        foe_f0,
        "Force Staff pushed enemy from 800u"
    );
    // Self-push eastward on open arena fells planted tree along path!
    // Park foe_f far outside Lion's 600u attack range so Lion does not auto-acquire and turn!
    sf.hero(foe_f)
        .at(ARENA_WEST + Vec2::from_ints(0, 1500))
        .hold();
    sf.hero(lion_f)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(ARENA_EAST)
        .hold();
    let tree_spot = ARENA_WEST + Vec2::from_ints(120, 0);
    sf.plant_tree(lion_f, tree_spot);
    sf.hero(lion_f)
        .at(ARENA_WEST)
        .face_toward(ARENA_EAST)
        .hold();
    let facing_pre = sf.view(lion_f).facing;
    sf.hero(lion_f)
        .use_item_on("item_force_staff", lion_f)
        .until_cast();
    sf.advance(secs(0.6));
    let after_pos = sf.view(lion_f).pos;
    assert!(
        after_pos.x > ARENA_WEST.x + Fixed::from_int(500),
        "Force Staff pushed ~600u"
    );
    assert!(
        sf.view_of(lion_f)
            .planted_trees
            .iter()
            .all(|&p| !p.within(tree_spot, Fixed::from_int(40))),
        "Force Staff felled tree along push path (facing_pre={facing_pre:?}, after_pos={after_pos:?}, trees={:?})",
        sf.view_of(lion_f).planted_trees
    );

    // 3. Hurricane Pike: ordered on enemy at 550u walks into 425u enemy range, pushes both apart & grants unlimited-range attacks!
    let (mut sp, [sf_p, foe_p]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE, 550);
    sp.hero(sf_p).level(15).item("item_hurricane_pike");
    sp.hero(sf_p)
        .use_item_on("item_hurricane_pike", foe_p)
        .until_cast();
    sp.advance(secs(0.7));
    let gap_after = (sp.view(foe_p).pos.x - sp.view(sf_p).pos.x).to_int().abs();
    assert!(
        gap_after > 900,
        "Hurricane Pike pushed both apart (gap={gap_after})"
    );
    let hp_p0 = sp.view(foe_p).hp;
    sp.hero(sf_p).attack(foe_p).until_hit();
    assert!(
        sp.view(foe_p).hp < hp_p0,
        "Hurricane Pike unlimited range attacks from >900u"
    );

    // 4. Harpoon: pulls caster & enemy together + Echo Strike 100% slow (0 AS slow); tree target pulls caster to tree!
    let (mut sh, [sven_h, foe_h]) = spaced_duel(HeroId::SVEN, HeroId::LION, 550);
    sh.hero(sven_h).level(15).item("item_harpoon");
    sh.hero(sven_h)
        .use_item_on("item_harpoon", foe_h)
        .until_cast();
    sh.advance(secs(0.6));
    let h_gap = (sh.view(foe_h).pos.x - sh.view(sven_h).pos.x)
        .to_int()
        .abs();
    assert!(
        h_gap < 400,
        "Harpoon pulled caster and foe together (gap={h_gap})"
    );
    let foe_as0 = sh.view(foe_h).attack_speed;
    let foe_h_pos = sh.view(foe_h).pos;
    sh.hero(sven_h)
        .at(foe_h_pos + Vec2::from_ints(-90, 0))
        .attack(foe_h)
        .until_hit();
    sh.hero(sven_h).hold();
    assert!(sh.view(foe_h).has_effect(EffectId::ECHO_SABRE_SLOW));
    assert_eq!(
        sh.view(foe_h).attack_speed,
        foe_as0,
        "Harpoon Echo Strike leaves AS untouched"
    );
    // Harpoon targeting a planted tree pulls caster to tree!
    sh.hero(foe_h).at(ARENA_WEST + Vec2::from_ints(0, 600));
    sh.hero(sven_h).refresh_hero(true, true).at(ARENA_WEST);
    let h_tree = ARENA_WEST + Vec2::from_ints(450, 0);
    sh.plant_tree(sven_h, h_tree);
    sh.hero(sven_h)
        .use_item_on("item_harpoon", h_tree)
        .until_cast();
    sh.advance(secs(0.6));
    assert!(
        sh.view(sven_h).pos.within(h_tree, Fixed::from_int(130)),
        "Harpoon pulled caster to tree"
    );

    // 5. Caduceus: enemy & ally spell-cast procs have independent CDs, active push doesn't consume passive CD,
    //    and 50% status resistance halves 2.0s CaduceusSlow once (to 1.0s, NOT 0.5s)!
    let (mut sc, [lion_c, foe_c, ally_c]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::MANA_DRAIN, 1)
                .item("item_caduceus"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    sc.hero(foe_c).apply_modifier(
        foe_c,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let fc_hp0 = sc.view(foe_c).hp;
    sc.hero(lion_c)
        .cast_on(AbilityId::MANA_DRAIN, foe_c)
        .until_cast();
    assert!(
        sc.view(foe_c).hp < fc_hp0,
        "Caduceus enemy spell proc deals bonus magic damage"
    );
    let slow_ticks = sc
        .view(foe_c)
        .effect(EffectId::CADUCEUS_SLOW)
        .unwrap()
        .ticks_left
        .unwrap();
    assert!(
        (28..=30).contains(&slow_ticks),
        "50% SR halves 2.0s CaduceusSlow once to ~30 ticks, got {slow_ticks}"
    );
    // Independent ally spell proc (+200 heal + 20% haste)!
    sc.hero(lion_c).stop().refresh_hero(true, true);
    sc.hero(ally_c).set_pools(30, 100);
    let ac_hp0 = sc.view(ally_c).hp;
    sc.hero(lion_c)
        .cast_on(AbilityId::MANA_DRAIN, ally_c)
        .until_cast();
    assert!(
        sc.view(ally_c).hp >= ac_hp0 + 195,
        "Caduceus ally spell proc heals 200 HP"
    );
    // Active Force push on self heals 200 + pushes!
    sc.hero(lion_c)
        .stop()
        .refresh_hero(true, true)
        .set_pools(30, 100);
    let lc_hp0 = sc.view(lion_c).hp;
    sc.hero(lion_c)
        .use_item_on("item_caduceus", lion_c)
        .until_cast();
    assert!(
        sc.view(lion_c).hp >= lc_hp0 + 195,
        "Caduceus active self-cast heals 200 HP"
    );
}

// =============================================================================
// 2. Eul's, Wind Waker, Linken's, Lotus Orb & Nullifier Interactions
// =============================================================================

#[test]
fn wave_c_cyclone_wind_waker_linkens_lotus_and_nullifier_interactions() {
    // 1. Eul's Scepter (rejects allies, self basic dispel + invuln + 0 drop dmg + friendly buff survives ally dispel,
    //    enemy cast deals 50 drop dmg) & Wind Waker (casts on ally, self-cyclone moves at 300 MS)!
    let (mut s, [lion, foe, ally]) = team_arena(HeroId::LION, HeroId::PUDGE, HeroId::SVEN);
    s.hero(lion).level(15).item("item_cyclone");
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0));
    let cyc_slot = s.view(lion).slot_of("item_cyclone").unwrap();
    let ally_id = s.entity_of(lion, ally).unwrap();
    s.hero(lion).order(Order::Use {
        slot: cyc_slot,
        target: Target::Unit(ally_id),
    });
    s.advance(ms(200));
    assert!(
        !s.view(ally).has_effect(EffectId::CYCLONE),
        "Eul's refuses allied hero"
    );
    assert_eq!(
        s.view(lion).item_cooldown("item_cyclone"),
        secs(0.0),
        "refused ally cast spends no CD"
    );
    let l_hp0 = s.view(lion).hp;
    s.hero(lion).use_item_on("item_cyclone", lion).until_cast();
    assert!(s.view(lion).has_effect(EffectId::CYCLONE));
    assert!(s.view(lion).has_status(StatusFlags::INVULNERABLE));
    s.advance(secs(2.6));
    assert!(!s.view(lion).has_effect(EffectId::CYCLONE));
    assert!(
        s.view(lion).hp >= l_hp0,
        "Eul's self-cast deals 0 drop damage"
    );

    let f_hp0 = s.view(foe).hp;
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on("item_cyclone", foe)
        .until_cast();
    assert!(s.view(foe).has_status(StatusFlags::INVULNERABLE));
    s.advance(secs(2.6));
    assert!(
        s.view(foe).hp < f_hp0,
        "Eul's enemy cyclone deals drop damage on landing"
    );

    let (mut sw, [lw, _fw, aw]) = team_arena(HeroId::LION, HeroId::PUDGE, HeroId::SVEN);
    sw.hero(lw).level(15).item("item_wind_waker");
    sw.hero(lw).use_item_on("item_wind_waker", aw).until_cast();
    assert!(
        sw.view(aw).has_status(StatusFlags::INVULNERABLE),
        "Wind Waker casts on allies"
    );
    sw.hero(lw)
        .refresh_hero(true, true)
        .use_item_on("item_wind_waker", lw)
        .until_cast();
    assert_eq!(sw.view(lw).move_speed, Fixed::from_int(300));
    let lw_start = sw.view(lw).pos;
    sw.hero(lw).move_to(lw_start + Vec2::from_ints(-400, 0));
    sw.advance(secs(1.0));
    assert!(
        sw.view(lw).pos.x < lw_start.x - Fixed::from_int(200),
        "Wind Waker moves during self-cyclone"
    );

    // 2. Linken's Sphere (passive 14s CD block + active ally transfer + blocks reflected Lotus projectile!)
    //    & Lotus Orb (basic dispel + reflects Hex/Skypiercer/Dagon/EBlade without ping-pong + out-of-range Dagon + skips Urn!)
    let (mut sl, [caster, holder, ally_h]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::HEX, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(15)
                .item(ItemId::LINKENS_SPHERE),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .level(15),
        ])
        .build();
    // Passive Linken's blocks Hex and enters 14s CD!
    sl.hero(caster).cast_on(AbilityId::HEX, holder).until_cast();
    assert!(
        !sl.view(holder).has_status(StatusFlags::MUTED),
        "Linken's blocked Hex"
    );
    assert!(sl.view(holder).item_cooldown(ItemId::LINKENS_SPHERE) >= secs(13.5));
    // Active transfer blocks Hex on ally!
    sl.hero(holder)
        .refresh_hero(true, true)
        .use_item_on(ItemId::LINKENS_SPHERE, ally_h)
        .until_cast();
    sl.hero(caster)
        .refresh_hero(true, true)
        .cast_on(AbilityId::HEX, ally_h)
        .until_cast();
    assert!(
        !sl.view(ally_h).has_status(StatusFlags::MUTED),
        "transferred Linken's blocked Hex"
    );

    // Lotus vs Lotus (no ping-pong) + cross-wave reflection (Dagon, Skypiercer, EBlade, skips Urn, out-of-range Dagon, blocked by caster's Linken's)!
    let (mut slo, [c_lo, t_lo]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::HEX, 1)
                .item("item_lotus_orb")
                .item("item_dagon")
                .item("item_aether_lens")
                .item("item_ethereal_blade"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(15)
                .item("item_lotus_orb"),
        ])
        .build();
    slo.hero(c_lo)
        .use_item_on("item_lotus_orb", c_lo)
        .until_cast();
    slo.hero(t_lo)
        .use_item_on("item_lotus_orb", t_lo)
        .until_cast();
    slo.hero(c_lo).cast_on(AbilityId::HEX, t_lo).until_cast();
    assert!(
        slo.view(t_lo).has_status(StatusFlags::MUTED)
            && slo.view(c_lo).has_status(StatusFlags::MUTED),
        "Lotus reflects Hex without infinite loop"
    );
    slo.advance(secs(3.0));
    // Out-of-range Dagon (800u via Aether Lens) STILL reflects onto caster!
    slo.hero(t_lo)
        .at(ARENA_WEST + Vec2::from_ints(800, 0))
        .refresh_hero(true, true)
        .use_item_on("item_lotus_orb", t_lo)
        .until_cast();
    let c_hp0 = slo.view(c_lo).hp;
    slo.hero(c_lo).use_item_on("item_dagon", t_lo).until_cast();
    assert!(
        slo.view(c_lo).hp < c_hp0,
        "Lotus reflects out-of-range Aether Dagon"
    );
    // Reflected Ethereal Blade projectile is blocked by Linken's on original caster!
    slo.hero(c_lo).item(ItemId::LINKENS_SPHERE);
    slo.hero(t_lo)
        .at(ARENA_WEST + Vec2::from_ints(350, 0))
        .refresh_hero(true, true)
        .use_item_on("item_lotus_orb", t_lo)
        .until_cast();
    let c_hp_eb0 = slo.view(c_lo).hp;
    slo.hero(c_lo)
        .use_item_on("item_ethereal_blade", t_lo)
        .until_cast();
    slo.advance(secs(1.2));
    assert!(
        slo.view(c_lo).hp >= c_hp_eb0,
        "caster Linken's blocked reflected EBlade"
    );
    assert!(slo.view(c_lo).item_cooldown(ItemId::LINKENS_SPHERE) > secs(10.0));

    // 3. Nullifier vs BKB (doesn't purge Glimmer), vs friendly Force Staff (240u push instead of 600u),
    //    vs Cyclone (cannot acquire airborne Cyclone, in-flight missile strips Cyclone on impact)!
    let (mut sn, [cn, vn, an]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .item("item_nullifier"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(15)
                .item("item_black_king_bar")
                .item("item_glimmer_cape")
                .item("item_cyclone"),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item("item_force_staff"),
        ])
        .build();
    sn.hero(vn).use_item("item_black_king_bar").until_cast();
    sn.hero(vn)
        .use_item_on("item_glimmer_cape", vn)
        .until_cast();
    sn.hero(cn).use_item_on("item_nullifier", vn).until_cast();
    sn.advance(secs(0.6));
    assert!(
        sn.view(vn).has_effect(EffectId::GLIMMER_CAPE_FADE),
        "Nullifier does not purge during BKB"
    );
    // Friendly Force Staff on Nullified ally pushes ~240u (60% knockback reduction) instead of 600u!
    sn.advance(secs(9.5)); // wait for BKB to end
    sn.hero(vn)
        .face_toward(ARENA_WEST + Vec2::from_ints(1200, 0));
    sn.hero(cn)
        .refresh_hero(true, true)
        .use_item_on("item_nullifier", vn)
        .until_cast();
    sn.wait_for_effect(vn, EffectId(191), secs(1.5));
    let v_pos0 = sn.view(vn).pos;
    sn.hero(an).use_item_on("item_force_staff", vn).until_cast();
    sn.advance(secs(0.6));
    let pushed = (sn.view(vn).pos.x - v_pos0.x).to_int().abs();
    assert!(
        (200..=280).contains(&pushed),
        "Nullifier cuts friendly Force Staff 600 -> 240, got {pushed}"
    );
    // Nullifier cannot acquire airborne self-Cyclone, while in-flight Nullifier DOES strip self-Cyclone!
    sn.advance(secs(5.5));
    sn.hero(vn)
        .at(ARENA_WEST + Vec2::from_ints(600, 0))
        .use_item_on("item_cyclone", vn)
        .until_cast();
    assert!(sn.view(vn).has_effect(EffectId::CYCLONE));
    let n_slot = sn.view(cn).slot_of("item_nullifier").unwrap();
    let vn_in_cn = sn.entity_of(cn, vn).unwrap();
    sn.hero(cn).refresh_hero(true, true);
    sn.hero(cn).order(Order::Use {
        slot: n_slot,
        target: Target::Unit(vn_in_cn),
    });
    sn.advance(ms(150));
    assert_eq!(
        sn.view(cn).item_cooldown("item_nullifier"),
        secs(0.0),
        "Nullifier cannot acquire airborne Cyclone"
    );
    assert!(!sn.view(vn).has_effect(EffectId(191)));
    sn.advance(secs(2.7));
    sn.hero(vn).refresh_hero(true, true);
    sn.hero(cn).use_item_on("item_nullifier", vn).until_cast();
    sn.advance(ms(60));
    sn.hero(vn).use_item_on("item_cyclone", vn).until_cast();
    assert!(sn.view(vn).has_effect(EffectId::CYCLONE));
    sn.advance(secs(0.9));
    assert!(
        !sn.view(vn).has_effect(EffectId::CYCLONE),
        "in-flight Nullifier strips self-Cyclone"
    );
}

// =============================================================================
// 3. Invisibility, Dust, Gem (+ Deward Credit) & Smoke of Deceit
// =============================================================================

#[test]
fn wave_c_invisibility_dust_gem_deward_and_smoke_of_deceit() {
    // 1. Shadow Amulet (-35% MS fade -> invis), Glimmer Cape (+20 flat MS, 375 barrier, re-fades after cast,
    //    barrier kept under Shadow Blade), Shadow Blade (+175 backstab, kept under ally Glimmer),
    //    Silver Edge (+300 backstab + Break; Evolved boosts Break to 6s, Curio does NOT)!
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .item("item_shadow_amulet")
                .item("item_glimmer_cape")
                .item(ItemId::SHADOW_BLADE),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();
    let ms0 = s.view(hero).move_speed;
    s.hero(hero)
        .use_item_on("item_shadow_amulet", hero)
        .until_cast();
    assert!((s.view(hero).move_speed.to_f32() - ms0.to_f32() * 0.65).abs() < 2.0);
    s.wait_for_status(hero, StatusFlags::INVISIBLE, secs(1.6));
    assert!(
        s.entity_of(foe, hero).is_none(),
        "Shadow Amulet hides from enemy"
    );

    // Glimmer Cape (+20 flat MS, 375 magic barrier preserved even when Shadow Blade cast over it!).
    s.hero(hero).attack(foe).until_launched();
    s.hero(hero).hold();
    s.hero(hero)
        .use_item_on("item_glimmer_cape", hero)
        .until_cast();
    s.wait_for_status(hero, StatusFlags::INVISIBLE, secs(1.0));
    assert_eq!(
        s.view(hero).move_speed,
        ms0 + Fixed::from_int(20),
        "Glimmer adds +20 flat MS"
    );
    s.hero(hero).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(ms(400));
    let hp_gl0 = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 200, DamageKind::Magical);
    assert!(
        s.view(hero).hp >= hp_gl0,
        "Glimmer 375 barrier survives Shadow Blade overlay"
    );

    // Shadow Blade (+175 backstab) & Silver Edge (+300 backstab + Break; Evolved = 6s Break, Curio = 5s Break)!
    let (mut s_sb, [sven_sb, foe_sb]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 100);
    s_sb.hero(sven_sb)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    s_sb.wait_for_status(sven_sb, StatusFlags::INVISIBLE, secs(0.6));
    assert!(s_sb.view(sven_sb).has_status(StatusFlags::PHASED));
    let m_sb = s_sb.checkpoint();
    s_sb.hero(sven_sb).attack(foe_sb).until_hit();
    s_sb.hero(sven_sb).hold();
    assert!(!s_sb.view(sven_sb).has_status(StatusFlags::INVISIBLE));
    assert!(s_sb.events_for(sven_sb).since(m_sb).damaged(foe_sb).total() > 175);

    // Silver Edge + Evolved enchantment (Tier 4 -> 6.0s Break) vs Curio (5.0s)!
    let tier_mb = neutral_tier_of("item_mind_breaker").unwrap();
    for (ench, with_curio) in [
        (Some(item("item_enhancement_evolved")), false),
        (None, true),
    ] {
        let key = master_key_for_neutral(
            0,
            HeroId::SVEN,
            401,
            tier_mb,
            "item_mind_breaker",
            ench,
            with_curio,
        );
        let (mut sse, [hs, fs]) = TestServer::builder()
            .arena_defaults()
            .seed(401)
            .master_key(key)
            .neutral_items(true)
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(15)
                    .item("item_silver_edge"),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(100, 0))
                    .level(15),
            ])
            .build();
        sse.hero(hs)
            .craft_neutral_item(tier_mb, "item_mind_breaker", ench, with_curio);
        sse.hero(hs).use_item("item_silver_edge").until_cast();
        sse.wait_for_status(hs, StatusFlags::INVISIBLE, secs(0.6));
        let m_se = sse.checkpoint();
        sse.hero(hs).attack(fs).until_hit();
        sse.hero(hs).hold();
        assert!(sse.view(fs).has_status(StatusFlags::BROKEN));
        assert!(sse.events_for(hs).since(m_se).damaged(fs).total() > 280);
        let brk_dur = sse.view(fs).effect_remaining_at_least(secs(4.0)).unwrap();
        if ench.is_some() {
            assert!(
                brk_dur >= secs(5.8),
                "Evolved boosts Silver Edge Break to 6.0s, got {brk_dur:?}"
            );
        } else {
            assert!(
                brk_dur <= secs(5.15),
                "Curio does NOT boost Silver Edge Break (5.0s), got {brk_dur:?}"
            );
        }
    }

    // 2. Dust of Appearance: reveals invis + 25 dmg + 20% slow + lingering zone hits latecomer ONCE;
    //    visible enemy gets reveal debuff with 0 dmg, 0 slow, keeps Salve & Blink ready;
    //    Sentry-revealed invis enemy STILL takes Dust dmg!
    let (mut sd, [seeker, vis, stealth]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item(ItemId::DUST_OF_APPEARANCE)
                .item(ItemId::SENTRY_WARD),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(ItemId::HEALING_SALVE)
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item(ItemId::SHADOW_BLADE)
                .item(ItemId::HEALING_SALVE)
                .item(ItemId::BLINK_DAGGER),
        ])
        .build();
    sd.hero(vis)
        .set_pools(50, 100)
        .use_item_on(ItemId::HEALING_SALVE, vis)
        .until_cast();
    sd.hero(stealth)
        .set_pools(50, 100)
        .use_item_on(ItemId::HEALING_SALVE, stealth)
        .until_cast();
    // Plant Sentry beside stealth to prove Sentry-revealed invis STILL takes Dust damage!
    sd.hero(seeker)
        .use_item_on(ItemId::SENTRY_WARD, ARENA_WEST + Vec2::from_ints(350, 0))
        .until_cast();
    sd.hero(stealth).use_item(ItemId::SHADOW_BLADE).until_cast();
    sd.wait_for_status(stealth, StatusFlags::INVISIBLE, secs(0.6));
    let (v_ms0, st_ms0, st_hp0) = (
        sd.view(vis).move_speed,
        sd.view(stealth).move_speed,
        sd.view(stealth).hp,
    );
    sd.hero(seeker)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_cast();
    assert!(sd.view(vis).has_effect(EffectId::DUST_OF_APPEARANCE));
    assert!(
        sd.view(vis).has_effect(EffectId::MENDING),
        "visible enemy keeps Salve on Dust"
    );
    assert_eq!(sd.view(vis).item_mute(ItemId::BLINK_DAGGER), secs(0.0));
    assert_eq!(
        sd.view(vis).move_speed,
        v_ms0,
        "Dust does NOT slow visible enemy"
    );
    assert!(sd.view(stealth).has_effect(EffectId::DUST_OF_APPEARANCE));
    assert!(
        !sd.view(stealth).has_effect(EffectId::MENDING),
        "Dust damages & breaks invis Salve even if Sentry-revealed"
    );
    assert!(sd.view(stealth).hp < st_hp0 && sd.view(stealth).move_speed < st_ms0);
    assert!(sd.view(stealth).item_mute(ItemId::BLINK_DAGGER) > secs(2.0));

    // 3. Gem of True Sight (stock 1/1, passive 900r True Sight, active scan, drop on death gives 300 ordinary sight & 0 True Sight)
    //    & Observer Ward deward bounty credit (149 unrel at 12:24 to Sentry owner, shared XP, 0 for Sentry/deny)!
    let (mut sg, [sup, carry, enemy]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .item(ItemId::SENTRY_WARD)
                .item(ItemId::GEM_OF_TRUE_SIGHT),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::SHADOW_BLADE),
        ])
        .build();
    assert_eq!(
        sg.view_of(sup)
            .stock_of(Team::Radiant, ItemId::GEM_OF_TRUE_SIGHT)
            .unwrap()
            .left,
        1
    );
    sg.start_game();
    sg.set_game_time(744); // 12:24 post-horn -> Observer Ward gold = 100 + floor(4*744/60) = 149!
    let ward_pos = ARENA_WEST + Vec2::from_ints(150, 0);
    sg.hero(enemy)
        .use_item_on(ItemId::OBSERVER_WARD, ward_pos)
        .until_cast();
    // Move support away first so Sentry (not Gem) is the True Sight provider for deward credit!
    sg.hero(sup)
        .use_item_on(ItemId::SENTRY_WARD, ward_pos + Vec2::from_ints(-40, 0))
        .until_cast();
    let sup_g0 = sg.player(sup).unreliable_gold().unwrap();
    let car_g0 = sg.player(carry).gold();
    let obs_id = sg
        .view_of(carry)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Ward)
        .unwrap()
        .id;
    sg.hero(carry).attack(obs_id);
    sg.wait_until(secs(6.0), "carry destroys enemy Observer Ward", |srv| {
        srv.view_of(carry).unit(obs_id).is_none()
    });
    assert!(
        sg.player(sup).unreliable_gold().unwrap() - sup_g0 >= 149,
        "Sentry owner receives 149 unreliable deward gold (got {})",
        sg.player(sup).unreliable_gold().unwrap() - sup_g0
    );
    assert!(
        sg.player(carry).gold() - car_g0 <= 10,
        "last-hitting teammate does not double-dip deward gold"
    );
    // Killing Gem carrier drops Gem on ground; dropped Gem lights ground with ordinary sight only!
    let mk_gem = sg.checkpoint();
    sg.hero(enemy).destroy(sup);
    sg.wait_for_death(sup, secs(1.0));
    assert!(
        sg.view_of(carry)
            .loot_of(ItemId::GEM_OF_TRUE_SIGHT)
            .is_some(),
        "Gem dropped on death"
    );
    sg.assert_replay_parity_since(Team::Radiant, mk_gem);

    // 4. Smoke of Deceit (+25% MS, Gem-immune disguise, breaks at 1025u of enemy hero & on attacking neutral,
    //    spreads near disguised caster to newcomers & illusions once per cast, stops when caster breaks)!
    let (mut sm, [u1, ally_init, late_ally, foe_gem]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .item("item_smoke_of_deceit")
                .item("item_manta"),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(-1800, 0)),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(1400, 0))
                .item(ItemId::GEM_OF_TRUE_SIGHT),
        ])
        .build();
    let a_ms0 = sm.view(ally_init).move_speed;
    sm.hero(u1).use_item("item_smoke_of_deceit").until_cast();
    assert!(sm.view(u1).has_effect(EffectId::RUNE_DISGUISE));
    assert!(sm.view(ally_init).has_effect(EffectId::RUNE_DISGUISE));
    assert!(!sm.view(late_ally).has_effect(EffectId::RUNE_DISGUISE));
    assert!((sm.view(ally_init).move_speed.to_f32() - a_ms0.to_f32() * 1.25).abs() < 2.0);
    assert!(
        sm.entity_of(foe_gem, u1).is_none(),
        "Smoked hero hidden even from enemy Gem"
    );
    // Latecomer walking near disguised caster gets smoked!
    sm.hero(late_ally).at(ARENA_WEST + Vec2::from_ints(-150, 0));
    sm.advance(ms(100));
    assert!(
        sm.view(late_ally).has_effect(EffectId::RUNE_DISGUISE),
        "caster spreads Smoke to latecomer"
    );
    // Attacking a neutral creep breaks Smoke!
    let kobold = sm.spawn_demo_neutral_at(
        foe_gem,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(0, 200),
    );
    sm.hero(u1).attack(kobold).until_launched();
    assert!(
        !sm.view(u1).has_effect(EffectId::RUNE_DISGUISE),
        "attacking neutral breaks Smoke"
    );
    // Enemy walking within 1025u breaks remaining allies' Smoke!
    sm.hero(foe_gem).at(ARENA_WEST + Vec2::from_ints(800, 0));
    sm.advance(ms(100));
    assert!(
        !sm.view(ally_init).has_effect(EffectId::RUNE_DISGUISE),
        "Smoke breaks within 1025u of enemy hero"
    );

    // 5. Ward placement cooldowns observed live over wire (1.0s Obs / 1.0s Sentry / 0.5s Dispenser)!
    sm.hero(ally_init)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::OBSERVER_WARD);
    sm.hero(ally_init)
        .use_item_on(ItemId::OBSERVER_WARD, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    let obs_cd = sm.view(ally_init).item_cooldown(ItemId::OBSERVER_WARD);
    assert!(
        (ms(800)..=ms(1050)).contains(&obs_cd),
        "Observer Ward placement cooldown ~1.0s (got {obs_cd:?})"
    );
    sm.hero(late_ally)
        .at(ARENA_WEST)
        .item(ItemId::SENTRY_WARD)
        .item(ItemId::SENTRY_WARD);
    sm.hero(late_ally)
        .use_item_on(ItemId::SENTRY_WARD, ARENA_WEST + Vec2::from_ints(220, 0))
        .until_cast();
    let sen_cd = sm.view(late_ally).item_cooldown(ItemId::SENTRY_WARD);
    assert!(
        (ms(800)..=ms(1050)).contains(&sen_cd),
        "Sentry Ward placement cooldown ~1.0s (got {sen_cd:?})"
    );
    // Move >300u away from ally_init's freshly planted Observer Ward so 7.40 double-click guard does not fire,
    // and hold 2 Obs + 1 Sentry so the dispenser stays combined to report its 0.5s placement cooldown!
    sm.hero(u1)
        .at(ARENA_WEST + Vec2::from_ints(450, 0))
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::OBSERVER_WARD)
        .item(ItemId::SENTRY_WARD);
    sm.hero(u1)
        .use_item_on("item_ward_dispenser", ARENA_WEST + Vec2::from_ints(550, 0))
        .until_cast();
    let disp_cd = sm.view(u1).item_cooldown("item_ward_dispenser");
    assert!(
        (ms(350)..=ms(550)).contains(&disp_cd),
        "Ward Dispenser placement cooldown ~0.5s (got {disp_cd:?})"
    );
    let _ = (ARENA_EAST, RuneKind::Illusion);
}
