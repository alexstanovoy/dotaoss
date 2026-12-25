//! Recordings that no server writes: whatever numbers a `.dem` tells and however many things it
//! puts on a unit, the converter gives a clean error or a `.drp` that decodes, and never panics
//! (a release build checks its arithmetic too).

#![forbid(unsafe_code)]

mod parity_support;

use std::io::{Cursor, Read};

use dotaoss_dem_convert::{ConvertError, ConvertOptions, convert_reader};
use dotaoss_proto::{FrameReader, FullRecord, ReplayRecord, ServerMsg};
use dotaoss_replay::reader::UnpackedReplay;
use parity_support::*;

/// Converts a demo and reads every record of the replay back, as any reader of it has to.
fn converted(name: &str, dem: Vec<u8>) -> Result<Vec<FullRecord>, ConvertError> {
    let out =
        std::env::temp_dir().join(format!("dotaoss-hostile-{name}-{}.drp", std::process::id()));
    let options = ConvertOptions {
        trailer: false,
        ..ConvertOptions::default()
    };
    let result = convert_reader(Cursor::new(dem), &out, &options);
    let written = std::fs::read(&out);
    if written.is_ok() {
        std::fs::remove_file(&out).expect("remove the replay");
    }
    result?;
    let mut unpacked = Vec::new();
    UnpackedReplay::new(Cursor::new(written.expect("a replay")))
        .read_to_end(&mut unpacked)
        .expect("decompress");
    let mut reader = FrameReader::new();
    let mut snapshots = Vec::new();
    for chunk in unpacked.chunks(64 * 1024) {
        reader.push(chunk).expect("room for a chunk");
        while let Some(record) = reader.next_message().expect("a record that decodes") {
            if let ReplayRecord::Msg(ServerMsg::Spectate(record)) = record {
                snapshots.push(*record);
            }
        }
    }
    assert_eq!(reader.buffered_len(), 0, "no record is cut short");
    Ok(snapshots)
}

// -------------------------------------------------------------------------------------------------
// The header
// -------------------------------------------------------------------------------------------------

/// Where the first frame of a demo begins: past its magic and its two offsets.
const FIRST_FRAME: usize = 16;

fn two_heroes() -> SyntheticMatch {
    SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA)
}

#[test]
fn a_recording_that_names_no_build_is_refused() {
    let mut dem = two_heroes().build();
    let header = dem_file_header(HEADER_BUILD);
    assert_eq!(dem[FIRST_FRAME..][..header.len()], header);
    dem.drain(FIRST_FRAME..FIRST_FRAME + header.len());
    let refused = converted("no-header", dem);
    assert!(
        matches!(refused, Err(ConvertError::UnknownBuild { build: None })),
        "{refused:?}"
    );
}

#[test]
fn a_second_header_is_refused_before_the_match_and_in_the_middle_of_it() {
    let header = dem_file_header(HEADER_BUILD);
    let after_the_first = FIRST_FRAME + header.len();
    let whole = two_heroes().build();
    let stop = dem_frame(DEM_STOP, 7, &[]);
    assert!(whole.ends_with(&stop));
    // The same build and another, whose map has other trees.
    for build in [HEADER_BUILD, 10_982] {
        for at in [after_the_first, whole.len() - stop.len()] {
            let mut dem = whole.clone();
            dem.splice(at..at, dem_file_header(build));
            let refused = converted("two-headers", dem);
            assert!(
                matches!(refused, Err(ConvertError::RepeatedHeader)),
                "{build} at {at}: {refused:?}"
            );
        }
    }
}
