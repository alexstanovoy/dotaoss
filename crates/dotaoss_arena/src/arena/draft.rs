use dotaoss_bot_sdk::draft::{
    MAX_FRAMES, cm_captain_for as cm_captain, cm_fallback, cm_team_picks,
};

use dotaoss_client_sdk::Lobby;
use dotaoss_gym::LocalLobby;
use dotaoss_proto::{CaptainsModePhase, CaptainsModeState, ServerMsg, Team};

use super::{Result, TEAMS, binding, options::Options};
use dotaoss_lua::{
    BotSeat, CmAction, Keys, LuaTeam, ModuleBank,
    native::{HeroSelection, Pack as Scripts},
};

const CM_STEP_MS: u32 = 500;
const MAX_CM_ARENA_STEPS: u32 = 3_000;

#[derive(Clone, Debug, serde::Serialize)]
pub(super) struct CmDraftSummary {
    pub first_pick: &'static str,
    pub radiant_captain: Option<u8>,
    pub dire_captain: Option<u8>,
    pub bans: Vec<u16>,
    pub radiant_picks: Vec<u16>,
    pub dire_picks: Vec<u16>,
}

impl CmDraftSummary {
    pub(super) fn from_lobby(lobby: &LocalLobby) -> Option<Self> {
        let draft = lobby.cm_draft()?;
        Some(Self {
            first_pick: team_name(draft.first_pick()),
            radiant_captain: draft
                .captain(Team::Radiant)
                .map(dotaoss_proto::SlotId::index),
            dire_captain: draft.captain(Team::Dire).map(dotaoss_proto::SlotId::index),
            bans: draft.bans().iter().map(|hero| hero.0).collect(),
            radiant_picks: draft
                .team_picks(Team::Radiant)
                .iter()
                .map(|hero| hero.0)
                .collect(),
            dire_picks: draft
                .team_picks(Team::Dire)
                .iter()
                .map(|hero| hero.0)
                .collect(),
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct DraftStats {
    pub failures: u64,
    pub fuel_exhaustions: u64,
    pub fallback: bool,
}

pub(super) struct Pack {
    side: usize,
    seats: Vec<BotSeat>,
    sources: Scripts,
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
            sources: Scripts::new(modules, options.limits).map_err(binding)?,
            frames: Vec::new(),
            draft_stats: DraftStats::default(),
        })
    }

    fn lua(&self, options: &Options, aot_explain: bool) -> Result<LuaTeam> {
        let keys = Keys {
            hash: options.hash[self.side],
            random: options.seed,
        };
        let mut team = self
            .sources
            .team_with_aot_explain(
                TEAMS[self.side],
                &self.seats,
                options.initialization_fuel,
                keys,
                aot_explain,
            )
            .map_err(binding)?;
        team.set_stack_bytes(dotaoss_lua::required_stack_size(&options.limits));
        Ok(team)
    }

    pub(super) fn gameplay(&self, options: &Options) -> Result<LuaTeam> {
        let mut lua = self.lua(options, dotaoss_lua::aot_enabled())?;
        if !self.frames.is_empty() {
            lua.replay_selection(options.map, options.rules, &self.frames)?;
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
    if server.is_captains_mode() {
        select_captains_mode(server, &mut packs, options)?;
    } else {
        match options.selection {
            HeroSelection::Fixed => {
                for pack in &packs {
                    submit(server, pack, &[], true)?;
                }
            }
            HeroSelection::Pack => select_packs(server, &mut packs, options)?,
        }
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

fn select_captains_mode(
    server: &mut LocalLobby,
    packs: &mut [Pack; 2],
    options: &Options,
) -> Result<()> {
    let mut drafts = if options.selection == HeroSelection::Pack {
        let mut teams = [packs[0].lua(options, false)?, packs[1].lua(options, false)?];
        for draft in &mut teams {
            draft.prepare_selection().map_err(binding)?;
        }
        Some(teams)
    } else {
        None
    };
    let has_script = drafts.as_ref().map_or([false, false], |teams| {
        [
            teams[0].has_hero_selection_script(),
            teams[1].has_hero_selection_script(),
        ]
    });
    let mut prior_failures = [0u32; 2];
    let mut abandoned = [false; 2];
    let mut side_frames = [0u32; 2];

    for step in 0..MAX_CM_ARENA_STEPS {
        if server.cm_is_complete() {
            break;
        }
        let mut acted = false;
        for side in 0..2 {
            if server.cm_is_complete() {
                break;
            }
            let state = server.state(step.saturating_mul(CM_STEP_MS));
            let public = observed(&state);
            if has_script[side]
                && !abandoned[side]
                && let Some(drafts) = drafts.as_mut()
            {
                let draft = &mut drafts[side];
                let outcome = draft.draft(
                    options.map,
                    options.rules,
                    &public,
                    side_frames[side] * 2,
                    &mut prior_failures[side],
                )?;
                side_frames[side] += 1;
                packs[side].draft_stats.failures += u64::from(outcome.failures);
                packs[side].draft_stats.fuel_exhaustions += u64::from(outcome.fuel_exhaustions);
                if outcome.fallback {
                    abandoned[side] = true;
                    packs[side].draft_stats.fallback = true;
                }
                if packs[side].sources.workshop() && !outcome.init_failed {
                    packs[side].frames.push(state.clone());
                }
                let actions = draft.take_cm_actions();
                let proposals = draft.selection_proposals();
                if let Some(cm) = public.cm_state() {
                    acted |= apply_local_cm_actions(server, &packs[side], cm, &actions);
                    if cm.phase == CaptainsModePhase::HeroAssign {
                        for proposal in proposals {
                            acted |= server.pick_and_ready(proposal.slot, proposal.hero);
                        }
                    }
                }
            } else {
                acted |= cm_fallback_step(server, &packs[side], &public);
            }
        }
        if !server.cm_is_complete() && !acted {
            server.advance_cm(CM_STEP_MS);
        }
    }
    for _ in 0..MAX_CM_ARENA_STEPS {
        if server.cm_is_complete() {
            break;
        }
        let Some(step) = server
            .cm_draft()
            .and_then(dotaoss_core::CaptainsModeDraft::next_clock_boundary_ms)
        else {
            break;
        };
        server.advance_cm(step.max(1));
    }
    Ok(())
}

fn apply_local_cm_actions(
    server: &mut LocalLobby,
    pack: &Pack,
    cm: &CaptainsModeState,
    actions: &[CmAction],
) -> bool {
    let team = TEAMS[pack.side];
    let captain = cm_captain(cm, team);
    let mut acted = false;
    for &action in actions {
        match action {
            CmAction::SetCaptain { slot } => {
                acted |= server.cm_set_captain(pack.seats[0].slot, slot);
            }
            CmAction::Ban { hero } => {
                if let Some(cap) = captain {
                    acted |= server.cm_ban(cap, hero);
                }
            }
            CmAction::Pick { hero } => {
                if let Some(cap) = captain {
                    acted |= server.cm_pick(cap, hero);
                }
            }
        }
    }
    acted
}

fn cm_fallback_step(server: &mut LocalLobby, pack: &Pack, public: &Lobby) -> bool {
    let Some(cm) = public.cm_state() else {
        return false;
    };
    let team = TEAMS[pack.side];
    let first = pack.seats[0];
    if let Some(action) = cm_fallback(cm, team, &public.heroes, Some(first.slot), Some(first.hero))
    {
        return apply_local_cm_actions(server, pack, cm, &[action]);
    }
    if cm.phase != CaptainsModePhase::HeroAssign {
        return false;
    }
    let pool = cm_team_picks(cm, team);
    let mut acted = false;
    for seat in &pack.seats {
        if !public
            .slots
            .iter()
            .any(|row| row.slot == seat.slot && row.hero.is_some())
        {
            acted |= pool
                .iter()
                .any(|&hero| server.pick_and_ready(seat.slot, hero));
        }
    }
    acted
}

fn select_packs(server: &mut LocalLobby, packs: &mut [Pack; 2], options: &Options) -> Result<()> {
    let mut drafts = [packs[0].lua(options, false)?, packs[1].lua(options, false)?];
    for draft in &mut drafts {
        draft.prepare_selection().map_err(binding)?;
    }
    let mut prior_failures = [0u32; 2];
    for frame in 0..MAX_FRAMES {
        let state = server.state(frame * 2000 / dotaoss_core::rules::TICKS_PER_SECOND);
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
            let outcome = draft.draft(
                options.map,
                options.rules,
                &public,
                frame * 2,
                &mut prior_failures[pack.side],
            )?;
            pack.draft_stats.failures += u64::from(outcome.failures);
            pack.draft_stats.fuel_exhaustions += u64::from(outcome.fuel_exhaustions);
            let frame_cap = frame + 1 == MAX_FRAMES;
            pack.draft_stats.fallback |= outcome.fallback || (frame_cap && !outcome.complete);
            if pack.sources.workshop() && !outcome.init_failed {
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
            && !dotaoss_bot_sdk::draft::fallback(Some(seat.hero), &public.heroes)
                .any(|hero| server.pick_and_ready(seat.slot, hero))
        {
            return Err(format!(
                "no hero remains for {:?} slot {}",
                TEAMS[pack.side],
                seat.slot.index()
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
