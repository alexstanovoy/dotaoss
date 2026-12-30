//! Two-team scheduling. A parallel match keeps one worker for the opposing team.
use crate::{GymError, Privileged, Seated, seated::Controller};
use dotaoss_bot_sdk::{Bot, BotSession};
use dotaoss_proto::{EventKind, ServerMsg, Team, UnitKind};
use std::sync::mpsc::sync_channel;

/// Authoritative totals for an arena observer. Never passed to a controller.
#[derive(Clone, Copy, Default)]
pub struct TeamStats {
    pub issued: u64,
    pub released: u64,
    pub rejected: u64,
    pub towers: u32,
}

struct Job<B> {
    bot: Box<B>,
    controller: Controller,
    sessions: Vec<BotSession>,
}

/// Default worker thread stack size in bytes (16 MiB) for parallel two-team matches.
pub const DEFAULT_TEAM_STACK_SIZE: usize = 16 << 20;

impl Seated<Privileged> {
    /// Play an already drafted pair. Keep the same decision and issue order in both modes.
    /// The observer receives both controllers after each decision, including one at a cutoff.
    pub fn play_teams<B: Bot + Send>(
        &mut self,
        teams: [Box<B>; 2],
        parallel: bool,
        observe: impl FnMut([&B; 2]),
    ) -> Result<[TeamStats; 2], GymError> {
        self.play_teams_with_stack(teams, parallel, DEFAULT_TEAM_STACK_SIZE, observe)
    }

    /// Play an already drafted pair with a caller-specified worker stack size when `parallel` is true.
    pub fn play_teams_with_stack<B: Bot + Send>(
        &mut self,
        [mut radiant, mut dire]: [Box<B>; 2],
        parallel: bool,
        stack_size: usize,
        mut observe: impl FnMut([&B; 2]),
    ) -> Result<[TeamStats; 2], GymError> {
        self.validate(&[radiant.as_mut(), dire.as_mut()])?;
        let split = radiant.seats().len();
        if split + dire.seats().len() != self.seat_count()
            || self
                .sessions
                .iter()
                .enumerate()
                .any(|(i, s)| s.team() != if i < split { Team::Radiant } else { Team::Dire })
            || self.session(radiant.seats()[0])?.team() != Team::Radiant
        {
            return Err(GymError::Config(
                "two complete teams in Radiant, Dire order required",
            ));
        }
        let dire_seats = dire.seats().to_vec();
        std::thread::scope(|scope| {
            let (dispatch, jobs) = sync_channel::<Job<B>>(1);
            let (results, receive) = sync_channel(1);
            if parallel {
                std::thread::Builder::new()
                    .name("arena-dire".into())
                    .stack_size(stack_size)
                    .spawn_scoped(scope, move || {
                        let mut anchored = false;
                        for mut job in jobs {
                            if !anchored {
                                job.bot.set_stack_bytes(stack_size);
                                anchored = true;
                            }
                            let tick = job.sessions[0].current().expect("seated turn").tick.index();
                            let result =
                                job.controller.think(job.bot.as_mut(), &job.sessions, tick);
                            if results.send((job, result)).is_err() {
                                break;
                            }
                        }
                    })
                    .map_err(|e| GymError::Match(e.to_string()))?;
            }
            let mut totals = [TeamStats::default(); 2];
            let mut dire = Some(dire);
            let mut issued = [0; 2];
            self.run(
                |game| {
                    let tick = game.tick();
                    game.poisoned = true;
                    if parallel {
                        let job = Job {
                            bot: dire.take().expect("one pending decision"),
                            controller: game.controllers.pop().expect("validated team pair"),
                            sessions: game.sessions.split_off(split),
                        };
                        dispatch.send(job).map_err(|_| GymError::Stopped)?;
                        let left =
                            game.controllers[0].think(radiant.as_mut(), &game.sessions, tick);
                        let (mut job, right) = receive.recv().map_err(|_| GymError::Stopped)?;
                        game.sessions.append(&mut job.sessions);
                        game.controllers.push(job.controller);
                        dire = Some(job.bot);
                        left?;
                        right?;
                    } else {
                        game.controllers[0].think(
                            radiant.as_mut(),
                            &game.sessions[..split],
                            tick,
                        )?;
                        game.controllers[1].think(
                            dire.as_deref_mut().expect("sequential controller"),
                            &game.sessions[split..],
                            tick,
                        )?;
                    }
                    observe([
                        &radiant,
                        dire.as_deref().expect("joined opposing controller"),
                    ]);
                    if game.game.tick_limit().is_some_and(|limit| tick >= limit) {
                        game.poisoned = false;
                        return Ok(());
                    }
                    game.submit()?;
                    for (seat, batch) in game.orders.iter().enumerate() {
                        issued[usize::from(seat >= split)] += batch.len() as u64;
                    }
                    Ok(())
                },
                |step| {
                    for command in &step.orders {
                        totals[usize::from(dire_seats.contains(&command.slot))].released += 1;
                    }
                    for (seat, stream) in step.streams.iter().enumerate() {
                        totals[usize::from(seat >= split)].rejected += stream
                            .iter()
                            .filter(|m| {
                                matches!(m.as_wire(), Some(ServerMsg::OrderRejected { .. }))
                            })
                            .count()
                            as u64;
                    }
                    for event in &step.events {
                        if let dotaoss_world::Event::Fact {
                            kind:
                                EventKind::StructureDestroyed {
                                    team,
                                    kind: UnitKind::Tower,
                                    ..
                                },
                            ..
                        } = event
                            && let Some(loser) = dotaoss_core::side_index(*team)
                        {
                            totals[1 - loser].towers += 1;
                        }
                    }
                },
                true,
            )?;
            for (team, count) in totals.iter_mut().zip(issued) {
                team.issued = count;
            }
            Ok(totals)
        })
    }
}
