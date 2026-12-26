//! What the service chosen offers, for the settings page: its models and its voices, asked of the
//! server when the page shows them, and the models the server downloads to read by itself.

use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use eframe::egui;
use pluto_core::http::Cancel;
use pluto_core::read_aloud::{Answer, Call, Catalog, Install, Service, WORD_TIMING, offered};
use pluto_core::voice::{Failure, Reason};
use serde_json::json;

use super::App;

/// Between two looks at a download's progress, while it is shown.
const POLL: Duration = Duration::from_secs(1);
const UNLOADED: &str =
    "Could not load speech models. Check the selected environment and provider configuration.";
const UNCHANGED: &str = "Could not change the model. Try again.";

#[derive(Default)]
pub(in crate::ui) struct Offer {
    /// The service that the page shows, while it shows one of the server's.
    of: Option<Service>,
    pub(in crate::ui) catalog: Option<Catalog>,
    /// It may have changed on the server since.
    stale: bool,
    asked: Option<Instant>,
    /// Why it could not be had, or changed.
    pub(in crate::ui) trouble: Option<String>,
    jobs: Vec<Job>,
    awaited: Option<Awaited>,
}

struct Job {
    call: Call,
    answer: Receiver<Result<Answer, Failure>>,
    cancel: Cancel,
}

/// A model this client had the server download, until it is there.
struct Awaited {
    model: String,
    given_up: bool,
    /// The request ended without it, and why: the server may go on.
    unheard: Option<String>,
}

/// The state of a model the server downloads, by its id.
fn install<'a>(catalog: &'a Catalog, model: &str) -> Option<&'a Install> {
    if model == WORD_TIMING {
        catalog.word_timing.as_ref()
    } else {
        catalog.find(model)?.install.as_ref()
    }
}

impl Offer {
    /// The page shows `service` from now on, or none of the server's.
    fn show(&mut self, service: Option<Service>) {
        self.jobs.retain(|job| {
            let asks = matches!(job.call, Call::Catalog(_));
            if asks {
                job.cancel.cancel();
            }
            // A download goes on, whatever the page shows.
            !asks
        });
        self.of = service;
        self.reload();
    }

    /// Asks for all of it again.
    pub(in crate::ui) fn reload(&mut self) {
        self.catalog = None;
        self.trouble = None;
    }

    fn asking(&self, matching: impl Fn(&Call) -> bool) -> bool {
        self.jobs.iter().any(|job| matching(&job.call))
    }

    /// The server is changing which models it has.
    pub(in crate::ui) fn changing(&self) -> bool {
        let arriving = self.catalog.as_ref().is_some_and(Catalog::arriving);
        arriving || self.asking(|call| !matches!(call, Call::Catalog(_)))
    }

    /// The download of `model` was asked for, and the server does not show it yet.
    pub(in crate::ui) fn requested(&self, model: &str) -> bool {
        self.asking(|call| matches!(call, Call::Download(id) if id == model))
    }

    pub(in crate::ui) fn gave_up(&self, model: &str) -> bool {
        let awaited = self.awaited.as_ref();
        awaited.is_some_and(|awaited| awaited.model == model && awaited.given_up)
    }

    /// What the page shows is what the server last said.
    #[cfg(test)]
    pub(in crate::ui) fn fresh(&self) -> bool {
        self.jobs.is_empty() && !self.stale
    }

    /// When to ask for the catalogue, from now: none while nothing is to be learnt.
    fn due(&self) -> Option<Duration> {
        if self.asking(|call| matches!(call, Call::Catalog(_))) {
            return None;
        }
        let Some(catalog) = &self.catalog else {
            // A question that failed is asked again when the person says so.
            return self.trouble.is_none().then_some(Duration::ZERO);
        };
        if self.stale {
            return Some(Duration::ZERO);
        }
        let coming = catalog.arriving() || self.asking(|call| matches!(call, Call::Download(_)));
        let since = self.asked.map_or(POLL, |asked| asked.elapsed());
        coming.then(|| POLL.saturating_sub(since))
    }

    /// What became of the model this client had downloaded. Returns it once it is there.
    fn settle(&mut self) -> Option<String> {
        if self.asking(|call| matches!(call, Call::Download(_))) {
            return None;
        }
        let awaited = self.awaited.as_ref()?;
        let install = install(self.catalog.as_ref()?, &awaited.model)?;
        if install.arriving() {
            return None;
        }
        let there = install.installed();
        let awaited = self.awaited.take()?;
        if !there && !awaited.given_up {
            self.trouble = awaited.unheard;
        }
        there.then_some(awaited.model)
    }
}

impl App {
    /// Every frame: takes the answers, and asks for what the open page shows.
    pub(super) fn watch_offer(&mut self, ctx: &egui::Context) {
        self.take_offers();
        let settings = self.read_aloud_settings();
        let shown = self.voice_page_open()
            && offered(&self.state.config)
            && self.read_aloud_blocked(&settings).is_none();
        let shown = shown.then_some(settings.service);
        if self.read_aloud.offer.of != shown {
            self.read_aloud.offer.show(shown.clone());
        }
        let Some(service) = shown else {
            return;
        };
        match self.read_aloud.offer.due() {
            Some(Duration::ZERO) => {
                self.read_aloud.offer.asked = Some(Instant::now());
                self.read_aloud.offer.stale = false;
                self.ask_offer(Call::Catalog(service));
            }
            Some(left) => ctx.request_repaint_after(left),
            None => {}
        }
    }

    fn ask_offer(&mut self, call: Call) {
        let (sender, answer) = sync_channel(1);
        let server = self.read_aloud_server();
        let repaint = self.egui_ctx.as_ref().map(crate::repaint);
        let cancel = Cancel::default();
        let (asked, given_up) = (call.clone(), cancel.clone());
        let started = std::thread::Builder::new()
            .name("read-aloud-offer".into())
            .spawn(move || {
                // Whoever asked may have gone since.
                let _ = sender.send(server.ask(&asked, &given_up));
                if let Some(repaint) = repaint {
                    repaint.now();
                }
            });
        // A thread that did not start dropped the sender, which is read as an interruption.
        drop(started);
        self.read_aloud.offer.jobs.push(Job {
            call,
            answer,
            cancel,
        });
    }

    fn take_offers(&mut self) {
        let mut answered = Vec::new();
        self.read_aloud.offer.jobs.retain(|job| {
            let answer = match job.answer.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err(Failure {
                    reason: Reason::Failed,
                    message: "The request was interrupted.".into(),
                }),
            };
            answered.push((job.call.clone(), answer));
            false
        });
        if answered.is_empty() {
            return;
        }
        let offer = &mut self.read_aloud.offer;
        for (call, answer) in answered {
            match (call, answer) {
                (Call::Catalog(_), Ok(Answer::Catalog(catalog))) => offer.catalog = Some(catalog),
                (Call::Catalog(_), refused) => {
                    offer.catalog = None;
                    let why = refused.err().map(|failure| failure.message);
                    let why = why.unwrap_or_default();
                    offer.trouble = Some(format!("{UNLOADED} {why}").trim_end().to_owned());
                }
                (Call::Download(model), Err(failure)) => {
                    offer.stale = true;
                    if failure.reason == Reason::Busy {
                        offer.awaited = None;
                        offer.trouble = Some(failure.message);
                    } else if let Some(awaited) = &mut offer.awaited
                        && awaited.model == model
                    {
                        awaited.unheard = Some(failure.message);
                    }
                }
                (_, Ok(_)) => offer.stale = true,
                (_, Err(failure)) => {
                    offer.stale = true;
                    offer.trouble = Some(match failure.reason {
                        Reason::Busy => failure.message,
                        _ => UNCHANGED.into(),
                    });
                }
            }
        }
        // What the server shows is older than the last answer until it is asked again.
        if offer.stale {
            return;
        }
        let Some(model) = offer.settle() else {
            return;
        };
        // The setting may have moved on while the model came.
        let settings = self.read_aloud_settings();
        if model != WORD_TIMING
            && settings.service == Service::Local
            && settings.reads_on(self.voice_environment())
        {
            self.change_read_aloud(&json!({"model": model, "voice": ""}));
        }
    }

    pub(in crate::ui) fn download_voice(&mut self, model: String) {
        self.read_aloud.offer.trouble = None;
        self.read_aloud.offer.awaited = Some(Awaited {
            model: model.clone(),
            given_up: false,
            unheard: None,
        });
        self.ask_offer(Call::Download(model));
    }

    /// Whoever started it.
    pub(in crate::ui) fn cancel_voice(&mut self, model: String) {
        self.read_aloud.offer.trouble = None;
        self.read_aloud.offer.awaited = Some(Awaited {
            model: model.clone(),
            given_up: true,
            unheard: None,
        });
        self.ask_offer(Call::CancelDownload(model));
    }

    pub(in crate::ui) fn remove_voice(&mut self, model: String) {
        self.read_aloud.offer.trouble = None;
        self.ask_offer(Call::Remove(model));
    }
}
