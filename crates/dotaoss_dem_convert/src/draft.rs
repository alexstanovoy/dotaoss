//! What mode a match was played in and how its heroes and abilities were drafted, read off the
//! demo's game rules while the draft runs.

use dotadem::{Entities, Entity, FieldPath, Handle};
use dotaoss_proto::{AbilityId, HeroId, SlotId, Team};
use dotaoss_replay::draft::{record_draft_opened, record_draft_step};
use dotaoss_replay::meta::DraftStepKind;
use dotaoss_replay::writer::ReplayWriter;

use crate::catalogue::catalogue;
use crate::fields::{indexed, read_i32, read_player_id};

/// `DOTA_GAMEMODE_CM`, whose bans and picks are each of a side.
const CAPTAINS_MODE: i32 = 2;
/// `DOTA_GAMEMODE_ABILITY_DRAFT`.
const ABILITY_DRAFT: i32 = 18;
/// Post-draft `DOTA_GameState` range (`PRE_GAME` = 4 through `TEAM_SHOWCASE` = 8): once the match
/// enters any of these states, nothing more is drafted. Pre-selection states (`CUSTOM_GAME_SETUP`
/// = 9, `WAIT_FOR_MAP_TO_LOAD` = 10, `SCENARIO_SETUP` = 11, `PLAYER_DRAFT` = 12) carry higher
/// enum values and precede `HERO_SELECTION` (2).
const PRE_GAME: i32 = 4;
const TEAM_SHOWCASE: i32 = 8;
/// How many places each side has among the bans of Captains Mode, Radiant's first.
const CAPTAINS_BANS: usize = 7;
/// How many places each side has among its picks, Radiant's first.
const CAPTAINS_PICKS: usize = 5;

const BAN_PLACES: usize = 24;
const PICK_PLACES: usize = 2 * CAPTAINS_PICKS;
const DRAFTED_HEROES: usize = 12;
const DRAFTED_ABILITIES: usize = 48;

/// Where on its hero an ability stands that a player put in one of the four places of an Ability
/// Draft: three basic ones, then the ultimate after the two places Dota keeps for more.
const ABILITY_PLACES: [usize; 4] = [0, 1, 2, 5];

/// One thing taken in a draft. Players are by their number in the demo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Ban {
        team: Option<Team>,
        hero: HeroId,
    },
    Pick {
        team: Team,
        hero: HeroId,
    },
    /// A hero's body taken in Ability Draft.
    Body {
        player: i32,
        hero: HeroId,
    },
    /// An ability of the pool, by its place there.
    Ability {
        player: i32,
        place: usize,
    },
}

/// The game rules' own account of the draft at one moment.
#[derive(Default)]
struct Board {
    mode: i32,
    /// Bans of Captains Mode, by place.
    captains_bans: Vec<Option<HeroId>>,
    captains_picks: Vec<Option<HeroId>>,
    /// Bans everyone's: those of All Pick.
    bans: Vec<Option<HeroId>>,
    /// Ability Draft's bodies, each with the player who took it.
    bodies: Vec<Option<(HeroId, i32)>>,
    /// Ability Draft's abilities: the player who took each, and where on the hero it went.
    abilities: Vec<Option<(i32, usize)>>,
}

/// The draft so far.
#[derive(Default)]
pub(crate) struct Draft {
    paths: DraftPaths,
    mode: Option<i32>,
    steps: Vec<Step>,
    /// Where on its hero each drafted ability stands, by its place in the pool: a player may move
    /// one until the draft is over.
    ability_places: Vec<Option<usize>>,
    over: bool,
}

#[derive(Default)]
struct DraftPaths {
    handle: Option<Handle>,
    mode: Option<FieldPath>,
    captains_bans: Vec<Option<FieldPath>>,
    captains_picks: Vec<Option<FieldPath>>,
    bans: Vec<Option<FieldPath>>,
    body_heroes: Vec<Option<FieldPath>>,
    body_players: Vec<Option<FieldPath>>,
    ability_players: Vec<Option<FieldPath>>,
    ability_places: Vec<Option<FieldPath>>,
}

impl DraftPaths {
    fn observe(&mut self, entities: &Entities, rules: &Entity) {
        if self.handle == Some(rules.handle()) {
            return;
        }
        let class = rules.class_id();
        let bodies = "m_pGameRules.m_AbilityDraftHeroes";
        let abilities = "m_pGameRules.m_AbilityDraftAbilities";
        *self = Self {
            handle: Some(rules.handle()),
            mode: entities.path(class, "m_pGameRules.m_iGameMode").ok(),
            captains_bans: indexed::<BAN_PLACES>(
                entities,
                class,
                "m_pGameRules.m_BannedHeroes",
                "",
            )
            .to_vec(),
            captains_picks: indexed::<PICK_PLACES>(
                entities,
                class,
                "m_pGameRules.m_SelectedHeroes",
                "",
            )
            .to_vec(),
            bans: indexed::<BAN_PLACES>(entities, class, "m_pGameRules.m_vecNewBannedHeroes", "")
                .to_vec(),
            body_heroes: indexed::<DRAFTED_HEROES>(entities, class, bodies, "m_nHeroID").to_vec(),
            body_players: indexed::<DRAFTED_HEROES>(entities, class, bodies, "m_unPlayerID")
                .to_vec(),
            ability_players: indexed::<DRAFTED_ABILITIES>(
                entities,
                class,
                abilities,
                "m_unPlayerID",
            )
            .to_vec(),
            ability_places: indexed::<DRAFTED_ABILITIES>(
                entities,
                class,
                abilities,
                "m_unAbilityPlayerSlot",
            )
            .to_vec(),
        };
    }

    fn read(&self, rules: &Entity) -> Option<Board> {
        let heroes = |paths: &[Option<FieldPath>]| -> Vec<Option<HeroId>> {
            paths
                .iter()
                .map(|path| catalogue().hero_by_valve_id(read_i32(rules, path.as_ref())?))
                .collect()
        };
        Some(Board {
            mode: read_i32(rules, self.mode.as_ref())?,
            captains_bans: heroes(&self.captains_bans),
            captains_picks: heroes(&self.captains_picks),
            bans: heroes(&self.bans),
            bodies: heroes(&self.body_heroes)
                .into_iter()
                .zip(&self.body_players)
                .map(|(hero, path)| hero.zip(player(rules, path.as_ref())))
                .collect(),
            abilities: self
                .ability_players
                .iter()
                .zip(&self.ability_places)
                .map(|(taker, place)| {
                    let place = read_i32(rules, place.as_ref())?;
                    player(rules, taker.as_ref()).zip(usize::try_from(place).ok())
                })
                .collect(),
        })
    }
}

/// The player a draft's entry was taken by, if anyone has yet: Dota writes ten for nobody.
fn player(rules: &Entity, path: Option<&FieldPath>) -> Option<i32> {
    read_player_id(rules, path).filter(|&player| player < dotaoss_proto::limits::MAX_SEATS as i32)
}

impl Draft {
    /// Whether the players drafted the abilities of their heroes.
    pub(crate) fn is_of_abilities(&self) -> bool {
        self.mode == Some(ABILITY_DRAFT)
    }

    /// Reads the rules of the match in `state`, until the draft is over.
    pub(crate) fn observe(&mut self, entities: &Entities, rules: &Entity, state: i32) {
        if self.over {
            return;
        }
        self.paths.observe(entities, rules);
        if let Some(board) = self.paths.read(rules) {
            self.follow(&board);
            self.over = (PRE_GAME..=TEAM_SHOWCASE).contains(&state);
        }
    }

    /// Takes what `board` has that the draft did not before as the next steps of it.
    fn follow(&mut self, board: &Board) {
        self.mode = Some(board.mode);
        let side = |place: usize, width: usize| {
            (board.mode == CAPTAINS_MODE).then_some(if place < width {
                Team::Radiant
            } else {
                Team::Dire
            })
        };
        for (place, &hero) in board.captains_bans.iter().enumerate() {
            let team = side(place, CAPTAINS_BANS);
            self.take(hero.map(|hero| Step::Ban { team, hero }));
        }
        for &hero in &board.bans {
            self.take(hero.map(|hero| Step::Ban { team: None, hero }));
        }
        for (place, &hero) in board.captains_picks.iter().enumerate() {
            let team = side(place, CAPTAINS_PICKS);
            self.take(team.zip(hero).map(|(team, hero)| Step::Pick { team, hero }));
        }
        for &body in &board.bodies {
            self.take(body.map(|(hero, player)| Step::Body { player, hero }));
        }
        self.ability_places.resize(board.abilities.len(), None);
        for (place, &taken) in board.abilities.iter().enumerate() {
            let Some((player, on_hero)) = taken else {
                continue;
            };
            self.take(Some(Step::Ability { player, place }));
            self.ability_places[place] = Some(on_hero);
        }
    }

    fn take(&mut self, step: Option<Step>) {
        let Some(step) = step else {
            return;
        };
        // In Ability Draft, strategy-time hero swaps reassign existing body and pool-ability
        // entries to the swapped player. Update ownership in place to preserve draft order without
        // emitting duplicate picks.
        match step {
            Step::Body { player, hero } => {
                if let Some(Step::Body {
                    player: existing, ..
                }) = self
                    .steps
                    .iter_mut()
                    .find(|s| matches!(s, Step::Body { hero: h, .. } if *h == hero))
                {
                    *existing = player;
                    return;
                }
            }
            Step::Ability { player, place } => {
                if let Some(Step::Ability {
                    player: existing, ..
                }) = self
                    .steps
                    .iter_mut()
                    .find(|s| matches!(s, Step::Ability { place: p, .. } if *p == place))
                {
                    *existing = player;
                    return;
                }
            }
            Step::Ban { .. } | Step::Pick { .. } => {
                if self.steps.contains(&step) {
                    return;
                }
            }
        }
        self.steps.push(step);
    }

    /// Writes the draft beside the match. `seat_of` is the seat of a player and its side,
    /// `ability_at` the ability a player's hero has in a place, and `picks` the heroes picked
    /// where the rules do not tell the picks themselves: All Pick's, in their order.
    pub(crate) fn record(
        &self,
        writer: &mut ReplayWriter,
        seat_of: impl Fn(i32) -> Option<(SlotId, Team)>,
        ability_at: impl Fn(i32, usize) -> Option<AbilityId>,
        picks: &[(Team, HeroId)],
    ) {
        let Some(mode) = self.mode.and_then(|mode| u32::try_from(mode).ok()) else {
            return;
        };
        record_draft_opened(writer, mode, None);
        let mut told_picks = false;
        for &step in &self.steps {
            match step {
                Step::Ban { team, hero } => {
                    record_draft_step(writer, 0, DraftStepKind::Ban, team, None, Some(hero), None);
                }
                Step::Pick { team, hero } => {
                    told_picks = true;
                    record_draft_step(
                        writer,
                        0,
                        DraftStepKind::Pick,
                        Some(team),
                        None,
                        Some(hero),
                        None,
                    );
                }
                Step::Body { player, hero } => {
                    told_picks = true;
                    if let Some((slot, team)) = seat_of(player) {
                        record_draft_step(
                            writer,
                            0,
                            DraftStepKind::Pick,
                            Some(team),
                            Some(slot),
                            Some(hero),
                            None,
                        );
                    }
                }
                Step::Ability { player, place } => {
                    let on_hero = self.ability_places.get(place).copied().flatten();
                    if let Some((slot, team)) = seat_of(player)
                        && let Some(&at) = on_hero.and_then(|at| ABILITY_PLACES.get(at))
                        && let Some(ability) = ability_at(player, at)
                    {
                        record_draft_step(
                            writer,
                            0,
                            DraftStepKind::AbilityPick,
                            Some(team),
                            Some(slot),
                            None,
                            Some(ability),
                        );
                    }
                }
            }
        }
        if !told_picks {
            for &(team, hero) in picks {
                record_draft_step(
                    writer,
                    0,
                    DraftStepKind::Pick,
                    Some(team),
                    None,
                    Some(hero),
                    None,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXE: HeroId = HeroId::AXE;
    const PUDGE: HeroId = HeroId::PUDGE;
    const LION: HeroId = HeroId::LION;

    #[test]
    fn the_bans_of_captains_mode_are_each_of_a_side_and_in_their_order() {
        let mut draft = Draft::default();
        let mut board = Board {
            mode: CAPTAINS_MODE,
            captains_bans: vec![None; BAN_PLACES],
            captains_picks: vec![None; PICK_PLACES],
            ..Board::default()
        };
        board.captains_bans[CAPTAINS_BANS] = Some(AXE);
        draft.follow(&board);
        board.captains_bans[0] = Some(PUDGE);
        draft.follow(&board);
        board.captains_picks[CAPTAINS_PICKS] = Some(LION);
        draft.follow(&board);
        draft.follow(&board);
        assert_eq!(
            draft.steps,
            [
                Step::Ban {
                    team: Some(Team::Dire),
                    hero: AXE
                },
                Step::Ban {
                    team: Some(Team::Radiant),
                    hero: PUDGE
                },
                Step::Pick {
                    team: Team::Dire,
                    hero: LION
                },
            ]
        );
    }

    #[test]
    fn the_bans_of_all_pick_are_of_no_side() {
        let mut draft = Draft::default();
        draft.follow(&Board {
            mode: 22,
            bans: vec![Some(AXE), Some(PUDGE), None],
            ..Board::default()
        });
        assert_eq!(
            draft.steps,
            [AXE, PUDGE].map(|hero| Step::Ban { team: None, hero })
        );
    }

    #[test]
    fn a_drafted_ability_is_taken_once_and_stands_where_its_player_last_put_it() {
        let mut draft = Draft::default();
        let mut board = Board {
            mode: 18,
            bodies: vec![None; DRAFTED_HEROES],
            abilities: vec![None; DRAFTED_ABILITIES],
            ..Board::default()
        };
        board.abilities[7] = Some((3, 0));
        draft.follow(&board);
        board.bodies[2] = Some((LION, 4));
        board.abilities[7] = Some((3, 2));
        draft.follow(&board);
        assert_eq!(
            draft.steps,
            [
                Step::Ability {
                    player: 3,
                    place: 7
                },
                Step::Body {
                    player: 4,
                    hero: LION
                },
            ]
        );
        assert_eq!(draft.ability_places[7], Some(2));
    }
}
