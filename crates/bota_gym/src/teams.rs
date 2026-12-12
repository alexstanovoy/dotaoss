//! Two-team scheduling. A parallel match keeps one worker for the opposing team.
use std::sync::mpsc::sync_channel;
use bota_bot::Bot;
use bota_client_core::ClientSession;
use bota_proto::{EventKind, ServerMsg, Team, UnitKind};
use crate::{GymError, Privileged, Seated, seated::Controller};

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
    sessions: Vec<ClientSession>,
}

impl Seated<Privileged> {
    /// Play an already drafted pair. Keep the same decision and issue order in both modes.
    /// The observer receives both controllers after each decision, including one at a cutoff.
    pub fn play_teams<B: Bot + Send>(
        &mut self,
        [mut radiant, mut dire]: [Box<B>; 2],
        parallel: bool,
        mut observe: impl FnMut([&B; 2]),
    ) -> Result<[TeamStats; 2], GymError> {
        self.validate(&[radiant.as_mut(), dire.as_mut()])?;
        let split = radiant.seats().len();
        if split + dire.seats().len() != self.seat_count()
            || self.sessions.iter().enumerate().any(|(i,s)| {
                s.team() != if i < split {Team::Radiant} else {Team::Dire}
            })
            || self.session(radiant.seats()[0])?.team() != Team::Radiant
        {
            return Err(GymError::Config("two complete teams in Radiant, Dire order required"));
        }
        std::thread::scope(|scope| {
            let (dispatch, jobs) = sync_channel::<Job<B>>(1);
            let (results, receive) = sync_channel(1);
            if parallel {
                std::thread::Builder::new()
                    .name("arena-dire".into())
                    .stack_size(16 << 20)
                    .spawn_scoped(scope, move || {
                        for mut job in jobs {
                            let tick = job.sessions[0].current().expect("seated turn").tick;
                            let result = job.controller.think(job.bot.as_mut(), &job.sessions, tick);
                            if results.send((job, result)).is_err() {
                                break;
                            }
                        }
                    })
                    .map_err(|e| GymError::Match(e.to_string()))?;
            }
            let mut totals = [TeamStats::default(); 2];
            loop {
                let tick = self.tick();
                self.poisoned = true;
                if parallel {
                    let job = Job {
                        bot: dire,
                        controller: self.controllers.pop().expect("validated team pair"),
                        sessions: self.sessions.split_off(split),
                    };
                    dispatch.send(job).map_err(|_| GymError::Stopped)?;
                    let left = self.controllers[0].think(radiant.as_mut(), &self.sessions, tick);
                    let (mut job, right) = receive.recv().map_err(|_| GymError::Stopped)?;
                    self.sessions.append(&mut job.sessions);
                    self.controllers.push(job.controller);
                    dire = job.bot;
                    left?;
                    right?;
                } else {
                    self.controllers[0].think(radiant.as_mut(), &self.sessions[..split], tick)?;
                    self.controllers[1].think(dire.as_mut(), &self.sessions[split..], tick)?;
                }
                observe([&radiant, &dire]);
                self.poisoned = false;
                if self.game.tick_limit().is_some_and(|limit| tick >= limit) {
                    return Ok(totals);
                }
                self.submit()?;
                for (seat,batch) in self.orders.iter().enumerate() {
                    totals[usize::from(seat >= split)].issued += batch.len() as u64;
                }
                let step = self.advance(1, |step| {
                    for command in &step.orders {
                        totals[usize::from(usize::from(command.slot.0) >= split)].released += 1;
                    }
                    for (seat, stream) in step.streams.iter().enumerate() {
                        totals[usize::from(seat >= split)].rejected += stream.iter().filter(|m| matches!(m.as_wire(),Some(ServerMsg::OrderRejected {..}))).count() as u64;
                    }
                    for event in &step.events {
                        if let bota_server::game::Event::Fact {
                            kind: EventKind::StructureDestroyed { team,kind: UnitKind::Tower,.. },..
                        } = event && let Some(loser) = bota_core::side_index(*team) {
                            totals[1-loser].towers += 1;
                        }
                    }
                })?;
                if step.winner.is_some() {
                    return Ok(totals);
                }
            }
        })
    }
}
