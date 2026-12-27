//! Only one question runs at a time, on the same thread for services and command jobs.

use std::thread::sleep;
use std::time::{Duration, Instant};

use sumi_ai::{Conversation, Error, Listing, Model, Models, PersonalSkill, Piece, Stop, To};

use crate::Ticket;
use sumi_proto::web::Ask;
use workrun::wire::Said;

pub(crate) type Launcher = fn(String, &[u8], &Stop) -> Option<(Said, Vec<u8>)>;

/// Only the sealed assistant is given this handle. Host tests supply synthetic replies.
#[cfg(target_os = "sumi")]
fn launcher() -> Option<Launcher> {
    fn run(line: String, rows: &[u8], stop: &Stop) -> Option<(Said, Vec<u8>)> {
        workrun::client::execute(line, rows, || stop.stopped()).ok()
    }
    workrun::client::available().then_some(run)
}

#[cfg(not(target_os = "sumi"))]
fn launcher() -> Option<Launcher> {
    None
}

/// Between two requests of one question the service can still be busy with the first one. So often it is
/// asked again, each time after a [`WAIT`]. That is two seconds.
const TRIES: u32 = 20;
const WAIT: Duration = Duration::from_millis(100);

/// Something for the model service. Only one runs at a time, as an app has one thread for this.
pub struct Job {
    pub(crate) ticket: Ticket,
    pub(crate) work: Work,
}

pub(crate) enum Work {
    ListModels,
    AppSkills {
        generation: u64,
        window: u64,
        name: Option<String>,
        stop: Stop,
    },
    Commands {
        line: String,
        rows: Vec<u8>,
        stop: Stop,
    },
    Web {
        what: Ask,
        stop: Stop,
    },
    Ask {
        to: Model,
        conversation: Conversation,
        /// The exact approvals in force when this request was assembled.
        personal: Vec<PersonalSkill>,
        stop: Stop,
        /// It is not the first request of its question.
        goes_on: bool,
    },
}

/// What came of a [`Job`], for [`Window::heard`](crate::Window::heard). It has no `Debug`, since it
/// can have words of an answer.
pub struct Heard(pub(crate) What);

pub(crate) enum What {
    Models(sumi_ai::Result<Listing>, bool, bool),
    AppSkills(Vec<sumi_ai::AppSkill>),
    Commands(Option<(Said, Vec<u8>)>),
    Web(sumi_ai::Result<sumi_ai::WebText>),
    /// An approved file changed or could no longer be checked. Nothing was sent.
    Expired(String),
    /// The service has taken a later request of a question.
    Taken,
    Piece(sumi_ai::Result<Piece>),
}

impl Job {
    /// Which act this is for.
    #[must_use]
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    /// Does it, in the thread that calls this. `tell` gets all that is heard, in order, and says
    /// whether somebody still listens. If not, the question is given up.
    ///
    /// An answer can end without a word. [`Window::done`](crate::Window::done) sees to that.
    ///
    /// This is the only place of Kokoro where something is sent to a model. The question goes to the
    /// model that the person saw, or nowhere.
    pub fn run(self, models: &(impl Models + sumi_ai::Web), tell: impl FnMut(Heard) -> bool) {
        self.run_with_launcher(models, launcher(), tell);
    }

    pub(crate) fn run_with_launcher(
        self,
        models: &(impl Models + sumi_ai::Web),
        launch: Option<Launcher>,
        tell: impl FnMut(Heard) -> bool,
    ) {
        self.run_with_reader(models, launch, crate::personal::read, tell);
    }

    pub(crate) fn run_with_reader(
        self,
        models: &(impl Models + sumi_ai::Web),
        launch: Option<Launcher>,
        mut read: impl FnMut(&str, &Stop) -> Option<Vec<u8>>,
        mut tell: impl FnMut(Heard) -> bool,
    ) {
        let (to, conversation, personal, stop, goes_on) = match self.work {
            Work::ListModels => {
                let listing = models.list();
                let web = listing
                    .as_ref()
                    .is_ok_and(|list| list.models.iter().any(Model::tools))
                    && models.is_there();
                tell(Heard(What::Models(listing, web, launch.is_some())));
                return;
            }
            Work::AppSkills {
                generation,
                window,
                name,
                stop,
            } => {
                let files = match name {
                    None => crate::app_skills::list(generation, window, &stop),
                    Some(name) => crate::app_skills::read(generation, window, &name, &stop)
                        .into_iter()
                        .collect(),
                };
                tell(Heard(What::AppSkills(files)));
                return;
            }
            Work::Commands { line, rows, stop } => {
                let answer = launch
                    .filter(|_| !stop.stopped())
                    .and_then(|run| run(line, &rows, &stop));
                drop(rows);
                tell(Heard(What::Commands(answer)));
                return;
            }
            Work::Web { what, stop } => {
                let answer = sumi_ai::Web::ask(models, &what, &stop);
                tell(Heard(What::Web(answer)));
                return;
            }
            Work::Ask {
                to,
                conversation,
                personal,
                stop,
                goes_on,
            } => (to, conversation, personal, stop, goes_on),
        };
        let mut tries = if goes_on { TRIES } else { 0 };
        let mut busy_since: Option<Instant> = None;
        let answer = loop {
            // Count personal checks against the retry window. A read already
            // in progress has its own deadline. Never retry after it runs late.
            let too_late = || busy_since.is_some_and(|start| start.elapsed() >= WAIT * TRIES);
            // Check every summary on every attempt, including a retry after Busy.
            // Only the already approved copy is in the request, never these bytes.
            for skill in &personal {
                if stop.stopped() || too_late() {
                    break;
                }
                let current = read(skill.name(), &stop);
                if !stop.stopped() && current.as_deref() != Some(skill.file().as_bytes()) {
                    tell(Heard(What::Expired(skill.name().into())));
                    return;
                }
            }
            if stop.stopped() {
                break Err(Error::Stopped);
            }
            if too_late() {
                break Err(Error::Busy);
            }
            let answer = Models::ask(models, To::Announced(&to), &conversation, &stop);
            if tries == 0 || !matches!(answer, Err(Error::Busy)) {
                break answer;
            }
            if !personal.is_empty() {
                busy_since.get_or_insert_with(Instant::now);
            }
            tries -= 1;
            sleep(WAIT);
        };
        match answer {
            Ok(answer) => {
                // The first request of a question has nothing that a step would tell of.
                if goes_on && !tell(Heard(What::Taken)) {
                    stop.stop();
                    return;
                }
                for its in answer {
                    let last = matches!(its, Ok(Piece::End { .. }) | Err(_));
                    if !tell(Heard(What::Piece(its))) {
                        // Nobody else would end it now.
                        stop.stop();
                        return;
                    }
                    if last {
                        return;
                    }
                }
            }
            Err(why) => {
                tell(Heard(What::Piece(Err(why))));
            }
        }
    }
}
