//! Heavy computing behind the audio (docs/spec.md 6.6)

use crate::effect::{Block, Context, GRID, Setup};
use crate::runtime::desk::Worker;

/// Seconds from a question to its answer, and seconds of the change from the old answer to the new one
pub(crate) const TURN: f64 = 0.02;

/// Heavy computing that would not fit into the audio thread, such as designing a long filter. `In` is the question (the knob values it depends on),
/// and `Out` the answer, of any size.
///
/// The audio keeps running with the answer it has. The next one arrives 20 milliseconds after the question, or later if the computing takes longer.
/// In a bounce it always arrives after 20 milliseconds, however long the computing takes, so the result is the same every time.
///
/// ```ignore
/// fn prepare(&mut self, p: &Params, s: &Setup) {
///     self.kernel.start(s, Shape::of(p), |shape| shape.design()); // the first answer is there at once
/// }
/// fn control(&mut self, p: &Params, cx: &Context) {
///     self.kernel.ask(cx, Shape::of(p)); // every time. The same question again costs nothing
/// }
/// fn process(&mut self, _: &Params, b: &mut Block) {
///     let (new, old, mix) = (self.kernel.now(), self.kernel.before(), self.kernel.mix(b));
///     // y[i] = old + (new - old) * mix.at(i)
/// }
/// ```
pub struct Job<In, Out> {
    worker: Option<Worker<In, Out>>,
    now: Option<Box<Out>>,
    before: Option<Box<Out>>, // until the change to `now` is over
    spent: Option<Box<Out>>,  // waits for the desk, to be thrown away by the worker
    asked: Option<In>,        // the last question handed over. `now` is its answer once `busy` is false
    busy: bool,               // the worker has a question
    turn: u32,                // the length of a turn, in grid cells
    since: u32,               // cells since the question was handed over
    faded: u32,               // cells since the last answer arrived. From `turn` on, the change is over
    patient: bool,            // waits for the answer when it is due
}

/// How far the change from the old answer to the new one has come
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mix {
    start: f32,
    step: f32,
    offset: usize,
}

impl Mix {
    /// From 0 (the old answer) to 1 (the new one) at sample `i` of the block
    #[inline]
    pub fn at(self, i: usize) -> f32 {
        self.start + self.step * (self.offset + i) as f32
    }
}

impl<In, Out> Default for Job<In, Out> {
    /// Does nothing until [`Job::start`]
    fn default() -> Self {
        Job { worker: None, now: None, before: None, spent: None, asked: None, busy: false, turn: 1, since: 0, faded: 1, patient: false }
    }
}

impl<In: Copy + PartialEq + Send + 'static, Out: Send + 'static> Job<In, Out> {
    /// Call it in `prepare`. Computes the answer to `first` right there, and makes a thread for the ones that follow.
    /// `work` must give the same answer to the same question. It may keep buffers of its own, and allocate memory
    pub fn start(&mut self, s: &Setup, first: In, mut work: impl FnMut(In) -> Out + Send + 'static) {
        *self = Job::default(); // the thread of the last time ends here
        s.background.set(true);
        self.now = Some(Box::new(work(first)));
        self.asked = Some(first);
        self.turn = (s.rate * TURN / GRID as f64).round().max(1.0) as u32;
        self.faded = self.turn;
        self.patient = s.patient;
        self.worker = Some(Worker::hire(s.patient, work).expect("could not make a thread for a Job"));
    }

    /// Call it once in every `control`, with what is wanted now. Computes only when the question has changed.
    /// If it changes again before the answer is there, the latest question is the one that is handed over next.
    /// True when a new answer has just arrived
    pub fn ask(&mut self, cx: &Context, question: In) -> bool {
        self.ask_unless(cx, question, false)
    }
    /// While `held`, the old answer stays and no new one arrives
    pub(crate) fn ask_unless(&mut self, cx: &Context, question: In, held: bool) -> bool {
        // while the sound is being forgotten, there is nothing to change slowly
        if cx.deaf.get() {
            self.faded = self.turn;
            if self.patient {
                return self.settle(question);
            }
        } else {
            self.since = self.since.saturating_add(1);
            self.faded = self.turn.min(self.faded + 1);
        }
        let worker = self.worker.as_mut().expect(EARLY);
        if self.faded == self.turn && self.spent.is_none() && !held {
            self.spent = self.before.take();
        }
        let mut arrived = false;
        if self.busy && self.since >= self.turn && self.before.is_none() {
            if self.patient {
                worker.wait();
            }
            if let Some(answer) = worker.take() {
                self.before = self.now.replace(answer);
                (self.busy, self.faded, arrived) = (false, 0, true);
            }
        }
        if !self.busy && self.asked != Some(question) {
            if self.patient {
                worker.wait(); // it may be throwing away an old answer
            }
            if worker.give(&mut Some(question), &mut self.spent) {
                (self.asked, self.busy, self.since) = (Some(question), true, 0);
            }
        } else if !self.busy && self.spent.is_some() {
            worker.give(&mut None, &mut self.spent);
        }
        arrived
    }

    /// Goes straight to the answer to this question, as if it had been the first one. Waits, so only when `patient`
    fn settle(&mut self, question: In) -> bool {
        let worker = self.worker.as_mut().expect(EARLY);
        let throw = |worker: &mut Worker<In, Out>, old: &mut Option<Box<Out>>| {
            if old.is_some() {
                worker.wait();
                worker.give(&mut None, old);
            }
        };
        let mut arrived = false;
        loop {
            worker.wait();
            if let Some(answer) = worker.take() {
                throw(worker, &mut self.now.replace(answer));
                arrived = true;
            }
            if self.asked == Some(question) {
                break;
            }
            worker.wait();
            worker.give(&mut Some(question), &mut None);
            self.asked = Some(question);
        }
        throw(worker, &mut self.before);
        throw(worker, &mut self.spent);
        self.busy = false;
        arrived
    }
}

const EARLY: &str = "a Job was used before start(). Call start() in prepare()";

impl<In, Out> Job<In, Out> {
    /// The answer to use now
    #[inline]
    #[track_caller]
    pub fn now(&self) -> &Out {
        self.now.as_deref().expect(EARLY)
    }
    /// The answer before that one, while the change to the new one is still going on
    #[inline]
    pub fn before(&self) -> Option<&Out> {
        self.before.as_deref()
    }
    /// How far the change has come in this block. Always 1 while [`Job::before`] is `None`
    #[inline]
    pub fn mix(&self, b: &Block) -> Mix {
        if self.before.is_none() || self.faded >= self.turn {
            return Mix { start: 1.0, step: 0.0, offset: 0 };
        }
        let turn = self.turn as f32;
        Mix { start: self.faded as f32 / turn, step: 1.0 / (turn * GRID as f32), offset: b.offset() }
    }
}
