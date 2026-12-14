//! Hidden randomness. Nothing here ever reaches a participant.

use dotaoss_core::Odds;
use dotaoss_proto::{EntityId, SlotId, Team};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng};

use crate::engine::{Fnv, Specimen, StateHash};

/// What a stream feeds. Each purpose draws from a stream of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum Purpose {
    /// Evasion and uphill-miss ordering.
    Evasion = 2,
    /// Which roster a neutral camp puts out.
    NeutralSpawn = 4,
    /// Which melee creep of a wave carries the flag.
    Wave = 5,
    /// Pierce ordering.
    Pierce = 6,
    /// What each kill paying a gold range pays.
    Bounty = 7,
    /// What each swing with a damage range deals.
    DamageRoll = 8,
    // 9 was the order the blows landing in one tick are felt in: now [`MatchRng::hit_order`].
    /// Which way a tick takes its entities: up or down the slots.
    TickOrder = 10,
    /// Which swings an accuracy aura lets through evasion.
    Accuracy = 11,
    /// Critical strike ordering.
    Crit = 12,
    /// Whether a neutral answers the death of one of its camp with a cast.
    NeutralCast = 13,
    /// Which of the heroes gathering a Shrine of Wisdom it rewards. Drawn
    /// from the Shrine's own stream of each activation only.
    Shrine = 14,
    /// Which power rune and which river spot a river spawn puts out. Drawn
    /// from the stream of each spawn alone, keyed by its count.
    Rune = 15,
    /// Which of the heroes standing in a Lotus Pool is handed the lotus it
    /// grew, drawn from the stream of each pluck alone.
    Lotus = 16,
    /// Independent lair respawn draws, keyed by row and fall count.
    Lair = 17,
    /// The chance procs of the items a unit carries (critical strikes, bashes, chain lightning,
    /// split shots, damage blocks), each source on a stream of its own, keyed by its place.
    ItemProc = 18,
    /// Where around its spawner a new rune is put when the spawner's own spot is taken: the turn
    /// of the rings of spots, drawn from the stream of each placement alone, keyed by the game
    /// clock and the spawner.
    RunePlace = 19,
    /// Which unit a Snowball Shot bounces to, drawn from the stream of each bounce alone,
    /// keyed by the shot's marker and the bounces it has left.
    SeedShot = 20,
    /// Per-seat, per-craft-step neutral crafting offer draws. Independent of match-global RNG.
    NeutralOffer = 21,
    /// Deterministic teammate choice for secondary Madstone awards on camp clears.
    NeutralSecondary = 22,
    /// Deterministic Ability Draft hero pool draws and turn timeout auto-picks.
    AbilityDraft = 23,
    /// Shard Glaives choose a unit to bounce to at impact.
    GlaivesBounce = 24,
    LuckyShot = 25,
    /// Soul Assumption targets equidistant from the caster.
    SoulAssumption = 26,
    /// Oracle draws a new Tarot Card.
    DivinersDeck = 27,
    /// Which of the two lowest-net-worth unsharded allies receives a Tormentor's Shard.
    Tormentor = 28,
    /// Flagbearer slot selection for Greater Horn of Battle waves.
    GreaterHorn = 29,
    /// Shodo Sai marks an attacked unit.
    ShodoSai = 30,
    /// Whether Muerta's Gunslinger fires a second shot, drawn from the stream
    /// of the attacker at the tick of the attack.
    Gunslinger = 31,
    /// Which souvenir a Ringmaster souvenir charge rolls, drawn from the stream
    /// of the earner at the tick of the grant.
    Souvenir = 32,
    /// Whether Essence Flux restores mana, drawn from the stream of the caster
    /// at the tick of the cast.
    EssenceFlux = 33,
    /// Whether a blow on a Mjollnir Static Charge holder discharges it, drawn from the
    /// holder's stream at the tick of the blow, one draw after another within the tick.
    StaticCharge = 34,
    /// Neutral artifact relocation and projectile targets use independent tick streams.
    Flicker = 35,
    Rattlecage = 36,
    Forage = 37,
    /// What a spell picks at random (a target, a spot, a chance), drawn from the stream of the
    /// unit that casts it ([`MatchRng::for_spell_choice`]).
    SpellChoice = 38,
}

/// The slot of [`Purpose`]'s numbering whose match-wide stream orders the blows landing in one
/// tick. It has no [`Purpose`] of its own so that nothing else can draw from it.
const HIT_ORDER_SLOT: usize = 9;

/// The purposes with a stream of the match as a whole, whose draws the
/// world's fingerprint counts: every one up to [`Purpose::NeutralCast`].
/// One after it draws from the streams of units alone
/// ([`MatchRng::for_unit`]), which are drawn afresh and keep no count.
const PURPOSE_COUNT: usize = Purpose::NeutralCast as usize + 1;

/// The root of all hidden randomness in one match, reproducible from the
/// pair of a server key and a stream number.
#[derive(Clone, Debug)]
pub struct MatchRng {
    seed: [u8; 32],
    global: [Stream; PURPOSE_COUNT],
}

impl MatchRng {
    /// Derives the randomness of one match.
    pub fn new(master_key: &[u8; 32], stream: u64) -> MatchRng {
        let mut root = ChaCha8Rng::from_seed(*master_key);
        root.set_stream(stream);
        let mut seed = [0u8; 32];
        root.fill_bytes(&mut seed);
        let global = std::array::from_fn(|purpose| {
            open_stream(seed, GLOBAL_BIT | ((purpose as u64) << PURPOSE_SHIFT))
        });
        MatchRng { seed, global }
    }

    /// A stream that belongs to the match as a whole.
    pub fn global(&mut self, purpose: Purpose) -> &mut Stream {
        assert!(
            (purpose as usize) < PURPOSE_COUNT,
            "{purpose:?} draws from the streams of units alone"
        );
        &mut self.global[purpose as usize]
    }

    /// The stream that orders the blows landing in one tick. Spells draw their own choices from
    /// [`MatchRng::for_spell_choice`]: a draw here moves the order of every fight in the match.
    pub(super) fn hit_order(&mut self) -> &mut Stream {
        &mut self.global[HIT_ORDER_SLOT]
    }

    /// A fresh stream that belongs to one unit and one of its sources of
    /// chance. `source` separates several sources on the same unit. Keyed by
    /// the slot index, not the generation: every occupant of a slot gets the
    /// same stream.
    pub fn for_unit(&self, purpose: Purpose, unit: EntityId, source: u8) -> Stream {
        open_stream(
            self.seed,
            ((purpose as u64) << PURPOSE_SHIFT) | ((unit.idx as u64) << UNIT_SHIFT) | source as u64,
        )
    }

    /// A per-unit stream starting at the ChaCha block for this tick.
    pub fn for_unit_at_tick(&self, purpose: Purpose, unit: EntityId, tick: u32) -> Stream {
        let mut stream = self.for_unit(purpose, unit, 0);
        stream.inner.set_word_pos(u128::from(tick) << 4);
        stream
    }

    /// The stream of the choices `caster` makes at `tick` under `ordinal`, whatever other fights
    /// and other casters drew before it. Each (tick, ordinal) owns 2^8 words of the caster's
    /// stream, so no tick or ordinal ever replays another's.
    pub fn for_spell_choice(&self, caster: EntityId, tick: u32, ordinal: u16) -> Stream {
        let mut stream = self.for_unit(Purpose::SpellChoice, caster, 0);
        stream
            .inner
            .set_word_pos(((u128::from(tick) << 16) | u128::from(ordinal)) << 8);
        stream
    }

    /// A Static Charge holder's stream at `tick`, past the `drawn` draws already taken in it.
    /// Each tick owns 2^8 words of the holder's stream, so no tick ever replays another's.
    pub fn for_static_charge(&self, holder: EntityId, tick: u32, drawn: u8) -> Stream {
        let mut stream = self.for_unit(Purpose::StaticCharge, holder, 0);
        stream
            .inner
            .set_word_pos((u128::from(tick) << 8) | u128::from(drawn));
        stream
    }

    /// A fresh stream for Ability Draft pool generation (`step == 0`) and timeout auto-picks
    /// (`step >= 1`). Independent of match-global RNG streams.
    pub fn for_ability_draft(&self, step: u16) -> Stream {
        open_stream(
            self.seed,
            ((Purpose::AbilityDraft as u64) << PURPOSE_SHIFT) | u64::from(step),
        )
    }

    /// A fresh stream that holds back one seat's orders in flight. Apart
    /// from every stream of the simulation itself.
    pub fn for_order_delay(&self, slot: SlotId) -> Stream {
        open_stream(self.seed, ORDER_DELAY_BIT | u64::from(slot.0))
    }

    /// A fresh stream that orders the names one side is given for the
    /// entities it is told of first on the same tick. Apart from every
    /// stream of the simulation itself.
    pub fn for_handles(&self, team: Team) -> Stream {
        open_stream(self.seed, HANDLES_BIT | team as u64)
    }

    /// A fresh stream for one seat's neutral crafting offer at `craft_step` (0 for Tier 1,
    /// 1 for Tier 2, ..., 3 for Tier 4, 4+ for Tier 4 recrafts). Independent of match-global RNG.
    pub fn for_neutral_offer(&self, slot: SlotId, craft_step: u32) -> Stream {
        open_stream(
            self.seed,
            ((Purpose::NeutralOffer as u64) << PURPOSE_SHIFT)
                | (u64::from(craft_step) << UNIT_SHIFT)
                | u64::from(slot.0),
        )
    }

    /// A fresh stream for choosing which teammate receives the secondary Madstone share on a
    /// camp clear at `tick`. Independent of match-global RNG.
    pub fn for_neutral_secondary(&self, camp: u8, tick: u32) -> Stream {
        open_stream(
            self.seed,
            ((Purpose::NeutralSecondary as u64) << PURPOSE_SHIFT)
                | (u64::from(tick) << UNIT_SHIFT)
                | u64::from(camp),
        )
    }

    pub fn for_glaives_bounce(&self, source: EntityId, target: EntityId, tick: u32) -> Stream {
        let mut stream = open_stream(
            self.seed,
            ((Purpose::GlaivesBounce as u64) << PURPOSE_SHIFT) | u64::from(source.idx),
        );
        let impact = (u128::from(tick) << 32) | u128::from(target.idx);
        stream.inner.set_word_pos(impact << 4);
        stream
    }

    /// A fresh stream for selecting the Aghanim's Shard recipient on the `falls`-th Tormentor kill.
    pub fn for_tormentor(&self, falls: u32) -> Stream {
        open_stream(
            self.seed,
            ((Purpose::Tormentor as u64) << PURPOSE_SHIFT) | u64::from(falls),
        )
    }

    /// A fresh stream for Greater Horn of Battle flagbearer placement, isolated from `Purpose::Wave`.
    pub fn for_greater_horn(&self, user: EntityId, tick: u32, step: u8) -> Stream {
        let mut stream = open_stream(
            self.seed,
            ((Purpose::GreaterHorn as u64) << PURPOSE_SHIFT)
                | (u64::from(user.idx) << UNIT_SHIFT)
                | u64::from(step),
        );
        stream.inner.set_word_pos(u128::from(tick) << 4);
        stream
    }

    pub(crate) fn for_specialist_prd(&self, stream: u64, offset: u64) -> Stream {
        let mut stream = open_stream(self.seed, (1 << 60) | stream);
        // Reserve 2^35 draws per origin and purpose on each logical body's stream.
        stream.inner.set_word_pos(u128::from(offset) << 35);
        stream
    }

    /// The root seed every stream is derived from.
    pub fn seed(&self) -> &[u8; 32] {
        &self.seed
    }

    /// Draw counts of match-global streams in purpose order.
    pub fn global_draws(&self) -> impl Iterator<Item = u64> + '_ {
        self.global.iter().map(|stream| stream.draws)
    }
}

fn open_stream(seed: [u8; 32], stream_id: u64) -> Stream {
    let mut inner = ChaCha8Rng::from_seed(seed);
    inner.set_stream(stream_id);
    Stream { inner, draws: 0 }
}

const GLOBAL_BIT: u64 = 1 << 63;
const ORDER_DELAY_BIT: u64 = 1 << 62;
const HANDLES_BIT: u64 = 1 << 61;
const _: () = assert!(((PURPOSE_COUNT as u64) << PURPOSE_SHIFT) <= HANDLES_BIT);
const PURPOSE_SHIFT: u32 = 48;
const UNIT_SHIFT: u32 = 8;

/// One independent sequence of hidden draws.
#[derive(Clone, Debug)]
pub struct Stream {
    inner: ChaCha8Rng,
    draws: u64,
}

impl Stream {
    /// Draws taken from this stream since it was opened.
    pub fn draws(&self) -> u64 {
        self.draws
    }

    /// The next value.
    pub fn next_u32(&mut self) -> u32 {
        self.draws = self
            .draws
            .checked_add(1)
            .expect("random draw counter overflow");
        self.inner.next_u32()
    }

    /// A value in `0..n`, drawn without bias.
    ///
    /// Panics when `n` is zero.
    pub fn below(&mut self, n: u32) -> u32 {
        assert!(n > 0, "below(0) has no answer");
        // Reject the tail that would make low values more likely.
        let zone = ((1u64 << 32) / n as u64) * n as u64;
        loop {
            let v = self.next_u32() as u64;
            if v < zone {
                return (v % n as u64) as u32;
            }
        }
    }
}

/// One source of chance rolling with Dota's pseudo-random distribution: the
/// `n`-th attempt since its last hit hits with `n` times the step of its
/// chance ([`Odds::prd_step`]), so a run of misses grows ever likelier to end
/// and over many attempts it hits at its chance. Its draws come from a hidden
/// stream of its own.
///
/// A chance that changes keeps the run of misses so far: the next attempt
/// rolls with the new chance's step.
#[derive(Clone, Debug)]
pub struct PseudoRandom {
    stream: Stream,
    /// Attempts missed since the last hit.
    misses: u32,
    /// The chance last rolled, and its step.
    step: (Odds, u64),
    /// The tick before which the source rolls nothing, for a source that keeps a wait of its own
    /// (Maelstrom's Chain Lightning: no item cooldown, no cooldown cut, no refresh); zero for none.
    ready_at: u32,
}

impl PseudoRandom {
    /// A source drawing from `stream`, as if it had just hit.
    pub fn new(stream: Stream) -> PseudoRandom {
        PseudoRandom {
            stream,
            misses: 0,
            step: (Odds::NEVER, 0),
            ready_at: 0,
        }
    }

    /// Whether its own wait is over at `tick`.
    pub fn ready(&self, tick: u32) -> bool {
        tick >= self.ready_at
    }

    /// Starts its own wait: it rolls nothing before `tick`.
    pub fn wait_until(&mut self, tick: u32) {
        self.ready_at = tick;
    }

    /// Whether this attempt hits at `odds`. A chance that never hits rolls
    /// nothing and leaves the run as it is.
    pub fn roll(&mut self, odds: Odds) -> bool {
        if odds == Odds::NEVER {
            return false;
        }
        if self.step.0 != odds {
            self.step = (odds, odds.prd_step());
        }
        const DRAW_SPACE: u64 = 1 << 32;
        let threshold = self.step.1.saturating_mul(u64::from(self.misses) + 1);
        let hits = threshold >= DRAW_SPACE || u64::from(self.stream.next_u32()) < threshold;
        self.misses = if hits { 0 } else { self.misses + 1 };
        hits
    }

    /// Draw count and run of misses determining the next outcome.
    pub fn state(&self) -> (u64, u32) {
        (self.stream.draws, self.misses)
    }
}

/// One entity's sources of one kind of chance, by the place each is given
/// at: an item's slot, an ability's.
#[derive(Clone, Debug, Default, StateHash, Specimen)]
pub struct Rolls(Vec<Option<PseudoRandom>>);

impl Rolls {
    /// The source at a place, opened with `open` the first time it rolls.
    pub fn at(&mut self, place: usize, open: impl FnOnce() -> PseudoRandom) -> &mut PseudoRandom {
        if self.0.len() <= place {
            self.0.resize_with(place + 1, || None);
        }
        self.0[place].get_or_insert_with(open)
    }

    /// The source at a place, if it has rolled.
    pub fn at_opened(&mut self, place: usize) -> Option<&mut PseudoRandom> {
        self.0.get_mut(place).and_then(Option::as_mut)
    }

    /// Replaces the entry at `place` with `entry`, returning the previous entry if any.
    pub fn replace(&mut self, place: usize, entry: Option<PseudoRandom>) -> Option<PseudoRandom> {
        if self.0.len() <= place {
            entry.as_ref()?;
            self.0.resize_with(place + 1, || None);
        }
        std::mem::replace(&mut self.0[place], entry)
    }

    /// Every source opened, by place.
    pub fn sources(&self) -> &[Option<PseudoRandom>] {
        &self.0
    }
}

/// The key is where every stream comes from, and a stream's place is its draw count.
impl StateHash for MatchRng {
    fn state_hash(&self, fnv: &mut Fnv) {
        let MatchRng { seed, global } = self;
        seed.state_hash(fnv);
        global.state_hash(fnv);
    }
}

/// The generator of a stream is fixed by the seed, the stream's number, its word position and the
/// draws made from it.
impl StateHash for Stream {
    fn state_hash(&self, fnv: &mut Fnv) {
        let Stream { inner, draws } = self;
        inner.get_stream().state_hash(fnv);
        let word_pos = inner.get_word_pos();
        (word_pos as u64).state_hash(fnv);
        ((word_pos >> 64) as u64).state_hash(fnv);
        draws.state_hash(fnv);
    }
}

/// The step is the chance last rolled worked out, and follows from it.
impl StateHash for PseudoRandom {
    fn state_hash(&self, fnv: &mut Fnv) {
        let PseudoRandom {
            stream,
            misses,
            step: _,
            ready_at,
        } = self;
        stream.state_hash(fnv);
        misses.state_hash(fnv);
        // A source that keeps no wait hashes as one before the field was.
        if *ready_at != 0 {
            fnv.u8(0xA7);
            ready_at.state_hash(fnv);
        }
    }
}

/// All combat chance sequences owned by one entity, stored in a generational
/// [`Table`](crate::engine::Table) so despawned entities never leak PRD state across slot reuse.
#[derive(Clone, Debug, Default)]
pub struct PrdBank {
    /// Target evasion PRD sequence (excludes uphill miss and attacker blind).
    pub evasion: Option<PseudoRandom>,
    /// Accuracy sequence.
    pub accuracy: Option<PseudoRandom>,
    /// Pierce sequences, by item slot.
    pub pierce: Rolls,
    /// Critical strike and item/ability attack-proc sequences, by place.
    pub crit: Rolls,
    /// Primary incoming physical damage block PRD sequence (source index 0).
    pub block: Option<PseudoRandom>,
    pub lucky_shot: Option<PseudoRandom>,
    /// Uniform damage block rolls for a melee hero, apart from its items' and buffs'.
    pub innate_block: Option<Stream>,
    /// True-RNG stream for uphill miss rolls (25%, non-PRD).
    pub uphill: Option<Stream>,
    /// Attacker-side blind sequence, independent of target evasion PRD.
    pub blind: Option<PseudoRandom>,
    /// Additional per-source damage block PRD sequences (source index 1+).
    pub extra_blocks: Rolls,
    /// Next per-entity item instance UID assigned lazily on first item PRD roll.
    pub next_item_uid: u32,
    /// Item instance UIDs currently bound to each carried slot (`0..INVENTORY_SLOTS` + neutral).
    pub slot_uids: [u32; dotaoss_core::rules::INVENTORY_SLOTS + 1],
    /// Detached item PRD states (e.g. backpacked items) keyed by instance UID.
    pub detached_items: Vec<(
        u32,
        [Option<PseudoRandom>; dotaoss_core::MAX_ITEM_STRIKES],
        Option<PseudoRandom>,
    )>,
}

impl PrdBank {
    pub fn has_item_prd(&self) -> bool {
        self.next_item_uid != 0
    }
}

impl StateHash for PrdBank {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.evasion.state_hash(fnv);
        self.accuracy.state_hash(fnv);
        self.pierce.state_hash(fnv);
        self.crit.state_hash(fnv);
        self.block.state_hash(fnv);
        if let Some(lucky_shot) = &self.lucky_shot {
            fnv.u8(0x33);
            lucky_shot.state_hash(fnv);
        }
        if let Some(innate_block) = &self.innate_block {
            fnv.u8(0x34);
            innate_block.state_hash(fnv);
        }
        if let Some(uphill) = &self.uphill {
            fnv.u8(0x35);
            uphill.state_hash(fnv);
        }
        if let Some(blind) = &self.blind {
            fnv.u8(0x36);
            blind.state_hash(fnv);
        }
        if !self.extra_blocks.sources().is_empty() {
            fnv.u8(0x37);
            self.extra_blocks.state_hash(fnv);
        }
        if self.next_item_uid != 0 {
            fnv.u8(0x38);
            self.next_item_uid.state_hash(fnv);
            self.slot_uids.state_hash(fnv);
            self.detached_items.len().state_hash(fnv);
            for (uid, crits, pierce) in &self.detached_items {
                uid.state_hash(fnv);
                crits.state_hash(fnv);
                pierce.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
mod specimens {
    use super::*;
    use crate::engine::Specimen;

    impl Specimen for Stream {
        fn low() -> Self {
            open_stream([0; 32], 1)
        }

        fn high() -> Self {
            Stream {
                draws: 5,
                ..open_stream([0; 32], 2)
            }
        }
    }

    impl Specimen for PseudoRandom {
        fn low() -> Self {
            PseudoRandom::new(Stream::low())
        }

        fn high() -> Self {
            PseudoRandom {
                stream: Stream::high(),
                misses: 3,
                step: (Odds::NEVER, 0),
                ready_at: 7,
            }
        }
    }

    impl Specimen for PrdBank {
        fn low() -> Self {
            Self::default()
        }

        fn high() -> Self {
            Self {
                evasion: Specimen::high(),
                accuracy: Specimen::high(),
                pierce: Specimen::high(),
                crit: Specimen::high(),
                block: Specimen::high(),
                lucky_shot: Specimen::high(),
                innate_block: Specimen::high(),
                uphill: Specimen::high(),
                blind: Specimen::high(),
                extra_blocks: Specimen::high(),
                next_item_uid: 1,
                slot_uids: [1, 0, 0, 0, 0, 0, 0],
                detached_items: Vec::new(),
            }
        }
    }

    impl Specimen for MatchRng {
        fn low() -> Self {
            MatchRng::new(&[0; 32], 0)
        }

        fn high() -> Self {
            let mut rng = MatchRng::new(&[1; 32], 1);
            rng.global(Purpose::Wave).next_u32();
            rng
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash_stream(stream: &Stream) -> u64 {
        let mut fnv = Fnv::new();
        stream.state_hash(&mut fnv);
        fnv.done()
    }

    #[test]
    fn stream_state_hash_distinguishes_stream_id_and_word_pos_and_matches_identical_streams() {
        let rng = MatchRng::new(&[7; 32], 42);
        let unit = EntityId {
            idx: 3,
            generation: 1,
        };
        let mut slot0_a = rng.for_unit(Purpose::ItemProc, unit, 0);
        let mut slot0_b = rng.for_unit(Purpose::ItemProc, unit, 0);
        let mut slot1 = rng.for_unit(Purpose::ItemProc, unit, 1);

        assert_eq!(hash_stream(&slot0_a), hash_stream(&slot0_b));
        assert_ne!(hash_stream(&slot0_a), hash_stream(&slot1));

        let _ = slot0_a.next_u32();
        let _ = slot0_b.next_u32();
        let _ = slot1.next_u32();
        assert_eq!(hash_stream(&slot0_a), hash_stream(&slot0_b));
        assert_ne!(hash_stream(&slot0_a), hash_stream(&slot1));

        let spec_a = rng.for_specialist_prd(10, 0);
        let spec_b = rng.for_specialist_prd(10, 1);
        assert_ne!(hash_stream(&spec_a), hash_stream(&spec_b));
    }
}
