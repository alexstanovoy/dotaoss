//! A seat's fall, told by a local match as a client takes it in and as a team replay of the
//! match projects it: the recap goes to the fallen hero's own side and full views, with what
//! Dota's kill cam shows, and to nobody else.

use bota_proto::{
    AbilityId, DamageKind, DeathRecap, HeroId, Inflictor, ItemId, Kit, RecapAttacker, RecapEntry,
    RecapKiller, RecapRow, SlotId, WorldView,
};

use crate::recorded::{Recorded, player_of, through_the_wire};

impl Recorded {
    fn hit(&mut self, seat: usize, amount: i32, by: Option<Inflictor>) {
        let (from, victim) = (self.hero(seat), self.hero(0));
        self.local
            .world_mut()
            .push_hit(Some(from), victim, amount, DamageKind::Pure, by);
        self.step();
    }

    fn radiant_kit(&self, view: &WorldView) -> Option<Kit> {
        player_of(view, 0).kit.clone()
    }
}

fn hero(id: HeroId) -> RecapAttacker {
    RecapAttacker::Hero(id)
}

/// What the match is made to tell of the fall below.
fn the_recap(killing: i32, fell_at: u32) -> DeathRecap {
    let row = |attacker, attack, entries: Vec<RecapEntry>| RecapRow {
        attacker,
        attack,
        total: attack + entries.iter().map(|entry| entry.damage).sum::<i32>(),
        entries,
    };
    DeathRecap {
        fell_at,
        killer: RecapKiller {
            attacker: hero(HeroId::AXE),
            player: Some(SlotId(1)),
            level: 1,
        },
        rows: vec![
            row(hero(HeroId::AXE), 100 + killing, vec![]),
            row(
                hero(HeroId::LINA),
                20,
                vec![
                    RecapEntry {
                        source: Inflictor::Ability(AbilityId::LAGUNA_BLADE),
                        damage: 150,
                    },
                    RecapEntry {
                        source: Inflictor::Item(ItemId::DAGON),
                        damage: 60,
                    },
                ],
            ),
        ],
        physical: 0,
        magical: 0,
        pure: 330 + killing,
        total: 330 + killing,
    }
}

/// Plays the fall: Axe, Lina with an ability and an item and Axe's killing blow.
fn play(fall: &mut Recorded) -> i32 {
    fall.hit(1, 100, None);
    fall.hit(2, 150, Some(Inflictor::Ability(AbilityId::LAGUNA_BLADE)));
    fall.hit(2, 20, None);
    fall.hit(2, 60, Some(Inflictor::Item(ItemId::DAGON)));
    assert_eq!(fall.taken, 330, "what the events told of the blows so far");
    let before = fall.taken;
    fall.hit(1, 100_000, None);
    assert!(fall.local.world().seats[0].dead(), "the Radiant hero fell");
    fall.taken - before
}

#[test]
fn the_fallen_heros_side_is_told_the_recap_and_the_maxima_through_a_client_session() {
    let mut fall = Recorded::new();
    let alive = fall.radiant_session.current().expect("a snapshot").clone();
    assert!(fall.radiant_kit(&alive).is_none(), "no kit while it stands");
    let max_hp_alive = alive
        .unit(
            alive
                .player(SlotId(0))
                .and_then(|p| p.unit)
                .expect("its unit"),
        )
        .map(|unit| unit.max_hp)
        .expect("its unit view");
    let killing = play(&mut fall);

    let view = fall.radiant_session.current().expect("a snapshot").clone();
    let kit = fall.radiant_kit(&view).expect("a fallen hero's kit");
    assert_eq!(kit.recap, Some(the_recap(killing, fall.local.tick())));
    assert_eq!(
        kit.max_hp, max_hp_alive,
        "the fallen hero keeps its maximum health"
    );
    assert_eq!(
        through_the_wire(&view)
            .player(SlotId(0))
            .and_then(|p| p.kit.clone()),
        Some(kit),
        "the wire carries it as it is"
    );
}

#[test]
fn the_other_side_is_told_no_kit_and_so_no_recap_while_a_full_view_is() {
    let mut fall = Recorded::new();
    let killing = play(&mut fall);
    for seat in [1, 2] {
        let player = fall.views[seat].player(SlotId(0)).expect("the roster");
        assert_eq!(
            player.kit, None,
            "seat {seat} of the Dire is told nothing of the Radiant kit"
        );
    }
    let full = fall.local.world().view_full();
    let recap = fall.radiant_kit(&full).and_then(|kit| kit.recap);
    assert_eq!(recap.map(|recap| recap.total), Some(330 + killing));
}

#[test]
fn a_team_replay_projects_the_recap_as_the_live_view_told_it() {
    let mut fall = Recorded::new();
    play(&mut fall);
    let live = fall
        .radiant_kit(&fall.views[0])
        .expect("a fallen hero's kit");
    let fell = fall.local.tick();

    let [radiant, dire] = fall.team_replays().map(|views| {
        views
            .into_iter()
            .find(|view| view.tick == fell)
            .map(|view| player_of(&view, 0).kit.clone())
            .expect("the replay holds the tick of the fall")
    });
    assert_eq!(radiant, Some(live), "the Radiant replay tells the live kit");
    assert_eq!(
        dire, None,
        "the Dire replay tells no kit of the Radiant hero"
    );
}
