//! Protocol-only causal E2E tests for Vengeful Spirit (`npc_dota_hero_vengefulspirit`).

use crate::common::*;
use bota_proto::{DraftedKit, ItemSlot, Order, SlotId, Target};

fn me() -> Seat {
    Seat::rad(Hero::VENGEFUL_SPIRIT)
}

#[test]
fn magic_missile_deals_damage_and_stuns() {
    let (mut s, [vs, foe]) = duel(me().level(10).learn(Ab::MAGIC_MISSILE, 4), pudge_at(400));
    // 340 Magical through 27% MR -> 249, stuns target.
    let hits = s
        .measure(vs, |s| {
            s.hero(vs)
                .cast_on(Ab::MAGIC_MISSILE, foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .by(Ab::MAGIC_MISSILE)
        .amounts();
    assert_eq!(hits, [249]);
    assert!(s.view(foe).is_stunned());
}

#[test]
fn magic_missile_damages_bkb_and_activates_dormant_stun_after_expiry() {
    let (mut s, [vs, foe]) = duel(me().level(10).learn(Ab::MAGIC_MISSILE, 4), pudge_at(400));
    s.hero(foe).spell_immune(secs(1.0));
    let hits = s
        .measure(vs, |s| {
            s.hero(vs)
                .cast_on(Ab::MAGIC_MISSILE, foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .by(Ab::MAGIC_MISSILE)
        .amounts();
    assert_eq!(hits, [100]);
    assert!(!s.view(foe).is_stunned());
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert!(s.view(foe).is_stunned());
}

#[test]
fn magic_missile_l10_range_talent_reaches_730u_while_rooted() {
    let (mut s, [vs, foe]) = duel(me().level(10).learn(Ab::MAGIC_MISSILE, 4), pudge_at(730));
    s.hero(vs).control(vs, ControlKind::Root, secs(10.0));
    // Without L10L (+100 range: 650 -> 750), rooted VS at 730u cannot reach.
    let cast_short = s
        .measure(vs, |s| {
            s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe);
            s.advance(secs(0.6));
        })
        .casts()
        .by_seat(vs)
        .ability(Ab::MAGIC_MISSILE)
        .any();
    assert!(!cast_short);

    s.hero(vs)
        .stop()
        .talent(TalentSlot(0))
        .cast_on(Ab::MAGIC_MISSILE, foe)
        .until_cast();
}

#[test]
fn magic_missile_shard_bounces_full_damage_to_nearby_creep() {
    let (mut s, [vs, foe]) = duel(
        me().level(10).learn(Ab::MAGIC_MISSILE, 4).shard(),
        pudge_at(400),
    );
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, east(s.view(foe).pos, 250));
    let hits = s
        .measure(vs, |s| {
            s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
            s.wait_for_no_projectiles(vs, secs(2.5));
        })
        .damaged(creep)
        .by(Ab::MAGIC_MISSILE)
        .amounts();
    assert_eq!(hits, [340]);
}

#[test]
fn magic_missile_is_blocked_by_linkens_on_impact() {
    let (mut s, [vs, foe]) = duel(
        me().level(10).learn(Ab::MAGIC_MISSILE, 4),
        pudge_at(400).item(Item::LINKENS_SPHERE),
    );
    assert_no_ab_dmg(&mut s, vs, foe, Ab::MAGIC_MISSILE, |s| {
        s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
        s.wait_until(secs(2.0), "Linken's absorbs Magic Missile", |s| {
            s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > secs(0.0)
        });
    });
}

#[test]
fn wave_of_terror_damage_outgoing_reduction_and_l20_steal_talent() {
    let (mut s, [vs, foe]) = duel(
        me().level(20)
            .learn(Ab::WAVE_OF_TERROR, 4)
            .talent(TalentSlot(3)) // L15R: -3 armor
            .talent(TalentSlot(5)), // L20R: 25% steal
        pudge_at(400),
    );
    let (foe_armor0, foe_dmg0, vs_armor0, foe_pos) = (
        s.view(foe).armor,
        s.view(foe).attack_damage_min,
        s.view(vs).armor,
        s.view(foe).pos,
    );
    let hits = s
        .measure(vs, |s| {
            s.hero(vs)
                .cast_on(Ab::WAVE_OF_TERROR, foe_pos)
                .until_effect(foe, Ef::WAVE_OF_TERROR);
        })
        .damaged(foe)
        .by(Ab::WAVE_OF_TERROR)
        .amounts();
    assert_eq!(hits, [88]);
    assert_eq!(s.view(foe).armor, foe_armor0 - Fixed::from_int(9));
    assert!(s.view(foe).attack_damage_min < foe_dmg0);
    s.expect_effect(vs, Ef::WAVE_OF_TERROR_BUFF);
    assert!(s.view(vs).armor > vs_armor0);
}

#[test]
fn vengeance_aura_buffs_allied_heroes_only_and_respects_break() {
    let (mut s, [vs, _foe]) = duel(me(), pudge_at(800));
    let base_dmg = s.view(vs).attack_damage_min;
    let creep = s.spawn_demo_melee_creep(vs, Team::Radiant, ARENA_WEST);
    s.hero(vs).level(10).learn(Ab::VENGEANCE_AURA, 4);
    s.wait_effect(vs, Ef::VENGEANCE_AURA);
    s.expect_no_effect(creep, Ef::VENGEANCE_AURA);
    assert!(s.view(vs).attack_damage_min > base_dmg);

    // Break disables Vengeance Aura emission; after linger expires, buff drops.
    s.break_passives(vs, secs(2.0));
    s.wait_for_effect_end(vs, Ef::VENGEANCE_AURA, secs(2.0));
}

#[test]
fn nether_swap_ally_swaps_through_linkens_and_grants_shield() {
    let (mut s, [vs, _foe, ally]) = arena_facing([
        me().level(18).learn(Ab::NETHER_SWAP, 3),
        pudge_at(1000),
        Seat::rad(Hero::PUDGE).east(500).item(Item::LINKENS_SPHERE),
    ]);
    let (vs0, ally0) = (s.view(vs).pos, s.view(ally).pos);
    s.hero(vs).cast_on(Ab::NETHER_SWAP, ally).until_cast();
    assert_eq!((s.view(vs).pos, s.view(ally).pos), (ally0, vs0));
    s.expect_effect(ally, Ef::NETHER_SWAP_SHIELD);
}

#[test]
fn nether_swap_enemy_scales_range_pierces_bkb_and_deals_damage() {
    let (mut s, [vs, foe]) = duel(me().level(18).learn(Ab::NETHER_SWAP, 1), pudge_at(1050));
    s.hero(vs).control(vs, ControlKind::Root, secs(15.0));
    // Rank 1 (850 range) cannot reach 1050u while rooted.
    let cast_r1 = s
        .measure(vs, |s| {
            s.hero(vs).cast_on(Ab::NETHER_SWAP, foe);
            s.advance(secs(0.6));
        })
        .casts()
        .by_seat(vs)
        .ability(Ab::NETHER_SWAP)
        .any();
    assert!(!cast_r1);

    // Rank 3 (1100 range) reaches 1050u, swaps through BKB, and deals 132.
    s.hero(vs).stop().learn(Ab::NETHER_SWAP, 2);
    s.activate_bkb(foe);
    let (h0, e0) = (s.view(vs).pos, s.view(foe).pos);
    let hits = s
        .measure(vs, |s| {
            s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
        })
        .damaged(foe)
        .by(Ab::NETHER_SWAP)
        .amounts();
    assert_eq!((s.view(vs).pos, s.view(foe).pos), (e0, h0));
    assert_eq!(hits, [132]);
    s.expect_effect(vs, Ef::NETHER_SWAP_SHIELD);
}

#[test]
fn nether_swap_lotus_reflects_once_returning_both_to_start() {
    let (mut s, [vs, foe]) = duel(me().level(18).learn(Ab::NETHER_SWAP, 3), pudge_at(500));
    s.activate_lotus(foe);
    let (h0, e0) = (s.view(vs).pos, s.view(foe).pos);
    s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    assert_eq!((s.view(vs).pos, s.view(foe).pos), (h0, e0));
}

#[test]
fn retribution_and_scepter_strong_illusion_full_respawn_survival_shard_hex_and_respawn() {
    let (mut s, [vs, foe]) = arena_facing([
        me().level(12)
            .skills(&[(Ab::MAGIC_MISSILE, 4), (Ab::VENGEANCE_AURA, 4)])
            .scepter()
            .shard(),
        pudge_at(400).passive(),
    ]);

    s.kill_credited(foe, vs);
    s.wait_death(vs);
    s.expect_effect(foe, Ef::RETRIBUTION_TRACKER);
    assert!(s.player(vs).respawn_remaining() > secs(4.0));

    let ill = s.wait_spawn(vs, "Scepter Strong Illusion", |u| {
        u.is_illusion && u.effects.iter().any(|e| e.id == Ef::VENGEANCE_HYBRID)
    });
    // Strong Illusion survives past 3.5s and survives instant illusion-kill spells (Hex + Mana Drain).
    s.advance(secs(3.5));
    assert!(s.try_unit_view(ill).is_some());

    let lion = s.spawn_created_hero(
        foe,
        Hero::LION,
        false,
        ARENA_WEST + bota_proto::Vec2::from_ints(300, 150),
    );
    s.unit(lion)
        .level(10)
        .skills(&[(Ab::HEX, 1), (Ab::MANA_DRAIN, 1)])
        .refresh()
        .cast_on(Ab::HEX, ill)
        .until_effect(ill, Ef::LION_VOODOO);
    assert!(s.try_unit_view(ill).is_some());
    s.unit(lion).cast_on(Ab::MANA_DRAIN, ill).until_cast();
    s.advance(secs(0.3));
    assert!(s.try_unit_view(ill).is_some());
    s.unit(lion).remove_hero();
    s.wait_for_effect_end(ill, Ef::LION_VOODOO, secs(4.0));

    // Strong Illusion casts Shard Magic Missile through real order path (294..=300 on killer + 340 bounce).
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, east(s.view(foe).pos, 200));
    let log = s.measure(vs, |s| {
        s.unit(ill).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
        s.wait_for_no_projectiles(vs, secs(2.5));
    });
    let mm_dmg = log.damaged(foe).by(Ab::MAGIC_MISSILE).amounts();
    assert!(
        mm_dmg.len() == 1 && (294..=300).contains(&mm_dmg[0]),
        "{mm_dmg:?}"
    );
    assert_eq!(log.damaged(creep).by(Ab::MAGIC_MISSILE).amounts(), [340]);

    // VS respawns at Strong Illusion's location and illusion despawns; ResetHero clears Retribution.
    s.unit(ill).hold();
    let ill_pos = s.unit_view(ill).pos;
    s.wait_for_respawn(vs, secs(60.0));
    assert!(s.view(vs).pos.within(ill_pos, Fixed::from_int(32)));
    assert!(s.try_unit_view(ill).is_none());
    s.hero(vs).reset_hero();
    s.expect_no_effect(foe, Ef::RETRIBUTION_TRACKER);
}

#[test]
fn drafted_vengeance_illusion_from_clone_death_belongs_to_main_and_sets_respawn() {
    let (mut s, [vs, killer]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(2.0))
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::MAGIC_MISSILE, Ab::WAVE_OF_TERROR, Ab::VENGEANCE_AURA],
                Ab::DIVIDED_WE_STAND,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(12)
                .skills(&[
                    (Ab::MAGIC_MISSILE, 1),
                    (Ab::WAVE_OF_TERROR, 1),
                    (Ab::VENGEANCE_AURA, 1),
                    (Ab::DIVIDED_WE_STAND, 1),
                ])
                .scepter(),
            pudge_at(400),
        ])
        .build();

    let main_id = s.view(vs).id;
    let clone = s.wait_spawn(vs, "Meepo clone", |u| {
        u.id != main_id && u.hero == Some(Hero::VENGEFUL_SPIRIT) && !u.is_illusion
    });
    let death_spot = arena_east(-1500);
    s.unit(clone).at(death_spot);
    s.kill_credited(killer, clone);
    s.wait_death(vs);

    let ill = s.wait_spawn(vs, "Scepter Strong Illusion", |u| {
        u.is_illusion && u.effects.iter().any(|e| e.id == Ef::VENGEANCE_HYBRID)
    });
    assert_eq!(s.unit_view(ill).pos, death_spot);
    s.expect_effect(killer, Ef::RETRIBUTION_TRACKER);

    let respawn_spot = east(death_spot, -500);
    s.unit(ill).at(respawn_spot);
    s.wait_for_respawn(vs, secs(3.0));
    assert_eq!(s.view(vs).pos, respawn_spot);
    assert!(s.try_unit_view(ill).is_none());
}

#[test]
fn vengeful_spirit_shard_magic_missile_bounce_uses_aether_lens_range() {
    let (mut s, [vs, axe, pudge]) = arena_of([
        me().level(18)
            .max_abilities()
            .shard()
            .item("item_aether_lens"),
        axe_at(200),
        pudge_at(780),
    ]);
    let log = s.measure(vs, |s| {
        s.hero(vs).cast_on(Ab::MAGIC_MISSILE, axe).until_cast();
        s.wait_for_damage_on(vs, pudge, secs(2.0));
    });
    log.damaged(axe).by(Ab::MAGIC_MISSILE).assert_any();
    log.damaged(pudge).by(Ab::MAGIC_MISSILE).assert_any();
}

#[test]
fn caduceus_does_not_damage_a_target_that_disjoints_magic_missile() {
    let (mut s, [vs, jugg]) = arena_of([
        me().learn(Ab::MAGIC_MISSILE, 1).item(Item::CADUCEUS),
        dire(Hero::JUGGERNAUT, 500).item(Item::MANTA),
    ]);
    let log = s.measure(jugg, |s| {
        s.hero(vs).cast_on(Ab::MAGIC_MISSILE, jugg).until_launched();
        s.hero(jugg).use_item(Item::MANTA);
        s.advance(secs(1.0));
    });
    log.damaged(jugg).by(Ab::MAGIC_MISSILE).assert_none();
    log.damaged(jugg).by(Item::CADUCEUS).assert_none();
}

#[test]
fn nether_swap_interrupts_an_allied_town_portal_channel() {
    let (mut s, [vs, cm, _axe]) = arena_of([
        me().level(18).max_abilities(),
        Seat::rad(Hero::CRYSTAL_MAIDEN).east(250).refresh(),
        axe_at(1200),
    ]);
    s.hero(vs).stop();
    s.hero(cm).stop().order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.wait_until(secs(0.6), "CM channels TP", |s| {
        s.view_of(cm)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    });
    s.hero(vs).cast_on(Ab::NETHER_SWAP, cm).until_cast();
    s.wait_until(secs(0.8), "TP cancelled", |s| {
        !s.view_of(cm)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    });
}

#[test]
fn vengeful_spirit_retribution_treads_and_scepter_illusion_vision() {
    let (mut s, [vs, _axe]) = arena_of([me().level(7).learn(Ab::VENGEANCE_AURA, 1), axe_at(2500)]);
    s.time_of_day(false);
    let ms0 = s.view(vs).move_speed;
    s.hero(vs).item("item_power_treads");
    s.advance(ms(100));
    assert_eq!(s.view(vs).move_speed - ms0, Fixed::from_int(55));

    s.hero(vs).scepter().suicide();
    let ill = s.wait_spawn(vs, "Scepter Strong Illusion", |u| {
        u.effects.iter().any(|e| e.id == Ef::VENGEANCE_HYBRID)
    });
    assert_eq!(s.unit_view(ill).vision_radius, Some(Fixed::from_int(1800)));
}
