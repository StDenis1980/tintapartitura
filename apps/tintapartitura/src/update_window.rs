//! The offer of a new version: asks GitHub for the list of releases on a thread of its own, and
//! shows what it found. The request carries nothing about the person or the scores.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::window::Viewer;
use tintapartitura::text::{I18N, tr};
use tintapartitura::tinta_updates::{self as updates, Offer, Shown, Updates, newer, releases_url};

/// The repository whose releases the website offers.
const REPO: &str = "StDenis1980/tintapartitura";

/// The state of the window, and the check that is running.
#[derive(Default)]
pub struct Check {
    pub state: Updates,
    running: Option<Receiver<Result<Option<Offer>, String>>>,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn ask() -> Result<Option<Offer>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("TintaPartitura")
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let mut reply = agent
        .get(releases_url(REPO))
        .header("accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let list = reply
        .body_mut()
        .with_config()
        .limit(4 << 20)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    newer(&list, REPO, env!("CARGO_PKG_VERSION"))
}

impl Viewer {
    pub(crate) fn look_for_update_at_start(&mut self) {
        if self.store.get().updates.due(now()) {
            self.updates.state.check(false);
        }
    }

    /// Takes a finished check's answer and starts the next one when it is due.
    fn run_update_check(&mut self, ctx: &egui::Context) {
        let check = &mut self.updates;
        if let Some(answer) = &check.running {
            let found = match answer.try_recv() {
                Ok(found) => found,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("the check stopped".into()),
            };
            check.running = None;
            if let Err(error) = &found {
                log::warn!("update check: {error}");
            }
            check.state.finished(found);
            if matches!(check.state.shown(), Shown::Offer(_)) {
                // The next offer by itself comes a day later.
                self.store.update(|prefs| prefs.updates.last_offer = now());
            }
        }
        if !check.state.take_due() {
            return;
        }
        let ((send, answer), ctx) = (channel(), ctx.clone());
        let thread = std::thread::Builder::new().name("tinta-update-check".into());
        match thread.spawn(move || {
            let _ = send.send(ask());
            ctx.request_repaint();
        }) {
            Ok(_) => check.running = Some(answer),
            Err(error) => check.state.finished(Err(error.to_string())),
        }
    }

    /// Draws the window while there is something to say, after the question about error reports
    /// and the list of what is new: one window at a time.
    pub(crate) fn update_window(&mut self, ctx: &egui::Context) {
        self.run_update_check(ctx);
        if self.news || crate::tinta_report::available() && self.store.get().reports.consent.is_none() {
            return;
        }
        let lang = self.lang;
        let current = env!("CARGO_PKG_VERSION");
        let (title, text, offer) = match self.updates.state.shown() {
            Shown::Nothing => return,
            Shown::Checking => (updates::SECTION, tr(lang, updates::CHECKING).to_owned(), None),
            Shown::Current => (updates::SECTION, tr(lang, updates::CURRENT).replace("{current}", current), None),
            Shown::Failed => (updates::SECTION, tr(lang, updates::FAILED).to_owned(), None),
            Shown::Offer(offer) => {
                let text = tr(lang, updates::OFFER)
                    .replace("{app}", "Tinta Partitura")
                    .replace("{version}", &offer.version)
                    .replace("{current}", current);
                (updates::TITLE, text, Some(offer.clone()))
            }
        };
        let (mut close, mut page) = (false, None);
        let modal = egui::Modal::new(egui::Id::unique("update window")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr(lang, title));
            ui.add_space(8.0);
            let said = ui.label(text);
            // The window comes up by itself: a screen reader reads it at once.
            ctx.accesskit_node_builder(said.id, |node| node.set_live(egui::accesskit::Live::Polite));
            if offer.is_none() {
                ui.add_space(8.0);
                ui.weak(tr(lang, updates::NOTE));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                // The first button has the keyboard: an Enter meant for something else only closes.
                let first = ui.button(tr(lang, if offer.is_some() { updates::LATER } else { updates::CLOSE }));
                if ctx.memory(|m| m.focused().is_none()) {
                    first.request_focus();
                }
                close = first.clicked();
                let Some(offer) = &offer else { return };
                if ui.button(tr(lang, updates::DOWNLOAD)).clicked() {
                    page = Some(updates::download_page(I18N.code(lang)).to_owned());
                }
                if ui.button(tr(lang, updates::NEWS)).clicked() {
                    page = Some(offer.page.clone());
                }
            });
        });
        if let Some(page) = page {
            ctx.open_url(egui::OpenUrl::new_tab(page));
            close = true;
        }
        if close || modal.should_close() {
            self.updates.state.close();
        }
    }
}
