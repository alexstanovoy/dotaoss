//! Protocol-only causal E2E tests for Vengeful Spirit (`npc_dota_hero_vengefulspirit`).

use bota_proto::{
    AbilityId, ControlKind, DraftedKit, EffectId, Fixed, HeroId, ItemId, SlotId, StatusFlags,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};

#[test]
fn magic_missile_damage_stun_dormant_bkb_range_talent_linkens_and_shard_bounce() {
    // 1. Base Magic Missile: 340 Magical through 27% MR -> 249, stuns target.
    let (mut s, [vs, foe]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 400);
    s.hero(vs).level(10).learn(AbilityId::MAGIC_MISSILE, 4);
    s.disarm_all(&[vs, foe], secs(30.0));
    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, foe)
        .until_cast_within(secs(1.0));
    s.wait_for_no_projectiles(vs, secs(2.0));
    assert_eq!(
        s.events_for(vs)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::MAGIC_MISSILE)
            .amounts(),
        vec![249]
    );
    assert!(s.view(foe).is_stunned());

    // 2. BKB: Magical damage lands (100), stun is dormant while BKB is active and resumes when BKB ends.
    let (mut s2, [vs2, foe2]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 400);
    s2.hero(vs2).level(10).learn(AbilityId::MAGIC_MISSILE, 4);
    s2.disarm_all(&[vs2, foe2], secs(30.0));
    s2.hero(foe2).spell_immune(secs(1.0));
    let mark2 = s2.checkpoint();
    s2.hero(vs2)
        .cast_on(AbilityId::MAGIC_MISSILE, foe2)
        .until_cast_within(secs(1.0));
    s2.wait_for_no_projectiles(vs2, secs(1.5));
    assert_eq!(
        s2.events_for(vs2)
            .since(mark2)
            .damaged(foe2)
            .by_ability(AbilityId::MAGIC_MISSILE)
            .amounts(),
        vec![100]
    );
    assert!(
        !s2.view(foe2).is_stunned(),
        "stun suppressed while BKB active"
    );
    s2.wait_for_status_end(foe2, StatusFlags::DEBUFF_IMMUNE, secs(1.5));
    assert!(
        s2.view(foe2).is_stunned(),
        "dormant Magic Missile stun activates after BKB expires"
    );

    // 3. L10 Left talent (+100 cast range: 650 -> 750) reaches 730u without walking (while rooted).
    let (mut s3, [vs3, foe3]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 730);
    s3.hero(vs3)
        .level(10)
        .learn(AbilityId::MAGIC_MISSILE, 4)
        .control(vs3, ControlKind::Root, secs(10.0));
    s3.disarm_all(&[vs3, foe3], secs(10.0));
    // Without L10L, rooted VS at 730u cannot reach 650u range.
    let mark_short = s3.checkpoint();
    s3.hero(vs3).cast_on(AbilityId::MAGIC_MISSILE, foe3);
    s3.advance(secs(0.6));
    assert!(
        !s3.events_for(vs3)
            .since(mark_short)
            .casts()
            .by_seat(vs3)
            .ability(AbilityId::MAGIC_MISSILE)
            .any(),
        "without L10L talent, 730u exceeds 650 cast range"
    );
    s3.hero(vs3).stop();
    s3.hero(vs3).talent(TalentSlot(0));
    s3.hero(vs3)
        .cast_on(AbilityId::MAGIC_MISSILE, foe3)
        .until_cast_within(secs(1.0));

    // 4. Aghanim's Shard: bounces full 340 Magical damage to nearby creep.
    let (mut s4, [vs4, foe4]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 400);
    s4.hero(vs4)
        .level(10)
        .learn(AbilityId::MAGIC_MISSILE, 4)
        .shard();
    s4.disarm_all(&[vs4, foe4], secs(30.0));
    let creep =
        s4.spawn_demo_melee_creep(vs4, Team::Dire, s4.view(foe4).pos + Vec2::from_ints(250, 0));
    let mark4 = s4.checkpoint();
    s4.hero(vs4)
        .cast_on(AbilityId::MAGIC_MISSILE, foe4)
        .until_cast_within(secs(1.0));
    s4.wait_for_no_projectiles(vs4, secs(2.5));
    assert_eq!(
        s4.events_for(vs4)
            .since(mark4)
            .damaged_unit(creep.id())
            .by_ability(AbilityId::MAGIC_MISSILE)
            .amounts(),
        vec![340],
        "Shard Magic Missile bounces to nearby creep"
    );

    // 5. Linken's Sphere blocks Magic Missile on impact.
    let (mut s5, [vs5, foe5]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 400);
    s5.hero(vs5).level(10).learn(AbilityId::MAGIC_MISSILE, 4);
    s5.hero(foe5).item(ItemId::LINKENS_SPHERE);
    s5.disarm_all(&[vs5, foe5], secs(30.0));
    let mark5 = s5.checkpoint();
    s5.hero(vs5)
        .cast_on(AbilityId::MAGIC_MISSILE, foe5)
        .until_cast_within(secs(1.0));
    s5.wait_for_no_projectiles(vs5, secs(2.0));
    assert_eq!(
        s5.events_for(vs5)
            .since(mark5)
            .damaged(foe5)
            .by_ability(AbilityId::MAGIC_MISSILE)
            .total(),
        0,
        "Linken's must block Magic Missile"
    );
}

#[test]
fn wave_of_terror_damage_outgoing_reduction_and_l20_steal_talent() {
    let (mut s, [vs, foe]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 400);
    s.hero(vs)
        .level(20)
        .learn(AbilityId::WAVE_OF_TERROR, 4)
        .talent(TalentSlot(3)) // L15R: -3 armor
        .talent(TalentSlot(5)); // L20R: 25% steal
    s.disarm_all(&[vs, foe], secs(30.0));

    let foe_armor0 = s.view(foe).armor;
    let foe_dmg0 = s.view(foe).attack_damage_min;
    let vs_armor0 = s.view(vs).armor;
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();

    s.hero(vs)
        .cast_on(AbilityId::WAVE_OF_TERROR, foe_pos)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::WAVE_OF_TERROR, secs(1.5));

    assert_eq!(
        s.events_for(vs)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::WAVE_OF_TERROR)
            .amounts(),
        vec![88]
    );
    assert_eq!(s.view(foe).armor, foe_armor0 - Fixed::from_int(9));
    assert!(s.view(foe).attack_damage_min < foe_dmg0);
    assert!(s.view(vs).has_effect(EffectId::WAVE_OF_TERROR_BUFF));
    assert!(s.view(vs).armor > vs_armor0);
}

#[test]
fn vengeance_aura_buffs_allied_heroes_only_and_respects_break() {
    let (mut s, [vs, _foe]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 800);
    let base_dmg = s.view(vs).attack_damage_min;
    let creep = s.spawn_demo_melee_creep(vs, Team::Radiant, ARENA_WEST);
    s.hero(vs).level(10).learn(AbilityId::VENGEANCE_AURA, 4);
    s.wait_for_effect(vs, EffectId::VENGEANCE_AURA, secs(1.0));
    assert!(
        !s.unit_view(creep).has_effect(EffectId::VENGEANCE_AURA),
        "Vengeance Aura applies only to allied heroes, not creeps"
    );
    assert!(s.view(vs).attack_damage_min > base_dmg);

    // Break disables Vengeance Aura emission; after linger expires, buff drops.
    s.apply_silver_edge_break(vs);
    s.wait_for_effect_end(vs, EffectId::VENGEANCE_AURA, secs(2.0));
}

#[test]
fn nether_swap_ally_through_spell_block_enemy_bkb_pierce_range_and_single_lotus_reflection() {
    // 1. Allied swap exchanges positions through Linken's Sphere and grants barrier shield.
    let (mut s, [vs, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::NETHER_SWAP, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    let vs0 = s.view(vs).pos;
    let ally0 = s.view(ally).pos;
    s.hero(vs)
        .cast_on(AbilityId::NETHER_SWAP, ally)
        .until_cast_within(secs(1.0));
    assert_eq!(s.view(vs).pos, ally0);
    assert_eq!(s.view(ally).pos, vs0);
    assert!(s.view(ally).has_effect(EffectId::NETHER_SWAP_SHIELD));

    // 2. Enemy swap: cast range scales 850/975/1100 (verified while rooted), pierces BKB, deals 132.
    let (mut s2, [vs2, foe2]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 1050);
    s2.hero(vs2)
        .level(18)
        .learn(AbilityId::NETHER_SWAP, 1)
        .control(vs2, ControlKind::Root, secs(15.0));
    s2.disarm_all(&[vs2, foe2], secs(15.0));
    // At rank 1 (range 850), 1050 is out of range while rooted.
    let mark_r1 = s2.checkpoint();
    s2.hero(vs2).cast_on(AbilityId::NETHER_SWAP, foe2);
    s2.advance(secs(0.6));
    assert!(
        !s2.events_for(vs2)
            .since(mark_r1)
            .casts()
            .by_seat(vs2)
            .ability(AbilityId::NETHER_SWAP)
            .any(),
        "L1 Nether Swap (850 range) cannot reach 1050u"
    );
    // Raise to rank 3 (1100 range): reaches 1050u and swaps through BKB!
    s2.hero(vs2).stop();
    s2.hero(vs2).learn(AbilityId::NETHER_SWAP, 2);
    s2.activate_bkb(foe2);
    let h_start = s2.view(vs2).pos;
    let e_start = s2.view(foe2).pos;
    let mark_r3 = s2.checkpoint();
    s2.hero(vs2)
        .cast_on(AbilityId::NETHER_SWAP, foe2)
        .until_cast_within(secs(1.0));
    assert_eq!(s2.view(vs2).pos, e_start);
    assert_eq!(s2.view(foe2).pos, h_start);
    assert_eq!(
        s2.events_for(vs2)
            .since(mark_r3)
            .damaged(foe2)
            .by_ability(AbilityId::NETHER_SWAP)
            .amounts(),
        vec![132]
    );
    assert!(s2.view(vs2).has_effect(EffectId::NETHER_SWAP_SHIELD));

    // 3. Single Lotus Orb reflection swaps twice -> both return to start positions.
    let (mut s3, [vs3, foe3]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 500);
    s3.hero(vs3).level(18).learn(AbilityId::NETHER_SWAP, 3);
    s3.disarm_all(&[vs3, foe3], secs(15.0));
    s3.activate_lotus(foe3);
    let h0 = s3.view(vs3).pos;
    let e0 = s3.view(foe3).pos;
    s3.hero(vs3)
        .cast_on(AbilityId::NETHER_SWAP, foe3)
        .until_cast_within(secs(1.0));
    assert_eq!(s3.view(vs3).pos, h0);
    assert_eq!(s3.view(foe3).pos, e0);
}

#[test]
fn retribution_and_scepter_strong_illusion_full_respawn_survival_shard_hex_and_respawn() {
    let (mut s, [vs, foe]) =
        TestServer::arena_duel_facing(HeroId::VENGEFUL_SPIRIT, HeroId::PUDGE, 400);
    s.hero(vs)
        .level(12)
        .learn(AbilityId::MAGIC_MISSILE, 4)
        .learn(AbilityId::VENGEANCE_AURA, 4)
        .scepter()
        .shard();
    s.disarm_all(&[foe], secs(90.0));

    s.kill_attributed(foe, vs);
    s.wait_for_death(vs, secs(1.0));

    assert!(s.view(foe).has_effect(EffectId::RETRIBUTION_TRACKER));
    assert!(
        s.player(vs).respawn_remaining() > secs(4.0),
        "L12 hero has multi-second respawn timer"
    );

    let ill = s.require_unit(vs, |u| {
        u.is_illusion && u.effects.iter().any(|e| e.id == EffectId::VENGEANCE_HYBRID)
    });
    // Strong Illusion survives past 3.5s (no premature despawn).
    s.advance(secs(3.5));
    assert!(s.try_unit_view(ill).is_some());

    // Strong Illusion survives instant illusion-kill spells (Lion Hex + Mana Drain).
    let lion = s.spawn_created_hero(
        foe,
        HeroId::LION,
        false,
        ARENA_WEST + Vec2::from_ints(300, 150),
    );
    s.unit(lion)
        .level(10)
        .learn(AbilityId::HEX, 1)
        .learn(AbilityId::MANA_DRAIN, 1)
        .refresh();
    s.unit(lion)
        .cast_on(AbilityId::HEX, ill)
        .until_cast_within(secs(1.5));
    assert!(s.unit_view(ill).has_effect(EffectId::LION_VOODOO));
    assert!(
        s.try_unit_view(ill).is_some(),
        "Strong Illusion survives Hex"
    );
    s.unit(lion)
        .cast_on(AbilityId::MANA_DRAIN, ill)
        .until_cast_within(secs(1.5));
    s.advance(secs(0.3));
    assert!(
        s.try_unit_view(ill).is_some(),
        "Strong Illusion survives Mana Drain"
    );
    s.unit(lion).remove_hero();
    s.wait_until(secs(4.0), "Hex ends on Strong Illusion", |srv| {
        !srv.unit_view(ill).has_effect(EffectId::LION_VOODOO)
    });

    // Strong Illusion casts Shard Magic Missile through real order path (298 on killer + 340 bounce).
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, s.view(foe).pos + Vec2::from_ints(200, 0));
    let mark = s.checkpoint();
    s.unit(ill)
        .cast_on(AbilityId::MAGIC_MISSILE, foe)
        .until_cast_within(secs(1.5));
    s.wait_for_no_projectiles(vs, secs(2.5));
    let mm_dmg = s
        .events_for(vs)
        .since(mark)
        .damaged(foe)
        .by_ability(AbilityId::MAGIC_MISSILE)
        .amounts();
    // 340 * 1.20 Retribution = 408 raw Magical through killer's MR (~27% -> 296..=298, vs ~247 without).
    assert!(
        mm_dmg.len() == 1 && (294..=300).contains(&mm_dmg[0]),
        "Retribution +20% amplifies Magic Missile against killer (got {mm_dmg:?})"
    );
    assert_eq!(
        s.events_for(vs)
            .since(mark)
            .damaged_unit(creep.id())
            .by_ability(AbilityId::MAGIC_MISSILE)
            .amounts(),
        vec![340],
        "Strong Illusion inherits Shard and bounces Magic Missile"
    );

    // Wait out real respawn timer: VS respawns at Strong Illusion's location and illusion despawns.
    s.unit(ill).hold();
    let ill_pos = s.unit_view(ill).pos;
    s.wait_for_respawn(vs, secs(60.0));
    assert!(
        s.view(vs).pos.within(ill_pos, Fixed::from_int(32)),
        "VS must respawn at Strong Illusion position (expected {ill_pos:?}, got {:?})",
        s.view(vs).pos
    );
    assert!(s.try_unit_view(ill).is_none());

    // ResetHero cleans up Retribution tracker.
    s.hero(vs).reset_hero();
    assert!(!s.view(foe).has_effect(EffectId::RETRIBUTION_TRACKER));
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
                [
                    AbilityId::MAGIC_MISSILE,
                    AbilityId::WAVE_OF_TERROR,
                    AbilityId::VENGEANCE_AURA,
                ],
                AbilityId::DIVIDED_WE_STAND,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::MAGIC_MISSILE, 1)
                .learn(AbilityId::WAVE_OF_TERROR, 1)
                .learn(AbilityId::VENGEANCE_AURA, 1)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();

    let main_id = s.view(vs).id;
    let clone = s.require_unit(vs, |u| {
        u.id != main_id && u.hero == Some(HeroId::VENGEFUL_SPIRIT) && !u.is_illusion
    });
    let death_spot = ARENA_WEST + Vec2::from_ints(-1500, 0);
    s.unit(clone).at(death_spot);
    s.kill_unit_attributed(killer, clone);
    s.wait_for_death(vs, secs(1.0));

    let ill = s.require_unit(vs, |u| {
        u.is_illusion && u.effects.iter().any(|e| e.id == EffectId::VENGEANCE_HYBRID)
    });
    assert_eq!(s.unit_view(ill).pos, death_spot);
    assert!(s.view(killer).has_effect(EffectId::RETRIBUTION_TRACKER));

    let respawn_spot = death_spot + Vec2::from_ints(-500, 0);
    s.unit(ill).at(respawn_spot);
    s.wait_for_respawn(vs, secs(3.0));
    assert_eq!(s.view(vs).pos, respawn_spot);
    assert!(s.try_unit_view(ill).is_none());
}

#[test]
fn vengeful_spirit_shard_magic_missile_bounce_uses_aether_lens_range() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Vengeful Spirit Shard Magic Missile bounce uses Aether Lens cast range (580u).
    {
        let (mut s, [vs, axe, pudge]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                    .at(ARENA)
                    .level(18)
                    .max_abilities()
                    .shard()
                    .item("item_aether_lens"),
                SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(780)),
            ])
            .build();
        let m = s.checkpoint();
        s.hero(vs).cast_on(Ab::MAGIC_MISSILE, axe).until_cast();
        s.advance(secs(2.0));
        assert!(
            s.events_for(vs)
                .since(m)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::MAGIC_MISSILE))
                .any()
        );
        assert!(
            s.events_for(vs)
                .since(m)
                .damaged(pudge)
                .by(Inflictor::Ability(Ab::MAGIC_MISSILE))
                .any()
        );
    }
}

#[test]
fn caduceus_does_not_damage_a_target_that_disjoints_magic_missile() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [vs, jugg]) =
        TestServer::arena_duel_at(HeroId::VENGEFUL_SPIRIT, HeroId::JUGGERNAUT, 500);
    s.hero(vs)
        .learn(AbilityId::MAGIC_MISSILE, 1)
        .item(ItemId::CADUCEUS);
    s.hero(jugg).item(ItemId::MANTA);
    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, jugg)
        .until_launched();
    s.hero(jugg).use_item(ItemId::MANTA);
    s.advance(secs(1.0));
    s.events_for(jugg)
        .since(mark)
        .damaged(jugg)
        .by(Inflictor::Ability(AbilityId::MAGIC_MISSILE))
        .assert_none();
    s.events_for(jugg)
        .since(mark)
        .damaged(jugg)
        .by(Inflictor::Item(ItemId::CADUCEUS))
        .assert_none();
}

#[test]
fn nether_swap_interrupts_an_allied_town_portal_channel() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::SlotId;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [vs, cm, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(arena_east(250)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(vs).level(18).max_abilities().at(ARENA_WEST).stop();
    s.hero(cm).at(arena_east(250)).refresh().stop();
    s.hero(cm).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.wait_until(secs(0.6), "CM channels TP", |s| {
        s.view_of(cm)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    });
    s.hero(vs).cast_on(AbilityId::NETHER_SWAP, cm).until_cast();
    s.advance(ms(800));
    assert!(
        !s.view_of(cm)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    );
}

#[test]
fn vengeful_spirit_retribution_treads_and_scepter_illusion_vision() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [vs, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                .at(ARENA)
                .level(7)
                .learn(Ab::VENGEANCE_AURA, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2500)),
        ])
        .build();
    s.time_of_day(false);
    let ms0 = s.view(vs).move_speed;
    s.hero(vs).item("item_power_treads");
    s.advance(ms(100));
    assert_eq!(
        s.view(vs).move_speed - ms0,
        Fixed::from_int(55),
        "Retribution grants melee +55 MS on Power Treads"
    );

    s.hero(vs).scepter().suicide();
    s.advance(ms(200));
    let illusion = s
        .view_of(vs)
        .units()
        .find(|u| u.has_effect(Ef::VENGEANCE_HYBRID))
        .expect("Scepter spawns VENGEANCE_HYBRID strong illusion");
    assert_eq!(
        illusion.vision_radius,
        Some(Fixed::from_int(1800)),
        "Scepter strong illusion keeps full 1800 daytime hero vision"
    );
}
