//! Only one question runs at a time, on the same thread for the two services.

use std::thread::sleep;
use std::time::Duration;

use sumi_ai::{Conversation, Error, Listing, Model, Models, Piece, Stop, To};

use crate::Ticket;
use sumi_proto::web::Ask;

/// Between two requests of one question the service can still be busy with the first one. So often it is
/// asked again, each time after a [`WAIT`]. That is two seconds.
const TRIES: usize = 20;
const WAIT: Duration = Duration::from_millis(100);

/// Something for the model service. Only one runs at a time, as an app has one thread for this.
pub struct Job {
    pub(crate) ticket: Ticket,
    pub(crate) work: Work,
}

pub(crate) enum Work {
    ListModels,
    Web {
        what: Ask,
        stop: Stop,
    },
    Ask {
        to: Model,
        conversation: Conversation,
        stop: Stop,
        /// It is not the first request of its question.
        goes_on: bool,
    },
}

/// What came of a [`Job`], for [`Window::heard`](crate::Window::heard). It has no `Debug`, since it
/// can have words of an answer.
pub struct Heard(pub(crate) What);

pub(crate) enum What {
    Models(sumi_ai::Result<Listing>, bool),
    Web(sumi_ai::Result<sumi_ai::WebText>),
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
    pub fn run(self, models: &(impl Models + sumi_ai::Web), mut tell: impl FnMut(Heard) -> bool) {
        let (to, conversation, stop, goes_on) = match self.work {
            Work::ListModels => {
                let listing = models.list();
                let web = listing
                    .as_ref()
                    .is_ok_and(|list| list.models.iter().any(Model::tools))
                    && models.is_there();
                tell(Heard(What::Models(listing, web)));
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
                stop,
                goes_on,
            } => (to, conversation, stop, goes_on),
        };
        let mut tries = if goes_on { TRIES } else { 0 };
        let answer = loop {
            let answer = Models::ask(models, To::Announced(&to), &conversation, &stop);
            if tries == 0 || !matches!(answer, Err(Error::Busy)) {
                break answer;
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
