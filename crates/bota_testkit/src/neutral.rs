//! Deterministic neutral crafting key search and wire-only sequential crafting helpers.

use bota_core::{NEUTRAL_CRAFTING, draw_neutral_offer, hero_def, rules};
use bota_proto::{HeroId, ItemId, SlotId};
use bota_server::game::MatchRng;

use crate::IntoItem;
use crate::actor::ActorCmd;

/// Returns the 1-based crafting tier (`1..=5`) in which `artifact` can be drawn, if any.
#[must_use]
pub fn neutral_tier_of(artifact: impl IntoItem) -> Option<u8> {
    let target = artifact.resolve_item();
    NEUTRAL_CRAFTING
        .tiers
        .iter()
        .enumerate()
        .find_map(|(i, tier)| {
            tier.artifact_pools
                .iter()
                .any(|pool| pool.artifacts.iter().any(|entry| entry.item == target))
                .then_some(u8::try_from(i + 1).expect("tier fits u8"))
        })
}

/// Deterministically finds a `master_key` (for `seed`) so `seat` playing `hero` receives
/// `artifact` (and optional `enchantment`) in its Tier `tier` (`1..=5`) neutral crafting offer.
///
/// When `with_dormant_curio` is true (`tier >= 2`), Tiers `1..tier` are guaranteed to offer
/// `ItemId::DORMANT_CURIO` so crafting sequentially activates the real Dormant Curio potency
/// boost strictly over the wire. When false, intermediate tiers always pick a non-Curio artifact
/// so Dormant Curio is never accidentally crafted.
#[track_caller]
#[must_use]
pub fn master_key_for_neutral(
    seat: u8,
    hero: HeroId,
    seed: u64,
    tier: u8,
    artifact: impl IntoItem,
    enchantment: Option<ItemId>,
    with_dormant_curio: bool,
) -> [u8; 32] {
    master_key_for_neutrals(
        &[(seat, hero)],
        seed,
        tier,
        artifact,
        enchantment,
        with_dormant_curio,
    )
}

/// Multi-seat version of [`master_key_for_neutral`]: finds a single `master_key` (for `seed`)
/// under which EVERY `(seat, hero)` in `seats` receives `artifact` (and optional `enchantment`)
/// at Tier `tier`.
///
/// When `with_dormant_curio` is false, every intermediate tier deterministically selects the
/// first offered artifact that is not `ItemId::DORMANT_CURIO`, matching
/// [`ActorCmd::craft_neutral_item`].
#[track_caller]
#[must_use]
pub fn master_key_for_neutrals(
    seats: &[(u8, HeroId)],
    seed: u64,
    tier: u8,
    artifact: impl IntoItem,
    enchantment: Option<ItemId>,
    with_dormant_curio: bool,
) -> [u8; 32] {
    assert!(!seats.is_empty(), "bota_testkit: seats must be non-empty");
    assert!(
        (1..=5).contains(&tier),
        "bota_testkit: neutral tier must be 1..=5, got {tier}"
    );
    let want_art = artifact.resolve_item();
    let art_tier = neutral_tier_of(want_art).unwrap_or(tier);
    assert!(
        art_tier <= tier,
        "bota_testkit: artifact {want_art:?} belongs to tier {art_tier} > requested tier {tier}"
    );
    assert!(
        !(with_dormant_curio && art_tier < tier),
        "bota_testkit: cannot combine with_dormant_curio=true with keeping earlier-tier artifact \
         {want_art:?} (tier {art_tier}) into tier {tier}"
    );
    let curio = bota_core::item_by_key("item_dormant_curio").expect("item_dormant_curio");
    let seat_info: Vec<(SlotId, Option<bota_proto::Attribute>)> = seats
        .iter()
        .map(|&(seat, hero)| {
            (
                SlotId(seat),
                hero_def(hero).and_then(|def| def.unit.primary),
            )
        })
        .collect();

    for candidate in 0u64..100_000 {
        let mut key = [0u8; 32];
        for (i, chunk) in key.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            *chunk = candidate.wrapping_add(i as u64).to_le_bytes();
        }
        let rng = MatchRng::new(&key, seed);
        let all_ok = seat_info.iter().all(|&(slot, primary)| {
            let mut current: Option<ItemId> = None;
            for step_tier in 1..=tier {
                let mut stream = rng.for_neutral_offer(slot, u32::from(step_tier - 1));
                let Some(offer) =
                    draw_neutral_offer(step_tier, primary, current, |n| stream.below(n))
                else {
                    return false;
                };
                if step_tier == tier {
                    let has_art = offer.artifacts().contains(&want_art);
                    let has_ench = enchantment
                        .is_none_or(|want_e| offer.enchantments().iter().any(|e| e.item == want_e));
                    if !(has_art && has_ench) {
                        return false;
                    }
                } else if with_dormant_curio {
                    if !offer.artifacts().contains(&curio) {
                        return false;
                    }
                    current = Some(curio);
                } else if art_tier < tier && step_tier >= art_tier {
                    if !offer.artifacts().contains(&want_art) {
                        return false;
                    }
                    current = Some(want_art);
                } else {
                    let Some(pick) = offer.artifacts().iter().copied().find(|&id| id != curio)
                    else {
                        return false;
                    };
                    current = Some(pick);
                }
            }
            true
        });
        if all_ok {
            return key;
        }
    }
    panic!(
        "bota_testkit: no master_key in 100k tries offered {want_art:?} (ench={enchantment:?}, \
         curio={with_dormant_curio}) at tier {tier} for seats {seats:?}"
    );
}

impl<'a> ActorCmd<'a> {
    /// Advances game clock + Madstone and crafts sequentially from Tier 1 through `tier` via
    /// real [`bota_proto::Order::CraftNeutral`] orders to equip `artifact` (and optional
    /// `enchantment`).
    ///
    /// Reads offers strictly from the wire [`bota_client_core::ClientSession::my_neutral_offer`]
    /// state and game clock from [`bota_proto::WorldView::game_tick`]. When `with_dormant_curio`
    /// is false, intermediate tiers always pick the first non-`DORMANT_CURIO` artifact so Curio
    /// potency is never accidentally triggered.
    ///
    /// Pair with [`master_key_for_neutral`] / [`master_key_for_neutrals`] and
    /// `.neutral_items(true)` on [`crate::ScenarioBuilder`].
    #[track_caller]
    pub fn craft_neutral_item(
        mut self,
        tier: u8,
        artifact: impl IntoItem,
        enchantment: Option<ItemId>,
        with_dormant_curio: bool,
    ) -> Self {
        let want_art = artifact.resolve_item();
        let art_tier = neutral_tier_of(want_art).unwrap_or(tier);
        let curio = bota_core::item_by_key("item_dormant_curio").expect("item_dormant_curio");
        let unlock_secs = NEUTRAL_CRAFTING.tiers[usize::from(tier - 1)].start_seconds;
        let idx = self.seat.index();

        self.server.start_game();
        let pregame_ticks = self.server.sessions[idx].statics().metadata().pregame_ticks;
        let horn = rules::Schedule::of(pregame_ticks).horn;
        let rate = u32::from(self.server.tick_rate());
        let target_clock = horn.saturating_add(unlock_secs.saturating_mul(rate));
        if self.server.raw_view(idx).game_tick() < target_clock {
            self.server.set_game_time(unlock_secs);
        }
        self = self.madstone(1000);

        for step_tier in 1..=tier {
            let (offer_tier, artifacts, enchantments) = self.server.sessions[idx]
                .my_neutral_offer()
                .unwrap_or_else(|| {
                    panic!(
                        "bota_testkit: seat {idx} has no wire neutral offer at tier {step_tier} \
                         (did you enable `.neutral_items(true)`?)"
                    )
                });
            assert_eq!(
                offer_tier, step_tier,
                "bota_testkit: expected neutral offer tier {step_tier}, got {offer_tier}"
            );
            let (art_idx, ench_idx) = if step_tier == tier {
                let a = artifacts
                    .iter()
                    .position(|&id| id == want_art)
                    .unwrap_or_else(|| {
                        panic!(
                            "bota_testkit: tier {tier} offer {artifacts:?} missing {want_art:?} \
                             (use master_key_for_neutral / master_key_for_neutrals)"
                        )
                    });
                let e = match enchantment {
                    Some(want_e) => enchantments
                        .iter()
                        .position(|choice| choice.item == want_e)
                        .unwrap_or_else(|| {
                            panic!("bota_testkit: tier {tier} offer missing enchantment {want_e:?}")
                        }),
                    None => 0,
                };
                (a, e)
            } else if with_dormant_curio {
                let a = artifacts
                    .iter()
                    .position(|&id| id == curio)
                    .expect("bota_testkit: Dormant Curio missing from intermediate tier offer");
                (a, 0)
            } else if art_tier < tier && step_tier >= art_tier {
                let a = artifacts
                    .iter()
                    .position(|&id| id == want_art)
                    .unwrap_or_else(|| {
                        panic!(
                            "bota_testkit: tier {step_tier} offer {artifacts:?} missing \
                             earlier-tier artifact {want_art:?} (use master_key_for_neutral)"
                        )
                    });
                (a, 0)
            } else {
                let a = artifacts
                    .iter()
                    .position(|&id| id != curio)
                    .expect("bota_testkit: intermediate tier offer only contained Dormant Curio");
                (a, 0)
            };
            self = self.craft_neutral(
                u8::try_from(art_idx).expect("artifact idx fits u8"),
                u8::try_from(ench_idx).expect("ench idx fits u8"),
            );
            self.server.step_ticks(1);
        }
        self
    }

    /// Swaps / recrafts from the seat's currently open wire neutral offer to `artifact` (and
    /// optional `enchantment`) via real [`bota_proto::Order::CraftNeutral`].
    #[track_caller]
    pub fn swap_neutral(self, artifact: impl IntoItem, enchantment: Option<ItemId>) -> Self {
        let want_art = artifact.resolve_item();
        let idx = self.seat.index();
        let (_tier, artifacts, enchantments) = self.server.sessions[idx]
            .my_neutral_offer()
            .unwrap_or_else(|| {
                panic!("bota_testkit: seat {idx} has no active wire neutral offer to swap")
            });
        let art_idx = artifacts
            .iter()
            .position(|&id| id == want_art)
            .unwrap_or_else(|| {
                panic!("bota_testkit: active neutral offer {artifacts:?} missing {want_art:?}")
            });
        let ench_idx = match enchantment {
            Some(want_e) => enchantments
                .iter()
                .position(|choice| choice.item == want_e)
                .unwrap_or_else(|| {
                    panic!("bota_testkit: active neutral offer missing enchantment {want_e:?}")
                }),
            None => 0,
        };
        let next = self.craft_neutral(
            u8::try_from(art_idx).expect("artifact idx fits u8"),
            u8::try_from(ench_idx).expect("ench idx fits u8"),
        );
        next.server.step_ticks(1);
        next
    }
}
