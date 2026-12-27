//! Compile-time ordered hit and death hook stages.
//!
//! Each hook declares its [`HookStage`] and explicit numeric `place` so rule ordering is data
//! rather than crate registration order. Two hooks claiming the same `(stage, place)` fail
//! compilation.

use super::reincarnation::UnitDied;
use crate::game::{Landed, World};

/// Ordered lifecycle stages at which hero/item hooks attach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum HookStage {
    Tick = 0,
    Landed = 1,
    Lethal = 2,
    KillCredit = 3,
    AssistCredit = 4,
    AfterDeath = 5,
    Stats = 6,
}

/// Explicit ordering slot within one [`HookStage`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u16)]
pub enum HookPlace {
    First,
    Second,
    Third,
    Fourth,
    Fifth,
    Sixth,
}

/// A world-level hook registered at a `(stage, place)` slot.
#[derive(Clone, Copy)]
pub struct WorldHook {
    pub stage: HookStage,
    pub place: HookPlace,
    pub run: fn(&mut World),
}

/// A hit-landed hook registered at an ordered `place` within [`HookStage::Landed`].
#[derive(Clone, Copy)]
pub struct LandedHook {
    pub place: HookPlace,
    pub run: fn(&mut World, &Landed),
}

/// A death/reincarnation hook registered at a `(stage, place)` slot (`KillCredit`,
/// `AssistCredit`, `AfterDeath`, or `Lethal`).
#[derive(Clone, Copy)]
pub struct FallHook {
    pub stage: HookStage,
    pub place: HookPlace,
    pub run: fn(&mut World, UnitDied<'_>),
}

const fn comes_after(
    a_stage: HookStage,
    a_place: HookPlace,
    b_stage: HookStage,
    b_place: HookPlace,
) -> bool {
    let (sa, sb) = (a_stage as u8, b_stage as u8);
    sa > sb || (sa == sb && (a_place as u16) > (b_place as u16))
}

/// Verifies at compile time that `rows` are strictly ordered by `(stage, place)` with no clashes.
pub const fn in_order(mut rows: &[WorldHook]) {
    while let [a, rest @ ..] = rows {
        if let [b, ..] = rest {
            assert!(
                (a.stage as u8) <= (b.stage as u8),
                "the rows of a stage must stand together"
            );
            if (a.stage as u8) == (b.stage as u8) {
                assert!(
                    (a.place as u16) < (b.place as u16),
                    "two hooks of one stage cannot claim one place"
                );
            }
        }
        rows = rest;
    }
}

/// Merges per-kit [`WorldHook`] tables into one strictly ordered table at compile time.
pub const fn merged<const N: usize>(kits: &[&[WorldHook]]) -> [WorldHook; N] {
    const fn idle(_: &mut World) {}
    let mut out = [WorldHook {
        stage: HookStage::Tick,
        place: HookPlace::First,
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
    assert!(
        n == N,
        "every row of every kit must fit in the merged table"
    );
    in_order(&out);
    out
}

/// Verifies at compile time that [`FallHook`] rows are strictly ordered by `(stage, place)`.
pub const fn fall_hooks_in_order(mut rows: &[FallHook]) {
    while let [a, rest @ ..] = rows {
        if let [b, ..] = rest {
            assert!(
                (a.stage as u8) <= (b.stage as u8),
                "the rows of a stage must stand together"
            );
            if (a.stage as u8) == (b.stage as u8) {
                assert!(
                    (a.place as u16) < (b.place as u16),
                    "two fall hooks of one stage cannot claim one place"
                );
            }
        }
        rows = rest;
    }
}

/// Merges per-kit [`FallHook`] tables into one strictly ordered table at compile time.
pub const fn merged_fall_hooks<const N: usize>(kits: &[&[FallHook]]) -> [FallHook; N] {
    const fn idle(_: &mut World, _: UnitDied<'_>) {}
    let mut out = [FallHook {
        stage: HookStage::KillCredit,
        place: HookPlace::First,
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

    fn necromastery(_: &mut World) {}
    fn flesh_heap(_: &mut World) {}
    fn souls_tick(_: &mut World) {}
    fn landed_proc(_: &mut World) {}
    fn lethal_check(_: &mut World) {}
    fn assist_gain(_: &mut World) {}

    const KIT_A: &[WorldHook] = &[
        WorldHook {
            stage: HookStage::AfterDeath,
            place: HookPlace::Fourth,
            run: flesh_heap,
        },
        WorldHook {
            stage: HookStage::Lethal,
            place: HookPlace::Second,
            run: lethal_check,
        },
    ];
    const KIT_B: &[WorldHook] = &[
        WorldHook {
            stage: HookStage::Tick,
            place: HookPlace::First,
            run: souls_tick,
        },
        WorldHook {
            stage: HookStage::KillCredit,
            place: HookPlace::Second,
            run: necromastery,
        },
        WorldHook {
            stage: HookStage::Landed,
            place: HookPlace::First,
            run: landed_proc,
        },
        WorldHook {
            stage: HookStage::AssistCredit,
            place: HookPlace::Third,
            run: assist_gain,
        },
    ];

    static FORWARD: [WorldHook; 6] = merged(&[KIT_A, KIT_B]);
    static REVERSED: [WorldHook; 6] = merged(&[KIT_B, KIT_A]);

    #[test]
    fn kit_order_does_not_change_hook_stage_execution_order() {
        let order = |table: &[WorldHook]| {
            table
                .iter()
                .map(|hook| (hook.stage, hook.place))
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&FORWARD), order(&REVERSED));
        assert_eq!(
            order(&FORWARD),
            [
                (HookStage::Tick, HookPlace::First),
                (HookStage::Landed, HookPlace::First),
                (HookStage::Lethal, HookPlace::Second),
                (HookStage::KillCredit, HookPlace::Second),
                (HookStage::AssistCredit, HookPlace::Third),
                (HookStage::AfterDeath, HookPlace::Fourth),
            ]
        );
    }

    #[test]
    fn hit_and_instant_attack_require_explicit_credit_without_silent_default() {
        use crate::game::{Hit, InstantAttackSpec};
        use dotaoss_core::{Credit, Fall, Rebirth};
        use dotaoss_proto::{AbilityId, DamageKind, ItemId};

        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        let a = world.spawn();
        let b = world.spawn();

        let spell = Hit::spell_damage(
            Some(a),
            Credit::Ability(AbilityId::MIST_COIL),
            b,
            100,
            DamageKind::Magical,
        );
        assert_eq!(spell.credit(), Credit::Ability(AbilityId::MIST_COIL));

        let ret = Hit::returned(a, b, 50, DamageKind::Physical, Credit::Item(ItemId::HEART));
        assert_eq!(ret.credit(), Credit::Item(ItemId::HEART));

        let body = Hit::reflection(Some(a), b, 25, DamageKind::Pure, Credit::Body);
        assert_eq!(body.credit(), Credit::Body);

        let world_hit = Hit::spell_damage(None, Credit::World, b, 10, DamageKind::Pure);
        assert_eq!(world_hit.credit(), Credit::World);

        let ias = InstantAttackSpec::with_procs(a, b, Credit::Ability(AbilityId::STIFLING_DAGGER));
        assert_eq!(ias.credit, Credit::Ability(AbilityId::STIFLING_DAGGER));
        assert_eq!(ias.inflictor, None);

        let plain = InstantAttackSpec::plain(a, b, Credit::Attack);
        assert_eq!(plain.credit, Credit::Attack);

        assert_ne!(
            Fall::Reincarnating(Rebirth::Aegis),
            Fall::Reincarnating(Rebirth::Spell)
        );
    }
}
