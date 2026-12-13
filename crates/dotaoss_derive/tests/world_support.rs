//! A world can expose the derive contract independently of its module layout.

mod support {
    #[derive(Default)]
    pub struct Fnv(pub Vec<u8>);
    impl Fnv {
        pub fn u8(&mut self, byte: u8) {
            self.0.push(byte);
        }
    }
    pub trait StateHash {
        fn state_hash(&self, sink: &mut Fnv);
    }
    pub trait Specimen {
        fn low() -> Self;
        fn high() -> Self;
    }
    impl StateHash for u8 {
        fn state_hash(&self, sink: &mut Fnv) {
            sink.u8(*self);
        }
    }
    impl Specimen for u8 {
        fn low() -> Self {
            0
        }
        fn high() -> Self {
            255
        }
    }
}

#[derive(dotaoss_derive::StateHash, dotaoss_derive::Specimen)]
#[world_support(crate::support)]
struct Snapshot<T>(T, #[state_hash(ext = 2)] u8);

#[test]
fn world_support_drives_generic_fields_and_extension_bytes() {
    use support::{Specimen, StateHash};
    let mut sink = support::Fnv::default();
    Snapshot::<u8>::low().state_hash(&mut sink);
    assert_eq!(sink.0, [0]);
    Snapshot::<u8>::high().state_hash(&mut sink);
    assert_eq!(sink.0, [0, 255, 2, 255]);
}
