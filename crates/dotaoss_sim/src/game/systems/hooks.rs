//! Compile-time ordered fall/reincarnation hook stages.
//!
//! Each kit exports a `pub const FALL_HOOKS: &[FallHook]` declaring its [`FallStage`] and an
//! explicit spaced [`HookPlace`] (`u16`, e.g. `100`, `200`, `300`) so rule ordering is data
//! rather than crate registration order, and new hooks can be inserted between existing places
//! without renumbering sibling lanes. `dotaoss_world` merges every kit's slice at compile time
//! via [`merged_fall_hooks`]; two hooks claiming the same `(stage, place)` fail compilation.

use super::reincarnation::UnitDied;
use crate::game::World;

/// Ordered stages of a unit's fall (death or reincarnation), dispatched exhaustively in
/// [`World::unit_died`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum FallStage {
    /// Fires when a fall is confirmed (death or reincarnation), before kill credit hooks.
    Lethal = 0,
    /// Fires for every fall (death or reincarnation) to record or react to kill credit.
    KillCredit = 1,
    /// Fires after kill credit for assist or nearby-fall hooks.
    AssistCredit = 2,
    /// Fires on permanent death only (skipped during Aegis or spell reincarnation).
    AfterDeath = 3,
}

/// Explicit spaced ordering slot within one [`FallStage`].
///
/// Spaced `u16` values (`100`, `200`, `300`, ...) let 14+ kit hooks and future insertions share
/// one stage without renumbering sibling lanes.
pub type HookPlace = u16;

/// A kit-registered death/reincarnation hook at a `(stage, place)` slot.
#[derive(Clone, Copy)]
pub struct FallHook {
    pub stage: FallStage,
    pub place: HookPlace,
    pub run: fn(&mut World, UnitDied<'_>),
}

const fn comes_after(
    a_stage: FallStage,
    a_place: HookPlace,
    b_stage: FallStage,
    b_place: HookPlace,
) -> bool {
    let (sa, sb) = (a_stage as u8, b_stage as u8);
    sa > sb || (sa == sb && a_place > b_place)
}

/// Counts total [`FallHook`] entries across all per-kit slices at compile time.
#[must_use]
pub const fn count_fall_hooks(kits: &[&[FallHook]]) -> usize {
    let mut total = usize::MIN;
    let mut rest = kits;
    while let [head, tail @ ..] = rest {
        total += head.len();
        rest = tail;
    }
    total
}

/// Verifies at compile time that [`FallHook`] rows are strictly ordered by `(stage, place)`
/// with no duplicate `(stage, place)` claims.
pub const fn fall_hooks_in_order(mut rows: &[FallHook]) {
    while let [a, rest @ ..] = rows {
        if let [b, ..] = rest {
            assert!(
                (a.stage as u8) <= (b.stage as u8),
                "the rows of a stage must stand together"
            );
            if (a.stage as u8) == (b.stage as u8) {
                assert!(
                    a.place < b.place,
                    "two fall hooks of one stage cannot claim one place"
                );
            }
        }
        rows = rest;
    }
}

/// Merges per-kit [`FallHook`] slices into one strictly ordered compile-time table.
#[must_use]
pub const fn merged_fall_hooks<const N: usize>(kits: &[&[FallHook]]) -> [FallHook; N] {
    const fn idle(_: &mut World, _: UnitDied<'_>) {}
    let mut out = [FallHook {
        stage: FallStage::Lethal,
        place: 0,
        run: idle,
    }; N];
    let (mut n, mut k) = (0, 0);
    while k < kits.len() {
        let mut r = 0;
        while r < kits[k].len() {
            let row = kits[k][r];
            let mut at = n;
            while at > 0 && comes_after(out[at - 1].stage, out[at - 1].place, row.stage, row.place)
            {
                out[at] = out[at - 1];
                at -= 1;
            }
            out[at] = row;
            n += 1;
            r += 1;
        }
        k += 1;
    }
    assert!(n == N, "every fall hook row must fit in the merged table");
    fall_hooks_in_order(&out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::systems::fight::FallenBody;
    use crate::game::systems::kit_calls::{KitCalls, STUB_KITS};
    use dotaoss_core::{Credit, Fall, Rebirth};
    use dotaoss_proto::{AbilityId, DamageKind, Inflictor, ItemId, MapRuleSource};

    fn mark_stage(world: &mut World, tag: u32) {
        // Record execution order in `world.tick` base-10 digits (test-only scratch world).
        world.tick = world.tick * 10 + tag;
    }

    fn hook_lethal_100(world: &mut World, _: UnitDied<'_>) {
        mark_stage(world, 1);
    }
    fn hook_kill_100(world: &mut World, _: UnitDied<'_>) {
        mark_stage(world, 2);
    }
    fn hook_kill_150(world: &mut World, _: UnitDied<'_>) {
        mark_stage(world, 3);
    }
    fn hook_assist_200(world: &mut World, _: UnitDied<'_>) {
        mark_stage(world, 4);
    }
    fn hook_after_100(world: &mut World, _: UnitDied<'_>) {
        mark_stage(world, 5);
    }
    fn hook_after_300(world: &mut World, _: UnitDied<'_>) {
        mark_stage(world, 6);
    }

    const KIT_A: &[FallHook] = &[
        FallHook {
            stage: FallStage::AfterDeath,
            place: 300,
            run: hook_after_300,
        },
        FallHook {
            stage: FallStage::KillCredit,
            place: 150,
            run: hook_kill_150,
        },
        FallHook {
            stage: FallStage::Lethal,
            place: 100,
            run: hook_lethal_100,
        },
    ];
    const KIT_B: &[FallHook] = &[
        FallHook {
            stage: FallStage::AssistCredit,
            place: 200,
            run: hook_assist_200,
        },
        FallHook {
            stage: FallStage::KillCredit,
            place: 100,
            run: hook_kill_100,
        },
        FallHook {
            stage: FallStage::AfterDeath,
            place: 100,
            run: hook_after_100,
        },
    ];

    const COUNT: usize = count_fall_hooks(&[KIT_A, KIT_B]);
    static FORWARD: [FallHook; COUNT] = merged_fall_hooks(&[KIT_A, KIT_B]);
    static REVERSED: [FallHook; COUNT] = merged_fall_hooks(&[KIT_B, KIT_A]);

    static TEST_KITS_WITH_HOOKS: KitCalls = KitCalls {
        fall_hooks: &FORWARD,
        ..STUB_KITS
    };

    #[test]
    fn kit_order_does_not_change_hook_stage_execution_order_and_all_stages_dispatch() {
        let order = |table: &[FallHook]| {
            table
                .iter()
                .map(|hook| (hook.stage, hook.place))
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&FORWARD), order(&REVERSED));
        assert_eq!(
            order(&FORWARD),
            [
                (FallStage::Lethal, 100),
                (FallStage::KillCredit, 100),
                (FallStage::KillCredit, 150),
                (FallStage::AssistCredit, 200),
                (FallStage::AfterDeath, 100),
                (FallStage::AfterDeath, 300),
            ]
        );

        // Permanent death dispatches all 4 stages (Lethal, KillCredit, AssistCredit, AfterDeath).
        let mut world = World::new(&TEST_KITS_WITH_HOOKS);
        let victim = world.spawn();
        let fallen = FallenBody {
            body: victim,
            root: victim,
            pos: None,
            killer: None,
            role: None,
            cause: crate::game::systems::fight::DeathCause::Killed,
            respawn_elapsed: 0,
        };
        world.tick = 0;
        world.unit_died(UnitDied {
            victim: &fallen,
            killer: None,
            fall: Fall::Death,
        });
        assert_eq!(world.tick, 123_456);

        // Reincarnation dispatches Lethal, KillCredit, and AssistCredit, skipping AfterDeath.
        world.tick = 0;
        world.unit_died(UnitDied {
            victim: &fallen,
            killer: None,
            fall: Fall::Reincarnating(Rebirth::Aegis),
        });
        assert_eq!(world.tick, 1_234);
    }

    #[test]
    fn spaced_u16_places_support_more_than_fourteen_hooks_in_one_stage() {
        const fn noop(_: &mut World, _: UnitDied<'_>) {}
        const FIRST_HALF: &[FallHook] = &[
            FallHook {
                stage: FallStage::AfterDeath,
                place: 100,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 200,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 250,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 300,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 400,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 500,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 600,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 700,
                run: noop,
            },
        ];
        const SECOND_HALF: &[FallHook] = &[
            FallHook {
                stage: FallStage::AfterDeath,
                place: 800,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 900,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 1000,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 1100,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 1200,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 1300,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 1400,
                run: noop,
            },
            FallHook {
                stage: FallStage::AfterDeath,
                place: 1500,
                run: noop,
            },
        ];
        const MERGED_MANY: [FallHook; 16] = merged_fall_hooks(&[SECOND_HALF, FIRST_HALF]);
        assert_eq!(MERGED_MANY.len(), 16);
        assert_eq!(MERGED_MANY[0].place, 100);
        assert_eq!(MERGED_MANY[2].place, 250);
        assert_eq!(MERGED_MANY[15].place, 1500);
    }

    #[test]
    fn hit_and_instant_attack_round_trip_every_source_and_credit_losslessly() {
        use crate::game::{Hit, InstantAttackSpec};

        let mut world = World::new(&STUB_KITS);
        let a = world.spawn();
        let b = world.spawn();

        let credits = [
            (Credit::Attack, None),
            (
                Credit::Ability(AbilityId::MIST_COIL),
                Some(Inflictor::Ability(AbilityId::MIST_COIL)),
            ),
            (
                Credit::Item(ItemId::HEART),
                Some(Inflictor::Item(ItemId::HEART)),
            ),
            (
                Credit::MapRule(MapRuleSource::FountainAura),
                Some(Inflictor::MapRule(MapRuleSource::FountainAura)),
            ),
            (Credit::Body, None),
            (Credit::World, None),
        ];

        for source in [None, Some(a)] {
            for (credit, expected_inflictor) in credits {
                let spell = Hit::spell_damage(source, credit, b, 100, DamageKind::Magical);
                assert_eq!(spell.credit(), credit, "spell_damage source={source:?}");
                assert_eq!(spell.inflictor(), expected_inflictor);

                let bonus = Hit::attack_bonus(source, credit, b, 50, DamageKind::Physical, 10_000);
                assert_eq!(bonus.credit(), credit, "attack_bonus source={source:?}");
                assert_eq!(bonus.inflictor(), expected_inflictor);

                let refl = Hit::reflection(source, b, 25, DamageKind::Pure, credit);
                assert_eq!(refl.credit(), credit, "reflection source={source:?}");
                assert_eq!(refl.inflictor(), expected_inflictor);

                let cost = Hit::health_cost(source, credit, b, 15, DamageKind::Pure);
                assert_eq!(cost.credit(), credit, "health_cost source={source:?}");
                assert_eq!(cost.inflictor(), expected_inflictor);
            }
        }

        for (credit, expected_inflictor) in credits {
            let ret = Hit::returned(a, b, 50, DamageKind::Physical, credit);
            assert_eq!(ret.credit(), credit);
            assert_eq!(ret.inflictor(), expected_inflictor);

            let ias = InstantAttackSpec::with_procs(a, b, credit);
            assert_eq!(ias.credit, credit);
            assert_eq!(ias.credit.inflictor(), expected_inflictor);

            let plain = InstantAttackSpec::plain(a, b, credit);
            assert_eq!(plain.credit, credit);
            assert_eq!(plain.credit.inflictor(), expected_inflictor);
        }

        assert_ne!(
            Fall::Reincarnating(Rebirth::Aegis),
            Fall::Reincarnating(Rebirth::Spell)
        );
    }
}
