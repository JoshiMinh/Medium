// Copyright © 2026 StackBase Inc. All rights reserved.

//! Reads a file ahead of the decoders on its own thread, so a slow disk does not stop playback.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use crate::input::{Input, Packet};

/// Enough when every stream has some packets: about three seconds of 4K video.
const ENOUGH_BYTES: usize = 16 << 20;
/// Never more than this, even if one stream still has none.
const MOST_BYTES: usize = 128 << 20;
/// Enough packets for every stream, whatever their size.
const ENOUGH_PACKETS: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seek {
    /// Goes up with every seek, so results of an earlier one can be recognised and dropped.
    pub generation: u64,
    /// Seconds from the start of the file.
    pub time: f64,
}

pub enum Message {
    Packet(Packet),
    /// The file has no more packets. Only a seek or a stop can follow.
    End,
    /// What follows starts at a keyframe at or before this time. Forget everything earlier.
    Seeked(Seek),
    Stopped,
}

struct Queue {
    stream: usize,
    messages: VecDeque<Message>,
}

#[derive(Default)]
struct State {
    queues: Vec<Queue>,
    bytes: usize,
    seek: Option<Seek>,
    ended: bool,
    stopped: bool,
}

impl State {
    fn is_full(&self) -> bool {
        let shortest = self.queues.iter().map(|q| q.messages.len()).min();
        let shortest = shortest.unwrap_or(0);
        self.bytes >= MOST_BYTES
            || shortest >= ENOUGH_PACKETS
            || (self.bytes >= ENOUGH_BYTES && shortest > 0)
    }

    fn tell_all(&mut self, message: impl Fn() -> Message) {
        for queue in &mut self.queues {
            queue.messages.push_back(message());
        }
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// Hands out packets. Decoder threads share it through an `Arc`.
pub struct Reader {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Reader {
    /// Starts reading these streams.
    pub fn start(mut input: Input, streams: &[usize]) -> Self {
        input.select(streams);
        let shared = Arc::new(Shared::default());
        let queue = |stream: &usize| Queue {
            stream: *stream,
            messages: VecDeque::new(),
        };
        shared.state.lock().unwrap().queues = streams.iter().map(queue).collect();
        let thread = std::thread::Builder::new()
            .name("reader".into())
            .spawn({
                let shared = shared.clone();
                move || read(input, &shared)
            })
            .expect("start a thread");
        Self {
            shared,
            thread: Mutex::new(Some(thread)),
        }
    }

    /// Waits for the next message of a stream.
    pub fn take(&self, stream: usize) -> Message {
        let mut state = self.shared.state.lock().unwrap();
        loop {
            if state.stopped {
                return Message::Stopped;
            }
            let queue = state.queues.iter_mut().find(|q| q.stream == stream);
            let queue = queue.expect("the stream was given to start");
            if let Some(message) = queue.messages.pop_front() {
                if let Message::Packet(packet) = &message {
                    state.bytes -= packet.bytes();
                }
                self.shared.changed.notify_all();
                return message;
            }
            state = self.shared.changed.wait(state).unwrap();
        }
    }

    /// Continues from another place. Packets that were read before are dropped at once.
    pub fn seek(&self, seek: Seek) {
        let mut state = self.shared.state.lock().unwrap();
        state.seek = Some(seek);
        state.bytes = 0;
        for queue in &mut state.queues {
            queue.messages.clear();
        }
        self.shared.changed.notify_all();
    }

    /// Ends the reading thread and every wait in `take`.
    pub fn stop(&self) {
        self.shared.state.lock().unwrap().stopped = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.lock().unwrap().take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read(mut input: Input, shared: &Shared) {
    let mut state = shared.state.lock().unwrap();
    loop {
        if state.stopped {
            return;
        }
        if let Some(seek) = state.seek.take() {
            drop(state);
            // If the file can't seek, playback goes on from where it is.
            let _ = input.seek(seek.time);
            state = shared.state.lock().unwrap();
            if state.seek.is_none() {
                state.ended = false;
                state.tell_all(|| Message::Seeked(seek));
                shared.changed.notify_all();
            }
            continue;
        }
        if state.ended || state.is_full() {
            state = shared.changed.wait(state).unwrap();
            continue;
        }
        drop(state);
        let packet = input.read();
        state = shared.state.lock().unwrap();
        if state.seek.is_some() {
            continue; // From before the seek.
        }
        match packet {
            Ok(Some(packet)) => {
                state.bytes += packet.bytes();
                let stream = packet.stream();
                if let Some(queue) = state.queues.iter_mut().find(|q| q.stream == stream) {
                    queue.messages.push_back(Message::Packet(packet));
                }
            }
            // A file that breaks off plays up to that point.
            Ok(None) | Err(_) => {
                state.ended = true;
                state.tell_all(|| Message::End);
            }
        }
        shared.changed.notify_all();
    }
}
