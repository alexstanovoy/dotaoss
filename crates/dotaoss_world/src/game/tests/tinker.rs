//! Internal simulation tests for Tinker (`npc_dota_hero_tinker`).
//!
//! Behavioral gameplay coverage lives in `crates/dotaoss_scenarios/tests/heroes_s_z/tinker.rs`.
//! This file keeps only tests that construct isolated single-bot internal `MarchBench` geometry to
//! verify sub-radius unwidened collision/splash invariants unreachable over the network protocol.

use dotaoss_proto::{EffectId, Fixed, HeroId, ItemId, Target, Team, Vec2};

use crate::game::Entity;

use super::support::{
    HeroTestFixture, full_mana, give_item_slot, grant_scepter, spawn_creep, stats_of,
};

const MARCH: u8 = 1;

/// A level 6 Tinker carrying a Chasm Stone and a Scepter. What one bot does is tested on a copy
/// of a real one laid by hand, with the wave that let it go cleared away.
struct MarchBench {
    fx: HeroTestFixture,
    /// The AoE bonus the stone gives.
    bonus: i32,
}

impl MarchBench {
    fn new() -> Self {
        let mut fx = HeroTestFixture::new(HeroId::TINKER, 3000);
        fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0, 0, 0, 0]);
        grant_scepter(&mut fx.world, fx.hero);
        give_item_slot(&mut fx.world, fx.hero, ItemId::CHASM_STONE);
        for unit in [fx.hero, fx.foe] {
            fx.world.set_order(unit, crate::game::UnitOrder::Stand);
        }
        let bonus = stats_of(&fx.world, fx.hero).aoe_bonus;
        assert!(
            bonus > 2,
            "the stone widens what its script lets it: {bonus}"
        );
        Self { fx, bonus }
    }

    /// One bot of the bench's Tinker standing at `at`, walking its last unit north: it stays
    /// exactly as far across from anything level with it.
    fn lay_bot(&mut self, at: Vec2) {
        let (hero, aim) = (self.fx.hero, self.fx.mid + Vec2::from_ints(0, 100));
        let world = &mut self.fx.world;
        world.abilities.get_mut(hero).expect("book").slots[usize::from(MARCH)].cooldown = 0;
        full_mana(world, hero);
        assert!(world.begin_ability(hero, crate::game::BookSlot::new(MARCH), Target::Pos(aim)));
        while world.tinker.march_bots.is_empty() {
            world.advance_trusted(&[]);
        }
        world.tinker.march_zones.clear();
        let mut bot = world.tinker.march_bots[0];
        world.tinker.march_bots.clear();
        assert_eq!(
            (bot.collision_r, bot.splash_r),
            (50, 150),
            "Build 6997 radii"
        );
        bot.pos = at;
        bot.dir_x_milli = 0;
        bot.dir_y_milli = 1000;
        bot.dist_left = Fixed::ONE;
        world.tinker.march_bots.push(bot);
    }

    /// An enemy creep `gap` world units edge to centre east (west, when negative) of a spot
    /// well away from both heroes.
    fn creep_at(&mut self, gap: i32) -> Entity {
        let spot = self.spot();
        let creep = spawn_creep(&mut self.fx.world, Team::Dire, spot);
        let bound = self.fx.world.hull.get(creep).expect("hull").bound.to_int();
        let across = gap.signum() * (gap.abs() + bound);
        self.fx
            .world
            .transform
            .get_mut(creep)
            .expect("standing")
            .pos = spot + Vec2::from_ints(across, 0);
        self.fx
            .world
            .set_order(creep, crate::game::UnitOrder::Stand);
        creep
    }

    fn spot(&self) -> Vec2 {
        self.fx.mid + Vec2::from_ints(0, 1500)
    }
}

/// Build 6997 marks only March's 900 `radius` `affected_by_aoe_increase`: the 50 a bot touches
/// with stays 50, so an enemy just past it is never touched, whatever AoE bonus Tinker carries.
#[test]
fn a_march_bot_touches_nothing_past_its_unwidened_collision_radius() {
    let mut bench = MarchBench::new();
    let spot = bench.spot();
    let past = bench.creep_at(50 + bench.bonus / 2);
    let full = bench.fx.hp(past);
    bench.lay_bot(spot);
    bench.fx.step(2);
    assert_eq!(bench.fx.hp(past), full, "neither touched nor burst on");
    assert!(
        bench.fx.world.tinker.march_bots.is_empty(),
        "and it ran out"
    );

    let inside = bench.creep_at(-49);
    let full = bench.fx.hp(inside);
    bench.lay_bot(spot);
    bench.fx.step(2);
    assert!(bench.fx.hp(inside) < full, "one just inside is touched");
}

/// The 150 a touching bot bursts over is not `affected_by_aoe_increase` either.
#[test]
fn a_march_bot_bursts_over_its_unwidened_splash_radius_only() {
    let mut bench = MarchBench::new();
    let spot = bench.spot();
    let creeps = [
        bench.creep_at(1),
        bench.creep_at(150 + bench.bonus / 2),
        bench.creep_at(-149),
    ];
    let full = creeps.map(|creep| bench.fx.hp(creep));
    bench.lay_bot(spot);
    bench.fx.step(2);
    let burnt: Vec<bool> = creeps
        .iter()
        .zip(full)
        .map(|(&creep, full)| bench.fx.hp(creep) < full)
        .collect();
    assert_eq!(
        burnt,
        [true, false, true],
        "touched, past the burst, inside it"
    );
}

/// Repair Bots mend the allied heroes a bot touches: within the same unwidened 50.
#[test]
fn a_scepter_march_bot_mends_only_heroes_within_its_unwidened_collision_radius() {
    let mut bench = MarchBench::new();
    let hero = bench.fx.hero;
    let at = bench.fx.pos(hero);
    let bound = bench.fx.world.hull.get(hero).expect("hull").bound.to_int();
    bench.lay_bot(at + Vec2::from_ints(50 + bound + bench.bonus / 2, 0));
    bench.fx.step(1);
    assert!(!bench.fx.has_effect(hero, EffectId::TINKER_REPAIR_BOTS));

    bench.lay_bot(at + Vec2::from_ints(49 + bound, 0));
    bench.fx.step(1);
    assert!(bench.fx.has_effect(hero, EffectId::TINKER_REPAIR_BOTS));
}
