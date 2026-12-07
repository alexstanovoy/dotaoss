//! Rubick (`npc_dota_hero_rubick`) Dota 7.42a behavioral E2E tests.

use bota_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId,
    Inflictor, Order, RejectReason, SlotId, Target, Team, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatHandle, SeatSpec, TestServer, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

fn steal_from(s: &mut TestServer, rubick: SeatHandle, donor: SeatHandle, expected: Ab) {
    s.wait_until(secs(6.0), "Spell Steal ready", |s| {
        s.view(rubick).ability_cooldown_remaining(Ab::SPELL_STEAL) == ms(0)
    });
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, donor).until_cast();
    s.wait_until(secs(2.5), "stolen spell arrives in slot 3", |s| {
        s.view(rubick).abilities[3].id == expected
    });
}

#[test]
fn rubick_layout_stats_telekinesis_enemy_ally_self_land_clamp_and_rank_reach() {
    let (mut s, [rubick, ally, foe, near]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::TELEKINESIS, 1)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::radiant(HeroId::AXE)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(10),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(15),
            SeatSpec::dire(HeroId::AXE)
                .at(HOME + Vec2::from_ints(700, 0))
                .level(15),
        ])
        .build();
    for seat in [rubick, ally, foe, near] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }
    assert_eq!(s.view(rubick).move_speed, Fixed::from_int(290));
    let ids: Vec<Ab> = s.view(rubick).abilities.iter().map(|a| a.id).collect();
    assert_eq!(
        ids,
        [
            Ab::TELEKINESIS,
            Ab::FADE_BOLT,
            Ab::ARCANE_SUPREMACY,
            Ab::EMPTY,
            Ab::EMPTY,
            Ab::SPELL_STEAL,
            Ab::CURIOSITY,
        ]
    );
    assert_eq!(s.view(rubick).ability(Ab::TELEKINESIS).range, Some(550));
    s.hero(rubick)
        .learn(Ab::TELEKINESIS, 3)
        .learn(Ab::ARCANE_SUPREMACY, 4);
    // Behavioral reach check: Telekinesis L4 (625) + Arcane Supremacy L4 (+200) = 825u without walking.
    s.hero(foe).at(HOME + Vec2::from_ints(800, 0)).stop();
    s.advance(ms(50));
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, foe)
        .until_effect(foe, Ef::TELEKINESIS);
    assert_eq!(
        s.view(rubick).pos,
        HOME,
        "Telekinesis L4 + Arcane Supremacy L4 casts at 800u without walking"
    );
    s.wait_until(secs(2.5), "initial Telekinesis ends", |s| {
        !s.view(foe).has_effect(Ef::TELEKINESIS)
            && s.view(rubick).abilities[0].id == Ab::TELEKINESIS
    });
    s.hero(foe).at(HOME + Vec2::from_ints(500, 0)).stop();
    s.hero(rubick).refresh_hero(true, true);

    // Without Shard, Telekinesis refuses allies.
    s.hero(rubick)
        .try_cast_on(Ab::TELEKINESIS, ally)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Enemy Telekinesis holds aloft, shows TELEKINESIS_LAND in slot 0, clamps throw to 375.
    let origin = s.view(foe).pos;
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, foe)
        .until_effect(foe, Ef::TELEKINESIS);
    s.wait_until(secs(0.3), "slot 0 shows TELEKINESIS_LAND", |s| {
        s.view(rubick).abilities[0].id == Ab::TELEKINESIS_LAND
    });
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS_LAND, origin + Vec2::from_ints(0, 2000))
        .until_cast();
    s.wait_until(secs(2.5), "lifted enemy lands", |s| {
        !s.view(foe).has_effect(Ef::TELEKINESIS)
            && s.view(rubick).abilities[0].id == Ab::TELEKINESIS
    });
    assert_eq!(s.view(rubick).abilities[0].id, Ab::TELEKINESIS);
    let landed = s.view(foe).pos;
    assert!(
        (landed.y - origin.y).abs() <= Fixed::from_int(385)
            && (landed.y - origin.y) >= Fixed::from_int(350),
        "Telekinesis Land clamps throw to ~375 (origin={origin:?}, landed={landed:?})"
    );
    assert!(!s.view(foe).has_effect(Ef::TELEKINESIS_STUN));

    // Landing near another enemy stuns nearby enemy (not thrown foe).
    s.hero(foe).at(HOME + Vec2::from_ints(500, 0)).stop();
    s.hero(near).at(HOME + Vec2::from_ints(650, 0)).stop();
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, foe)
        .until_effect(foe, Ef::TELEKINESIS);
    s.wait_until(secs(2.5), "impact stuns nearby enemy", |s| {
        s.view(near).has_effect(Ef::TELEKINESIS_STUN)
            && !s.view(foe).has_effect(Ef::TELEKINESIS)
            && s.view(rubick).abilities[0].id == Ab::TELEKINESIS
    });
    assert!(!s.view(foe).has_effect(Ef::TELEKINESIS_STUN));

    // Shard Telekinesis lifts ally for 0.5s without stunning ally (stuns nearby enemy),
    // and self-cast shows TELEKINESIS_LAND_SELF and lands at aimed point.
    s.hero(rubick).shard().refresh_hero(true, true);
    s.hero(ally).at(HOME + Vec2::from_ints(300, 0)).stop();
    s.hero(foe).at(HOME + Vec2::from_ints(300, 100)).stop();
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, ally)
        .until_effect(ally, Ef::TELEKINESIS);
    s.wait_until(secs(1.2), "Shard ally throw lands after 0.5s", |s| {
        !s.view(ally).has_effect(Ef::TELEKINESIS)
            && s.view(rubick).abilities[0].id == Ab::TELEKINESIS
    });
    assert!(s.view(foe).has_effect(Ef::TELEKINESIS_STUN));
    assert!(!s.view(ally).has_effect(Ef::TELEKINESIS_STUN));

    s.hero(rubick).refresh_hero(true, true);
    let self_origin = s.view(rubick).pos;
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, rubick)
        .until_effect(rubick, Ef::TELEKINESIS);
    s.wait_until(secs(0.3), "slot 0 shows TELEKINESIS_LAND_SELF", |s| {
        s.view(rubick).abilities[0].id == Ab::TELEKINESIS_LAND_SELF
    });
    let self_aim = self_origin + Vec2::from_ints(0, 200);
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS_LAND_SELF, self_aim)
        .until_cast();
    s.wait_until(secs(1.2), "self Telekinesis lands", |s| {
        !s.view(rubick).has_effect(Ef::TELEKINESIS)
            && s.view(rubick).abilities[0].id == Ab::TELEKINESIS
    });
    assert_eq!(s.view(rubick).abilities[0].id, Ab::TELEKINESIS);
    assert!(
        s.view(rubick).pos.within(self_aim, Fixed::from_int(20)),
        "self Telekinesis lands at aimed point"
    );
}

#[test]
fn fade_bolt_jump_decay_arcane_supremacy_spell_amp_and_curiosity_stacks() {
    let (mut s, [rubick, pudge1, pudge2, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::ARCANE_SUPREMACY, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(700, 0))
                .level(15),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(1000, 0))
                .level(15),
            SeatSpec::dire(HeroId::AXE)
                .at(HOME + Vec2::from_ints(-1500, 0))
                .level(6)
                .learn(Ab::BERSERKERS_CALL, 1),
        ])
        .build();
    for seat in [rubick, pudge1, pudge2, axe] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }

    let m0 = s.checkpoint();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, pudge1).until_cast();
    s.advance(secs(1.0));
    let d1 = s
        .events_for(pudge1)
        .since(m0)
        .damaged(pudge1)
        .by(Inflictor::Ability(Ab::FADE_BOLT))
        .total();
    let d2 = s
        .events_for(pudge2)
        .since(m0)
        .damaged(pudge2)
        .by(Inflictor::Ability(Ab::FADE_BOLT))
        .total();
    let ratio = d2 * 1000 / d1;
    assert!(
        (936..=946).contains(&ratio),
        "6% decay per jump (d1={d1}, d2={d2}, ratio={ratio})"
    );
    assert!(s.view(pudge1).has_effect(Ef::FADE_BOLT_DEBUFF));
    assert!(s.view(pudge2).has_effect(Ef::FADE_BOLT_DEBUFF));

    // Compare Fade Bolt damage with vs without Arcane Supremacy rank 4 (+21% spell amp).
    let (mut s_no, [r_no, p_no]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::FADE_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(15),
        ])
        .build();
    let m_no = s_no.checkpoint();
    s_no.hero(r_no).cast_on(Ab::FADE_BOLT, p_no).until_cast();
    s_no.advance(ms(300));
    let d_no = s_no
        .events_for(p_no)
        .since(m_no)
        .damaged(p_no)
        .by(Inflictor::Ability(Ab::FADE_BOLT))
        .total();
    assert!(
        d1 > d_no * 115 / 100,
        "Arcane Supremacy L4 adds +21% spell amp ({d1} vs {d_no})"
    );

    // 2. Curiosity: base 18 stacks at L18; enemy cast adds +2 stacks (+2 attack dmg) for 20s;
    //    L25R Curiosity talent scales bonus by 1.5x; watched enemy dying within 3s leaves +1 permanent stack (cleared on ResetHero).
    s.hero(axe).at(HOME + Vec2::from_ints(400, 0)).stop();
    s.advance(ms(50));
    let base_dmg = s.view(rubick).attack_damage;
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.advance(ms(500));
    assert_eq!(
        s.view(rubick).attack_damage,
        base_dmg + 2,
        "watching enemy cast adds 2 Curiosity stacks (+2 damage)"
    );
    s.advance(secs(20.5));
    assert_eq!(s.view(rubick).attack_damage, base_dmg);

    s.hero(rubick)
        .level(25)
        .talent("special_bonus_unique_rubick_curiosity_factor");
    s.advance(ms(50));
    assert!(
        s.view(rubick).attack_damage > base_dmg + 9,
        "L25R Curiosity talent scales attack damage bonus"
    );

    let (mut sk, [rk, axek, killer]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::FADE_BOLT, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(HOME + Vec2::from_ints(400, 0))
                .level(1)
                .learn(Ab::BERSERKERS_CALL, 1),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(450, 0))
                .level(10)
                .item("item_dagon"),
        ])
        .build();
    for seat in [rk, axek, killer] {
        sk.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }
    let dmg0 = sk.view(rk).attack_damage;
    sk.hero(axek).cast(Ab::BERSERKERS_CALL).until_cast();
    sk.advance(ms(300));
    assert_eq!(sk.view(rk).attack_damage, dmg0 + 2);
    sk.hero(rk).cast_on(Ab::FADE_BOLT, axek).until_cast();
    sk.advance(secs(1.5));
    sk.hero(axek).suicide();
    sk.advance(ms(200));
    assert_eq!(
        sk.view(rk).attack_damage,
        dmg0 + 1,
        "watched enemy dying within 3s of Rubick damage leaves +1 permanent Curiosity stack"
    );
    sk.hero(rk).reset_hero();
    sk.advance(ms(100));
    sk.hero(rk)
        .at(HOME)
        .level(18)
        .control(rk, ControlKind::Disarm, secs(30.0));
    sk.advance(ms(100));
    assert_eq!(
        sk.view(rk).attack_damage,
        dmg0,
        "ResetHero clears permanent Curiosity kill stacks"
    );

    sk.hero(axek).respawn().at(HOME + Vec2::from_ints(400, 0));
    sk.hero(rk)
        .at(HOME)
        .learn(Ab::FADE_BOLT, 1)
        .refresh_hero(true, true);
    sk.hero(axek)
        .refresh_hero(true, true)
        .cast(Ab::BERSERKERS_CALL)
        .until_cast();
    sk.advance(ms(300));
    sk.hero(rk).cast_on(Ab::FADE_BOLT, axek).until_cast();
    sk.advance(secs(4.0));
    sk.hero(axek).set_pools(10, 100);
    sk.hero(killer).use_item_on("item_dagon", axek).until_cast();
    sk.wait_until(secs(1.0), "ally kills Axe after 3s grace", |s| {
        s.try_view(axek).is_none()
    });
    sk.advance(ms(100));
    assert_eq!(
        sk.view(rk).attack_damage,
        dmg0,
        "watched enemy dying after 3s grace period leaves no permanent stack"
    );
}

#[test]
fn spell_steal_orb_jaunt_scepter_slots_replacement_flight_death_and_expiry() {
    let (mut s, [rubick, puck, sf]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::TELEKINESIS, 4)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::ARCANE_SUPREMACY, 4)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::dire(HeroId::PUCK)
                .at(HOME + Vec2::from_ints(600, 0))
                .level(18)
                .learn(Ab::ILLUSORY_ORB, 3),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(HOME + Vec2::from_ints(700, 0))
                .level(18)
                .learn(Ab::RAZE_NEAR, 3),
        ])
        .build();
    for seat in [rubick, puck, sf] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }

    // 1. Stealing from a hero who cast nothing refuses cleanly (no cooldown spent).
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, sf);
    s.advance(secs(1.0));
    assert_eq!(s.view(rubick).abilities[3].id, Ab::EMPTY);
    assert_eq!(
        s.view(rubick).ability_cooldown_remaining(Ab::SPELL_STEAL),
        ms(0)
    );

    // 2. Steal Puck's L3 Orb -> copies rank 3 (even if Puck levels up to 4 mid-flight!), keeps Jaunt at slot 7.
    let dmg_before_cast = s.view(rubick).attack_damage;
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, HOME + Vec2::from_ints(1600, 0))
        .until_cast();
    s.advance(ms(150));
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, puck).until_cast();
    s.hero(puck).learn(Ab::ILLUSORY_ORB, 1);
    s.wait_until(secs(2.0), "stolen Orb arrives", |s| {
        s.view(rubick).try_ability(Ab::ILLUSORY_ORB).is_some()
    });
    assert_eq!(s.view(rubick).abilities[3].id, Ab::ILLUSORY_ORB);
    assert_eq!(
        s.view(rubick).abilities[3].level,
        Some(3),
        "rank frozen at cast time"
    );
    assert_eq!(s.view(rubick).abilities[4].id, Ab::EMPTY);
    assert_eq!(s.view(rubick).abilities[5].id, Ab::SPELL_STEAL);
    assert_eq!(s.view(rubick).abilities[7].id, Ab::ETHEREAL_JAUNT);
    assert_eq!(
        s.view(rubick).attack_damage,
        dmg_before_cast + 4,
        "watched cast (+2) + Spell Steal (+2) = +4 Curiosity stacks"
    );

    // 3. Stolen Orb in flight swaps Jaunt into slot 3, Jaunt teleports & restores Orb, R3 cuts CD by 30%.
    let start = s.view(rubick).pos;
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, start + Vec2::from_ints(0, 1500))
        .until_cast();
    s.advance(ms(300));
    assert_eq!(s.view(rubick).abilities[3].id, Ab::ETHEREAL_JAUNT);
    assert_eq!(s.view(rubick).abilities[7].id, Ab::ILLUSORY_ORB);
    let orb_cd = s.view(rubick).ability_cooldown_remaining(Ab::ILLUSORY_ORB);
    assert!(
        orb_cd <= secs(7.5) && orb_cd >= secs(6.0),
        "R3 Spell Steal cuts L3 Orb 10s CD by 30% to ~7s (got {orb_cd:?})"
    );
    s.hero(rubick).cast(Ab::ETHEREAL_JAUNT).until_cast();
    s.advance(ms(100));
    assert!(s.view(rubick).pos.y > start.y + Fixed::from_int(100));
    assert_eq!(s.view(rubick).abilities[3].id, Ab::ILLUSORY_ORB);
    assert_eq!(s.view(rubick).abilities[7].id, Ab::ETHEREAL_JAUNT);

    // 4. Launch Orb toward SF, then replace with Near Shadowraze (no Scepter): Orb finishes flight and hits SF.
    s.hero(rubick).at(HOME).refresh_hero(true, true);
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    let sf_hp0 = s.view(sf).hp;
    let sf_pos = s.view(sf).pos;
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, sf_pos)
        .until_cast();
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    assert_eq!(s.view(rubick).abilities[3].id, Ab::RAZE_NEAR);
    assert_eq!(s.view(rubick).abilities[4].id, Ab::EMPTY);
    assert!(s.view(rubick).try_ability(Ab::RAZE_MID).is_none());
    assert!(s.view(rubick).try_ability(Ab::ETHEREAL_JAUNT).is_none());
    s.wait_until(
        secs(2.5),
        "replaced Orb finishes flight and damages SF",
        |s| s.view(sf).hp < sf_hp0,
    );

    // 5. Scepter keeps previous spell (Raze Near) in slot 4 through Orb/Jaunt swap!
    s.hero(rubick).scepter();
    s.hero(puck)
        .refresh_hero(true, true)
        .cast_on(Ab::ILLUSORY_ORB, HOME + Vec2::from_ints(1600, 0))
        .until_cast();
    steal_from(&mut s, rubick, puck, Ab::ILLUSORY_ORB);
    assert_eq!(s.view(rubick).abilities[3].id, Ab::ILLUSORY_ORB);
    assert_eq!(s.view(rubick).abilities[4].id, Ab::RAZE_NEAR);
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, HOME + Vec2::from_ints(0, 1500))
        .until_cast();
    s.advance(ms(250));
    assert_eq!(s.view(rubick).abilities[3].id, Ab::ETHEREAL_JAUNT);
    assert_eq!(s.view(rubick).abilities[4].id, Ab::RAZE_NEAR);
    assert_eq!(s.view(rubick).abilities[7].id, Ab::ILLUSORY_ORB);

    // 6. Dying clears all stolen spells!
    s.hero(rubick).suicide();
    s.advance(ms(100));
    s.hero(rubick).respawn();
    s.advance(ms(50));
    assert_eq!(s.view(rubick).abilities[3].id, Ab::EMPTY);
    assert_eq!(s.view(rubick).abilities[4].id, Ab::EMPTY);
}

#[test]
fn spell_steal_cooldown_memory_and_talents_mana_and_amp() {
    let (mut s, [rubick, puck, sf]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(25)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::ARCANE_SUPREMACY, 4)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::dire(HeroId::PUCK)
                .at(HOME + Vec2::from_ints(600, 0))
                .level(18)
                .learn(Ab::ILLUSORY_ORB, 3)
                .learn(Ab::DREAM_COIL, 3),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(HOME + Vec2::from_ints(700, 0))
                .level(18)
                .learn(Ab::RAZE_NEAR, 3),
        ])
        .build();
    for seat in [rubick, puck, sf] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }

    // 1. Re-stealing a let-go spell (without Scepter) restores its running cooldown!
    // Use Dream Coil (60s CD -> 42s with R3 Spell Steal) so its cooldown stays well above Spell Steal's 4s CD.
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, HOME + Vec2::from_ints(900, 0))
        .until_cast();
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    steal_from(&mut s, rubick, puck, Ab::DREAM_COIL);
    s.hero(rubick)
        .cast_on(Ab::DREAM_COIL, HOME + Vec2::from_ints(0, 600))
        .until_cast();
    let cd_after_cast = s.view(rubick).ability_cooldown_remaining(Ab::DREAM_COIL);
    assert!(cd_after_cast > secs(30.0));
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    s.advance(secs(1.5));
    steal_from(&mut s, rubick, puck, Ab::DREAM_COIL);
    let cd_restored = s.view(rubick).ability_cooldown_remaining(Ab::DREAM_COIL);
    assert!(
        cd_restored > secs(15.0) && cd_restored < cd_after_cast,
        "re-stealing Dream Coil restores running cooldown ({cd_restored:?} vs {cd_after_cast:?})"
    );

    // 2. With Scepter, re-stealing Orb from slot 4 back to slot 3 keeps its running cooldown!
    s.hero(rubick).scepter().refresh_hero(true, true);
    s.hero(puck)
        .refresh_hero(true, true)
        .cast_on(Ab::ILLUSORY_ORB, HOME + Vec2::from_ints(1600, 0))
        .until_cast();
    steal_from(&mut s, rubick, puck, Ab::ILLUSORY_ORB);
    // Wait for Spell Steal cooldown before launching Orb so we can steal Raze Near while Orb still flies.
    s.wait_until(secs(6.0), "Spell Steal ready before Orb flight", |s| {
        s.view(rubick).ability_cooldown_remaining(Ab::SPELL_STEAL) == ms(0)
    });
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, HOME + Vec2::from_ints(0, 1200))
        .until_cast();
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    assert_eq!(s.view(rubick).abilities[3].id, Ab::RAZE_NEAR);
    assert_eq!(s.view(rubick).abilities[4].id, Ab::ETHEREAL_JAUNT);
    s.wait_until(secs(6.0), "Spell Steal ready for Scepter promotion", |s| {
        s.view(rubick).ability_cooldown_remaining(Ab::SPELL_STEAL) == ms(0)
    });
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, puck).until_cast();
    s.advance(secs(1.0));
    assert!(
        s.view(rubick).ability_cooldown_remaining(Ab::ILLUSORY_ORB) > secs(0.5),
        "Scepter promotion from slot 4 keeps running cooldown"
    );

    // 3. L15R mana talent (-40% mana on stolen spells ONLY) & L25L spell amp talent (+30% on stolen spells ONLY).
    s.hero(rubick).refresh_hero(true, true);
    let fade_cost0 = s.view(rubick).ability(Ab::FADE_BOLT).mana_cost.unwrap();
    let orb_cost0 = s.view(rubick).ability(Ab::ILLUSORY_ORB).mana_cost.unwrap();
    let m_orb0 = s.checkpoint();
    let puck_pos = s.view(puck).pos;
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, puck_pos)
        .until_cast();
    s.wait_until(secs(2.0), "base stolen Orb hits Puck", |s| {
        s.events_for(puck)
            .since(m_orb0)
            .damaged(puck)
            .by(Inflictor::Ability(Ab::ILLUSORY_ORB))
            .any()
    });
    let orb_dmg0 = s
        .events_for(puck)
        .since(m_orb0)
        .damaged(puck)
        .by(Inflictor::Ability(Ab::ILLUSORY_ORB))
        .amounts()
        .into_iter()
        .max()
        .expect("base Orb impact damage");
    let m_fb0 = s.checkpoint();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, puck).until_cast();
    s.advance(ms(200));
    let fb_dmg0 = s
        .events_for(puck)
        .since(m_fb0)
        .damaged(puck)
        .by(Inflictor::Ability(Ab::FADE_BOLT))
        .amounts()[0];

    // Let the first Orb finish flying past Puck before measuring the L25L Orb impact.
    s.advance(secs(3.0));
    s.hero(rubick)
        .talent("special_bonus_unique_rubick_6")
        .talent("special_bonus_unique_rubick_5")
        .refresh_hero(true, true);
    s.advance(ms(50));
    assert_eq!(
        s.view(rubick).ability(Ab::ILLUSORY_ORB).mana_cost,
        Some(orb_cost0 - orb_cost0 * 40 / 100),
        "L15R cuts stolen spell mana cost by 40%"
    );
    assert_eq!(
        s.view(rubick).ability(Ab::FADE_BOLT).mana_cost,
        Some(fade_cost0),
        "L15R leaves own Fade Bolt mana cost unchanged"
    );
    s.hero(puck).set_pools(100, 100);
    let m_orb1 = s.checkpoint();
    let puck_pos1 = s.view(puck).pos;
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, puck_pos1)
        .until_cast();
    s.advance(secs(1.5));
    let orb_dmg1 = s
        .events_for(puck)
        .since(m_orb1)
        .damaged(puck)
        .by(Inflictor::Ability(Ab::ILLUSORY_ORB))
        .amounts()
        .into_iter()
        .max()
        .expect("L25L Orb impact damage");
    s.hero(puck).set_pools(100, 100);
    let m_fb1 = s.checkpoint();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, puck).until_cast();
    s.advance(ms(200));
    let fb_dmg1 = s
        .events_for(puck)
        .since(m_fb1)
        .damaged(puck)
        .by(Inflictor::Ability(Ab::FADE_BOLT))
        .amounts()[0];
    assert!(
        orb_dmg1 > orb_dmg0 * 118 / 100,
        "L25L adds +30% spell amp to stolen Orb ({orb_dmg1} vs {orb_dmg0})"
    );
    assert_eq!(
        fb_dmg1, fb_dmg0,
        "L25L does not amplify own Fade Bolt ({fb_dmg1} vs {fb_dmg0})"
    );
}

#[test]
fn spell_steal_toggles_item_preservation_and_timerless_modifier_cleanup() {
    let (mut s, [rubick, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(10)
                .learn(Ab::ROT, 2)
                .learn(Ab::MEAT_HOOK, 1)
                .item("item_dagon"),
        ])
        .build();
    s.hero(rubick)
        .control(rubick, ControlKind::Disarm, secs(20.0));
    s.hero(pudge)
        .control(pudge, ControlKind::Disarm, secs(20.0))
        .control(pudge, ControlKind::Root, secs(20.0));

    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.hero(pudge).use_item_on("item_dagon", rubick).until_cast();
    steal_from(&mut s, rubick, pudge, Ab::ROT);
    s.hero(rubick).cast(Ab::ROT).until_effect(rubick, Ef::ROT);

    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, HOME + Vec2::from_ints(500, 600))
        .until_cast();
    steal_from(&mut s, rubick, pudge, Ab::MEAT_HOOK);
    s.wait_until(
        secs(1.0),
        "replacing stolen Rot clears its Rot modifier",
        |s| !s.view(rubick).has_effect(Ef::ROT),
    );
}

#[test]
fn spell_steal_ignores_lotus_and_counterspell_and_refuses_duplicate_or_structural_spells() {
    let (mut s, [rubick, puck, am, invoker, meepo]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::dire(HeroId::PUCK)
                .at(HOME + Vec2::from_ints(600, 0))
                .level(18)
                .learn(Ab::ILLUSORY_ORB, 3)
                .item("item_lotus_orb"),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(HOME + Vec2::from_ints(600, 150))
                .level(18)
                .learn(Ab::COUNTERSPELL, 4)
                .shard(),
            SeatSpec::dire(HeroId::INVOKER)
                .at(HOME + Vec2::from_ints(600, -150))
                .level(25)
                .max_abilities(),
            SeatSpec::dire(HeroId::MEEPO)
                .at(HOME + Vec2::from_ints(600, 300))
                .level(10)
                .learn(Ab::DIVIDED_WE_STAND, 1)
                .shard(),
        ])
        .build();
    for seat in [rubick, puck, am, invoker, meepo] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }

    // 1. Lotus Orb on Puck does NOT reflect Spell Steal!
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, HOME + Vec2::from_ints(1600, 0))
        .until_cast();
    s.hero(puck)
        .use_item_on("item_lotus_orb", puck)
        .until_cast();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, puck).until_cast();
    steal_from(&mut s, rubick, puck, Ab::ILLUSORY_ORB);
    assert!(
        s.view(puck).try_ability(Ab::FADE_BOLT).is_none(),
        "Lotus Orb does not reflect Spell Steal"
    );

    // 2. Shard Anti-Mage Counterspell does NOT reflect Spell Steal or create an illusion!
    s.hero(am)
        .cast(Ab::COUNTERSPELL)
        .until_effect(am, Ef::COUNTERSPELL);
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, am);
    s.advance(secs(1.0));
    assert_eq!(
        s.view_of(am)
            .units()
            .filter(|u| u.team == Team::Dire && u.is_illusion)
            .count(),
        0,
        "Counterspell creates no illusion against Spell Steal"
    );

    // 3. Invoker pressing Quas orb is NEVER a steal source; Invoked Sun Strike scales with Exort 7!
    s.hero(invoker).cast(Ab::QUAS).until_cast();
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, invoker);
    s.advance(secs(1.0));
    assert!(s.view(rubick).try_ability(Ab::QUAS).is_none());
    s.hero(invoker).cast(Ab::EXORT).until_cast();
    s.hero(invoker).cast(Ab::EXORT).until_cast();
    s.hero(invoker).cast(Ab::EXORT).until_cast();
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(ms(100));
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, HOME + Vec2::from_ints(1600, 1600))
        .until_cast();
    steal_from(&mut s, rubick, invoker, Ab::SUN_STRIKE);
    // Wait for the Lotus-reflected Fade Bolt spell-reduction debuff on Rubick to expire.
    s.wait_for_effect_end(rubick, Ef::FADE_BOLT_DEBUFF, secs(12.0));
    // Move Puck clear of other Dire heroes so Sun Strike does not split its Pure damage.
    let solo_pos = HOME + Vec2::from_ints(1200, -900);
    s.hero(puck).at(solo_pos).stop().set_pools(100, 100);
    s.advance(ms(50));
    let m_ss = s.checkpoint();
    s.hero(rubick)
        .cast_on(Ab::SUN_STRIKE, solo_pos)
        .until_cast();
    s.wait_until(secs(2.5), "stolen Sun Strike lands on Puck", |s| {
        s.events_for(puck)
            .since(m_ss)
            .damaged(puck)
            .by(Inflictor::Ability(Ab::SUN_STRIKE))
            .any()
    });
    let ss_dmg = s
        .events_for(puck)
        .since(m_ss)
        .damaged(puck)
        .by(Inflictor::Ability(Ab::SUN_STRIKE))
        .amounts()[0];
    assert!(
        ss_dmg >= 415,
        "stolen Sun Strike scales with donor Exort 7 (>= 415 Pure, got {ss_dmg})"
    );

    // 4. Meepo Divided We Stand cannot be stolen.
    s.hero(rubick).refresh_hero(true, true);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, meepo);
    s.advance(secs(1.0));
    assert!(s.view(rubick).try_ability(Ab::DIVIDED_WE_STAND).is_none());
}

#[test]
fn spell_steal_poof_rules_shrapnel_charges_and_scepter_companions() {
    // 1. Stolen Poof: cannot Poof to own Manta illusion across the map, CAN Poof onto self!
    let (mut sp, [rp, meepo, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::SPELL_STEAL, 3)
                .item("item_manta"),
            SeatSpec::dire(HeroId::MEEPO)
                .at(HOME + Vec2::from_ints(600, 0))
                .level(10)
                .learn(Ab::POOF, 2),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(15),
        ])
        .build();
    for seat in [rp, meepo, foe] {
        sp.hero(seat).control(seat, ControlKind::Disarm, secs(20.0));
    }
    sp.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    sp.wait_for_channel_end(meepo, secs(2.5));
    steal_from(&mut sp, rp, meepo, Ab::POOF);
    sp.hero(rp).use_item("item_manta").until_cast();
    sp.advance(ms(250));
    let ill_id = sp
        .view_of(rp)
        .units()
        .find(|u| u.team == Team::Radiant && u.is_illusion)
        .expect("Manta illusion")
        .id;
    let ill = sp.unit_handle(rp, ill_id);
    sp.unit(ill).at(HOME + Vec2::from_ints(-2500, 0));
    sp.advance(ms(50));
    let start = sp.view(rp).pos;
    sp.hero(rp)
        .cast_on(Ab::POOF, HOME + Vec2::from_ints(-2450, 0))
        .until_cast();
    sp.wait_for_channel_end(rp, secs(2.5));
    assert!(
        sp.view(rp).pos.within(start, Fixed::from_int(300)),
        "stolen Poof never jumps to Rubick's own illusion"
    );
    let foe_hp0 = sp.view(foe).hp;
    sp.hero(rp).refresh_hero(true, true);
    sp.hero(rp).cast_on(Ab::POOF, rp).until_cast();
    sp.wait_for_channel_end(rp, secs(2.5));
    assert!(sp.view(foe).hp < foe_hp0, "self-Poof burns beside Rubick");

    // 2. Scepter companions + Shrapnel charges across Scepter slide/eviction/re-steal/refresh!
    let (mut sc, [rc, ember, kunkka, sniper, lion]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::SPELL_STEAL, 3)
                .scepter()
                .item("item_heart")
                .item("item_heart"),
            SeatSpec::dire(HeroId::EMBER_SPIRIT)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(10)
                .learn(Ab::FIRE_REMNANT, 1),
            SeatSpec::dire(HeroId::KUNKKA)
                .at(HOME + Vec2::from_ints(500, 150))
                .level(10)
                .learn(Ab::X_MARKS_THE_SPOT, 1),
            SeatSpec::dire(HeroId::SNIPER)
                .at(HOME + Vec2::from_ints(500, -150))
                .level(10)
                .learn(Ab::SHRAPNEL, 4),
            SeatSpec::dire(HeroId::LION)
                .at(HOME + Vec2::from_ints(500, 300))
                .level(10)
                .learn(Ab::EARTH_SPIKE, 4)
                .learn(Ab::FINGER_OF_DEATH, 3),
        ])
        .build();
    for seat in [rc, ember, kunkka, sniper, lion] {
        sc.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }
    sc.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, HOME + Vec2::from_ints(800, 0))
        .until_cast();
    steal_from(&mut sc, rc, ember, Ab::FIRE_REMNANT);
    sc.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, HOME + Vec2::from_ints(800, 300))
        .until_cast();
    steal_from(&mut sc, rc, lion, Ab::EARTH_SPIKE);
    assert_eq!(sc.view(rc).abilities[3].id, Ab::EARTH_SPIKE);
    assert_eq!(sc.view(rc).abilities[4].id, Ab::FIRE_REMNANT);
    assert_eq!(sc.view(rc).abilities[7].id, Ab::ACTIVATE_FIRE_REMNANT);

    sc.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, kunkka)
        .until_cast();
    steal_from(&mut sc, rc, kunkka, Ab::X_MARKS_THE_SPOT);
    sc.hero(lion)
        .refresh_hero(true, true)
        .cast_on(Ab::EARTH_SPIKE, HOME + Vec2::from_ints(800, 300))
        .until_cast();
    steal_from(&mut sc, rc, lion, Ab::EARTH_SPIKE);
    assert_eq!(sc.view(rc).abilities[4].id, Ab::X_MARKS_THE_SPOT);
    sc.hero(rc).cast_on(Ab::X_MARKS_THE_SPOT, rc).until_cast();
    sc.advance(ms(150));
    assert_eq!(
        sc.view(rc).abilities[4].id,
        Ab::KUNKKA_RETURN,
        "active X Marks in slot 4 shows Kunkka Return"
    );

    sc.hero(sniper)
        .cast_on(Ab::SHRAPNEL, HOME + Vec2::from_ints(800, -150))
        .until_cast();
    steal_from(&mut sc, rc, sniper, Ab::SHRAPNEL);
    assert_eq!(sc.view(rc).ability(Ab::SHRAPNEL).charges, 3);
    sc.hero(rc)
        .cast_on(Ab::SHRAPNEL, HOME + Vec2::from_ints(0, 400))
        .until_cast();
    assert_eq!(sc.view(rc).ability(Ab::SHRAPNEL).charges, 2);
    steal_from(&mut sc, rc, lion, Ab::EARTH_SPIKE);
    assert_eq!(sc.view(rc).ability(Ab::SHRAPNEL).charges, 2);
    sc.hero(lion)
        .refresh_hero(true, true)
        .cast_on(Ab::FINGER_OF_DEATH, rc)
        .until_cast();
    steal_from(&mut sc, rc, lion, Ab::FINGER_OF_DEATH);
    steal_from(&mut sc, rc, ember, Ab::FIRE_REMNANT);
    assert!(sc.view(rc).try_ability(Ab::SHRAPNEL).is_none());
    steal_from(&mut sc, rc, sniper, Ab::SHRAPNEL);
    assert_eq!(
        sc.view(rc).ability(Ab::SHRAPNEL).charges,
        2,
        "re-stealing evicted Shrapnel preserves spent charge debt"
    );
    sc.hero(rc).refresh();
    sc.advance(ms(100));
    assert_eq!(
        sc.view(rc).ability(Ab::SHRAPNEL).charges,
        3,
        "Refresh restores stolen Shrapnel charges to 3"
    );
}

#[test]
fn spell_steal_draft_layout_duplicate_refusal_queued_click_and_monkey_king_no_extras() {
    let (mut sd, [thief, donor, mk]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::BATTLE_HUNGER, Ab::BERSERKERS_CALL, Ab::FADE_BOLT],
                Ab::SPELL_STEAL,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
            DraftedKit::from_picks(
                SlotId(2),
                [Ab::BOUNDLESS_STRIKE, Ab::TREE_DANCE, Ab::JINGU_MASTERY],
                Ab::WUKONGS_COMMAND,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME)
                .level(18)
                .learn(Ab::BATTLE_HUNGER, 4)
                .learn(Ab::BERSERKERS_CALL, 4)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::dire(HeroId::LION)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(18)
                .learn(Ab::EARTH_SPIKE, 3),
            SeatSpec::dire(HeroId::MONKEY_KING)
                .at(HOME + Vec2::from_ints(500, 200))
                .level(18)
                .learn(Ab::WUKONGS_COMMAND, 3),
        ])
        .build();
    for seat in [thief, donor, mk] {
        sd.hero(seat).control(seat, ControlKind::Disarm, secs(30.0));
    }

    // Donor casts Earth Spike -> thief steals Earth Spike at slot 3!
    sd.hero(donor).cast_on(Ab::EARTH_SPIKE, thief).until_cast();
    sd.wait_until(secs(1.5), "Earth Spike stuns thief", |s| {
        s.view(thief).is_stunned()
    });
    sd.wait_until(secs(3.5), "Earth Spike stun ends", |s| {
        !s.view(thief).is_stunned()
    });
    steal_from(&mut sd, thief, donor, Ab::EARTH_SPIKE);
    assert_eq!(sd.view(thief).abilities[3].id, Ab::EARTH_SPIKE);
    assert_eq!(sd.view(thief).abilities[3].level, Some(3));
    assert_eq!(sd.view(thief).abilities[5].id, Ab::SPELL_STEAL);

    // Stealing Wukong's Command in AD does NOT inject permanent Mischief / Untransform extras!
    sd.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, HOME + Vec2::from_ints(500, 200))
        .until_cast();
    steal_from(&mut sd, thief, mk, Ab::WUKONGS_COMMAND);
    assert!(sd.view(thief).try_ability(Ab::MISCHIEF).is_none());
    assert!(sd.view(thief).try_ability(Ab::UNTRANSFORM).is_none());

    // Replacing a stolen spell while a queued click on slot 3 is pending refuses the stale click!
    sd.hero(thief).move_to(HOME + Vec2::from_ints(0, 150));
    sd.hero(thief).order_queued(Order::Cast {
        slot: AbilitySlot(3),
        target: Target::Pos(HOME + Vec2::from_ints(0, 400)),
    });
    assert!(!sd.view(thief).queue.is_empty());
    sd.hero(thief).refresh_hero(true, true);
    sd.hero(thief).cast_on(Ab::SPELL_STEAL, donor).until_cast();
    sd.wait_until(secs(2.0), "replacement arrives", |s| {
        s.view(thief).try_ability(Ab::EARTH_SPIKE).is_some()
    });
    assert_eq!(
        sd.view(thief).ability_cooldown_remaining(Ab::EARTH_SPIKE),
        ms(0),
        "replacement spell was not accidentally cast by stale queued click"
    );

    // Stealing a spell the thief ALREADY holds natively refuses before paying mana/CD!
    let (mut sr2, [r1, r2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(HOME)
                .level(18)
                .learn(Ab::FADE_BOLT, 4)
                .learn(Ab::SPELL_STEAL, 3),
            SeatSpec::dire(HeroId::RUBICK)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(18)
                .learn(Ab::FADE_BOLT, 4),
        ])
        .build();
    sr2.hero(r2).cast_on(Ab::FADE_BOLT, r1).until_cast();
    let mp0 = sr2.view(r1).mana;
    sr2.hero(r1).cast_on(Ab::SPELL_STEAL, r2);
    sr2.advance(secs(1.0));
    assert_eq!(
        sr2.view(r1).ability_cooldown_remaining(Ab::SPELL_STEAL),
        ms(0)
    );
    assert!(sr2.view(r1).mana >= mp0);
}

#[test]
fn rubick_steals_rot_toggle_and_curiosity_grants_permanent_stack_on_same_tick_kill() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Rubick Spell Steal steals Pudge Rot toggle; Curiosity grants permanent stack on same-tick cast+kill.
    {
        let (mut s, [rubick, pudge]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::RUBICK)
                    .at(ARENA)
                    .level(6)
                    .learn(Ab::SPELL_STEAL, 1),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(arena_east(450))
                    .learn(Ab::ROT, 1),
            ])
            .build();
        s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, pudge).until_cast();
        s.wait_until(secs(1.5), "Rubick steals Rot", |s| {
            s.view(rubick).try_ability(Ab::ROT).is_some()
        });
    }
    {
        let (mut s, [rubick, slardar]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::RUBICK)
                    .at(ARENA)
                    .level(6)
                    .learn(Ab::FADE_BOLT, 4),
                SeatSpec::dire(HeroId::SLARDAR)
                    .at(arena_east(350))
                    .learn(Ab::GUARDIAN_SPRINT, 1),
            ])
            .build();
        s.hero(rubick)
            .control(rubick, ControlKind::Disarm, secs(30.0));
        s.hero(slardar).set_pools(1, 100);
        s.advance(ms(100));
        let stacks0 = s.view(rubick).effect_stacks(Ef::CURIOSITY).unwrap_or(0);
        s.hero(rubick).cast_on(Ab::FADE_BOLT, slardar);
        // Fade Bolt has 0.1s cast point; Guardian Sprint is instant. Cast Sprint during windup so both resolve together.
        s.advance(ms(65));
        s.hero(slardar).cast(Ab::GUARDIAN_SPRINT);
        s.wait_until(secs(0.6), "Fade Bolt kills Slardar", |s| {
            s.player(slardar).respawn_left > 0
        });
        s.advance(secs(21.0));
        let stacks1 = s.view(rubick).effect_stacks(Ef::CURIOSITY).unwrap_or(0);
        assert!(
            stacks1 > stacks0,
            "same-tick cast+kill leaves permanent Curiosity stack ({stacks0}->{stacks1})"
        );
    }
}

#[test]
fn rubick_telekinesis_still_lands_and_stuns_when_shortened_by_status_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [rubick, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(ARENA_WEST)
                .learn(AbilityId::TELEKINESIS, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 300))
                .item("item_sange_and_yasha"),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 380)),
        ])
        .build();
    s.hero(axe).hold();
    s.hero(pudge).hold();
    let axe_start = s.view(axe).pos;
    s.hero(rubick)
        .cast_on(AbilityId::TELEKINESIS, axe)
        .until_effect(axe, EffectId::TELEKINESIS);
    s.wait_until(secs(0.5), "Telekinesis Land ready on bar", |s| {
        s.view(rubick)
            .try_ability(AbilityId::TELEKINESIS_LAND)
            .is_some()
    });
    s.hero(rubick)
        .cast_on(AbilityId::TELEKINESIS_LAND, east(axe_start, 120));
    s.wait_for_effect(pudge, EffectId::TELEKINESIS_STUN, secs(3.0));
    assert_ne!(s.view(axe).pos, axe_start);
}

#[test]
fn rubick_spell_steal_can_steal_toggle_abilities_such_as_pulse_nova() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [rubick, leshrac]) =
        TestServer::arena_duel_at(HeroId::RUBICK, HeroId::LESHRAC, 300);
    s.hero(rubick).learn(AbilityId::SPELL_STEAL, 1);
    s.hero(leshrac)
        .level(6)
        .learn(AbilityId::PULSE_NOVA, 1)
        .cast(AbilityId::PULSE_NOVA)
        .until_effect(leshrac, EffectId::LESHRAC_PULSE_NOVA);
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, leshrac);
    s.wait_until(secs(1.0), "Rubick steals Pulse Nova", |s| {
        s.view(rubick).try_ability(AbilityId::PULSE_NOVA).is_some()
    });
}

#[test]
fn rubick_l25_stolen_spell_amp_applies_to_stolen_shadowraze() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let run = |with_l25: bool| -> i32 {
        let (mut s, [rubick, sf]) =
            TestServer::arena_duel_at(HeroId::RUBICK, HeroId::SHADOW_FIEND, 200);
        s.hero(rubick).level(25).learn(AbilityId::SPELL_STEAL, 3);
        if with_l25 {
            s.hero(rubick).talent("special_bonus_unique_rubick_5");
        }
        s.hero(sf)
            .learn(AbilityId::RAZE_NEAR, 4)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast();
        s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, sf);
        s.wait_until(secs(1.0), "Rubick steals Shadowraze", |s| {
            s.view(rubick).try_ability(AbilityId::RAZE_NEAR).is_some()
        });
        s.hero(rubick).face_toward(sf);
        let mark = s.checkpoint();
        s.hero(rubick).cast(AbilityId::RAZE_NEAR).until_hit();
        s.events_for(sf)
            .since(mark)
            .damaged(sf)
            .by(Inflictor::Ability(AbilityId::RAZE_NEAR))
            .total()
    };
    let base = run(false);
    let boosted = run(true);
    assert!(base > 0);
    assert!(
        (boosted - base * 130 / 100).abs() <= 5,
        "base={base}, boosted={boosted}"
    );
}

#[test]
fn rubick_spell_steal_uses_150ms_cast_point_for_non_normal_when_stolen_spells() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [rubick, sf]) =
        TestServer::arena_duel_at(HeroId::RUBICK, HeroId::SHADOW_FIEND, 200);
    s.hero(rubick).learn(AbilityId::SPELL_STEAL, 1);
    s.hero(sf)
        .learn(AbilityId::RAZE_NEAR, 1)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast();
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, sf);
    s.wait_until(secs(1.0), "Rubick steals Shadowraze", |s| {
        s.view(rubick).try_ability(AbilityId::RAZE_NEAR).is_some()
    });
    s.hero(rubick).face_toward(sf);
    let mark = s.checkpoint();
    let t0 = s.game_time();
    s.hero(rubick).cast(AbilityId::RAZE_NEAR).until_hit();
    let hit = s
        .events_for(sf)
        .since(mark)
        .damaged(sf)
        .by(Inflictor::Ability(AbilityId::RAZE_NEAR))
        .first_time()
        .expect("stolen raze hit");
    let elapsed = hit.saturating_sub(t0);
    assert!(
        (ms(120)..=ms(220)).contains(&elapsed),
        "expected ~150ms stolen cast point, got {elapsed:?}"
    );
}

#[test]
fn rubick_stolen_celestial_hammer_exposes_usable_converge_companion() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [rubick, db]) = TestServer::arena_duel_at(HeroId::RUBICK, HeroId::DAWNBREAKER, 400);
    s.hero(rubick).learn(AbilityId::SPELL_STEAL, 1);
    s.hero(db)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 900))
        .until_cast();
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, db);
    s.wait_until(secs(1.0), "Rubick steals Celestial Hammer", |s| {
        s.view(rubick)
            .try_ability(AbilityId::CELESTIAL_HAMMER)
            .is_some()
    });
    s.hero(rubick)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 700))
        .until_cast();
    s.advance(ms(100));
    assert_eq!(s.view(rubick).abilities[3].id, AbilityId::CONVERGE);
}

#[test]
fn rubick_stolen_spell_amp_talent_amplifies_stolen_lucent_beam() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let measure = |with_talent: bool| -> i32 {
        let (mut s, [rub, luna]) = TestServer::arena_duel_at(HeroId::RUBICK, HeroId::LUNA, 400);
        s.hero(rub).level(25).skills(&[(AbilityId::SPELL_STEAL, 3)]);
        if with_talent {
            s.hero(rub).talent(TalentSlot(6));
        }
        s.hero(luna)
            .level(18)
            .skills(&[(AbilityId::LUCENT_BEAM, 4)])
            .root_self(secs(15.0))
            .disarm_self(secs(15.0));
        s.hero(luna)
            .cast_on(AbilityId::LUCENT_BEAM, rub)
            .until_cast();
        s.advance(secs(1.2));
        s.hero(rub)
            .cast_on(AbilityId::SPELL_STEAL, luna)
            .until_cast();
        s.wait_until(secs(1.5), "Rubick steals Lucent Beam", |s| {
            s.view(rub).try_ability(AbilityId::LUCENT_BEAM).is_some()
        });
        s.hero(luna).refresh();
        let mark = s.checkpoint();
        s.hero(rub)
            .cast_on(AbilityId::LUCENT_BEAM, luna)
            .until_cast();
        s.advance(secs(0.8));
        s.ability_damage_since(rub, mark, AbilityId::LUCENT_BEAM, luna)
    };
    let without = measure(false);
    let with = measure(true);
    assert!(without > 150);
    assert!(
        (with - without * 130 / 100).abs() <= 5,
        "without={without}, with={with}"
    );
}
