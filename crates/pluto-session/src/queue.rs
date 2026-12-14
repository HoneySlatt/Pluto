//! The writer's queue: bounded, with places an intent reserves for its outcome
//! (docs/adr/0059-ownership-cancellation-and-limits.md, docs/adr/0076-the-session-logs-format.md).
//!
//! Its bound counts the requests waiting and the places reserved, together, and the bytes of the
//! blobs waiting. At the limit a producer waits for room. An outcome filling a reserved place
//! never waits, whatever its blobs weigh, so that a cancel never drops it.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::error::SessionError;
use crate::writer::Request;

/// The most requests waiting for the writer, outcomes' reserved places included. A batch takes at
/// most a line's worth of bytes (1 MiB), so a full queue holds a few batches of short entries.
pub const QUEUE_BOUND: usize = 1024;

/// The most bytes of blobs waiting for the writer, past which a producer waits; a single request
/// heavier than this alone is let in when no other blob waits.
pub const QUEUE_BLOB_BYTES: u64 = 64 << 20;

/// Why the queue takes nothing more.
#[derive(Clone, Debug)]
pub(crate) enum Closed {
    /// Its writer was closed or dropped.
    ByOwner,
    /// Its writer stopped at this failure.
    Stopped(Arc<SessionError>),
}

#[derive(Debug, Default)]
struct State {
    requests: VecDeque<Request>,
    /// Places reserved for outcomes not yet filled.
    reserved: usize,
    /// Bytes of the blobs of the requests waiting.
    blob_bytes: u64,
    closed: Option<Closed>,
}

/// The queue between the producers and the writer's thread.
#[derive(Debug, Default)]
pub(crate) struct Queue {
    state: Mutex<State>,
    /// Signalled when a request comes or the queue closes: the writer waits on it.
    ready: Condvar,
    /// Signalled when room is made or the queue closes: producers wait on it.
    room: Condvar,
}

impl Queue {
    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while the lock was held left plain data, still consistent: nothing in it is
        // changed across a call that may panic.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds `request`, waiting for room, and reserves a place for its outcome when `reserve` is
    /// set. Refused, the request given back, once the queue is closed.
    pub(crate) fn push(&self, request: Request, reserve: bool) -> Result<(), (Request, Closed)> {
        let places = 1 + usize::from(reserve);
        let blob_bytes = request.blob_bytes();
        let mut state = self.state();
        loop {
            if let Some(closed) = &state.closed {
                return Err((request, closed.clone()));
            }
            let places_free = state.requests.len() + state.reserved + places <= QUEUE_BOUND;
            let bytes_free =
                state.blob_bytes == 0 || state.blob_bytes + blob_bytes <= QUEUE_BLOB_BYTES;
            if places_free && bytes_free {
                break;
            }
            state = self
                .room
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.blob_bytes += blob_bytes;
        state.reserved += usize::from(reserve);
        state.requests.push_back(request);
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// Fills a reserved place with `request`, without waiting.
    pub(crate) fn fill(&self, request: Request) -> Result<(), (Request, Closed)> {
        let mut state = self.state();
        state.reserved = state.reserved.saturating_sub(1);
        if let Some(closed) = &state.closed {
            let closed = closed.clone();
            drop(state);
            self.room.notify_all();
            return Err((request, closed));
        }
        state.blob_bytes += request.blob_bytes();
        state.requests.push_back(request);
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// Gives back a reserved place that will never be filled.
    pub(crate) fn release(&self) {
        let mut state = self.state();
        state.reserved = state.reserved.saturating_sub(1);
        drop(state);
        self.room.notify_all();
    }

    /// The next request, waiting for one; `None` once the queue is closed and empty.
    pub(crate) fn pop_wait(&self) -> Option<Request> {
        let mut state = self.state();
        loop {
            if let Some(request) = state.requests.pop_front() {
                state.blob_bytes -= request.blob_bytes();
                drop(state);
                self.room.notify_all();
                return Some(request);
            }
            if state.closed.is_some() {
                return None;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The next request, if one waits.
    pub(crate) fn try_pop(&self) -> Option<Request> {
        let mut state = self.state();
        let request = state.requests.pop_front()?;
        state.blob_bytes -= request.blob_bytes();
        drop(state);
        self.room.notify_all();
        Some(request)
    }

    /// Why the queue takes nothing more, waiting until it does not: for an asker whose answer was
    /// dropped unsent, which only a thread that panicked does, and whose unwinding stops the queue.
    pub(crate) fn wait_closed(&self) -> Closed {
        let mut state = self.state();
        loop {
            if let Some(closed) = &state.closed {
                return closed.clone();
            }
            state = self
                .room
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Takes nothing more; the requests already waiting are still handed to the writer.
    pub(crate) fn close(&self) {
        let mut state = self.state();
        state.closed.get_or_insert(Closed::ByOwner);
        drop(state);
        self.ready.notify_all();
        self.room.notify_all();
    }

    /// Takes nothing more because the writer stopped at `cause`, and gives back every request
    /// still waiting, for the writer to answer with the failure.
    pub(crate) fn stop(&self, cause: Arc<SessionError>) -> Vec<Request> {
        let mut state = self.state();
        state.closed = Some(Closed::Stopped(cause));
        state.blob_bytes = 0;
        let waiting = state.requests.drain(..).collect();
        drop(state);
        self.ready.notify_all();
        self.room.notify_all();
        waiting
    }
}
