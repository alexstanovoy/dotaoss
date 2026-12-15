//! Rubick (`npc_dota_hero_rubick`) Dota 7.42a behavioral E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, HeroId, ItemId, Order, RejectReason, StatusFlags,
    TalentSlot, Target,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::{
    HOME, arena, dmg_by, draft_arena, fx, home_at, home_dx, passive_arena, pt,
};

fn rub() -> Seat {
    Seat::rad(HeroId::RUBICK).at(HOME)
}

fn foe_seat(hero: HeroId, dx: i32, dy: i32) -> Seat {
    Seat::dire(hero).at(home_at(dx, dy))
}

fn wait_ready(s: &mut TestServer, seat: SeatHandle, ab: Ab) {
    s.wait_until(6.s(), "ability ready", |s| {
        s.view(seat).ability_cooldown_remaining(ab) == 0.ms()
    });
}

fn steal_from(s: &mut TestServer, rubick: SeatHandle, donor: SeatHandle, expected: Ab) {
    wait_ready(s, rubick, Ab::SPELL_STEAL);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, donor).until_cast();
    s.wait_until(2.5.s(), "stolen spell arrives in slot 3", |s| {
        s.view(rubick).abilities[3].id == expected
    });
}

fn wait_telekinesis_end(s: &mut TestServer, rubick: SeatHandle, target: SeatHandle) {
    s.wait_until(2.5.s(), "Telekinesis ends", |s| {
        !s.view(target).has_effect(Ef::TELEKINESIS)
            && s.view(rubick).abilities[0].id == Ab::TELEKINESIS
    });
}

#[test]
fn rubick_layout_stats_telekinesis_enemy_ally_self_land_clamp_and_rank_reach() {
    let (mut s, [rubick, ally, foe, near]) = passive_arena([
        rub().level(18).skills(&[
            (Ab::TELEKINESIS, 1),
            (Ab::FADE_BOLT, 4),
            (Ab::SPELL_STEAL, 3),
        ]),
        Seat::rad(HeroId::AXE).at(home_dx(300)).level(10),
        foe_seat(HeroId::PUDGE, 500, 0).level(15),
        foe_seat(HeroId::AXE, 700, 0).level(15),
    ]);
    assert_eq!(s.view(rubick).move_speed, fx(290));
    assert_eq!(
        s.view(rubick).ability_bar(),
        vec![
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

    // Telekinesis L4 (625) + Arcane Supremacy L4 (+200) = 825u without walking.
    s.hero(foe).at(home_dx(800)).stop();
    s.advance(50.ms());
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, foe)
        .until_effect(foe, Ef::TELEKINESIS);
    assert_eq!(s.view(rubick).pos, HOME);
    wait_telekinesis_end(&mut s, rubick, foe);
    s.hero(foe).at(home_dx(500)).stop();
    s.hero(rubick).refresh_hero(true, true);

    // Without Shard, Telekinesis refuses allies.
    s.hero(rubick)
        .try_cast_on(Ab::TELEKINESIS, ally)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Enemy Telekinesis shows TELEKINESIS_LAND in slot 0 and clamps throw to max_land_distance (375).
    let origin = s.view(foe).pos;
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, foe)
        .until_effect(foe, Ef::TELEKINESIS);
    s.wait_until(0.3.s(), "TELEKINESIS_LAND", |s| {
        s.view(rubick).abilities[0].id == Ab::TELEKINESIS_LAND
    });
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS_LAND, origin + pt(0, 2000))
        .until_cast();
    wait_telekinesis_end(&mut s, rubick, foe);
    assert_eq!(s.view(foe).pos, origin + pt(0, 375));
    s.expect_no_effect(foe, Ef::TELEKINESIS_STUN);

    // Landing near another enemy stuns nearby enemy (not thrown foe).
    s.hero(foe).at(home_dx(500)).stop();
    s.hero(near).at(home_dx(650)).stop();
    s.hero(rubick)
        .refresh_hero(true, true)
        .cast_on(Ab::TELEKINESIS, foe)
        .until_effect(foe, Ef::TELEKINESIS);
    wait_telekinesis_end(&mut s, rubick, foe);
    s.expect_effect(near, Ef::TELEKINESIS_STUN);
    s.expect_no_effect(foe, Ef::TELEKINESIS_STUN);

    // Shard lifts ally 0.5s (stuns nearby enemy, not ally); self-cast shows TELEKINESIS_LAND_SELF.
    s.hero(rubick).shard().refresh_hero(true, true);
    s.hero(ally).at(home_dx(300)).stop();
    s.hero(foe).at(home_at(300, 100)).stop();
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, ally)
        .until_effect(ally, Ef::TELEKINESIS);
    wait_telekinesis_end(&mut s, rubick, ally);
    s.expect_effect(foe, Ef::TELEKINESIS_STUN);
    s.expect_no_effect(ally, Ef::TELEKINESIS_STUN);

    s.hero(rubick).refresh_hero(true, true);
    let self_aim = s.view(rubick).pos + pt(0, 200);
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, rubick)
        .until_effect(rubick, Ef::TELEKINESIS);
    s.wait_until(0.3.s(), "TELEKINESIS_LAND_SELF", |s| {
        s.view(rubick).abilities[0].id == Ab::TELEKINESIS_LAND_SELF
    });
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS_LAND_SELF, self_aim)
        .until_cast();
    wait_telekinesis_end(&mut s, rubick, rubick);
    assert!(s.view(rubick).pos.within(self_aim, fx(20)));
}

#[test]
fn fade_bolt_jump_decay_and_arcane_supremacy_spell_amp() {
    let (mut s, [rubick, p1, p2]) = passive_arena([
        rub()
            .level(18)
            .skills(&[(Ab::FADE_BOLT, 4), (Ab::ARCANE_SUPREMACY, 4)]),
        foe_seat(HeroId::PUDGE, 700, 0).level(15),
        foe_seat(HeroId::PUDGE, 1000, 0).level(15),
    ]);
    let log = s.measure(p1, |s| {
        s.hero(rubick).cast_on(Ab::FADE_BOLT, p1).until_cast();
        s.advance(1.s());
    });
    let (d1, d2) = (
        log.damaged(p1).by(Ab::FADE_BOLT).total(),
        log.damaged(p2).by(Ab::FADE_BOLT).total(),
    );
    // First jump loses 6% of 325. Apply 21% spell amp and each target's resistance.
    let hit = |raw: i64, foe| {
        ((raw * 121 * i64::from(10000 - s.view(foe).magic_resist_bp()) + 999999) / 1_000_000) as i32
    };
    assert_eq!((d1, d2), (hit(325, p1), hit(325 * 94 / 100, p2)));
    s.expect_effect(p1, Ef::FADE_BOLT_DEBUFF);
    s.expect_effect(p2, Ef::FADE_BOLT_DEBUFF);

    let (mut s_no, [r_no, p_no]) = arena([
        rub().level(18).learn(Ab::FADE_BOLT, 4),
        foe_seat(HeroId::PUDGE, 500, 0).level(15),
    ]);
    let d_no = dmg_by(&mut s_no, p_no, p_no, Ab::FADE_BOLT, |s| {
        s.hero(r_no).cast_on(Ab::FADE_BOLT, p_no).until_cast();
        s.advance(300.ms());
    });
    assert!(d1 > d_no * 115 / 100);
}

#[test]
fn curiosity_enemy_cast_stacks_and_l25_talent() {
    let (mut s, [rubick, axe]) = passive_arena([
        rub().level(18),
        foe_seat(HeroId::AXE, 400, 0)
            .level(6)
            .learn(Ab::BERSERKERS_CALL, 1),
    ]);
    let base_dmg = s.view(rubick).attack_damage;
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.advance(500.ms());
    assert_eq!(s.view(rubick).attack_damage, base_dmg + 2);
    s.advance(20.5.s());
    assert_eq!(s.view(rubick).attack_damage, base_dmg);

    s.hero(rubick)
        .level(25)
        .talent("special_bonus_unique_rubick_curiosity_factor");
    s.advance(50.ms());
    assert!(s.view(rubick).attack_damage > base_dmg + 9);
}

#[test]
fn curiosity_permanent_stack_within_3s_grace_reset_and_after_grace() {
    let (mut s, [rubick, axe, killer]) = passive_arena([
        rub().level(18).learn(Ab::FADE_BOLT, 1),
        foe_seat(HeroId::AXE, 400, 0)
            .level(1)
            .learn(Ab::BERSERKERS_CALL, 1),
        Seat::rad(HeroId::SVEN)
            .at(home_dx(450))
            .level(10)
            .item(ItemId::DAGON),
    ]);
    let dmg0 = s.view(rubick).attack_damage;
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    s.advance(300.ms());
    assert_eq!(s.view(rubick).attack_damage, dmg0 + 2);
    s.hero(rubick).cast_on(Ab::FADE_BOLT, axe).until_cast();
    s.advance(1.5.s());
    s.hero(axe).suicide();
    s.advance(200.ms());
    assert_eq!(s.view(rubick).attack_damage, dmg0 + 1);

    s.hero(rubick).reset_hero();
    s.advance(100.ms());
    s.hero(rubick).at(HOME).level(18).disarm_self(30.s());
    s.advance(100.ms());
    assert_eq!(s.view(rubick).attack_damage, dmg0);

    // Watched enemy dying AFTER 3s grace period leaves no permanent stack.
    s.hero(axe).respawn().at(home_dx(400));
    s.hero(rubick)
        .at(HOME)
        .learn(Ab::FADE_BOLT, 1)
        .refresh_hero(true, true);
    s.hero(axe)
        .refresh_hero(true, true)
        .cast(Ab::BERSERKERS_CALL)
        .until_cast();
    s.advance(300.ms());
    s.hero(rubick).cast_on(Ab::FADE_BOLT, axe).until_cast();
    s.advance(4.s());
    s.hero(axe).set_pools(10, 100);
    s.hero(killer).use_item_on(ItemId::DAGON, axe).until_cast();
    s.wait_until(1.s(), "ally kills Axe", |s| !s.is_alive(axe));
    s.advance(100.ms());
    assert_eq!(s.view(rubick).attack_damage, dmg0);
}

#[test]
fn spell_steal_orb_jaunt_scepter_slots_replacement_flight_death_and_expiry() {
    let (mut s, [rubick, puck, sf]) = passive_arena([
        rub().level(18).skills(&[
            (Ab::TELEKINESIS, 4),
            (Ab::FADE_BOLT, 4),
            (Ab::ARCANE_SUPREMACY, 4),
            (Ab::SPELL_STEAL, 3),
        ]),
        foe_seat(HeroId::PUCK, 600, 0)
            .level(18)
            .learn(Ab::ILLUSORY_ORB, 3),
        foe_seat(HeroId::SHADOW_FIEND, 700, 0)
            .level(18)
            .learn(Ab::RAZE_NEAR, 3),
    ]);

    // 1. Stealing from a hero who cast nothing refuses cleanly (no cooldown spent).
    s.hero(rubick)
        .try_cast_on(Ab::SPELL_STEAL, sf)
        .allow_rejected();
    s.advance(1.s());
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).ability_cooldown_remaining(Ab::SPELL_STEAL),
        ),
        (Ab::EMPTY, 0.ms())
    );

    // 2. Steal L3 Orb -> freezes rank 3 even if Puck levels up mid-flight; Jaunt at slot 7; +4 Curiosity.
    let dmg_before = s.view(rubick).attack_damage;
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, home_dx(1600))
        .until_cast();
    s.advance(150.ms());
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, puck).until_cast();
    s.hero(puck).learn(Ab::ILLUSORY_ORB, 1);
    s.wait_until(2.s(), "stolen Orb arrives", |s| {
        s.view(rubick).try_ability(Ab::ILLUSORY_ORB).is_some()
    });
    let rv = s.view(rubick);
    assert_eq!(
        (
            rv.abilities[3].id,
            rv.abilities[3].level,
            rv.abilities[4].id,
            rv.abilities[5].id,
            rv.abilities[7].id,
            rv.attack_damage,
        ),
        (
            Ab::ILLUSORY_ORB,
            Some(3),
            Ab::EMPTY,
            Ab::SPELL_STEAL,
            Ab::ETHEREAL_JAUNT,
            dmg_before + 4,
        )
    );

    // 3. Stolen Orb in flight swaps Jaunt into slot 3; Jaunt teleports & restores; R3 cuts CD 30%.
    let start = s.view(rubick).pos;
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, start + pt(0, 1500))
        .until_cast();
    s.advance(300.ms());
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[7].id
        ),
        (Ab::ETHEREAL_JAUNT, Ab::ILLUSORY_ORB)
    );
    let orb_cd = s.view(rubick).ability_cooldown_remaining(Ab::ILLUSORY_ORB);
    assert!(orb_cd <= 7.5.s() && orb_cd >= 6.s());
    s.hero(rubick).cast(Ab::ETHEREAL_JAUNT).until_cast();
    s.advance(100.ms());
    assert!(s.view(rubick).pos.y > start.y + fx(100));
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[7].id
        ),
        (Ab::ILLUSORY_ORB, Ab::ETHEREAL_JAUNT)
    );

    // 4. Replacing Orb mid-flight lets Orb finish and hit SF while clearing Jaunt.
    s.hero(rubick).at(HOME).refresh_hero(true, true);
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    let (sf_hp0, sf_pos) = (s.view(sf).hp, s.view(sf).pos);
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, sf_pos)
        .until_cast();
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[4].id
        ),
        (Ab::RAZE_NEAR, Ab::EMPTY)
    );
    assert!(
        s.view(rubick).try_ability(Ab::RAZE_MID).is_none()
            && s.view(rubick).try_ability(Ab::ETHEREAL_JAUNT).is_none()
    );
    s.wait_until(2.5.s(), "replaced Orb hits SF", |s| s.view(sf).hp < sf_hp0);

    // 5. Scepter keeps previous spell (Raze Near) in slot 4 through Orb/Jaunt swap; death clears all.
    s.hero(rubick).scepter();
    s.hero(puck)
        .refresh_hero(true, true)
        .cast_on(Ab::ILLUSORY_ORB, home_dx(1600))
        .until_cast();
    steal_from(&mut s, rubick, puck, Ab::ILLUSORY_ORB);
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[4].id
        ),
        (Ab::ILLUSORY_ORB, Ab::RAZE_NEAR)
    );
    s.hero(rubick)
        .refresh_hero(true, true)
        .cast_on(Ab::ILLUSORY_ORB, home_at(0, 1500))
        .until_cast();
    s.advance(250.ms());
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[4].id,
            s.view(rubick).abilities[7].id,
        ),
        (Ab::ETHEREAL_JAUNT, Ab::RAZE_NEAR, Ab::ILLUSORY_ORB)
    );
    s.hero(rubick).suicide();
    s.advance(100.ms());
    s.hero(rubick).respawn();
    s.advance(50.ms());
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[4].id
        ),
        (Ab::EMPTY, Ab::EMPTY)
    );
}

#[test]
fn spell_steal_cooldown_memory_and_talents_mana_and_amp() {
    let (mut s, [rubick, puck, sf]) = passive_arena([
        rub().level(25).skills(&[
            (Ab::FADE_BOLT, 4),
            (Ab::ARCANE_SUPREMACY, 4),
            (Ab::SPELL_STEAL, 3),
        ]),
        foe_seat(HeroId::PUCK, 600, 0)
            .level(18)
            .skills(&[(Ab::ILLUSORY_ORB, 3), (Ab::DREAM_COIL, 3)]),
        foe_seat(HeroId::SHADOW_FIEND, 700, 0)
            .level(18)
            .learn(Ab::RAZE_NEAR, 3),
    ]);

    // 1. Re-stealing a let-go spell restores its running cooldown.
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, home_dx(900))
        .until_cast();
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    steal_from(&mut s, rubick, puck, Ab::DREAM_COIL);
    s.hero(rubick)
        .cast_on(Ab::DREAM_COIL, home_at(0, 600))
        .until_cast();
    let cd_after_cast = s.view(rubick).ability_cooldown_remaining(Ab::DREAM_COIL);
    assert!(cd_after_cast > 30.s());
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    s.advance(1.5.s());
    steal_from(&mut s, rubick, puck, Ab::DREAM_COIL);
    let cd_restored = s.view(rubick).ability_cooldown_remaining(Ab::DREAM_COIL);
    assert!(cd_restored > 15.s() && cd_restored < cd_after_cast);

    // 2. With Scepter, re-stealing Orb from slot 4 back to slot 3 keeps its running cooldown.
    s.hero(rubick).scepter().refresh_hero(true, true);
    s.hero(puck)
        .refresh_hero(true, true)
        .cast_on(Ab::ILLUSORY_ORB, home_dx(1600))
        .until_cast();
    steal_from(&mut s, rubick, puck, Ab::ILLUSORY_ORB);
    wait_ready(&mut s, rubick, Ab::SPELL_STEAL);
    s.hero(rubick)
        .cast_on(Ab::ILLUSORY_ORB, home_at(0, 1200))
        .until_cast();
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[4].id
        ),
        (Ab::RAZE_NEAR, Ab::ETHEREAL_JAUNT)
    );
    wait_ready(&mut s, rubick, Ab::SPELL_STEAL);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, puck).until_cast();
    s.advance(1.s());
    assert!(s.view(rubick).ability_cooldown_remaining(Ab::ILLUSORY_ORB) > 0.5.s());

    // 3. L15R (-40% stolen mana) & L25L (+30% stolen spell amp) affect stolen spells ONLY.
    let measure_pair = |s: &mut TestServer| -> (i32, i32) {
        s.hero(puck).set_pools(100, 100);
        let puck_pos = s.view(puck).pos;
        let orb = s
            .measure(puck, |s| {
                let m = s.checkpoint();
                s.hero(rubick)
                    .cast_on(Ab::ILLUSORY_ORB, puck_pos)
                    .until_cast();
                s.wait_until(2.s(), "stolen Orb hits Puck", |s| {
                    s.events_for(puck)
                        .since(m)
                        .damaged(puck)
                        .by(Ab::ILLUSORY_ORB)
                        .any()
                });
            })
            .damaged(puck)
            .by(Ab::ILLUSORY_ORB)
            .amounts()
            .into_iter()
            .max()
            .expect("Orb impact");
        s.hero(puck).set_pools(100, 100);
        let fb = dmg_by(s, puck, puck, Ab::FADE_BOLT, |s| {
            s.hero(rubick).cast_on(Ab::FADE_BOLT, puck).until_cast();
            s.advance(200.ms());
        });
        (orb, fb)
    };
    s.hero(rubick).refresh_hero(true, true);
    let fade_cost0 = s.view(rubick).ability(Ab::FADE_BOLT).mana_cost.unwrap();
    let orb_cost0 = s.view(rubick).ability(Ab::ILLUSORY_ORB).mana_cost.unwrap();
    let (orb_dmg0, fb_dmg0) = measure_pair(&mut s);

    s.advance(3.s());
    s.hero(rubick)
        .talent("special_bonus_unique_rubick_6")
        .talent("special_bonus_unique_rubick_5")
        .refresh_hero(true, true);
    s.advance(50.ms());
    assert_eq!(
        (
            s.view(rubick).ability(Ab::ILLUSORY_ORB).mana_cost,
            s.view(rubick).ability(Ab::FADE_BOLT).mana_cost,
        ),
        (Some(orb_cost0 - orb_cost0 * 40 / 100), Some(fade_cost0))
    );
    let (orb_dmg1, fb_dmg1) = measure_pair(&mut s);
    assert!(orb_dmg1 > orb_dmg0 * 118 / 100 && fb_dmg1 == fb_dmg0);
}

#[test]
fn spell_steal_toggles_item_preservation_and_timerless_modifier_cleanup() {
    let (mut s, [rubick, pudge]) = passive_arena([
        rub().level(18).learn(Ab::SPELL_STEAL, 3),
        foe_seat(HeroId::PUDGE, 500, 0)
            .level(10)
            .skills(&[(Ab::ROT, 2), (Ab::MEAT_HOOK, 1)])
            .item(ItemId::DAGON),
    ]);
    s.hero(pudge).root_self(20.s());
    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.hero(pudge)
        .use_item_on(ItemId::DAGON, rubick)
        .until_cast();
    steal_from(&mut s, rubick, pudge, Ab::ROT);
    s.hero(rubick).cast(Ab::ROT).until_effect(rubick, Ef::ROT);
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, home_at(500, 600))
        .until_cast();
    steal_from(&mut s, rubick, pudge, Ab::MEAT_HOOK);
    s.wait_effect_end(rubick, Ef::ROT);
}

#[test]
fn spell_steal_ignores_lotus_and_counterspell_and_refuses_duplicate_or_structural_spells() {
    let (mut s, [rubick, puck, am, invoker, meepo]) = passive_arena([
        rub()
            .level(18)
            .skills(&[(Ab::FADE_BOLT, 4), (Ab::SPELL_STEAL, 3)]),
        foe_seat(HeroId::PUCK, 600, 0)
            .level(18)
            .learn(Ab::ILLUSORY_ORB, 3)
            .item(ItemId::LOTUS_ORB),
        foe_seat(HeroId::ANTIMAGE, 600, 150)
            .level(18)
            .learn(Ab::COUNTERSPELL, 4)
            .shard(),
        foe_seat(HeroId::INVOKER, 600, -150)
            .level(25)
            .max_abilities(),
        foe_seat(HeroId::MEEPO, 600, 300)
            .level(10)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .shard(),
    ]);

    // 1. Lotus Orb does NOT reflect Spell Steal.
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, home_dx(1600))
        .until_cast();
    s.hero(puck)
        .use_item_on(ItemId::LOTUS_ORB, puck)
        .until_cast();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, puck).until_cast();
    steal_from(&mut s, rubick, puck, Ab::ILLUSORY_ORB);
    assert!(s.view(puck).try_ability(Ab::FADE_BOLT).is_none());

    // 2. Shard Counterspell does NOT reflect Spell Steal or create an illusion.
    s.hero(am)
        .cast(Ab::COUNTERSPELL)
        .until_effect(am, Ef::COUNTERSPELL);
    s.hero(rubick)
        .refresh_hero(true, true)
        .try_cast_on(Ab::SPELL_STEAL, am)
        .allow_rejected();
    s.advance(1.s());
    assert!(s.illusions_of(am).is_empty());

    // 3. Invoker Quas orb is never stolen; Invoked Sun Strike scales with donor Exort 7.
    s.hero(invoker).cast(Ab::QUAS).until_cast();
    s.hero(rubick)
        .refresh_hero(true, true)
        .try_cast_on(Ab::SPELL_STEAL, invoker)
        .allow_rejected();
    s.advance(1.s());
    assert!(s.view(rubick).try_ability(Ab::QUAS).is_none());
    for _ in 0..3 {
        s.hero(invoker).cast(Ab::EXORT).until_cast();
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, home_at(1600, 1600))
        .until_cast();
    steal_from(&mut s, rubick, invoker, Ab::SUN_STRIKE);
    s.wait_for_effect_end(rubick, Ef::FADE_BOLT_DEBUFF, 12.s());
    let solo_pos = home_at(1200, -900);
    s.hero(puck).at(solo_pos).stop().set_pools(100, 100);
    s.advance(50.ms());
    let ss_dmg = dmg_by(&mut s, puck, puck, Ab::SUN_STRIKE, |s| {
        let m = s.checkpoint();
        s.hero(rubick)
            .cast_on(Ab::SUN_STRIKE, solo_pos)
            .until_cast();
        s.wait_until(2.5.s(), "stolen Sun Strike lands", |s| {
            s.events_for(puck)
                .since(m)
                .damaged(puck)
                .by(Ab::SUN_STRIKE)
                .any()
        });
    });
    assert!(ss_dmg >= 415);

    // 4. Meepo Divided We Stand cannot be stolen.
    s.hero(rubick)
        .refresh_hero(true, true)
        .try_cast_on(Ab::SPELL_STEAL, meepo)
        .allow_rejected();
    s.advance(1.s());
    assert!(s.view(rubick).try_ability(Ab::DIVIDED_WE_STAND).is_none());
}

#[test]
fn spell_steal_poof_ignores_own_illusion_and_casts_on_self() {
    let (mut s, [rubick, meepo, foe]) = passive_arena([
        rub()
            .level(18)
            .learn(Ab::SPELL_STEAL, 3)
            .item(ItemId::MANTA),
        foe_seat(HeroId::MEEPO, 600, 0).level(10).learn(Ab::POOF, 2),
        foe_seat(HeroId::PUDGE, 150, 0).level(15),
    ]);
    s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    s.wait_for_channel_end(meepo, 2.5.s());
    steal_from(&mut s, rubick, meepo, Ab::POOF);
    let ill = s.spawn_manta_illusions(rubick)[0];
    s.unit(ill).at(home_dx(-2500));
    s.advance(50.ms());
    let start = s.view(rubick).pos;
    s.hero(rubick)
        .cast_on(Ab::POOF, home_dx(-2450))
        .until_cast();
    s.wait_for_channel_end(rubick, 2.5.s());
    assert!(s.view(rubick).pos.within(start, fx(300)));

    let foe_hp0 = s.view(foe).hp;
    s.hero(rubick)
        .refresh_hero(true, true)
        .cast_on(Ab::POOF, rubick)
        .until_cast();
    s.wait_for_channel_end(rubick, 2.5.s());
    assert!(s.view(foe).hp < foe_hp0);
}

#[test]
fn spell_steal_scepter_companions_and_shrapnel_charges() {
    let (mut s, [rubick, ember, kunkka, sniper, lion]) = passive_arena([
        rub()
            .level(18)
            .learn(Ab::SPELL_STEAL, 3)
            .scepter()
            .items([ItemId::HEART; 2]),
        foe_seat(HeroId::EMBER_SPIRIT, 500, 0)
            .level(10)
            .learn(Ab::FIRE_REMNANT, 1),
        foe_seat(HeroId::KUNKKA, 500, 150)
            .level(10)
            .learn(Ab::X_MARKS_THE_SPOT, 1),
        foe_seat(HeroId::SNIPER, 500, -150)
            .level(10)
            .learn(Ab::SHRAPNEL, 4),
        foe_seat(HeroId::LION, 500, 300)
            .level(10)
            .skills(&[(Ab::EARTH_SPIKE, 4), (Ab::FINGER_OF_DEATH, 3)]),
    ]);

    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, home_dx(800))
        .until_cast();
    steal_from(&mut s, rubick, ember, Ab::FIRE_REMNANT);
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, home_at(800, 300))
        .until_cast();
    steal_from(&mut s, rubick, lion, Ab::EARTH_SPIKE);
    assert_eq!(
        (
            s.view(rubick).abilities[3].id,
            s.view(rubick).abilities[4].id,
            s.view(rubick).abilities[7].id,
        ),
        (Ab::EARTH_SPIKE, Ab::FIRE_REMNANT, Ab::ACTIVATE_FIRE_REMNANT)
    );

    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, kunkka)
        .until_cast();
    steal_from(&mut s, rubick, kunkka, Ab::X_MARKS_THE_SPOT);
    s.hero(lion)
        .refresh_hero(true, true)
        .cast_on(Ab::EARTH_SPIKE, home_at(800, 300))
        .until_cast();
    steal_from(&mut s, rubick, lion, Ab::EARTH_SPIKE);
    assert_eq!(s.view(rubick).abilities[4].id, Ab::X_MARKS_THE_SPOT);
    s.hero(rubick)
        .cast_on(Ab::X_MARKS_THE_SPOT, rubick)
        .until_cast();
    s.advance(150.ms());
    assert_eq!(s.view(rubick).abilities[4].id, Ab::KUNKKA_RETURN);

    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, home_at(800, -150))
        .until_cast();
    steal_from(&mut s, rubick, sniper, Ab::SHRAPNEL);
    assert_eq!(s.view(rubick).ability_charges(Ab::SHRAPNEL), 3);
    s.hero(rubick)
        .cast_on(Ab::SHRAPNEL, home_at(0, 400))
        .until_cast();
    assert_eq!(s.view(rubick).ability_charges(Ab::SHRAPNEL), 2);
    steal_from(&mut s, rubick, lion, Ab::EARTH_SPIKE);
    assert_eq!(s.view(rubick).ability_charges(Ab::SHRAPNEL), 2);
    s.hero(lion)
        .refresh_hero(true, true)
        .cast_on(Ab::FINGER_OF_DEATH, rubick)
        .until_cast();
    steal_from(&mut s, rubick, lion, Ab::FINGER_OF_DEATH);
    steal_from(&mut s, rubick, ember, Ab::FIRE_REMNANT);
    assert!(s.view(rubick).try_ability(Ab::SHRAPNEL).is_none());
    steal_from(&mut s, rubick, sniper, Ab::SHRAPNEL);
    assert_eq!(s.view(rubick).ability_charges(Ab::SHRAPNEL), 2);
    s.hero(rubick).refresh();
    s.advance(100.ms());
    assert_eq!(s.view(rubick).ability_charges(Ab::SHRAPNEL), 3);
}

#[test]
fn spell_steal_draft_layout_queued_click_and_monkey_king_no_extras() {
    let (mut s, [thief, donor, mk]) = draft_arena(
        [
            (
                [Ab::BATTLE_HUNGER, Ab::BERSERKERS_CALL, Ab::FADE_BOLT],
                Ab::SPELL_STEAL,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
            (
                [Ab::BOUNDLESS_STRIKE, Ab::TREE_DANCE, Ab::JINGU_MASTERY],
                Ab::WUKONGS_COMMAND,
            ),
        ],
        [
            Seat::rad(HeroId::SVEN)
                .at(HOME)
                .level(18)
                .skills(&[
                    (Ab::BATTLE_HUNGER, 4),
                    (Ab::BERSERKERS_CALL, 4),
                    (Ab::FADE_BOLT, 4),
                    (Ab::SPELL_STEAL, 3),
                ])
                .no_auto_attack(),
            foe_seat(HeroId::LION, 500, 0)
                .level(18)
                .learn(Ab::EARTH_SPIKE, 3)
                .no_auto_attack(),
            foe_seat(HeroId::MONKEY_KING, 500, 200)
                .level(18)
                .learn(Ab::WUKONGS_COMMAND, 3)
                .no_auto_attack(),
        ],
    );

    s.hero(donor).cast_on(Ab::EARTH_SPIKE, thief).until_cast();
    s.wait_status(thief, StatusFlags::STUNNED);
    s.wait_status_end(thief, StatusFlags::STUNNED);
    steal_from(&mut s, thief, donor, Ab::EARTH_SPIKE);
    assert_eq!(
        (
            s.view(thief).abilities[3].id,
            s.view(thief).abilities[3].level,
            s.view(thief).abilities[5].id,
        ),
        (Ab::EARTH_SPIKE, Some(3), Ab::SPELL_STEAL)
    );

    s.hero(mk)
        .cast_on(Ab::WUKONGS_COMMAND, home_at(500, 200))
        .until_cast();
    steal_from(&mut s, thief, mk, Ab::WUKONGS_COMMAND);
    assert!(
        s.view(thief).try_ability(Ab::MISCHIEF).is_none()
            && s.view(thief).try_ability(Ab::UNTRANSFORM).is_none()
    );

    // Replacing a stolen spell while a queued click on slot 3 is pending refuses stale click.
    s.hero(thief).move_to(home_at(0, 150));
    s.hero(thief).order_queued(Order::Cast {
        slot: AbilitySlot(3),
        target: Target::Pos(home_at(0, 400)),
    });
    assert!(!s.view(thief).queue.is_empty());
    s.hero(thief)
        .refresh_hero(true, true)
        .cast_on(Ab::SPELL_STEAL, donor)
        .until_cast();
    s.wait_until(2.s(), "replacement arrives", |s| {
        s.view(thief).try_ability(Ab::EARTH_SPIKE).is_some()
    });
    assert_eq!(
        s.view(thief).ability_cooldown_remaining(Ab::EARTH_SPIKE),
        0.ms()
    );
}

#[test]
fn spell_steal_refuses_spell_already_held_natively() {
    let (mut s, [r1, r2]) = arena([
        rub()
            .level(18)
            .skills(&[(Ab::FADE_BOLT, 4), (Ab::SPELL_STEAL, 3)]),
        foe_seat(HeroId::RUBICK, 500, 0)
            .level(18)
            .learn(Ab::FADE_BOLT, 4),
    ]);
    s.hero(r2).cast_on(Ab::FADE_BOLT, r1).until_cast();
    let mp0 = s.view(r1).mana;
    let _ = s.hero(r1).cast_on(Ab::SPELL_STEAL, r2);
    s.advance(1.s());
    assert_eq!(
        s.view(r1).ability_cooldown_remaining(Ab::SPELL_STEAL),
        0.ms()
    );
    assert!(s.view(r1).mana >= mp0);
}

#[test]
fn rubick_curiosity_grants_permanent_stack_on_same_tick_kill() {
    let (mut s, [rubick, slardar]) = arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::FADE_BOLT, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::SLARDAR)
            .east(350)
            .learn(Ab::GUARDIAN_SPRINT, 1)
            .pools(1, 100),
    ]);
    s.advance(100.ms());
    let stacks0 = s.view(rubick).effect_stacks(Ef::CURIOSITY).unwrap_or(0);
    let _ = s.hero(rubick).cast_on(Ab::FADE_BOLT, slardar);
    // Fade Bolt has 0.1s cast point; Guardian Sprint is instant -> cast during windup so both resolve together.
    s.advance(65.ms());
    let _ = s.hero(slardar).cast(Ab::GUARDIAN_SPRINT);
    s.wait_until(0.6.s(), "Fade Bolt kills Slardar", |s| {
        !s.player(slardar).respawn_left.is_zero()
    });
    s.advance(21.s());
    assert!(s.view(rubick).effect_stacks(Ef::CURIOSITY).unwrap_or(0) > stacks0);
}

#[test]
fn rubick_telekinesis_still_lands_and_stuns_when_shortened_by_status_resistance() {
    let (mut s, [rubick, axe, pudge]) = arena([
        Seat::rad(HeroId::RUBICK).learn(Ab::TELEKINESIS, 1),
        Seat::dire(HeroId::AXE)
            .east(300)
            .item(ItemId::SANGE_AND_YASHA),
        Seat::dire(HeroId::PUDGE).east(380),
    ]);
    s.hero(axe).hold();
    s.hero(pudge).hold();
    let axe_start = s.view(axe).pos;
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS, axe)
        .until_effect(axe, Ef::TELEKINESIS);
    s.wait_until(0.5.s(), "Telekinesis Land ready", |s| {
        s.view(rubick).try_ability(Ab::TELEKINESIS_LAND).is_some()
    });
    let _ = s
        .hero(rubick)
        .cast_on(Ab::TELEKINESIS_LAND, axe_start + pt(120, 0));
    s.wait_effect(pudge, Ef::TELEKINESIS_STUN);
    assert_ne!(s.view(axe).pos, axe_start);
}

#[test]
fn rubick_spell_steal_can_steal_toggle_abilities_such_as_pulse_nova() {
    let (mut s, [rubick, leshrac]) = arena([
        Seat::rad(HeroId::RUBICK).learn(Ab::SPELL_STEAL, 1),
        Seat::dire(HeroId::LESHRAC)
            .east(300)
            .level(6)
            .learn(Ab::PULSE_NOVA, 1),
    ]);
    s.hero(leshrac)
        .cast(Ab::PULSE_NOVA)
        .until_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
    steal_from(&mut s, rubick, leshrac, Ab::PULSE_NOVA);
}

#[test]
fn rubick_l25_stolen_spell_amp_applies_to_stolen_shadowraze() {
    let run = |with_l25: bool| {
        let (mut s, [rubick, sf]) = arena([
            Seat::rad(HeroId::RUBICK)
                .level(25)
                .learn(Ab::SPELL_STEAL, 3),
            Seat::dire(HeroId::SHADOW_FIEND)
                .east(200)
                .learn(Ab::RAZE_NEAR, 4),
        ]);
        if with_l25 {
            s.hero(rubick).talent("special_bonus_unique_rubick_5");
        }
        s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
        steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
        s.hero(rubick).face_toward(sf);
        dmg_by(&mut s, sf, sf, Ab::RAZE_NEAR, |s| {
            s.hero(rubick).cast(Ab::RAZE_NEAR).until_hit();
        })
    };
    let (base, boosted) = (run(false), run(true));
    // The base packet ceils. Applying 130% to its open lower and closed upper bounds
    // then rounding up again gives the only possible boosted packets.
    assert!(base > 0);
    assert!(((base - 1) * 130 / 100 + 1..=(base * 130 + 99) / 100).contains(&boosted));
}

#[test]
fn rubick_spell_steal_uses_150ms_cast_point_for_non_normal_when_stolen_spells() {
    let (mut s, [rubick, sf]) = arena([
        Seat::rad(HeroId::RUBICK).learn(Ab::SPELL_STEAL, 1),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(200)
            .learn(Ab::RAZE_NEAR, 1),
    ]);
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    steal_from(&mut s, rubick, sf, Ab::RAZE_NEAR);
    s.hero(rubick).face_toward(sf);
    let t0 = s.game_time();
    let hit = s
        .measure(sf, |s| {
            s.hero(rubick).cast(Ab::RAZE_NEAR).until_hit();
        })
        .damaged(sf)
        .by(Ab::RAZE_NEAR)
        .first_time()
        .expect("stolen raze hit");
    assert!((120.ms()..=220.ms()).contains(&hit.saturating_sub(t0)));
}

#[test]
fn rubick_stolen_celestial_hammer_exposes_usable_converge_companion() {
    let (mut s, [rubick, db]) = arena([
        Seat::rad(HeroId::RUBICK).learn(Ab::SPELL_STEAL, 1),
        Seat::dire(HeroId::DAWNBREAKER)
            .east(400)
            .learn(Ab::CELESTIAL_HAMMER, 1),
    ]);
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(900))
        .until_cast();
    steal_from(&mut s, rubick, db, Ab::CELESTIAL_HAMMER);
    s.hero(rubick)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
        .until_cast();
    s.advance(100.ms());
    assert_eq!(s.view(rubick).abilities[3].id, Ab::CONVERGE);
}

#[test]
fn rubick_stolen_spell_amp_talent_amplifies_stolen_lucent_beam() {
    let measure = |with_talent: bool| {
        let (mut s, [rubick, luna]) = arena([
            Seat::rad(HeroId::RUBICK)
                .level(25)
                .learn(Ab::SPELL_STEAL, 3),
            Seat::dire(HeroId::LUNA)
                .east(400)
                .level(18)
                .learn(Ab::LUCENT_BEAM, 4)
                .no_auto_attack(),
        ]);
        if with_talent {
            s.hero(rubick).talent(TalentSlot(6));
        }
        s.hero(luna).root_self(15.s());
        s.hero(luna).cast_on(Ab::LUCENT_BEAM, rubick).until_cast();
        s.advance(1.2.s());
        steal_from(&mut s, rubick, luna, Ab::LUCENT_BEAM);
        s.hero(luna).refresh();
        dmg_by(&mut s, rubick, luna, Ab::LUCENT_BEAM, |s| {
            s.hero(rubick).cast_on(Ab::LUCENT_BEAM, luna).until_cast();
            s.advance(0.8.s());
        })
    };
    let (without, with) = (measure(false), measure(true));
    // The base packet ceils. Applying 130% to its open lower and closed upper bounds
    // then rounding up again gives the only possible boosted packets.
    assert!(without > 150);
    assert!(((without - 1) * 130 / 100 + 1..=(without * 130 + 99) / 100).contains(&with));
}

#[test]
fn rubick_telekinesis_sets_stunned_and_phased() {
    let (mut s, [rubick, axe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::TELEKINESIS, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(260).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(rubick).cast_on(Ab::TELEKINESIS, axe);
    s.advance(0.5.s());

    s.observe(axe).stunned.assert_true();
    s.observe(axe).phased.assert_true();
}

#[test]
fn skills_spell_steal_grants_the_last_cast_basic_at_the_donors_rank() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
    s.advance(500.ms());
    s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(1);
}

#[test]
fn skills_extra_spell_steal_keeps_two_spells_only_with_scepter() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    for has_scepter in [false, true] {
        let rubick_seat = Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive();
        let rubick_seat = if has_scepter {
            rubick_seat.scepter()
        } else {
            rubick_seat
        };
        let (mut s, [rubick, sven, victim]) = TestServer::arena([
            rubick_seat,
            Seat::dire(HeroId::SVEN)
                .level(2)
                .learn(Ab::WARCRY, 1)
                .learn(Ab::STORM_BOLT, 1)
                .east(300)
                .passive(),
            Seat::rad(HeroId::SVEN).east(600).passive(),
        ])
        .build();
        s.hero(sven).cast(Ab::WARCRY).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
        s.advance(500.ms());
        s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(1);
        s.hero(rubick).refresh();
        s.hero(sven).cast_on(Ab::STORM_BOLT, victim).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
        s.advance(500.ms());
        s.observe(rubick).ability(Ab::STORM_BOLT).level.assert_eq(1);
        s.observe(rubick)
            .ability(Ab::WARCRY)
            .level
            .assert_eq(u8::from(has_scepter));
    }
}

#[test]
fn skills_edges_spell_steal_loses_the_stolen_spell_on_death() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven).cast(Ab::WARCRY).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, sven).until_cast();
    s.advance(1.s());
    s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(1);
    s.hero(rubick).suicide();
    s.advance(166.ms());
    s.observe(rubick).alive.assert_false();
    s.observe(rubick).ability(Ab::WARCRY).level.assert_eq(0);
}
