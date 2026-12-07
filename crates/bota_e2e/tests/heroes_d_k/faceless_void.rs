//! Black-box causal end-to-end tests for Faceless Void (`npc_dota_hero_faceless_void`, Dota 7.42a).

use bota_proto::{
    AbilityId, DamageKind, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn faceless_void_spawn_stats_and_distortion_field_innate() {
    let (mut s, fv, sniper, sd) = {
        let (s, [a, b, c]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::FACELESS_VOID).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SNIPER).at(arena_east(1200)),
                SeatSpec::dire(HeroId::SHADOW_DEMON).at(arena_east(1400)),
            ])
            .build();
        (s, a, b, c)
    };
    let v = s.view(fv);
    assert_eq!(v.attributes.strength, Fixed::from_int(20));
    assert_eq!(v.attributes.agility, Fixed::from_int(24));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(15));
    assert_eq!(v.max_hp, 600);
    assert_eq!(v.max_mana, 255);
    assert_eq!(v.attack_damage_min, 58);
    assert_eq!(v.attack_damage_max, 64);
    assert_eq!(v.move_speed, Fixed::from_int(300));

    // Distortion Field slows enemy ranged attack projectiles within 500u by 40%, disabled by Break.
    s.hero(fv).disarm_self(secs(20.0));
    s.hero(sniper).at(arena_east(450));
    s.hero(sd)
        .level(6)
        .at(arena_east(600))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));

    let measure_flight = |s: &mut bota_testkit::TestServer| {
        s.hero(sniper).at(arena_east(450)).face_toward(fv);
        let mark = s.checkpoint();
        s.hero(sniper).attack(fv).until_hit();
        s.hero(sniper).stop();
        let launched = s
            .events_for(sniper)
            .since(mark)
            .all()
            .find(|e| matches!(e.kind, EventKind::ProjectileLaunched { .. }))
            .expect("attack projectile launched")
            .time;
        let ended = s
            .events_for(sniper)
            .since(mark)
            .all()
            .find(|e| matches!(e.kind, EventKind::ProjectileEnded { .. }))
            .expect("attack projectile ended")
            .time;
        ended.saturating_sub(launched)
    };

    let normal_flight = measure_flight(&mut s);
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, fv)
        .until_cast();
    s.wait_for_status(fv, StatusFlags::BROKEN, secs(2.0));
    let broken_flight = measure_flight(&mut s);
    assert!(
        normal_flight > broken_flight,
        "Distortion Field must delay enemy attack projectile (normal={normal_flight:?}, broken={broken_flight:?})"
    );
}

#[test]
fn time_walk_moves_without_backtracking_hp_under_ice_blast() {
    let (mut s, [fv, aa]) =
        TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::ANCIENT_APPARITION);
    s.hero(fv)
        .level(6)
        .skills(&[(AbilityId::TIME_WALK, 1)])
        .disarm_self(secs(20.0));
    s.hero(aa)
        .level(6)
        .at(arena_east(700))
        .skills(&[(AbilityId::ICE_BLAST, 1)])
        .disarm_self(secs(20.0));

    // Hit Faceless Void with Ice Blast (preventing healing/backtrack).
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, ARENA_WEST)
        .until_cast();
    s.advance(ms(500));
    s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
    s.wait_for_effect(fv, EffectId::ICE_BLAST, secs(3.0));

    s.hero(fv).damage(200, DamageKind::Pure);
    let hp_before = s.view(fv).hp;
    let aim = arena_east(400);
    s.hero(fv).cast_on(AbilityId::TIME_WALK, aim).until_cast();
    s.wait_until(secs(2.0), "Time Walk reaches aim", |s| {
        s.view(fv).pos.within(aim, Fixed::from_int(16))
    });
    assert!(
        s.view(fv).hp <= hp_before,
        "Ice Blast must prevent Time Walk from backtracking HP (before={hp_before}, after={})",
        s.view(fv).hp
    );
}

#[test]
fn time_walk_dash_backtrack_scepter_reverse_and_talents() {
    let (mut s, [fv, foe]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::PUDGE);
    s.hero(fv)
        .level(20)
        .skills(&[(AbilityId::TIME_WALK, 4), (AbilityId::TIME_LOCK, 4)])
        .disarm_self(secs(30.0));
    s.hero(foe).at(arena_east(1200)).disarm_self(secs(30.0));

    let max_hp = s.view(fv).max_hp;
    s.hero(fv).damage(200, DamageKind::Pure);
    assert_eq!(s.view(fv).hp, max_hp - 200);

    let aim = arena_east(700);
    s.hero(fv).cast_on(AbilityId::TIME_WALK, aim).until_cast();
    let cd_base = s.view(fv).ability(AbilityId::TIME_WALK).cooldown_left;
    s.wait_until(secs(2.0), "Time Walk completes 700u dash", |s| {
        s.view(fv).pos.within(aim, Fixed::from_int(16))
    });
    assert_eq!(s.view(fv).hp, max_hp, "Time Walk backtracks recent damage");

    // L20L talent reduces Time Walk cooldown by 1s (6s -> 5s = 30 ticks less).
    s.hero(fv).talent(TalentSlot(4)).refresh();
    s.hero(fv)
        .cast_on(AbilityId::TIME_WALK, ARENA_WEST)
        .until_cast();
    let cd_talented = s.view(fv).ability(AbilityId::TIME_WALK).cooldown_left;
    assert_eq!(cd_base - cd_talented, 30);

    // Scepter: Time Walk applies Time Lock in 325 AoE on landing and unlocks Reverse Time Walk.
    s.hero(fv).at(ARENA_WEST).scepter().refresh();
    s.hero(foe).at(arena_east(400));
    let mark = s.checkpoint();
    s.hero(fv)
        .cast_on(AbilityId::TIME_WALK, arena_east(400))
        .until_cast();
    s.wait_for_effect(fv, EffectId::TIME_WALK_REVERSE_READY, secs(2.0));
    assert_eq!(
        s.ability_damage_since(fv, mark, AbilityId::TIME_LOCK, foe),
        22,
        "Scepter Time Walk landing must deal L4 Time Lock Magical damage (22 on Pudge)"
    );

    // Cast Reverse Time Walk to return to origin.
    s.hero(fv).cast(AbilityId::TIME_WALK_REVERSE).until_cast();
    s.wait_until(secs(2.0), "Reverse Time Walk returns to origin", |s| {
        s.view(fv).pos.within(ARENA_WEST, Fixed::from_int(60))
    });
}

#[test]
fn time_dilation_cooldown_slowdown_dot_bkb_and_shard_self_buff() {
    let (mut s, [fv, lina]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::LINA);
    s.hero(fv)
        .level(10)
        .skills(&[(AbilityId::TIME_DILATION, 4)])
        .shard()
        .disarm_self(secs(20.0));
    s.hero(lina)
        .level(6)
        .at(arena_east(300))
        .skills(&[
            (AbilityId::DRAGON_SLAVE, 1),
            (AbilityId::LIGHT_STRIKE_ARRAY, 1),
        ])
        .disarm_self(secs(20.0));

    // Put 2 abilities on cooldown on Lina.
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, arena_east(800))
        .until_cast();
    let fv_ms0 = s.view(fv).move_speed;
    let lina_ms0 = s.view(lina).move_speed;

    let mark = s.checkpoint();
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_effect(lina, EffectId::TIME_DILATION_SLOW);
    let cd_start = s
        .view(lina)
        .ability(AbilityId::LIGHT_STRIKE_ARRAY)
        .cooldown_left;
    s.advance(secs(1.1));

    assert!(s.ability_damage_since(fv, mark, AbilityId::TIME_DILATION, lina) > 0);
    assert!(s.view(lina).move_speed < lina_ms0);
    assert!(s.view(fv).has_effect(EffectId::TIME_DILATION_SELFBUFF));
    assert!(s.view(fv).move_speed > fv_ms0);
    // 60% slower CD recovery -> over 33 ticks (1.1s), CD drops by ~13 ticks, not 33!
    let cd_after = s
        .view(lina)
        .ability(AbilityId::LIGHT_STRIKE_ARRAY)
        .cooldown_left;
    let cd_recovered = cd_start.saturating_sub(cd_after);
    assert!(
        cd_recovered <= 18,
        "Time Dilation must slow cooldown recovery by 60% (recovered {cd_recovered} ticks in 33)"
    );
}

#[test]
fn time_lock_prng_bash_pierces_bkb_delayed_attack_and_break() {
    let (mut s, fv, foe, sd) = {
        let (s, [a, b, c]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::FACELESS_VOID).at(ARENA_WEST),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(1200)),
                SeatSpec::dire(HeroId::SHADOW_DEMON).at(arena_east(1500)),
            ])
            .build();
        (s, a, b, c)
    };
    s.hero(fv)
        .level(15)
        .skills(&[(AbilityId::TIME_LOCK, 4)])
        .talent(TalentSlot(3)) // L15R: +35 Time Lock Damage
        .item("item_hyperstone");
    s.hero(foe)
        .level(25)
        .at(arena_east(120))
        .spell_immune(secs(15.0))
        .disarm_self(secs(25.0));
    s.hero(sd)
        .level(6)
        .at(arena_east(600))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(25.0));

    let mark = s.checkpoint();
    s.hero(fv).attack(foe);
    s.wait_for_effect(foe, EffectId::TIME_LOCK_FREEZE, secs(10.0));
    s.hero(fv).stop();
    assert!(s.view(foe).is_stunned(), "Time Lock bash stun pierces BKB");
    // Wait for delayed second attack to land.
    s.advance(secs(0.6));
    assert!(s.ability_damage_since(fv, mark, AbilityId::TIME_LOCK, foe) > 0);
    assert!(
        s.events_for(fv)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 2,
        "Time Lock must trigger delayed bonus instant attack"
    );

    // Break suppresses Time Lock across repeated attacks.
    s.wait_for_effect_end(foe, EffectId::TIME_LOCK_FREEZE, secs(2.0));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, fv)
        .until_cast();
    s.wait_for_status(fv, StatusFlags::BROKEN, secs(2.0));
    let mark_b = s.checkpoint();
    s.hero(fv).attack(foe);
    s.wait_until(secs(6.0), "8 attacks under Break", |s| {
        s.events_for(fv)
            .since(mark_b)
            .damaged(foe)
            .by_attack()
            .count()
            >= 8
    });
    assert_eq!(
        s.ability_damage_since(fv, mark_b, AbilityId::TIME_LOCK, foe),
        0,
        "Break must suppress Time Lock"
    );
}

#[test]
fn chronosphere_freezes_allies_and_bkb_enemies_hastens_caster_and_talents() {
    let (mut s, [fv, ally, foe]) =
        TestServer::arena_trio(HeroId::FACELESS_VOID, HeroId::SVEN, HeroId::PUDGE);
    s.hero(fv)
        .level(25)
        .skills(&[(AbilityId::CHRONOSPHERE, 3)])
        .talent(TalentSlot(5)) // L20R: +80 AS during Chronosphere
        .talent(TalentSlot(6)) // L25L: +125 Chronosphere AoE
        .disarm_self(secs(20.0));
    s.hero(ally).at(arena_east(200)).disarm_self(secs(20.0));
    s.hero(foe)
        .at(arena_east(250))
        .spell_immune(secs(10.0))
        .disarm_self(secs(20.0));

    let as_before = s.view(fv).attack_speed;
    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, arena_east(150))
        .until_effect(foe, EffectId::CHRONOSPHERE_FREEZE);
    assert!(s.view(foe).is_stunned(), "Chronosphere freezes BKB'd enemy");
    assert!(
        s.view(ally).has_effect(EffectId::CHRONOSPHERE_FREEZE) && s.view(ally).is_stunned(),
        "Chronosphere freezes allies too"
    );
    assert!(s.view(fv).has_effect(EffectId::CHRONOSPHERE_SELFBUFF) && !s.view(fv).is_stunned());
    assert!(s.view(fv).move_speed >= Fixed::from_int(1000));
    assert_eq!(s.view(fv).attack_speed - as_before, 80);

    // ResetHero cleans up active Chronosphere domes and releases frozen units.
    s.hero(fv).reset_hero();
    s.advance(ms(100));
    assert!(!s.view(foe).has_effect(EffectId::CHRONOSPHERE_FREEZE));
    assert!(!s.view(ally).has_effect(EffectId::CHRONOSPHERE_FREEZE));
}

#[test]
fn faceless_void_l25_backtrack_negates_damage_deterministically() {
    let (mut s, [fv, foe]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::PUDGE);
    s.hero(fv)
        .level(25)
        .skills(&[(AbilityId::TIME_WALK, 4)])
        .talent(TalentSlot(7)) // L25R: 20% Backtrack
        .disarm_self(secs(30.0));
    s.hero(foe)
        .at(arena_east(400))
        .item(ItemId::DAGON_5)
        .disarm_self(secs(30.0));

    let mut negated = 0;
    for _ in 0..25 {
        s.hero(fv).refresh();
        s.hero(foe).refresh();
        let hp0 = s.view(fv).hp;
        s.hero(foe).use_item_on(ItemId::DAGON_5, fv).until_cast();
        s.advance(ms(50));
        if s.view(fv).hp == hp0 {
            negated += 1;
        }
    }
    assert!(
        negated > 0 && negated < 25,
        "L25R Backtrack must negate ~20% of hits (negated={negated}/25)"
    );
}

#[test]
fn time_dilation_uses_742a_damage_and_live_cooldowns_and_pauses_in_chronosphere() {
    let (mut s, [fv, lina]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::LINA);
    s.hero(fv)
        .level(6)
        .skills(&[(AbilityId::TIME_DILATION, 1), (AbilityId::CHRONOSPHERE, 1)])
        .disarm_self(secs(30.0));
    s.hero(lina)
        .level(6)
        .at(arena_east(300))
        .skills(&[(AbilityId::DRAGON_SLAVE, 1)])
        .item(ItemId::LOTUS_ORB)
        .disarm_self(secs(30.0));

    // Cast Time Dilation with 0 CDs -> 1 base stack (9 raw Magical -> 7 on Lina); then put 1 spell on CD -> 2x.
    let mark0 = s.checkpoint();
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_effect(lina, EffectId::TIME_DILATION_SLOW);
    s.advance(secs(1.05));
    let dmg_0cd = s
        .events_for(fv)
        .since(mark0)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::TIME_DILATION))
        .amounts()[0];
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    let mark1 = s.checkpoint();
    s.advance(secs(1.05));
    let dmg_1cd = s
        .events_for(fv)
        .since(mark1)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::TIME_DILATION))
        .amounts()[0];
    assert!(
        dmg_1cd > dmg_0cd,
        "putting a spell on CD live during Time Dilation increases DoT ({dmg_0cd} -> {dmg_1cd})"
    );

    // Chronosphere pauses Time Dilation duration while DoT continues ticking.
    let left_before_chrono = s
        .view(lina)
        .effect(EffectId::TIME_DILATION_SLOW)
        .unwrap()
        .ticks_left
        .unwrap();
    let mark_c = s.checkpoint();
    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, arena_east(300))
        .until_effect(lina, EffectId::CHRONOSPHERE_FREEZE);
    s.advance(secs(1.2));
    let left_during_chrono = s
        .view(lina)
        .effect(EffectId::TIME_DILATION_SLOW)
        .unwrap()
        .ticks_left
        .unwrap();
    assert!(
        left_before_chrono.saturating_sub(left_during_chrono) <= 15,
        "Chronosphere must pause Time Dilation countdown (before={left_before_chrono}, during={left_during_chrono})"
    );
    assert!(s.ability_damage_since(fv, mark_c, AbilityId::TIME_DILATION, lina) > 0);

    // Basic dispel (Lotus Orb) clears Time Dilation cleanly after Chrono ends.
    s.wait_for_effect_end(lina, EffectId::CHRONOSPHERE_FREEZE, secs(5.0));
    s.hero(fv)
        .refresh()
        .cast(AbilityId::TIME_DILATION)
        .until_cast();
    assert!(s.view(lina).has_effect(EffectId::TIME_DILATION_SLOW));
    s.hero(lina)
        .use_item_on(ItemId::LOTUS_ORB, lina)
        .until_cast();
    assert!(!s.view(lina).has_effect(EffectId::TIME_DILATION_SLOW));
}

#[test]
fn time_dilation_shard_bonus_fades_over_its_duration() {
    let (mut s, [fv, foe]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::PUDGE);
    s.hero(fv)
        .level(6)
        .skills(&[(AbilityId::TIME_DILATION, 1)])
        .shard()
        .disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(300)).disarm_self(secs(20.0));

    let base_as = s.view(fv).attack_speed;
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_effect(fv, EffectId::TIME_DILATION_SELFBUFF);
    assert_eq!(s.view(fv).attack_speed - base_as, 17);
    s.advance(secs(3.0));
    let mid_bonus = s.view(fv).attack_speed - base_as;
    assert!(
        (7..=10).contains(&mid_bonus),
        "Shard AS bonus must fade linearly halfway through 6s (mid_bonus={mid_bonus})"
    );
    s.advance(secs(3.2));
    assert_eq!(s.view(fv).attack_speed, base_as);
}

#[test]
fn chronosphere_freezes_buildings_spares_distortion_field_and_detects_for_casters_team() {
    let (mut s, [fv, ally_nyx, foe_nyx, enemy_fv]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::CHRONOSPHERE, 1),
            SeatSpec::radiant(HeroId::NYX_ASSASSIN)
                .at(arena_east(120))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_east(1200))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
            SeatSpec::dire(HeroId::FACELESS_VOID).at(arena_east(1400)),
        ])
        .build();
    for u in [fv, ally_nyx, foe_nyx, enemy_fv] {
        s.hero(u).disarm_self(secs(20.0));
    }

    // Find a Dire tower and place everyone nearby (note: stay outside tower true-sight for pre-check,
    // or check building freeze on tower and detection on a second Chrono away from tower true sight).
    let tower = s
        .spectator()
        .current()
        .expect("spectator")
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("Dire tower")
        .clone();
    let tower_id = tower.id;
    let spot = ARENA_WEST;
    s.hero(fv).at(spot);
    s.hero(ally_nyx)
        .at(spot + Vec2::from_ints(120, 0))
        .cast(AbilityId::VENDETTA)
        .until_cast();
    s.hero(foe_nyx)
        .at(spot + Vec2::from_ints(180, 0))
        .cast(AbilityId::VENDETTA)
        .until_cast();
    s.hero(enemy_fv).at(spot + Vec2::from_ints(240, 0));

    assert!(
        s.entity_of(fv, foe_nyx).is_none(),
        "Radiant blind to invisible enemy"
    );
    assert!(
        s.entity_of(enemy_fv, ally_nyx).is_none(),
        "Dire blind to invisible ally"
    );

    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, spot + Vec2::from_ints(180, 0))
        .until_effect(foe_nyx, EffectId::CHRONOSPHERE_FREEZE);
    s.advance(ms(50));
    assert!(s.view(ally_nyx).has_effect(EffectId::CHRONOSPHERE_FREEZE));
    assert!(!s.view(enemy_fv).has_effect(EffectId::CHRONOSPHERE_FREEZE));
    assert!(!s.view(enemy_fv).has_effect(EffectId::CHRONOSPHERE_SELFBUFF));
    assert!(
        s.entity_of(fv, foe_nyx).is_some(),
        "Chrono grants True Sight for caster's team"
    );
    assert!(
        s.entity_of(enemy_fv, ally_nyx).is_none(),
        "Chrono does not reveal caster's ally to enemy"
    );

    // Chronosphere also freezes buildings (Dire tower).
    s.hero(fv)
        .refresh()
        .at(tower.pos - Vec2::from_ints(200, 0))
        .cast_on(AbilityId::CHRONOSPHERE, tower.pos)
        .until_cast();
    s.advance(ms(100));
    let tv = s.spectator().current().unwrap().unit(tower_id).unwrap();
    assert!(
        tv.effects
            .iter()
            .any(|e| e.id == EffectId::CHRONOSPHERE_FREEZE)
    );
}

#[test]
fn distortion_field_checks_the_target_and_both_distances() {
    // Use flat, dry, tower-free ground so no tower shots interfere with Lina's attacks.
    let base = Vec2::from_ints(7600, 5000);
    let (mut s, [fv, near_ally, far_ally, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID).at(base),
            SeatSpec::radiant(HeroId::SVEN).at(base + Vec2::from_ints(100, 0)),
            SeatSpec::radiant(HeroId::PUDGE).at(base + Vec2::from_ints(1350, 0)),
            SeatSpec::dire(HeroId::LINA).at(base + Vec2::from_ints(450, 0)),
        ])
        .build();
    for u in [fv, near_ally, far_ally] {
        s.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s.hero(lina).root_self(secs(30.0));
    s.hero(fv).at(base);
    s.hero(near_ally).at(base + Vec2::from_ints(100, 0));
    s.hero(far_ally).at(base + Vec2::from_ints(1350, 0));
    let creep_pos = base + Vec2::from_ints(100, 120);
    let creep = s.spawn_demo_melee_creep(fv, Team::Radiant, creep_pos);
    s.unit(creep)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(creep_pos);

    let lina_id = s.view(lina).id;
    let flight = |s: &mut bota_testkit::TestServer, from: Vec2, target: bota_proto::Target| {
        s.hero(lina).at(from);
        let mark = s.checkpoint();
        s.hero(lina).order(bota_proto::Order::Attack { target });
        s.wait_until(secs(3.0), "Lina projectile launched after mark", |s| {
            s.events_for(lina).since(mark).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::ProjectileLaunched { source: Some(ref src), .. } if **src == lina_id
                )
            })
        });
        let (missile, t0) = s
            .events_for(lina)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::ProjectileLaunched {
                    missile,
                    source: Some(ref src),
                    ..
                } if **src == lina_id => Some((missile, e.time)),
                _ => None,
            })
            .unwrap();
        s.wait_until(secs(3.0), "launched projectile ends", |s| {
            s.events_for(lina).since(mark).all().any(
                |e| matches!(e.kind, EventKind::ProjectileEnded { missile: m, .. } if m == missile),
            )
        });
        s.hero(lina).stop();
        let t1 = s
            .events_for(lina)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::ProjectileEnded { missile: m, .. } if m == missile => Some(e.time),
                _ => None,
            })
            .unwrap();
        t1.saturating_sub(t0)
    };

    // Resolve wire IDs in Lina's own team view (wire IDs are per-seat).
    let id_near = s.entity_of(lina, near_ally).expect("Lina sees near_ally");
    let id_far = s.entity_of(lina, far_ally).expect("Lina sees far_ally");
    let id_creep = s
        .view_of(lina)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(creep_pos, Fixed::from_int(60))
        })
        .expect("Lina sees Radiant melee creep")
        .id;
    // Equal 350u flight distance for all three: near_ally is within 1200u ally_radius,
    // far_ally is at 1350u (> 1200u), creep is not a hero.
    let slow_t = flight(
        &mut s,
        base + Vec2::from_ints(450, 0),
        bota_proto::Target::Unit(id_near),
    );
    let far_t = flight(
        &mut s,
        base + Vec2::from_ints(1700, 0),
        bota_proto::Target::Unit(id_far),
    );
    let creep_t = flight(
        &mut s,
        base + Vec2::from_ints(450, 120),
        bota_proto::Target::Unit(id_creep),
    );
    assert!(
        slow_t > far_t && slow_t > creep_t,
        "Distortion Field slows projectiles only toward nearby heroes (near={slow_t:?}, far={far_t:?}, creep={creep_t:?})"
    );
}

#[test]
fn backtrack_checks_spell_block_and_break_before_rolling() {
    let (mut s, [fv, sd]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::SHADOW_DEMON);
    s.hero(fv)
        .level(25)
        .skills(&[(AbilityId::TIME_WALK, 1)])
        .talent(TalentSlot(7)) // L25R: 20% Backtrack
        .item(ItemId::LINKENS_SPHERE)
        .disarm_self(secs(30.0));
    s.hero(sd)
        .level(6)
        .at(arena_east(400))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .item(ItemId::DAGON_5)
        .disarm_self(secs(30.0));

    // Linken's Sphere blocks targeted spell before Backtrack rolls.
    let hp0 = s.view(fv).hp;
    s.hero(sd).use_item_on(ItemId::DAGON_5, fv).until_cast();
    s.advance(ms(50));
    assert_eq!(s.view(fv).hp, hp0);
    assert!(!s.view(fv).item_ready(ItemId::LINKENS_SPHERE));

    // Break suppresses Backtrack completely across repeated hits (use a fresh duel without Linken's).
    let (mut s2, [fv2, sd2]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::SHADOW_DEMON);
    s2.hero(fv2)
        .level(25)
        .skills(&[(AbilityId::TIME_WALK, 1)])
        .talent(TalentSlot(7))
        .disarm_self(secs(30.0));
    s2.hero(sd2)
        .level(6)
        .at(arena_east(400))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .item(ItemId::DAGON_5)
        .disarm_self(secs(30.0));
    s2.hero(sd2)
        .cast_on(AbilityId::DEMONIC_PURGE, fv2)
        .until_cast();
    s2.wait_for_status(fv2, StatusFlags::BROKEN, secs(2.0));
    for iter in 0..12 {
        s2.hero(fv2).set_pools(100, 100);
        s2.hero(sd2).refresh();
        let before = s2.view(fv2).hp;
        s2.hero(sd2).use_item_on(ItemId::DAGON_5, fv2).until_cast();
        s2.advance(ms(50));
        assert!(
            s2.view(fv2).hp < before,
            "Broken Faceless Void must never Backtrack damage (iter={iter}, before={before}, after={}, broken={})",
            s2.view(fv2).hp,
            s2.view(fv2).has_status(StatusFlags::BROKEN)
        );
    }
}

#[test]
fn time_lock_excludes_item_bash_in_normal_mode_and_allows_it_in_ability_draft() {
    // Normal mode: Skull Basher never procs when carrying Time Lock.
    let (mut s, [fv, foe]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::PUDGE);
    s.hero(fv)
        .level(15)
        .skills(&[(AbilityId::TIME_LOCK, 4)])
        .item(ItemId::SKULL_BASHER)
        .item("item_hyperstone");
    s.hero(foe)
        .level(25)
        .at(arena_east(120))
        .disarm_self(secs(25.0));

    let mark = s.checkpoint();
    s.hero(fv).attack(foe);
    s.wait_until(secs(10.0), "15 attacks in normal mode", |s| {
        s.events_for(fv)
            .since(mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 15
    });
    assert!(
        s.view(fv).item_ready(ItemId::SKULL_BASHER),
        "Skull Basher must not proc on Faceless Void in normal mode"
    );

    // Ability Draft mode: Skull Basher is allowed alongside Time Lock.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::TIME_WALK,
                AbilityId::TIME_DILATION,
                AbilityId::TIME_LOCK,
            ],
            AbilityId::CHRONOSPHERE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s2, [fv2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::TIME_LOCK, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)).level(25),
        ])
        .build();
    s2.hero(fv2)
        .item(ItemId::SKULL_BASHER)
        .item("item_hyperstone");
    s2.hero(foe2).at(arena_east(120)).disarm_self(secs(25.0));
    s2.hero(fv2).attack(foe2);
    s2.wait_until(secs(12.0), "Skull Basher procs in Ability Draft", |s| {
        !s.view(fv2).item_ready(ItemId::SKULL_BASHER)
    });
}

#[test]
fn chronosphere_preserves_target_evasion() {
    let (mut s, [fv, lina, wr]) =
        TestServer::arena_trio(HeroId::FACELESS_VOID, HeroId::LINA, HeroId::WINDRUNNER);
    s.hero(fv).level(6).skills(&[(AbilityId::CHRONOSPHERE, 1)]);
    s.hero(lina).at(arena_east(-300));
    s.hero(wr)
        .level(7)
        .at(arena_east(150))
        .skills(&[(AbilityId::WINDRUN, 4)])
        .disarm_self(secs(20.0))
        .cast(AbilityId::WINDRUN)
        .until_effect(wr, EffectId::WINDRUN);

    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, arena_east(150))
        .until_effect(wr, EffectId::CHRONOSPHERE_FREEZE);
    let mark = s.checkpoint();
    s.hero(fv).attack(wr);
    s.hero(lina).attack(wr);
    s.wait_until(secs(3.0), "attacks miss Windrun inside Chronosphere", |s| {
        s.events_for(fv)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Missed { .. }))
    });
    assert_eq!(s.attack_damage_since(wr, mark, wr), 0);
}

#[test]
fn time_dilation_advances_the_charge_clock_on_the_same_ticks_as_cooldowns() {
    let (mut s, [fv, sniper]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::SNIPER);
    s.hero(fv)
        .level(10)
        .skills(&[(AbilityId::TIME_DILATION, 4)])
        .disarm_self(secs(20.0));
    s.hero(sniper)
        .level(6)
        .at(arena_east(300))
        .skills(&[(AbilityId::SHRAPNEL, 1), (AbilityId::ASSASSINATE, 1)])
        .disarm_self(secs(20.0));

    // Spend all 3 Shrapnel charges and cast Assassinate so both charge restore and CD tick.
    for _ in 0..3 {
        s.hero(sniper)
            .cast_on(AbilityId::SHRAPNEL, arena_east(300))
            .until_cast();
        s.advance(secs(1.1));
    }
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, fv)
        .until_cast();
    // Wait for Assassinate projectile + ministun to resolve before casting Time Dilation.
    s.advance(secs(0.6));

    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_effect(sniper, EffectId::TIME_DILATION_SLOW);
    let shrap0 = s
        .view(sniper)
        .ability(AbilityId::SHRAPNEL)
        .charge_restore_left;
    let ult0 = s.view(sniper).ability(AbilityId::ASSASSINATE).cooldown_left;
    s.advance(secs(1.0));
    let shrap1 = s
        .view(sniper)
        .ability(AbilityId::SHRAPNEL)
        .charge_restore_left;
    let ult1 = s.view(sniper).ability(AbilityId::ASSASSINATE).cooldown_left;
    assert_eq!(
        shrap0.saturating_sub(shrap1),
        ult0.saturating_sub(ult1),
        "charge restore clock and ability cooldown must slow in exact lockstep"
    );
    assert!(shrap0.saturating_sub(shrap1) <= 15);
}

#[test]
fn chronosphere_freezes_owned_courier_and_ward_without_hastening_them() {
    let (mut s, [fv, foe]) = TestServer::arena_duel(HeroId::FACELESS_VOID, HeroId::PUDGE);
    s.hero(fv)
        .level(6)
        .skills(&[(AbilityId::CHRONOSPHERE, 1)])
        .item(ItemId::OBSERVER_WARD)
        .disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(1200));

    s.hero(fv)
        .use_item_on(ItemId::OBSERVER_WARD, arena_offset(0, 100))
        .until_cast();
    let ward = s.require_unit(fv, |u| u.team == Team::Radiant && u.kind == UnitKind::Ward);
    let courier = s.require_unit(fv, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Courier
    });
    s.unit(courier).at(arena_east(100)).stop();
    // Wait out the full 3.0s fountain invulnerability linger after teleporting courier out of base.
    s.advance(secs(3.5));
    s.unit(courier).at(arena_east(100)).stop();

    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s.advance(ms(100));
    for (name, unit) in [("ward", ward), ("courier", courier)] {
        assert!(
            s.unit_view(unit).has_effect(EffectId::CHRONOSPHERE_FREEZE),
            "{name} must be frozen by Chronosphere (statuses={:?}, pos={:?})",
            s.unit_view(unit).statuses,
            s.unit_view(unit).pos
        );
        assert!(
            !s.unit_view(unit)
                .has_effect(EffectId::CHRONOSPHERE_SELFBUFF)
        );
    }
}

#[test]
fn chronosphere_geometry_is_published_while_the_dome_freezes_units() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;

    let (mut s, [fv, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .learn(AbilityId::CHRONOSPHERE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let center = s.view(axe).pos;
    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, center)
        .until_effect(axe, EffectId::CHRONOSPHERE_FREEZE);
    let rad_view = s.view_of(fv);
    let radiant = rad_view
        .ground_zones
        .iter()
        .find(|z| z.ability == AbilityId::CHRONOSPHERE);
    let dire_view = s.view_of(axe);
    let dire = dire_view
        .ground_zones
        .iter()
        .find(|z| z.ability == AbilityId::CHRONOSPHERE);
    assert!(radiant.is_some_and(|z| z.center == center && z.remaining_ticks == 113));
    assert!(dire.is_some_and(|z| z.center == center && z.remaining_ticks == 0));
}

#[test]
fn recasting_time_dilation_leaves_the_first_debuff_active() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [fv, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .learn(AbilityId::TIME_DILATION, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_effect(foe, EffectId::TIME_DILATION_SLOW);
    s.hero(fv).refresh_hero(true, false);
    s.hero(fv)
        .cast(AbilityId::TIME_DILATION)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    assert_eq!(
        s.events_for(fv)
            .since(mark)
            .casts()
            .by_seat(fv)
            .ability(AbilityId::TIME_DILATION)
            .count(),
        2
    );
    let distinct = s
        .view(foe)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::TIME_DILATION_SLOW)
        .count();
    assert_eq!(distinct, 2);
}

#[test]
fn faceless_void_shard_time_dilation_self_buff_pauses_in_chronosphere() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [fv, axe]) = TestServer::arena_duel_at(HeroId::FACELESS_VOID, HeroId::AXE, 200);
    s.hero(fv)
        .level(18)
        .shard()
        .skills(&[(AbilityId::TIME_DILATION, 4), (AbilityId::CHRONOSPHERE, 3)]);
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(200));

    s.hero(fv).cast(AbilityId::TIME_DILATION).until_cast();
    s.wait_for_effect(fv, EffectId::TIME_DILATION_SELFBUFF, secs(1.0));
    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(fv, EffectId::CHRONOSPHERE_SELFBUFF, secs(1.0));
    let left_before = s
        .view(fv)
        .effect(EffectId::TIME_DILATION_SELFBUFF)
        .and_then(|e| e.ticks_left)
        .expect("self-buff ticks_left");
    s.advance(secs(2.0));
    assert!(s.view(fv).has_effect(EffectId::CHRONOSPHERE_SELFBUFF));
    let left_after = s
        .view(fv)
        .effect(EffectId::TIME_DILATION_SELFBUFF)
        .and_then(|e| e.ticks_left)
        .unwrap_or(0);
    assert_eq!(
        left_after, left_before,
        "TIME_DILATION_SELFBUFF must pause inside Chronosphere"
    );
}

/// items-03 B17: Force Staff must NOT push a unit trapped inside Faceless Void's Chronosphere
/// (live Dota 7.42a confirmed: `moved_chrono_order = 0`, `fs_cd_after_chrono = 0`).
#[test]
fn force_staff_cannot_push_unit_inside_chronosphere() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    // Chronosphere centered at RIVER + (350, 0) (radius 500 -> covers RIVER-150..RIVER+850).
    // Sven at RIVER + (100, 0) is inside Chrono; Lion at RIVER + (-250, 0) is OUTSIDE Chrono
    // and only 350u from Sven (< 550u enemy Force Staff range).
    let (mut s, [fv, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .at(RIVER + Vec2::from_ints(-100, 0))
            .level(6)
            .learn(AbilityId::CHRONOSPHERE, 1),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(-250, 0))
            .item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::SVEN).at(RIVER + Vec2::from_ints(100, 0)),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, RIVER + Vec2::from_ints(350, 0))
        .until_effect(sven, EffectId::CHRONOSPHERE_FREEZE);
    s.expect_no_effect(lion, EffectId::CHRONOSPHERE_FREEZE);

    let pos0 = s.view(sven).pos;
    let _ = s.hero(lion).try_use_item_on(ItemId::FORCE_STAFF, sven);
    s.advance(secs(0.7));
    assert_eq!(
        dist_units(s.view(sven).pos, pos0),
        0,
        "Force Staff pushed a victim inside Chronosphere (items-03 B17)"
    );
}
