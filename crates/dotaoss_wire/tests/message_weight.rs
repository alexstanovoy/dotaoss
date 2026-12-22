//! An inbox counts a message as the memory it takes, whatever the message holds.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;

use dotaoss_proto::{ServerMsg, StashSlot, decode_payload};
use dotaoss_wire::message_weight;

/// Every type on the wire, which the tests of `dotaoss_proto` hold to the live ones.
const WIRE: &str = include_str!("../../dotaoss_proto/registry/wire.txt");

thread_local! {
    /// The bytes this thread has allocated, all told.
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

// SAFETY: forwards every call to the system allocator and only counts the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATED.set(ALLOCATED.get() + layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// What `message` holds outside itself: a copy allocates that and no spare room.
fn heap_bytes(message: &ServerMsg) -> usize {
    let before = ALLOCATED.get();
    let copy = message.clone();
    let after = ALLOCATED.get();
    drop(copy);
    after - before
}

/// Writes messages that leave nothing out: options hold a value and lists two.
struct Writer {
    /// The types of a struct's fields, or of a variant's under `Enum::Variant`.
    fields: HashMap<&'static str, Vec<&'static str>>,
    /// The variants of an enum by tag: the name, and `(Type)`, `{}` or nothing.
    variants: HashMap<&'static str, Vec<(&'static str, &'static str)>>,
    /// Which variant the enums inside a message are, counted round.
    choice: usize,
    payload: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        let mut fields: HashMap<_, Vec<_>> = HashMap::new();
        let mut variants: HashMap<_, Vec<_>> = HashMap::new();
        for line in WIRE.lines() {
            let mut words = line.splitn(4, ' ');
            match (words.next(), words.next(), words.next(), words.next()) {
                (Some("field"), Some(owner), _, Some(field)) => {
                    let (_, kind) = field.split_once(": ").expect("a field has a type");
                    fields.entry(owner).or_default().push(kind);
                }
                (Some("variant"), Some(owner), _, Some(variant)) => {
                    let end = variant.find([' ', '(']).unwrap_or(variant.len());
                    let (name, holds) = variant.split_at(end);
                    variants
                        .entry(owner)
                        .or_default()
                        .push((name, holds.trim()));
                }
                (Some("newtype"), Some(owner), ..) => {
                    let kind = line.splitn(3, ' ').last().expect("a newtype has a type");
                    fields.entry(owner).or_default().push(kind);
                }
                _ => {}
            }
        }
        Self {
            fields,
            variants,
            choice: 0,
            payload: Vec::new(),
        }
    }

    fn message(&mut self, tag: usize, choice: usize) -> ServerMsg {
        self.choice = choice;
        self.payload.clear();
        self.variant("ServerMsg", tag);
        decode_payload(&self.payload)
            .unwrap_or_else(|error| panic!("variant {tag}, choice {choice}: {error}"))
    }

    fn variant(&mut self, owner: &str, tag: usize) {
        self.payload
            .push(u8::try_from(tag).expect("a tag of one byte"));
        match self.variants[owner][tag] {
            (_, "") => {}
            (name, "{}") => self.all_fields(&format!("{owner}::{name}")),
            (_, holds) => self.value(holds),
        }
    }

    fn all_fields(&mut self, owner: &str) {
        for kind in self.fields.get(owner).cloned().unwrap_or_default() {
            self.value(kind);
        }
    }

    fn value(&mut self, kind: &'static str) {
        let within = |open: &str, close: &str| kind.strip_prefix(open)?.strip_suffix(close);
        if let Some(item) = within("Vec<", ">") {
            self.payload.push(2);
            self.value(item);
            self.value(item);
        } else if let Some(item) = within("Option<", ">") {
            self.payload.push(1);
            self.value(item);
        } else if let Some(list) = within("[", "]") {
            let (item, count) = list.rsplit_once("; ").expect("an array has a length");
            for _ in 0..count.parse().expect("a length is a number") {
                self.value(item);
            }
        } else if let Some(list) = within("(", ")") {
            // No list inside a tuple holds a comma of its own.
            for item in list.split(", ") {
                self.value(item);
            }
        } else if let Some(variants) = self.variants.get(kind) {
            self.variant(kind, self.choice % variants.len());
        } else {
            match kind {
                "bool" | "u8" | "u16" | "u32" | "u64" => self.payload.push(1),
                "i32" => self.payload.push(2), // one, in zigzag
                "String" => self.payload.extend([2, b'v', b'1']),
                "bytes" => self.payload.extend([2, 1, 1]),
                "StashSlot" => self.payload.push(StashSlot::FIRST.index()), // one is no stash slot
                _ => self.all_fields(kind),
            }
        }
    }
}

#[test]
fn a_message_weighs_exactly_what_it_takes_decoded() {
    let mut writer = Writer::new();
    let tags = writer.variants["ServerMsg"].len();
    let choices = writer.variants.values().map(Vec::len).max().unwrap();
    for tag in 0..tags {
        for choice in 0..choices {
            let message = writer.message(tag, choice);
            assert_eq!(
                message_weight(&message),
                size_of::<ServerMsg>() + heap_bytes(&message),
                "variant {tag}, choice {choice}"
            );
        }
    }
}
