//! How a blow lands: the amplification it takes, the stages it goes through and what steps in
//! before the health. The expected numbers are Dota 7.42a's (build 7029).

use dotaoss_core::{
    Damage, DamageFlags, ModFlags, ModifierKind, NeutralKind, PeriodicStats, StatDelta,
    item_by_key, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, SlotId, Target,
    Vec2,
};

use crate::game::systems::hitting::PARTISANS_BRAND;
use crate::game::tests::support::{HeroTestFixture, give_item, push_attack_hit};
use crate::game::{CastOrigin, Entity, Event, Hit, ItemStack, Landed, NeutralSlot, World, wire_id};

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

fn spell(source: Entity, target: Entity, amount: i32, kind: DamageKind) -> Hit {
    let inflictor = Some(Inflictor::Ability(AbilityId::DRAGON_SLAVE));
    Hit::spell_damage(Some(source), inflictor, target, amount, kind)
}

/// Lands one blow at once.
fn land(world: &mut World, blow: Hit) -> Landed {
    world.landed.clear();
    world.resolve_single_hit_now(blow);
    world.landed.pop_front().expect("the blow landed")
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
            rules::TICKS_PER_SECOND as u16,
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
                assert!(world.cast_thunder_strike(hero, 3, aim));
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
        assert!(f.world.cast_summon_raptor(f.hero, 3));
        for _ in 0..240 {
            let events = f.world.step();
            if let Some(&dive) = told(&events, f.foe, AbilityId::SUMMON_RAPTOR).first() {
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
        f.set_level_and_skills(f.hero, 25, []);
        if brand {
            wear(&mut f.world, f.hero, PARTISANS_BRAND);
        }
        push_attack_hit(&mut f.world, f.hero, f.foe, 1);
        for _ in 0..90 {
            let events = f.world.step();
            if let Some(&spirit) = told(&events, f.foe, AbilityId::WITCHCRAFT).first() {
                return spirit;
            }
        }
        panic!("no spirit came to the foe");
    };
    let (plain, raised) = (taken(false), taken(true));
    assert!(plain > 0);
    assert_eq!(raised, Damage::whole(plain).basis_points(10_700).ceil());
}
