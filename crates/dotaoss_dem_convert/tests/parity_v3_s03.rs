//! Replay contract witnesses for the supported Dota 7.42a replay build.

use std::path::PathBuf;

use dotaoss_dem_convert::{ConvertOptions, convert_buffered};
use dotaoss_proto::ServerMsg;
use dotaoss_replay::reader::ReplayPlayer;

/// Valve replays cannot ship with the repository, and a synthetic `.dem` with real entity
/// snapshots is out of reach, so this witness reads a local corpus. It is ignored by default and
/// fails, rather than passes, when run without one.
#[test]
#[ignore = "needs DOTAOSS_TEST_DEM_DIR holding 9165714764.dem.zst (header build 10996); run with --ignored"]
fn dem_conversion_caps_buffered_pregame_snapshots_in_playback() {
    let corpus = std::env::var_os("DOTAOSS_TEST_DEM_DIR")
        .expect("set DOTAOSS_TEST_DEM_DIR to a directory holding 9165714764.dem.zst");
    let input = PathBuf::from(corpus).join("9165714764.dem.zst");
    let options = ConvertOptions {
        max_ticks: 30,
        ..ConvertOptions::default()
    };
    let (stats, buffers) = convert_buffered(&input, &options).expect("convert the DEM");
    let mut player = ReplayPlayer::from_bytes(buffers.replay);
    let mut snapshots = 0;
    for _ in 0..1_000 {
        snapshots += player
            .read_messages_through(u32::MAX)
            .iter()
            .filter(|message| matches!(message, ServerMsg::Spectate(..)))
            .count();
        if player.finished() || player.error().is_some() {
            break;
        }
    }
    assert!(
        player.finished(),
        "the converted replay should reach clean EOF: {:?}",
        player.error()
    );
    assert!(
        snapshots > 0,
        "the capped replay should still have gameplay"
    );
    assert!(
        snapshots <= options.max_ticks as usize,
        "expected at most {} playable snapshots, got {snapshots} (converter reported {})",
        options.max_ticks,
        stats.snapshots_emitted
    );
}
