// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! Reads a file ahead of the decoders on its own thread, so a slow disk does not stop playback.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use crate::audio::AudioDecoder;
use crate::input::{Input, Packet};

/// Enough when every stream has some packets: about three seconds of 4K video.
const ENOUGH_BYTES: usize = 16 << 20;
/// Never more than this, even if one stream still has none.
const MOST_BYTES: usize = 128 << 20;
/// Enough packets for every stream, whatever their size.
const ENOUGH_PACKETS: usize = 100;
/// How long packets of the other sound tracks stay after the used one is past them, in seconds. More
/// than all sound that is decoded but not yet heard.
const KEPT_BEHIND: f64 = 3.0;
/// How far before the wanted time a new sound track starts, because some decoders need a moment.
const RUN_UP: f64 = 0.3;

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
    /// Another sound track replaces this one. Its packets follow under the index of its stream.
    Switched {
        decoder: Box<AudioDecoder>,
        /// What the caller of `switch` gave.
        number: u64,
    },
    Stopped,
}

struct Queue {
    stream: usize,
    /// Not taken by anyone: a sound track that waits to be chosen.
    rests: bool,
    /// With the time of each packet, if it is known.
    messages: VecDeque<(Message, Option<f64>)>,
}

impl Queue {
    /// Drops packets from before a time.
    fn forget_before(&mut self, time: f64) -> usize {
        let is_early = |(message, at): &mut (Message, Option<f64>)| {
            matches!(message, Message::Packet(_)) && at.is_none_or(|at| at < time)
        };
        let mut bytes = 0;
        while let Some((message, _)) = self.messages.pop_front_if(is_early) {
            bytes += size(&message);
        }
        bytes
    }

    /// Drops everything up to and including the message of a seek.
    fn forget_seek(&mut self, seek: Seek) -> usize {
        let is_it =
            |(message, _): &(Message, _)| matches!(message, Message::Seeked(s) if *s == seek);
        let count = self.messages.iter().position(is_it).map_or(0, |at| at + 1);
        self.messages.drain(..count).map(|(m, _)| size(&m)).sum()
    }
}

fn size(message: &Message) -> usize {
    match message {
        Message::Packet(packet) => packet.bytes(),
        _ => 0,
    }
}

#[derive(Default)]
struct State {
    queues: Vec<Queue>,
    /// The sound track in use.
    sound: Option<usize>,
    bytes: usize,
    seek: Option<Seek>,
    ended: bool,
    stopped: bool,
}

impl State {
    fn is_full(&self) -> bool {
        let used = self.queues.iter().filter(|q| !q.rests);
        let shortest = used.map(|q| q.messages.len()).min();
        let shortest = shortest.unwrap_or(0);
        self.bytes >= MOST_BYTES
            || shortest >= ENOUGH_PACKETS
            || (self.bytes >= ENOUGH_BYTES && shortest > 0)
    }

    fn tell_all(&mut self, message: impl Fn() -> Message) {
        for queue in &mut self.queues {
            queue.messages.push_back((message(), None));
        }
    }

    fn queue(&mut self, stream: usize) -> &mut Queue {
        let queue = self.queues.iter_mut().find(|q| q.stream == stream);
        queue.expect("the stream was given to start")
    }

    /// Playback got this far, so the others need no more than what is around it.
    fn follow(&mut self, message: &Message, time: Option<f64>) {
        for queue in self.queues.iter_mut().filter(|q| q.rests) {
            self.bytes -= match (message, time) {
                (Message::Seeked(seek), _) => queue.forget_seek(*seek),
                (Message::Packet(_), Some(time)) => queue.forget_before(time - KEPT_BEHIND),
                _ => 0,
            };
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
    /// Starts reading a video, a sound track, and other sound tracks that `switch` may use later.
    pub fn start(
        mut input: Input,
        video: Option<usize>,
        sound: Option<usize>,
        others: &[usize],
    ) -> Self {
        let used = video.into_iter().chain(sound).map(|stream| (stream, false));
        let others = others.iter().map(|stream| (*stream, true));
        let queue = |(stream, rests)| Queue {
            stream,
            rests,
            messages: VecDeque::new(),
        };
        let queues: Vec<Queue> = used.chain(others).map(queue).collect();
        input.select(&queues.iter().map(|q| q.stream).collect::<Vec<_>>());
        let shared = Arc::new(Shared::default());
        *shared.state.lock().unwrap() = State {
            queues,
            sound,
            ..State::default()
        };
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
            if let Some((message, time)) = state.queue(stream).messages.pop_front() {
                state.bytes -= size(&message);
                // Only the sound thread can tell that it is past a seek.
                if state.sound == Some(stream) || time.is_some() {
                    state.follow(&message, time);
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
            let is_switch = |(m, _): &(Message, _)| matches!(m, Message::Switched { .. });
            queue.messages.retain(is_switch);
        }
        self.shared.changed.notify_all();
    }

    /// Changes the sound track without a seek. `time` is what can be heard now. Whoever takes the
    /// old track gets `Message::Switched` next.
    pub fn switch(&self, decoder: AudioDecoder, number: u64, time: f64) {
        let mut state = self.shared.state.lock().unwrap();
        let new = decoder.stream();
        let Some(old) = state.sound.replace(new) else {
            return;
        };
        let message = Message::Switched {
            decoder: Box::new(decoder),
            number,
        };
        let queue = state.queue(old);
        queue.rests = true;
        queue.messages.push_front((message, None));
        let queue = state.queue(new);
        queue.rests = false;
        let forgotten = queue.forget_before(time - RUN_UP);
        state.bytes -= forgotten;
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
                let (stream, time) = (packet.stream(), input.time(&packet));
                let message = (Message::Packet(packet), time);
                state.queue(stream).messages.push_back(message);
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
