//! What a reader makes of a log that is damaged, was cut short, or was made up.

use crate::log::{open, read, record, told, writer};
use crate::tools::Random;
use dotaoss_delta_stream::LogConfig;

/// Flips each bit of the chunks of a log: what is told then is the same as before, or ends in an error.
fn no_flipped_bit_is_silent(whole: &[u8]) {
    let mut reader = open(whole).expect("a good log");
    let chunks = reader.chunks().to_vec();
    let (truth, end) = read(&mut reader);
    assert_eq!(end, Ok(()));
    let truth = told(&truth);
    for chunk in chunks {
        let start = chunk.offset as usize;
        for at in start..start + chunk.bytes as usize {
            for bit in 0..8 {
                let mut bytes = whole.to_vec();
                bytes[at] ^= 1 << bit;
                let (events, end) = read(&mut open(&bytes).expect("the index is good"));
                if end.is_ok() {
                    assert_eq!(told(&events), truth, "bit {bit} of byte {at}");
                }
            }
        }
    }
}

/// Before a match there is no state, and a log may end there.
#[test]
fn a_flipped_bit_among_sidebands_alone_is_an_error() {
    let mut random = Random(3);
    let mut aside = writer(LogConfig::default());
    for tick in 0..20 {
        record(aside.sideband(tick, 1, &random.bytes(20)));
    }
    no_flipped_bit_is_silent(&aside.finish(None).expect("it ends").output);
}
