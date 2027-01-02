//! What a kill pays, what the clock pays, and getting a hero back on its feet.

use dotaoss_core::{
    GoldRange, HERO, ModifierKind, assist_gold, denied_xp, fountain_landing_aim, fountain_pos,
    hero_bounty, hero_def, hero_kill_xp, kind_def, passive_gold_at, rules,
};
use dotaoss_proto::{EventKind, GoldWhy, Payment, Team, UnitKind, Vec2};

use super::cadence::{beats, period_of};
use crate::game::{
    Bounty, Def, Drift, Entity, Event, EventVisibility, GoldPool, KILL_CREDIT_WINDOW_TICKS, Landed,
    LandingBody, Level, Modifier, Purpose, RespawnSpot, World, wire_id,
};

use super::fight::{Killer, other_side};

/// Net worths around a hero's fall, before it moved any gold.
#[derive(Clone, Copy, Debug)]
struct Worths {
    /// The fallen hero's own.
    fallen: i32,
    /// Its side's, its own included.
    fallen_side: i64,
    /// The side that brought it down.
    killer_side: i64,
}

/// What a payment gave a seat: what its purse took, and what the gold was worth before the
/// purse's cap, which is more only when the purse was full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Payout {
    pub paid: i32,
    pub gross: i32,
}

impl std::ops::AddAssign for Payout {
    fn add_assign(&mut self, other: Payout) {
        self.paid = self.paid.saturating_add(other.paid);
        self.gross = self.gross.saturating_add(other.gross);
    }
}

/// Every seat's gold and the worth of its credits before the cap, at one moment.
struct GoldMarks {
    gold: Vec<i32>,
    gross: Vec<i64>,
}

/// Who receives a hero's bounty and whether this death ends a killing streak.
struct HeroCredit {
    credited: Option<usize>,
    earners: Vec<usize>,
    counts_as_kill: bool,
}

/// The side a fall's team bounty goes to: a lane building's enemy, and for a neutral the side
/// of whoever struck the blow.
fn team_bounty_earners(side: Team, killer_team: Option<Team>) -> Option<Team> {
    if side == Team::Neutral {
        killer_team
    } else {
        Some(other_side(side))
    }
}

impl World {
    /// Hands out passive gold (and carried `bonus_gpm`) every tick after the horn, and
    /// redistributes abandoned players' held gold and passive income to active teammates every 1s
    /// (`ECON-06`: `dota_gold_redistribute_time = 1.0`).
    pub fn passive_gold(&mut self) {
        let horn = self.schedule().horn;
        if self.clock() <= horn {
            return;
        }
        let since = self.clock() - horn;
        let due = passive_gold_at(since);
        let ticks_per_min = u64::from(rules::TICKS_PER_SECOND) * 60;
        for index in 0..self.seats.len() {
            if self.seats[index].abandoned {
                if due > 0 {
                    self.seats[index].earn_gold(due, GoldPool::Reliable);
                }
                continue;
            }
            let mut gain = due;
            if let Some(hero) = self.seats[index].unit {
                let mut gpm = self.stats.get(hero).map_or(0, |s| s.bonus_gpm).max(0);
                if let Some(mods) = self.modifiers.get(hero) {
                    let aura_gpm = mods
                        .effective(&self.modifiers)
                        .filter_map(|m| match m.kind {
                            ModifierKind::Spell {
                                ability: dotaoss_core::NeutralAbility::ProspectingAura,
                                level,
                                ..
                            } => Some(dotaoss_core::prospecting_aura_gpm(level)),
                            _ => None,
                        })
                        .max()
                        .unwrap_or(0);
                    gpm += aura_gpm;
                }
                if gpm > 0 {
                    let gpm = u64::from(gpm as u32);
                    let now = u64::from(since) * gpm / ticks_per_min;
                    let prev = u64::from(since - 1) * gpm / ticks_per_min;
                    gain += now.saturating_sub(prev) as i32;
                }
            }
            if gain > 0 {
                self.award_gold(index, gain, GoldPool::Reliable);
            }
        }
        if beats(since, period_of(rules::TICKS_PER_SECOND)) {
            self.redistribute_abandoned_gold();
        }
    }

    fn redistribute_abandoned_gold(&mut self) {
        for index in 0..self.seats.len() {
            if !self.seats[index].abandoned || self.seats[index].gold <= 0 {
                continue;
            }
            let team = self.seats[index].team;
            let mut allies = [0usize; dotaoss_proto::MAX_SEATS];
            let mut count = 0usize;
            for (i, seat) in self.seats.iter().enumerate() {
                if seat.team == team && !seat.abandoned {
                    allies[count] = i;
                    count += 1;
                }
            }
            if count == 0 {
                continue;
            }
            let share = self.seats[index].gold / count as i32;
            if share <= 0 {
                continue;
            }
            let given = self.seats[index].spend_gold(share * count as i32);
            if self.heed(given).is_none() {
                continue;
            }
            for &ally in &allies[..count] {
                self.seats[ally].earn_gold(share, GoldPool::Reliable);
            }
        }
    }

    pub fn award_gold(&mut self, index: usize, amount: i32, pool: GoldPool) -> i32 {
        let bonus = self.seats[index]
            .unit
            .map_or(0, |unit| self.oracle_fool_gold_bonus_pct(unit));
        let award = i64::from(amount) * (100 + i64::from(bonus)) / 100;
        self.seats[index].earn_gold(
            award.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            pool,
        )
    }

    /// Pays experience to each hero seat, including seats awaiting respawn.
    pub fn passive_experience(&mut self, events: &mut Vec<Event>) {
        let since = self.clock().saturating_sub(self.schedule().horn);
        if since < rules::PASSIVE_XP_FIRST
            || !beats(
                since - rules::PASSIVE_XP_FIRST,
                period_of(rules::PASSIVE_XP_INTERVAL),
            )
        {
            return;
        }
        for index in 0..self.seats.len() {
            if self.seats[index].unit.is_some() && !self.seats[index].abandoned {
                self.grant_xp(index, 1, events);
            }
        }
    }

    /// Emits a private-to-team [`EventKind::Paid`] gold credit event into `self.events`.
    pub fn emit_gold_paid(
        &mut self,
        seat_idx: usize,
        amount: i32,
        gross: i32,
        why: GoldWhy,
        from: Option<Entity>,
    ) {
        if gross <= 0 {
            return;
        }
        let Some(seat) = self.seats.get(seat_idx) else {
            return;
        };
        let (to, team) = (seat.slot, seat.team);
        let source_told_to = from.map_or(EventVisibility::Everyone, |src| {
            self.who_may_know(src, None)
        });
        self.events.push(Event::Fact {
            kind: EventKind::Paid {
                to,
                team,
                payment: Payment::Gold { amount, gross, why },
                from: from.map(wire_id),
            },
            visible_to: EventVisibility::OneTeam(team),
            gold_hidden_from: None,
            source_told_to,
        });
    }

    /// Emits one [`EventKind::Paid`] event per seat whose gold gross increased since `before`.
    fn emit_gold_paid_since(
        &self,
        before: &GoldMarks,
        why: GoldWhy,
        from: Option<Entity>,
        events: &mut Vec<Event>,
    ) {
        debug_assert_eq!(before.gold.len(), self.seats.len());
        debug_assert_eq!(before.gross.len(), self.seats.len());
        let source_told_to = from.map_or(EventVisibility::Everyone, |src| {
            self.who_may_know(src, None)
        });
        let from_wire = from.map(wire_id);
        for (seat, (&gold, &gross)) in self.seats.iter().zip(before.gold.iter().zip(&before.gross))
        {
            let credited = seat.gold_gross().saturating_sub(gross);
            if credited > 0 {
                events.push(Event::Fact {
                    kind: EventKind::Paid {
                        to: seat.slot,
                        team: seat.team,
                        payment: Payment::Gold {
                            amount: seat.gold - gold,
                            gross: i32::try_from(credited).unwrap_or(i32::MAX),
                            why,
                        },
                        from: from_wire,
                    },
                    visible_to: EventVisibility::OneTeam(seat.team),
                    gold_hidden_from: None,
                    source_told_to,
                });
            }
        }
    }

    /// Credits gold and XP for a unit fall, emitting [`EventKind::Paid`] events for every payout.
    pub fn pay_for_report(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Killer>,
        events: &mut Vec<Event>,
    ) -> Payout {
        let fallen = fall.root;
        let at = self.pos(fall.body).or(fall.pos).unwrap_or(Vec2::ZERO);
        let credit = self.hero_credit(fallen, killer);
        let reward_source = credit
            .as_ref()
            .and_then(|credit| credit.credited)
            .and_then(|index| self.seats[index].unit)
            .map(|unit| self.killer(unit))
            .or(killer);
        let counts_as_kill = credit.as_ref().is_some_and(|credit| credit.counts_as_kill);
        let Some((mut bounty, fallen_seat, worths)) = self.price_of_fall(fallen, counts_as_kill)
        else {
            return Payout::default();
        };
        let camp_stack = self.camp_home.get(fallen).copied();
        if camp_stack.is_some_and(|ch| ch.stacked) {
            bounty.gold = GoldRange::new(bounty.gold.min * 80 / 100, bounty.gold.max * 80 / 100);
            bounty.xp = bounty.xp * 80 / 100;
        }
        if self.wears_illusion(fallen)
            && killer.and_then(|killer| killer.kind) != Some(UnitKind::Hero)
        {
            bounty.xp = 0;
        }
        let Some(side) = self.team.get(fallen).copied() else {
            return Payout::default();
        };
        let killer_team = killer.and_then(|killer| killer.team);
        let denied = killer_team == Some(side);
        let reward_source = if !denied
            && self.is_observer_ward(fallen)
            && let Some(team) = killer_team
        {
            self.observer_ward_true_sight_provider(
                fallen,
                at,
                team,
                reward_source.map(|source| source.entity),
            )
            .map(|unit| self.killer(unit))
            .or(reward_source)
        } else {
            reward_source
        };
        let striker_seat = reward_source.and_then(|source| self.attributed_combat_seat(source));
        let mut paid = self.pay_death_components(
            (fallen, at),
            reward_source,
            bounty,
            credit.as_ref(),
            worths,
            events,
        );
        if bounty.team > 0 {
            let earners = team_bounty_earners(side, killer_team);
            let before = self.gold_marks();
            paid += self.payout_to(striker_seat, |world| {
                world.pay_team_bounty(earners, denied, bounty.team, striker_seat)
            });
            let why = if self.lairs.iter().any(|lair| lair.unit == Some(fallen)) {
                GoldWhy::Boss
            } else {
                GoldWhy::Team
            };
            self.emit_gold_paid_since(&before, why, Some(fallen), events);
        }
        if denied {
            self.award_denial_xp(fallen, at, side, bounty.xp, events);
            return paid;
        }
        let xp = self.controlled_victim_xp(fallen, bounty.xp);
        if let Some(stacker_slot) = camp_stack.and_then(|ch| ch.stacked_by)
            && let Some(stacker_idx) = self.seats.iter().position(|s| s.slot == stacker_slot)
            && killer_team == Some(self.seats[stacker_idx].team)
            && striker_seat != Some(stacker_idx)
        {
            let stack_gold = paid.paid * 30 / 100;
            if stack_gold > 0 {
                let before_gross = self.seats[stacker_idx].gold_gross();
                let amount = self.award_gold(stacker_idx, stack_gold, GoldPool::Unreliable);
                let gross = i32::try_from(
                    self.seats[stacker_idx]
                        .gold_gross()
                        .saturating_sub(before_gross),
                )
                .unwrap_or(i32::MAX);
                self.emit_gold_paid(stacker_idx, amount, gross, GoldWhy::Team, Some(fallen));
            }
            let stack_xp = xp * 25 / 100;
            if stack_xp > 0 {
                self.grant_xp(stacker_idx, stack_xp, events);
            }
        }
        if side == Team::Neutral && self.kind.get(fallen) == Some(&UnitKind::CreepNeutral) {
            let guaranteed = striker_seat.map(|seat| (seat, killer.map(|source| source.entity)));
            self.grant_xp_around(at, None, xp, guaranteed, false, events);
            return paid;
        }
        let Some(earners) = killer_team else {
            return paid;
        };
        let killer_seat = fallen_seat.and(striker_seat);
        let guaranteed = killer_seat.map(|seat| (seat, killer.map(|source| source.entity)));
        self.grant_xp_around(
            at,
            Some(earners),
            xp,
            guaranteed,
            fallen_seat.is_some(),
            events,
        );
        if let Some(fallen_seat) = fallen_seat {
            self.award_cloak_and_dagger_xp(Some(fallen_seat), earners, killer_seat, events);
        } else if self.kind.get(fallen) == Some(&UnitKind::Courier) {
            self.award_cloak_and_dagger_xp(None, earners, striker_seat, events);
        }
        paid
    }

    /// A dominated or persuaded victim pays half its experience, wherever its controller
    /// stands (`gamecode-742.md`, the experience split; Oracle B17's persuaded Centaur).
    fn controlled_victim_xp(&self, fallen: Entity, xp: i32) -> i32 {
        let dominated = self.modifiers.get(fallen).is_some_and(|held| {
            held.effective(&self.modifiers)
                .any(|held| matches!(held.kind, dotaoss_core::ModifierKind::Dominated { .. }))
        });
        if dominated || self.is_persuaded(fallen) {
            xp / 2
        } else {
            xp
        }
    }

    fn award_denial_xp(
        &mut self,
        fallen: Entity,
        at: Vec2,
        side: Team,
        xp: i32,
        events: &mut Vec<Event>,
    ) {
        if self
            .kind
            .get(fallen)
            .is_some_and(|&kind| kind_def(kind).lane_creep)
        {
            self.grant_xp_around(
                at,
                Some(other_side(side)),
                denied_xp(xp),
                None,
                false,
                events,
            );
        }
    }

    /// Credits the bounty and each additional gold component before the
    /// contribution ledger is spent by the scoreboard's assist stage.
    fn pay_death_components(
        &mut self,
        (fallen, at): (Entity, Vec2),
        killer: Option<Killer>,
        bounty: Bounty,
        credit: Option<&HeroCredit>,
        worths: Option<Worths>,
        events: &mut Vec<Event>,
    ) -> Payout {
        let Some(&side) = self.team.get(fallen) else {
            return Payout::default();
        };
        let denied = killer.and_then(|killer| killer.team) == Some(side);
        let striker_seat = killer.and_then(|killer| self.attributed_combat_seat(killer));
        let before_kill = self.gold_marks();
        let bh_before = worths.is_some().then(|| self.gold_balances());
        let counts_last_hit = self.kind.get(fallen) != Some(&UnitKind::Courier);
        let mut paid = self.payout_to(striker_seat, |world| {
            world.credit_killer(
                killer.map(|killer| killer.entity),
                striker_seat,
                denied,
                worths.is_some(),
                counts_last_hit,
                bounty.gold,
            )
        });
        if striker_seat.is_none()
            && let Some(credit) = credit
            && !credit.earners.is_empty()
        {
            let share = self.roll_gold(bounty.gold)
                / i32::try_from(credit.earners.len()).unwrap_or(i32::MAX);
            self.pay_seats(credit.earners.iter().copied(), share, None);
        }
        self.emit_gold_paid_since(&before_kill, GoldWhy::KillBounty, Some(fallen), events);
        if let Some(mut worths) = worths
            && credit.is_some()
        {
            worths.killer_side = self.side_worth(other_side(side));
            let before = self.gold_marks();
            paid += self.payout_to(striker_seat, |world| {
                world.pay_assist_gold(fallen, at, other_side(side), worths, striker_seat)
            });
            self.emit_gold_paid_since(&before, GoldWhy::Assist, Some(fallen), events);
        }
        if let Some(bh_before) = bh_before {
            self.award_bounty_hunter_kill_bonuses(fallen, at, &bh_before);
        }
        if !denied && bounty.bonus > 0 && striker_seat.is_some() {
            let before = self.gold_marks();
            paid += self.payout_to(striker_seat, |world| {
                world.pay_flag_bonus(at, other_side(side), bounty.bonus, striker_seat)
            });
            self.emit_gold_paid_since(&before, GoldWhy::FlagbearerBonus, Some(fallen), events);
        }
        paid
    }

    /// What the fallen is worth, the seat it was a hero of and the net
    /// worths before gold moves. Only a credited hero kill or shared assisted
    /// kill claims First Blood and ends a streak; an undamaged creep/tower
    /// finish shares the base bounty without claiming those rewards [LIQ Gold].
    fn price_of_fall(
        &mut self,
        fallen: Entity,
        counts_as_kill: bool,
    ) -> Option<(Bounty, Option<usize>, Option<Worths>)> {
        let fallen_seat = self.seat_of(fallen);
        let Some(index) = fallen_seat else {
            if self.is_observer_ward(fallen) {
                // Live Dota 7.42 (build 7029): Observer Ward kill grants base 100
                // (`npc_dota_observer_wards.BountyGoldMin`) + floor(4 * gt_sec / 60) unreliable
                // gold and 70 (`OBSERVER_WARD_BASE_XP`) + floor(8 * gt_sec / 60) shared XP.
                let gt_sec =
                    self.clock().saturating_sub(self.schedule().horn) / rules::TICKS_PER_SECOND;
                let base_gold = dotaoss_core::unit_data::OBSERVER_WARD_DEF.bounty_gold.min;
                let gold_growth =
                    (dotaoss_core::engine_constants::OBSERVER_WARD_GOLD_PER_MIN as u32 * gt_sec
                        / 60) as i32;
                let xp_growth = (dotaoss_core::engine_constants::OBSERVER_WARD_XP_PER_MIN as u32
                    * gt_sec
                    / 60) as i32;
                let bounty = Bounty {
                    gold: GoldRange::exactly(base_gold + gold_growth),
                    bonus: 0,
                    team: 0,
                    xp: dotaoss_core::engine_constants::OBSERVER_WARD_BASE_XP + xp_growth,
                };
                return Some((bounty, None, None));
            }
            let bounty = self.bounty.get(fallen).copied()?;
            return Some((bounty, None, None));
        };
        let first_blood = counts_as_kill
            && !self.first_blood_claimed
            && self.seats.iter().all(|seat| seat.kills == 0);
        self.first_blood_claimed |= counts_as_kill;
        let seat = &self.seats[index];
        let (level, streak) = (i32::from(seat.level), i32::from(seat.streak));
        let bounty = Bounty {
            gold: GoldRange::exactly(hero_bounty(
                level,
                if counts_as_kill { streak } else { 0 },
                first_blood,
            )),
            bonus: 0,
            team: 0,
            xp: hero_kill_xp(seat.xp, if counts_as_kill { streak } else { 0 }, level),
        };
        let worth = self.owned_net_worth(seat);
        let fallen_team = seat.team;
        let seat = &mut self.seats[index];
        let loss = Self::death_gold_loss(worth, seat);
        let lost = seat.spend_gold(loss);
        let loss = self.heed(lost).map_or(0, |()| loss);
        let seat = &mut self.seats[index];
        seat.net_worth -= loss;
        if counts_as_kill {
            seat.streak = 0;
        }
        let fallen_unit = seat.unit;
        if let Some(hero) = fallen_unit {
            self.on_death_grisgris(hero, loss);
        }
        let worths = Worths {
            fallen: (worth - loss).max(0),
            fallen_side: self.side_worth(fallen_team),
            killer_side: self.side_worth(other_side(fallen_team)),
        };
        Some((bounty, fallen_seat, Some(worths)))
    }

    /// The gold a fall of a seat's hero takes: a share of its net worth `worth`, from its
    /// unreliable gold alone.
    pub fn death_gold_loss(worth: i32, seat: &crate::game::Seat) -> i32 {
        dotaoss_core::death_gold_loss(worth, seat.unreliable_gold())
    }

    fn counts_as_ground_net_worth(item: &crate::game::ItemStack) -> bool {
        !matches!(
            item.id,
            dotaoss_proto::ItemId::RAPIER
                | dotaoss_proto::ItemId::CHEESE
                | dotaoss_proto::ItemId::REFRESHER_SHARD
                | dotaoss_proto::ItemId::ROYALE_WITH_CHEESE
                | dotaoss_proto::ItemId::ROSHANS_BANNER
                | dotaoss_proto::ItemId::HORN_OF_BATTLE_GREATER
                | dotaoss_proto::ItemId::AEGIS
        ) && dotaoss_core::item_def(item.id).is_none_or(|def| {
            !def.drops_on_death
                && def.key != "item_ultimate_scepter_roshan"
                && def.key != "item_aghanims_shard_roshan"
        })
    }

    fn gifted_scepter_discount(seat: &crate::game::Seat) -> i32 {
        if !(seat.upgrades.scepter_blessing && seat.scepter_gifted) {
            return 0;
        }
        let blessing = dotaoss_core::consumed_upgrade_value(dotaoss_proto::HeroUpgrades {
            scepter_blessing: true,
            ..Default::default()
        });
        let scepter = dotaoss_core::item_def(dotaoss_core::SCEPTER_ITEM).map_or(4200, |d| d.cost);
        blessing.saturating_sub(scepter)
    }

    fn eaten_chainmail_worth(&self, seat: &crate::game::Seat) -> i32 {
        seat.unit
            .and_then(|u| self.modifiers.get(u))
            .map_or(0, |m| {
                m.effective(&self.modifiers)
                    .filter_map(|h| match h.kind {
                        ModifierKind::Stacks { effect, stacks, .. }
                            if effect == dotaoss_proto::EffectId::ARMOR_POWER_CHAINMAIL =>
                        {
                            Some(i32::from(stacks))
                        }
                        _ => None,
                    })
                    .sum::<i32>()
            })
            .saturating_mul(
                dotaoss_core::item_def(dotaoss_proto::ItemId::CHAINMAIL).map_or(550, |d| d.cost),
            )
    }

    fn free_rapier_worth(&self, seat: &crate::game::Seat) -> i32 {
        [seat.unit, seat.courier]
            .into_iter()
            .flatten()
            .filter_map(|unit| self.inventory.get(unit))
            .chain(std::iter::once(&seat.stash))
            .chain(self.inventory_role.iter().filter_map(|(unit, role)| {
                (role.counts_in_net_worth()
                    && self.owner.get(unit) == Some(&seat.slot)
                    && seat.unit != Some(unit)
                    && seat.courier != Some(unit))
                .then(|| self.inventory.get(unit))
                .flatten()
            }))
            .flat_map(|bag| bag.held())
            .filter(|item| {
                item.id == dotaoss_proto::ItemId::RAPIER
                    && item.owner == dotaoss_proto::SlotId::UNOWNED
            })
            .fold(0i32, |worth, item| {
                worth.saturating_add(item.wealth_value())
            })
    }

    /// A player's purse and the current value of their property on the ground or with their team.
    pub fn owned_net_worth(&self, seat: &crate::game::Seat) -> i32 {
        let carried = self
            .seats
            .iter()
            .filter(|member| member.team == seat.team)
            .flat_map(|member| {
                let bags = [member.unit, member.courier]
                    .into_iter()
                    .flatten()
                    .filter_map(|unit| self.inventory.get(unit));
                std::iter::once(&member.stash).chain(bags)
            })
            .flat_map(|bag| bag.held().chain(bag.town_portal.iter().flatten()));
        let ground = self
            .loot
            .iter()
            .filter(|(entity, _)| self.entities.contains(*entity))
            .map(|(_, loot)| &loot.0)
            .filter(|item| Self::counts_as_ground_net_worth(item));
        let held = seat
            .gold
            .saturating_add(dotaoss_core::consumed_upgrade_value(seat.upgrades))
            .saturating_sub(Self::gifted_scepter_discount(seat))
            .saturating_add(self.eaten_chainmail_worth(seat))
            .saturating_add(self.free_rapier_worth(seat));
        let specialist_bags = self.inventory_role.iter().filter_map(|(unit, role)| {
            (role.counts_in_net_worth()
                && self.team.get(unit) == Some(&seat.team)
                && !self
                    .seats
                    .iter()
                    .any(|member| member.unit == Some(unit) || member.courier == Some(unit)))
            .then(|| self.inventory.get(unit))
            .flatten()
        });
        carried
            .chain(
                specialist_bags
                    .chain(self.stashed_bags())
                    .flat_map(|bag| bag.held().chain(bag.town_portal.iter().flatten())),
            )
            .chain(ground)
            .filter(|item| item.owner == seat.slot)
            .fold(held, |worth, item| {
                worth.saturating_add(item.wealth_value())
            })
    }

    fn side_worth(&self, side: Team) -> i64 {
        self.seats
            .iter()
            .filter(|seat| seat.team == side)
            .map(|seat| i64::from(self.owned_net_worth(seat)))
            .sum()
    }

    /// Pays assist gold to living nearby heroes, the killer, and recent damage
    /// or debuff contributors even if distant or dead [LIQ Gold]. Each receives
    /// the same share through its own gold income modifier.
    /// The wiki does not specify an AoE-gold contribution window; we use the
    /// same twenty seconds as scoreboard assists as an explicit simulation policy.
    fn pay_assist_gold(
        &mut self,
        fallen: Entity,
        at: Vec2,
        earners: Team,
        worths: Worths,
        killer_seat: Option<usize>,
    ) -> i32 {
        let mut paid_seats = self.seats_near(at, earners, rules::ASSIST_GOLD_RADIUS, killer_seat);
        if let Some(index) = self.seat_of(fallen) {
            let slots = self.seats[index].assisted_by(self.tick, None);
            paid_seats.extend(
                slots
                    .into_iter()
                    .filter_map(|slot| self.seats.iter().position(|seat| seat.slot == slot)),
            );
        }
        paid_seats.retain(|&index| self.seats[index].team == earners);
        paid_seats.sort_unstable();
        paid_seats.dedup();
        let share = assist_gold(
            worths.fallen,
            paid_seats.len(),
            worths.killer_side,
            worths.fallen_side,
        );
        self.pay_seats(paid_seats, share, killer_seat)
    }

    /// Includes the killer's seat and counts each seat's living hero or substitutes once for proximity XP, assist gold and flagbearer gold.
    fn seats_near(
        &self,
        at: Vec2,
        side: Team,
        radius: i32,
        killer_seat: Option<usize>,
    ) -> Vec<usize> {
        let radius = rules::units(radius);
        let near = |unit| self.pos(unit).is_some_and(|pos| pos.within(at, radius));
        (0..self.seats.len())
            .filter(|&index| {
                let seat = &self.seats[index];
                seat.team == side
                    && (killer_seat == Some(index)
                        || seat.unit.is_some_and(|unit| {
                            self.alive(unit)
                                && (near(unit)
                                    || self.living_substitutes(unit).any(near)
                                    || self.linked_members(unit).any(near))
                        }))
            })
            .collect()
    }

    /// Pays each seat `amount` through its hero's gold income, in order.
    /// Answers what the killer's seat was paid.
    pub fn pay_seats(
        &mut self,
        seats: impl IntoIterator<Item = usize>,
        amount: i32,
        killer_seat: Option<usize>,
    ) -> i32 {
        let mut to_killer = 0;
        for index in seats {
            let paid = self.bounty_after(self.seats[index].unit, amount);
            let paid = self.award_gold(index, paid, GoldPool::Unreliable);
            if killer_seat == Some(index) {
                to_killer = paid;
            }
        }
        to_killer
    }

    /// Credits the seat of the killer: a deny, or a streak step for a hero and
    /// a last hit for anything else, with the gold drawn from `gold`. Answers
    /// the gold paid.
    fn credit_killer(
        &mut self,
        killer: Option<Entity>,
        striker_seat: Option<usize>,
        denied: bool,
        fallen_was_hero: bool,
        counts_last_hit: bool,
        gold: GoldRange,
    ) -> i32 {
        let Some(index) = striker_seat else {
            return 0;
        };
        if denied {
            self.seats[index].denies += 1;
            return 0;
        }
        if fallen_was_hero {
            self.seats[index].streak += 1;
        } else if counts_last_hit {
            self.seats[index].last_hits += 1;
        }
        // Weighted Dice roll a creep's bounty again and keep the better roll.
        let rolls = killer
            .filter(|_| !fallen_was_hero)
            .and_then(|killer| self.stats.get(killer))
            .map_or(1, |stats| stats.roll_count);
        let gold = self.roll_gold_times(gold, rolls);
        self.pay_seats([index], gold, Some(index))
    }

    /// Pays a fallen unit's team bounty: `team` to every seat of `earners`,
    /// the side that brought it down, living or not, or on a deny half of it
    /// to every seat of both sides, each through its hero's gold income.
    /// Answers what the striker's seat was paid.
    fn pay_team_bounty(
        &mut self,
        earners: Option<Team>,
        denied: bool,
        team: i32,
        striker_seat: Option<usize>,
    ) -> i32 {
        let share = if denied { team / 2 } else { team };
        let paid: Vec<usize> = (0..self.seats.len())
            .filter(|&index| denied || Some(self.seats[index].team) == earners)
            .collect();
        self.pay_seats(paid, share, striker_seat)
    }

    /// Sets a flagbearer's bonus: [`rules::FLAGBEARER_BONUS_GOLD`] and a
    /// share of one draw of its own gold range, drawn as it spawns.
    pub fn pledge_flag_bonus(&mut self, flagbearer: Entity) {
        let Some(range) = self.bounty.get(flagbearer).map(|bounty| bounty.gold) else {
            return;
        };
        let drawn = self.roll_gold(range);
        if let Some(bounty) = self.bounty.get_mut(flagbearer) {
            bounty.bonus =
                rules::FLAGBEARER_BONUS_GOLD + drawn * rules::FLAGBEARER_BONUS_BOUNTY_PCT / 100;
        }
    }

    /// Pays a fallen flagbearer's bonus to every seat of the earning side
    /// whose living hero stands within [`rules::FLAGBEARER_BONUS_RADIUS`],
    /// and to the killer's seat wherever it stands, each scaled by its own
    /// hero's gold income. Answers what the killer's seat was paid.
    fn pay_flag_bonus(
        &mut self,
        at: Vec2,
        earners: Team,
        bonus: i32,
        killer_seat: Option<usize>,
    ) -> i32 {
        let paid_seats = self.seats_near(at, earners, rules::FLAGBEARER_BONUS_RADIUS, killer_seat);
        self.pay_seats(paid_seats, bonus, killer_seat)
    }

    fn gold_balances(&self) -> Vec<i32> {
        self.seats.iter().map(|seat| seat.gold).collect()
    }

    fn gold_marks(&self) -> GoldMarks {
        GoldMarks {
            gold: self.gold_balances(),
            gross: self.seats.iter().map(|seat| seat.gold_gross()).collect(),
        }
    }

    /// Runs one payment to `seat` and answers what it gave the seat's purse and what that gold
    /// was worth before the purse's cap: `paid` is what the payment reports.
    fn payout_to(&mut self, seat: Option<usize>, payment: impl FnOnce(&mut Self) -> i32) -> Payout {
        let before = seat.map(|seat| self.seats[seat].gold_gross());
        let paid = payment(self);
        let gross = seat.zip(before).map_or(paid, |(seat, before)| {
            let earned = self.seats[seat].gold_gross().saturating_sub(before);
            i32::try_from(earned).unwrap_or(i32::MAX)
        });
        Payout { paid, gross }
    }

    /// One payout of a gold range, drawn evenly from it on the match's
    /// bounty stream. A range of one amount draws nothing.
    fn roll_gold(&mut self, range: GoldRange) -> i32 {
        self.roll_gold_times(range, 1)
    }

    /// As [`World::roll_gold`], drawn `rolls` times with the highest kept.
    pub fn roll_gold_times(&mut self, range: GoldRange, rolls: i32) -> i32 {
        if range.min >= range.max {
            if range.min > range.max {
                self.note_drift(Drift::new("a bounty range runs backwards"));
            }
            return range.min;
        }
        let span = range.max.abs_diff(range.min).saturating_add(1);
        let rolled = (0..rolls.max(1))
            .map(|_| range.min + self.rng.global(Purpose::Bounty).below(span) as i32)
            .max()
            .unwrap_or(range.min);
        debug_assert!((range.min..=range.max).contains(&rolled));
        rolled
    }

    /// Adds blows a seat's hero landed on enemy heroes and structures to
    /// that seat's damage totals.
    pub fn credit_damage(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(index) = blow.source.and_then(|source| self.combat_seat_of(source)) else {
                continue;
            };
            if self.seats[index].team == blow.side {
                continue;
            }
            let Some(kind) = self.kind.get(blow.target).copied() else {
                continue;
            };
            let seat = &mut self.seats[index];
            if kind == UnitKind::Hero {
                seat.hero_damage = seat
                    .hero_damage
                    .saturating_add(i64::from(blow.health_lost.raw));
            } else if kind_def(kind).structure {
                seat.structure_damage = seat
                    .structure_damage
                    .saturating_add(i64::from(blow.health_lost.raw));
            }
        }
    }

    /// Notes, for the assists of a fall, the blows an enemy hero landed on a hero (a blow that did
    /// no damage counts: Dota credits a negated one as well).
    pub fn note_hurt(&mut self, felt: &[Landed]) {
        for blow in felt {
            self.note_hero_contribution(blow.source, blow.target, blow.amount > 0);
            if blow.health_lost > dotaoss_proto::Fixed::ZERO {
                self.note_persuaded_damage(blow.target);
            }
        }
        self.note_recap_blows(felt);
        self.settle_lone_druid_blows(felt);
    }

    /// Notes that `source`, if it is a seat's hero, hurt `target`, if that is an enemy seat's.
    pub fn note_hurt_by(&mut self, source: Option<Entity>, target: Entity) {
        self.note_hero_contribution(source, target, false);
    }

    fn note_hero_contribution(&mut self, source: Option<Entity>, target: Entity, damage: bool) {
        let hurt = self
            .seat_of(target)
            .or_else(|| self.specialist_linked_seat(target));
        let (Some(by), Some(hurt)) = (source.and_then(|s| self.combat_seat_of(s)), hurt) else {
            return;
        };
        if self.seats[by].team != self.seats[hurt].team {
            let tick = self.tick;
            let by_slot = self.seats[by].slot;
            if damage {
                self.seats[hurt].note_damage_by(by_slot, tick);
            } else {
                self.seats[hurt].note_hurt_by(by_slot, tick);
            }
        }
    }

    /// A hostile creep or tower finish credits the sole recent damager.
    pub fn credited_hero(&self, fallen: Entity, killer: Option<Killer>) -> Option<Entity> {
        if !self.is_primary_hero(fallen) {
            return None;
        }
        self.hero_credit(fallen, killer)
            .and_then(|credit| credit.credited)
            .and_then(|seat| self.seats[seat].unit)
    }

    /// Hero bounty recipients for the three nonhero-finisher cases [LIQ Gold]:
    /// one damager owns the kill; several share with helpers; none share across
    /// the enemy team without claiming First Blood or ending a streak.
    fn hero_credit(&self, fallen: Entity, killer: Option<Killer>) -> Option<HeroCredit> {
        let victim = self.seat_of(fallen)?;
        let source = killer?;
        let side = source.team?;
        if side == Team::Neutral || side == self.seats[victim].team {
            return None;
        }
        if let Some(index) = self.attributed_combat_seat(source) {
            return Some(HeroCredit {
                credited: Some(index),
                earners: vec![index],
                counts_as_kill: true,
            });
        }
        let kind = source.kind?;
        if !kind_def(kind).lane_creep && !matches!(kind, UnitKind::Tower | UnitKind::Fountain) {
            return None;
        }
        let mut damagers = self.seats[victim].hurt_by.iter().filter(|held| {
            held.damage_at
                .is_some_and(|tick| self.tick.saturating_sub(tick) <= KILL_CREDIT_WINDOW_TICKS)
        });
        let slot_index =
            |slot: dotaoss_proto::SlotId| self.seats.iter().position(|seat| seat.slot == slot);
        let (credited, mut earners, counts_as_kill) = match (damagers.next(), damagers.next()) {
            (Some(held), None) => {
                let idx = slot_index(held.by);
                (idx, idx.into_iter().collect::<Vec<usize>>(), idx.is_some())
            }
            (Some(_), Some(_)) => (
                None,
                self.seats[victim]
                    .assisted_by(self.tick, None)
                    .into_iter()
                    .filter_map(slot_index)
                    .collect(),
                true,
            ),
            _ => (
                None,
                (0..self.seats.len())
                    .filter(|&index| self.seats[index].team == side)
                    .collect(),
                kind == UnitKind::Fountain,
            ),
        };
        earners.retain(|&index| self.seats[index].team == side);
        Some(HeroCredit {
            credited,
            earners,
            counts_as_kill,
        })
    }

    /// Whether `entity` is an Observer Ward (hidden ward with vision and no True Sight).
    fn is_observer_ward(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(def, _)| def.template == dotaoss_core::OBSERVER_WARD.template)
    }

    /// Finds the allied hero that provided True Sight on a killed enemy Observer Ward
    /// (Sentry Ward, Dust, Gem carrier/scan, ability True Sight, or lingering aura),
    /// preferring `killer` if it is itself a provider.
    fn observer_ward_true_sight_provider(
        &self,
        ward: Entity,
        at: Vec2,
        killer_side: Team,
        killer: Option<Entity>,
    ) -> Option<Entity> {
        self.ward_true_sight_provider(ward, at, killer_side, killer)
    }

    pub fn seat_of(&self, entity: Entity) -> Option<usize> {
        self.seats.iter().position(|s| s.unit == Some(entity))
    }

    /// Shares experience among living heroes near `at` (`team: None` shares across both sides for
    /// neutral creeps; `Some(team)` shares within one side). Vengeful Spirit Scepter Strong
    /// Illusion also earns XP for its dead owner within [`rules::XP_RADIUS`].
    ///
    /// When `hero_xp` is `true` (hero kill/assist XP), Meepo receives 100% of his seat's share
    /// while still recording the earning Meepo bodies into the `xp_penalty_time` window for
    /// subsequent non-hero (creep/neutral) XP (Dota 7.42a build 7029).
    fn grant_xp_around(
        &mut self,
        at: Vec2,
        team: Option<Team>,
        amount: i32,
        guaranteed: Option<(usize, Option<Entity>)>,
        hero_xp: bool,
        events: &mut Vec<Event>,
    ) {
        if amount <= 0 {
            return;
        }
        let always = guaranteed.map(|(seat, _)| seat);
        let mut earners = match team {
            Some(side) => self.seats_near(at, side, rules::XP_RADIUS, always),
            None => {
                let mut both = self.seats_near(at, Team::Radiant, rules::XP_RADIUS, None);
                both.extend(self.seats_near(at, Team::Dire, rules::XP_RADIUS, None));
                if let Some(killer) = always.filter(|killer| !both.contains(killer)) {
                    both.push(killer);
                }
                both
            }
        };
        earners.retain(|&index| self.seats[index].unit.is_some_and(|unit| self.alive(unit)));
        for index in 0..self.seats.len() {
            let team_ok = match team {
                Some(side) => self.seats[index].team == side,
                None => matches!(self.seats[index].team, Team::Radiant | Team::Dire),
            };
            if team_ok
                && !earners.contains(&index)
                && self
                    .vengeance_illusion_pos(index)
                    .is_some_and(|pos| pos.within(at, rules::units(rules::XP_RADIUS)))
            {
                earners.push(index);
            }
        }
        if earners.is_empty() {
            return;
        }
        let share = amount / earners.len() as i32;
        for index in earners {
            let guaranteed_body = guaranteed
                .filter(|&(seat, _)| seat == index)
                .and_then(|(_, killer)| killer);
            let recorded = self.seats[index].unit.map_or(1, |main| {
                self.meepo_experience_divisor(main, at, guaranteed_body)
            });
            let divisor = if hero_xp { 1 } else { recorded };
            self.grant_xp(index, share / divisor, events);
        }
    }

    /// Adds experience to a seat, taking its hero up the levels it passes; the point of some of
    /// them goes into the Attribute Bonus by itself
    /// ([`crate::game::AbilityBook::earn_attribute_bonus`]).
    pub fn grant_xp(&mut self, seat: usize, amount: i32, events: &mut Vec<Event>) {
        self.raise_xp(
            seat,
            amount,
            crate::game::AbilityBook::earn_attribute_bonus,
            events,
        );
    }

    /// [`grant_xp`](Self::grant_xp), `settle_point` told of each level the hero passes, for what
    /// becomes of its point.
    pub(super) fn raise_xp(
        &mut self,
        seat: usize,
        amount: i32,
        settle_point: fn(&mut crate::game::AbilityBook, u8),
        events: &mut Vec<Event>,
    ) {
        if self.demo_settings.xp_disabled {
            return;
        }
        self.mark_changed();
        let max_xp = rules::XP_THRESHOLDS[usize::from(rules::HERO_MAX_LEVEL - 1)];
        self.seats[seat].xp = self.seats[seat].xp.saturating_add(amount).min(max_xp);
        while self.seats[seat].level < rules::HERO_MAX_LEVEL {
            let next = rules::XP_THRESHOLDS[usize::from(self.seats[seat].level)];
            if self.seats[seat].xp < next {
                break;
            }
            self.seats[seat].level += 1;
            let level = self.seats[seat].level;
            let book = self.seats[seat]
                .unit
                .and_then(|unit| self.abilities.get_mut(unit));
            if let Some(book) = book {
                settle_point(book, level);
            }
            self.level_courier(seat);
            if let Some(unit) = self.seats[seat].unit {
                self.level.insert(unit, Level(level));
                self.on_level_up_dark_seer(unit);
                self.on_level_up_galvanized(unit, level);
                events.push(Event::Fact {
                    kind: EventKind::LevelUp {
                        unit: wire_id(unit),
                        level,
                    },
                    visible_to: self.who_may_know(unit, None),
                    gold_hidden_from: None,
                    source_told_to: EventVisibility::Everyone,
                });
            }
        }
    }

    /// Runs down every respawn timer and puts the heroes back at their
    /// fountains.
    pub fn tick_respawns(&mut self) {
        for index in 0..self.seats.len() {
            if !self.seats[index].dead() {
                continue;
            }
            self.seats[index].respawn_left -= 1;
            if !self.seats[index].dead() {
                if let Some(at) = self.seats[index].reincarnating_at.take() {
                    self.raise_fallen_hero(index, at);
                } else {
                    self.respawn(index);
                }
            }
        }
    }

    /// Stands a seat's fallen hero up now: where it fell on a map that
    /// raises heroes so (see [`World::rise_where_fell`]), else at its fountain.
    pub fn respawn(&mut self, index: usize) {
        if let Some(at) = self.take_vengeance_illusion_respawn_pos(index) {
            self.raise_fallen_hero(index, at);
            return;
        }
        if let Some(fell) = self.seats[index].respawn_spot.at {
            self.rise_where_fell(index, fell);
            return;
        }
        let team = self.seats[index].team;
        let at = if self.rules.respawn_where_fell {
            fountain_landing_aim(self.map, team)
        } else {
            self.hero_entry_position(index)
        };
        self.raise_fallen_hero(index, at);
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        if let Some(transform) = self.transform.get_mut(hero) {
            transform.facing = rules::hero_spawn_facing(team);
        }
        // Risen at its fountain, untouchable until its player gives it a
        // command or the fountain's Rejuvenation no longer holds on it
        // (Dota's modifier_fountain_invulnerability).
        self.put_modifier(
            hero,
            Modifier::new(ModifierKind::FountainInvulnerable, Some(hero), None, None),
        );
        self.settle();
    }

    /// A hero of a map that raises heroes where they fell stands up on the clear ground
    /// nearest the spot, found as a scroll's landing is and clear of the units standing there
    /// ([`World::open_landing_among_bodies`]): never inside a building, a tree or a cliff it
    /// fell on in the air, nor on another body. A spot within the reach of the
    /// enemy fountain's attacks raises it at its own fountain instead, as the game raises every
    /// hero, with the protection a respawn there gives: rising there could only die again.
    /// With no clear ground near the spot, the hero stays down a tick more and tries again,
    /// for [`rules::DEMO_RISE_WAIT_TICKS`] at most, and then rises at its fountain.
    fn rise_where_fell(&mut self, index: usize, fell: Vec2) {
        let team = self.seats[index].team;
        let hero = hero_def(self.seats[index].hero).map_or(&HERO, |def| def.unit);
        if fell.within(fountain_pos(self.map, team.enemy()), fountain_reach(hero)) {
            self.seats[index].respawn_spot = RespawnSpot::default();
            self.respawn(index);
            return;
        }
        let body = LandingBody::of_def(hero, team);
        let Some(at) = self.open_landing_among_bodies(body, fell) else {
            let spot = &mut self.seats[index].respawn_spot;
            if spot.waited >= rules::DEMO_RISE_WAIT_TICKS {
                *spot = RespawnSpot::default();
                self.respawn(index);
            } else {
                spot.waited += 1;
                self.seats[index].respawn_left = 1;
            }
            return;
        };
        self.raise_fallen_hero(index, at);
        if !self.seats[index].dead() {
            self.seats[index].respawn_spot = RespawnSpot::default();
        }
    }

    /// Dota's `IsHero`: any hero body, illusions included, and Lone Druid's Spirit Bear.
    /// No other creep-hero counts as a hero here.
    pub fn is_hero(&self, entity: Entity) -> bool {
        self.is_spirit_bear(entity)
            || self.kind.get(entity).is_some_and(|kind| {
                dotaoss_core::kind_def(*kind).target_class == dotaoss_core::TargetClass::Hero
            })
    }

    /// Keeps a risen hero's fountain invulnerability active while standing in its own fountain
    /// and lets it linger for [`rules::FOUNTAIN_HEAL_LINGER_TICKS`] once outside.
    pub fn lift_fountain_invulnerability(&mut self) {
        for index in 0..self.seats.len() {
            let Some(hero) = self.seats[index].unit else {
                continue;
            };
            let in_fountain = self.in_own_fountain_aura(hero, self.seats[index].team);
            let mut changed = false;
            if let Some(on_it) = self.modifiers.get_mut_untracked(hero) {
                for held in on_it.iter_mut() {
                    if held.kind != ModifierKind::FountainInvulnerable {
                        continue;
                    }
                    if in_fountain {
                        if held.ticks_left.is_some() {
                            held.ticks_left = crate::game::OptTicks::from_option(None);
                            held.ticks_total = crate::game::OptTicks::from_option(None);
                            changed = true;
                        }
                    } else if held.ticks_left.is_none() {
                        let linger = crate::game::OptTicks::some(rules::FOUNTAIN_HEAL_LINGER_TICKS);
                        held.ticks_left = linger;
                        held.ticks_total = linger;
                        changed = true;
                    }
                }
            }
            if changed {
                self.modifiers.mark_changed(hero);
            }
        }
    }

    fn in_own_fountain_aura(&self, unit: Entity, side: Team) -> bool {
        let Some(fountain) =
            dotaoss_core::side_index(side).and_then(|index| self.map.fountains.get(index))
        else {
            return false;
        };
        self.pos(unit).is_some_and(|pos| {
            pos.within(
                *fountain,
                rules::units(rules::fountain_heal_radius(side)) + self.area_bound(unit),
            )
        })
    }

    /// Whether an entity wears what makes a unit an illusion.
    pub fn wears_illusion(&self, entity: Entity) -> bool {
        self.modifiers.get(entity).is_some_and(wears_illusion)
    }
}

/// Whether what is on a unit makes it an illusion.
pub fn wears_illusion(on_it: &crate::game::Modifiers) -> bool {
    on_it
        .active()
        .any(|held| held.kind == dotaoss_core::ModifierKind::Illusion)
}

/// How far from a fountain's centre its attacks hurt a body: its attack range, edge to edge
/// of the two bodies' bounds, and the splash round what a shot lands on.
pub fn fountain_reach(body: &dotaoss_core::UnitDef) -> dotaoss_proto::Fixed {
    rules::units(
        dotaoss_core::FOUNTAIN.attack_range
            + dotaoss_core::FOUNTAIN.bound
            + body.bound
            + rules::FOUNTAIN_SPLASH_RADIUS,
    )
}
