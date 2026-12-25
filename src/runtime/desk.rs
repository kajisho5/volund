//! A desk between the audio thread and a worker behind it. Only one of the two may touch it at a time, and `turn` says who.
//! The audio thread never waits: it looks whose turn it is, and goes on if it is not its own.
//! What the product no longer needs goes back over the desk too, so the audio thread frees no memory

use crate::runtime::atom::{AtomicBool, AtomicU8};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::instance::{lock, shielded};
use std::cell::UnsafeCell;
use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

/// What is in `Desk::turn`
const OURS: u8 = 0; // the audio thread may touch the papers
const THEIRS: u8 = 1; // the worker may

/// What the worker does after looking at the desk
#[derive(Debug, PartialEq)]
pub(crate) enum Next {
    Look,  // looks again. Two calls that come close together wake it only once, so it never rests right after work
    Rest,  // rests until it is called
    Leave, // goes home
}

/// What lies on the desk
struct Papers<In, Out> {
    question: Option<In>,
    answer: Option<Box<Out>>,
    spent: Option<Box<Out>>, // for the worker to throw away
    failed: bool,            // the worker panicked. There will be no answer
}

struct Desk<In, Out> {
    turn: AtomicU8,
    papers: UnsafeCell<Papers<In, Out>>,
    closing: AtomicBool,
    bell: Option<(Mutex<()>, Condvar)>, // rung when an answer is there. Only when the asking side may wait
}

// SAFETY: only the side whose turn it is touches the papers, and handing over the turn makes what it wrote visible to the other
unsafe impl<In: Send, Out: Send> Sync for Desk<In, Out> {}

/// The asking side. When it goes away, the worker finishes the answer it is working on and ends
pub(crate) struct Worker<In, Out> {
    desk: Arc<Desk<In, Out>>,
    thread: Option<JoinHandle<()>>,
}

impl<In: Send + 'static, Out: Send + 'static> Worker<In, Out> {
    /// With `patient`, [`Worker::wait`] can be used. An error if the thread cannot be made
    pub(crate) fn hire(patient: bool, mut work: impl FnMut(In) -> Out + Send + 'static) -> io::Result<Self> {
        let papers = Papers { question: None, answer: None, spent: None, failed: false };
        let bell = patient.then(|| (Mutex::new(()), Condvar::new()));
        let desk = Arc::new(Desk { turn: AtomicU8::new(OURS), papers: UnsafeCell::new(papers), closing: AtomicBool::new(false), bell });
        let thread = std::thread::Builder::new().name("volund job".into()).spawn({
            let desk = Arc::clone(&desk);
            move || {
                let _quick = NoDenormals::new(); // the same rules for numbers as on the audio thread
                loop {
                    match desk.serve(&mut work) {
                        Next::Look => {}
                        Next::Rest => std::thread::park(),
                        Next::Leave => break,
                    }
                }
            }
        })?;
        Ok(Worker { desk, thread: Some(thread) })
    }
}

impl<In, Out> Desk<In, Out> {
    /// The papers, if it is the turn of `side`
    #[allow(clippy::mut_from_ref)] // one side at a time, as `turn` says
    fn papers(&self, side: u8) -> Option<&mut Papers<In, Out>> {
        // SAFETY: it is the turn of `side`, and the other side does not touch the papers until pass() hands over the turn.
        // Each side is one thread, and uses the papers only until its own pass()
        (self.turn.load(Ordering::Acquire) == side).then(|| unsafe { &mut *self.papers.get() })
    }
    /// Hands the desk over to `side`
    fn pass(&self, side: u8) {
        self.turn.store(side, Ordering::Release);
    }

    /// The worker looks at the desk once
    fn serve(&self, work: &mut impl FnMut(In) -> Out) -> Next {
        if self.closing.load(Ordering::Acquire) {
            return Next::Leave; // nobody waits for the answer any more
        }
        let Some(papers) = self.papers(THEIRS) else { return Next::Rest };
        papers.spent = None;
        if let Some(question) = papers.question.take() {
            match shielded(|| work(question)) {
                Ok(answer) => papers.answer = Some(Box::new(answer)),
                Err(_) => papers.failed = true,
            }
        }
        self.pass(OURS);
        if let Some((wait, bell)) = &self.bell {
            drop(lock(wait)); // whoever saw that it was not done yet is waiting for the bell by now
            bell.notify_all();
        }
        Next::Look
    }
}

impl<In, Out> Worker<In, Out> {
    /// Whether the worker has put the desk back. Never waits
    #[inline]
    pub(crate) fn is_done(&self) -> bool {
        self.desk.papers(OURS).is_some()
    }
    /// Waits until the worker has put the desk back. Only for a worker hired as `patient`
    pub(crate) fn wait(&self) {
        let Some((wait, bell)) = &self.desk.bell else { return };
        let mut waiting = lock(wait);
        while !self.is_done() {
            waiting = bell.wait(waiting).unwrap_or_else(PoisonError::into_inner);
        }
    }
    /// Hands over a question, and an old answer to throw away. False, with nothing taken, while the worker has the desk
    pub(crate) fn give(&mut self, question: &mut Option<In>, spent: &mut Option<Box<Out>>) -> bool {
        let Some(papers) = self.desk.papers(OURS) else { return false };
        (papers.question, papers.spent) = (question.take(), spent.take());
        self.desk.pass(THEIRS);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
        true
    }
    /// The answer to the last question. None if the worker still has the desk, or there was no question
    pub(crate) fn take(&mut self) -> Option<Box<Out>> {
        let papers = self.desk.papers(OURS)?;
        assert!(!papers.failed, "the background work of a Job panicked");
        papers.answer.take()
    }
}

impl<In, Out> Drop for Worker<In, Out> {
    fn drop(&mut self) {
        self.desk.closing.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join(); // the work itself never lets a panic out
        }
    }
}

#[cfg(test)]
impl<In, Out> Worker<In, Out> {
    /// Tells the place of the turn, for the steps (src/tests/order.rs)
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.desk.turn.place()]
    }
    /// Without a thread: the test does the work itself with `serve`
    pub(crate) fn alone() -> Self {
        let papers = Papers { question: None, answer: None, spent: None, failed: false };
        Worker { desk: Arc::new(Desk { turn: AtomicU8::new(OURS), papers: UnsafeCell::new(papers), closing: AtomicBool::new(false), bell: None }), thread: None }
    }
    pub(crate) fn serve(&self, mut work: impl FnMut(In) -> Out) -> Next {
        self.desk.serve(&mut work)
    }
    pub(crate) fn close(&self) {
        self.desk.closing.store(true, Ordering::Release);
    }
}
