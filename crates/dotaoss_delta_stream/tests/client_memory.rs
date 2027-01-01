//! What a server spends on a frame that a client made to cost it: nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use dotaoss_delta_stream::{ControlFrame, StreamError};

thread_local! {
    /// The bytes that this thread holds and the most that it ever held; the threads of the test harness count for themselves.
    static HELD: Cell<(isize, isize)> = const { Cell::new((0, 0)) };
}

struct Measuring;

#[global_allocator]
static ALLOCATOR: Measuring = Measuring;

fn count(bytes: isize) {
    let (held, peak) = HELD.get();
    let held = held + bytes;
    HELD.set((held, peak.max(held)));
}

// SAFETY: every call goes to `System` as it came; beside it only a counter of the thread changes.
unsafe impl GlobalAlloc for Measuring {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size as isize);
        let moved = unsafe { System.realloc(pointer, layout, size) };
        count(-(layout.size() as isize));
        moved
    }
}

/// The result of `work`, and how far it raised what the thread holds at most.
fn peak_of<T>(work: impl FnOnce() -> T) -> (T, isize) {
    let (before, _) = HELD.get();
    HELD.set((before, before));
    let result = work();
    (result, HELD.get().1 - before)
}

/// A Zstandard frame with a window of 128 MiB that repeats one byte, block after block.
fn bomb(blocks: u32) -> Vec<u8> {
    let mut bytes = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 17 << 3];
    for nth in 1..=blocks {
        let header = (128 * 1024) << 3 | 1 << 1 | u32::from(nth == blocks);
        bytes.extend_from_slice(&header.to_le_bytes()[..3]);
        bytes.push(0);
    }
    bytes
}

#[test]
fn a_client_frame_never_reaches_a_decompressor_and_takes_no_memory() {
    for tag in [5, 7] {
        let mut wire = vec![0x40 | tag];
        wire.extend(bomb(1_000));
        assert_eq!(wire.len(), 4_007);
        let (decoded, peak) = peak_of(|| ControlFrame::decode(&wire));
        assert_eq!(decoded, Err(StreamError::TooLarge("a control frame")));
        assert_eq!(peak, 0, "far under the 64 KiB that are allowed");
        // Cut to the size of a control frame it is no better.
        let (decoded, peak) = peak_of(|| ControlFrame::decode(&wire[..32]));
        assert_eq!((decoded, peak), (Err(StreamError::Reserved), 0));
    }
}

/// The same bomb from a server: its window is refused before it is taken.
#[cfg(feature = "log")]
#[test]
fn the_window_of_a_packed_frame_is_bounded_before_it_is_taken() {
    use dotaoss_delta_stream::{Frame, FrameLimits};

    for lead in [0x50 | 1, 0x40 | 2, 0x40 | 3, 0x40 | 4, 0x50 | 6, 0x40 | 8] {
        let mut wire = vec![lead];
        wire.extend(bomb(1_000));
        let limits = FrameLimits::default();
        let mut unpacked = Vec::new();
        let (refused, peak) = peak_of(|| Frame::decode(&wire, &limits, &mut unpacked).map(|_| ()));
        assert_eq!(refused, Err(StreamError::Unpacking));
        assert!(peak < 64 * 1024, "lead {lead:#x}: {peak} bytes");
    }
}
