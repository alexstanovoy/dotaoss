//! How a blow lands: the amplification it takes, the stages it goes through and what steps in
//! before the health. The expected numbers are Dota 7.42a's (build 7029).

use crate::kits::RubickStealKit as _;
use dotaoss_core::{
    BarrierKind, Damage, DamageFlags, Dispel, ItemPotency, MagicResist, ModFlags, ModifierKind,
    NeutralKind, PeriodicStats, StatDelta, item_by_key, item_def, rules,
};
use dotaoss_proto::{
    AbilityId, Angle, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Period,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::CastCx;
use crate::game::systems::hitting::{DamageBasis, PARTISANS_BRAND};
use crate::game::systems::illusion::{IllusionLifetime, IllusionSpec};
use crate::game::systems::item_runtime::neutral::{
    GUNPOWDER_GAUNTLETS, HEAVY_BLADE, SAFETY_BUBBLE,
};
use crate::game::systems::modifiers::ApplyCtx;
use crate::game::tests::support::{HeroTestFixture, face_toward, give_item, push_attack_hit};
use crate::game::{
    CastOrigin, Entity, Event, Fear, Hit, HitEffect, ItemStack, Landed, Modifier, NeutralSlot,
    World, wire_id,
};
use dotaoss_core::heroes::beastmaster::HAWK_DIVE;

/// What an Aphotic Shield of rank 4 takes.
const SHIELD: i32 = 210;

const RAINDROPS: ItemId = ItemId::INFUSED_RAINDROP;

/// `hero`, and a foe three hundred units off that no blow here brings down.
fn duel(hero: HeroId) -> HeroTestFixture {
    let mut fixture = HeroTestFixture::new(hero, 300);
    toughen(&mut fixture.world, fixture.foe);
    fixture
}

/// Enough health for any blow here and no armor, until the stats are worked out again.
fn toughen(world: &mut World, unit: Entity) {
    let stats = world.stats.get_mut(unit).expect("stats");
    stats.max_hp = Fixed::from_int(5_000);
    stats.set_armor_for_damage(0);
    world.health.get_mut(unit).expect("health").hp = Fixed::from_int(5_000);
}

fn wear(world: &mut World, hero: Entity, artifact: ItemId) {
    let owner = *world.owner.get(hero).expect("owned");
    let enchantment = item_by_key("item_enhancement_quickened").expect("registered");
    world.inventory.get_mut(hero).expect("bag").neutral = Some(NeutralSlot {
        artifact: ItemStack::granted(artifact, owner, 0, 1),
        enchantment: ItemStack::granted(enchantment, owner, 0, 1),
        tier: 2,
    });
}

fn shield(world: &mut World, on: Entity, capacity: i32) {
    let barrier = ModifierKind::Barrier {
        effect: EffectId(1),
        kind: BarrierKind::All,
        remaining: capacity,
        dispel: Dispel::No,
    };
    world
        .modifiers
        .put_raw(on, Modifier::new(barrier, None, None, Some(300)));
}

fn shield_left(world: &World, on: Entity) -> Option<i32> {
    world
        .modifiers
        .get(on)?
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::Barrier { remaining, .. } => Some(remaining),
            _ => None,
        })
}

fn spell(source: Entity, target: Entity, amount: i32, kind: DamageKind) -> Hit {
    let inflictor = Some(Inflictor::Ability(AbilityId::DRAGON_SLAVE));
    Hit::spell_damage(
        Some(source),
        dotaoss_core::Credit::from_option(inflictor, dotaoss_core::Credit::World),
        target,
        amount,
        kind,
    )
}

/// Lands one blow at once.
fn land(world: &mut World, blow: Hit) -> Landed {
    world.landed.clear();
    world.resolve_single_hit_now(blow);
    world.landed.pop_front().expect("the blow landed")
}

/// Lands at once every blow left waiting.
fn land_waiting(world: &mut World) -> Vec<Landed> {
    let waiting = std::mem::take(&mut world.hits);
    waiting.into_iter().map(|blow| land(world, blow)).collect()
}

/// Doubles the spell damage of `unit`, and nothing else it deals.
fn double_spells(world: &mut World, unit: Entity) {
    let doubled = StatDelta {
        spell_amp_pct: 100,
        ..StatDelta::ZERO
    };
    let kind = ModifierKind::stat_mod(EffectId(1), doubled, ModFlags::NONE);
    let held = Modifier::from_delta(kind, Some(unit), None, None);
    world.modifiers.put_raw(unit, held);
    world.refresh_stats();
}

/// Has `unit` take half as much again of spells, as a Veil of Discord does in part.
fn lay_veil(world: &mut World, unit: Entity) {
    let stats = world.stats.get_mut(unit).expect("stats");
    stats.spell_amp_taken_pct = 50;
}

/// What a tick told of each blow of `ability` at `unit`.
fn told(events: &[Event], unit: Entity, ability: AbilityId) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor,
                ..
            } if target == wire_id(unit) && inflictor == Some(Inflictor::Ability(ability)) => {
                Some(amount)
            }
            _ => None,
        })
        .collect()
}

/// What 1000 takes off the foe plainly, through what `lay` puts on the fighters, through a shield,
/// and through both.
fn four_ways(hero: HeroId, kind: DamageKind, lay: impl Fn(&mut HeroTestFixture)) -> [Fixed; 4] {
    [(false, false), (true, false), (false, true), (true, true)].map(|(laid, shielded)| {
        let mut f = duel(hero);
        if laid {
            lay(&mut f);
        }
        if shielded {
            shield(&mut f.world, f.foe, SHIELD);
        }
        land(&mut f.world, spell(f.hero, f.foe, 1_000, kind)).health_lost
    })
}

#[test]
fn a_blow_tells_each_basis_of_its_damage() {
    let mut f = duel(HeroId::LINA);
    wear(&mut f.world, f.hero, PARTISANS_BRAND);
    shield(&mut f.world, f.foe, SHIELD);
    f.world.health.get_mut(f.foe).expect("health").hp = Fixed::from_int(100);
    let blow = land(&mut f.world, spell(f.hero, f.foe, 1_000, DamageKind::Pure));
    assert_eq!(blow.amount(DamageBasis::Raw), Damage::whole(1_000));
    assert_eq!(blow.amount(DamageBasis::AfterAmp), Damage::whole(1_070));
    assert_eq!(
        blow.amount(DamageBasis::AfterMitigation),
        Damage::whole(860)
    );
    assert_eq!(blow.amount(DamageBasis::HealthLost), Damage::whole(100));
}

#[test]
fn only_its_own_flag_keeps_spell_amplification_off_a_blow() {
    for (item, amplified) in [(ItemId::KAYA, 530), (PARTISANS_BRAND, 535)] {
        let mut f = duel(HeroId::LINA);
        if item == ItemId::KAYA {
            give_item(&mut f.world, f.hero, SlotId::of::<0>(), item);
            toughen(&mut f.world, f.foe);
        } else {
            wear(&mut f.world, f.hero, item);
        }
        for (flags, taken) in [
            (DamageFlags::NONE, amplified),
            (DamageFlags::NO_SPELL_AMPLIFICATION, 500),
            (DamageFlags::REFLECTION, amplified),
            (DamageFlags::HPLOSS, amplified),
        ] {
            let blow = spell(f.hero, f.foe, 500, DamageKind::Pure).with_flags(flags);
            assert_eq!(
                land(&mut f.world, blow).health_lost.to_int(),
                taken,
                "{item:?} with {flags:?}"
            );
        }
    }
}

#[test]
fn a_blow_at_an_attacks_share_takes_neither_partisans_brand_nor_a_veil() {
    let mut f = duel(HeroId::LINA);
    wear(&mut f.world, f.hero, PARTISANS_BRAND);
    lay_veil(&mut f.world, f.foe);
    let blow = spell(f.hero, f.foe, 1_000, DamageKind::Pure);
    // 1000 × 1.07 × 1.5 where it is a spell's.
    for (blow, taken) in [
        (blow, 1_605),
        (blow.at_share(8_000), 800),
        (blow.unamplified(), 1_000),
    ] {
        let landed = land(&mut f.world, blow);
        assert_eq!(landed.health_lost, Fixed::from_int(taken), "{:?}", blow.amp);
    }
}

/// The blow of `with` at the unit `act` names: plainly, and with its dealer's spells doubled and
/// that unit under a Veil.
fn plainly_and_amplified(
    hero: HeroId,
    with: Inflictor,
    act: impl Fn(&mut HeroTestFixture) -> Entity,
) -> [Landed; 2] {
    [false, true].map(|amplified| {
        let mut f = duel(hero);
        f.set_level_and_skills(f.hero, 20, [4, 4, 4, 3]);
        if amplified {
            double_spells(&mut f.world, f.hero);
        }
        toughen(&mut f.world, f.foe);
        let struck = act(&mut f);
        if amplified {
            lay_veil(&mut f.world, struck);
        }
        land_waiting(&mut f.world)
            .into_iter()
            .find(|blow| blow.inflictor == Some(with) && blow.target == struck)
            .unwrap_or_else(|| panic!("nothing of {with:?} landed"))
    })
}

fn assert_both_raise_it([plain, amplified]: [Landed; 2]) {
    let doubled = |basis| plain.amount(basis).percent(200);
    assert!(plain.health_lost > Fixed::ZERO);
    let dealt = DamageBasis::AfterAmp;
    assert_eq!(amplified.amount(dealt), doubled(dealt));
    let taken = DamageBasis::AfterMitigation;
    assert!(amplified.amount(taken) > doubled(taken));
}

fn assert_neither_raises_it([plain, amplified]: [Landed; 2]) {
    assert!(plain.health_lost > Fixed::ZERO);
    assert_eq!(amplified.health_lost, plain.health_lost);
}

/// Which effects of an attack are a spell's own blow, as Dota 7.42a (build 7029) has them: with
/// 31 % of spell amplification a beat of Orb of Venom goes from 8 to 10, Maim from 15 to 20 and
/// Predator from 25 to 33.
#[test]
fn spell_amplification_raises_orb_of_venom_maim_and_predator() {
    let orb = |f: &mut HeroTestFixture| {
        let item = ItemId::ORB_OF_VENOM;
        let laid = item_def(item)
            .and_then(|def| def.on_attack)
            .expect("it lays");
        let kind = ModifierKind::Laid {
            item,
            since: 0,
            potency: ItemPotency::FULL,
        };
        let with = Some(Inflictor::Item(item));
        let poison = Modifier::new(kind, Some(f.hero), with, Some(laid.ticks));
        f.world.tick = laid.beat_ticks;
        f.world.tick_laid_wave_b(f.foe, poison, laid, 0);
        f.foe
    };
    let maim = |f: &mut HeroTestFixture| {
        f.set_level_and_skills(f.hero, 20, [4; 5]);
        // One roll a tick.
        for _ in 0..200 {
            f.world.on_attack_landed_troll_warlord(f.hero, f.foe);
            if !f.world.hits.is_empty() {
                break;
            }
            f.step(1);
        }
        f.foe
    };
    let predator = |f: &mut HeroTestFixture| {
        let before = Fixed::from_int(2_500);
        f.world
            .on_attack_landed_viper(f.hero, f.foe, HitEffect::None, before);
        f.foe
    };
    let [venom, rage, bite] = [
        Inflictor::Item(ItemId::ORB_OF_VENOM),
        Inflictor::Ability(AbilityId::BERSERKERS_RAGE),
        Inflictor::Ability(AbilityId::PREDATOR),
    ];
    assert_both_raise_it(plainly_and_amplified(HeroId::SVEN, venom, orb));
    assert_both_raise_it(plainly_and_amplified(HeroId::TROLL_WARLORD, rage, maim));
    assert_both_raise_it(plainly_and_amplified(HeroId::VIPER, bite, predator));
}

/// Dota 7.42a (build 7029): 31 % of spell amplification makes 397 of 304, a Partisan's Brand 325.
#[test]
fn spell_amplification_raises_multishot() {
    let volley = |doubled: bool| {
        let mut f = HeroTestFixture::new(HeroId::DROW_RANGER, 400);
        f.set_level_and_skills(f.hero, 10, [4, 0, 4, 0]);
        if doubled {
            double_spells(&mut f.world, f.hero);
        }
        let aim = Target::Pos(f.pos(f.foe));
        f.cast(0, 2, aim);
        for _ in 0..60 {
            let events = f.world.step();
            if let Some(&arrow) = told(&events, f.foe, AbilityId::MULTISHOT).first() {
                return arrow;
            }
        }
        panic!("no arrow came to the foe");
    };
    let (plain, doubled) = (volley(false), volley(true));
    // Told in whole points, each rounded up.
    assert!(
        (2 * plain - 2..=2 * plain).contains(&doubled),
        "{plain} became {doubled}"
    );
}

/// Dota 7.42a (build 7029): with 31 % of spell amplification the magic around the struck goes from
/// 18 to 23, and what the struck loses to the attack and its bonus stays 89.
#[test]
fn gunpowder_gauntlets_burst_is_a_spells_and_their_bonus_on_the_struck_is_not() {
    let with = Inflictor::Item(GUNPOWDER_GAUNTLETS);
    let strike = |f: &mut HeroTestFixture| {
        wear(&mut f.world, f.hero, GUNPOWDER_GAUNTLETS);
        let bystander = f.spawn_seated(2, Team::Dire, HeroId::AXE, (300, 100));
        // An attack with no damage of its own splashes the bonus alone.
        f.world
            .on_attack_landed_neutral(f.hero, f.foe, Damage::ZERO, ItemPotency::FULL);
        bystander
    };
    assert_both_raise_it(plainly_and_amplified(HeroId::SVEN, with, strike));
    assert_neither_raises_it(plainly_and_amplified(HeroId::SVEN, with, |f| {
        strike(f);
        f.foe
    }));
}

/// Dota 7.42a (build 7029): 94 either way, inside the attack's own damage.
#[test]
fn witchbane_is_part_of_the_attack() {
    let with = Inflictor::Item(HEAVY_BLADE);
    assert_neither_raises_it(plainly_and_amplified(HeroId::SVEN, with, |f| {
        wear(&mut f.world, f.hero, HEAVY_BLADE);
        f.world
            .on_attack_landed_neutral(f.hero, f.foe, Damage::ZERO, ItemPotency::FULL);
        f.foe
    }));
}

/// Dota 7.42a (build 7029): rank 4 takes 50 off each unit it draws on, whatever its magic
/// resistance, Undying's spell amplification or a Veil of Discord.
#[test]
fn soul_rip_drains_the_same_through_amplification_and_resistance() {
    for doubled in [false, true] {
        let mut f = duel(HeroId::UNDYING);
        f.set_level_and_skills(f.hero, 20, [4, 4, 4, 3]);
        let drained = f.spawn_seated(2, Team::Dire, HeroId::AXE, (350, 0));
        if doubled {
            double_spells(&mut f.world, f.hero);
        }
        assert!(f.world.stats.get(drained).expect("stats").magic_resist > MagicResist::NONE);
        lay_veil(&mut f.world, drained);
        let aim = Target::Unit(wire_id(f.foe));
        assert!(
            f.world
                .cast_soul_rip(CastCx::at_level(f.hero, AbilityId::SOUL_RIP, 3, aim))
                .is_some()
        );
        let landed = land_waiting(&mut f.world);
        let drain = landed
            .iter()
            .find(|blow| blow.target == drained)
            .expect("it draws on the hero beside its target");
        assert_eq!(drain.health_lost, Fixed::from_int(50));
        assert!(drain.removal);
    }
}

/// Dota 7.42a (build 7029): 13 of Viper's 25 by an illusion that deals half.
#[test]
fn an_illusions_predator_bites_at_the_share_of_its_attacks() {
    let mut f = duel(HeroId::VIPER);
    f.set_level_and_skills(f.hero, 20, []);
    let illusion = illusion_of(
        &mut f,
        IllusionShares {
            dealt_bp: 5_000,
            taken_bp: 10_000,
        },
        true,
    );
    double_spells(&mut f.world, illusion);
    toughen(&mut f.world, f.foe);
    let mut bite = |by| {
        let before = Fixed::from_int(2_500);
        f.world
            .on_attack_landed_viper(by, f.foe, HitEffect::None, before);
        land_waiting(&mut f.world)[0].amount(DamageBasis::AfterAmp)
    };
    let (whole, half) = (bite(f.hero), bite(illusion));
    assert!(whole > Damage::ZERO);
    // Half of it, doubled by what spell amplification the illusion has.
    assert_eq!(half, whole);
}

/// Shadow Realm's damage is queued only as the attack that carries it lands.
#[test]
fn shadow_realms_bonus_takes_partisans_brand_and_what_a_thief_adds() {
    let bonus = |f: &mut HeroTestFixture| {
        let mut swing = spell(f.hero, f.foe, 50, DamageKind::Physical).at_share(rules::NOMINAL_BP);
        swing.credit = dotaoss_core::Credit::Attack;
        swing.spell = false;
        swing.attack = true;
        swing.pierces = true;
        swing.riders.shadow_realm = Some(200);
        f.world.landed.clear();
        f.world.resolve_single_hit_now(swing);
        let realm = Some(Inflictor::Ability(AbilityId::SHADOW_REALM));
        let mut landed = f.world.landed.drain(..);
        let bonus = landed.find(|blow| blow.inflictor == realm);
        bonus.expect("it landed").amount(DamageBasis::AfterAmp)
    };
    let mut willow = duel(HeroId::DARK_WILLOW);
    assert_eq!(bonus(&mut willow), Damage::whole(200));
    wear(&mut willow.world, willow.hero, PARTISANS_BRAND);
    assert_eq!(bonus(&mut willow), Damage::whole(214));

    let mut rubick = duel(HeroId::RUBICK);
    let thief = rubick.hero;
    rubick.set_level_and_skills(thief, 25, [4, 4, 4, 3, 1, 1, 1]);
    // His talent has stolen spells deal 30 % more.
    assert!(rubick.world.learn_talent(thief, TalentSlot::of::<6>()));
    rubick.step(1);
    let own = bonus(&mut rubick);
    let realm = AbilityId::SHADOW_REALM;
    assert!(rubick.world.grant_stolen_spell(thief, realm, 1, [0; 3]));
    let stolen = bonus(&mut rubick);
    assert_eq!(stolen, own.saturating_add(Damage::whole(60)));
}

/// A Noxious Plague's strike is one of the blows that land at once.
#[test]
fn a_blow_that_lands_at_once_takes_brain_drain() {
    let mut f = duel(HeroId::SILENCER);
    f.step(1);
    toughen(&mut f.world, f.foe);
    let raised_bp = f.world.brain_drain_damage_bp(f.hero);
    assert!(raised_bp > 0);
    let blow = spell(f.hero, f.foe, 1_000, DamageKind::Pure);
    let plain = land(&mut f.world, blow).health_lost;
    assert_eq!(plain, Fixed::from_int(1_000));
    let silence = ModifierKind::state(EffectId(1), ModFlags::SILENCED);
    let held = Modifier::from_delta(silence, Some(f.hero), None, Some(300));
    f.world.modifiers.put_raw(f.foe, held);
    let raised = land(&mut f.world, blow).health_lost;
    let expected = Damage::whole(1_000).basis_points(rules::NOMINAL_BP + raised_bp);
    assert_eq!(raised, expected.health());
}

/// Dota 7.42a (build 7029): a blow of 644 that Prickly made of 560 comes back as 779, one of 560
/// as 678.
#[test]
fn prickly_counts_in_what_a_blow_attempts_and_in_what_blade_mail_returns() {
    let mut f = duel(HeroId::BRISTLEBACK);
    f.set_level_and_skills(f.hero, 20, []);
    toughen(&mut f.world, f.foe);
    let foe = f.world.stats.get_mut(f.foe).expect("stats");
    foe.damage_return_pct = 50;
    let blow = spell(f.hero, f.foe, 1_000, DamageKind::Pure);
    let front = land(&mut f.world, blow);
    assert_eq!(front.amount(DamageBasis::AfterAmp), Damage::whole(1_000));
    let ahead = f.mid - Vec2::from_ints(500, 0);
    face_toward(&mut f.world, f.hero, ahead);
    let prickly = f.world.prickly_amp_milli(f.hero, f.foe);
    assert!(prickly > 0);
    let behind = land(&mut f.world, blow);
    let attempted = Damage::whole(1_000).ratio(i64::from(100_000 + prickly), 100_000);
    assert_eq!(behind.amount(DamageBasis::Raw), Damage::whole(1_000));
    assert_eq!(behind.amount(DamageBasis::AfterAmp), attempted);
    assert_eq!(behind.health_lost, attempted.health());
    f.world.return_active_damage(&[behind]);
    let returned = f.world.hits.pop_back().expect("Blade Mail strikes back");
    assert_eq!(returned.amount, attempted.percent(50));
}

#[test]
fn rabble_rouser_raises_a_wild_creeps_blow_whatever_its_flags() {
    let mut f = duel(HeroId::ENCHANTRESS);
    f.set_level_and_skills(f.hero, 10, []);
    let creep = f.world.spawn_neutral(
        NeutralKind::CentaurKhan,
        f.mid + Vec2::from_ints(400, 0),
        0,
        0,
    );
    f.step(1);
    toughen(&mut f.world, f.foe);
    for flags in [
        DamageFlags::NONE,
        DamageFlags::NO_SPELL_AMPLIFICATION,
        DamageFlags::REFLECTION,
        DamageFlags::HPLOSS,
    ] {
        let blow = spell(creep, f.foe, 500, DamageKind::Pure).with_flags(flags);
        assert_eq!(
            land(&mut f.world, blow).health_lost,
            Fixed::from_int(700),
            "{flags:?}"
        );
    }
}

/// A burn is laid by a cast and beats long after it, so it has to carry what the cast was. An echo
/// also halves how long it lasts: here to one beat and a half.
#[test]
fn a_burn_an_echoed_cast_lays_beats_at_the_echos_strength() {
    for (origin, beat) in [
        (CastOrigin::Primary, 100),
        (CastOrigin::Echo { potency_pct: 50 }, 50),
        (CastOrigin::Soulbound { bonus_pct: 20 }, 120),
    ] {
        let mut f = duel(HeroId::MORPHLING);
        let ability = AbilityId::VENOMOUS_GALE;
        let burn = ModifierKind::periodic(
            EffectId::VENOMANCER_VENOMOUS_GALE,
            Period::SECOND,
            100,
            DamageKind::Pure,
            false,
            true,
            f.world.tick,
            PeriodicStats::of(StatDelta::ZERO),
            ModFlags::NONE,
        );
        f.world.cast_origin = Some((f.hero, ability, origin));
        f.world
            .apply_ability_mod(f.foe, burn, Some(f.hero), ability, Some(90));
        f.world.cast_origin = None;
        let mut beats = Vec::new();
        for _ in 0..40 {
            let events = f.world.step();
            beats.extend(told(&events, f.foe, ability));
        }
        assert_eq!(beats, [beat], "{origin:?}");
    }
}

/// Its strikes keep their own clock, apart from the beats of other burns.
#[test]
fn a_soulbound_thunder_strike_keeps_its_bonus_in_every_strike() {
    let strikes = |origin| {
        let mut f = HeroTestFixture::new(HeroId::DISRUPTOR, 300);
        f.set_level_and_skills(f.hero, 8, [4, 0, 0, 0]);
        let (hero, ability) = (f.hero, AbilityId::THUNDER_STRIKE);
        let aim = Target::Unit(wire_id(f.foe));
        f.world
            .within_cast_of(hero, Inflictor::Ability(ability), origin, |world| {
                assert!(
                    world
                        .cast_thunder_strike(CastCx::at_level(
                            hero,
                            AbilityId::THUNDER_STRIKE,
                            3,
                            aim
                        ))
                        .is_some()
                );
            });
        let mut taken = Vec::new();
        for _ in 0..8 * rules::TICKS_PER_SECOND {
            let events = f.world.step();
            taken.extend(told(&events, f.foe, ability));
        }
        taken
    };
    let plain = strikes(CastOrigin::Primary);
    let bound = strikes(CastOrigin::Soulbound { bonus_pct: 20 });
    assert!(plain.len() > 1);
    assert_eq!(bound.len(), plain.len());
    for (bound, plain) in bound.into_iter().zip(plain) {
        // Told in whole points, each rounded up.
        let raised = plain * 6 / 5;
        assert!(
            (raised - 1..=raised + 1).contains(&bound),
            "{plain} became {bound}"
        );
    }
}

#[test]
fn a_raptors_dive_takes_no_amplification_of_its_masters() {
    let taken = |kaya: bool| {
        let mut f = HeroTestFixture::new(HeroId::BEASTMASTER, 260);
        if kaya {
            give_item(&mut f.world, f.hero, SlotId::of::<0>(), ItemId::KAYA);
        }
        f.set_level_and_skills(f.hero, 20, [0, 0, 4, 0]);
        assert!(
            f.world
                .cast_summon_raptor(CastCx::at_level(
                    f.hero,
                    AbilityId::SUMMON_RAPTOR,
                    3,
                    Target::None
                ))
                .is_some()
        );
        for _ in 0..240 {
            let events = f.world.step();
            if let Some(&dive) = told(&events, f.foe, HAWK_DIVE).first() {
                return dive;
            }
        }
        panic!("the raptor never dived");
    };
    assert_eq!(taken(true), taken(false));
}

#[test]
fn witchcrafts_spirits_take_their_mistress_amplification() {
    let taken = |brand: bool| {
        let mut f = HeroTestFixture::new(HeroId::DEATH_PROPHET, 300);
        // Of the 120 that her attack averages at this level a spirit deals 42 exactly.
        f.set_level_and_skills(f.hero, 20, []);
        if brand {
            wear(&mut f.world, f.hero, PARTISANS_BRAND);
        }
        push_attack_hit(&mut f.world, f.hero, f.foe, 1);
        for _ in 0..90 {
            f.world.tick_death_prophet();
            toughen(&mut f.world, f.foe);
            if let Some(spirit) = land_waiting(&mut f.world).first() {
                return spirit.amount;
            }
        }
        panic!("no spirit came to the foe");
    };
    let (plain, raised) = (taken(false), taken(true));
    assert!(plain > 0);
    assert_eq!(raised, Damage::whole(plain).basis_points(10_700).ceil());
}

#[test]
fn a_shield_absorbs_before_what_its_bearer_takes_off_a_blow() {
    let enrage = |f: &mut HeroTestFixture| {
        f.world.stats.get_mut(f.foe).expect("stats").damage_taken_bp = 2_000;
    };
    let veil = |f: &mut HeroTestFixture| {
        f.world
            .stats
            .get_mut(f.foe)
            .expect("stats")
            .spell_amp_taken_pct = 18;
    };
    // (1000 - 210) × 0.2, and × 1.18.
    let [plain, cut, shielded, both] = four_ways(HeroId::LINA, DamageKind::Pure, enrage);
    assert_eq!(
        [plain, cut, shielded, both].map(Fixed::to_int),
        [1_000, 200, 790, 158]
    );
    let [_, raised, _, both] = four_ways(HeroId::LINA, DamageKind::Pure, veil);
    assert_eq!([raised, both].map(Fixed::to_int), [1_180, 933]);
}

#[test]
fn stone_gaze_retribution_and_counter_helix_act_before_a_shield() {
    let state = |effect| ModifierKind::state(effect, ModFlags::NONE);
    let stone = |f: &mut HeroTestFixture| {
        let held =
            Modifier::from_delta(state(EffectId::STONE_GAZE_STONE), Some(f.hero), None, None);
        f.world.modifiers.put_raw(f.foe, held);
    };
    let retribution = |f: &mut HeroTestFixture| {
        let tracked = state(EffectId::RETRIBUTION_TRACKER);
        let held = Modifier::from_delta(tracked, Some(f.hero), None, None);
        f.world.modifiers.put_raw(f.foe, held);
    };
    let helix = |f: &mut HeroTestFixture| {
        let weakness = ModifierKind::CounterHelixDamageReduction { stacks: 5 };
        let held = Modifier::new(weakness, Some(f.foe), None, Some(300));
        f.world.modifiers.put_raw(f.hero, held);
    };
    let ways = [
        (
            "Stone Gaze",
            four_ways(HeroId::MEDUSA, DamageKind::Physical, stone),
        ),
        (
            "Retribution",
            four_ways(HeroId::VENGEFUL_SPIRIT, DamageKind::Pure, retribution),
        ),
        (
            "Counter Helix",
            four_ways(HeroId::SLARDAR, DamageKind::Physical, helix),
        ),
    ];
    for (name, [plain, changed, shielded, both]) in ways {
        assert_eq!(plain, Fixed::from_int(1_000), "{name}");
        assert_eq!(shielded, Fixed::from_int(790), "{name}");
        assert_ne!(changed, plain, "{name}");
        assert_eq!(both, changed - Fixed::from_int(SHIELD), "{name}");
    }
}

/// The shield pays for the whole blow, not for what the block would have left of it.
/// Dota 7.42a (build 7029): of 1000 pure at 15 % an Aphotic Shield's bearer loses 672, and Blade
/// Mail returns the same with an Ink Trail as without.
#[test]
fn ink_trail_cuts_what_a_shield_leaves_and_nothing_of_what_the_blow_attempts() {
    let trail = |f: &mut HeroTestFixture| {
        let ink = ModifierKind::state(EffectId::INK_TRAIL_DEBUFF, ModFlags::NONE);
        let held = Modifier::from_delta(ink, Some(f.foe), None, Some(300));
        f.world.modifiers.put_raw(f.hero, held);
    };
    // 5.5 % at level 1: 790 × 0.945 = 746.55 -> 747 whole points.
    let [plain, cut, shielded, both] = four_ways(HeroId::LINA, DamageKind::Pure, trail);
    assert_eq!(
        [plain, cut, shielded, both].map(Fixed::to_int),
        [1_000, 945, 790, 747]
    );
    let mut f = duel(HeroId::LINA);
    trail(&mut f);
    let blow = land(&mut f.world, spell(f.hero, f.foe, 1_000, DamageKind::Pure));
    assert_eq!(blow.amount(DamageBasis::AfterAmp), Damage::whole(1_000));
}

/// Dota's behaviour is wrong here: a spell's barrier stops such a blow and is none the less for it.
#[test]
fn a_blow_of_less_than_a_point_is_paid_for_by_the_shield_that_stops_it() {
    let mut f = duel(HeroId::LINA);
    let (hero, foe) = (f.hero, f.foe);
    shield(&mut f.world, foe, 10);
    let blow = spell(hero, foe, 0, DamageKind::Pure);
    let sliver = Hit {
        amount: Damage::whole(3).ratio(1, 4),
        ..blow
    };
    for _ in 0..4 {
        let landed = land(&mut f.world, sliver);
        assert_eq!(landed.amount(DamageBasis::HealthLost), Damage::ZERO);
    }
    assert_eq!(shield_left(&f.world, foe), Some(7));
}

#[test]
fn a_shield_absorbs_before_flesh_heaps_block() {
    let mut f = duel(HeroId::LINA);
    shield(&mut f.world, f.foe, SHIELD);
    let block = ModifierKind::MeatShield { amount: 26 };
    f.world
        .modifiers
        .put_raw(f.foe, Modifier::new(block, None, None, Some(300)));
    let blow = land(&mut f.world, spell(f.hero, f.foe, 100, DamageKind::Pure));
    assert_eq!(blow.health_lost, Fixed::ZERO);
    assert_eq!(shield_left(&f.world, f.foe), Some(110));
}

#[test]
fn a_safety_bubble_absorbs_before_what_its_bearer_takes_off_a_blow() {
    let mut f = duel(HeroId::LINA);
    wear(&mut f.world, f.foe, SAFETY_BUBBLE);
    f.world.stats.get_mut(f.foe).expect("stats").damage_taken_bp = 2_000;
    let blow = land(&mut f.world, spell(f.hero, f.foe, 1_000, DamageKind::Pure));
    // (1000 - 125) × 0.2, as Ursa takes under Enrage.
    assert_eq!(blow.health_lost, Fixed::from_int(175));
}

struct IllusionShares {
    dealt_bp: i32,
    taken_bp: i32,
}

/// An illusion of the hero, or of the foe.
fn illusion_of(f: &mut HeroTestFixture, shares: IllusionShares, of_hero: bool) -> Entity {
    let of = if of_hero { f.hero } else { f.foe };
    let illusion = f
        .world
        .spawn_illusion(IllusionSpec {
            owner: of,
            template_unit: of,
            pos: f.mid + Vec2::from_ints(0, 200),
            facing: Angle::default(),
            dealt_bp: shares.dealt_bp,
            taken_bp: shares.taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("an illusion");
    f.world.settle();
    illusion
}

/// An illusion of the foe under a Safety Bubble, that takes `taken_bp` of each blow.
fn bubbled_illusion(f: &mut HeroTestFixture, taken_bp: i32) -> Entity {
    wear(&mut f.world, f.foe, SAFETY_BUBBLE);
    let shares = IllusionShares {
        dealt_bp: 3_300,
        taken_bp,
    };
    let illusion = illusion_of(f, shares, false);
    toughen(&mut f.world, illusion);
    illusion
}

/// An illusion takes three times the blow, and its bubble absorbs of that.
#[test]
fn an_illusions_bubble_absorbs_what_the_illusion_would_take() {
    // Pure damage, what the illusion loses with its bubble whole, and with it spent.
    for (amount, first, second) in [(60, 55, 180), (100, 175, 300), (300, 775, 900)] {
        let mut f = duel(HeroId::LINA);
        let illusion = bubbled_illusion(&mut f, 30_000);
        for taken in [first, second] {
            let blow = land(
                &mut f.world,
                spell(f.hero, illusion, amount, DamageKind::Pure),
            );
            assert_eq!(blow.amount, taken, "{amount} pure");
        }
    }
}

#[test]
fn an_illusions_bubble_tells_what_it_absorbed_to_the_point() {
    let ignores = DamageFlags::IGNORE_INCOMING_AMP;
    // What the illusion takes of a blow, the blow, its flags, what the bubble's 125 absorb and
    // what is lost.
    for (taken_bp, amount, flags, absorbed, lost) in [
        (30_000, 60, DamageFlags::NONE, 125, (55, 1)),
        (30_000, 10, DamageFlags::NONE, 30, (0, 1)),
        (35_000, 61, DamageFlags::NONE, 125, (89, 1)),
        (30_000, 60, ignores, 60, (0, 1)),
        (30_000, 200, ignores, 125, (75, 1)),
    ] {
        let mut f = duel(HeroId::LINA);
        let illusion = bubbled_illusion(&mut f, taken_bp);
        let blow = spell(f.hero, illusion, amount, DamageKind::Pure).with_flags(flags);
        let landed = land(&mut f.world, blow);
        let what = format!("{amount} at {taken_bp} with {flags:?}");
        assert_eq!(landed.barrier_absorbed, Damage::whole(absorbed), "{what}");
        assert_eq!(
            landed.health_lost,
            Fixed::from_ratio(lost.0, lost.1),
            "{what}"
        );
    }
}

fn went_off(f: &HeroTestFixture, bearer: Entity) -> bool {
    f.has_modifier(bearer, |held| held.kind == ModifierKind::ComboBreaker)
}

/// An ally of Oracle's under a False Promise, with an Aeon Disk and so much of 5000 health.
fn promised(hp: i32) -> (HeroTestFixture, Entity) {
    let mut f = duel(HeroId::ORACLE);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (100, 0));
    give_item(&mut f.world, ally, SlotId::of::<2>(), ItemId::AEON_DISK);
    assert!(
        f.world
            .cast_false_promise(CastCx::at_level(
                f.hero,
                AbilityId::FALSE_PROMISE,
                0,
                Target::Unit(wire_id(ally))
            ))
            .is_some()
    );
    toughen(&mut f.world, ally);
    f.world.health.get_mut(ally).expect("health").hp = Fixed::from_int(hp);
    (f, ally)
}

/// Dota 7.42a (build 7029): 600 at 60 % of the health set it off, 1500 at full health do not, and
/// the promise keeps all of either.
#[test]
fn aeon_disk_answers_a_blow_false_promise_defers_by_the_health_it_leaves() {
    for (hp, amount, goes_off) in [
        (1_200, 600, true),
        (3_000, 600, true),
        (5_000, 1_500, false),
    ] {
        let (mut f, ally) = promised(hp);
        let blow = land(&mut f.world, spell(f.foe, ally, amount, DamageKind::Pure));
        assert_eq!(blow.health_lost, Fixed::ZERO);
        assert_eq!(went_off(&f, ally), goes_off, "{amount} at {hp}");
        let ledger = f
            .world
            .modifiers
            .promise_ledger(ally)
            .expect("the promise holds");
        assert_eq!(ledger.lethal_damage, i64::from(Fixed::from_int(amount).raw));
    }
}

/// Dota 7.42a (build 7029): 1500 deferred at a full 3570 take 1071 as the promise ends.
#[test]
fn aeon_disk_stops_what_a_false_promise_settles_at_its_threshold() {
    let (mut f, ally) = promised(5_000);
    let deferred = land(&mut f.world, spell(f.foe, ally, 2_000, DamageKind::Pure));
    assert_eq!(deferred.health_lost, Fixed::ZERO);
    let settlement = Hit {
        spell: false,
        ..spell(f.foe, ally, 2_000, DamageKind::Pure)
    }
    .with_removal(true)
    .unamplified()
    .with_effect(HitEffect::PromiseSettlement);
    let settled = land(&mut f.world, settlement);
    assert_eq!(settled.health_lost, Fixed::from_int(1_500));
    assert!(went_off(&f, ally));
}

#[test]
fn false_promise_heart_carrier_keeps_dirty_stats_in_sync() {
    let mut f = duel(HeroId::ORACLE);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (100, 0));
    give_item(&mut f.world, ally, SlotId::of::<2>(), ItemId::HEART);
    f.step(1);
    let max_hp = f.world.stats.get(ally).expect("stats").max_hp;
    f.world.health.get_mut(ally).expect("health").hp = Fixed::from_int(max_hp.to_int() / 2);
    f.step(1);
    assert!(
        f.world
            .cast_false_promise(CastCx::at_level(
                f.hero,
                AbilityId::FALSE_PROMISE,
                0,
                Target::Unit(wire_id(ally))
            ))
            .is_some()
    );
    let frozen_whole = f.hp(ally).to_int();
    // Each tick runs incremental derived-stat verification (`run_test_invariants`).
    f.step(60);
    assert_eq!(f.hp(ally).to_int(), frozen_whole);
    assert!(f.world.alive(ally));
    // Settle the 7.0s R1 False Promise and confirm banked doubled regen heals the carrier.
    f.step(160);
    assert!(!f.has_effect(ally, EffectId::ORACLE_FALSE_PROMISE));
    assert!(f.hp(ally).to_int() > frozen_whole);
}

#[test]
fn false_promise_regen_never_drops_sub_one_hp_living_unit_to_zero() {
    let mut f = duel(HeroId::ORACLE);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (100, 0));
    assert!(
        f.world
            .cast_false_promise(CastCx::at_level(
                f.hero,
                AbilityId::FALSE_PROMISE,
                0,
                Target::Unit(wire_id(ally))
            ))
            .is_some()
    );
    let half = Fixed {
        raw: Fixed::ONE.raw / 2,
    };
    f.world.health.get_mut(ally).expect("health").hp = half;
    let gained = crate::game::systems::restoration::heal_scaled(
        ally,
        crate::game::systems::restoration::Gain {
            amount: half,
            redirected: Fixed::ZERO,
        },
        None,
        &f.world.stats,
        &mut f.world.health,
        &mut f.world.modifiers,
    );
    assert_eq!(gained, Fixed::ZERO);
    assert!(f.world.alive(ally));
    assert_eq!(f.hp(ally), Fixed { raw: 1 });
    let ledger = f
        .world
        .modifiers
        .promise_ledger(ally)
        .expect("promise ledger");
    assert_eq!(ledger.healing, i64::from(Fixed::ONE.raw));
}

/// Dota 7.42a (build 7029): under Borrowed Time it goes off where the heal ends below 70 % of the
/// health, and neither at full health nor where the heal lifts it above.
#[test]
fn aeon_disk_under_borrowed_time_answers_by_the_health_the_blow_heals_to() {
    // Percentages of the health it has at most: before the blow, and the blow.
    for (before, blow, goes_off) in [(60, 5, true), (60, 20, false), (100, 40, false)] {
        let mut f = HeroTestFixture::new(HeroId::LINA, 300);
        give_item(&mut f.world, f.foe, SlotId::of::<1>(), ItemId::AEON_DISK);
        let borrowed = ModifierKind::state(EffectId::BORROWED_TIME, ModFlags::NONE);
        let held = Modifier::from_delta(borrowed, Some(f.foe), None, Some(300));
        f.world.modifiers.put_raw(f.foe, held);
        let max = f.world.stats.get(f.foe).expect("stats").max_hp;
        let share = |percent| Damage::fixed(max).percent(percent).health();
        f.world.health.get_mut(f.foe).expect("health").hp = share(before);
        let mut heals = spell(f.hero, f.foe, 0, DamageKind::Pure);
        heals.amount = Damage::fixed(share(blow));
        assert_eq!(land(&mut f.world, heals).health_lost, Fixed::ZERO);
        let healed = (share(before) + share(blow)).min(max);
        assert_eq!(f.hp(f.foe), healed, "{blow} % at {before} %");
        assert_eq!(went_off(&f, f.foe), goes_off, "{blow} % at {before} %");
    }
}

/// Gives `unit` fresh Infused Raindrops, past the cooldown a new one comes with.
fn give_raindrops(world: &mut World, unit: Entity) {
    let owner = *world.owner.get(unit).expect("owned");
    give_item(world, unit, owner, RAINDROPS);
    let bag = world.inventory.get_mut(unit).expect("bag");
    let fresh = bag.slots.iter_mut().flatten().last().expect("the drops");
    fresh.cooldown = 0;
}

/// A foe with so many Infused Raindrops.
fn under_raindrops(copies: usize) -> HeroTestFixture {
    let mut f = duel(HeroId::LINA);
    for _ in 0..copies {
        give_raindrops(&mut f.world, f.foe);
    }
    f
}

fn raindrops(f: &HeroTestFixture) -> Vec<(u8, u32)> {
    let bag = f.world.inventory.get(f.foe).expect("bag");
    let held = bag.slots.iter().flatten();
    held.map(|stack| (stack.charges, stack.cooldown)).collect()
}

/// Which of so many magical blows of one tick lose 120 to a block.
fn blocked_of(f: &mut HeroTestFixture, blows: usize) -> Vec<bool> {
    toughen(&mut f.world, f.foe);
    let resist = f.world.stats.get(f.foe).expect("stats").magic_resist;
    let resisted = |amount| Damage::whole(amount).resisted(resist);
    let blow = spell(f.hero, f.foe, 400, DamageKind::Magical);
    let mut hits = std::iter::repeat_n(blow, blows).collect();
    f.world.landed.clear();
    f.world.settle_hit_queue(&mut hits);
    let landed = f.world.landed.drain(..);
    landed
        .map(|blow| {
            let taken = blow.amount(DamageBasis::AfterMitigation);
            assert!(
                taken == resisted(400) || taken == resisted(280),
                "{taken:?}"
            );
            taken == resisted(280)
        })
        .collect()
}

/// Dota 7.42a (build 7029): of three blows of a tick the first takes 202, the others 289 each.
#[test]
fn two_infused_raindrops_block_one_blow_of_a_tick() {
    let mut f = under_raindrops(2);
    assert_eq!(blocked_of(&mut f, 3), [true, false, false]);
    let wait = 7 * rules::TICKS_PER_SECOND;
    assert_eq!(raindrops(&f), [(5, wait), (6, wait)]);
    f.step(wait);
    assert_eq!(blocked_of(&mut f, 3), [true, false, false]);
}

/// Dota 7.42a (build 7029): one bought during the wait blocks nothing until it is over.
#[test]
fn infused_raindrops_picked_up_while_others_wait_block_nothing() {
    let mut f = under_raindrops(1);
    assert_eq!(blocked_of(&mut f, 1), [true]);
    // The one that blocked is dropped, and a fresh one comes in its place.
    f.world.inventory.get_mut(f.foe).expect("bag").slots[0] = None;
    give_raindrops(&mut f.world, f.foe);
    assert_eq!(blocked_of(&mut f, 1), [false]);
    assert_eq!(raindrops(&f), [(6, 0)]);
    f.step(7 * rules::TICKS_PER_SECOND);
    assert_eq!(blocked_of(&mut f, 1), [true]);
}

/// Dota 7.42a (build 7029): it leaves, and the other waits all the same.
#[test]
fn infused_raindrops_spent_on_their_last_charge_leave_the_others_waiting() {
    let mut f = under_raindrops(2);
    let bag = f.world.inventory.get_mut(f.foe).expect("bag");
    bag.slots[0].as_mut().expect("the first").charges = 1;
    assert_eq!(blocked_of(&mut f, 3), [true, false, false]);
    assert_eq!(raindrops(&f), [(6, 7 * rules::TICKS_PER_SECOND)]);
}

/// Dota 7.42a (build 7029): 3.5 s instead of 7 with 150 intelligence.
#[test]
fn eureka_shortens_the_wait_of_infused_raindrops() {
    let mut f = HeroTestFixture::new(HeroId::TINKER, 300);
    f.set_level_and_skills(f.hero, 20, [4, 4, 4, 3]);
    give_raindrops(&mut f.world, f.hero);
    let cut = f.world.eureka_item_cdr_pct(f.hero);
    assert!(cut > 0);
    land(&mut f.world, spell(f.foe, f.hero, 400, DamageKind::Magical));
    let bag = f.world.inventory.get(f.hero).expect("bag");
    let wait = bag.slots[0].as_ref().expect("the drops").cooldown;
    let whole = 7 * rules::TICKS_PER_SECOND;
    assert_eq!(wait, whole * (100 - cut as u32) / 100);
    assert_eq!(wait, f.world.item_cooldown(f.hero, RAINDROPS));
}

#[test]
fn a_returning_requiem_line_heals_by_its_raw_damage_through_a_shield() {
    let mut f = duel(HeroId::SHADOW_FIEND);
    give_item(&mut f.world, f.hero, SlotId::of::<0>(), ItemId::KAYA);
    toughen(&mut f.world, f.foe);
    shield(&mut f.world, f.foe, SHIELD);
    f.world.health.get_mut(f.hero).expect("health").hp = Fixed::from_int(100);
    let fear = Fear {
        first: 0,
        line: 0,
        most: 0,
        tear_pct: 0,
    };
    let line = spell(f.hero, f.foe, 80, DamageKind::Magical).with_effect(HitEffect::Requiem {
        level: 0,
        fear,
        heal_pct: 100,
        line: None,
    });
    assert_eq!(land(&mut f.world, line).health_lost, Fixed::ZERO);
    assert_eq!(f.hp(f.hero), Fixed::from_int(180));
}

#[test]
fn noxious_plague_beats_every_quarter_of_a_second_for_its_exact_share() {
    let mut f = HeroTestFixture::new(HeroId::VENOMANCER, 200);
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 3]);
    let missile = f.world.cast_noxious_plague(CastCx::at_level(
        f.hero,
        AbilityId::NOXIOUS_PLAGUE,
        2,
        Target::Unit(wire_id(f.foe)),
    ));
    assert!(missile.is_some());
    let plague = EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY;
    let mut landed = None;
    let mut beats = Vec::new();
    for tick in 0..120 {
        let events = f.world.step();
        if landed.is_none() && f.has_effect(f.foe, plague) {
            landed = Some(tick);
        }
        let told = told(&events, f.foe, AbilityId::NOXIOUS_PLAGUE);
        beats.extend(
            told.into_iter()
                .map(|taken| (tick - landed.expect("landed"), taken)),
        );
    }
    let ticks: Vec<i32> = beats.iter().map(|&(tick, _)| tick).collect();
    // The impact and the first beat land together, then eight ticks and seven by turns.
    assert_eq!(ticks[..8], [0, 0, 8, 15, 23, 30, 38, 45]);
    let share = f
        .world
        .stats
        .get(f.foe)
        .expect("stats")
        .max_hp
        .mul_ratio(1, 100);
    let resisted =
        Damage::fixed(share).resisted(f.world.stats.get(f.foe).expect("stats").magic_resist);
    assert!(
        beats[1..]
            .iter()
            .all(|&(_, taken)| taken == resisted.ceil())
    );
}

/// The Plague a Soulbind copies spreads as the copy it is: Grimstroke's talent raises all of it.
#[test]
fn a_copied_noxious_plague_spreads_at_the_strength_of_its_copy() {
    let spread = |origin| {
        let mut f = HeroTestFixture::new(HeroId::VENOMANCER, 200);
        f.set_level_and_skills(f.hero, 18, [0, 0, 0, 3]);
        let next = f.spawn_seated(3, Team::Dire, HeroId::PUDGE, (200, 260));
        let (hero, ability) = (f.hero, AbilityId::NOXIOUS_PLAGUE);
        let aim = Target::Unit(wire_id(f.foe));
        f.world
            .within_cast_of(hero, Inflictor::Ability(ability), origin, |world| {
                assert!(
                    world
                        .cast_noxious_plague(CastCx::at_level(
                            hero,
                            AbilityId::NOXIOUS_PLAGUE,
                            2,
                            aim
                        ))
                        .is_some()
                );
            });
        for _ in 0..200 {
            let events = f.world.step();
            if let Some(&beat) = told(&events, next, ability).last() {
                return beat;
            }
        }
        panic!("it never spread");
    };
    let plain = spread(CastOrigin::Primary);
    let bound = spread(CastOrigin::Soulbound { bonus_pct: 50 });
    let raised = plain * 3 / 2;
    assert!(
        (raised - 1..=raised + 1).contains(&bound),
        "{plain} became {bound}"
    );
}

/// Its `projectile_speed` of 1200 takes it over 40 units a tick, from the tick it sets off in to the
/// hull (24) of the one it flies to.
#[test]
fn a_dispelled_noxious_plague_flies_to_its_next_victim() {
    for (distance, flight) in [(260, 5), (450, 10), (700, 16)] {
        let mut f = HeroTestFixture::new(HeroId::VENOMANCER, 200);
        f.set_level_and_skills(f.hero, 18, [0, 0, 0, 3]);
        let next = f.spawn_seated(3, Team::Dire, HeroId::PUDGE, (200, distance));
        let foe_at = f.pos(f.foe);
        f.world.transform.get_mut(next).expect("stands").pos =
            foe_at + Vec2::from_ints(0, distance);
        for unit in [f.foe, next] {
            let still = Modifier::new(ModifierKind::Stunned, None, None, Some(300));
            f.world.apply_modifier(ApplyCtx::fixed(unit), still);
        }
        assert!(
            f.world
                .cast_noxious_plague(CastCx::at_level(
                    f.hero,
                    AbilityId::NOXIOUS_PLAGUE,
                    2,
                    Target::Unit(wire_id(f.foe))
                ))
                .is_some()
        );
        let plague = EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY;
        while !f.has_effect(f.foe, plague) {
            f.step(1);
        }
        f.world.dispel(
            f.foe,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        let mut flown = 0;
        while !f.has_effect(next, plague) {
            f.step(1);
            flown += 1;
            assert!(flown < 30, "it never came over {distance} units");
        }
        assert_eq!(flown, flight, "{distance} units");
    }
}

#[test]
fn nethertoxin_burns_on_for_half_a_second_past_the_pool() {
    let mut f = HeroTestFixture::new(HeroId::VIPER, 350);
    f.set_level_and_skills(f.hero, 15, [0, 4, 0, 0]);
    let foe_at = f.pos(f.foe);
    assert!(
        f.world
            .cast_nethertoxin(CastCx::at_level(
                f.hero,
                AbilityId::NETHERTOXIN,
                3,
                Target::Pos(foe_at)
            ))
            .is_some()
    );
    let toxin = EffectId::VIPER_NETHERTOXIN;
    let mut stood = 0;
    while !f.has_effect(f.foe, toxin) {
        f.step(1);
        stood += 1;
        assert!(stood < 90, "the pool never reached the foe");
    }
    // Out of the pool on the fortieth tick of it, as the live victim was.
    let (mut beats, mut held) = (Vec::new(), 1);
    for tick in 1..=70 {
        if tick == 40 {
            f.world.transform.get_mut(f.foe).expect("stands").pos =
                foe_at + Vec2::from_ints(0, 1_500);
        }
        let events = f.world.step();
        let told = told(&events, f.foe, AbilityId::NETHERTOXIN);
        beats.extend(told.into_iter().map(|_| tick));
        held += usize::from(f.has_effect(f.foe, toxin));
    }
    assert_eq!(beats, [15, 30, 45]);
    assert_eq!(
        held, 55,
        "forty ticks in the pool and half a second after it"
    );
}
