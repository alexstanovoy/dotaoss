use dotaoss_proto::{Period, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// A homing spell projectile flying towards a target unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TrackingProjectile {
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub speed: i32,
    pub disjointable: bool,
    pub payload: TrackingPayload,
}

/// The published body of a projectile whose path is advanced by its spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LinearFlight {
    pub owner: Entity,
    pub ability: dotaoss_proto::AbilityId,
}

/// Summon values fixed when the original Spirit Lance leaves the caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiritLanceSummon {
    pub level: u8,
    pub duration: u32,
    pub dealt_bp: i32,
    pub taken_bp: i32,
}

/// Ability-specific payload carried by a [`TrackingProjectile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = ScreamBolt, high = SpellHit)]
pub enum TrackingPayload {
    #[state_hash(tag = 0)]
    StormBolt {
        damage: i32,
        stun_ticks: u32,
        aoe: i32,
        scepter: bool,
        carrying_sven: bool,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 1)]
    QopDagger {
        initial_damage: i32,
        dot_damage: i32,
        slow_pct: u8,
        duration_ticks: u32,
        period: Period,
        primary: bool,
        scepter_scream: bool,
        source_team: Team,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 2)]
    ScreamBolt { damage: i32, reflect_to_self: bool },
    #[state_hash(tag = 3)]
    ParalyzingCask {
        bounces_left: u8,
        bounce_index: u8,
        base_damage: i32,
        bounce_bonus_damage: i32,
        stun_ticks: u16,
        bounce_range: i32,
        bounce_delay_ticks: u8,
        source_team: Team,
        primary: bool,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 4)]
    MaledictSpread { damage: i32 },
    #[state_hash(tag = 5)]
    DeathWardShot {
        damage: i32,
        scepter_lifesteal_pct: u8,
        bounce_radius: i32,
        hit_count: u8,
        hit: [Entity; 8],
    },
    #[state_hash(tag = 6)]
    ItemEffect {
        item: dotaoss_proto::ItemId,
        source_team: Team,
        blockable: bool,
        reflected: bool,
    },
    #[state_hash(tag = 7)]
    EchoSlam { damage: i32 },
    #[state_hash(tag = 8)]
    DeathPulse { damage: i32, heal: i32, ally: bool },
    #[state_hash(tag = 10)]
    Assassinate {
        bonus_damage: i32,
        attack_damage: i32,
        stun_ticks: u32,
        source_team: Team,
    },
    #[state_hash(tag = 11)]
    ConcussiveGrenade {
        damage: i32,
        radius: i32,
        kb_dist: i32,
        source_team: Team,
    },
    #[state_hash(tag = 12)]
    Gush(crate::game::GushPayload),
    #[state_hash(tag = 13)]
    DeadInTheWater { duration_ticks: u32 },
    #[state_hash(tag = 14)]
    ViperStrike {
        dps: i32,
        move_slow_pct: u8,
        attack_slow: u16,
        duration_ticks: u32,
        source_team: Team,
    },
    #[state_hash(tag = 0x6a)]
    SplinterBlast {
        level: u8,
        source_team: Team,
        blockable: bool,
        reflected: bool,
    },
    #[state_hash(tag = 0x49)]
    Spiderlings(crate::game::SpiderlingPayload),
    #[state_hash(tag = 0x57)]
    WarpFlare(crate::game::WarpFlare),
    #[state_hash(tag = 17)]
    FortunesEnd(FortunesEndImpact),
    #[state_hash(tag = 16)]
    SpellHit {
        ability: dotaoss_proto::AbilityId,
        damage: i32,
        damage_kind: dotaoss_proto::DamageKind,
        stun_ticks: u16,
        modifier: Option<dotaoss_core::DeltaModifier>,
        modifier_ticks: u32,
        aoe_radius: i32,
        pierces_bkb: bool,
        blockable: bool,
        reflected: bool,
        source_team: Team,
        #[state_hash(ext = 0x45)]
        lance_summon: Option<SpiritLanceSummon>,
    },
    #[state_hash(tag = 27)]
    Neutral {
        ability: dotaoss_proto::AbilityId,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 28)]
    GrapplingClaw { level: u8, reflected: bool },
    #[state_hash(tag = 29)]
    Point { spell: PointSpell, launched_at: u32 },
    #[state_hash(tag = 30)]
    Cookie { level: u8, team: Team, shard: bool },
    #[state_hash(tag = 31)]
    Shuriken(crate::game::ShurikenFlight),
    /// A Noxious Plague between two hosts: no cast on whoever it comes to. What it brings is in
    /// [`VenomancerState::flights`](crate::game::VenomancerState::flights).
    #[state_hash(tag = 32)]
    PlagueSpread,
    /// A bouncing Moon Glaive flying to its next target; bounce chain lives in
    /// [`MoonGlaiveState::chains`](crate::game::MoonGlaiveState::chains).
    #[state_hash(tag = 33)]
    MoonGlaive,
}

/// Impact data for a projectile whose destination is a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum PointSpell {
    #[state_hash(tag = 0)]
    Flamebreak { level: u8 },
    #[state_hash(tag = 1)]
    Silence { radius: i32, duration: u32 },
}

impl TrackingPayload {
    pub const fn targets_unit(&self) -> bool {
        !matches!(self, Self::ConcussiveGrenade { .. } | Self::Point { .. })
    }

    pub const fn flight_capacity(&self) -> Option<(usize, u32)> {
        match *self {
            Self::Point {
                spell: PointSpell::Flamebreak { .. },
                launched_at,
            } => Some((32, launched_at)),
            Self::Point {
                spell: PointSpell::Silence { .. },
                launched_at,
            } => Some((crate::game::MAX_SILENCE_ORBS, launched_at)),
            Self::Shuriken(flight) => Some((crate::game::MAX_SHURIKENS, flight.launched_at)),
            _ => None,
        }
    }

    /// The missile's position and heading would disclose a target in fog.
    pub const fn hides_fogged_target(&self) -> bool {
        matches!(
            self,
            Self::Neutral { .. }
                | Self::GrapplingClaw { .. }
                | Self::ItemEffect {
                    item: dotaoss_proto::ItemId::HARPOON,
                    ..
                }
                | Self::ScreamBolt { .. }
                | Self::DeathPulse { .. }
                | Self::EchoSlam { .. }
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
                    ability: dotaoss_proto::AbilityId::ENSNARE
                        | dotaoss_proto::AbilityId::POISON_TOUCH,
                    ..
                }
                | Self::ItemEffect {
                    blockable: false,
                    ..
                }
                | Self::ConcussiveGrenade { .. }
                | Self::Cookie { .. }
                | Self::Shuriken(_)
                | Self::PlagueSpread
        )
    }

    /// Returns the wire [`dotaoss_proto::Inflictor`] for this tracking projectile.
    ///
    /// Exhaustive match (no wildcard) so every current and future tracking
    /// projectile variant is guaranteed to be projected into `WorldView::projectiles`.
    pub const fn inflictor(&self) -> dotaoss_proto::Inflictor {
        use dotaoss_proto::{AbilityId, Inflictor};
        match *self {
            Self::Neutral { ability, .. } => Inflictor::Ability(ability),
            Self::GrapplingClaw { .. } => Inflictor::Ability(AbilityId::GRAPPLING_CLAW),
            Self::StormBolt { .. } => Inflictor::Ability(AbilityId::STORM_BOLT),
            Self::QopDagger { .. } => Inflictor::Ability(AbilityId::SHADOW_STRIKE),
            Self::ScreamBolt { .. } => Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            Self::ParalyzingCask { .. } => Inflictor::Ability(AbilityId::PARALYZING_CASK),
            Self::MaledictSpread { .. } => Inflictor::Ability(AbilityId::MALEDICT),
            Self::DeathWardShot { .. } => Inflictor::Ability(AbilityId::DEATH_WARD),
            Self::ItemEffect { item, .. } => Inflictor::Item(item),
            Self::EchoSlam { .. } => Inflictor::Ability(AbilityId::ECHO_SLAM),
            Self::DeathPulse { .. } => Inflictor::Ability(AbilityId::DEATH_PULSE),
            Self::Assassinate { .. } => Inflictor::Ability(AbilityId::ASSASSINATE),
            Self::ConcussiveGrenade { .. } => Inflictor::Ability(AbilityId::CONCUSSIVE_GRENADE),
            Self::Gush(_) => Inflictor::Ability(AbilityId::GUSH),
            Self::DeadInTheWater { .. } => Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER),
            Self::ViperStrike { .. } => Inflictor::Ability(AbilityId::VIPER_STRIKE),
            Self::SplinterBlast { .. } => Inflictor::Ability(AbilityId::SPLINTER_BLAST),
            Self::Spiderlings(_) => Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS),
            Self::WarpFlare(_) => Inflictor::Ability(AbilityId::WARP_GRENADE),
            Self::FortunesEnd(_) => Inflictor::Ability(AbilityId::FORTUNES_END),
            Self::SpellHit { ability, .. } => Inflictor::Ability(ability),
            Self::Cookie { .. } => Inflictor::Ability(AbilityId::FIRESNAP_COOKIE),
            Self::Shuriken(_) => Inflictor::Ability(AbilityId::SHURIKEN_TOSS),
            Self::PlagueSpread => Inflictor::Ability(AbilityId::NOXIOUS_PLAGUE),
            Self::MoonGlaive => Inflictor::Ability(AbilityId::MOON_GLAIVE),
            Self::Point { spell, .. } => Inflictor::Ability(match spell {
                PointSpell::Flamebreak { .. } => AbilityId::FLAMEBREAK,
                PointSpell::Silence { .. } => AbilityId::SILENCE,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FortunesEndImpact {
    pub damage: i32,
    pub root_ticks: u32,
    pub radius: i32,
    pub purge_constantly: bool,
    pub reflected: bool,
    pub source_team: Team,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dotaoss_core::visibility::inflictor_hides_fogged_target;
    use dotaoss_proto::{AbilityId, DamageKind, Inflictor, ItemId, Period, Team};

    use super::{FortunesEndImpact, PointSpell, TrackingPayload};
    use crate::engine::Specimen;
    use crate::game::{Entity, GushPayload, ShurikenFlight, SpiderlingPayload, WarpFlare};

    fn spell_hit(ability: AbilityId, blockable: bool) -> TrackingPayload {
        TrackingPayload::SpellHit {
            ability,
            damage: 0,
            damage_kind: DamageKind::Magical,
            stun_ticks: 0,
            modifier: None,
            modifier_ticks: 0,
            aoe_radius: 0,
            pierces_bkb: false,
            blockable,
            reflected: false,
            source_team: Team::Radiant,
            lance_summon: None,
        }
    }

    fn item_effect(item: ItemId, blockable: bool) -> TrackingPayload {
        TrackingPayload::ItemEffect {
            item,
            source_team: Team::Radiant,
            blockable,
            reflected: false,
        }
    }

    #[test]
    fn inflictor_hides_fogged_target_matches_tracking_payload_variants() {
        // Every variant is matched exhaustively (no wildcard) so new TrackingPayload variants
        // must be explicitly audited against `dotaoss_core::visibility::inflictor_hides_fogged_target`.
        let check = |payload: TrackingPayload| {
            let live = payload.hides_fogged_target();
            let core = inflictor_hides_fogged_target(payload.inflictor());
            match payload {
                // Static variants: live `TrackingPayload::hides_fogged_target()` and core
                // `inflictor_hides_fogged_target()` must agree identically.
                TrackingPayload::StormBolt { .. }
                | TrackingPayload::QopDagger { .. }
                | TrackingPayload::ScreamBolt { .. }
                | TrackingPayload::MaledictSpread { .. }
                | TrackingPayload::DeathWardShot { .. }
                | TrackingPayload::EchoSlam { .. }
                | TrackingPayload::DeathPulse { .. }
                | TrackingPayload::Assassinate { .. }
                | TrackingPayload::ConcussiveGrenade { .. }
                | TrackingPayload::Gush(_)
                | TrackingPayload::DeadInTheWater { .. }
                | TrackingPayload::ViperStrike { .. }
                | TrackingPayload::Spiderlings(_)
                | TrackingPayload::WarpFlare(_)
                | TrackingPayload::FortunesEnd(_)
                | TrackingPayload::Neutral { .. }
                | TrackingPayload::GrapplingClaw { .. }
                | TrackingPayload::Point { .. }
                | TrackingPayload::Cookie { .. }
                | TrackingPayload::Shuriken(_)
                | TrackingPayload::MoonGlaive => {
                    assert_eq!(
                        live, core,
                        "drift between TrackingPayload::hides_fogged_target ({live}) and \
                         inflictor_hides_fogged_target ({core}) for {payload:?}"
                    );
                }
                // Dynamically split by primary/secondary or blockable/ally flags (governed in
                // replay by same-tick ProjectileEnded audience): static core lookup stays false.
                TrackingPayload::ParalyzingCask { primary, .. } => {
                    assert_eq!(live, !primary);
                    assert!(!core);
                }
                TrackingPayload::SplinterBlast { blockable, .. } => {
                    assert_eq!(live, !blockable);
                    assert!(!core);
                }
                TrackingPayload::PlagueSpread => {
                    assert!(live);
                    assert!(!core);
                }
                TrackingPayload::SpellHit {
                    ability, blockable, ..
                } => {
                    assert_eq!(
                        live,
                        !blockable
                            || matches!(ability, AbilityId::ENSNARE | AbilityId::POISON_TOUCH)
                    );
                }
                TrackingPayload::ItemEffect {
                    item, blockable, ..
                } => {
                    assert_eq!(live, !blockable || item == ItemId::HARPOON);
                }
            }
        };

        let static_hiding_payloads = [
            TrackingPayload::ScreamBolt {
                damage: 0,
                reflect_to_self: false,
            },
            TrackingPayload::MaledictSpread { damage: 0 },
            TrackingPayload::DeathWardShot {
                damage: 0,
                scepter_lifesteal_pct: 0,
                bounce_radius: 0,
                hit_count: 0,
                hit: [Entity::low(); 8],
            },
            TrackingPayload::EchoSlam { damage: 0 },
            TrackingPayload::DeathPulse {
                damage: 0,
                heal: 0,
                ally: false,
            },
            TrackingPayload::ConcussiveGrenade {
                damage: 0,
                radius: 0,
                kb_dist: 0,
                source_team: Team::Radiant,
            },
            TrackingPayload::GrapplingClaw {
                level: 0,
                reflected: false,
            },
            TrackingPayload::Cookie {
                level: 0,
                team: Team::Radiant,
                shard: false,
            },
            TrackingPayload::Shuriken(ShurikenFlight::low()),
        ];

        let static_non_hiding_payloads = [
            TrackingPayload::StormBolt {
                damage: 0,
                stun_ticks: 0,
                aoe: 0,
                scepter: false,
                carrying_sven: false,
                level: 0,
                reflected: false,
            },
            TrackingPayload::QopDagger {
                initial_damage: 0,
                dot_damage: 0,
                slow_pct: 0,
                duration_ticks: 0,
                period: Period::low(),
                primary: true,
                scepter_scream: false,
                source_team: Team::Radiant,
                level: 0,
                reflected: false,
            },
            TrackingPayload::Assassinate {
                bonus_damage: 0,
                attack_damage: 0,
                stun_ticks: 0,
                source_team: Team::Radiant,
            },
            TrackingPayload::Gush(GushPayload::low()),
            TrackingPayload::DeadInTheWater { duration_ticks: 0 },
            TrackingPayload::ViperStrike {
                dps: 0,
                move_slow_pct: 0,
                attack_slow: 0,
                duration_ticks: 0,
                source_team: Team::Radiant,
            },
            TrackingPayload::Spiderlings(SpiderlingPayload::low()),
            TrackingPayload::WarpFlare(WarpFlare::low()),
            TrackingPayload::FortunesEnd(FortunesEndImpact::low()),
            TrackingPayload::Point {
                spell: PointSpell::Flamebreak { level: 0 },
                launched_at: 0,
            },
            TrackingPayload::Point {
                spell: PointSpell::Silence {
                    radius: 0,
                    duration: 0,
                },
                launched_at: 0,
            },
        ];

        for payload in static_hiding_payloads {
            assert!(payload.hides_fogged_target());
            check(payload);
        }
        for payload in static_non_hiding_payloads {
            assert!(!payload.hides_fogged_target());
            check(payload);
        }
        for primary in [true, false] {
            check(TrackingPayload::ParalyzingCask {
                bounces_left: 0,
                bounce_index: 0,
                base_damage: 0,
                bounce_bonus_damage: 0,
                stun_ticks: 0,
                bounce_range: 0,
                bounce_delay_ticks: 0,
                source_team: Team::Radiant,
                primary,
                level: 0,
                reflected: false,
            });
        }
        for blockable in [true, false] {
            check(TrackingPayload::SplinterBlast {
                level: 0,
                source_team: Team::Radiant,
                blockable,
                reflected: false,
            });
        }
        check(TrackingPayload::PlagueSpread);
        check(TrackingPayload::MoonGlaive);

        // Every neutral ability uses `TrackingPayload::Neutral` and always hides fogged targets.
        for entry in dotaoss_core::NEUTRAL_ABILITIES {
            check(TrackingPayload::Neutral {
                ability: entry.def.id,
                level: 0,
                reflected: false,
            });
        }

        // `SpellHit` abilities that always hide fogged targets: `ENSNARE` and `POISON_TOUCH`
        // (even when blockable) and the spells always launched with `blockable: false`.
        let always_unblockable_spell_hits = [
            AbilityId::FIRE_SHIELD,
            AbilityId::STRONGMAN_TONIC,
            AbilityId::CONCUSSIVE_SHOT,
            AbilityId::BERSERK_POTION,
            AbilityId::LIQUID_COURAGE,
            AbilityId::SPARK_WRAITH,
        ];
        for ab in [AbilityId::ENSNARE, AbilityId::POISON_TOUCH] {
            check(spell_hit(ab, true));
            assert!(inflictor_hides_fogged_target(Inflictor::Ability(ab)));
        }
        for ab in always_unblockable_spell_hits {
            let payload = spell_hit(ab, false);
            check(payload);
            assert!(
                inflictor_hides_fogged_target(payload.inflictor()),
                "always-unblockable SpellHit {ab:?} must be listed in inflictor_hides_fogged_target"
            );
        }
        for ab in [
            AbilityId::MAGIC_MISSILE,
            AbilityId::ARCANE_BOLT,
            AbilityId::NOXIOUS_PLAGUE,
            AbilityId::MIST_COIL,
            AbilityId::CHAIN_FROST,
            AbilityId::IGNITE,
            AbilityId::STIFLING_DAGGER,
            AbilityId::SPIRIT_LANCE,
            AbilityId::MARTYRDOM,
            AbilityId::SOUL_ASSUMPTION,
        ] {
            let payload = spell_hit(ab, true);
            check(payload);
            assert!(
                !inflictor_hides_fogged_target(payload.inflictor()),
                "primary blockable SpellHit {ab:?} must not be statically hidden"
            );
        }

        // `ItemEffect`: `HARPOON` hides even when blockable; neutral items launch with
        // `blockable: false`; regular blockable items stay visible.
        check(item_effect(ItemId::HARPOON, true));
        assert!(inflictor_hides_fogged_target(Inflictor::Item(
            ItemId::HARPOON
        )));

        // Reverse check across the full ability & item registries so `inflictor_hides_fogged_target`
        // cannot accumulate stale or unmatched arms either.
        let mut expected_hidden_abilities: BTreeSet<AbilityId> = static_hiding_payloads
            .into_iter()
            .filter_map(|p| match p.inflictor() {
                Inflictor::Ability(ab) => Some(ab),
                _ => None,
            })
            .collect();
        expected_hidden_abilities.insert(AbilityId::ENSNARE);
        expected_hidden_abilities.insert(AbilityId::POISON_TOUCH);
        expected_hidden_abilities.extend(always_unblockable_spell_hits);
        expected_hidden_abilities.extend(dotaoss_core::NEUTRAL_ABILITIES.iter().map(|e| e.def.id));

        let actual_hidden_abilities: BTreeSet<AbilityId> = (0..dotaoss_core::ABILITY_COUNT)
            .map(|raw| AbilityId(u16::try_from(raw).expect("ability id fits u16")))
            .filter(|&ab| inflictor_hides_fogged_target(Inflictor::Ability(ab)))
            .collect();
        assert_eq!(actual_hidden_abilities, expected_hidden_abilities);

        let mut expected_hidden_items = BTreeSet::from([ItemId::HARPOON]);
        for raw in 0..dotaoss_core::ITEM_COUNT {
            let item = ItemId(u16::try_from(raw).expect("item id fits u16"));
            if dotaoss_core::is_neutral_item(item) {
                let payload = item_effect(item, false);
                check(payload);
                expected_hidden_items.insert(item);
            } else if item != ItemId::HARPOON {
                let payload = item_effect(item, true);
                check(payload);
                assert!(!inflictor_hides_fogged_target(payload.inflictor()));
            }
        }
        let actual_hidden_items: BTreeSet<ItemId> = (0..dotaoss_core::ITEM_COUNT)
            .map(|raw| ItemId(u16::try_from(raw).expect("item id fits u16")))
            .filter(|&item| inflictor_hides_fogged_target(Inflictor::Item(item)))
            .collect();
        assert_eq!(actual_hidden_items, expected_hidden_items);
    }
}
