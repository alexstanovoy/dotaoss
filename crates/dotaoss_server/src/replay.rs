//! Writing the replay file (re-exported from [`dotaoss_replay::writer`]).

pub use dotaoss_replay::writer::ReplayWriter;

#[cfg(test)]
mod tests {
    use dotaoss_proto::{
        EventKind, FullRecord, ReplayRecord, ServerMsg, Tick, Ticks, encode_frame_to_vec,
    };
    use dotaoss_replay::limits::DEFAULT_REPLAY_MAX_BYTES;
    use dotaoss_replay::writer::msg_record_frame;

    /// A message recorded from its frame is the record a fresh encode
    /// writes, byte for byte.
    #[test]
    fn a_message_recorded_from_its_frame_is_the_record_encoded_afresh() {
        for msg in [
            ServerMsg::Spectate(Box::new(FullRecord::new(
                Tick::new(300),
                dotaoss_proto::WorldView {
                    tick: Tick::new(300),
                    ..dotaoss_proto::WorldView::default()
                },
                vec![EventKind::TreeGrew {
                    at: dotaoss_proto::Vec2::from_ints(512, 768),
                }],
            ))),
            ServerMsg::Spectate(Box::new(FullRecord::new(
                Tick::ZERO,
                dotaoss_proto::WorldView::default(),
                Vec::new(),
            ))),
        ] {
            let frame = encode_frame_to_vec(&msg).expect("a message encodes");
            let (head, payload) = msg_record_frame(&frame).expect("a record");
            let recorded = [&head[..], payload].concat();
            let fresh = encode_frame_to_vec(&ReplayRecord::Msg(msg)).expect("a record encodes");
            assert_eq!(recorded, fresh);
        }
    }

    /// A match's public description, as a replay starts with it.
    fn match_info() -> dotaoss_proto::MatchInfo {
        let rules = dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID));
        dotaoss_proto::MatchInfo {
            match_id: 1,
            map: dotaoss_core::DOTA_ID,
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 0,
            terrain_rle: Vec::new(),
            opaque_cells: Vec::new(),
            mode: dotaoss_proto::TickMode::Realtime,
            picks: Vec::new(),
            shop: Vec::new(),
            fountains: [dotaoss_proto::Vec2::ZERO; 2],
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            secret_shops: Vec::new(),
            neutral_items: false,
            rules,
        }
    }

    /// A frame too large for what is left under a 2 MiB cap ends the stream before it: the
    /// trailer describes the stream it closes, while the metadata file goes on with the match.
    #[test]
    fn a_frame_refused_at_the_cap_stays_out_of_the_trailer_and_in_the_metadata_file() {
        use dotaoss_proto::{ItemId, ServerMsg, SlotId};
        use dotaoss_replay::meta::{MetaRecord, decode};
        let dir = std::env::temp_dir();
        let replay = dir.join(format!("dotaoss-refused-frame-{}.drp", std::process::id()));
        let meta = dir.join(format!("dotaoss-refused-frame-{}.meta", std::process::id()));
        let mut writer = super::ReplayWriter::open(Some(&replay), Some(2 << 20), Some(&meta), true)
            .expect("writer");
        let start = ServerMsg::MatchStart {
            info: Box::new(match_info()),
        };
        writer.record(&ReplayRecord::Msg(start));
        let mut events = Vec::with_capacity(300_001);
        events.push(EventKind::ItemBought {
            slot: SlotId::of::<0>(),
            item: ItemId::HEALING_SALVE,
        });
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..300_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            events.push(EventKind::TreeGrew {
                at: dotaoss_proto::Vec2 {
                    x: dotaoss_proto::Fixed {
                        raw: (state as i32) & 0x3fff_ffff,
                    },
                    y: dotaoss_proto::Fixed {
                        raw: ((state >> 32) as i32) & 0x3fff_ffff,
                    },
                },
            });
        }
        writer.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            FullRecord::new(
                Tick::new(900),
                dotaoss_proto::WorldView {
                    tick: Tick::new(900),
                    ..dotaoss_proto::WorldView::default()
                },
                events,
            ),
        ))));
        assert!(writer.finish(), "the cap closed the stream");
        let bought = |bytes: &[u8]| {
            decode(bytes)
                .expect("metadata")
                .records
                .iter()
                .any(|record| matches!(record, MetaRecord::Purchase { tick: 900, .. }))
        };
        let file = std::fs::File::open(&replay).expect("the replay");
        let trailer = dotaoss_replay::trailer::find(&mut std::io::BufReader::new(file))
            .expect("read")
            .expect("a trailer");
        let standalone = std::fs::read(&meta).expect("the metadata file");
        std::fs::remove_file(&replay).expect("remove fixture");
        std::fs::remove_file(&meta).expect("remove fixture");
        assert!(
            !bought(&trailer),
            "the trailer holds only what the stream does"
        );
        assert!(
            bought(&standalone),
            "the metadata file holds the whole match"
        );
    }

    /// A full-map view of about 2.7 MiB that a compressor cannot shrink: every unit carries
    /// the most effects a unit may, their fields drawn from a fixed xorshift sequence.
    fn incompressible_view() -> dotaoss_proto::WorldView {
        use dotaoss_proto::limits::{MAX_EFFECTS_PER_UNIT, MAX_VIEW_UNITS};
        let cfg = dotaoss_world::MatchConfig {
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            match_id: 7,
            stream: 7,
            master_key: [3; 32],
            picks: vec![dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::of::<0>(),
                team: dotaoss_proto::Team::Radiant,
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            }],
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::rules_for(
                dotaoss_core::DOTA_ID,
                dotaoss_proto::RulePreset::Default,
            ),
            mode: dotaoss_proto::TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
            catalogue: dotaoss_core::Catalogue::FULL,
        };
        use dotaoss_world::MatchKits as _;
        let mut game =
            dotaoss_world::Match::from_config(&cfg, &[], dotaoss_world::chat::SeatChat::Pings)
                .expect("valid match");
        let mut view = game.record().view.clone();
        let template = view.units[0].clone();
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut draw = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u32 | 0x1000_0000
        };
        view.units = (0..MAX_VIEW_UNITS as u32 / 6)
            .map(|idx| {
                let mut unit = template.clone();
                unit.id = dotaoss_proto::EntityId::new(idx, 1);
                unit.effects = (0..MAX_EFFECTS_PER_UNIT)
                    .map(|_| dotaoss_proto::EffectView {
                        effective_controls: 0,
                        id: dotaoss_proto::EffectId::SHADOWRAZE,
                        ticks_left: Some(Ticks::new(draw())),
                        stacks: Some(draw()),
                        caster: Some(dotaoss_proto::EntityId::new(draw(), draw())),
                        inflictor: None,
                        ticks_total: Some(Ticks::new(draw())),
                    })
                    .collect();
                unit
            })
            .collect();
        view
    }

    /// Frames of almost a payload's size each still leave the file within what a player reads:
    /// the cap is checked before a frame is written, not after.
    #[test]
    fn a_default_replay_of_large_incompressible_frames_stays_within_what_a_player_reads() {
        let path =
            std::env::temp_dir().join(format!("dotaoss-compressed-cap-{}.drp", std::process::id()));
        let mut writer = super::ReplayWriter::create(&path, None).expect("writer");
        let mut view = incompressible_view();
        for tick in 0..400 {
            if writer.is_truncated() {
                break;
            }
            let tick = Tick::new(tick);
            view.tick = tick;
            let frame = ServerMsg::encode_spectate_frame(tick, &view, &[]).expect("a frame");
            assert!((2 << 20..4 << 20).contains(&frame.len()), "{}", frame.len());
            writer.record_spectate(tick, &view, &[], &frame);
        }
        assert!(writer.finish(), "the size cap closed the replay");
        let size = std::fs::metadata(&path).expect("the replay").len();
        let mut player = dotaoss_replay::reader::ReplayPlayer::load(&path).expect("a player");
        for _ in 0..100_000 {
            if player.finished() || player.error().is_some() {
                break;
            }
            player.read_messages_through(u32::MAX);
        }
        let read = (player.finished(), player.error().map(ToString::to_string));
        std::fs::remove_file(&path).expect("remove fixture");
        assert!(
            size <= DEFAULT_REPLAY_MAX_BYTES,
            "{size} bytes, past {DEFAULT_REPLAY_MAX_BYTES}"
        );
        assert_eq!(read, (true, None), "a player reads the whole replay");
    }

    fn mixed_event_record(tick: u32, state: &mut u64, count: usize, noisy: bool) -> ReplayRecord {
        let mut events = Vec::with_capacity(count);
        for i in 0..count {
            *state ^= *state << 13;
            *state ^= *state >> 7;
            *state ^= *state << 17;
            let raw_x = if noisy {
                (*state as i32) & 0x3fff_ffff
            } else {
                ((i % 17) as i32) << 16
            };
            let raw_y = if noisy {
                ((*state >> 32) as i32) & 0x3fff_ffff
            } else {
                (((i + tick as usize) % 23) as i32) << 16
            };
            events.push(EventKind::TreeGrew {
                at: dotaoss_proto::Vec2 {
                    x: dotaoss_proto::Fixed { raw: raw_x },
                    y: dotaoss_proto::Fixed { raw: raw_y },
                },
            });
        }
        let tick = Tick::new(tick);
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord::new(
            tick,
            dotaoss_proto::WorldView {
                tick,
                ..dotaoss_proto::WorldView::default()
            },
            events,
        ))))
    }

    /// Small caps fed mixed compressible and incompressible records never overshoot their byte
    /// budget and always produce a complete Zstandard stream that unpacks cleanly to EOF.
    #[test]
    fn small_caps_with_mixed_records_never_overshoot_and_unpack_cleanly() {
        let dir = std::env::temp_dir();
        for cap in [20 << 10, 64 << 10] {
            for seed in 1_u64..=8 {
                let path = dir.join(format!(
                    "dotaoss-small-cap-{cap}-{seed}-{}.drp",
                    std::process::id()
                ));
                let mut writer = super::ReplayWriter::create(&path, Some(cap)).expect("writer");
                let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                for tick in 0..200_u32 {
                    if writer.is_truncated() {
                        break;
                    }
                    let noisy = tick % 3 != 0;
                    let count = if noisy { 90 } else { 1_400 };
                    writer.record(&mixed_event_record(tick, &mut state, count, noisy));
                }
                assert!(writer.finish(), "cap {cap} seed {seed} should truncate");
                let size = std::fs::metadata(&path).expect("metadata").len();
                assert!(size <= cap, "cap {cap} seed {seed}: {size} > {cap}");
                let mut unpacked = Vec::new();
                std::io::Read::read_to_end(
                    &mut dotaoss_replay::reader::UnpackedReplay::new(
                        std::fs::File::open(&path).expect("file"),
                    ),
                    &mut unpacked,
                )
                .expect("closed stream unpacks cleanly");
                std::fs::remove_file(&path).expect("remove temp replay");
                assert!(!unpacked.is_empty());
            }
        }
    }
}
