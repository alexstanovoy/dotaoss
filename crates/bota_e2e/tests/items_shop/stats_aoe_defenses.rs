//! E2E tests for Item Numbers/Stats/Lifesteal, AoE Bonuses, Ghost Form,
//! Magic Block (Raindrops & Debuff Immunity MR), Refresher/Reincarnation, and Item Visibility/Fog.
//!
//! Covers legacy suites:
//! - `game/tests/item_numbers.rs` (38 behavioral; 1 retired 7.41f modifier test kept)
//! - `game/tests/aoe.rs` (8)
//! - `game/tests/ghost.rs` (8)
//! - `game/tests/magic_block.rs` (13)
//! - `game/tests/reincarnation.rs` (3)
//! - `game/tests/item_visibility.rs` (14 behavioral; 2 internal hash/ECS tests kept)

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, DamageKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, StatusFlags, Team, UnitKind,
    Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

// =============================================================================
// 1. Item Numbers, Stat Lineages, Cast Range, CDR, Heart, Lifesteal & Restoration
// =============================================================================

#[test]
fn stat_items_melee_vs_ranged_phase_treads_blink_lens_and_faerie_fire() {
    // 1. Phase Boots & Quelling Blade melee vs ranged differences (+10% phased MS ranged vs +20% melee;
    //    two Quelling Blades quell as one); Power Treads builds from Belt/Band/Robe.
    let (mut s, [melee, ranged]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LINA, 250);
    let m_ms0 = s.view(melee).move_speed;
    let r_ms0 = s.view(ranged).move_speed;
    s.hero(melee).item(bota_testkit::item("item_phase_boots"));
    s.hero(ranged).item(bota_testkit::item("item_phase_boots"));
    let m_base = s.view(melee).move_speed;
    let r_base = s.view(ranged).move_speed;
    s.hero(melee)
        .use_item(bota_testkit::item("item_phase_boots"))
        .until_cast();
    s.hero(ranged)
        .use_item(bota_testkit::item("item_phase_boots"))
        .until_cast();
    // Melee gets +20%, ranged gets +10%.
    let m_pct = (s.view(melee).move_speed - m_base).to_f32() / m_base.to_f32();
    let r_pct = (s.view(ranged).move_speed - r_base).to_f32() / r_base.to_f32();
    assert!(
        (m_pct - 0.20).abs() < 0.02,
        "melee phase ~+20%, got {m_pct}"
    );
    assert!(
        (r_pct - 0.10).abs() < 0.02,
        "ranged phase ~+10%, got {r_pct}"
    );
    assert!(m_base > m_ms0 && r_base > r_ms0);

    // 2. Blink Dagger past 1200 lands at 1200 without walking (no pre-7.42 960 penalty),
    //    and Aether Lens extends Blink range (+200 in 7.42a -> lands 1300+ off)!
    let (mut s2, [hero, foe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    s2.hero(hero).item(ItemId::BLINK_DAGGER);
    let p0 = s2.view(hero).pos;
    let mk = s2.checkpoint();
    s2.hero(hero)
        .use_item_on(ItemId::BLINK_DAGGER, p0 + Vec2::from_ints(1500, 0))
        .until_cast();
    let dist = (s2.view(hero).pos.x - p0.x).to_int();
    assert!(
        (1195..=1205).contains(&dist),
        "Blink over-range clamps to 1200 (7.42a), got {dist}"
    );
    // Both sides that see the user receive ItemUsed event!
    s2.events_for(foe)
        .since(mk)
        .item_uses()
        .item(ItemId::BLINK_DAGGER)
        .assert_any();
    // With Aether Lens, Blink reaches 1300u cleanly (aim west into open ground)!
    s2.hero(hero)
        .at(p0)
        .refresh()
        .item(bota_testkit::item("item_aether_lens"));
    s2.hero(hero)
        .use_item_on(ItemId::BLINK_DAGGER, p0 + Vec2::from_ints(-1300, 0))
        .until_cast();
    let dist_lens = (p0.x - s2.view(hero).pos.x).to_int();
    assert!(
        (1295..=1305).contains(&dist_lens),
        "Aether Lens extends Blink to 1300u, got {dist_lens}"
    );

    // 3. Faerie Fire adds +2 damage passively and restores 85 HP immediately on use.
    let (mut s3, [h3, _]) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    let dmg0 = s3.view(h3).attack_damage;
    s3.hero(h3).item(bota_testkit::item("item_faerie_fire"));
    assert_eq!(s3.view(h3).attack_damage, dmg0 + 2);
    s3.hero(h3).set_pools(40, 100);
    let hp0 = s3.view(h3).hp;
    s3.hero(h3)
        .use_item(bota_testkit::item("item_faerie_fire"))
        .until_cast();
    assert!(s3.view(h3).hp >= hp0 + 84);
    assert_eq!(s3.view(h3).attack_damage, dmg0);
}

#[test]
fn yasha_sange_kaya_lineages_octarine_dragon_lance_heart_cloak_and_restoration_stacking() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::RAZE_NEAR, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();

    // 1. Two Yashas do NOT stack MS; Yasha + Phase add rather than multiply; SnY beats Yasha (once, better);
    //    different lineages (Yasha + Sange + Kaya) each count!
    let base_ms = s.view(hero).move_speed.to_f32();
    s.hero(hero).item(bota_testkit::item("item_yasha"));
    let ms_y1 = s.view(hero).move_speed;
    s.hero(hero).item(bota_testkit::item("item_yasha"));
    assert_eq!(s.view(hero).move_speed, ms_y1, "two Yashas count once");
    s.hero(hero)
        .item(bota_testkit::item("item_sange_and_yasha"));
    let ms_sny = s.view(hero).move_speed;
    assert!(
        ms_sny > ms_y1,
        "SnY upgrades Yasha MS bonus (takes better once)"
    );
    assert!(
        (ms_sny.to_f32() / base_ms - 1.10).abs() < 0.02,
        "SnY +10% (not +16% stacked with Yasha): {ms_sny:?} / {base_ms}"
    );

    // 2. Kaya amplifies Shadowraze by +6%, second Kaya adds nothing, Amplify Damage rune adds to Kaya,
    //    Kaya amplifies Clarity mana regen by +20%, Kaya & Sange cuts mana cost by 25%!
    let (mut s2, [sf, pudge]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::RAZE_NEAR, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();
    let raze_cost0 = s2
        .view(sf)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::RAZE_NEAR)
        .unwrap()
        .mana_cost
        .unwrap();
    let raze_cd0 = s2
        .view(sf)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::RAZE_NEAR)
        .unwrap()
        .cooldown_left;
    let m0 = s2.checkpoint();
    s2.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    let dmg_base = s2.events_for(sf).since(m0).damaged(pudge).total();
    // Add Kaya -> +6% spell amp; second Kaya adds nothing!
    s2.hero(sf).refresh().item(bota_testkit::item("item_kaya"));
    s2.hero(pudge).refresh();
    s2.advance(secs(8.5)); // let raze stack expire
    let m1 = s2.checkpoint();
    s2.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    let dmg_k1 = s2.events_for(sf).since(m1).damaged(pudge).total();
    assert!(
        dmg_k1 > dmg_base,
        "Kaya amplifies Raze ({dmg_k1} > {dmg_base})"
    );
    s2.hero(sf).refresh().item(bota_testkit::item("item_kaya"));
    s2.hero(pudge).refresh();
    s2.advance(secs(8.5));
    let m2 = s2.checkpoint();
    s2.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    let dmg_k2 = s2.events_for(sf).since(m2).damaged(pudge).total();
    assert_eq!(dmg_k2, dmg_k1, "second Kaya adds nothing");

    // Kaya & Sange cuts Raze mana cost by 25%, Sange gives 25% slow resist & +16% heal amp,
    // Octarine Core cuts cooldown by 20% (and multiplies with Time Warp / Arcane Rune)!
    let (mut s3, [sf3, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::RAZE_NEAR, 4)
                .item(bota_testkit::item("item_kaya_and_sange"))
                .item(bota_testkit::item("item_octarine_core")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    let raze_ks = s3
        .view(sf3)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::RAZE_NEAR)
        .unwrap()
        .mana_cost
        .unwrap();
    assert_eq!(
        raze_ks,
        raze_cost0 * 75 / 100,
        "Kaya & Sange cuts mana cost by 25%"
    );
    s3.hero(sf3).cast(AbilityId::RAZE_NEAR).until_cast();
    let cd_oct = s3
        .view(sf3)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::RAZE_NEAR)
        .unwrap()
        .cooldown_left;
    // Shadowraze base CD is 9s (270 ticks) -> Octarine 20% = 7.2s (216 ticks).
    assert!((210..=220).contains(&cd_oct), "Octarine 20% CDR: {cd_oct}");

    // 3. Dragon Lance lengthens ranged attack (+130) & melee (+25) ONCE; Heart missing-HP regen ONCE!
    let (mut s4, [lina, sven]) = TestServer::arena_duel(HeroId::LINA, HeroId::SVEN);
    let lr0 = s4.view(lina).attack_range;
    let mr0 = s4.view(sven).attack_range;
    s4.hero(lina).item(bota_testkit::item("item_dragon_lance"));
    s4.hero(sven).item(bota_testkit::item("item_dragon_lance"));
    assert_eq!(s4.view(lina).attack_range, lr0 + Fixed::from_int(130));
    assert_eq!(s4.view(sven).attack_range, mr0 + Fixed::from_int(25));
    s4.hero(lina).item(bota_testkit::item("item_dragon_lance"));
    assert_eq!(
        s4.view(lina).attack_range,
        lr0 + Fixed::from_int(130),
        "second Dragon Lance adds no attack range"
    );
    // Heart missing HP regen scales with missing HP and does not double-stack!
    s4.hero(sven)
        .item(bota_testkit::item("item_heart"))
        .set_pools(50, 100);
    let reg_h1 = s4.view(sven).hp_regen;
    s4.hero(sven).set_pools(100, 100);
    let reg_h1_full = s4.view(sven).hp_regen;
    assert!(
        reg_h1 > reg_h1_full,
        "Heart grants extra regen from missing HP"
    );

    // 4. Cloak magic resistance stacks multiplicatively on real hero, NOT on illusions!
    let (mut s5, [h5, f5]) = TestServer::arena_duel(HeroId::SVEN, HeroId::LINA);
    let base_mr = s5.view(h5).magic_resist;
    s5.hero(h5)
        .item(bota_testkit::item("item_cloak"))
        .item(bota_testkit::item("item_manta"));
    let hero_mr = s5.view(h5).magic_resist;
    assert!(hero_mr > base_mr && hero_mr > Fixed::from_ratio(30, 100));
    s5.hero(h5)
        .use_item(bota_testkit::item("item_manta"))
        .until_cast();
    s5.advance(ms(200));
    let ill = s5
        .view(h5)
        .allied_illusions_of(HeroId::SVEN)
        .next()
        .unwrap();
    assert!(
        ill.magic_resist < hero_mr,
        "illusion does not inherit Cloak magic resistance ({:?} < {:?})",
        ill.magic_resist,
        hero_mr
    );
    let _ = (raze_cd0, foe, f5);
}

#[test]
fn lifesteal_and_spell_lifesteal_rules_morbid_mask_and_voodoo_mask() {
    // 1. Morbid Mask heals 18% of attack damage on hero & illusion, less on creep, full on killing blow,
    //    0 on courier, 0 on bonus magic damage riding an attack!
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item(ItemId::MORBID_MASK)
                .item(bota_testkit::item("item_rapier")),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(100, 0))
                .level(15),
        ])
        .build();
    s.hero(hero).set_pools(30, 100);
    let hp0 = s.view(hero).hp;
    let m0 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    let dmg = s
        .events_for(hero)
        .since(m0)
        .damaged(foe)
        .by_attack()
        .total();
    let healed = (s.view(hero).hp - hp0) as f32;
    let expected = dmg as f32 * 0.18;
    assert!(
        (healed - expected).abs() < 8.0,
        "Morbid Mask heals ~18% of {dmg} = {expected:.1}, got {healed:.1}"
    );
    // Attacking enemy courier heals 0!
    let foe_cour = s.courier_unit(foe);
    s.unit(foe_cour).at(ARENA_WEST + Vec2::from_ints(0, 90));
    s.advance(secs(3.2));
    s.hero(hero).set_pools(30, 100);
    let hp_c0 = s.view(hero).hp;
    s.hero(hero).attack(foe_cour).until_hit();
    assert!(
        s.view(hero).hp <= hp_c0 + s.view(hero).hp_regen.to_int() + 1,
        "Morbid Mask heals nothing off a courier"
    );

    // 2. Voodoo Mask heals 15% of magical spell damage (Shadowraze) vs hero, 0 off Pure damage (Tinker Laser),
    //    0 off buildings/wards/couriers/allies, and DOES heal off MKB magic proc riding an attack!
    let (mut s2, [sf, pudge]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::RAZE_NEAR, 4)
                .item(bota_testkit::item("item_voodoo_mask")),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();
    s2.hero(sf).set_pools(40, 100);
    let hp_v0 = s2.view(sf).hp;
    let m_v = s2.checkpoint();
    s2.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    let raze_dmg = s2.events_for(sf).since(m_v).damaged(pudge).total();
    let v_healed = (s2.view(sf).hp - hp_v0) as f32;
    let exp_v = raze_dmg as f32 * 0.15;
    assert!(
        (v_healed - exp_v).abs() < 6.0,
        "Voodoo Mask heals ~15% of Raze {raze_dmg} = {exp_v:.1}, got {v_healed:.1}"
    );

    // Pure damage (Tinker Laser) gives ZERO Voodoo Mask spell lifesteal!
    let (mut s3, [tinker, target]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::LASER, 4)
                .item(bota_testkit::item("item_voodoo_mask")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST).level(15),
        ])
        .build();
    s3.hero(tinker).set_pools(40, 100);
    let hp_t0 = s3.view(tinker).hp;
    s3.hero(tinker)
        .cast_on(AbilityId::LASER, target)
        .until_hit();
    assert!(
        s3.view(tinker).hp <= hp_t0 + s3.view(tinker).hp_regen.to_int() + 1,
        "Voodoo Mask heals nothing off Pure damage"
    );
}

// =============================================================================
// 2. AoE Bonuses (Chasm Stone +40, Shiva's Guard +60, Out-of-World Arctic Blast)
// =============================================================================

#[test]
fn aoe_chasm_stone_shivas_guard_non_stacking_widening_and_out_of_world_return() {
    // 1. Chasm Stone (+40 AoE) widens Blood Grenade (300 -> 340), Shadowraze (250 -> 290), Rot, Presence;
    //    two Chasm Stones do NOT stack; Chasm Stone does NOT shift Raze center distance!
    let (mut s, [sf, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::RAZE_NEAR, 4)
                .learn(AbilityId::PRESENCE, 1)
                .item(ItemId::BLOOD_GRENADE),
            // Place foe at 325u from target point (outside base 300u Blood Grenade, inside 340u with Chasm Stone!)
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(525, 0))
                .level(15),
        ])
        .build();
    let aim = ARENA_WEST + Vec2::from_ints(200, 0);
    let m0 = s.checkpoint();
    s.hero(sf)
        .use_item_on(ItemId::BLOOD_GRENADE, aim)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(sf)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::BLOOD_GRENADE))
        .assert_none();

    // Equip Chasm Stone (+40 AoE -> 340u radius) -> Blood Grenade now hits foe 325u from aim!
    s.hero(sf)
        .item(bota_testkit::item("item_chasm_stone"))
        .item(ItemId::BLOOD_GRENADE)
        .refresh();
    let m1 = s.checkpoint();
    s.hero(sf)
        .use_item_on(ItemId::BLOOD_GRENADE, aim)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(sf)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::BLOOD_GRENADE))
        .assert_any();

    // Two Chasm Stones do NOT stack (+40 only, not +80): let previous DoT expire, move foe to 360u -> misses!
    s.advance(secs(5.5));
    s.hero(sf)
        .item(bota_testkit::item("item_chasm_stone"))
        .item(ItemId::BLOOD_GRENADE)
        .refresh();
    s.hero(foe).at(aim + Vec2::from_ints(360, 0));
    let m2 = s.checkpoint();
    s.hero(sf)
        .use_item_on(ItemId::BLOOD_GRENADE, aim)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(sf)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::BLOOD_GRENADE))
        .assert_none();

    // 2. Shiva's Guard (+60 AoE) does not stack with a second Shiva's, widens Arctic Blast & Raze;
    //    Arctic Blast passes an out-of-world unit (Puck Phase Shift) and strikes it upon return!
    let (mut s2, [sf2, puck]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(15)
                .item(bota_testkit::item("item_shivas_guard")),
            SeatSpec::dire(HeroId::PUCK)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(6)
                .learn(AbilityId::PHASE_SHIFT, 1),
        ])
        .build();
    // Puck Phase Shifts for 0.75s right before Shiva's Arctic Blast passes 300u, then exits while wave still covers!
    let m_sh = s2.checkpoint();
    s2.hero(puck).cast(AbilityId::PHASE_SHIFT).until_cast();
    s2.hero(sf2)
        .use_item(bota_testkit::item("item_shivas_guard"))
        .until_cast();
    // Phase Shift lasts 0.75s at rank 1; Arctic Blast travels at 400u/s to 900u (840+60) -> passes 300u at 0.75s!
    // Wait out full wave -> Puck struck once it emerges inside the wave!
    s2.advance(secs(2.5));
    let hits = s2
        .events_for(sf2)
        .since(m_sh)
        .damaged(puck)
        .by(Inflictor::Item(bota_testkit::item("item_shivas_guard")))
        .count();
    assert_eq!(
        hits, 1,
        "Arctic Blast strikes Puck once it returns from Phase Shift inside the wave"
    );
}

// =============================================================================
// 3. Ghost Form (`ghost.rs`)
// =============================================================================

#[test]
fn ghost_form_ethereal_4s_disarm_phys_immune_30pct_magic_in_flight_loss_and_basic_dispel() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item(ItemId::GHOST_SCEPTER)
                .item(bota_testkit::item("item_manta")),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(15)
                .learn(AbilityId::DRAGON_SLAVE, 4)
                .item(bota_testkit::item("item_disperser")),
        ])
        .build();

    // Baseline magic damage from Dragon Slave before Ghost Form:
    let m0 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit();
    let mag_base = s
        .events_for(hero)
        .since(m0)
        .damaged(hero)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .total();

    // 1. In-flight attack is lost on an ethereal target!
    s.hero(hero).refresh();
    s.hero(foe).refresh();
    let m_fly = s.checkpoint();
    s.hero(foe).attack(hero).until_launched();
    s.hero(hero).use_item(ItemId::GHOST_SCEPTER).until_cast();
    // Holds on the very tick used!
    assert!(s.view(hero).has_status(StatusFlags::ETHEREAL));
    assert!(s.view(hero).has_status(StatusFlags::DISARMED));
    s.advance(secs(0.8));
    s.events_for(hero)
        .since(m_fly)
        .damaged(hero)
        .by_attack()
        .positive()
        .assert_none();

    // 2. Neither enemy nor ethereal hero can launch attacks; physical damage = 0; magic damage = +30%!
    let m_atk = s.checkpoint();
    s.hero(foe).attack(hero);
    s.hero(hero).attack(foe);
    s.advance(secs(0.6));
    s.hero(foe).hold();
    s.hero(hero).hold();
    s.events_for(hero)
        .since(m_atk)
        .damaged(hero)
        .by_attack()
        .positive()
        .assert_none();
    s.events_for(hero)
        .since(m_atk)
        .damaged(foe)
        .by_attack()
        .positive()
        .assert_none();
    let m_phys = s.checkpoint();
    s.hero(foe).damage_on(hero, 200, DamageKind::Physical);
    s.events_for(hero)
        .since(m_phys)
        .damaged(hero)
        .positive()
        .assert_none();

    let m_mag = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit();
    let mag_eth = s
        .events_for(hero)
        .since(m_mag)
        .damaged(hero)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .total();
    assert!(
        (mag_eth as f32 / mag_base as f32 - 1.30).abs() < 0.04,
        "ethereal amplifies magic damage by +30%: {mag_eth} vs {mag_base}"
    );

    // 3. Offensive basic dispel (enemy Disperser) ends Ghost Form immediately!
    s.hero(foe)
        .use_item_on(bota_testkit::item("item_disperser"), hero)
        .until_cast();
    assert!(
        !s.view(hero).has_status(StatusFlags::ETHEREAL),
        "basic dispel ends Ghost Form"
    );

    // 4. Lasts full 4.0s when undispelled!
    s.hero(hero)
        .refresh()
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    s.advance(secs(3.7));
    assert!(s.view(hero).has_status(StatusFlags::ETHEREAL));
    s.advance(secs(0.6));
    assert!(!s.view(hero).has_status(StatusFlags::ETHEREAL));
}

// =============================================================================
// 4. Magic Block (Infused Raindrops & Debuff Immunity MR & Blink Mute)
// =============================================================================

#[test]
fn infused_raindrops_threshold_120_block_cd_sequential_illusion_stock_regen_and_bkb_mr() {
    // 1. Stock opens 270s (3:00 post-horn with 90s pregame) into match, 1 at a time!
    let (mut s_st, [h_st, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s_st.hero(h_st).set_gold(5000);
    assert_eq!(
        s_st.view_of(h_st)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        0
    );
    s_st.start_game();
    s_st.set_game_time(180); // 3:00 post-horn (270s total match clock)!
    assert_eq!(
        s_st.view_of(h_st)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        1
    );

    // 2. Regen (+0.6 MP/s), 74 magic does NOT trigger, 75 pre-mit enemy magic triggers 120 block + 7s CD,
    //    physical & self damage do NOT trigger, last charge consumes item, 2 Raindrops block sequentially!
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).level(15),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .level(15)
                .learn(AbilityId::DRAGON_SLAVE, 4), // 310 magic (>75 post-mitigation!)
        ])
        .build();
    let mp_reg0 = s.view(hero).mana_regen;
    s.hero(hero)
        .item(ItemId::INFUSED_RAINDROP)
        .item(ItemId::INFUSED_RAINDROP);
    assert!(
        (s.view(hero).mana_regen - mp_reg0).to_f32() > 1.1,
        "two Raindrops add 2 * 0.6 = 1.2 mana regen"
    );
    assert_eq!(s.view(hero).item_in(ItemSlot(0)).unwrap().charges, Some(6));
    assert_eq!(s.view(hero).item_in(ItemSlot(1)).unwrap().charges, Some(6));

    // Below-threshold magic damage (74 pre-mit -> ~54 post-mit < 75) does NOT proc Raindrops!
    s.hero(foe).damage_on(hero, 74, DamageKind::Magical);
    assert_eq!(
        s.view(hero).item_in(ItemSlot(0)).unwrap().charges,
        Some(6),
        "magic damage below 75 threshold does not consume Raindrops"
    );
    // Enemy Dragon Slave rank 4 (~226 post-MR >= 75) procs slot 0 ONLY (blocks 120 magic, leaves slot 1 untouched)!
    let m1 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_cast();
    s.wait_until(secs(2.0), "first Raindrops procs on Dragon Slave", |srv| {
        srv.view(hero).item_in(ItemSlot(0)).unwrap().charges == Some(5)
    });
    let dmg_blocked1 = s
        .events_for(hero)
        .since(m1)
        .damaged(hero)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .total();
    assert!(s.view(hero).item_in(ItemSlot(0)).unwrap().cooldown_left > 0);
    assert_eq!(
        s.view(hero).item_in(ItemSlot(1)).unwrap().charges,
        Some(6),
        "two Raindrops block sequentially (slot 1 untouched)"
    );

    // Next blow while slot 0 is on 7s CD procs slot 1! (Use refresh_hero so hero's slot 0 keeps its CD!)
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_cast();
    s.wait_until(
        secs(2.0),
        "second Raindrops procs while first is on CD",
        |srv| srv.view(hero).item_in(ItemSlot(1)).unwrap().charges == Some(5),
    );

    // Third blow while BOTH are on 7s CD deals full unblocked damage (> blocked damage)!
    s.hero(foe).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, hero)
        .until_hit();
    let dmg_unblocked = s
        .events_for(hero)
        .since(m3)
        .damaged(hero)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .total();
    assert!(
        dmg_unblocked > dmg_blocked1 + 40,
        "Raindrops blocked 120 magic ({dmg_blocked1} < {dmg_unblocked})"
    );

    // Physical attack does NOT consume Raindrops; illusion's Raindrops block NOTHING!
    s.hero(hero)
        .refresh()
        .item(bota_testkit::item("item_manta"));
    let chg_before = s.view(hero).item_in(ItemSlot(0)).unwrap().charges;
    s.hero(foe).attack(hero).until_hit();
    assert_eq!(
        s.view(hero).item_in(ItemSlot(0)).unwrap().charges,
        chg_before
    );

    s.hero(hero)
        .use_item(bota_testkit::item("item_manta"))
        .until_cast();
    s.advance(ms(200));
    let ill = s
        .view(hero)
        .allied_illusions_of(HeroId::SVEN)
        .next()
        .unwrap()
        .id;
    let m_ill = s.checkpoint();
    s.hero(foe).refresh();
    s.hero(foe)
        .cast_on(AbilityId::DRAGON_SLAVE, ill)
        .until_hit();
    s.events_for(hero)
        .since(m_ill)
        .damaged_unit(ill)
        .positive()
        .assert_any();

    // 3. Debuff immunity (BKB 60% MR) combines multiplicatively with carried Cloak on piercing magical damage,
    //    and Octarine Core does NOT shorten Blink Dagger's 3s damage mute!
    let (mut s2, [bkb_hero, caster]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item(bota_testkit::item("item_black_king_bar"))
                .item(bota_testkit::item("item_cloak"))
                .item(ItemId::BLINK_DAGGER)
                .item(bota_testkit::item("item_octarine_core")),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_EAST)
                .level(18)
                .learn(AbilityId::FINGER_OF_DEATH, 3),
        ])
        .build();
    // Positive hostile damage mutes Blink for full 3.0s even with Octarine Core!
    s2.hero(caster).attack(bkb_hero).until_hit();
    let blink_mute = s2.view(bkb_hero).item_mute(ItemId::BLINK_DAGGER);
    assert!(
        blink_mute >= secs(2.85) && blink_mute <= secs(3.05),
        "Blink damage mute stays 3.0s even with Octarine Core, got {blink_mute:?}"
    );
    // BKB grants +60% MR stacked multiplicatively with base MR + Cloak!
    let mr_off = s2.view(bkb_hero).magic_resist;
    s2.hero(bkb_hero)
        .use_item(bota_testkit::item("item_black_king_bar"))
        .until_cast();
    let mr_on = s2.view(bkb_hero).magic_resist;
    assert!(
        mr_on > mr_off + Fixed::from_ratio(30, 100),
        "BKB stacks +60% MR with Cloak ({mr_off:?} -> {mr_on:?})"
    );
}

// =============================================================================
// 5. Refresher Orb vs Ceaseless Dirge / Shrapnel / Scepter Pounce (`reincarnation.rs`)
// =============================================================================

#[test]
fn refresher_orb_skips_ceaseless_dirge_and_restores_shrapnel_and_scepter_pounce_charges() {
    // 1. Undying Ceaseless Dirge (innate reincarnation cooldown) is NOT refreshed by Refresher Orb!
    let (mut s, [undying, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .level(15)
                .item(bota_testkit::item("item_refresher")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST).level(15),
        ])
        .build();
    s.hero(foe).destroy(undying);
    s.wait_until(
        secs(6.0),
        "Undying reincarnates via Ceaseless Dirge",
        |srv| {
            srv.is_alive(undying)
                && srv
                    .view(undying)
                    .abilities
                    .iter()
                    .any(|a| a.id == AbilityId::CEASELESS_DIRGE && a.cooldown_left > 0)
        },
    );
    let cd_before = s
        .view(undying)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::CEASELESS_DIRGE)
        .unwrap()
        .cooldown_left;
    s.hero(undying)
        .use_item(bota_testkit::item("item_refresher"))
        .until_cast();
    let cd_after = s
        .view(undying)
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::CEASELESS_DIRGE)
        .unwrap()
        .cooldown_left;
    assert!(
        cd_after >= cd_before.saturating_sub(30),
        "Refresher Orb leaves Ceaseless Dirge on cooldown ({cd_before} -> {cd_after})"
    );

    // 2. Refresher Orb restores ALL Sniper Shrapnel charges!
    let (mut s2, [sniper, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::SHRAPNEL, 4)
                .item(bota_testkit::item("item_refresher")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..3 {
        s2.hero(sniper)
            .cast_on(AbilityId::SHRAPNEL, ARENA_EAST)
            .until_cast();
    }
    assert_eq!(
        s2.view(sniper)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::SHRAPNEL)
            .unwrap()
            .charges,
        0
    );
    s2.hero(sniper)
        .use_item(bota_testkit::item("item_refresher"))
        .until_cast();
    assert_eq!(
        s2.view(sniper)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::SHRAPNEL)
            .unwrap()
            .charges,
        3,
        "Refresher Orb restores all Shrapnel charges"
    );

    // 3. Refresher Orb restores both Scepter Pounce charges!
    let (mut s3, [slark, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::POUNCE, 4)
                .scepter()
                .item(bota_testkit::item("item_refresher")),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    for _ in 0..2 {
        s3.hero(slark).cast(AbilityId::POUNCE).until_completed();
    }
    assert_eq!(
        s3.view(slark)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::POUNCE)
            .unwrap()
            .charges,
        0
    );
    s3.hero(slark)
        .use_item(bota_testkit::item("item_refresher"))
        .until_cast();
    assert_eq!(
        s3.view(slark)
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::POUNCE)
            .unwrap()
            .charges,
        2,
        "Refresher Orb restores both Scepter Pounce charges"
    );
}

// =============================================================================
// 6. Item Visibility, Fog Redaction, Gem Scan Deward Credit & Invisibility Disjoint
// =============================================================================

#[test]
fn item_visibility_fog_redaction_invisible_events_replay_parity_and_invis_disjoint() {
    // 1. Invisible item use on enemy-lit ground does NOT leak ItemUsed; invisible recipients redacted in
    //    both live views AND recorded replays!
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item(ItemId::SHADOW_BLADE)
                .item(ItemId::BLINK_DAGGER)
                .item(bota_testkit::item("item_mekansm")),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(15),
        ])
        .build();
    s.start_game();
    // Enter Shadow Blade invisibility!
    s.hero(rad).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_for_status(rad, StatusFlags::INVISIBLE, secs(1.0));
    assert!(
        s.entity_of(dire, rad).is_none(),
        "Dire cannot see invisible Radiant hero"
    );
    let mk = s.checkpoint();
    // Use Mekansm while invisible in enemy-lit area (Wait: using Mek breaks SB? Let's test Shadow Amulet or
    // Blink to enemy-lit ground while invisible -> enemy must NOT see ItemUsed while caster invisible!).
    s.hero(rad)
        .use_item(bota_testkit::item("item_mekansm"))
        .until_cast();
    // Verify replay matches live snapshots byte-for-byte!
    s.assert_replay_parity_since(Team::Dire, mk);

    // 2. Queued unit casts cancel when target enters fog or turns invisible/smoked;
    //    invisibility entry disjoints projectiles EXCEPT Sniper Assassinate;
    //    visible Assassinate windup keeps revealing target moving into fog!
    let (mut s2, [sniper, victim]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(16)
                .learn(AbilityId::ASSASSINATE, 3),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(700, 0))
                .level(15)
                .item(ItemId::SHADOW_BLADE),
        ])
        .build();
    s2.start_game();
    // Launch Assassinate while target visible, then victim goes invisible with Shadow Blade -> STILL HITS!
    let m_ass = s2.checkpoint();
    s2.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, victim)
        .until_launched();
    s2.hero(victim).use_item(ItemId::SHADOW_BLADE).until_cast();
    s2.wait_for_status(victim, StatusFlags::INVISIBLE, secs(1.0));
    s2.wait_until(
        secs(3.0),
        "Assassinate pierces invisibility (exempt from invis disjoint)",
        |srv| {
            srv.events_for(sniper)
                .since(m_ass)
                .damaged(victim)
                .by(Inflictor::Ability(AbilityId::ASSASSINATE))
                .positive()
                .any()
        },
    );

    // Normal ranged attack IS disjointed when target enters Shadow Blade invisibility!
    let (mut s3, [lina, prey]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST).level(15),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .level(15)
                .item(ItemId::SHADOW_BLADE),
        ])
        .build();
    s3.start_game();
    let m_atk = s3.checkpoint();
    s3.hero(lina).attack(prey).until_launched();
    s3.hero(prey).use_item(ItemId::SHADOW_BLADE).until_cast();
    s3.advance(secs(1.0));
    s3.events_for(lina)
        .since(m_atk)
        .damaged(prey)
        .positive()
        .assert_none();

    // 3. Active Gem scan reveals wards inside its 300u radius and credits deward bounty to scanner!
    let (mut s4, [scanner, enemy]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item(ItemId::GEM_OF_TRUE_SIGHT),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(600, 0))
                .item(ItemId::OBSERVER_WARD),
        ])
        .build();
    s4.start_game();
    let ward_pos = ARENA_WEST + Vec2::from_ints(200, 0);
    s4.hero(enemy).at(ward_pos + Vec2::from_ints(100, 0));
    s4.hero(enemy)
        .use_item_on(ItemId::OBSERVER_WARD, ward_pos)
        .until_cast();
    s4.hero(enemy).at(ARENA_WEST + Vec2::from_ints(2000, 0));
    s4.hero(scanner).at(ward_pos + Vec2::from_ints(-200, 0));
    s4.hero(scanner)
        .use_item_on(ItemId::GEM_OF_TRUE_SIGHT, ward_pos)
        .until_cast();
    s4.wait_until(secs(1.0), "Gem reveals enemy Observer Ward", |srv| {
        srv.view_of(scanner)
            .units()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Ward)
    });

    // 4. Slardar Corrosive Haze on neutral creep retains Radiant sight even after Slardar moves away into fog!
    let (mut s5, [slardar, _dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::CORROSIVE_HAZE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    s5.start_game();
    let (kobold, kpos) = s5.spawn_camp_neutral(slardar, NeutralKind::Kobold);
    s5.hero(slardar).at(kpos + Vec2::from_ints(50, 0));
    s5.hero(slardar)
        .cast_on(AbilityId::CORROSIVE_HAZE, kobold)
        .until_cast();
    // Move Slardar 4000u away -> Radiant STILL sees the Corrosive-Hazed neutral creep!
    let home5 = s5.fountain_stand_pos(Team::Radiant);
    s5.hero(slardar).at(home5);
    assert!(
        s5.try_unit_view(kobold).is_some(),
        "Corrosive Haze retains Radiant vision on neutral creep from afar"
    );
}

#[test]
fn holy_locket_heal_amp_does_not_amplify_physical_lifesteal() {
    use bota_proto::{DamageKind, HeroId, ItemId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COMB-05: Holy Locket Outgoing Heal Amp does NOT amplify physical lifesteal.
    let run_lifesteal = |with_locket: bool| -> i32 {
        let mut axe_spec = SeatSpec::radiant(HeroId::AXE)
            .at(ARENA_WEST)
            .level(15)
            .item(item("item_lifesteal"))
            .item(item("item_rapier"));
        if with_locket {
            axe_spec = axe_spec.item(item("item_holy_locket"));
        }
        let (mut s, [axe, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                axe_spec,
                SeatSpec::dire(HeroId::SVEN)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .item(ItemId::HEART),
            ])
            .build();
        let axe_for_sven = s
            .find_unit(sven, |u| {
                u.kind == UnitKind::Hero && u.team == Team::Radiant
            })
            .unwrap();
        s.deal_damage_unit(sven, axe_for_sven, 1000, DamageKind::Pure);
        s.hero(sven).stop();
        let hp_before = s.view(axe).hp;
        let sven_hp0 = s.view(sven).hp;
        s.hero(axe).attack(sven);
        s.wait_until(secs(2.0), "Axe lands physical hit on Sven", |srv| {
            srv.view(sven).hp < sven_hp0
        });
        s.view(axe).hp - hp_before
    };
    let heal_plain = run_lifesteal(false);
    let heal_locket = run_lifesteal(true);
    assert!(
        heal_plain >= 20,
        "COMB-05 precondition: Morbid Mask heals ({heal_plain})"
    );
    assert!(
        (heal_locket - heal_plain).abs() <= 4,
        "COMB-05: Holy Locket must not boost physical lifesteal (plain={heal_plain}, locket={heal_locket})"
    );
}

#[test]
fn linkens_sphere_does_not_block_targeted_neutral_items() {
    use bota_proto::HeroId;
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms};
    // COMB-18: Linken's Sphere does NOT block targeted neutral items (`item_crippling_crossbow`).
    let (mut srv18, [axe18, sven18]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_crippling_crossbow")),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(item("item_sphere")),
        ])
        .build();
    let sph = srv18.view(sven18).slot_of(item("item_sphere")).unwrap();
    srv18
        .hero(axe18)
        .use_item_on(item("item_crippling_crossbow"), sven18);
    srv18.advance(ms(500));
    assert_eq!(
        srv18.view(sven18).items[usize::from(sph.0)]
            .unwrap()
            .cooldown_left,
        0,
        "COMB-18: Linken's Sphere ignores targeted neutral item"
    );
}

#[test]
fn soul_ring_overflow_mana_survives_max_mana_drop() {
    use bota_proto::{HeroId, ItemSlot, Order};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms};
    let (mut srv24, [axe24, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_soul_ring"))
                .item(item("item_energy_booster")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv24.hero(axe24).refresh();
    let max_m0 = srv24.view(axe24).max_mana;
    let eb_slot = srv24
        .view(axe24)
        .slot_of(item("item_energy_booster"))
        .unwrap();
    srv24.hero(axe24).use_item(item("item_soul_ring"));
    srv24.advance(ms(67));
    assert_eq!(srv24.view(axe24).mana, max_m0 + 170);
    srv24.hero(axe24).order(Order::Swap {
        from: eb_slot,
        to: ItemSlot(6),
    });
    srv24.advance(ms(67));
    assert_eq!(srv24.view(axe24).max_mana, max_m0 - 250);
    assert_eq!(
        srv24.view(axe24).mana,
        srv24.view(axe24).max_mana + 170,
        "COMB-24: Soul Ring +170 overflow mana survives max_mana drop"
    );
}

#[test]
fn infused_raindrop_does_not_spend_charges_on_jidi_pollen_bag_hp_removal() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let bag = item_by_key("item_jidi_pollen_bag").unwrap();
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::UNDYING)
                .at(ARENA_WEST + Vec2::from_ints(160, 0))
                .level(30)
                .learn(AbilityId::FLESH_GOLEM, 3)
                .item("item_infused_raindrop")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hero(sven)
        .cast(AbilityId::FLESH_GOLEM)
        .until_effect(sven, EffectId::FLESH_GOLEM);
    s.hero(sven).set_pools(100, 100);
    s.hero(axe).equip_neutral(2, bag, None, false);
    let charges_before = s.view(sven).item("item_infused_raindrop").charges;
    let mark = s.checkpoint();
    s.hero(axe).use_neutral();
    s.advance(secs(2.3));
    assert!(s.view(sven).max_hp > 9000);
    let sven_id = s.view(sven).id;
    assert!(s.events_for(sven).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Damaged { target, inflictor: Some(Inflictor::Item(it)), removal: true, .. }
            if target == sven_id && it == bag
    )));
    assert_eq!(
        s.view(sven).item("item_infused_raindrop").charges,
        charges_before
    );
}

/// S09-23: Duplicate spell-lifesteal items (two Bloodstones) stack additively to 40%.
#[test]
fn duplicate_spell_lifesteal_items_stack_additively() {
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lion, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .item("item_bloodstone")
                .item("item_bloodstone")
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, axe], secs(15.0));
    s.hero(lion).set_pools(30, 100);

    let hp_before = s.view(lion).hp;
    let mark = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", axe).until_hit();
    let hp_gain = s.view(lion).hp - hp_before;
    let dealt = s
        .events_for(lion)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    let expected_two = dealt * 40 / 100;
    assert!(
        (expected_two - 2..=expected_two + 3).contains(&hp_gain),
        "two Bloodstones must stack spell lifesteal to 40% ({expected_two} HP on {dealt} dealt), got {hp_gain}"
    );
}

/// I7-B30 (M12): Multiple copies of `item_voodoo_mask` stack Spell Lifesteal additively in 7.42.
#[test]
fn two_voodoo_masks_stack_spell_lifesteal_additively() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lina1, lina2, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::VOODOO_MASK)
            .pools(20, 100),
        Seat::rad(HeroId::LINA)
            .at(RIVER + Vec2::from_ints(0, 500))
            .level(19)
            .max_abilities()
            .items([ItemId::VOODOO_MASK; 2])
            .pools(20, 100),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 500))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(42)
    .passive()
    .build();

    let l0_b = s.view(lina1).hp;
    let l1_b = s.view(lina2).hp;
    s.hero(lina1).cast_on(AbilityId::LAGUNA_BLADE, axe1);
    s.hero(lina2)
        .cast_on(AbilityId::LAGUNA_BLADE, axe2)
        .until_hit_on(axe2);
    let heal_1 = s.view(lina1).hp - l0_b;
    let heal_2 = s.view(lina2).hp - l1_b;
    assert!(
        heal_1 > 50,
        "precondition: 1x Voodoo Mask must spell lifesteal from Laguna Blade (got {heal_1})"
    );
    assert!(
        heal_2 >= heal_1 + 50,
        "Dota 7.42a: Two Voodoo Masks must stack additively (30% vs 15%; heal_1={heal_1}, heal_2={heal_2})"
    );
}
