//! E2E tests for Item Wave E (final 13 Dota 7.42 shop items):
//! Manta Style & Illusion Rune, Armlet of Mordiggian, Berserker's Sabatons, Aeon Disk,
//! Hand of Midas, Helm of the Dominator & Overlord, Boots of Travel 1 & 2, Meteor Hammer &
//! Starforge, Mjollnir Static Charge, Divine Rapier (+ Spirit Bear + buyback net worth),
//! Borrowed non-shareable items, and Toggle/Active slot invariants.
//!
//! Covers legacy suite: `game/tests/item_wave_e.rs` (35 behavioral tests; 1 internal RNG draw
//! cache test `static_charge_rolls_never_repeat_across_ticks_251_apart_or_within_a_tick` kept).

use bota_core::{NeutralKind, rules};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    Order, RejectReason, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, neutral_tier_of, secs};

use bota_testkit::item;
// =============================================================================
// 1. Manta, Illusion Rune, Armlet, Berserker's Sabatons & Aeon Disk
// =============================================================================

#[test]
fn manta_illusion_rune_armlet_sabatons_and_aeon_disk() {
    // 1. Manta Style: basic dispel, 0.1s invuln split, 2 illusions (18s, inventory snapshot);
    //    Illusion Rune: 2x 75s illusions!
    let (mut s, [hero, foe]) = TestServer::arena_duel_at(HeroId::SHADOW_FIEND, HeroId::PUDGE, 400);
    s.hero(hero).item("item_manta").item("item_diffusal_blade");
    s.hero(foe).control(hero, ControlKind::Root, secs(5.0));
    s.hero(hero).use_item("item_manta").until_cast();
    assert!(
        !s.view(hero).has_status(StatusFlags::ROOTED),
        "Manta basic-dispels Root"
    );
    assert!(
        s.view(hero).has_status(StatusFlags::INVULNERABLE),
        "Manta 0.1s split invulnerability"
    );
    s.advance(ms(150));
    assert!(!s.view(hero).has_status(StatusFlags::INVULNERABLE));
    // Give Desolator AFTER split -> illusions snapshot pre-split inventory only!
    s.hero(hero).item("item_desolator");
    let ills: Vec<_> = s
        .view(hero)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .collect();
    assert_eq!(ills.len(), 2, "Manta spawns 2 illusions");
    for il in &ills {
        assert!(il.has_item("item_diffusal_blade"));
        assert!(
            !il.has_item("item_desolator"),
            "illusion snapshots spawn-time inventory only"
        );
    }
    // Illusion Rune spawns 2 illusions lasting 75s!
    let irune = s.spawn_rune_visible(hero, RuneKind::Illusion, ARENA_WEST);
    s.hero(hero)
        .at(irune.pos + Vec2::from_ints(-50, 0))
        .take(irune.id);
    s.wait_until(secs(3.0), "Illusion Rune spawns 2 more illusions", |srv| {
        srv.view(hero)
            .allied_illusions_of(HeroId::SHADOW_FIEND)
            .count()
            >= 4
    });

    // 2. Armlet (+25 Str, +64 Sven dmg, +4 armor, non-lethal drain & toggle-off, ramp stacks 0..18,
    //    lent HP returned unconverted on toggle-off & backpack!) & Berserker's Sabatons (+30 Str, phased, 380->456 MS)!
    let (mut sa, [sven_a, _]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 800);
    sa.hero(sven_a).item("item_armlet");
    let (hp_a0, dmg_a0, arm_a0) = (
        sa.view(sven_a).max_hp,
        sa.view(sven_a).attack_damage,
        sa.view(sven_a).armor,
    );
    sa.hero(sven_a).use_item("item_armlet").until_cast();
    sa.advance(secs(0.65)); // >= 18 ticks ramp
    assert_eq!(sa.view(sven_a).max_hp, hp_a0 + 25 * rules::HP_PER_STRENGTH);
    assert_eq!(
        sa.view(sven_a).attack_damage,
        dmg_a0 + 64,
        "Sven Armlet grants +64 damage"
    );
    assert_eq!(sa.view(sven_a).armor, arm_a0 + Fixed::from_int(4));
    assert_eq!(
        sa.view(sven_a)
            .effect(EffectId::UNHOLY_STRENGTH)
            .unwrap()
            .stacks,
        Some(18)
    );
    // Non-lethal drain at low HP & non-lethal toggle-off & backpack returns lent HP without healing above start!
    sa.hero(sven_a).set_pools(1, 100);
    sa.advance(secs(1.0));
    assert!(
        sa.is_alive(sven_a) && sa.view(sven_a).hp >= 1,
        "Armlet drain never lethal"
    );
    sa.hero(sven_a).use_item("item_armlet").until_cast();
    assert!(sa.is_alive(sven_a) && sa.view(sven_a).max_hp == hp_a0);
    // Mid-pool toggle-on then backpack never heals above pre-toggle HP!
    sa.hero(sven_a).set_pools(50, 100);
    let mid_hp0 = sa.view(sven_a).hp;
    sa.hero(sven_a).use_item("item_armlet").until_cast();
    sa.advance(secs(0.65));
    sa.hero(sven_a).backpack("item_armlet", 0);
    sa.advance(ms(100));
    assert!(!sa.view(sven_a).has_effect(EffectId::UNHOLY_STRENGTH));
    assert!(
        sa.view(sven_a).hp <= mid_hp0 + 3,
        "backpacking Armlet returns lent HP cleanly"
    );

    // Berserker's Sabatons: +30 Str, phased, 380 -> 456 (+20% MS)!
    let (mut sb, [sven_b, _]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 800);
    sb.hero(sven_b).item("item_berserkers_sabatons");
    let hp_b0 = sb.view(sven_b).max_hp;
    assert_eq!(sb.view(sven_b).move_speed, Fixed::from_int(380));
    sb.hero(sven_b)
        .use_item("item_berserkers_sabatons")
        .until_cast();
    sb.advance(secs(0.65));
    assert_eq!(sb.view(sven_b).max_hp, hp_b0 + 30 * rules::HP_PER_STRENGTH);
    assert!(sb.view(sven_b).has_status(StatusFlags::PHASED));
    assert_eq!(
        sb.view(sven_b).move_speed,
        Fixed::from_int(456),
        "Sabatons +20% melee phased MS (380->456)"
    );

    // 3. Aeon Disk: ignores neutral creep damage, procs ONLY on enemy player damage at 70% floor,
    //    strong-dispels stun, 0 incoming & outgoing dmg during Combo Breaker, CD escalates 105s -> 125s!
    let (mut sd, [sven_d, foe_d]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item("item_aeon_disk"),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(15)
                .learn(AbilityId::FINGER_OF_DEATH, 3)
                .item("item_dagon_5"),
        ])
        .build();
    // Neutral creep blow below 70% HP does NOT trigger Aeon Disk!
    let kobold = sd.spawn_demo_neutral_at(
        foe_d,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(-70, 0),
    );
    sd.hero(sven_d).set_pools(60, 100);
    sd.unit(kobold).attack(sven_d).until_hit();
    assert!(
        !sd.view(sven_d).has_effect(EffectId::AEON_DISK_BUFF),
        "neutral blow ignores Aeon Disk"
    );
    sd.hero(sven_d).destroy(kobold);
    // Enemy player blow dropping below 70% clamps at 70% HP floor, strong-dispels stun, 105s CD, 0 in/out dmg!
    sd.hero(sven_d).set_pools(75, 100);
    let max_hp = sd.view(sven_d).max_hp;
    sd.hero(foe_d).stun(sven_d, secs(4.0));
    assert!(sd.view(sven_d).has_status(StatusFlags::STUNNED));
    sd.hero(foe_d)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven_d)
        .until_hit();
    assert!(sd.view(sven_d).has_effect(EffectId::AEON_DISK_BUFF));
    assert!(
        !sd.view(sven_d).has_status(StatusFlags::STUNNED),
        "Combo Breaker strong-dispels stun"
    );
    let floor = max_hp * 70 / 100;
    assert!(
        (sd.view(sven_d).hp - floor).abs() <= 4,
        "clamped at 70% floor ({floor}), got {}",
        sd.view(sven_d).hp
    );
    assert!(sd.view(sven_d).item_cooldown("item_aeon_disk") >= secs(104.0));
    let m_cb = sd.checkpoint();
    sd.hero(foe_d)
        .use_item_on("item_dagon_5", sven_d)
        .until_cast();
    sd.hero(sven_d).attack(foe_d);
    sd.advance(secs(1.0));
    sd.hero(sven_d).hold();
    sd.hero(foe_d).hold();
    sd.events_for(sven_d)
        .since(m_cb)
        .damaged(sven_d)
        .positive()
        .assert_none();
    sd.events_for(sven_d)
        .since(m_cb)
        .damaged(foe_d)
        .positive()
        .assert_none();
    // Second proc escalates CD to 125s!
    sd.advance(secs(3.0));
    sd.hero(sven_d).refresh_hero(true, true).set_pools(75, 100);
    sd.hero(foe_d)
        .refresh_hero(true, true)
        .cast_on(AbilityId::FINGER_OF_DEATH, sven_d)
        .until_hit();
    assert!(
        sd.view(sven_d).item_cooldown("item_aeon_disk") >= secs(124.0),
        "2nd Aeon proc escalates to 125s"
    );
}

// =============================================================================
// 2. Midas, Dominator/Overlord, Travel Boots 1 & 2, Meteor/Starforge & Mjollnir
// =============================================================================

#[test]
fn midas_helm_dominator_overlord_travel_boots_meteor_starforge_and_mjollnir() {
    // 1. Hand of Midas (+160 unrel gold, rejects Ancients, enemy dominated creeps, heroes, wards)
    //    & Helm of the Dominator (1000 HP, 370 MS, 50% bounty, replaces previous, dies on sale)
    //    & Overlord (dominates Black Dragon keeping 2000 HP floor + 380 MS, 100% bounty, blocks enemy recapture/Enchant/Sacred Arrow)!
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item("item_hand_of_midas")
                .item("item_helm_of_the_dominator")
                .item("item_helm_of_the_overlord"),
            SeatSpec::dire(HeroId::ENCHANTRESS)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(6)
                .learn(AbilityId::ENCHANT, 4)
                .item(ItemId::OBSERVER_WARD)
                .item("item_helm_of_the_dominator"),
        ])
        .build();
    let dragon = s.spawn_demo_neutral_at(
        foe,
        NeutralKind::BlackDragon,
        ARENA_WEST + Vec2::from_ints(200, 0),
    );
    let kobold1 = s.spawn_demo_neutral_at(
        foe,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, 60),
    );
    let kobold2 = s.spawn_demo_neutral_at(
        foe,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, -60),
    );
    s.hero(foe)
        .use_item_on(ItemId::OBSERVER_WARD, ARENA_WEST + Vec2::from_ints(250, 0))
        .until_cast();
    let midas_slot = s.view(hero).slot_of("item_hand_of_midas").unwrap();
    let dom_slot = s.view(hero).slot_of("item_helm_of_the_dominator").unwrap();
    let foe_in_hero = s.entity_of(hero, foe).unwrap();
    // Midas & Dominator reject Ancients & enemy heroes without spending charges or CD!
    for tgt in [dragon.id(), foe_in_hero] {
        s.hero(hero).order(Order::Use {
            slot: midas_slot,
            target: Target::Unit(tgt),
        });
        s.advance(ms(150));
        s.hero(hero).order(Order::Use {
            slot: dom_slot,
            target: Target::Unit(tgt),
        });
        s.advance(ms(150));
    }
    assert!(
        s.try_unit_view(dragon).is_some() && s.unit_view(dragon).team == Team::Demo,
        "Ancient untouched"
    );
    assert_eq!(
        s.view(hero).item_charges("item_hand_of_midas"),
        1,
        "Midas keeps charge on rejected targets"
    );
    assert_eq!(
        s.view(hero).item_cooldown("item_helm_of_the_dominator"),
        secs(0.0),
        "Dominator keeps 0 CD"
    );
    // Midas transmutes Kobold -> +160 unreliable gold, stays at 0 charges!
    let unrel0 = s.player(hero).unreliable_gold().unwrap();
    s.hero(hero)
        .use_item_on("item_hand_of_midas", kobold1)
        .until_cast();
    assert!(s.try_unit_view(kobold1).is_none());
    assert!(
        s.player(hero).unreliable_gold().unwrap() - unrel0 >= 160,
        "Midas pays 160 unreliable gold"
    );
    assert_eq!(s.view(hero).item_charges("item_hand_of_midas"), 0);

    // Dominator takes Kobold2 -> 1000 HP, 370 MS, Radiant team!
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", kobold2)
        .until_cast();
    let k2_v = s.view_of(hero).unit(kobold2.id()).unwrap();
    assert_eq!(k2_v.team, Team::Radiant);
    assert_eq!(k2_v.max_hp, 1000);
    assert_eq!(k2_v.move_speed, Fixed::from_int(370));
    // Overlord dominates Ancient Black Dragon -> keeps 2000 HP floor, 380 MS, blocks enemy Dominator & Enchant steal!
    s.hero(hero)
        .refresh_hero(true, true)
        .use_item_on("item_helm_of_the_overlord", dragon)
        .until_cast();
    let d_v = s.view_of(hero).unit(dragon.id()).unwrap();
    assert_eq!(d_v.team, Team::Radiant);
    assert_eq!(d_v.max_hp, 2000);
    assert_eq!(d_v.move_speed, Fixed::from_int(380));
    let d_in_foe = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Radiant && u.max_hp == 2000)
        .unwrap()
        .id;
    let foe_dom = s.view(foe).slot_of("item_helm_of_the_dominator").unwrap();
    s.hero(foe).order(Order::Use {
        slot: foe_dom,
        target: Target::Unit(d_in_foe),
    });
    s.advance(ms(150));
    assert_eq!(
        s.view_of(hero).unit(dragon.id()).unwrap().team,
        Team::Radiant,
        "enemy Dominator cannot steal dominated creep-hero"
    );
    assert_eq!(
        s.view(foe).item_cooldown("item_helm_of_the_dominator"),
        secs(0.0)
    );
    s.hero(foe)
        .cast_on(AbilityId::ENCHANT, d_in_foe)
        .until_cast();
    assert_eq!(
        s.view_of(hero).unit(dragon.id()).unwrap().team,
        Team::Radiant,
        "Enchant cannot steal dominated creep-hero"
    );
    // Selling Helm of the Overlord kills the dominated Black Dragon!
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home).sell("item_helm_of_the_overlord");
    assert!(
        s.view_of(hero).unit(dragon.id()).is_none(),
        "selling Overlord removes dominated creep"
    );

    // 2. Boots of Travel 1 (40s CD, targets creeps, rejects heroes/illusions, free charges)
    //    & Boots of Travel 2 (2s channel, targets heroes/illusions/Guardian Angel, rejects Phase-Shifted out-of-world)!
    let (mut st, [tr, _foe_t, omni, puck]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_travel_boots"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST + Vec2::from_ints(1200, 0))
                .level(6)
                .learn(AbilityId::GUARDIAN_ANGEL, 1)
                .item("item_manta"),
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST + Vec2::from_ints(1400, 0))
                .level(6)
                .learn(AbilityId::PHASE_SHIFT, 4),
        ])
        .build();
    st.start_game();
    st.hero(tr).refresh_hero(true, true);
    // Travel 1 rejects allied hero & illusion, accepts allied creep without spending TP charge!
    let omni_id = st.entity_of(tr, omni).unwrap();
    st.hero(tr)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(omni_id),
        })
        .expect_any_rejected();
    st.create_creeps(tr, false, ARENA_WEST + Vec2::from_ints(900, 0));
    let ally_cr = st
        .view_of(tr)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    let tp_chg0 = st.view(tr).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    st.hero(tr).use_item_on(ItemId::TOWN_PORTAL_SCROLL, ally_cr);
    st.wait_until(secs(4.0), "Travel 1 lands on allied creep", |srv| {
        srv.view_of(tr)
            .unit(ally_cr)
            .is_some_and(|cr| srv.view(tr).pos.within(cr.pos, Fixed::from_int(300)))
    });
    assert_eq!(
        st.view(tr).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        tp_chg0
    );
    assert!(st.view(tr).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) <= secs(41.0));

    // Travel 2 rejects Phase-Shifted ally, accepts Guardian Angel ally in 2.0s!
    st.hero(tr)
        .at(ARENA_WEST)
        .item("item_travel_boots_2")
        .refresh_hero(true, true);
    st.hero(puck).cast(AbilityId::PHASE_SHIFT).until_cast();
    let puck_id = st.entity_of(tr, puck).unwrap();
    st.hero(tr)
        .try_order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Unit(puck_id),
        })
        .expect_any_rejected();
    st.hero(omni).cast(AbilityId::GUARDIAN_ANGEL).until_cast();
    assert!(st.view(omni).has_effect(EffectId::GUARDIAN_ANGEL));
    st.hero(tr).use_item_on(ItemId::TOWN_PORTAL_SCROLL, omni);
    st.wait_until(
        secs(2.6),
        "Travel 2 lands on Guardian Angel ally in 2s",
        |srv| {
            srv.view(tr)
                .pos
                .within(ARENA_WEST + Vec2::from_ints(1200, 0), Fixed::from_int(300))
        },
    );

    // 3. Meteor Hammer (2s channel + 0.5s land -> stuns + 117 hero dmg + 75% tower dmg)
    //    & Starforge (Frostfire Burn ignores arbitrary dmg, fires when stun expires concurrently with MeteorBurn)!
    let (mut sm, [mh, foe_m]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).item("item_meteor_hammer"),
            SeatSpec::dire(HeroId::PUDGE),
        ])
        .build();
    let dt = sm
        .view_of(mh)
        .building_of(Team::Dire, UnitKind::Tower)
        .unwrap();
    let (dt_id, dt_pos) = (dt.id, dt.pos);
    sm.hero(mh)
        .at(dt_pos + Vec2::from_ints(-350, 0))
        .invulnerable(true);
    sm.hero(foe_m).at(dt_pos + Vec2::from_ints(-50, 0));
    let m_mh = sm.checkpoint();
    sm.hero(mh)
        .use_item_on("item_meteor_hammer", dt_pos + Vec2::from_ints(-25, 0))
        .until_cast();
    sm.advance(secs(2.7));
    assert!(
        sm.view(foe_m).has_status(StatusFlags::STUNNED),
        "Meteor Hammer stuns on impact"
    );
    let hero_dmg = sm
        .events_for(mh)
        .since(m_mh)
        .damaged(foe_m)
        .by(Inflictor::Item(item("item_meteor_hammer")))
        .amounts()
        .first()
        .copied()
        .unwrap();
    let tower_dmg = sm
        .events_for(mh)
        .since(m_mh)
        .damaged_unit(dt_id)
        .by(Inflictor::Item(item("item_meteor_hammer")))
        .amounts()
        .first()
        .copied()
        .unwrap();
    assert_eq!(hero_dmg, 117, "Meteor Hammer hero impact = 117");
    assert_eq!(tower_dmg, 120, "Meteor Hammer 75% building impact = 120");

    // Starforge Frostfire Burn triggers on stun expiry (not arbitrary damage)!
    let (mut ssf, [sf_h, sf_f]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STORM_BOLT, 1)
                .item("item_starforge"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    ssf.hero(sf_h).damage_on(sf_f, 50, DamageKind::Physical);
    let m_sf0 = ssf.checkpoint();
    ssf.advance(secs(0.6));
    ssf.events_for(sf_h)
        .since(m_sf0)
        .damaged(sf_f)
        .by(Inflictor::Item(item("item_starforge")))
        .assert_none();
    // Cast Storm Hammer stun -> once stun expires, Starforge Frostfire Burn deals periodic damage!
    let m_sf1 = ssf.checkpoint();
    ssf.hero(sf_h)
        .cast_on(AbilityId::STORM_BOLT, sf_f)
        .until_hit();
    ssf.advance(secs(3.5));
    ssf.events_for(sf_h)
        .since(m_sf1)
        .damaged(sf_f)
        .by(Inflictor::Item(item("item_starforge")))
        .assert_any();

    // 4. Mjollnir Static Charge procs 225 magic (165 on Pudge) on enemy hero damage and respects 1s ICD!
    let (mut smj, [mj_h, mj_f]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .item("item_mjollnir")
                .item("item_heart"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(15)
                .learn(AbilityId::ROT, 4)
                .item("item_heart"),
        ])
        .build();
    smj.hero(mj_h)
        .use_item_on("item_mjollnir", mj_h)
        .until_cast();
    let mk = smj.checkpoint();
    // Pudge Rot ticks every 0.2s (real enemy magic damage -> triggers 20% Static Charge with 1s ICD!).
    smj.hero(mj_f).cast(AbilityId::ROT);
    smj.wait_until(secs(10.0), "Mjollnir Static Charge procs twice", |srv| {
        srv.events_for(mj_h)
            .since(mk)
            .damaged(mj_f)
            .by(Inflictor::Item(item("item_mjollnir")))
            .count()
            >= 2
    });
    let q = smj
        .events_for(mj_h)
        .since(mk)
        .damaged(mj_f)
        .by(Inflictor::Item(item("item_mjollnir")));
    let amounts = q.amounts();
    let times = q.times();
    let mr = smj.view(mj_f).magic_resist.to_f32();
    let expected_sc = (225.0 * (1.0 - mr)).round() as i32;
    assert!(
        (amounts[0] - expected_sc).abs() <= 2,
        "Mjollnir Static Charge deals 225 magic (~{expected_sc} at MR={mr:.3}), got {}",
        amounts[0]
    );
    assert!(
        times[1].saturating_sub(times[0]) >= ms(950),
        "Mjollnir Static Charge respects 1.0s ICD, gap={:?}",
        times[1].saturating_sub(times[0])
    );
}

// =============================================================================
// 3. Divine Rapier, Borrowed Non-Shareable Items & Toggle Active States
// =============================================================================

#[test]
fn divine_rapier_borrowed_items_and_toggle_active_states() {
    // 1. Divine Rapier: +350 atk mode -> toggles to +100 atk & +25% spell amp on 6s CD;
    //    drops on death; muted on teammate; enemy pickup makes it Free (+350 atk) & undroppable (`ItemRestricted`);
    //    courier cannot take Rapier; Spirit Bear frees enemy Rapier; dropped Rapier & Gem do NOT inflate buyback!
    let (mut s, [owner, enemy, ally]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::SVEN).offset(0, 120),
    ])
    .build();
    s.hero(enemy).at(ARENA_WEST + Vec2::from_ints(80, 0));
    s.hero(ally).at(ARENA_WEST + Vec2::from_ints(0, 60));
    let base_dmg = s.view(owner).attack_damage;
    s.hero(owner).item("item_rapier");
    assert_eq!(
        s.view(owner).attack_damage,
        base_dmg + 350,
        "Rapier Attack mode +350 dmg"
    );
    s.hero(owner).use_item("item_rapier").until_cast();
    assert_eq!(
        s.view(owner).attack_damage,
        base_dmg + 100,
        "Rapier Spell mode +100 dmg"
    );
    assert!(s.view(owner).item_cooldown("item_rapier") >= secs(5.5));
    // Toggle back to Attack mode & kill owner -> Rapier drops!
    s.advance(secs(6.2));
    s.hero(owner).use_item("item_rapier").until_cast();
    s.hero(enemy).destroy(owner);
    s.wait_for_death(owner, secs(1.0));
    let loot1 = s.wait_for_loot(ally, "item_rapier", secs(1.0));
    // Courier cannot take dropped Rapier!
    let cour = s.courier_unit(ally);
    s.unit(cour).at(ARENA_WEST);
    s.unit(cour)
        .try_order(Order::Take {
            target: Target::Unit(loot1),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
    // Teammate picks up original Rapier -> MUTED (0 bonus damage)!
    let ally_dmg0 = s.view(ally).attack_damage;
    s.hero(ally).take(loot1);
    s.wait_for_item(ally, "item_rapier", secs(2.0));
    assert_eq!(
        s.view(ally).attack_damage,
        ally_dmg0,
        "original Rapier muted on teammate"
    );
    // Teammate drops it -> Enemy picks it up -> FREE (+350 dmg) and CANNOT drop or give it (`ItemRestricted`)!
    s.hero(ally)
        .drop_item("item_rapier", ARENA_WEST + Vec2::from_ints(40, 0));
    let loot2 = s.wait_for_loot(enemy, "item_rapier", secs(1.0));
    let foe_dmg0 = s.view(enemy).attack_damage;
    s.hero(enemy).take(loot2);
    s.wait_for_item(enemy, "item_rapier", secs(2.0));
    assert_eq!(
        s.view(enemy).attack_damage,
        foe_dmg0 + 350,
        "enemy pickup frees Rapier (+350 dmg)"
    );
    let foe_r_slot = s.view(enemy).slot_of("item_rapier").unwrap();
    s.hero(enemy)
        .try_order(Order::Put {
            slot: foe_r_slot,
            target: Target::None,
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Spirit Bear frees enemy Rapier!
    let (mut sld, [druid, dire_r]) =
        TestServer::arena_duel_at(HeroId::LONE_DRUID, HeroId::PUDGE, 120);
    sld.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = sld.require_unit(druid, |u| u.kind == UnitKind::CreepHero);
    sld.hero(dire_r).item("item_rapier");
    sld.hero(druid).destroy(dire_r);
    sld.wait_for_death(dire_r, secs(1.0));
    let r_loot = sld.wait_for_loot(druid, "item_rapier", secs(1.0));
    let bear_dmg0 = sld.unit_view(bear).attack_damage;
    let r_pos = sld.view_of(druid).loot_of("item_rapier").unwrap().pos;
    sld.unit(bear)
        .at(r_pos + Vec2::from_ints(-30, 0))
        .take(r_loot);
    sld.wait_until(secs(2.0), "Spirit Bear picks up enemy Rapier", |srv| {
        srv.unit_view(bear).has_item("item_rapier")
    });
    assert_eq!(
        sld.unit_view(bear).attack_damage,
        bear_dmg0 + 350,
        "Spirit Bear frees enemy Rapier"
    );

    // Dropped Rapier & Gem do NOT inflate buyback cost!
    let (mut sbb, [hbb, fbb]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    sbb.start_game();
    sbb.hero(hbb).set_gold(15_000).at(ARENA_WEST);
    let bb_before = sbb.player(hbb).buyback_cost().unwrap();
    let sec = sbb.secret_shop_pos(Team::Radiant);
    let home = sbb.fountain_stand_pos(Team::Radiant);
    sbb.hero(hbb)
        .at(sec)
        .buy("item_rapier")
        .at(home)
        .buy(ItemId::GEM_OF_TRUE_SIGHT)
        .at(ARENA_WEST);
    sbb.hero(fbb).destroy(hbb);
    sbb.wait_for_death(hbb, secs(1.0));
    assert!(
        sbb.player(hbb).buyback_cost().unwrap() <= bb_before + 10,
        "dropped Rapier & Gem do not inflate buyback"
    );

    // 2. Borrowed non-shareable items grant ZERO passives/actives (Ring of Regen, BKB, Aeon Disk,
    //    Raindrops, Urn, Stick/Wand/Locket, Linken's Sphere, Aghanim's Scepter)!
    let (mut sb, [owner_b, foe_b, ally_b]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_ring_of_regen")
                .item("item_black_king_bar")
                .item("item_aeon_disk")
                .item(ItemId::INFUSED_RAINDROP)
                .item(ItemId::LINKENS_SPHERE)
                .item("item_magic_wand"),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(10)
                .learn(AbilityId::HEX, 1)
                .learn(AbilityId::EARTH_SPIKE, 4),
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(100, 0))
                .item("item_magic_stick"),
        ])
        .build();
    let ally_reg0 = sb.view(ally_b).hp_regen;
    for key in [
        "item_ring_of_regen",
        "item_black_king_bar",
        "item_aeon_disk",
        "item_infused_raindrop",
        "item_sphere",
        "item_magic_wand",
    ] {
        sb.hero(owner_b).put_item(key, ally_b);
        sb.wait_for_item(ally_b, key, secs(2.0));
    }
    assert_eq!(
        sb.view(ally_b).hp_regen,
        ally_reg0,
        "borrowed Ring of Regen grants 0 HP regen"
    );
    let bkb_slot = sb.view(ally_b).slot_of("item_black_king_bar").unwrap();
    sb.hero(ally_b)
        .try_order(Order::Use {
            slot: bkb_slot,
            target: Target::None,
        })
        .expect_any_rejected();
    // Borrowed Linken's does NOT block Hex; borrowed Wand does NOT steal charge from ally's own Stick!
    sb.hero(foe_b).cast_on(AbilityId::HEX, ally_b).until_cast();
    assert!(
        sb.view(ally_b).has_status(StatusFlags::MUTED),
        "borrowed Linken's does not block Hex"
    );
    assert_eq!(
        sb.view(ally_b).item_charges("item_magic_wand"),
        0,
        "borrowed Wand collects 0 charges"
    );
    assert_eq!(
        sb.view(ally_b).item_charges("item_magic_stick"),
        1,
        "owned Stick still gets charge"
    );
    // Borrowed Raindrops & Aeon Disk do NOT trigger on enemy damage!
    sb.hero(foe_b).damage_on(ally_b, 300, DamageKind::Magical);
    assert_eq!(
        sb.view(ally_b).item_charges(ItemId::INFUSED_RAINDROP),
        6,
        "borrowed Raindrops block nothing"
    );
    assert!(
        !sb.view(ally_b).has_effect(EffectId::AEON_DISK_BUFF),
        "borrowed Aeon Disk does not proc"
    );

    // 3. Stonefeather Satchel neutral toggle works cleanly over the wire (6s CD)!
    let tier_st = neutral_tier_of("item_stonefeather_satchel").unwrap();
    let (mut sst, [hst, _]) = TestServer::builder()
        .arena_defaults()
        .seed(501)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();
    sst.hero(hst)
        .equip_neutral(tier_st, "item_stonefeather_satchel", None, false);
    let before = sst.view(hst).neutral.unwrap().active;
    sst.hero(hst).use_slot_on(ItemSlot::NEUTRAL, Target::None);
    assert_eq!(
        sst.view(hst).neutral.unwrap().active,
        !before,
        "Stonefeather Satchel toggles cleanly"
    );
    sst.advance(secs(6.2));
    sst.hero(hst).use_slot_on(ItemSlot::NEUTRAL, Target::None);
    assert_eq!(
        sst.view(hst).neutral.unwrap().active,
        before,
        "Stonefeather Satchel toggles back after 6s CD"
    );
}

#[test]
fn starforge_celestial_flare_starts_when_hex_expires_during_earth_spike() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Starforge Celestial Flare starts when Lion's Hex expires during Lion's own Earth Spike stun.
    let (mut ss, [lion, axes]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA)
                .learn(Ab::EARTH_SPIKE, 1)
                .item("item_starforge")
                .item("item_sheepstick"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    ss.hero(lion).control(lion, ControlKind::Disarm, secs(15.0));
    ss.hero(axes).control(axes, ControlKind::Disarm, secs(15.0));
    ss.hero(lion)
        .use_item_on("item_sheepstick", axes)
        .until_cast();
    ss.wait_for_status(axes, StatusFlags::HEXED, secs(1.0));
    assert!(ss.view(axes).has_status(StatusFlags::HEXED));
    ss.advance(secs(2.0));
    ss.hero(lion).cast_on(Ab::EARTH_SPIKE, axes).until_cast();
    ss.wait_until(secs(1.5), "Hex expires while Earth Spike stuns", |s| {
        !s.view(axes).has_status(StatusFlags::HEXED)
    });
    assert!(ss.view(axes).has_status(StatusFlags::STUNNED));
    assert_eq!(
        ss.view(axes)
            .effects
            .iter()
            .filter(|e| e.id == Ef::STARFORGE_FROSTFIRE_BURN)
            .count(),
        1,
        "Starforge triggers Celestial Flare when Hex ends during Earth Spike stun"
    );
}

#[test]
fn hand_of_midas_reports_transmute_as_item_attributed_hp_removal() {
    use bota_core::NeutralKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [fv, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .item("item_hand_of_midas"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
        ])
        .build();
    let troll = s.spawn_demo_neutral_at(
        fv,
        NeutralKind::DarkTroll,
        ARENA_WEST + Vec2::from_ints(175, 0),
    );
    let mark = s.checkpoint();
    s.hero(fv)
        .use_item_on("item_hand_of_midas", troll)
        .until_cast_within(secs(1.0));
    s.wait_for_unit_gone(troll, secs(0.5));
    let dmg: Vec<_> = s
        .events_for(fv)
        .since(mark)
        .all()
        .take_while(|e| !matches!(e.kind, EventKind::Died { unit, .. } if unit == troll.id()))
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor,
                removal,
                ..
            } if target == troll.id() => Some((inflictor, removal)),
            _ => None,
        })
        .collect();
    assert_eq!(
        dmg,
        vec![(Some(Inflictor::Item(ItemId::HAND_OF_MIDAS)), true)]
    );
}

#[test]
fn berserkers_sabatons_slow_resistance_decreases_at_low_health() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let speed_at = |health: u8| -> Fixed {
        let (mut s, [lina, lich]) = TestServer::arena_duel_at(HeroId::LINA, HeroId::LICH, 250);
        s.hero(lina)
            .item("item_berserkers_sabatons")
            .use_item("item_berserkers_sabatons");
        s.hero(lich).learn(AbilityId::FROST_BLAST, 1);
        assert!(s.view(lina).has_status(StatusFlags::PHASED));
        s.hero(lina).set_pools(health, 100);
        s.hero(lich).cast_on(AbilityId::FROST_BLAST, lina);
        s.wait_until(secs(1.0), "Lina slowed", |s| {
            s.view(lina).has_status(StatusFlags::SLOWED)
        });
        s.view(lina).move_speed
    };
    assert!(speed_at(40) < speed_at(100));
}

#[test]
fn berserkers_sabatons_mordiggians_oath_speeds_turning() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;

    let turn_angle = |active: bool| -> u16 {
        let (mut s, [sven, _lina]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LINA, 900);
        s.hero(sven)
            .item("item_berserkers_sabatons")
            .face_toward(east(ARENA_WEST, 700));
        if active {
            s.hero(sven).use_item("item_berserkers_sabatons");
            assert!(s.view(sven).has_status(StatusFlags::PHASED));
        }
        let start = s.view(sven).facing;
        let behind = east(s.view(sven).pos, -400);
        s.hero(sven).move_to(behind);
        s.advance(ms(40));
        bota_core::facing_gap(start, s.view(sven).facing)
    };
    assert!(turn_angle(true) > turn_angle(false));
}

#[test]
fn starforge_burn_starts_when_its_owners_hex_ends_during_an_allied_shackle() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [lion, ss, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .item("item_starforge")
                .item("item_sheepstick")
                .facing(east(ARENA_WEST, 160)),
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(east(ARENA_WEST, -100))
                .level(18)
                .max_abilities()
                .refresh()
                .facing(east(ARENA_WEST, 160)),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 160))
                .level(18),
        ])
        .build();
    s.hero(lion)
        .use_item_on("item_sheepstick", axe)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::HEXED));
    s.advance(secs(1.2));
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe);
    s.advance(secs(1.85));
    let v = s.view(axe);
    assert!(!v.has_status(StatusFlags::HEXED) && v.has_status(StatusFlags::STUNNED));
    assert!(v.has_effect(EffectId::STARFORGE_FROSTFIRE_BURN));
}

#[test]
fn armlet_unholy_strength_shows_its_health_drain_in_the_owners_regeneration() {
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [axe, _lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_armlet"),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let off = s.view(axe).hp_regen;
    s.hero(axe)
        .use_item("item_armlet")
        .until_effect(axe, EffectId::UNHOLY_STRENGTH);
    s.advance(secs(0.8));
    let on = s.view(axe).hp_regen;
    assert!(
        on < Fixed::ZERO,
        "Armlet drain must make regen negative: off={off:?}, on={on:?}"
    );
}

#[test]
fn meteor_hammer_impact_destroys_trees_in_400_radius() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lion, _axe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::AXE, 800);
    let (tree_idx, tree_pos) = s.nearest_tree(ARENA_WEST);
    let approach = bota_core::move_towards(tree_pos, ARENA_WEST, Fixed::from_int(350));
    s.hero(lion).at(approach).item(ItemId::METEOR_HAMMER);
    assert!(!s.view_of(lion).felled_trees.contains(&tree_idx));
    s.hero(lion).use_item_on(ItemId::METEOR_HAMMER, tree_pos);
    s.wait_until(secs(3.2), "Meteor Hammer fells tree", |s| {
        s.view_of(lion).felled_trees.contains(&tree_idx)
    });
}

#[test]
fn manta_style_shuffles_real_hero_position_across_seeds() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use std::collections::BTreeSet;

    let mut stayed = 0usize;
    let mut moved = 0usize;
    let mut distinct = BTreeSet::new();
    for seed in 1u8..=24 {
        let (mut s, [axe, _sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(1200)),
            ])
            .build();
        s.hero(axe).item(ItemId::MANTA);
        let origin = s.view(axe).pos;
        s.hero(axe).use_item(ItemId::MANTA).until_cast();
        s.advance(ms(350));
        let pos = s.view(axe).pos;
        distinct.insert((pos.x.raw, pos.y.raw));
        if pos == origin {
            stayed += 1;
        } else {
            moved += 1;
        }
    }
    assert!(stayed > 0 && moved > 0 && distinct.len() >= 3);
}

#[test]
fn aeon_disk_partial_clamp_still_grants_attack_lifesteal() {
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .item("item_satanic")
                .item("item_rapier")
                .item("item_rapier"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(120))
                .item("item_aeon_disk"),
        ])
        .build();
    s.advance(secs(7.0));
    s.hero(sven).set_pools(50, 100);
    let sven_hp0 = s.view(sven).hp;
    let axe_hp0 = s.view(axe).hp;
    s.hero(sven).attack(axe);
    s.wait_for_effect(axe, Ef::AEON_DISK_BUFF, secs(1.5));
    let dealt = axe_hp0 - s.view(axe).hp;
    assert!(
        dealt >= 150,
        "triggering attack dealt clamped damage ({dealt})"
    );
    let gained = s.view(sven).hp - sven_hp0;
    let expected = dealt * 25 / 100;
    assert!(
        (expected..=expected + 10).contains(&gained),
        "25% Satanic lifesteal on {dealt} clamped damage = {expected}, gained {gained}"
    );
}

/// M1 / items-01 #4: Aeon Disk Combo Breaker must NOT block HP Removal (`DOTA_DAMAGE_FLAG_HPLOSS`),
/// such as Necrophos's Heartstopper Aura.
#[test]
fn aeon_disk_combo_breaker_does_not_block_hp_removal() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [axe, necro]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .max_abilities()
            .item(ItemId::AEON_DISK)
            .pools(72, 100),
        Seat::dire(HeroId::NECROPHOS)
            .east(200)
            .level(15)
            .max_abilities(),
    ])
    .build();

    s.hero(necro)
        .attack(axe)
        .until_effect(axe, EffectId::AEON_DISK_BUFF);
    s.hero(necro).stop();

    let hploss_dmg = s
        .measure(axe, |s| s.advance(secs(1.5)))
        .damaged(axe)
        .removal(true)
        .amounts();
    s.expect_effect(axe, EffectId::AEON_DISK_BUFF);
    // Rank-four Heartstopper deals 2.3% of 1,730 maximum HP per second,
    // every 0.2 s, through level-15 Axe's 30.05% resistance.
    assert!(!hploss_dmg.is_empty());
    assert!(
        hploss_dmg.iter().all(|&amount| amount == 6),
        "{hploss_dmg:?}"
    );
}

/// M4 / items-01 #5: Manta Style illusions must inherit active Armlet Unholy Strength.
#[test]
fn armlet_unholy_strength_is_inherited_by_manta_illusions() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(11)
            .max_abilities()
            .items([ItemId::ARMLET, ItemId::MANTA]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(sven)
        .use_item(ItemId::ARMLET)
        .until_effect(sven, EffectId::UNHOLY_STRENGTH);
    let illusions = s.spawn_manta_illusions(sven);
    assert!(!illusions.is_empty(), "setup: Manta illusions must exist");
    for ill in illusions {
        s.expect_effect(ill, EffectId::UNHOLY_STRENGTH);
    }
}

/// items-05 B4 & B5: Mjollnir Static Charge must ignore invisible enemies AND strike
/// primary attacker + up to 4 additional visible enemies (5 total).
#[test]
fn mjollnir_static_charge_ignores_invis_and_strikes_five_total() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [axe, sniper, bh, s3, s4, s5, s6]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .item(ItemId::MJOLLNIR),
        Seat::dire(HeroId::SNIPER)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(RIVER + Vec2::from_ints(180, 0))
            .level(15)
            .learn(AbilityId::SHADOW_WALK, 4),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(0, 260))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(0, -260))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(-260, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(200, 200))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    // Shadow Walk (20s) stays active across all attack windows.
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    for vis in [sniper, s3, s4, s5, s6] {
        assert!(s.can_see(axe, vis), "setup: Axe must see visible enemy");
    }
    assert!(!s.can_see(axe, bh), "setup: Axe must NOT see invisible BH");

    s.hero(axe).use_item_on(ItemId::MJOLLNIR, axe).until_cast();
    let enemies = [sniper, bh, s3, s4, s5, s6];
    let hp_before: Vec<i32> = enemies.iter().map(|&e| s.view(e).hp).collect();

    s.hero(sniper).attack(axe);
    s.wait_until(secs(15.0), "Static Charge procs on attack", |s| {
        enemies
            .iter()
            .enumerate()
            .any(|(i, &e)| s.view(e).hp < hp_before[i] - 40)
    });
    let damaged: Vec<usize> = enemies
        .iter()
        .enumerate()
        .filter(|&(i, &e)| s.view(e).hp < hp_before[i] - 40)
        .map(|(i, _)| i)
        .collect();
    assert!(
        !damaged.contains(&1),
        "Static Charge hit invisible Bounty Hunter: damaged={damaged:?} (items-05 B4)"
    );
    assert_eq!(
        damaged.len(),
        5,
        "Static Charge should hit primary + 4 others = 5 visible enemies, got {damaged:?} (items-05 B5)"
    );
}

/// items-04 B-09 & B-10: Helm of the Dominator must add +25 BASE damage (not green bonus) AND
/// apply a Basic Dispel to the dominated creep (live Dota 7.42a confirmed).
#[test]
fn helm_of_the_dominator_adds_base_damage_and_basic_dispels_creep() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;

    let (mut s, [sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_rod_of_atos")
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_east(150));
    // Root the creep with Rod of Atos (Basic Dispel) before dominating it.
    s.hero(sven)
        .use_item_on("item_rod_of_atos", creep)
        .until_cast();
    s.wait_status(creep, StatusFlags::ROOTED);

    s.hero(sven)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.expect_no_status(creep, StatusFlags::ROOTED);
}

/// items-04 B-50: Manta Style illusions must copy caster's current HP & mana (not spawn at 100%)
/// (live Dota 7.42a confirmed: 40% hero -> 40% illusions).
#[test]
fn manta_illusions_copy_current_hp_and_mana() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item(ItemId::MANTA)
            .pools(40, 50),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let ills = s.spawn_manta_illusions(sven);
    assert_eq!(
        s.unit_view(ills[0]).hp,
        s.view(sven).hp,
        "Manta illusion must copy the hero's current HP, not spawn at full HP (items-04 B-50)"
    );
}

/// I7-B01 (M7): `item_starforge` Celestial Flare triggers after Hex and Cyclone end (not only Stun).
#[test]
fn starforge_celestial_flare_triggers_when_hex_ends() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item(ItemId::STARFORGE)
            .item("item_sheepstick"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(23)
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_sheepstick", axe)
        .until_cast();
    s.wait_status(axe, StatusFlags::HEXED);
    s.wait_status_end(axe, StatusFlags::HEXED);
    s.expect_effect(axe, EffectId::STARFORGE_FROSTFIRE_BURN);
}
