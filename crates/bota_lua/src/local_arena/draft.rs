use std::sync::Arc;

use bota_client_core::Lobby;
use bota_proto::{ServerMsg, Team};
use bota_server::local::LocalLobby;

use super::{Result, TEAMS, binding, options::Options};
use crate::{
    BotSeat, Keys, LuaTeam, ModuleBank,
    modules::Sources,
    native::{
        HeroSelection,
        lobby::MAX_FRAMES,
        worker::{draft_frame, replay_draft_frames},
    },
};

#[derive(Clone, Copy, Default)]
pub(super) struct DraftStats {
    pub failures: u64,
    pub fuel_exhaustions: u64,
    pub fallback: bool,
}

pub(super) struct Pack {
    side: usize,
    seats: Vec<BotSeat>,
    sources: Arc<Sources>,
    frames: Vec<ServerMsg>,
    draft_stats: DraftStats,
}

impl Pack {
    pub(super) fn draft_stats(&self) -> DraftStats {
        self.draft_stats
    }

    fn new(side: usize, lobby: &Lobby, modules: ModuleBank, options: &Options) -> Result<Self> {
        let seats = lobby
            .slots
            .iter()
            .filter(|row| row.team == TEAMS[side])
            .map(|row| BotSeat {
                slot: row.slot,
                hero: options.heroes[side],
            })
            .collect();
        Ok(Self {
            side,
            seats,
            sources: modules.freeze(options.limits).map_err(binding)?,
            frames: Vec::new(),
            draft_stats: DraftStats::default(),
        })
    }

    fn lua(&self, options: &Options) -> Result<LuaTeam> {
        let keys = Keys {
            hash: options.hash[self.side],
            random: options.seed,
        };
        let mut lua = LuaTeam::new_arena(
            TEAMS[self.side],
            &self.seats,
            options.limits,
            options.initialization_fuel,
            keys,
        )
        .map_err(binding)?;
        lua.set_sources(self.sources.clone()).map_err(binding)?;
        Ok(lua)
    }

    pub(super) fn gameplay(&self, options: &Options) -> Result<LuaTeam> {
        let mut lua = self.lua(options)?;
        if !self.frames.is_empty() {
            replay_draft_frames(&mut lua, options.map, options.rules, &self.frames)?;
        }
        lua.load_pack().map_err(binding)?;
        Ok(lua)
    }
}

pub(super) fn select(
    server: &mut LocalLobby,
    options: &Options,
    modules: [ModuleBank; 2],
) -> Result<[Pack; 2]> {
    let public = observed(&server.state(0));
    let [radiant, dire] = modules;
    let mut packs = [
        Pack::new(0, &public, radiant, options)?,
        Pack::new(1, &public, dire, options)?,
    ];
    match options.selection {
        HeroSelection::Fixed => {
            for pack in &packs {
                submit(server, pack, &[], true)?;
            }
        }
        HeroSelection::Pack => select_packs(server, &mut packs, options)?,
    }
    let public = observed(&server.state(0));
    for seat in packs.iter_mut().flat_map(|pack| &mut pack.seats) {
        seat.hero = public
            .slots
            .iter()
            .find(|row| row.slot == seat.slot)
            .and_then(|row| row.hero)
            .ok_or("draft left a seat without a hero")?;
    }
    Ok(packs)
}

fn select_packs(server: &mut LocalLobby, packs: &mut [Pack; 2], options: &Options) -> Result<()> {
    let mut drafts = [packs[0].lua(options)?, packs[1].lua(options)?];
    for draft in &mut drafts {
        draft.prepare_selection().map_err(binding)?;
    }
    let mut prior_failures = [0u32; 2];
    for frame in 0..MAX_FRAMES {
        let state = server.state(frame * 2000 / bota_core::rules::TICKS_PER_SECOND);
        let public = observed(&state);
        if public.slots.iter().all(|row| row.ready) {
            break;
        }
        for (pack, draft) in packs.iter_mut().zip(&mut drafts) {
            if public
                .slots
                .iter()
                .filter(|row| row.team == TEAMS[pack.side])
                .all(|row| row.ready)
            {
                continue;
            }
            draft
                .refresh_selection_lobby(options.map, options.rules, &public)
                .map_err(binding)?;
            let outcome = draft_frame(draft, frame * 2, &mut prior_failures[pack.side])?;
            pack.draft_stats.failures += u64::from(outcome.failures);
            pack.draft_stats.fuel_exhaustions += u64::from(outcome.fuel_exhaustions);
            let frame_cap = frame + 1 == MAX_FRAMES;
            pack.draft_stats.fallback |= outcome.fallback || (frame_cap && !outcome.complete);
            if pack.sources.prepare && !outcome.init_failed {
                pack.frames.push(state.clone());
            }
            submit(
                server,
                pack,
                &draft.selection_proposals(),
                outcome.complete || frame_cap,
            )?;
        }
    }
    Ok(())
}

fn submit(
    server: &mut LocalLobby,
    pack: &Pack,
    proposals: &[BotSeat],
    fallback: bool,
) -> Result<()> {
    let public = observed(&server.state(0));
    for seat in &pack.seats {
        if public
            .slots
            .iter()
            .any(|row| row.slot == seat.slot && row.ready)
        {
            continue;
        }
        if proposals
            .iter()
            .find(|proposal| proposal.slot == seat.slot)
            .is_some_and(|proposal| server.pick_and_ready(seat.slot, proposal.hero))
        {
            continue;
        }
        if fallback
            && !std::iter::once(seat.hero)
                .chain(public.heroes.iter().copied())
                .any(|hero| server.pick_and_ready(seat.slot, hero))
        {
            return Err(format!(
                "no hero remains for {:?} slot {}",
                TEAMS[pack.side], seat.slot.0
            )
            .into());
        }
    }
    Ok(())
}

fn observed(state: &ServerMsg) -> Lobby {
    let mut lobby = Lobby::default();
    lobby.observe(state);
    lobby
}

pub(super) fn team_name(team: Team) -> &'static str {
    match team {
        Team::Radiant => "radiant",
        Team::Dire => "dire",
        Team::Neutral | Team::Demo => "draw",
    }
}
