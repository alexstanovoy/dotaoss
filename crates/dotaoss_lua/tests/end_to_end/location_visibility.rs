//! What scripts are told about location visibility, against what the world lets their team see, while everything that
//! decides it changes: heroes walk over ramps, trees fall and are planted, and wards are placed.
use crate::support;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use dotaoss_bot_sdk::BotSession;
use dotaoss_core::{CellGrid, DOTA_ID, map::Terrain, rules::GRID_CELLS};
use dotaoss_lua::{BotSeat, LuaTeam, ModuleName, SCRIPT_LIMITS, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, ItemId, SlotId, Team, UnitKind, Vec2};
use dotaoss_world::local::LocalMatch;

/// A tick on which scripts ask about more cells than this has the host light the whole map at the next question.
const SINGLE_CELLS: usize = 1_024;
const EVERY_CELL: usize = GRID_CELLS * GRID_CELLS;

const TURNS: usize = 500;
const SWEEP_EVERY: usize = 50;

/// On every turn the bot compares what it is told of the asked cells with the module of that turn, which holds what the
/// world says. Its hero fells a tree, plants one, places a ward, and then walks to and fro between the ends of PATH.
const RANGER: &str = r#"
local turn = 0
local function Witness()
    turn = turn + 1
    local world = require("world_" .. turn)
    for question, cell in ipairs(world.cells) do
        local x = cell % 288
        local y = (cell - x) / 288
        local told = IsLocationVisible(Vector(x * 64 - 9184, y * 64 - 9184, 0))
        if told ~= (world.seen:sub(question, question) == "1") then
            error("turn " .. turn .. ", question " .. question .. ", cell " .. x .. " " .. y .. ": told " .. tostring(told))
        end
    end
end
local function Held(name)
    for slot = 0, 8 do
        local item = GetBot():GetItemInSlot(slot)
        if item ~= nil and item:GetName() == name then return item end
    end
end
local goal = 2
function Think()
    Witness()
    local bot = GetBot()
    local at = bot:GetLocation()
    if turn == 1 then
        bot:Action_UseAbilityOnTree(Held("item_quelling_blade"), bot:GetNearbyTrees(1200)[1])
        bot:ActionQueue_UseAbilityOnLocation(Held("item_branches"), Vector(at.x + 150, at.y + 150, 0))
        bot:ActionQueue_UseAbilityOnLocation(Held("item_ward_observer"), at)
    elseif Held("item_ward_observer") == nil then
        local spot = Vector(PATH[goal][1] - 9216, PATH[goal][2] - 9216, 0)
        if GetUnitToLocationDistance(bot, spot) < 50 then goal = 3 - goal end
        bot:Action_MoveToLocation(spot)
    end
end
"#;

/// The module of the turn, as the script of one team is handed it.
type Answers = Arc<Mutex<Vec<u8>>>;

fn ranger(side: Team, slot: SlotId, path: [Vec2; 2], answers: &Answers) -> LuaTeam {
    let seats = [BotSeat {
        slot,
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut lua = LuaTeam::new(side, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("a team");
    let answers = Arc::clone(answers);
    lua.set_loader(move |_: &ModuleName| {
        Some(
            answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        )
    });
    let path = path.map(|at| format!("{{{}, {}}}", at.x.to_int(), at.y.to_int()));
    let script = format!("local PATH = {{{}}}\n{RANGER}", path.join(", "));
    lua.add_script(slot, ScriptKind::Takeover, "ranger", script.as_bytes())
        .expect("a script");
    lua
}

/// Cells round the middle of a hero's path, in no order a script would sweep them in.
fn path_cells([from, to]: [Vec2; 2]) -> Vec<usize> {
    let (from, to) = (CellGrid::cell_of(from), CellGrid::cell_of(to));
    let ((x0, y0), (x1, y1)) = from.zip(to).expect("a path on the map");
    const SIDE: usize = 33;
    const SPAN: usize = SIDE * SIDE; // 1,089 > SINGLE_CELLS + 1
    let (west, south) = ((x0 + x1) / 2 - SIDE, (y0 + y1) / 2 - SIDE);
    let spread = (0..SINGLE_CELLS + 1).map(|at| at * 499 % SPAN);
    spread
        .map(|at| (south + at / SIDE * 2) * GRID_CELLS + west + at % SIDE * 2)
        .collect()
}

/// The cells to ask about on a turn: now and then all of them, else as many of the path's as the host answers one by
/// one, or fewer, or one more. The first ones are asked about once more at the end.
fn asked_cells(turn: usize, path_cells: &[usize]) -> Vec<usize> {
    let mut cells: Vec<_> = if turn.is_multiple_of(SWEEP_EVERY) {
        (0..EVERY_CELL).map(|at| at * 7919 % EVERY_CELL).collect()
    } else {
        let count = [16, SINGLE_CELLS, SINGLE_CELLS + 1, 100][turn % 4];
        path_cells[..count].to_vec()
    };
    cells.extend_from_within(..8);
    cells
}

/// Whether the world lets the team see the middle of each cell.
fn world_sight(local: &LocalMatch, team: Team, cells: &[usize]) -> Vec<bool> {
    let sight = local.machine().sight();
    let middle = |cell| CellGrid::cell_center((cell % GRID_CELLS, cell / GRID_CELLS));
    let seen = cells.iter().map(|&cell| sight.lit(team, middle(cell)));
    seen.collect()
}

fn module(cells: &[usize], seen: &[bool]) -> Vec<u8> {
    let cells: Vec<_> = cells.iter().map(usize::to_string).collect();
    let seen: String = seen
        .iter()
        .map(|&seen| if seen { '1' } else { '0' })
        .collect();
    let cells = cells.join(",");
    format!("return {{ cells = {{{cells}}}, seen = \"{seen}\" }}").into_bytes()
}

/// What one side's walk went through, so that a match in which nothing changed does not pass.
#[derive(Default)]
struct Walk {
    tiers: BTreeSet<u8>,
    felled: bool,
    planted: bool,
    warded: bool,
    /// Turns on which the team saw other cells of the path than on the turn before.
    changed: usize,
    before: Vec<bool>,
}

impl Walk {
    fn note(&mut self, session: &BotSession, seen: Vec<bool>) {
        let view = session.current().expect("a view");
        let hero = session.own_hero().expect("a hero").pos;
        let terrain = Terrain::of(DOTA_ID).expect("the map's ground");
        self.tiers.insert(terrain.tier(hero));
        self.felled |= !view.felled_trees.is_empty();
        self.planted |= !view.planted_trees.is_empty();
        let mut units = view.units.iter();
        self.warded |= units.any(|unit| unit.kind == UnitKind::Ward && unit.team == session.team());
        self.changed += usize::from(!self.before.is_empty() && self.before != seen);
        self.before = seen;
    }
}

#[test]
fn scripts_are_told_what_the_world_lets_their_team_see_while_heroes_trees_and_wards_change_it() {
    let (mut local, mut sessions) =
        support::local_with_cheats(&[Team::Radiant, Team::Dire], DOTA_ID);
    let paths = [
        [Vec2::from_ints(7300, 7700), Vec2::from_ints(8900, 9000)],
        [Vec2::from_ints(12000, 7800), Vec2::from_ints(10600, 7900)],
    ];
    for (seat, [start, _]) in paths.into_iter().enumerate() {
        let items = [
            ItemId::QUELLING_BLADE,
            ItemId::IRON_BRANCH,
            ItemId::OBSERVER_WARD,
        ];
        let mut stage = items.map(|item| Cheat::Item { item }).to_vec();
        stage.push(Cheat::Teleport { at: start });
        support::apply_cheats(&mut local, &mut sessions, seat, &stage);
    }
    let answers = [Answers::default(), Answers::default()];
    let sides = [
        (Team::Radiant, SlotId::of::<0>()),
        (Team::Dire, SlotId::of::<1>()),
    ];
    let mut teams = [0, 1].map(|at| ranger(sides[at].0, sides[at].1, paths[at], &answers[at]));
    let mut walks = [Walk::default(), Walk::default()];
    for turn in 1..=TURNS {
        for (seat, walk) in walks.iter_mut().enumerate() {
            let session = &sessions[seat];
            let path = path_cells(paths[seat]);
            walk.note(session, world_sight(&local, session.team(), &path));
            let cells = asked_cells(turn, &path);
            let seen = world_sight(&local, session.team(), &cells);
            *answers[seat].lock().unwrap_or_else(PoisonError::into_inner) = module(&cells, &seen);
        }
        support::play_tick(&mut local, &mut sessions, &mut teams);
    }
    for walk in &walks {
        assert!(walk.tiers.len() > 1, "the hero stayed on one level");
        assert!(walk.felled, "no tree was felled");
        assert!(walk.planted, "no tree was planted");
        assert!(walk.warded, "no ward was placed");
        assert!(walk.changed > 25, "what the team sees hardly changed");
    }
}
