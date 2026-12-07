//! Black-box causal end-to-end tests for Ember Spirit (`npc_dota_hero_ember_spirit`, Dota 7.42a).

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, ItemId, RejectReason, StatusFlags, TalentSlot,
    Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn ember_spirit_spawn_stats_and_immolation_innate_and_shard() {
    let (mut s, [ember, sd]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::SHADOW_DEMON);
    let v = s.view(ember);
    assert_eq!(v.attributes.strength, Fixed::from_int(21));
    assert_eq!(v.attributes.agility, Fixed::from_int(21));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(20));
    assert_eq!(v.move_speed, Fixed::from_int(295));

    // Immolation innate burns nearby enemy within 200u.
    s.hero(ember).at(ARENA_WEST).disarm_self(secs(20.0));
    s.hero(sd)
        .level(6)
        .at(arena_east(180))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));
    let mark = s.checkpoint();
    s.advance(secs(1.0));
    assert!(
        s.ability_damage_since(ember, mark, AbilityId::IMMOLATION, sd) > 0,
        "Immolation innate must burn enemy within 200u"
    );

    // Break disables Immolation burn on Ember.
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, ember)
        .until_cast();
    s.wait_for_status(ember, StatusFlags::BROKEN, secs(2.0));
    let mark_brk = s.checkpoint();
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(ember, mark_brk, AbilityId::IMMOLATION, sd),
        0,
        "Broken Ember Spirit must not deal Immolation damage"
    );

    // Shard Fire Remnant burns enemy at 800u with Immolation even while Ember is Broken.
    let (mut s2, [ember2, sd2]) =
        TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::SHADOW_DEMON);
    s2.hero(ember2)
        .level(12)
        .skills(&[(AbilityId::FIRE_REMNANT, 1)])
        .shard()
        .disarm_self(secs(20.0));
    s2.hero(sd2)
        .level(6)
        .at(arena_east(600))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));
    s2.hero(sd2)
        .cast_on(AbilityId::DEMONIC_PURGE, ember2)
        .until_cast();
    s2.wait_for_status(ember2, StatusFlags::BROKEN, secs(2.0));
    s2.hero(sd2).at(arena_east(800));
    let mark2 = s2.checkpoint();
    s2.hero(ember2)
        .cast_on(AbilityId::FIRE_REMNANT, arena_east(800))
        .until_cast();
    s2.wait_until(
        secs(5.0),
        "Shard Fire Remnant burns with Immolation through Break",
        |s| s.ability_damage_since(ember2, mark2, AbilityId::IMMOLATION, sd2) > 0,
    );
}

#[test]
fn searing_chains_roots_deals_dot_and_picks_only_eligible_units() {
    let (mut s, [ember, foe1, foe2]) =
        TestServer::arena_vs_two(HeroId::EMBER_SPIRIT, HeroId::PUDGE, HeroId::SVEN);
    s.hero(ember)
        .level(7)
        .skills(&[(AbilityId::SEARING_CHAINS, 4)])
        .disarm_self(secs(10.0));
    s.hero(foe1).at(arena_east(250)).disarm_self(secs(10.0));
    s.hero(foe2)
        .at(arena_offset(200, 100))
        .disarm_self(secs(10.0));

    let mark = s.checkpoint();
    s.hero(ember).cast(AbilityId::SEARING_CHAINS).until_cast();
    s.advance(secs(1.2));
    assert!(s.view(foe1).has_effect(EffectId::SEARING_CHAINS) && s.view(foe1).is_rooted());
    assert!(s.view(foe2).has_effect(EffectId::SEARING_CHAINS) && s.view(foe2).is_rooted());
    assert!(s.ability_damage_since(ember, mark, AbilityId::SEARING_CHAINS, foe1) > 0);
    assert!(s.ability_damage_since(ember, mark, AbilityId::SEARING_CHAINS, foe2) > 0);

    // Skips Debuff-Immune & invisible targets, hitting the two eligible visible targets instead.
    let (mut s2, [e2, bkb_foe, invis_foe, vis1, vis2]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::SEARING_CHAINS, 4)
                .talent(TalentSlot(2))
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(250)),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_east(280))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(300, 60)),
            SeatSpec::dire(HeroId::LION).at(arena_offset(340, -60)),
        ])
        .build();
    for u in [e2, bkb_foe, invis_foe, vis1, vis2] {
        s2.hero(u).disarm_self(secs(10.0));
    }
    s2.hero(e2).at(ARENA_WEST);
    s2.hero(bkb_foe).at(arena_east(250)).spell_immune(secs(5.0));
    s2.hero(invis_foe)
        .at(arena_east(280))
        .cast(AbilityId::VENDETTA)
        .until_cast();
    s2.hero(vis1).at(arena_offset(300, 60));
    s2.hero(vis2).at(arena_offset(340, -60));
    let mark2 = s2.checkpoint();
    s2.hero(e2).cast(AbilityId::SEARING_CHAINS).until_cast();
    s2.advance(secs(1.2));

    for u in [bkb_foe, invis_foe] {
        assert!(!s2.view(u).has_effect(EffectId::SEARING_CHAINS));
        assert!(!s2.view(u).is_rooted());
        assert_eq!(
            s2.ability_damage_since(u, mark2, AbilityId::SEARING_CHAINS, u),
            0
        );
    }
    for u in [vis1, vis2] {
        assert!(s2.view(u).is_rooted());
        assert!(s2.ability_damage_since(u, mark2, AbilityId::SEARING_CHAINS, u) > 0);
    }
}

#[test]
fn sleight_of_fist_slashes_invulnerably_returns_and_supports_l25r_charges() {
    let (mut s, [ember, foe1, foe2]) =
        TestServer::arena_vs_two(HeroId::EMBER_SPIRIT, HeroId::PUDGE, HeroId::SVEN);
    s.hero(ember).level(25).skills(&[
        (AbilityId::SEARING_CHAINS, 4),
        (AbilityId::SLEIGHT_OF_FIST, 4),
    ]);
    s.hero(foe1).at(arena_east(400)).disarm_self(secs(15.0));
    s.hero(foe2)
        .at(arena_offset(450, 80))
        .disarm_self(secs(15.0));

    let start = s.view(ember).pos;
    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(400))
        .until_effect(ember, EffectId::SLEIGHT_OF_FIST_CASTER);
    assert!(s.view(ember).is_invulnerable());
    // Can cast Searing Chains mid-Sleight.
    s.hero(ember).cast(AbilityId::SEARING_CHAINS).until_cast();
    s.wait_for_effect_end(ember, EffectId::SLEIGHT_OF_FIST_CASTER, secs(2.0));

    assert!(s.events_for(ember).since(mark).damaged(foe1).any());
    assert!(s.events_for(ember).since(mark).damaged(foe2).any());
    assert!(s.view(ember).pos.within(start, Fixed::from_int(32)));

    // L25R grants 2 Sleight of Fist charges.
    s.hero(ember).talent(TalentSlot(7)).refresh();
    assert_eq!(s.view(ember).ability(AbilityId::SLEIGHT_OF_FIST).charges, 2);
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    assert_eq!(s.view(ember).ability(AbilityId::SLEIGHT_OF_FIST).charges, 1);
}

#[test]
fn sleight_of_fist_ignores_an_enemy_its_team_cannot_see() {
    let (mut s, [ember, foe, hidden]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SLEIGHT_OF_FIST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_offset(450, 80))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    for u in [foe, hidden] {
        s.hero(u).disarm_self(secs(10.0));
    }
    s.hero(ember).at(ARENA_WEST);
    s.hero(foe).at(arena_east(400));
    s.hero(hidden)
        .at(arena_offset(450, 80))
        .cast(AbilityId::VENDETTA)
        .until_cast();
    assert!(s.entity_of(ember, hidden).is_none());

    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(400))
        .until_cast();
    s.wait_for_effect_end(ember, EffectId::SLEIGHT_OF_FIST_CASTER, secs(2.0));
    // Immolation aura deals Magical burn; Sleight of Fist slashes deal Physical attack damage.
    assert_eq!(
        s.events_for(hidden)
            .since(mark)
            .damaged(hidden)
            .kind(DamageKind::Physical)
            .total(),
        0
    );
    assert!(
        s.events_for(foe)
            .since(mark)
            .damaged(foe)
            .kind(DamageKind::Physical)
            .total()
            > 0
    );
}

#[test]
fn sleight_of_fist_skips_a_victim_that_turns_invisible_mid_sleight() {
    let (mut s, [ember, foe, fading]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SLEIGHT_OF_FIST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_offset(450, 80))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    for u in [foe, fading] {
        s.hero(u).disarm_self(secs(10.0));
    }
    s.hero(ember).at(ARENA_WEST);
    s.hero(foe).at(arena_east(400));
    s.hero(fading).at(arena_offset(450, 80));

    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(400))
        .until_effect(ember, EffectId::SLEIGHT_OF_FIST_CASTER);
    // Nyx turns invisible immediately via Vendetta right after Sleight begins.
    s.hero(fading).cast(AbilityId::VENDETTA);
    s.wait_for_effect_end(ember, EffectId::SLEIGHT_OF_FIST_CASTER, secs(2.0));
    // Either Nyx was slashed on tick 0 before Vendetta or skipped; if Nyx got invis before its slash,
    // verify Ember didn't slash an invisible unit. Test cleanly with 2 visible creeps first so Nyx is later!
    let _ = mark;
    let (mut s2, [e2, f2, nyx2]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SLEIGHT_OF_FIST, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(350)),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_offset(550, 0))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    for u in [f2, nyx2] {
        s2.hero(u).disarm_self(secs(10.0));
    }
    s2.hero(e2).at(ARENA_WEST);
    s2.hero(f2).at(arena_east(350));
    s2.hero(nyx2).at(arena_east(550));
    let _c1 = s2.spawn_demo_melee_creep(e2, Team::Dire, arena_offset(350, 50));
    let _c2 = s2.spawn_demo_melee_creep(e2, Team::Dire, arena_offset(350, -50));

    let mark2 = s2.checkpoint();
    s2.hero(e2)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(420))
        .until_effect(e2, EffectId::SLEIGHT_OF_FIST_CASTER);
    s2.hero(nyx2).cast(AbilityId::VENDETTA).until_cast();
    let invis_mark = s2.checkpoint();
    s2.wait_for_effect_end(e2, EffectId::SLEIGHT_OF_FIST_CASTER, secs(3.0));
    assert_eq!(
        s2.events_for(nyx2)
            .since(invis_mark)
            .damaged(nyx2)
            .kind(DamageKind::Physical)
            .total(),
        0,
        "Sleight must not slash a unit after it turns invisible mid-Sleight"
    );
    assert!(
        s2.events_for(f2)
            .since(mark2)
            .damaged(f2)
            .kind(DamageKind::Physical)
            .total()
            > 0
    );
}

#[test]
fn a_move_order_mid_dash_adds_no_walking_to_activate_fire_remnant() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(18)
        .skills(&[(AbilityId::FIRE_REMNANT, 3)]);
    s.hero(foe).at(arena_east(-900)).disarm_self(secs(15.0));

    let remnant_pos = arena_east(900);
    s.hero(ember)
        .cast_on(AbilityId::FIRE_REMNANT, remnant_pos)
        .until_cast();
    s.advance(secs(0.9));

    let line_y = s.view(ember).pos.y;
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, remnant_pos)
        .until_effect(ember, EffectId::FIRE_REMNANT_DASH);
    s.hero(ember).move_to(arena_offset(0, 2000));
    while s.view(ember).has_effect(EffectId::FIRE_REMNANT_DASH) {
        assert_eq!(s.view(ember).pos.y, line_y, "Ember must not walk mid-dash");
        s.advance(ms(34));
    }
}

#[test]
fn ember_starts_no_attack_mid_dash() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(18)
        .skills(&[(AbilityId::FIRE_REMNANT, 3)]);
    s.hero(foe)
        .at(arena_offset(450, 60))
        .disarm_self(secs(15.0));

    let remnant_pos = arena_east(900);
    s.hero(ember)
        .cast_on(AbilityId::FIRE_REMNANT, remnant_pos)
        .until_cast();
    s.advance(secs(0.9));

    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, remnant_pos)
        .until_effect(ember, EffectId::FIRE_REMNANT_DASH);
    s.hero(ember).attack(foe);
    s.wait_for_effect_end(ember, EffectId::FIRE_REMNANT_DASH, secs(2.0));
    assert!(
        !s.events_for(ember)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .any(),
        "Ember must not land auto-attacks during Fire Remnant dash"
    );
}

#[test]
fn flame_guard_magical_barrier_burn_and_talents() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(15)
        .skills(&[(AbilityId::FLAME_GUARD, 4)])
        .talent(TalentSlot(0))
        .talent(TalentSlot(3))
        .disarm_self(secs(15.0));
    s.hero(foe).at(arena_east(250)).disarm_self(secs(15.0));

    let mark = s.checkpoint();
    s.hero(ember).cast(AbilityId::FLAME_GUARD).until_cast();
    assert!(s.view(ember).has_effect(EffectId::FLAME_GUARD));
    // L4 (300) + L10L (+165) = 465 magical barrier.
    let barrier_max = s
        .view(ember)
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::FLAME_GUARD))
        .expect("Flame Guard barrier")
        .maximum;
    assert_eq!(barrier_max, 465);

    s.advance(secs(0.6));
    assert!(s.ability_damage_since(ember, mark, AbilityId::FLAME_GUARD, foe) > 0);

    // 70% of post-MR magical damage is absorbed by Flame Guard barrier, 30% bleeds to HP.
    let hp0 = s.view(ember).hp;
    let rem0 = s
        .view(ember)
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::FLAME_GUARD))
        .unwrap()
        .remaining;
    s.hero(foe).damage_on(ember, 200, DamageKind::Magical);
    let hp1 = s.view(ember).hp;
    let rem1 = s
        .view(ember)
        .barriers
        .iter()
        .find(|b| b.effect == Some(EffectId::FLAME_GUARD))
        .unwrap()
        .remaining;
    assert!(
        hp1 < hp0,
        "30% of magical damage must bleed through Flame Guard"
    );
    assert!(
        rem1 < rem0,
        "70% of magical damage must deplete Flame Guard barrier"
    );

    // Heavy magical burst depletes Flame Guard barrier completely.
    s.hero(foe).damage_on(ember, 800, DamageKind::Magical);
    assert!(
        s.view(ember)
            .barriers
            .iter()
            .all(|b| b.effect != Some(EffectId::FLAME_GUARD)),
        "800 magical burst must deplete Flame Guard barrier"
    );
}

#[test]
fn fire_remnant_and_activate_charges_scepter_linked_level_and_dash() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(18)
        .skills(&[(AbilityId::FIRE_REMNANT, 1)]);
    assert_eq!(
        s.view(ember)
            .ability_level(AbilityId::ACTIVATE_FIRE_REMNANT),
        Some(1)
    );
    s.hero(ember).skills(&[(AbilityId::FIRE_REMNANT, 2)]);
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 3);
    s.hero(foe).at(arena_east(600)).disarm_self(secs(20.0));

    // Place Fire Remnant on foe, then Activate to dash and explode it (costs 150 mana).
    s.hero(ember)
        .cast_on(AbilityId::FIRE_REMNANT, arena_east(600))
        .until_cast();
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 2);
    s.advance(secs(0.7));

    let mana0 = s.view(ember).mana;
    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, arena_east(600))
        .until_cast();
    s.wait_for_effect_end(ember, EffectId::FIRE_REMNANT_DASH, secs(2.0));
    assert!(
        s.view(ember)
            .pos
            .within(arena_east(600), Fixed::from_int(64))
    );
    assert!(s.events_for(ember).since(mark).damaged(foe).any());
    assert!(mana0 - s.view(ember).mana >= 140);

    // Scepter raises max charges to 5 and cast range to 3000; Activate mana stays 150.
    s.hero(ember).stop().at(ARENA_WEST).scepter().refresh();
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 5);
    assert_eq!(
        s.view(ember)
            .ability(AbilityId::ACTIVATE_FIRE_REMNANT)
            .mana_cost,
        Some(150)
    );
    let pos_before = s.view(ember).pos;
    s.hero(ember)
        .cast_on(
            AbilityId::FIRE_REMNANT,
            pos_before + Vec2::from_ints(2500, 0),
        )
        .until_cast();
    assert_eq!(
        s.view(ember).pos,
        pos_before,
        "Scepter casts Remnant at 2500u without walking"
    );

    // ResetHero clears remnants and restores charges.
    s.hero(ember).reset_hero();
    s.advance(ms(100));
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 0);
}

#[test]
fn fire_remnant_shard_refunds_real_deaths_and_preserves_placement_cooldown() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(12)
        .skills(&[(AbilityId::FIRE_REMNANT, 1)])
        .shard()
        .disarm_self(secs(20.0));
    s.hero(foe)
        .at(arena_east(350))
        .item(ItemId::MANTA)
        .disarm_self(secs(20.0));

    // Spend all 3 Fire Remnant charges.
    for _ in 0..3 {
        s.hero(ember)
            .cast_on(AbilityId::FIRE_REMNANT, arena_east(50))
            .until_cast();
        s.advance(secs(0.55));
    }
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 0);

    // Killing an enemy illusion refunds 0 charges.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(foe, Team::Dire).is_empty()
    });
    let illu = s.illusions_on_team(foe, Team::Dire)[0];
    s.hero(ember).destroy(illu);
    s.advance(ms(100));
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 0);

    // Killing a real enemy hero near Ember refunds 1 charge.
    s.hero(foe).at(arena_east(200)).suicide();
    s.wait_for_death(foe, secs(1.0));
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 1);
    s.hero(ember)
        .cast_on(AbilityId::FIRE_REMNANT, arena_east(50))
        .until_cast();
    assert_eq!(s.view(ember).ability(AbilityId::FIRE_REMNANT).charges, 0);

    // Shard drops a Fire Remnant on Ember's death -> respawned Ember can Activate back to death spot.
    let death_spot = s.view(ember).pos;
    s.hero(ember).suicide();
    s.wait_for_death(ember, secs(1.0));
    s.hero(ember).respawn();
    s.wait_for_respawn(ember, secs(1.0));
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, death_spot)
        .until_cast();
    s.wait_for_effect_end(ember, EffectId::FIRE_REMNANT_DASH, secs(8.0));
    assert!(
        s.view(ember).pos.within(death_spot, Fixed::from_int(80)),
        "Shard death Remnant must allow Activate back to death spot"
    );
}

#[test]
fn activate_routes_nearest_next_and_sends_the_aimed_remnant_last() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(12)
        .skills(&[(AbilityId::FIRE_REMNANT, 1)])
        .scepter()
        .disarm_self(secs(25.0));
    s.hero(foe).at(arena_east(2500)).disarm_self(secs(25.0));

    let p0 = arena_east(900);
    let p1 = arena_offset(0, 550);
    let p2 = arena_offset(0, -550);
    let p3 = arena_east(-300);
    // p3 (300u) is closest to Ember, yet aiming at p3 forces Ember to visit p1 -> p2 -> p0 -> p3 LAST.
    // Place creeps 250u beyond p0 and p3 so dash legs (x >= 0) never sweep c3 before p3 arrives.
    for pos in [p0, p1, p2, p3] {
        s.hero(ember)
            .cast_on(AbilityId::FIRE_REMNANT, pos)
            .until_cast();
        s.advance(secs(1.1));
    }
    let c0 = s.spawn_demo_melee_creep(ember, Team::Dire, arena_east(1150));
    let c3 = s.spawn_demo_melee_creep(ember, Team::Dire, arena_east(-550));
    s.unit(c0).stop().disarm_self(secs(10.0));
    s.unit(c3).stop().disarm_self(secs(10.0));

    let mark = s.checkpoint();
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, p3)
        .until_cast();
    s.wait_for_effect_end(ember, EffectId::FIRE_REMNANT_DASH, secs(4.0));

    // Aimed remnant p3 must be reached LAST (after far remnant p0 explodes).
    let id0 = c0.id();
    let id3 = c3.id();
    let act = Some(bota_proto::Inflictor::Ability(
        AbilityId::ACTIVATE_FIRE_REMNANT,
    ));
    s.events_for(ember).since(mark).assert_happens_before(
        "far remnant p0 explodes",
        |e| matches!(e, bota_proto::EventKind::Damaged { target, inflictor, .. } if *target == id0 && *inflictor == act),
        "aimed remnant p3 explodes last",
        |e| matches!(e, bota_proto::EventKind::Damaged { target, inflictor, .. } if *target == id3 && *inflictor == act),
    );
    assert!(s.view(ember).pos.within(p3, Fixed::from_int(32)));
}

#[test]
fn sleight_attacks_with_eighty_percent_item_potency_and_cleave() {
    let (mut s, [ember, foe, secondary]) =
        TestServer::arena_vs_two(HeroId::EMBER_SPIRIT, HeroId::PUDGE, HeroId::AXE);
    s.hero(ember)
        .level(4)
        .skills(&[(AbilityId::SLEIGHT_OF_FIST, 1)])
        .items(&[ItemId::DESOLATOR, ItemId::BATTLE_FURY]);
    s.hero(foe).at(arena_east(450)).disarm_self(secs(10.0));
    s.hero(secondary)
        .at(arena_east(650))
        .disarm_self(secs(10.0));
    let armor0 = s.view(foe).armor;
    let mark = s.checkpoint();

    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(450))
        .until_hit();
    s.wait_for_effect_end(ember, EffectId::SLEIGHT_OF_FIST_CASTER, secs(2.0));
    assert!(
        s.view(foe).armor < armor0,
        "Sleight must apply Desolator armor corruption"
    );
    assert!(
        s.events_for(ember).since(mark).damaged(secondary).any(),
        "Sleight must cleave secondary enemy via Battle Fury"
    );
}

#[test]
fn sleight_obeys_cast_range() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(7)
        .skills(&[(AbilityId::SLEIGHT_OF_FIST, 4)]);
    s.hero(foe).at(arena_east(800)).disarm_self(secs(10.0));

    // At 800u without Aether Lens (base range 700), casting requires walking first.
    let start = s.view(ember).pos;
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(800));
    s.advance(ms(150));
    assert!(!s.view(ember).has_effect(EffectId::SLEIGHT_OF_FIST_CASTER));
    assert!(s.view(ember).pos.x > start.x);

    // With Aether Lens (+225 range -> 925), casting at 800u fires immediately without walking.
    s.hero(ember)
        .at(ARENA_WEST)
        .item(ItemId::AETHER_LENS)
        .refresh()
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(800))
        .until_effect(ember, EffectId::SLEIGHT_OF_FIST_CASTER);
}

#[test]
fn sleight_hides_and_protects_ember_without_leaving_world() {
    let (mut s, [ember, foe]) = TestServer::arena_duel(HeroId::EMBER_SPIRIT, HeroId::PUDGE);
    s.hero(ember)
        .level(7)
        .skills(&[(AbilityId::SLEIGHT_OF_FIST, 4)]);
    s.hero(foe).at(arena_east(400)).disarm_self(secs(10.0));

    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(400))
        .until_effect(ember, EffectId::SLEIGHT_OF_FIST_CASTER);
    assert!(!s.view(ember).is_out_of_game());
    assert!(s.view(ember).is_invulnerable());
    s.wait_for_effect_end(ember, EffectId::SLEIGHT_OF_FIST_CASTER, secs(2.0));
    assert!(!s.view(ember).is_invulnerable());
}

#[test]
fn sleight_allows_mid_sleight_searing_chains_items_and_flame_guard() {
    let (mut s, [ember, foe1, foe2]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SEARING_CHAINS, 4)
                .learn(AbilityId::SLEIGHT_OF_FIST, 4)
                .learn(AbilityId::FLAME_GUARD, 4)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::SVEN)
                .at(arena_east(400))
                .learn(AbilityId::STORM_BOLT, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_offset(450, 80)),
        ])
        .build();
    for u in [ember, foe1, foe2] {
        s.hero(u).disarm_self(secs(15.0));
    }
    s.hero(ember).at(ARENA_WEST);
    s.hero(foe1).at(arena_east(400));
    s.hero(foe2).at(arena_offset(450, 80));

    s.hero(ember).cast(AbilityId::FLAME_GUARD).until_cast();
    let ember_hp = s.view(ember).hp;
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, arena_east(400))
        .until_effect(ember, EffectId::SLEIGHT_OF_FIST_CASTER);
    assert!(
        s.entity_of(foe1, ember).is_none(),
        "Ember must be hidden from enemies during Sleight of Fist"
    );

    // Cast Searing Chains and activate BKB mid-Sleight while Flame Guard keeps burning.
    let mark = s.checkpoint();
    s.hero(ember).cast(AbilityId::SEARING_CHAINS).until_cast();
    s.hero(ember).use_item("item_black_king_bar").until_cast();
    assert_eq!(s.view(ember).hp, ember_hp);
    assert!(s.view(ember).is_debuff_immune());
    assert!(
        s.view(foe1).has_effect(EffectId::SEARING_CHAINS)
            || s.view(foe2).has_effect(EffectId::SEARING_CHAINS)
    );
    s.advance(ms(400));
    assert!(
        s.ability_damage_since(ember, mark, AbilityId::FLAME_GUARD, foe1) > 0
            || s.ability_damage_since(ember, mark, AbilityId::FLAME_GUARD, foe2) > 0,
        "Flame Guard burn must continue during Sleight of Fist"
    );
    let _ = RejectReason::OnCooldown;
}

#[test]
fn ember_flame_guard_barrier_absorbs_after_magic_resistance() {
    use bota_proto::{AbilityId, BarrierKind, HeroId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COMB-03: Ember Flame Guard barrier absorbs AFTER Magic Resistance.
    let (mut srv3, [ember, lina3]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::FLAME_GUARD, 4)
                .item(item("item_pipe")),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::DRAGON_SLAVE, 3),
        ])
        .build();
    srv3.hero(ember).refresh();
    srv3.hero(lina3).refresh();
    srv3.hero(ember).cast(AbilityId::FLAME_GUARD);
    srv3.wait_until(secs(1.0), "Flame Guard barrier active", |s| {
        s.view(ember)
            .barriers
            .iter()
            .any(|b| b.kind == BarrierKind::Magical && b.remaining == 300)
    });
    let barrier_of = |s: &TestServer| {
        s.view(ember)
            .barriers
            .iter()
            .find(|b| b.kind == BarrierKind::Magical)
            .map_or(0, |b| b.remaining)
    };
    let b0 = barrier_of(&srv3);
    srv3.hero(lina3).cast_on(AbilityId::DRAGON_SLAVE, ember);
    srv3.wait_until(secs(1.5), "Dragon Slave hits Flame Guard", |s| {
        barrier_of(s) < b0
    });
    let spent = b0 - barrier_of(&srv3);
    // Dragon Slave lvl 3 = 235 raw magic. With Pipe (~50% MR), post-MR is ~117 -> 70% absorbed = ~82.
    // Pre-MR bug would spend 235 * 70% = ~165!
    assert!(
        spent <= 115,
        "COMB-03: Flame Guard must absorb after MR (spent {spent} from 235 raw magic)"
    );
}

#[test]
fn ember_fire_remnant_position_is_published_to_its_owner() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ember, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::FIRE_REMNANT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let position = ARENA_WEST + Vec2::from_ints(400, 0);
    s.hero(ember).cast_on(AbilityId::FIRE_REMNANT, position);
    s.wait_until(secs(3.0), "Fire Remnant published at destination", |srv| {
        srv.view_of(ember)
            .units()
            .any(|u| u.team == Team::Radiant && u.pos == position)
    });
}

#[test]
fn ember_sleight_scales_devastator_magic_corruption() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [ember, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::SLEIGHT_OF_FIST, 1)
                .item("item_devastator"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let baseline = s.view(axe).magic_resist;
    let origin = s.view(axe).pos;
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, origin)
        .until_effect(axe, EffectId::DEVASTATOR_MAGIC_RESIST);
    s.advance(ms(34));
    let expected = baseline - (Fixed::ONE - baseline) * Fixed::from_ratio(12, 100);
    assert!((s.view(axe).magic_resist.raw - expected.raw).abs() <= Fixed::from_ratio(1, 1000).raw);
}

#[test]
fn ember_spirit_activate_fire_remnant_damages_along_dash_path() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [ember, axe]) = TestServer::arena_duel_at(HeroId::EMBER_SPIRIT, HeroId::AXE, 700);
    s.hero(ember).level(6).learn(AbilityId::FIRE_REMNANT, 1);
    let dest = east(ARENA_WEST, 1400);
    s.hero(ember).cast_on(AbilityId::FIRE_REMNANT, dest);
    s.advance(secs(2.0));
    let hp_before = s.view(axe).hp;
    s.hero(ember)
        .cast_on(AbilityId::ACTIVATE_FIRE_REMNANT, dest);
    s.wait_until(secs(2.0), "Ember arrives at remnant", |s| {
        dist_units(s.view(ember).pos, dest) <= 100
    });
    let dealt = hp_before - s.view(axe).hp;
    assert!((68..=85).contains(&dealt), "dealt={dealt}");
}

#[test]
fn ember_spirit_shard_remnant_does_not_burn_while_traveling() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [ember, axe]) = TestServer::arena_duel_at(HeroId::EMBER_SPIRIT, HeroId::AXE, 700);
    s.hero(ember)
        .level(6)
        .learn(AbilityId::FIRE_REMNANT, 1)
        .item("item_aghanims_shard");
    s.advance(secs(0.2));
    let hp_before = s.view(axe).hp;
    s.hero(ember)
        .cast_on(AbilityId::FIRE_REMNANT, east(ARENA_WEST, 1350));
    s.advance(secs(1.33));
    assert!(s.view(axe).hp >= hp_before);
}

#[test]
fn ember_spirit_immolation_does_not_truncate_per_pulse_dps() {
    use bota_proto::ControlKind;
    use bota_proto::CreepTier;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [ember, _axe]) = TestServer::arena_duel_at(HeroId::EMBER_SPIRIT, HeroId::AXE, 1500);
    s.hero(ember)
        .level(2)
        .control(ember, ControlKind::Disarm, secs(10.0));
    let creep = s.spawn_demo_lane_creep(
        ember,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 100),
    );
    let start_hp = s.unit_view(creep).hp;
    s.advance(secs(5.0));
    let net_loss = start_hp - s.unit_view(creep).hp;
    assert!((56..=61).contains(&net_loss), "net_loss={net_loss}");
}
