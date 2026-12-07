//! Ringmaster (`npc_dota_hero_ringmaster`) Dota 7.42 behavioral E2E tests.

use bota_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, Order,
    RejectReason, StatusFlags, Target, Team, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn ringmaster_l1_stats_and_bar_within_max_ability_slots() {
    let (s, [rm, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER).at(HOME),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(300, 0)),
        ])
        .build();
    let v = s.view(rm);
    assert_eq!(v.move_speed, Fixed::from_int(310));
    assert_eq!(v.attack_range, Fixed::from_int(575));
    assert_eq!(v.attributes.strength, Fixed::from_int(21));
    assert_eq!(v.attributes.agility, Fixed::from_int(11));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(25));
    let ids: Vec<Ab> = v.abilities.iter().map(|a| a.id).collect();
    assert_eq!(
        ids,
        [
            Ab::TAME_THE_BEASTS,
            Ab::ESCAPE_ACT,
            Ab::IMPALEMENT_ARTS,
            Ab::EMPTY_SOUVENIR,
            Ab::WHEEL_OF_WONDER,
        ]
    );
}

#[test]
fn tame_the_beasts_channel_scaling_early_crack_bkb_and_talents() {
    let (mut s, [rm, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(20)
                .learn(Ab::TAME_THE_BEASTS, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(250, 0))
                .level(20)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(rm).control(rm, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    // Early crack via TAME_THE_BEASTS_CRACK deals less damage than full channel and fears enemy.
    let hp_start = s.view(foe).hp;
    let foe_pos = s.view(foe).pos;
    s.hero(rm).cast_on(Ab::TAME_THE_BEASTS, foe_pos);
    s.wait_until(secs(1.0), "channeling Tame the Beasts", |s| {
        s.view(rm).is_channeling()
            && s.view(rm)
                .abilities
                .first()
                .is_some_and(|a| a.id == Ab::TAME_THE_BEASTS_CRACK)
    });
    s.hero(rm).cast(Ab::TAME_THE_BEASTS_CRACK);
    s.wait_until(secs(0.5), "crack resolves and fears enemy", |s| {
        s.view(rm)
            .abilities
            .first()
            .is_some_and(|a| a.id == Ab::TAME_THE_BEASTS)
            && s.view(foe).has_effect(Ef::RINGMASTER_WHIP_FEAR)
    });
    let early_dmg = hp_start - s.view(foe).hp;
    assert!(early_dmg > 0, "early crack deals damage");

    // Full channel with L15L Debuff Immunity + L20L Whip Damage talent deals much more.
    s.advance(secs(2.0));
    s.hero(rm)
        .talent("special_bonus_unique_ringmaster_whip_debuff_immunity")
        .talent("special_bonus_unique_ringmaster_whip_damage")
        .refresh_hero(true, true);
    s.hero(foe).at(HOME + Vec2::from_ints(250, 0)).stop();
    let foe_pos2 = s.view(foe).pos;
    let hp_before_full = s.view(foe).hp;
    s.hero(rm).cast_on(Ab::TAME_THE_BEASTS, foe_pos2);
    s.wait_until(
        secs(0.6),
        "L15L grants debuff immunity while channeling",
        |s| {
            s.view(rm).has_effect(Ef::RINGMASTER_WHIP_CHANNEL)
                && s.view(rm).has_status(StatusFlags::DEBUFF_IMMUNE)
        },
    );
    s.wait_for_channel_end(rm, secs(2.0));
    s.advance(ms(100));
    let full_dmg = hp_before_full - s.view(foe).hp;
    assert!(
        full_dmg > early_dmg,
        "full channel damage ({full_dmg}) exceeds early crack ({early_dmg})"
    );

    // 7.42 BKB: magical damage still lands (mitigated), while fear is suppressed.
    s.advance(secs(2.5));
    s.hero(rm).refresh_hero(true, true);
    s.hero(foe)
        .at(HOME + Vec2::from_ints(250, 0))
        .stop()
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(ms(50));
    assert!(s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE));
    let hp_bkb = s.view(foe).hp;
    let foe_pos3 = s.view(foe).pos;
    s.hero(rm).cast_on(Ab::TAME_THE_BEASTS, foe_pos3);
    s.wait_until(secs(0.6), "channeling on BKB foe", |s| {
        s.view(rm).is_channeling()
    });
    s.wait_for_channel_end(rm, secs(2.0));
    s.advance(ms(100));
    assert!(
        s.view(foe).hp < hp_bkb,
        "7.42 BKB takes mitigated magical damage"
    );
    assert!(
        !s.view(foe).has_status(StatusFlags::FEARED),
        "fear suppressed while BKB is active"
    );
}

#[test]
fn escape_act_untargetability_mr_leash_scepter_explosion_and_reset_release() {
    let (mut s, [rm, foe, ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(25)
                .learn(Ab::ESCAPE_ACT, 4)
                .learn(Ab::IMPALEMENT_ARTS, 4)
                .scepter()
                .talent("special_bonus_unique_ringmaster_the_box_strong_dispel_and_flying"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(15)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(15),
        ])
        .build();
    s.hero(rm).control(rm, ControlKind::Disarm, secs(15.0));
    s.hero(ally).control(ally, ControlKind::Disarm, secs(15.0));

    // Enemy target is refused.
    s.hero(rm)
        .try_cast_on(Ab::ESCAPE_ACT, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Stun ally first; L25L strong dispels stun, grants +80% magic resist, untargetability, not invulnerable.
    let base_mr = s.view(ally).magic_resist;
    s.hero(foe).stun(ally, secs(3.0));
    assert!(s.view(ally).is_stunned());
    s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, ally)
        .until_effect(ally, Ef::RINGMASTER_ESCAPE_ACT);
    assert!(!s.view(ally).is_stunned(), "L25L strong dispels stun");
    assert!(!s.view(ally).has_status(StatusFlags::INVULNERABLE));
    let expected_mr = Fixed::ONE - (Fixed::ONE - base_mr).mul_ratio(20, 100);
    assert!(
        (s.view(ally).magic_resist - expected_mr).abs() <= Fixed::from_ratio(1, 200),
        "L4 Escape Act stacks +80% MR (got {:?}, expected {expected_mr:?})",
        s.view(ally).magic_resist
    );
    // Boxed ally cannot be targeted by enemy spells.
    s.hero(foe)
        .try_cast_on(Ab::DISMEMBER, ally)
        .expect_rejected(RejectReason::WrongTargetKind);
    // Still takes non-targeted damage (not invulnerable).
    let boxed_hp = s.view(ally).hp;
    s.hero(ally).damage(100, DamageKind::Pure);
    s.advance(ms(50));
    assert!(s.view(ally).hp < boxed_hp);

    // Popping box past leash radius triggers Scepter explosion damaging nearby enemy.
    let pop_pos = s.view(ally).pos + Vec2::from_ints(600, 0);
    s.hero(foe).at(pop_pos + Vec2::from_ints(100, 0));
    let foe_hp = s.view(foe).hp;
    s.hero(ally).at(pop_pos);
    s.advance(ms(150));
    assert!(
        !s.view(ally).has_effect(Ef::RINGMASTER_ESCAPE_ACT),
        "box pops beyond leash radius"
    );
    assert!(
        s.view(foe).hp < foe_hp,
        "Scepter box pop deals explosion damage"
    );

    // ResetHero releases a boxed ally immediately.
    s.hero(rm).refresh_hero(true, true);
    s.hero(ally).at(HOME + Vec2::from_ints(140, 0));
    s.hero(rm)
        .cast_on(Ab::ESCAPE_ACT, ally)
        .until_effect(ally, Ef::RINGMASTER_ESCAPE_ACT);
    s.hero(rm).reset_hero();
    s.advance(ms(100));
    assert!(
        !s.view(ally).has_effect(Ef::RINGMASTER_ESCAPE_ACT),
        "ResetHero releases Escape Act box"
    );
}

#[test]
fn impalement_arts_penetrate_talent_and_spotlight_shard_burns_illusions() {
    let (mut s, [rm, foe1, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(15)
                .learn(Ab::IMPALEMENT_ARTS, 4)
                .talent("special_bonus_unique_ringmaster_dagger_penetrates")
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(15)
                .item("item_manta"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(15),
        ])
        .build();
    for seat in [rm, foe1, foe2] {
        s.hero(seat)
            .control(seat, ControlKind::Disarm, secs(15.0))
            .control(seat, ControlKind::Root, secs(15.0));
    }

    // L15R penetrating dagger hits both aligned enemies and applies bleed.
    let hp1 = s.view(foe1).hp;
    let hp2 = s.view(foe2).hp;
    let aim = s.view(foe2).pos;
    s.hero(rm).cast_on(Ab::IMPALEMENT_ARTS, aim).until_cast();
    s.wait_until(secs(1.5), "penetrating dagger hits both foes", |s| {
        s.view(foe1).has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
            && s.view(foe2).has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
    });
    assert!(s.view(foe1).hp < hp1);
    assert!(s.view(foe2).hp < hp2);

    // Shard Spotlight reveals and burns illusions.
    assert!(s.view(rm).try_ability(Ab::SPOTLIGHT).is_some());
    s.hero(foe1).use_item("item_manta").until_cast();
    s.advance(ms(250));
    let ill_id = s
        .view_of(foe1)
        .units()
        .find(|u| u.team == Team::Dire && u.is_illusion)
        .expect("Manta illusion")
        .id;
    let ill_pos = s.view_of(foe1).unit(ill_id).expect("ill").pos;
    let ill_hp0 = s.view_of(foe1).unit(ill_id).expect("ill").hp;
    s.hero(rm)
        .cast_on(Ab::SPOTLIGHT, ill_pos - Vec2::from_ints(420, 150))
        .until_cast();
    s.wait_until(secs(1.5), "Spotlight debuffs and burns illusion", |s| {
        s.view_of(foe1)
            .unit(ill_id)
            .is_some_and(|u| u.has_effect(Ef::RINGMASTER_SPOTLIGHT_DEBUFF) && u.hp < ill_hp0)
    });
}

#[test]
fn wheel_of_wonder_mesmerize_bkb_skip_and_queued_wheel_identity_with_shard() {
    // 1. Wheel of Wonder rolls, mesmerizes, and explodes dealing heavy magical damage.
    let (mut s, [rm, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(18)
                .learn(Ab::WHEEL_OF_WONDER, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(20),
        ])
        .build();
    s.hero(rm).control(rm, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    let hp0 = s.view(foe).hp;
    let aim = s.view(foe).pos + Vec2::from_ints(120, 0);
    s.hero(rm).cast_on(Ab::WHEEL_OF_WONDER, aim).until_cast();
    s.advance(secs(5.5));
    assert!(
        s.view(foe).hp < hp0 - 350,
        "Wheel of Wonder aura + explosion deals heavy magical damage"
    );

    // 2. Wheel skips BKB enemy, then mesmerizes once BKB expires.
    let (mut sb, [rmb, foeb]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(18)
                .learn(Ab::WHEEL_OF_WONDER, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(920, 0))
                .level(20)
                .item("item_black_king_bar"),
        ])
        .build();
    sb.hero(rmb).control(rmb, ControlKind::Disarm, secs(20.0));
    sb.hero(foeb).control(foeb, ControlKind::Disarm, secs(20.0));
    sb.hero(foeb).move_to(HOME + Vec2::from_ints(980, 0));
    sb.advance(ms(250));
    sb.hero(foeb)
        .at(HOME + Vec2::from_ints(920, 0))
        .stop()
        .use_item("item_black_king_bar")
        .until_cast();
    let wheel_pos = HOME + Vec2::from_ints(1200, 0);
    // Wait until ~1.5s left on 9s BKB, then cast Wheel so it lands while BKB is active and persists after BKB ends.
    sb.advance(secs(7.0));
    sb.hero(rmb)
        .cast_on(Ab::WHEEL_OF_WONDER, wheel_pos)
        .until_cast();
    sb.advance(secs(1.2));
    assert!(sb.view(foeb).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(
        !sb.view(foeb).has_effect(Ef::RINGMASTER_WHEEL_MESMERIZE),
        "Wheel does not mesmerize debuff-immune enemy"
    );
    assert!(
        !sb.view(foeb).has_effect(Ef::RINGMASTER_WHEEL_SLOW),
        "Wheel does not slow debuff-immune enemy"
    );
    assert!(!sb.view(foeb).has_status(StatusFlags::TAUNTED));
    let before_x = sb.view(foeb).pos.x;
    sb.wait_until(secs(3.5), "Wheel mesmerizes foe once BKB expires", |s| {
        s.view(foeb).has_effect(Ef::RINGMASTER_WHEEL_MESMERIZE)
            && s.view(foeb).has_status(StatusFlags::TAUNTED)
    });
    sb.advance(ms(500));
    assert!(
        sb.view(foeb).pos.x > before_x,
        "mesmerized enemy walks toward Wheel"
    );

    // 3. Queued Wheel of Wonder keeps its identity when Shard opens Spotlight in its former slot index.
    let (mut sq, [rmq, _foeq]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(18)
                .learn(Ab::WHEEL_OF_WONDER, 3),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(400, 0)),
        ])
        .build();
    let wheel_slot = sq
        .view(rmq)
        .abilities
        .iter()
        .position(|a| a.id == Ab::WHEEL_OF_WONDER)
        .expect("Wheel slot") as u8;
    sq.hero(rmq).move_to(HOME + Vec2::from_ints(0, 120));
    sq.hero(rmq).order_queued(Order::Cast {
        slot: AbilitySlot(wheel_slot),
        target: Target::Pos(HOME + Vec2::from_ints(700, 0)),
    });
    assert!(!sq.view(rmq).queue.is_empty(), "Wheel queued");
    sq.hero(rmq).shard();
    sq.advance(ms(50));
    assert_eq!(
        sq.view(rmq).abilities[usize::from(wheel_slot)].id,
        Ab::SPOTLIGHT,
        "Shard opens Spotlight in Wheel's former slot"
    );
    sq.wait_until(secs(2.0), "queued Wheel casts (not Spotlight)", |s| {
        s.view(rmq).ability_cooldown_remaining(Ab::WHEEL_OF_WONDER) > ms(0)
    });
    assert_eq!(
        sq.view(rmq).ability_cooldown_remaining(Ab::SPOTLIGHT),
        ms(0),
        "Spotlight was NOT cast instead of queued Wheel"
    );
}

#[test]
fn dark_carnival_souvenirs_on_enemy_death_and_reset_teardown() {
    let (mut s, [rm, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER)
                .at(HOME)
                .level(6)
                .learn(Ab::TAME_THE_BEASTS, 1)
                .learn(Ab::ESCAPE_ACT, 1)
                .learn(Ab::IMPALEMENT_ARTS, 1)
                .learn(Ab::WHEEL_OF_WONDER, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(250, 0))
                .level(1),
        ])
        .build();
    assert_eq!(s.view(rm).abilities[3].id, Ab::EMPTY_SOUVENIR);
    s.hero(foe).suicide();
    s.advance(ms(100));
    assert!(
        s.view(rm).has_effect(Ef::RINGMASTER_SOUVENIR_CHARGES),
        "nearby enemy death grants souvenir charge"
    );
    assert_ne!(
        s.view(rm).abilities[3].id,
        Ab::EMPTY_SOUVENIR,
        "souvenir slot swaps from EMPTY_SOUVENIR"
    );

    s.hero(rm).reset_hero();
    s.advance(ms(100));
    assert!(!s.view(rm).has_effect(Ef::RINGMASTER_SOUVENIR_CHARGES));
}
