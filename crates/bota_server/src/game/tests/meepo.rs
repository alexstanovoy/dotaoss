//! Meepo (`npc_dota_hero_meepo`) internal kit-gate and protocol invariants.
//!
//! Gameplay tests live in `crates/bota_e2e/tests/heroes_k_o/meepo.rs`.

use bota_proto::{AbilitySlot, HeroId, Target};

use crate::game::{Entity, HeroBodyRole, World, wire_id};

use super::support::HeroTestFixture;

const EARTHBIND: u8 = 0;

fn meepo(enemy_offset: i32, level: u8, ranks: [u8; 3], clones: u8) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::MEEPO, enemy_offset);
    f.set_level_and_skills(
        f.hero,
        level,
        [ranks[0], ranks[1], ranks[2], 0, 1, clones, 1],
    );
    f.step(1);
    f
}

fn clones(world: &World, main: Entity) -> Vec<Entity> {
    let mut found: Vec<(u8, Entity)> = world
        .hero_body_role
        .iter()
        .filter_map(|(unit, role)| match *role {
            HeroBodyRole::MeepoClone {
                main: of,
                clone_index,
            } if of == main => Some((clone_index, unit)),
            _ => None,
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, unit)| unit).collect()
}

fn cast(f: &mut HeroTestFixture, unit: Entity, slot: u8, target: Target) -> bool {
    let went = f.world.begin_ability(unit, AbilitySlot(slot), target);
    f.step(1);
    went
}

#[test]
fn meepo_kit_gates_hold_and_the_state_returns_to_idle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut f = meepo(500, 20, [4, 4, 4], 3);
        let hero = f.hero;
        let net = Target::Pos(f.pos(f.foe));
        assert!(cast(&mut f, hero, EARTHBIND, net));
        f.step(60);
        let foe = f.foe;
        f.world.kill_by_hp_removal(foe, clones(&f.world, hero)[0]);
        f.step(30);
        assert!(f.world.meepo.is_idle());
        f.world.assert_carrier_index();
    });
}

fn meepo_seat_session(
    strip_clone_books: bool,
) -> Result<bota_client_core::ClientSession, bota_client_core::IngestError<core::convert::Infallible>>
{
    use bota_client_core::{ClientSession, MatchStatic, SessionOptions};
    use bota_proto::{Cheat, Order, OutgoingOrder, ServerMsg, SlotId};
    let mut config = super::local::mid_config();
    config.picks[0].hero = HeroId::MEEPO;
    config.cheats = true;
    let (mut local, _) = crate::local::LocalMatch::new(&config, &[]).expect("local match");
    let cheats = [
        Cheat::StartGame,
        Cheat::Levels { count: 25 },
        Cheat::MaxAbilities,
    ];
    let orders: Vec<_> = cheats
        .into_iter()
        .enumerate()
        .map(|(at, cheat)| OutgoingOrder {
            seq: at as u32 + 1,
            unit: None,
            order: Order::Cheat { cheat },
            queue: false,
            seen: local.tick(),
        })
        .collect();
    local.step(&[&orders, &[]]).expect("setup");
    let main = local.hero_of(0).expect("Meepo");
    assert_eq!(clones(local.world(), main).len(), 4, "a clone a rank");
    let statics = MatchStatic::new(&config.info()).expect("statics");
    let mut session =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).expect("seat");
    for mut message in local.restate().remove(0) {
        if strip_clone_books && let ServerMsg::Snapshot { view, .. } = &mut message {
            for unit in &mut view.units {
                if unit.hero == Some(HeroId::MEEPO) && unit.id != wire_id(main) {
                    unit.abilities.clear();
                }
            }
        }
        session.ingest(message, &mut ())?;
    }
    Ok(session)
}

#[test]
fn a_second_own_meepo_without_the_clone_kit_is_still_refused() {
    let refused = meepo_seat_session(true).expect_err("an untagged extra hero");
    assert!(
        matches!(
            refused,
            bota_client_core::IngestError::Session(
                bota_client_core::SessionError::AmbiguousOwnHero { .. }
            )
        ),
        "{refused:?}"
    );
}
