//! Protocol-only causal E2E tests for Templar Assassin (`npc_dota_hero_templar_assassin`, Dota 7.42a).
//!
//! Note: `ramped_inner_peace_does_not_rederive_a_meditating_templar_each_tick` remains in
//! `bota_server` as `KEPT_INTERNAL` (`World::stats_were_flushed` dirty-cache invariant).

use bota_core::DOTA_ID;
use bota_proto::{
    AbilityId, BarrierKind, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId,
    TalentSlot, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn templar_assassin_spawn_stats_and_inner_peace_innate() {
    let (mut s, [hero, foe]) =
        TestServer::arena_duel_facing(HeroId::TEMPLAR_ASSASSIN, HeroId::PUDGE, 1500);
    let s1 = s.view(hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(21));
    assert_eq!(s1.attributes.agility, Fixed::from_int(23));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(20));
    assert_eq!(s1.move_speed, Fixed::from_int(315));
    assert_eq!(s1.attack_range, Fixed::from_int(250));
    assert_eq!(s1.ability_level(AbilityId::INNER_PEACE), Some(1));

    // Reset meditation to 0 before sampling base regen (startup time already began ramping).
    s.hero(foe).damage_on(hero, 1, DamageKind::Pure);
    let base_hp_regen = s.view(hero).hp_regen;
    let base_mp_regen = s.view(hero).mana_regen;
    // Standing still past 0.2s + 1.85s ramp gives +3.0 HP/s and +2.4 MP/s at L1.
    s.advance(secs(3.0));
    assert!(s.view(hero).has_effect(EffectId::INNER_PEACE));
    assert_fixed_near(
        s.view(hero).hp_regen - base_hp_regen,
        Fixed::from_int(3),
        bota_proto::Fixed { raw: 32 },
        "L1 Inner Peace +3.0 HP/s",
    );
    assert_fixed_near(
        s.view(hero).mana_regen - base_mp_regen,
        Fixed::from_ratio(24, 10),
        bota_proto::Fixed { raw: 32 },
        "L1 Inner Peace +2.4 MP/s",
    );

    // Taking damage resets meditation.
    s.hero(foe).damage_on(hero, 100, DamageKind::Pure);
    assert!(
        !s.view(hero).has_effect(EffectId::INNER_PEACE),
        "damage resets meditation"
    );
    s.advance(secs(2.2));
    assert!(s.view(hero).has_effect(EffectId::INNER_PEACE));

    // Break disables Inner Peace meditation buff.
    s.apply_silver_edge_break(hero);
    s.advance(ms(100));
    assert!(!s.view(hero).has_effect(EffectId::INNER_PEACE));
}

#[test]
fn refraction_barrier_damage_instances_shard_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::REFRACTION, 4),
            SeatSpec::dire(HeroId::NECROPHOS)
                .at(ARENA_WEST + Vec2::from_ints(220, 0))
                .level(6)
                .learn(AbilityId::HEARTSTOPPER_AURA, 1),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let base_dmg = s.view(hero).attack_damage;

    s.hero(hero)
        .cast(AbilityId::REFRACTION)
        .until_effect(hero, EffectId::REFRACTION_ABSORB);
    assert!(s.view(hero).has_effect(EffectId::REFRACTION_DAMAGE));
    assert_eq!(s.view(hero).attack_damage, base_dmg + 60);
    assert_eq!(s.view(hero).barrier_of_kind(BarrierKind::All), 180);

    // One oversized hit consumes exactly 1 barrier instance (30) with zero spillover.
    let hp_before = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 100, DamageKind::Pure);
    assert_eq!(s.view(hero).hp, hp_before);
    assert_eq!(
        s.view(hero).barrier_remaining(EffectId::REFRACTION_ABSORB),
        150
    );

    // HP Removal (Heartstopper Aura) bypasses Refraction without consuming barrier instances!
    s.advance(secs(0.6));
    assert_eq!(
        s.view(hero).barrier_remaining(EffectId::REFRACTION_ABSORB),
        150,
        "HP Removal must not consume Refraction barrier instances"
    );

    // Attacking enemy consumes 1 Refraction damage instance (6 -> 5).
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.view(hero).effect_stacks(EffectId::REFRACTION_DAMAGE),
        Some(5)
    );

    // Shard (+30 damage, castable while stunned) + L20R (basic dispel on cast) + L25L (+4 instances = 10 -> 300 barrier).
    s.hero(hero)
        .shard()
        .talent(TalentSlot(5))
        .talent(TalentSlot(6))
        .refresh();
    s.hero(foe).control(hero, ControlKind::Stun, secs(3.0));
    s.hero(foe).control(hero, ControlKind::Root, secs(3.0));
    assert!(s.view(hero).is_stunned() && s.view(hero).is_rooted());
    s.hero(hero).cast(AbilityId::REFRACTION).until_cast();
    assert!(
        s.view(hero).is_stunned(),
        "L20R basic dispel leaves stun active while Shard allows casting Refraction while stunned"
    );
    assert!(!s.view(hero).is_rooted(), "L20R basic dispel removes root");
    assert_eq!(
        s.view(hero).barrier_remaining(EffectId::REFRACTION_ABSORB),
        300
    );
    assert_eq!(s.view(hero).attack_damage, base_dmg + 90);
}

#[test]
fn meld_invis_armor_before_damage_true_strike_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MELD, 4)
                .talent(TalentSlot(3))
                .talent(TalentSlot(4))
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::WINDRUNNER)
                .at(ARENA_WEST + Vec2::from_ints(220, 0))
                .level(7)
                .learn(AbilityId::WINDRUN, 4),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let base_range = s.view(hero).attack_range;
    s.hero(hero)
        .cast(AbilityId::MELD)
        .until_effect(hero, EffectId::MELD);
    assert!(s.view(hero).is_invisible());
    assert_eq!(s.view(hero).attack_range, base_range + Fixed::from_int(225));

    // Windrun gives 100% evasion; Meld strike has True Strike!
    s.hero(foe).cast(AbilityId::WINDRUN).until_cast();
    assert_eq!(s.view(foe).evasion, Fixed::ONE);
    let foe_armor_before = s.view(foe).armor;
    let foe_hp_before = s.view(foe).hp;

    let mark = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(!s.view(hero).has_effect(EffectId::MELD));
    assert!(s.view(foe).has_effect(EffectId::MELD_ARMOR));
    // L4 (-8) + L20L (-4) = -12 armor.
    assert_eq!(foe_armor_before - s.view(foe).armor, Fixed::from_int(12));
    let meld_dmg = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MELD))
        .total();
    assert!(
        meld_dmg > 200 && s.view(foe).hp < foe_hp_before - 200,
        "Meld strike hits through 100% evasion with armor reduction applied before damage (meld_dmg={meld_dmg})"
    );
    assert!(
        s.view(foe).has_effect(EffectId::STUNNED),
        "L25R Meld bashes target"
    );
}

#[test]
fn psi_blades_range_pure_spill_break_and_illusion_safety() {
    let (mut s, [hero, foe, behind]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::PSI_BLADES, 4)
                .item(ItemId::MANTA),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.disarm_all(&[foe, behind], secs(20.0));
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(450));

    // Psi Blades spills 100% Pure damage through BKB behind primary target.
    s.activate_bkb(behind);
    let behind_hp_before = s.view(behind).hp;
    let m0 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(s.view(behind).hp < behind_hp_before);
    s.events_for(hero)
        .since(m0)
        .damaged(behind)
        .by(Inflictor::Ability(AbilityId::PSI_BLADES))
        .kind(DamageKind::Pure)
        .positive()
        .assert_any();

    // Illusions never spill Psi Blades.
    s.hero(hero).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |srv| {
        srv.view(hero)
            .allied_illusions_of(HeroId::TEMPLAR_ASSASSIN)
            .count()
            == 2
    });
    let ill_id = s
        .view(hero)
        .allied_illusions_of(HeroId::TEMPLAR_ASSASSIN)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);
    s.unit(ill).at(ARENA_WEST);
    let m1 = s.checkpoint();
    s.unit(ill).attack(foe).until_hit();
    s.unit(ill).stop();
    s.events_for(hero)
        .since(m1)
        .damaged(behind)
        .by(Inflictor::Ability(AbilityId::PSI_BLADES))
        .assert_none();

    // Break disables Psi Blades bonus attack range (450 -> 250).
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(250));
}

#[test]
fn psionic_trap_spring_charge_cap_scepter_projection_and_reset() {
    let (mut s, [hero, foe, proj_victim]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MELD, 1)
                .learn(AbilityId::PSIONIC_TRAP, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(1150, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, proj_victim], secs(30.0));
    let foe_pos = s.view(foe).pos;

    // Undercharged trap (< 3.5s) slows & silences (Scepter) with ZERO Magical DoT.
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP, foe_pos)
        .until_cast();
    s.advance(secs(2.3));
    let m_under = s.checkpoint();
    s.hero(hero)
        .cast(AbilityId::PSIONIC_TRAP_SPRING)
        .until_effect(foe, EffectId::PSIONIC_TRAP_SLOW);
    assert!(s.view(foe).has_effect(EffectId::SILENCED));
    s.advance(secs(1.2));
    s.events_for(hero)
        .since(m_under)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
        .assert_none();

    // Charged trap (>= 3.5s) deals Magical DoT on spring.
    s.hero(hero).refresh();
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP, foe_pos)
        .until_cast();
    s.advance(secs(3.6));
    let m_charged = s.checkpoint();
    s.hero(hero)
        .cast(AbilityId::PSIONIC_TRAP_SPRING)
        .until_damage_on(foe);
    s.events_for(hero)
        .since(m_charged)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
        .kind(DamageKind::Magical)
        .positive()
        .assert_any();

    // Scepter Psionic Projection channels without breaking Meld, teleports TA to trap, and springs it at full charge!
    let far = foe_pos + Vec2::from_ints(600, 0);
    s.hero(hero).refresh();
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP, far)
        .until_cast();
    let proj_hp = s.view(proj_victim).hp;
    s.hero(hero)
        .cast(AbilityId::MELD)
        .until_effect(hero, EffectId::MELD);
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_PROJECTION, far)
        .until_cast();
    s.wait_until(secs(1.0), "TA channels Psionic Projection", |srv| {
        srv.view(hero).is_channeling()
    });
    assert!(
        s.view(hero).has_effect(EffectId::MELD),
        "Psionic Projection does not break Meld"
    );
    s.wait_until(secs(2.5), "Psionic Projection completes", |srv| {
        !srv.view(hero).is_channeling()
    });
    assert!(s.view(hero).pos.within(far, Fixed::from_int(120)));
    assert!(s.view(proj_victim).has_effect(EffectId::SILENCED));
    s.advance(secs(0.6));
    assert!(s.view(proj_victim).hp < proj_hp);

    // Trap cap (11 at L3) evicts oldest trap, and ResetHero cleans up all traps.
    let mut first_id = None;
    for i in 0..12 {
        s.hero(hero).refresh();
        s.hero(hero)
            .cast_on(AbilityId::PSIONIC_TRAP, far + Vec2::from_ints(i * 15, 0))
            .until_cast();
        if i == 0 {
            first_id = s
                .view(hero)
                .allied_summons_by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
                .next()
                .map(|u| u.id);
        }
    }
    let trap_ids: Vec<_> = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
        .map(|u| u.id)
        .collect();
    assert_eq!(trap_ids.len(), 11);
    assert!(
        !trap_ids.contains(&first_id.unwrap()),
        "oldest trap evicted"
    );

    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
            .count(),
        0
    );
}

#[test]
fn psionic_trap_learn_order_spends_one_point_for_parent_and_link() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(6),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    // Spend the first 5 points via real Order::Learn (3 Refraction + 2 Meld), leaving 1 point.
    for _ in 0..3 {
        s.hero(hero).learn_ability_order(AbilityId::REFRACTION);
    }
    for _ in 0..2 {
        s.hero(hero).learn_ability_order(AbilityId::MELD);
    }
    // Learning Psionic Trap spends the 6th and final point, unlocking linked Trap at L1.
    s.hero(hero).learn_ability_order(AbilityId::PSIONIC_TRAP);
    assert_eq!(s.view(hero).ability_level(AbilityId::PSIONIC_TRAP), Some(1));
    assert_eq!(
        s.view(hero).ability_level(AbilityId::PSIONIC_TRAP_SPRING),
        Some(1)
    );
    // Zero skill points left -> Psi Blades stays unlearned.
    let slot = s
        .view(hero)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::PSI_BLADES)
        .unwrap();
    let rej = s.hero(hero).try_order(bota_proto::Order::Learn {
        slot: bota_proto::AbilitySlot(slot as u8),
    });
    assert!(!rej.is_accepted());
    assert_eq!(s.view(hero).ability_level(AbilityId::PSI_BLADES), Some(0));
}

#[test]
fn trap_cursor_cast_and_self_detonation_target_the_selected_traps() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PSIONIC_TRAP, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    let far = ARENA_WEST + Vec2::from_ints(500, 0);
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP, ARENA_WEST)
        .until_cast();
    let near_id = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
        .next()
        .unwrap()
        .id;
    s.hero(hero).refresh();
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP, far)
        .until_cast();
    let far_id = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
        .find(|u| u.id != near_id)
        .unwrap()
        .id;

    // Alt-cast (toggle_auto) Trap targets the cursor trap (`far_id`), leaving `near_id` alive.
    s.hero(hero).toggle_auto(AbilityId::PSIONIC_TRAP_SPRING);
    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP_SPRING, far)
        .until_cast();
    assert!(s.view_of(hero).unit(far_id).is_none());
    assert!(s.view_of(hero).unit(near_id).is_some());

    // Self-detonating `near_id` via the trap's own ability slot 0 springs it cleanly.
    let near = s.unit_handle(hero, near_id);
    s.unit(near).order(bota_proto::Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: bota_proto::Target::None,
    });
    s.wait_for_unit_gone(near, secs(1.0));
}

#[test]
fn psionic_trap_does_not_block_camps_and_has_fragile_pips() {
    let map = bota_core::map_of(DOTA_ID);
    let camp = &map.camps[0];
    let at = camp.pos;
    let caster_at = camp.spawn_box.min - Vec2::from_ints(160, 0);

    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(59)
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(caster_at)
                .level(6)
                .learn(AbilityId::PSIONIC_TRAP, 1),
            SeatSpec::dire(HeroId::SVEN).at(caster_at + Vec2::from_ints(-120, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));

    s.hero(hero)
        .cast_on(AbilityId::PSIONIC_TRAP, at)
        .until_cast();
    let trap_id = s
        .view(hero)
        .allied_summons_by(Inflictor::Ability(AbilityId::PSIONIC_TRAP))
        .next()
        .expect("psionic trap")
        .id;
    let trap = s.unit_handle(hero, trap_id);
    assert_eq!(s.unit_view(trap).vision_radius, Some(Fixed::from_int(250)));

    // Neutral spawn still populates camp 0 despite the trap inside the spawn box.
    s.spawn_neutrals();
    assert!(
        s.view_of(hero)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepNeutral && u.pos.within(at, Fixed::from_int(500))),
        "Psionic Trap must not block neutral camp spawns"
    );

    // One melee attack from Sven destroys the fragile trap.
    s.hero(foe)
        .clear_modifiers(foe)
        .at(at + Vec2::from_ints(80, 0));
    s.advance(ms(100));
    s.hero(foe).attack(trap).until_hit();
    s.wait_for_unit_gone(trap, secs(1.0));
}

#[test]
fn psi_blades_spill_hits_every_victim_alike_and_carries_meld_without_bash() {
    let (mut s, [hero, foe, near, far]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TEMPLAR_ASSASSIN)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MELD, 1)
                .learn(AbilityId::PSI_BLADES, 1)
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(230, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(370, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.disarm_all(&[foe, near, far], secs(15.0));

    let dmg_without_meld = s.view(hero).attack_damage;
    let near_hp = s.view(near).hp;
    let far_hp = s.view(far).hp;
    s.hero(hero)
        .cast(AbilityId::MELD)
        .until_effect(hero, EffectId::MELD);
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();

    let near_loss = near_hp - s.view(near).hp;
    let far_loss = far_hp - s.view(far).hp;
    assert!(
        near_loss > dmg_without_meld * 70 / 100 + 15,
        "near spill includes Meld's bonus damage ({near_loss})"
    );
    assert_eq!(
        far_loss, near_loss,
        "the spill does not compound per victim"
    );
    assert!(s.view(foe).has_effect(EffectId::STUNNED));
    for victim in [near, far] {
        assert!(s.view(victim).has_effect(EffectId::MELD_ARMOR));
        assert!(!s.view(victim).has_effect(EffectId::STUNNED));
    }
}

#[test]
fn templar_assassin_psionic_projection_is_interrupted_by_root() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ta, cm]) =
        TestServer::arena_duel_at(HeroId::TEMPLAR_ASSASSIN, HeroId::CRYSTAL_MAIDEN, 350);
    s.hero(ta)
        .level(18)
        .scepter()
        .skills(&[(AbilityId::PSIONIC_TRAP, 3)]);
    s.hero(cm)
        .level(7)
        .skills(&[(AbilityId::FROSTBITE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    let trap_pos = ARENA_WEST + Vec2::from_ints(-1400, 0);
    s.hero(ta)
        .cast_on(AbilityId::PSIONIC_TRAP, trap_pos)
        .until_cast();
    s.advance(ms(450));
    let start_pos = s.view(ta).pos;
    s.hero(ta)
        .cast_on(AbilityId::PSIONIC_PROJECTION, trap_pos)
        .until_cast();
    s.advance(ms(500));
    assert!(s.view(ta).channel.is_some());
    s.hero(cm).cast_on(AbilityId::FROSTBITE, ta).until_cast();
    s.advance(secs(2.5));
    assert_eq!(s.view(ta).pos, start_pos);
    assert!(s.view(ta).channel.is_none());
    assert!(
        s.view(ta)
            .ability(AbilityId::PSIONIC_PROJECTION)
            .cooldown_left
            > 0
    );
}

#[test]
fn templar_assassin_second_stacking_meld_applies_armor_cut_before_damage() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [ta, axe]) = TestServer::arena_duel_at(HeroId::TEMPLAR_ASSASSIN, HeroId::AXE, 180);
    s.hero(ta)
        .level(15)
        .skills(&[(AbilityId::MELD, 4)])
        .item("item_refresher");
    s.hero(axe)
        .item("item_platemail")
        .item("item_platemail")
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(180));
    let armor0 = s.view(axe).armor;

    s.hero(ta).cast(AbilityId::MELD).until_cast();
    let m1 = s.checkpoint();
    s.hero(ta).attack(axe).until_hit();
    s.hero(ta).stop();
    let first = s
        .events_for(ta)
        .since(m1)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::MELD))
        .amounts()[0];
    assert!(s.view(axe).has_effect(EffectId::MELD_ARMOR));

    s.hero(ta).use_item("item_refresher").until_cast();
    s.hero(ta).cast(AbilityId::MELD).until_cast();
    let m2 = s.checkpoint();
    s.hero(ta).attack(axe).until_hit();
    s.hero(ta).stop();
    let second = s
        .events_for(ta)
        .since(m2)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::MELD))
        .amounts()[0];
    assert_eq!(
        s.view(axe)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::MELD_ARMOR)
            .count(),
        2
    );
    assert_eq!(s.view(axe).armor, armor0 - Fixed::from_int(16));
    assert!(
        second >= first + 25,
        "second Meld ({second}) must exceed first ({first}) by >= 25"
    );
}

/// H3-176 (M3): Two `templar_assassin_meld` hits stack armor reduction independently.
/// Live Dota 7.42a Run 2: `ta_a0=11.33 -> ta_a1=2.33 -> ta_a2=-9.67`, `ta_meld_mod_count=2`.
#[test]
fn templar_assassin_two_meld_strikes_stack_armor_reduction() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::assert_fixed_near;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [ta, axe]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(10)
    .build();

    let armor_0 = s.view(axe).armor;
    s.hero(ta).cast(AbilityId::MELD).until_cast();
    s.hero(ta).attack(axe).until_hit_on(axe);
    let armor_1 = s.view(axe).armor;
    // bonus_armor -8 at level 4.
    assert_fixed_near(
        armor_0 - armor_1,
        Fixed::from_int(8),
        Fixed::from_ratio(1, 1000),
        "precondition: 1st Meld strike must reduce target armor by 8",
    );

    s.hero(ta).use_item("item_refresher").until_cast();
    s.hero(ta).cast(AbilityId::MELD).until_cast();
    s.hero(ta).attack(axe).until_hit_on(axe);
    let armor_2 = s.view(axe).armor;
    assert_fixed_near(
        armor_1 - armor_2,
        Fixed::from_int(8),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: 2nd Meld strike must stack armor reduction independently",
    );
}
