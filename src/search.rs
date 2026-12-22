use super::*;
use std::time::{Duration, Instant};
#[derive(Default)]
pub struct Pending {
    due: Option<Instant>,
    receiver: Option<mpsc::Receiver<std::result::Result<Vec<Commit>, String>>>,
}
impl App {
    pub fn search_input(&mut self, ui: &mut Ui, changed: bool) {
        if changed {
            self.status = "Searching history…".into();
            self.search.due = Some(Instant::now() + Duration::from_millis(170));
            ui.ctx().request_repaint_after(Duration::from_millis(180));
        }
        if let Some(rx) = &self.search.receiver
            && let Ok(items) = rx.try_recv()
        {
            self.search.receiver = None;
            if self.search.due.is_none() {
                match items {
                    Ok(list) => {
                        self.history = list;
                        self.status = format!("{} matching commits", self.history.len());
                        if let Some(first) = self.history.first() {
                            self.select(first.id.clone())
                        }
                    }
                    Err(e) => self.status = e,
                }
            }
        }
        if let Some(when) = self.search.due
            && Instant::now() >= when
            && self.search.receiver.is_none()
        {
            self.search.due = None;
            let (tx, rx) = mpsc::channel();
            self.search.receiver = Some(rx);
            let (d, n, r, q, c) = (
                self.dir.clone().unwrap(),
                self.count,
                self.filter.clone(),
                self.query.clone(),
                ui.ctx().clone(),
            );
            std::thread::spawn(move || {
                let _ = tx.send(repo::search(&d, n, &r, &q));
                c.request_repaint();
            });
        }
        if self.search.receiver.is_some() || self.search.due.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(70));
        }
    }
}
