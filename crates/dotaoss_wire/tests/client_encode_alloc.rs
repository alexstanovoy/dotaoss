//! A client that keeps one buffer sends its messages without allocating.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use dotaoss_proto::{
    Audience, Body, CameraTarget, ClientMsg, Codec, EntityId, Fixed, LEN_PREFIX, Line,
    MAX_CLIENT_PAYLOAD_LEN, NavTarget, Order, QueueMode, Role, Tick, Vec2, encode_frame_to_vec,
};
use dotaoss_wire::client::{encode, encode_into};

thread_local! {
    /// How often this thread has allocated: the threads of the test harness do so, too.
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

// SAFETY: delegates directly to `System` and only increments a counter of the thread.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn move_order(seq: u32) -> ClientMsg {
    ClientMsg::Order {
        seq,
        unit: Some(EntityId::new(7, 3)),
        order: Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(9_216, -40)),
        },
        seen: Some(Tick::new(seq)),
        queue: QueueMode::Now,
        layout: None,
    }
}

fn messages() -> Vec<ClientMsg> {
    vec![
        ClientMsg::Hello {
            role: Role::Bot,
            name: "a name of some length".to_owned(),
            key: None,
            agent: Some("1.0".to_owned()),
        },
        ClientMsg::Compress(Codec::Deflate),
        move_order(1),
        ClientMsg::Ack { tick: Tick::new(9) },
        ClientMsg::Say(Line {
            to: Audience::Team,
            body: Body::Text("push the middle".to_owned()),
        }),
        ClientMsg::Camera(CameraTarget {
            position: Vec2::from_ints(9_216, 9_216),
            height: Fixed::from_int(128),
            distance: Fixed::from_int(1_200),
        }),
        ClientMsg::Probe { id: 4 },
        ClientMsg::ViewAs { seat: None },
        ClientMsg::Pong,
    ]
}

#[test]
fn a_frame_in_a_used_buffer_is_the_frame_of_the_protocol() {
    let mut frame = vec![0xAA; 300];
    for message in messages() {
        encode_into(&message, &mut frame).unwrap();
        assert_eq!(frame, encode_frame_to_vec(&message).unwrap(), "{message:?}");
        assert_eq!(frame, encode(&message).unwrap(), "{message:?}");
    }
}

#[test]
fn a_buffer_that_held_every_message_once_takes_them_all_again_without_allocating() {
    let messages = messages();
    let mut frame = Vec::new();
    for message in &messages {
        encode_into(message, &mut frame).unwrap();
    }
    let before = ALLOCATIONS.get();
    for _ in 0..100 {
        for message in &messages {
            encode_into(message, &mut frame).unwrap();
        }
    }
    assert_eq!(ALLOCATIONS.get() - before, 0);
}

#[test]
fn a_message_over_the_limit_is_refused_and_leaves_no_frame() {
    let hello = |len: usize| ClientMsg::Hello {
        role: Role::Bot,
        name: "n".repeat(len),
        key: None,
        agent: None,
    };
    let mut frame = Vec::new();
    encode_into(&hello(0), &mut frame).unwrap();
    // The length of a name this long takes two bytes, and of an empty one a single byte.
    let around = frame.len() - LEN_PREFIX + 1;
    let longest = MAX_CLIENT_PAYLOAD_LEN - around;
    encode_into(&hello(longest), &mut frame).unwrap();
    assert_eq!(frame.len(), LEN_PREFIX + MAX_CLIENT_PAYLOAD_LEN);
    let error = encode_into(&hello(longest + 1), &mut frame).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        format!(
            "client message of {} bytes is over the limit",
            MAX_CLIENT_PAYLOAD_LEN + 1
        )
    );
    assert_eq!(frame, []);
}

/// The whole way of an order out of a client: the link, the encoder and the socket.
#[cfg(feature = "native")]
#[test]
fn a_tcp_link_sends_orders_without_allocating() {
    use dotaoss_wire::{ClientConfig, Endpoint, Link, Transport};
    use std::io::Read;

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let config = ClientConfig { build_id: [5; 32] };
    let guard = dotaoss_dev_features::hang_guard();
    let mut link = Link::open(Endpoint::parse(&address).unwrap(), guard, config).unwrap();
    let (mut server, _) = listener.accept().unwrap();
    link.send(&move_order(u32::MAX)).unwrap();
    let before = ALLOCATIONS.get();
    for seq in 1..=100 {
        link.send(&move_order(seq)).unwrap();
    }
    assert_eq!(ALLOCATIONS.get() - before, 0);

    let mut expected = encode(&move_order(u32::MAX)).unwrap();
    expected.extend((1..=100).flat_map(|seq| encode(&move_order(seq)).unwrap()));
    drop(link);
    let mut received = Vec::new();
    server.read_to_end(&mut received).unwrap();
    assert!(
        received.ends_with(&expected),
        "the server got every order, in order"
    );
}
