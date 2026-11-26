use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// A homing spell projectile flying towards a target unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackingProjectile {
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub speed: i32,
    pub disjointable: bool,
    pub payload: TrackingPayload,
}

/// Summon values fixed when the original Spirit Lance leaves the caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiritLanceSummon {
    pub level: u8,
    pub duration: u32,
    pub dealt_bp: i32,
    pub taken_bp: i32,
}

state_hash!(SpiritLanceSummon {
    level,
    duration,
    dealt_bp,
    taken_bp
});

/// Ability-specific payload carried by a [`TrackingProjectile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackingPayload {
    StormBolt {
        damage: i32,
        stun_ticks: u32,
        aoe: i32,
        damage_amp_bp: i32,
        scepter: bool,
        carrying_sven: bool,
        level: u8,
        reflected: bool,
    },
    QopDagger {
        initial_damage: i32,
        dot_damage: i32,
        slow_pct: u8,
        duration_ticks: u32,
        interval_ticks: u16,
        damage_amp_bp: i32,
        primary: bool,
        scepter_scream: bool,
        source_team: Team,
        level: u8,
        reflected: bool,
    },
    ScreamBolt {
        damage: i32,
        damage_amp_bp: i32,
        reflect_to_self: bool,
    },
    ParalyzingCask {
        bounces_left: u8,
        bounce_index: u8,
        base_damage: i32,
        bounce_bonus_damage: i32,
        stun_ticks: u16,
        bounce_range: i32,
        bounce_delay_ticks: u8,
        damage_amp_bp: i32,
        source_team: Team,
        primary: bool,
        level: u8,
        reflected: bool,
    },
    MaledictSpread {
        dps: i32,
        burst_pct: u8,
        burst_interval: u16,
        total_bursts: u8,
        duration_ticks: u16,
        damage_amp_bp: i32,
    },
    DeathWardShot {
        damage: i32,
        scepter_lifesteal_pct: u8,
        bounce_radius: i32,
        hit_count: u8,
        hit: [Entity; 8],
    },
    ItemEffect {
        item: bota_proto::ItemId,
        source_team: Team,
        blockable: bool,
        reflected: bool,
    },
    EchoSlam {
        damage: i32,
        damage_amp_bp: i32,
    },
    DeathPulse {
        damage: i32,
        heal: i32,
        damage_amp_bp: i32,
        ally: bool,
    },
    DeathSeeker {
        death_pulse_level: u8,
        ethereal_ticks: u16,
        magic_resist_cut_pct: u8,
        reflected: bool,
    },
    Assassinate {
        bonus_damage: i32,
        attack_damage: i32,
        stun_ticks: u32,
        damage_amp_bp: i32,
        physical_amp_bp: i32,
        source_team: Team,
    },
    ConcussiveGrenade {
        damage: i32,
        radius: i32,
        kb_dist: i32,
        damage_amp_bp: i32,
        source_team: Team,
    },
    Gush(crate::game::GushPayload),
    DeadInTheWater {
        duration_ticks: u32,
    },
    ViperStrike {
        dps: i32,
        move_slow_pct: u8,
        attack_slow: u16,
        duration_ticks: u32,
        damage_amp_bp: i32,
        source_team: Team,
    },
    RocketBarrage {
        damage: i32,
        damage_amp_bp: i32,
        shard_missile: bool,
    },
    SplinterBlast {
        level: u8,
        source_team: Team,
        blockable: bool,
        reflected: bool,
    },
    Spiderlings(crate::game::SpiderlingPayload),
    WarpFlare(crate::game::WarpFlare),
    FortunesEnd(FortunesEndImpact),
    SpellHit {
        ability: bota_proto::AbilityId,
        damage: i32,
        damage_kind: bota_proto::DamageKind,
        damage_amp_bp: i32,
        stun_ticks: u16,
        modifier: Option<bota_core::ModifierKind>,
        modifier_ticks: u32,
        aoe_radius: i32,
        pierces_bkb: bool,
        blockable: bool,
        reflected: bool,
        source_team: Team,
        lance_summon: Option<SpiritLanceSummon>,
    },
}

impl TrackingPayload {
    /// The missile's position and heading would disclose a target in fog.
    pub(crate) const fn hides_fogged_target(&self) -> bool {
        matches!(
            self,
            Self::ScreamBolt { .. }
                | Self::DeathPulse { .. }
                | Self::EchoSlam { .. }
                | Self::RocketBarrage { .. }
                | Self::ParalyzingCask { primary: false, .. }
                | Self::MaledictSpread { .. }
                | Self::DeathWardShot { .. }
                | Self::SplinterBlast {
                    blockable: false,
                    ..
                }
                | Self::SpellHit {
                    blockable: false,
                    ..
                }
                | Self::SpellHit {
                    ability: bota_proto::AbilityId::ENSNARE,
                    ..
                }
                | Self::ItemEffect {
                    blockable: false,
                    ..
                }
                | Self::ConcussiveGrenade { .. }
        )
    }

    /// Returns the wire [`bota_proto::Inflictor`] for this tracking projectile.
    ///
    /// Exhaustive match (no wildcard) so every current and future tracking
    /// projectile variant is guaranteed to be projected into `WorldView::projectiles`.
    pub const fn inflictor(&self) -> bota_proto::Inflictor {
        use bota_proto::{AbilityId, Inflictor};
        match *self {
            Self::StormBolt { .. } => Inflictor::Ability(AbilityId::STORM_BOLT),
            Self::QopDagger { .. } => Inflictor::Ability(AbilityId::SHADOW_STRIKE),
            Self::ScreamBolt { .. } => Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            Self::ParalyzingCask { .. } => Inflictor::Ability(AbilityId::PARALYZING_CASK),
            Self::MaledictSpread { .. } => Inflictor::Ability(AbilityId::MALEDICT),
            Self::DeathWardShot { .. } => Inflictor::Ability(AbilityId::DEATH_WARD),
            Self::ItemEffect { item, .. } => Inflictor::Item(item),
            Self::EchoSlam { .. } => Inflictor::Ability(AbilityId::ECHO_SLAM),
            Self::DeathPulse { .. } => Inflictor::Ability(AbilityId::DEATH_PULSE),
            Self::DeathSeeker { .. } => Inflictor::Ability(AbilityId::DEATH_SEEKER),
            Self::Assassinate { .. } => Inflictor::Ability(AbilityId::ASSASSINATE),
            Self::ConcussiveGrenade { .. } => Inflictor::Ability(AbilityId::CONCUSSIVE_GRENADE),
            Self::Gush(_) => Inflictor::Ability(AbilityId::GUSH),
            Self::DeadInTheWater { .. } => Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER),
            Self::ViperStrike { .. } => Inflictor::Ability(AbilityId::VIPER_STRIKE),
            Self::RocketBarrage { .. } => Inflictor::Ability(AbilityId::ROCKET_BARRAGE),
            Self::SplinterBlast { .. } => Inflictor::Ability(AbilityId::SPLINTER_BLAST),
            Self::Spiderlings(_) => Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS),
            Self::WarpFlare(_) => Inflictor::Ability(AbilityId::WARP_GRENADE),
            Self::FortunesEnd(_) => Inflictor::Ability(AbilityId::FORTUNES_END),
            Self::SpellHit { ability, .. } => Inflictor::Ability(ability),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FortunesEndImpact {
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub root_ticks: u32,
    pub radius: i32,
    pub purge_constantly: bool,
    pub reflected: bool,
    pub source_team: Team,
}

state_hash!(FortunesEndImpact {
    damage,
    damage_amp_bp,
    root_ticks,
    radius,
    purge_constantly,
    reflected,
    source_team
});

state_hash!(TrackingProjectile {
    owner,
    target,
    last_pos,
    speed,
    disjointable,
    payload
});

impl StateHash for TrackingPayload {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::StormBolt {
                damage,
                stun_ticks,
                aoe,
                damage_amp_bp,
                scepter,
                carrying_sven,
                level,
                reflected,
            } => {
                fnv.u8(0);
                damage.state_hash(fnv);
                stun_ticks.state_hash(fnv);
                aoe.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                scepter.state_hash(fnv);
                carrying_sven.state_hash(fnv);
                level.state_hash(fnv);
                reflected.state_hash(fnv);
            }
            Self::QopDagger {
                initial_damage,
                dot_damage,
                slow_pct,
                duration_ticks,
                interval_ticks,
                damage_amp_bp,
                primary,
                scepter_scream,
                source_team,
                level,
                reflected,
            } => {
                fnv.u8(1);
                initial_damage.state_hash(fnv);
                dot_damage.state_hash(fnv);
                slow_pct.state_hash(fnv);
                duration_ticks.state_hash(fnv);
                interval_ticks.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                primary.state_hash(fnv);
                scepter_scream.state_hash(fnv);
                source_team.state_hash(fnv);
                level.state_hash(fnv);
                reflected.state_hash(fnv);
            }
            Self::ScreamBolt {
                damage,
                damage_amp_bp,
                reflect_to_self,
            } => {
                fnv.u8(2);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                reflect_to_self.state_hash(fnv);
            }
            Self::ParalyzingCask {
                bounces_left,
                bounce_index,
                base_damage,
                bounce_bonus_damage,
                stun_ticks,
                bounce_range,
                bounce_delay_ticks,
                damage_amp_bp,
                source_team,
                primary,
                level,
                reflected,
            } => {
                fnv.u8(3);
                bounces_left.state_hash(fnv);
                bounce_index.state_hash(fnv);
                base_damage.state_hash(fnv);
                bounce_bonus_damage.state_hash(fnv);
                stun_ticks.state_hash(fnv);
                bounce_range.state_hash(fnv);
                bounce_delay_ticks.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                source_team.state_hash(fnv);
                primary.state_hash(fnv);
                level.state_hash(fnv);
                reflected.state_hash(fnv);
            }
            Self::MaledictSpread {
                dps,
                burst_pct,
                burst_interval,
                total_bursts,
                duration_ticks,
                damage_amp_bp,
            } => {
                fnv.u8(4);
                dps.state_hash(fnv);
                burst_pct.state_hash(fnv);
                burst_interval.state_hash(fnv);
                total_bursts.state_hash(fnv);
                duration_ticks.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
            }
            Self::DeathWardShot {
                damage,
                scepter_lifesteal_pct,
                bounce_radius,
                hit_count,
                hit,
            } => {
                fnv.u8(5);
                damage.state_hash(fnv);
                scepter_lifesteal_pct.state_hash(fnv);
                bounce_radius.state_hash(fnv);
                hit_count.state_hash(fnv);
                for slot in &hit[..usize::from(hit_count).min(hit.len())] {
                    slot.state_hash(fnv);
                }
            }
            Self::ItemEffect {
                item,
                source_team,
                blockable,
                reflected,
            } => {
                fnv.u8(6);
                item.state_hash(fnv);
                source_team.state_hash(fnv);
                blockable.state_hash(fnv);
                reflected.state_hash(fnv);
            }
            Self::EchoSlam {
                damage,
                damage_amp_bp,
            } => {
                fnv.u8(7);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
            }
            Self::DeathPulse {
                damage,
                heal,
                damage_amp_bp,
                ally,
            } => {
                fnv.u8(8);
                damage.state_hash(fnv);
                heal.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                ally.state_hash(fnv);
            }
            Self::DeathSeeker {
                death_pulse_level,
                ethereal_ticks,
                magic_resist_cut_pct,
                reflected,
            } => {
                fnv.u8(9);
                death_pulse_level.state_hash(fnv);
                ethereal_ticks.state_hash(fnv);
                magic_resist_cut_pct.state_hash(fnv);
                reflected.state_hash(fnv);
            }
            Self::Assassinate {
                bonus_damage,
                attack_damage,
                stun_ticks,
                damage_amp_bp,
                physical_amp_bp,
                source_team,
            } => {
                fnv.u8(10);
                bonus_damage.state_hash(fnv);
                attack_damage.state_hash(fnv);
                stun_ticks.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                physical_amp_bp.state_hash(fnv);
                source_team.state_hash(fnv);
            }
            Self::ConcussiveGrenade {
                damage,
                radius,
                kb_dist,
                damage_amp_bp,
                source_team,
            } => {
                fnv.u8(11);
                damage.state_hash(fnv);
                radius.state_hash(fnv);
                kb_dist.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                source_team.state_hash(fnv);
            }
            Self::Gush(gush) => {
                fnv.u8(12);
                gush.state_hash(fnv);
            }
            Self::DeadInTheWater { duration_ticks } => {
                fnv.u8(13);
                duration_ticks.state_hash(fnv);
            }
            Self::ViperStrike {
                dps,
                move_slow_pct,
                attack_slow,
                duration_ticks,
                damage_amp_bp,
                source_team,
            } => {
                fnv.u8(14);
                dps.state_hash(fnv);
                move_slow_pct.state_hash(fnv);
                attack_slow.state_hash(fnv);
                duration_ticks.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                source_team.state_hash(fnv);
            }
            Self::RocketBarrage {
                damage,
                damage_amp_bp,
                shard_missile,
            } => {
                fnv.u8(15);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                shard_missile.state_hash(fnv);
            }
            Self::SplinterBlast {
                level,
                source_team,
                blockable,
                reflected,
            } => {
                fnv.u8(0x6a);
                level.state_hash(fnv);
                source_team.state_hash(fnv);
                blockable.state_hash(fnv);
                reflected.state_hash(fnv);
            }
            Self::SpellHit {
                ability,
                damage,
                damage_kind,
                damage_amp_bp,
                stun_ticks,
                modifier,
                modifier_ticks,
                aoe_radius,
                pierces_bkb,
                blockable,
                reflected,
                source_team,
                lance_summon,
            } => {
                fnv.u8(16);
                ability.state_hash(fnv);
                damage.state_hash(fnv);
                damage_kind.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                stun_ticks.state_hash(fnv);
                modifier.state_hash(fnv);
                modifier_ticks.state_hash(fnv);
                aoe_radius.state_hash(fnv);
                pierces_bkb.state_hash(fnv);
                blockable.state_hash(fnv);
                reflected.state_hash(fnv);
                source_team.state_hash(fnv);
                if let Some(summon) = lance_summon {
                    fnv.u8(0x45);
                    summon.state_hash(fnv);
                }
            }
            Self::Spiderlings(payload) => {
                fnv.u8(0x49);
                payload.state_hash(fnv);
            }
            Self::WarpFlare(warp) => {
                fnv.u8(0x57);
                warp.state_hash(fnv);
            }
            Self::FortunesEnd(impact) => {
                fnv.u8(17);
                impact.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TrackingPayload {
    fn low() -> Self {
        Self::ScreamBolt {
            damage: 0,
            damage_amp_bp: 0,
            reflect_to_self: false,
        }
    }

    fn high() -> Self {
        Self::SpellHit {
            ability: bota_proto::AbilityId::SPIRIT_LANCE,
            damage: 280,
            damage_kind: bota_proto::DamageKind::Magical,
            damage_amp_bp: 10_000,
            stun_ticks: 1,
            modifier: Some(bota_core::ModifierKind::Broken),
            modifier_ticks: 90,
            aoe_radius: 500,
            pierces_bkb: true,
            blockable: true,
            reflected: true,
            source_team: Team::Radiant,
            lance_summon: Some(SpiritLanceSummon {
                level: 4,
                duration: 240,
                dealt_bp: 1500,
                taken_bp: 40_000,
            }),
        }
    }
}
