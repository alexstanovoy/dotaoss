//! E2E tests for Item Wave B (Dota 7.42 P2 + P3):
//! Dagon 1-5, Eye of Skadi, Desolator (+ Soul Stealer + illusion credit), Mage Slayer
//! (0.5s physical beats of 18 before armor), Witch Blade (+300 projectile speed, True Strike,
//! 4 ticks), Parasma (-15% MR on CD), Hydra's Breath (+150 range, 2.5% lethal poison),
//! Diffusal Blade, Disperser (Suppress self/ally/enemy/BKB/40% slow resist), Echo Sabre
//! (melee double strike, no AS slow, ranged no-op), and Ether Blast caster-attribute scaling.
//!
//! Covers legacy suite: `game/tests/item_wave_b.rs` (22 tests).

use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, Order, StatusFlags,
    Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

use super::{fountain_duel, item, spaced_duel, team_arena};

// =============================================================================
// 1. Dagon 1-5, Eye of Skadi, Desolator (+ Soul Stealer), Ethereal Blade Scaling
// =============================================================================

#[test]
fn wave_b_dagon_tiers_skadi_desolator_and_ether_blast_attribute_scaling() {
    // 1. Dagon 1 -> 2 -> 3 -> 4 -> 5 upgrade chain, cast range (+60..+180, non-stacking with Aether Lens +200),
    //    800 magical nuke with NO innate lifesteal, 15s CD, instant illusion kill, BKB & courier rejection!
    let (mut s, [hero, foe]) = fountain_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.start_game();
    // Dagon 1 builds from Crown + Wizard Hat + Recipe (home) + Point Booster (secret shop).
    let home = s.fountain_stand_pos(Team::Radiant);
    let sec = s.secret_shop_pos(Team::Radiant);
    s.hero(hero)
        .set_gold(50_000)
        .buy("item_crown")
        .buy("item_wizard_hat")
        .buy("item_recipe_dagon")
        .at(sec)
        .buy("item_point_booster")
        .at(home);
    assert!(s.view(hero).has_item("item_dagon"), "assembled Dagon 1");
    for expected_key in [
        "item_dagon_2",
        "item_dagon_3",
        "item_dagon_4",
        "item_dagon_5",
    ] {
        s.hero(hero).buy("item_recipe_dagon");
        assert!(
            s.view(hero).has_item(expected_key),
            "upgraded to {expected_key}"
        );
    }
    // Move to open arena and verify Dagon 5 nuke (800 magic -> 584 after 27% MR), 0 innate heal, 15s CD!
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe)
        .at(ARENA_WEST + Vec2::from_ints(250, 0))
        .item("item_vitality_booster");
    s.advance(secs(3.2));
    s.hero(hero).set_pools(20, 100);
    let m_d = s.checkpoint();
    s.hero(hero).use_item_on("item_dagon_5", foe).until_cast();
    let dmg = s
        .events_for(hero)
        .since(m_d)
        .damaged(foe)
        .by(Inflictor::Item(item("item_dagon_5")))
        .total();
    assert_eq!(dmg, 584, "Dagon 5 deals 800 magic -> 584 through 27% MR");
    assert!(s.events_for(hero).since(m_d).all().all(|e| !matches!(
        e.kind,
        EventKind::Healed { inflictor: Some(Inflictor::Item(u)), .. } if u == item("item_dagon_5")
    )), "Dagon 5 has no innate spell lifesteal in 7.42a");
    assert!(s.view(hero).item_cooldown("item_dagon_5") >= secs(14.5));
    // Dagon rejects BKB target & enemy courier (no CD spent), instantly destroys illusions!
    s.hero(hero).refresh_hero(true, true);
    let foe_cour = s.courier_unit(foe);
    s.unit(foe_cour).at(ARENA_WEST + Vec2::from_ints(150, 0));
    s.advance(secs(3.2));
    let d_slot = s.view(hero).slot_of("item_dagon_5").unwrap();
    let cour_in_hero = s
        .view_of(hero)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Courier)
        .unwrap()
        .id;
    s.hero(hero).order(Order::Use {
        slot: d_slot,
        target: Target::Unit(cour_in_hero),
    });
    s.advance(ms(150));
    assert_eq!(
        s.view(hero).item_cooldown("item_dagon_5"),
        secs(0.0),
        "Dagon rejects enemy courier without CD"
    );
    assert!(
        s.try_unit_view(foe_cour).is_some(),
        "courier unharmed by Dagon"
    );
    // Dota 7.42 Debuff Immunity (BKB): Dagon 5 casts on BKB hero and deals 60%-MR-reduced magic (<300 vs 584)!
    s.hero(foe)
        .set_pools(100, 100)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb_d = s.checkpoint();
    s.hero(hero).use_item_on("item_dagon_5", foe).until_cast();
    let bkb_dmg = s
        .events_for(hero)
        .since(m_bkb_d)
        .damaged(foe)
        .by(Inflictor::Item(item("item_dagon_5")))
        .total();
    assert!(
        bkb_dmg > 0 && bkb_dmg < 300,
        "BKB cuts Dagon 5 magic dmg by 60% MR: got {bkb_dmg}"
    );
    s.hero(hero).refresh_hero(true, true);
    // Instant illusion kill! (Enemy illusions look like real heroes on the wire -> match illusion pos.)
    s.hero(foe)
        .set_pools(100, 100)
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s.advance(ms(200));
    let ill = s
        .view(foe)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .next()
        .unwrap();
    let (ill_own_id, ill_pos) = (ill.id, ill.pos);
    let ill_id = s
        .view_of(hero)
        .units()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::SHADOW_FIEND) && u.pos == ill_pos)
        .unwrap()
        .id;
    s.hero(hero)
        .use_item_on("item_dagon_5", ill_id)
        .until_cast();
    s.advance(ms(100));
    assert!(
        s.view_of(foe).unit(ill_own_id).is_none(),
        "Dagon instantly destroys illusions"
    );

    // 2. Eye of Skadi: +32 all stats (+640 max HP, +384 max MP, +32 AS), pierces BKB, -40% MS slow on ranged / -20% melee, -25% AS, -50% heal!
    let (mut s2, [sf2, foe2]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::LION, 200);
    let hp_pre_skadi = s2.view(sf2).max_hp;
    let mp_pre_skadi = s2.view(sf2).max_mana;
    let as_pre_skadi = s2.view(sf2).attack_speed;
    s2.hero(sf2).item("item_skadi");
    assert_eq!(
        s2.view(sf2).max_hp - hp_pre_skadi,
        32 * 20,
        "Skadi +32 Str (+640 HP, 0 flat bonus in 7.42a)"
    );
    assert_eq!(
        s2.view(sf2).max_mana - mp_pre_skadi,
        32 * 12,
        "Skadi +32 Int (+384 MP, 0 flat bonus in 7.42a)"
    );
    assert_eq!(
        s2.view(sf2).attack_speed - as_pre_skadi,
        32,
        "Skadi +32 Agi (+32 AS)"
    );
    s2.hero(foe2).spell_immune(secs(10.0));
    let (ms2_0, as2_0) = (s2.view(foe2).move_speed, s2.view(foe2).attack_speed);
    s2.hero(sf2).attack(foe2).until_hit();
    s2.hero(sf2).hold();
    assert!(
        s2.view(foe2).has_effect(EffectId::SKADI_SLOW),
        "Skadi pierces BKB"
    );
    assert!(
        (s2.view(foe2).move_speed.to_f32() - ms2_0.to_f32() * 0.60).abs() < 2.0,
        "Skadi slows ranged target by 40%: {} of {}",
        s2.view(foe2).move_speed,
        ms2_0
    );
    assert!((s2.view(foe2).attack_speed - as2_0 * 75 / 100).abs() <= 2);
    // -50% heal cut via Mekansm (250 -> 125)!
    s2.hero(foe2).item("item_mekansm").set_pools(25, 100);
    let m_sk = s2.checkpoint();
    s2.hero(foe2).use_item("item_mekansm").until_cast();
    let sk_heal = s2
        .events_for(foe2)
        .since(m_sk)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s2.view(foe2).id => Some(amount),
            _ => None,
        })
        .unwrap();
    assert_eq!(sk_heal, 125, "Skadi cuts healing by 50% (250 -> 125)");

    // 3. Desolator: -6 tower armor, Soul Stealer +2/kill capped at 30, dropping removes +85 dmg,
    //    AND illusion Corruption credits real hero!
    let (mut s3, [sf3, foe3]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .level(30)
                .item("item_desolator"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    let dire_t = s3
        .view_of(sf3)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap();
    let (dt_id, dt_pos, dt_arm0) = (dire_t.id, dire_t.pos, dire_t.armor);
    s3.hero(sf3)
        .at(dt_pos + Vec2::from_ints(-300, 0))
        .attack(dt_id)
        .until_hit();
    s3.hero(sf3).hold();
    assert!(
        s3.view_of(sf3)
            .unit(dt_id)
            .unwrap()
            .has_effect(EffectId::DESOLATOR_CORRUPTION)
    );
    assert_eq!(
        dt_arm0 - s3.view_of(sf3).unit(dt_id).unwrap().armor,
        Fixed::from_int(6)
    );

    // Illusion Corruption credits +2 Soul Stealer attack damage to real hero even while real hero stands far away!
    s3.hero(sf3)
        .at(ARENA_WEST + Vec2::from_ints(-2000, 0))
        .hold()
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s3.advance(ms(200));
    let il3_id = s3
        .view(sf3)
        .allied_illusions_of(HeroId::LION)
        .next()
        .unwrap()
        .id;
    let il3 = s3.unit_handle(sf3, il3_id);
    let dmg_base = s3.view(sf3).attack_damage;
    s3.hero(foe3)
        .at(ARENA_WEST + Vec2::from_ints(150, 0))
        .set_pools(100, 100);
    s3.unit(il3).at(ARENA_WEST).attack(foe3).until_hit();
    s3.unit(il3).hold();
    assert!(
        s3.view(foe3).has_effect(EffectId::DESOLATOR_CORRUPTION),
        "illusion applies Desolator Corruption"
    );
    s3.hero(foe3).set_pools(1, 100);
    s3.unit(il3).attack(foe3).until_hit();
    s3.unit(il3).hold();
    s3.wait_for_death(foe3, secs(1.0));
    assert_eq!(
        s3.view(sf3).attack_damage - dmg_base,
        2,
        "illusion Corruption credits +2 Soul Stealer to real hero"
    );
    // Clear Manta illusions before the 2..=16 Soul Stealer accumulation loop so they don't steal kills.
    let ills: Vec<_> = s3
        .view(sf3)
        .allied_illusions_of(HeroId::LION)
        .map(|u| s3.unit_handle(sf3, u.id))
        .collect();
    for il in ills {
        s3.hero(sf3).destroy(il);
    }
    s3.hero(sf3).at(ARENA_WEST);
    // Accumulate kills to verify cap at 30, then drop Desolator to verify -85 damage (55 + 30)!
    for k in 2..=16 {
        s3.hero(foe3).respawn();
        s3.wait_for_respawn(foe3, secs(1.0));
        s3.hero(foe3)
            .at(ARENA_WEST + Vec2::from_ints(150, 0))
            .set_pools(1, 100);
        s3.hero(sf3).attack(foe3).until_hit();
        s3.hero(sf3).hold();
        s3.wait_for_death(foe3, secs(1.0));
        assert_eq!(s3.view(sf3).attack_damage - dmg_base, (k * 2).min(30));
    }
    let dmg_with = s3.view(sf3).attack_damage;
    s3.hero(sf3)
        .drop_item("item_desolator", ARENA_WEST + Vec2::from_ints(0, 50));
    s3.wait_for_loot(sf3, "item_desolator", secs(1.0));
    assert_eq!(
        dmg_with - s3.view(sf3).attack_damage,
        55 + 30,
        "Desolator grants 55 + 30 Soul Stealer"
    );

    // 4. Ether Blast scales with caster's attributes (+1.0x * 1.30 ethereal) and IGNORES target's attributes!
    let (mut s4, [sf4, foe4]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE, 300);
    s4.hero(sf4).item("item_ethereal_blade");
    let m_eb0 = s4.checkpoint();
    s4.hero(sf4)
        .use_item_on("item_ethereal_blade", foe4)
        .until_hit();
    let eb_base = s4
        .events_for(sf4)
        .since(m_eb0)
        .damaged(foe4)
        .by(Inflictor::Item(item("item_ethereal_blade")))
        .total();
    // Give target +60 Str (2x Reaver) -> Ether Blast ignores target attributes!
    s4.advance(secs(4.5));
    s4.hero(foe4).item("item_reaver").item("item_reaver");
    s4.hero(sf4).refresh_hero(true, true);
    let m_eb1 = s4.checkpoint();
    s4.hero(sf4)
        .use_item_on("item_ethereal_blade", foe4)
        .until_hit();
    let eb_tgt_str = s4
        .events_for(sf4)
        .since(m_eb1)
        .damaged(foe4)
        .by(Inflictor::Item(item("item_ethereal_blade")))
        .total();
    assert_eq!(
        eb_tgt_str, eb_base,
        "Ether Blast ignores target's attributes"
    );
    // Give caster +25 Agi (Eaglesong) -> Ether Blast increases by ~25 * 1.30 * 0.73 = ~24!
    s4.advance(secs(4.5));
    s4.hero(sf4).item("item_eagle").refresh_hero(true, true);
    let m_eb2 = s4.checkpoint();
    s4.hero(sf4)
        .use_item_on("item_ethereal_blade", foe4)
        .until_hit();
    let eb_caster_agi = s4
        .events_for(sf4)
        .since(m_eb2)
        .damaged(foe4)
        .by(Inflictor::Item(item("item_ethereal_blade")))
        .total();
    assert!(
        eb_caster_agi >= eb_base + 22,
        "Ether Blast scales with caster attributes: {eb_base} -> {eb_caster_agi}"
    );
}

// =============================================================================
// 2. Mage Slayer, Witch Blade, Parasma, Hydra's Breath, Diffusal, Disperser, Echo Sabre
// =============================================================================

#[test]
fn wave_b_mage_slayer_witch_blade_parasma_hydras_diffusal_disperser_and_echo_sabre() {
    // 1. Mage Slayer: -40% outgoing spell amp, 6 physical 0.5s beats over 3s (18 raw/beat -> lethal!).
    let (mut s, [sven, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_mage_slayer"),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(15)
                .learn(AbilityId::FINGER_OF_DEATH, 1),
        ])
        .build();
    let m_l0 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven)
        .until_hit();
    let spell_clean = s.events_for(foe).since(m_l0).damaged(sven).total();
    s.hero(sven).set_pools(100, 100);
    let m_ms = s.checkpoint();
    s.hero(sven).attack(foe).until_hit();
    // Move melee Sven away immediately so exactly ONE attack lands (zero second swing refreshing debuff!).
    s.hero(sven)
        .at(ARENA_WEST + Vec2::from_ints(-400, 0))
        .hold();
    assert!(s.view(foe).has_effect(EffectId::MAGE_SLAYER_DEBUFF));
    s.hero(foe).refresh_hero(true, true);
    let m_l1 = s.checkpoint();
    s.hero(foe)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven)
        .until_hit();
    let spell_cut = s.events_for(foe).since(m_l1).damaged(sven).total();
    assert!(
        (spell_cut - spell_clean * 60 / 100).abs() <= 2,
        "Mage Slayer cuts outgoing spell damage by 40%: clean={spell_clean}, cut={spell_cut}"
    );
    s.advance(secs(3.2));
    let ms_phys = s
        .events_for(sven)
        .since(m_ms)
        .damaged(foe)
        .by(Inflictor::Item(item("item_mage_slayer")))
        .kind(DamageKind::Physical)
        .count();
    let ms_total = s
        .events_for(sven)
        .since(m_ms)
        .damaged(foe)
        .by(Inflictor::Item(item("item_mage_slayer")))
        .count();
    assert_eq!(
        ms_total, 6,
        "Mage Slayer fires 6 beats at 0.5s cadence over 3s"
    );
    assert_eq!(ms_phys, 6, "Mage Slayer periodic damage is physical");
    // Lethality check on low-HP enemy!
    s.hero(sven).at(ARENA_WEST);
    s.hero(foe).set_pools(1, 100);
    s.hero(sven).attack(foe).until_hit();
    s.hero(sven).hold();
    s.wait_for_death(foe, secs(2.0));

    // 2. Witch Blade (+300 proj speed, True Strike through Butterfly, 9s CD, 4 ticks) & Parasma (-15% MR even on CD!).
    let (mut s2, [sf2, foe2]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE, 200);
    s2.hero(sf2).item("item_witch_blade");
    s2.hero(foe2)
        .item("item_butterfly")
        .item("item_butterfly")
        .item("item_butterfly");
    let m_wb = s2.checkpoint();
    s2.hero(sf2).attack(foe2).until_hit();
    s2.hero(sf2).hold();
    assert!(
        s2.view(foe2).has_effect(EffectId::WITCH_BLADE_SLOW),
        "Witch Blade True Strike lands through evasion"
    );
    assert!(s2.view(sf2).item_cooldown("item_witch_blade") >= secs(8.0));
    s2.advance(secs(4.2));
    assert_eq!(
        s2.events_for(sf2)
            .since(m_wb)
            .damaged(foe2)
            .by(Inflictor::Item(item("item_witch_blade")))
            .count(),
        4,
        "Witch Blade fires all 4 ticks over 4.0s"
    );
    // Parasma: while 7s poison is on CD, passive -15% MR cut STILL applies on attack!
    let (mut s2p, [sf2p, foe2p]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE, 200);
    s2p.hero(sf2p).item("item_devastator");
    let mr2_0 = s2p.view(foe2p).magic_resist;
    s2p.hero(sf2p).attack(foe2p).until_hit();
    s2p.hero(sf2p).hold();
    assert!(s2p.view(foe2p).has_effect(EffectId::DEVASTATOR_SLOW));
    // Wait 4.2s so poison expires while Parasma's 7s CD is still running (~2.8s left), then attack again!
    s2p.advance(secs(4.2));
    assert!(!s2p.view(foe2p).has_effect(EffectId::DEVASTATOR_SLOW));
    assert!(s2p.view(sf2p).item_cooldown("item_devastator") > secs(1.0));
    s2p.hero(sf2p).attack(foe2p).until_hit();
    s2p.hero(sf2p).hold();
    assert!(
        !s2p.view(foe2p).has_effect(EffectId::DEVASTATOR_SLOW),
        "no poison while on CD"
    );
    assert!(
        s2p.view(foe2p)
            .has_effect(EffectId::DEVASTATOR_MAGIC_RESIST),
        "MR cut applies even on CD"
    );
    assert!(s2p.view(foe2p).magic_resist < mr2_0);

    // 3. Hydra's Breath: +150 ranged attack range, 3 lethal 2.5% max-HP magical poison ticks over 3s!
    let (mut s3, [sf3, foe3]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE, 200);
    let r0 = s3.view(sf3).attack_range;
    s3.hero(sf3).item("item_hydras_breath");
    assert_eq!(s3.view(sf3).attack_range, r0 + Fixed::from_int(150));
    let m_hy = s3.checkpoint();
    s3.hero(sf3).attack(foe3).until_hit();
    s3.hero(sf3).hold();
    assert!(s3.view(foe3).has_effect(EffectId::HYDRAS_BREATH_POISON));
    s3.advance(secs(3.2));
    assert_eq!(
        s3.events_for(sf3)
            .since(m_hy)
            .damaged(foe3)
            .by(Inflictor::Item(item("item_hydras_breath")))
            .count(),
        3,
        "Hydra's Breath fires 3 poison ticks over 3s"
    );
    // Lethality check: apply Hydra's Breath poison on healthy foe, then drop foe to 1% HP -> poison tick kills!
    s3.hero(foe3).set_pools(100, 100);
    s3.hero(sf3).attack(foe3).until_hit();
    s3.hero(sf3).hold();
    s3.hero(foe3).set_pools(1, 100);
    s3.wait_for_death(foe3, secs(2.0));

    // 4. Diffusal Blade (40 mana burn, active Inhibit slows enemy, rejects self & courier)
    //    & Disperser (Suppress self/ally/enemy, skips bystanders, doesn't dispel through BKB, 40% slow resist)!
    let (mut s4, [sf4, foe4, ally4]) =
        team_arena(HeroId::SHADOW_FIEND, HeroId::PUDGE, HeroId::SVEN);
    s4.hero(sf4).item("item_diffusal_blade");
    s4.hero(foe4).at(ARENA_WEST + Vec2::from_ints(200, 0));
    let mp4_0 = s4.view(foe4).mana;
    s4.hero(sf4).attack(foe4).until_hit();
    s4.hero(sf4).hold();
    assert!(mp4_0 - s4.view(foe4).mana >= 38, "Diffusal burns 40 mana");
    assert_eq!(s4.view(sf4).item_cooldown("item_diffusal_blade"), secs(0.0));
    let diff_slot = s4.view(sf4).slot_of("item_diffusal_blade").unwrap();
    let sf4_id = s4.view(sf4).id;
    s4.hero(sf4).order(Order::Use {
        slot: diff_slot,
        target: Target::Unit(sf4_id),
    });
    s4.advance(ms(150));
    assert_eq!(
        s4.view(sf4).item_cooldown("item_diffusal_blade"),
        secs(0.0),
        "Diffusal refuses self without CD"
    );
    assert!(!s4.view(sf4).has_effect(EffectId::DIFFUSAL_BLADE_SLOW));
    let foe_ms4 = s4.view(foe4).move_speed;
    s4.hero(sf4)
        .use_item_on("item_diffusal_blade", foe4)
        .until_cast();
    assert!(s4.view(foe4).has_effect(EffectId::DIFFUSAL_BLADE_SLOW));
    assert!(s4.view(foe4).move_speed < foe_ms4);

    // Disperser: self/ally cast dispels debuffs + grants phased + speed + 40% slow resist (still slowable!);
    // hostile cast dispels enemy buff + slows enemy + buffs wearer, does NOT dispel through BKB!
    // Disperser shares CD with Diffusal Blade -> refresh first!
    s4.hero(sf4).item("item_disperser").refresh_hero(true, true);
    s4.hero(foe4)
        .item("item_blight_stone")
        .attack(sf4)
        .until_hit();
    s4.hero(foe4).hold();
    assert!(s4.view(sf4).has_effect(EffectId::CORRUPTION));
    s4.hero(sf4)
        .use_item_on("item_disperser", ally4)
        .until_cast();
    assert!(
        !s4.view(sf4).has_effect(EffectId::CORRUPTION),
        "Disperser ally cast dispels wearer too"
    );
    assert!(s4.view(sf4).has_effect(EffectId::DISPERSER_MOVESPEED_BUFF));
    assert!(
        s4.view(ally4)
            .has_effect(EffectId::DISPERSER_MOVESPEED_BUFF)
    );
    assert!(s4.view(sf4).has_status(StatusFlags::PHASED));
    // Slow still reduces Disperser wearer's speed (40% slow resist, not slow immune!):
    let hasted_ms = s4.view(sf4).move_speed;
    s4.hero(foe4).item("item_rod_of_atos");
    s4.hero(foe4).item("item_skadi").attack(sf4).until_hit();
    s4.hero(foe4).hold();
    assert!(
        s4.view(sf4).move_speed < hasted_ms,
        "Disperser wearer is slowed through 40% slow resist"
    );
    // Hostile cast on BKB'd enemy with Ghost/Haste does NOT dispel enemy's buff through BKB!
    s4.hero(sf4).refresh_hero(true, true);
    s4.hero(foe4)
        .item("item_black_king_bar")
        .item("item_phase_boots");
    s4.hero(foe4).use_item("item_phase_boots").until_cast();
    s4.hero(foe4).use_item("item_black_king_bar").until_cast();
    s4.hero(sf4)
        .use_item_on("item_disperser", foe4)
        .until_cast();
    assert!(
        s4.view(foe4).has_status(StatusFlags::PHASED),
        "Disperser does not dispel buff through BKB"
    );

    // 5. Echo Sabre: ranged no-op (0 slow, 0 CD); melee applies ECHO_SABRE_HASTE + 100% MS slow + 0 AS slow + rapid 2nd hit!
    let (mut s5r, [sf5, foe5r]) = spaced_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE, 180);
    s5r.hero(sf5)
        .item("item_echo_sabre")
        .attack(foe5r)
        .until_hit();
    s5r.hero(sf5).hold();
    assert!(!s5r.view(foe5r).has_effect(EffectId::ECHO_SABRE_SLOW));
    assert_eq!(s5r.view(sf5).item_cooldown("item_echo_sabre"), secs(0.0));

    let (mut s5m, [pudge5, foe5m]) = spaced_duel(HeroId::PUDGE, HeroId::SVEN, 120);
    s5m.hero(pudge5).item("item_echo_sabre");
    let as5_0 = s5m.view(foe5m).attack_speed;
    let m_echo = s5m.checkpoint();
    s5m.hero(pudge5).attack(foe5m).until_hit();
    assert!(s5m.view(pudge5).has_effect(EffectId::ECHO_SABRE_HASTE));
    assert!(s5m.view(foe5m).has_effect(EffectId::ECHO_SABRE_SLOW));
    assert_eq!(
        s5m.view(foe5m).attack_speed,
        as5_0,
        "Echo Sabre does NOT slow target attack speed"
    );
    assert!(s5m.view(pudge5).item_cooldown("item_echo_sabre") > secs(4.0));
    s5m.wait_until(secs(0.9), "Echo Sabre delivers rapid 2nd strike", |srv| {
        srv.events_for(pudge5)
            .since(m_echo)
            .damaged(foe5m)
            .by_attack()
            .count()
            >= 2
    });
    let _ = ARENA_EAST;
}
