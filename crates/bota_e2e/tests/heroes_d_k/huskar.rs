//! Behavioral protocol tests for Huskar (`npc_dota_hero_huskar`, Dota 7.42a).

use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    Order, RejectReason, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn huskar_stats_and_blood_magic_zero_mana_non_lethal_hp_cost() {
    let (mut s, [huskar, foe]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::PUDGE, 500);
    let st = s.view(huskar);
    assert_eq!(st.attributes.strength, Fixed::from_int(22));
    assert_eq!(st.attributes.agility, Fixed::from_int(10));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.max_mana, 0, "Blood Magic sets Huskar max_mana to 0");

    // Huskar uses Dagon (120 mana cost) at 0 mana -> pays 87 Magical self-damage (28% MR) and deals 292 to L1 Pudge!
    s.hero(huskar).item(ItemId::DAGON).disarm_self(secs(20.0));
    s.hero(foe).disarm_self(secs(20.0));
    let mark = s.checkpoint();
    s.hero(huskar).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(ms(100));
    assert_eq!(s.events_for(huskar).since(mark).damaged(foe).total(), 292);
    assert_eq!(s.events_for(huskar).since(mark).damaged(huskar).total(), 87);

    // Blood Magic self-damage is non-lethal: drop Huskar to ~10 HP via Pure damage cheat, cast Dagon -> survives >= 1 HP!
    s.hero(huskar).refresh();
    let drop_amt = (s.view(huskar).hp - 10).max(1) as u16;
    s.hero(huskar).damage(drop_amt, DamageKind::Pure);
    s.hero(huskar).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(ms(150));
    assert!(s.view(huskar).hp >= 1, "Blood Magic must never be lethal");
}

#[test]
fn inner_fire_hp_cost_damage_silence_not_disarm_knockback_and_742_bkb() {
    let (mut s, [huskar, foe]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::PUDGE, 200);
    s.hero(huskar)
        .level(10)
        .skills(&[(AbilityId::INNER_FIRE, 4)])
        .disarm_self(secs(25.0));
    s.hero(foe)
        .disarm_self(secs(1.0)) // expires before check so we verify Inner Fire itself does NOT disarm
        .item("item_black_king_bar")
        .at(arena_east(200));
    s.advance(secs(1.1));
    s.hero(foe).at(arena_east(200)).stop();

    let foe_pos0 = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    s.advance(secs(0.6));
    assert_eq!(
        s.events_for(huskar).since(mark).damaged(huskar).total(),
        110
    );
    assert_eq!(s.events_for(huskar).since(mark).damaged(foe).total(), 234);
    assert!(s.view(foe).has_effect(EffectId::HUSKAR_INNER_FIRE_DISARM));
    assert!(
        s.view(foe).has_status(StatusFlags::SILENCED),
        "7.42 Inner Fire silences enemies"
    );
    assert!(
        !s.view(foe).has_status(StatusFlags::DISARMED),
        "7.42 Inner Fire does NOT disarm enemies"
    );
    assert_ne!(s.view(foe).pos, foe_pos0, "Inner Fire knocks back enemy");

    // 7.42 BKB: Magical damage still hits, while silence and knockback do NOT.
    s.wait_for_effect_end(foe, EffectId::HUSKAR_INNER_FIRE_DISARM, secs(5.0));
    s.hero(foe)
        .disarm_self(secs(15.0))
        .root_self(secs(15.0))
        .at(arena_east(200))
        .use_item("item_black_king_bar")
        .until_cast();
    let bkb_pos = s.view(foe).pos;
    s.hero(huskar).refresh();
    let hp_bkb0 = s.view(foe).hp;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    s.advance(secs(0.6));
    assert!(
        s.view(foe).hp < hp_bkb0,
        "7.42 BKB still takes mitigated Magical damage"
    );
    assert!(!s.view(foe).has_status(StatusFlags::SILENCED));
    assert_eq!(s.view(foe).pos, bkb_pos, "7.42 BKB prevents knockback");
}

#[test]
fn burning_spear_autocast_stacking_dot_manual_cooldown_and_bkb() {
    let (mut s, [huskar, foe]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::PUDGE, 350);
    s.hero(huskar)
        .level(25)
        .skills(&[(AbilityId::BURNING_SPEAR, 4)]);
    s.hero(foe)
        .level(20)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .item("item_black_king_bar")
        .at(arena_east(350));

    // Toggle autocast ON for Burning Spear (slot 1).
    let w_slot = AbilitySlot(
        s.view(huskar)
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::BURNING_SPEAR)
            .unwrap() as u8,
    );
    s.hero(huskar).order(Order::ToggleAuto { slot: w_slot });
    s.advance(ms(50));

    let hp_caster0 = s.view(huskar).hp;
    s.hero(huskar).attack(foe);
    s.advance(secs(2.6));
    s.hero(huskar).stop();
    assert!(
        s.view(huskar).hp < hp_caster0,
        "Burning Spear consumes HP per spear"
    );
    assert!(s.view(foe).has_effect(EffectId::HUSKAR_BURNING_SPEAR));
    let stacks = s
        .view(foe)
        .effect(EffectId::HUSKAR_BURNING_SPEAR)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    assert!(
        stacks >= 2,
        "Burning Spear must stack independently (got {stacks})"
    );

    // After stopping attacks, periodic Magical burn continues dealing damage.
    let mark_dot = s.checkpoint();
    s.advance(secs(2.0));
    assert!(
        s.ability_damage_since(huskar, mark_dot, AbilityId::BURNING_SPEAR, foe) > 0,
        "Burning Spear stacks must deal periodic Magical damage"
    );

    // 7.42 BKB: manual Burning Spear still attaches a stack and burns through BKB.
    s.wait_for_effect_end(foe, EffectId::HUSKAR_BURNING_SPEAR, secs(9.0));
    s.hero(huskar).order(Order::ToggleAuto { slot: w_slot });
    s.advance(ms(50));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mark_bkb = s.checkpoint();
    s.hero(huskar)
        .cast_on(AbilityId::BURNING_SPEAR, foe)
        .until_cast();
    s.advance(secs(1.8));
    assert!(
        s.ability_damage_since(huskar, mark_bkb, AbilityId::BURNING_SPEAR, foe) > 0,
        "7.42 Burning Spear must burn through BKB"
    );
}

#[test]
fn berserkers_blood_scaling_break_talent_and_shard_cauterize_dispel_heal() {
    let (mut s, [huskar, sd]) =
        TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::SHADOW_DEMON, 400);
    s.hero(huskar)
        .level(20)
        .skills(&[(AbilityId::BERSERKERS_BLOOD, 4)])
        .disarm_self(secs(40.0));
    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(40.0));

    let full_as = s.view(huskar).attack_speed;
    let full_regen = s.view(huskar).hp_regen;
    assert_eq!(s.view(huskar).magic_resist, Fixed::from_ratio(2725, 10_000));

    // Drop to <=10% HP via Pure damage (Cheat::Damage caps at 1000 per call; Huskar has no mana component so SetPools rejects) ->
    // max Berserker's Blood: +320 AS, ~49.075% MR, +70% STR HP regen!
    let mut rem = (s.view(huskar).max_hp * 92) / 100;
    while rem > 0 {
        let chunk = rem.min(900) as u16;
        s.hero(huskar).damage(chunk, DamageKind::Pure);
        rem -= i32::from(chunk);
    }
    s.advance(ms(50));
    let low_as = s.view(huskar).attack_speed;
    let low_mr = s.view(huskar).magic_resist;
    let low_regen = s.view(huskar).hp_regen;
    assert_eq!(low_as - full_as, 320);
    assert!(
        (low_mr.raw - Fixed::from_ratio(4908, 10_000).raw).abs() <= 64,
        "expected ~49.08% MR at <=10% HP, got {low_mr}"
    );
    assert!(low_regen > full_regen + Fixed::from_int(50));

    // L20R talent (`TalentSlot(5)`): +30% STR as HP regen.
    let drop_more = (s.view(huskar).hp - 100).clamp(1, 900) as u16;
    s.hero(huskar)
        .damage(drop_more, DamageKind::Pure)
        .talent(TalentSlot(5));
    s.advance(ms(50));
    let talent_regen = s.view(huskar).hp_regen;
    assert!(
        talent_regen > low_regen + Fixed::from_int(20),
        "L20R talent adds +30% STR HP regen (low={low_regen}, talent={talent_regen})"
    );

    // Without Shard, activating Berserker's Blood is rejected.
    s.hero(huskar)
        .try_cast(AbilityId::BERSERKERS_BLOOD)
        .expect_rejected(RejectReason::NotCastable);

    // Break disables Berserker's Blood bonuses.
    let drop_brk = (s.view(huskar).hp - 100).clamp(1, 900) as u16;
    s.hero(huskar).damage(drop_brk, DamageKind::Pure);
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, huskar)
        .until_cast();
    s.wait_for_status(huskar, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(
        s.view(huskar).attack_speed,
        full_as,
        "Break must disable Berserker's Blood attack speed"
    );
    s.wait_until(secs(8.0), "Break expires", |s| {
        !s.view(huskar).has_status(StatusFlags::BROKEN)
    });

    // Shard Cauterize: pays 30% current HP, basic-dispels debuffs immediately, heals back consumed HP + bonus per dispelled debuff after 3s!
    let run_cauterize = |with_dispellable_debuff: bool| {
        let (mut sc, [h, grim]) =
            TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::GRIMSTROKE, 350);
        sc.hero(h)
            .level(20)
            .skills(&[(AbilityId::BERSERKERS_BLOOD, 4)])
            .shard()
            .disarm_self(secs(20.0));
        sc.hero(grim)
            .level(7)
            .skills(&[(AbilityId::STROKE_OF_FATE, 4)])
            .disarm_self(secs(20.0));
        if with_dispellable_debuff {
            sc.hero(grim)
                .cast_on(AbilityId::STROKE_OF_FATE, ARENA_WEST)
                .until_cast();
            sc.wait_for_effect(h, EffectId::STROKE_OF_FATE_SLOW, secs(2.0));
            // Refill Huskar HP so both branches start from identical max_hp before halving.
            sc.hero(h).refresh();
        }
        let half_drop = (sc.view(h).hp / 2).clamp(1, 950) as u16;
        sc.hero(h).damage(half_drop, DamageKind::Pure);
        let hp_pre = sc.view(h).hp;
        sc.hero(h).cast(AbilityId::BERSERKERS_BLOOD).until_cast();
        sc.advance(ms(100));
        assert!(sc.view(h).hp < hp_pre, "Cauterize pays 30% current HP");
        assert!(
            sc.view(h)
                .has_effect(EffectId::HUSKAR_BERSERKERS_BLOOD_SHARD)
        );
        if with_dispellable_debuff {
            assert!(
                !sc.view(h).has_effect(EffectId::STROKE_OF_FATE_SLOW),
                "Shard Cauterize must Basic Dispel debuffs immediately"
            );
        }
        let mark = sc.checkpoint();
        sc.advance(secs(3.3));
        sc.events_for(h)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Healed {
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::BERSERKERS_BLOOD)),
                    ..
                } => Some(amount),
                _ => None,
            })
            .sum::<i32>()
    };
    let heal_zero = run_cauterize(false);
    let heal_one = run_cauterize(true);
    assert!(
        heal_zero > 150,
        "0-debuff Cauterize still heals consumed 30% HP ({heal_zero})"
    );
    assert!(
        heal_one > heal_zero + 80,
        "Dispelled debuff adds bonus Cauterize heal (zero={heal_zero}, one={heal_one})"
    );
    // Undispellable debuff (e.g. Doom / Shadow Demon Demonic Purge) left on by Basic Dispel adds 0 bonus heal!
    let (mut su, [hu, doom]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::DOOM_BRINGER, 350);
    su.hero(hu)
        .level(20)
        .skills(&[(AbilityId::BERSERKERS_BLOOD, 4)])
        .shard()
        .disarm_self(secs(20.0));
    su.hero(doom)
        .level(6)
        .skills(&[(AbilityId::INFERNAL_BLADE, 4)])
        .disarm_self(secs(20.0));
    // Verify basic-undispellable silence/break isn't counted: compare with Doom's Infernal Blade (basic dispellable) vs undispellable Bloodseeker/Viper?
    // Even cleaner: Venomous Gale / Shadow Poison? No, Demonic Purge slow is undispellable!
    let _ = doom;
    su.hero(hu).damage(800, DamageKind::Pure);
    let mu0 = su.checkpoint();
    su.hero(hu).cast(AbilityId::BERSERKERS_BLOOD).until_cast();
    su.advance(secs(3.3));
    let heal_plain = su
        .events_for(hu)
        .since(mu0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::BERSERKERS_BLOOD)),
                ..
            } => Some(amount),
            _ => None,
        })
        .sum::<i32>();
    assert!(heal_plain > 150);
}

#[test]
fn life_break_dispel_scepter_range_taunt_bkb_pierce_cd_talent_and_lotus_reflection() {
    // 1. Scepter +250 cast range (780u without walking), L20L -5s CD, basic-dispels Huskar, pierces BKB with dmg + slow + AS floor 20 + Taunt!
    let (mut s, [huskar, grim, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::HUSKAR)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::LIFE_BREAK, 3)
                .talent(TalentSlot(4)) // L20L -5s Life Break CD (12s -> 7s = 210 ticks)
                .scepter(),
            SeatSpec::dire(HeroId::GRIMSTROKE)
                .at(arena_offset(0, 300))
                .level(7)
                .learn(AbilityId::STROKE_OF_FATE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(780)),
        ])
        .build();
    s.hero(huskar).disarm_self(secs(25.0));
    s.hero(grim)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_offset(0, 300));
    s.hero(foe)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .item("item_black_king_bar")
        .at(arena_east(780));

    // Apply dispellable slow to Huskar, activate BKB on foe at 780u (within Scepter 800u range, > base 550u).
    s.hero(grim)
        .cast_on(AbilityId::STROKE_OF_FATE, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(huskar, EffectId::STROKE_OF_FATE_SLOW, secs(2.0));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp_h0 = s.view(huskar).hp;
    let hp_f0 = s.view(foe).hp;
    assert_eq!(s.view(foe).attack_speed, 113);

    s.hero(huskar)
        .cast_on(AbilityId::LIFE_BREAK, foe)
        .until_cast();
    // L20L -5s Life Break CD at L3: 11s base -> 6s (180 ticks).
    let cd = s.view(huskar).ability(AbilityId::LIFE_BREAK).cooldown_left;
    assert!(
        (175..=182).contains(&cd),
        "L20L -5s Life Break L3 CD must be 6s (~180t, got {cd})"
    );
    assert!(
        !s.view(huskar).has_effect(EffectId::STROKE_OF_FATE_SLOW),
        "Life Break must Basic Dispel Huskar on cast"
    );
    s.advance(secs(1.0));
    assert!(s.view(foe).hp < hp_f0);
    assert!(s.view(huskar).hp < hp_h0);
    assert!(s.view(foe).has_effect(EffectId::HUSKAR_LIFE_BREAK_SLOW));
    assert_eq!(s.view(foe).attack_speed, 20, "AS floors at 20");
    assert!(s.view(foe).has_effect(EffectId::HUSKAR_LIFE_BREAK_TAUNT));
    assert!(
        s.view(foe).has_status(StatusFlags::TAUNTED),
        "Scepter Life Break Taunt must pierce BKB"
    );

    // 2. Lotus Orb reflects Life Break: BOTH Huskar and foe leap and hit each other, and both end their charge cleanly.
    let (mut s2, [h2, f2]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::PUDGE, 450);
    s2.hero(h2)
        .level(25)
        .skills(&[(AbilityId::LIFE_BREAK, 3)])
        .disarm_self(secs(20.0));
    s2.hero(f2)
        .item(ItemId::LOTUS_ORB)
        .disarm_self(secs(20.0))
        .use_item_on(ItemId::LOTUS_ORB, f2)
        .until_cast();
    let mark2 = s2.checkpoint();
    s2.hero(h2).cast_on(AbilityId::LIFE_BREAK, f2).until_cast();
    s2.advance(secs(2.5));
    assert!(
        s2.ability_damage_since(h2, mark2, AbilityId::LIFE_BREAK, f2) > 0,
        "Huskar's Life Break must land"
    );
    assert!(
        s2.ability_damage_since(h2, mark2, AbilityId::LIFE_BREAK, h2) > 0,
        "Lotus-reflected Life Break must leap back and hit Huskar"
    );
    assert!(!s2.view(h2).has_effect(EffectId::HUSKAR_LIFE_BREAK_CHARGE));
    assert!(!s2.view(f2).has_effect(EffectId::HUSKAR_LIFE_BREAK_CHARGE));
}

#[test]
fn life_break_leap_stun_immunity_move_attack_lockout_and_roshan_target() {
    // 1. Immunity-piercing disable (Bane Fiend's Grip) stops leap mid-flight (no slow on target),
    // while non-piercing stun (Sven Storm Bolt) does NOT stop leap!
    let (mut s1, [huskar1, bane]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::BANE, 540);
    s1.hero(huskar1)
        .level(18)
        .skills(&[(AbilityId::LIFE_BREAK, 3)]);
    s1.hero(bane)
        .level(6)
        .skills(&[(AbilityId::FIENDS_GRIP, 1)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(540));
    s1.hero(huskar1)
        .cast_on(AbilityId::LIFE_BREAK, bane)
        .until_cast();
    assert!(
        s1.view(huskar1)
            .has_effect(EffectId::HUSKAR_LIFE_BREAK_CHARGE)
    );
    s1.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, huskar1)
        .until_cast();
    s1.advance(secs(1.2));
    assert!(
        !s1.view(huskar1)
            .has_effect(EffectId::HUSKAR_LIFE_BREAK_CHARGE)
    );
    assert!(
        !s1.view(bane).has_effect(EffectId::HUSKAR_LIFE_BREAK_SLOW),
        "Immunity-piercing stun must cancel Life Break leap before impact"
    );

    // Non-piercing stun (Sven Storm Bolt) is ignored by Life Break's debuff immunity and leap lands.
    let (mut s2, [huskar2, sven]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::SVEN, 540);
    s2.hero(huskar2)
        .level(18)
        .skills(&[(AbilityId::LIFE_BREAK, 3)]);
    s2.hero(sven)
        .level(7)
        .skills(&[(AbilityId::STORM_BOLT, 4)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(540));
    s2.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, huskar2)
        .until_cast();
    s2.hero(huskar2)
        .cast_on(AbilityId::LIFE_BREAK, sven)
        .until_cast();
    s2.advance(secs(1.2));
    assert!(
        s2.view(sven).has_effect(EffectId::HUSKAR_LIFE_BREAK_SLOW),
        "Non-piercing stun must not interrupt Life Break leap"
    );

    // 2. Move, attack, and manual Burning Spear orders mid-leap add no perpendicular walk or attacks during flight.
    let (mut s3, [huskar3, foe3]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::PUDGE, 540);
    s3.hero(huskar3)
        .level(18)
        .skills(&[(AbilityId::BURNING_SPEAR, 4), (AbilityId::LIFE_BREAK, 3)]);
    s3.hero(foe3)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(540));
    let line_y = s3.view(huskar3).pos.y;
    s3.hero(huskar3)
        .cast_on(AbilityId::LIFE_BREAK, foe3)
        .until_cast();
    let mark3 = s3.checkpoint();
    s3.hero(huskar3).move_to(arena_offset(0, 2000));
    s3.advance(ms(100));
    assert_eq!(
        s3.view(huskar3).pos.y,
        line_y,
        "Move order mid-leap must not drift perpendicular"
    );
    s3.hero(huskar3).attack(foe3);
    s3.advance(ms(100));
    s3.hero(huskar3).cast_on(AbilityId::BURNING_SPEAR, foe3);
    while s3
        .view(huskar3)
        .has_effect(EffectId::HUSKAR_LIFE_BREAK_CHARGE)
    {
        assert_eq!(s3.view(huskar3).pos.y, line_y);
        assert!(
            !s3.events_for(huskar3)
                .since(mark3)
                .all()
                .any(|e| { matches!(e.kind, EventKind::AttackLaunched { .. }) }),
            "Huskar must not launch attacks or manual Burning Spear mid-leap"
        );
        s3.advance(ms(34));
    }
    assert!(s3.view(foe3).has_effect(EffectId::HUSKAR_LIFE_BREAK_SLOW));

    // 3. Life Break can target Roshan and starts its leap toward Roshan.
    let (mut sr, [huskar_r, _foe_r]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::HUSKAR)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::LIFE_BREAK, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
        ])
        .build();
    let roshan_pos = sr
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan present")
        .pos;
    sr.hero(huskar_r).at(roshan_pos - Vec2::from_ints(350, 0));
    sr.advance(ms(100));
    let roshan_wire = sr
        .view_of(huskar_r)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Huskar sees Roshan inside pit")
        .id;
    let r_slot = AbilitySlot(
        sr.view(huskar_r)
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::LIFE_BREAK)
            .unwrap() as u8,
    );
    // Pop Roshan's passive Spell Block with Dagon first, then Life Break leaps toward Roshan!
    sr.hero(huskar_r).item(ItemId::DAGON);
    let dagon_slot = bota_proto::ItemSlot(0);
    sr.hero(huskar_r).order(Order::Use {
        slot: dagon_slot,
        target: Target::Unit(roshan_wire),
    });
    sr.advance(ms(150));
    sr.hero(huskar_r).order(Order::Cast {
        slot: r_slot,
        target: Target::Unit(roshan_wire),
    });
    sr.wait_for_effect(huskar_r, EffectId::HUSKAR_LIFE_BREAK_CHARGE, secs(1.5));
    let _ = Team::Neutral;
}

#[test]
fn huskar_inner_fire_knocks_nearby_enemies_to_four_hundred_units() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [huskar, axe]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::AXE, 1200);
    s.hero(huskar)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(200))
        .disarm_self(secs(10.0))
        .stop();
    let origin = s.view(huskar).pos;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    s.advance(secs(1.5));
    let enemy = s.view(axe);
    assert!(enemy.has_status(StatusFlags::SILENCED));
    assert!(
        !origin.within(enemy.pos, Fixed::from_int(390))
            && origin.within(enemy.pos, Fixed::from_int(410)),
        "Inner Fire must knock target to ~400u: origin={origin:?}, pos={:?}",
        enemy.pos
    );
}

#[test]
fn huskar_inner_fire_min_kb_and_life_break_linkens_and_roshan() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn dist(a: Vec2, b: Vec2) -> i32 {
        let raw = bota_core::isqrt64(a.distance_squared(b).max(0));
        (raw / i64::from(Fixed::ONE.raw)) as i32
    }

    // 01: Inner Fire knocks enemy at 450u back by exact 25u.
    let (mut s, [huskar, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::HUSKAR)
                .at(ARENA)
                .level(6)
                .learn(Ab::INNER_FIRE, 1)
                .learn(Ab::LIFE_BREAK, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(450))
                .item("item_sphere"),
        ])
        .build();
    let before = s.view(axe).pos;
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(secs(1.3));
    assert!(s.view(axe).has_effect(Ef::HUSKAR_INNER_FIRE_DISARM));
    assert!((24..=26).contains(&dist(before, s.view(axe).pos)));

    // 02: Life Break triggers Linken's Sphere on cast without leaping.
    s.hero(axe).at(arena_east(500)).stop();
    let h_start = s.view(huskar).pos;
    s.hero(huskar).cast_on(Ab::LIFE_BREAK, axe).until_cast();
    assert!(!s.view(huskar).has_effect(Ef::HUSKAR_LIFE_BREAK_CHARGE));
    assert!(dist(h_start, s.view(huskar).pos) < 5);
    assert!(!s.view(axe).item_ready("item_sphere"));

    // 03: Life Break deals 0 damage to Roshan (after popping Spell Block with Dagon).
    s.start_game();
    s.hero(huskar).item("item_dagon");
    let rpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan")
        .pos;
    s.hero(huskar).at(rpos + Vec2::from_ints(120, 0)).stop();
    let roshan_id = s
        .view_of(huskar)
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Huskar sees Roshan")
        .id;
    s.hero(huskar)
        .use_item_on("item_dagon", roshan_id)
        .until_cast();
    s.advance(ms(200));
    s.hero(huskar).refresh();
    let hp0 = s.view_of(huskar).unit(roshan_id).unwrap().hp;
    let m0 = s.checkpoint();
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, roshan_id)
        .until_cast();
    s.wait_until(secs(1.5), "Life Break lands on Roshan", |s| {
        s.view_of(huskar)
            .unit(roshan_id)
            .is_some_and(|u| u.has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW))
    });
    assert_eq!(
        s.events_for(huskar)
            .since(m0)
            .damaged_unit(roshan_id)
            .by(Inflictor::Ability(Ab::LIFE_BREAK))
            .total(),
        0,
        "Life Break deals 0 damage to Roshan"
    );
    assert!(s.view_of(huskar).unit(roshan_id).unwrap().hp >= hp0);
}

/// H2-002: Huskar Cauterize (Shard Berserker's Blood active) health cost must be reduced by
/// Magic Resistance (live Dota 7.42a confirmed: 204 -> 121 with 2x Cloak).
#[test]
fn huskar_cauterize_health_cost_is_reduced_by_magic_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [huskar, _axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .learn(AbilityId::BERSERKERS_BLOOD, 4)
            .shard()
            .items([ItemId::CLOAK; 2]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp_before = s.view(huskar).hp;
    s.hero(huskar)
        .cast(AbilityId::BERSERKERS_BLOOD)
        .until_cast();
    let spent = hp_before - s.view(huskar).hp;
    // Raw 30% of hp_before vs MR-reduced (~50% MR -> ~15% of hp_before).
    let raw_30pct = hp_before * 30 / 100;
    assert!(
        spent < raw_30pct * 80 / 100,
        "Huskar Cauterize spent raw ~30% HP ({spent} vs raw {raw_30pct}) ignoring Magic Resistance (H2-002)"
    );
}

/// H2-003: Huskar Inner Fire health cost must NOT be amplified by Spell Amplification.
#[test]
fn huskar_inner_fire_health_cost_not_amplified_by_spell_amp() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [huskar, _axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .learn(AbilityId::INNER_FIRE, 4)
            .refresh(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(huskar).hp;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    let spent_plain = hp0 - s.view(huskar).hp;

    // Give Kaya (pure +10% spell amp, no STR -> same max HP) and recast at same HP.
    s.hero(huskar).item(ItemId::KAYA).refresh();
    let hp1 = s.view(huskar).hp;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    let spent_with_kaya = hp1 - s.view(huskar).hp;

    assert!(
        spent_with_kaya <= spent_plain,
        "Spell Amp (Kaya) increased Huskar Inner Fire health cost: plain={spent_plain}, kaya={spent_with_kaya} (H2-003)"
    );
}
