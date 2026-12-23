//! Calls to the core, off the engine's thread.
//!
//! Servo hands every `hubio://` request to its own thread, the one that
//! draws. Waiting for the core there froze the whole interface for as long
//! as the core took (a search, a cloud test, a store refresh). Here the
//! request is kept aside, a worker asks the core, and the engine's thread
//! gives the answer back to the page when it comes.
//!
//! Ordinary calls keep their order (one worker, one queue); the slow ones
//! ([`Lane::Alone`]) each get a thread and a connection of their own, and
//! the user's files (pictures) have their own queue.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use servo::WebResourceLoad;

use crate::bridge::{Bridge, BridgeResponse, Lane};

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Job {
    id: u64,
    bridge: Arc<Bridge>,
    url: String,
}

pub struct Deferred {
    queue: Sender<Job>,
    files: Sender<Job>,
    answers: Sender<(u64, BridgeResponse)>,
    ready: Receiver<(u64, BridgeResponse)>,
    loads: RefCell<HashMap<u64, WebResourceLoad>>,
    next: Cell<u64>,
    wake: Wake,
}

impl Deferred {
    /// `wake` makes the engine's thread call [`Self::deliver`] soon.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Wake = Arc::new(wake);
        let (answers, ready) = channel();
        let worker = |name: &str| {
            let (queue, jobs) = channel::<Job>();
            let (answers, wake) = (answers.clone(), Arc::clone(&wake));
            std::thread::Builder::new()
                .name(name.into())
                .spawn(move || {
                    for job in jobs {
                        run(job, &answers, &wake);
                    }
                })
                .expect("a thread for the calls to the core");
            queue
        };
        let queue = worker("hubio-core-calls");
        let files = worker("hubio-files");
        Self {
            queue,
            files,
            answers,
            ready,
            loads: RefCell::default(),
            next: Cell::new(0),
            wake,
        }
    }

    pub fn start(&self, lane: Lane, bridge: Arc<Bridge>, load: WebResourceLoad) {
        let id = self.next.get();
        self.next.set(id + 1);
        let url = load.request().url.as_str().to_owned();
        self.loads.borrow_mut().insert(id, load);
        let job = Job { id, bridge, url };
        match lane {
            Lane::Queue => {
                let _ = self.queue.send(job);
            }
            Lane::Files => {
                let _ = self.files.send(job);
            }
            Lane::Alone => {
                let (answers, wake) = (self.answers.clone(), Arc::clone(&self.wake));
                std::thread::spawn(move || run(job, &answers, &wake));
            }
        }
    }

    /// The answers that came since the last call, with their requests.
    pub fn deliver(&self, mut answer: impl FnMut(WebResourceLoad, BridgeResponse)) {
        while let Ok((id, response)) = self.ready.try_recv() {
            let load = self.loads.borrow_mut().remove(&id);
            if let Some(load) = load {
                answer(load, response);
            }
        }
    }
}

fn run(job: Job, answers: &Sender<(u64, BridgeResponse)>, wake: &Wake) {
    // A bug in one call must not leave the page, and all the calls after
    // it, waiting forever.
    let response = std::panic::catch_unwind(AssertUnwindSafe(|| job.bridge.handle(&job.url)))
        .unwrap_or_else(|_| BridgeResponse::failed("the shell failed to answer this call"));
    if answers.send((job.id, response)).is_ok() {
        wake();
    }
}
