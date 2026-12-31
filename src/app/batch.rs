//! [APPROVE ALL] in the Inbox dialog: only proposals without a choice to make, that nobody else
//! sees, and that run nothing outside this computer.

use super::inbox::Step;
use super::{App, Popup, Proposal};
use crate::inbox::batch::{Answer, Batch, page};

impl Proposal {
    fn fits_batch(&self) -> bool {
        match &self.step {
            Step::Check(_) | Step::SetRun(_) | Step::RunOff(_) | Step::Commit(_) => true,
            Step::Deliver(bundle) => bundle.push.is_none() && bundle.pr.is_none(),
            // A choice, seen by others, or an effect that should be looked at before the next one.
            Step::New(_)
            | Step::Git(_)
            | Step::Continue
            | Step::Switch { .. }
            | Step::Sync
            | Step::Push(_)
            | Step::Pr(_)
            | Step::Issue(_)
            | Step::StartRun(_) => false,
        }
    }
}

impl App {
    /// The proposals that can be approved together, in their order.
    pub(super) fn batch(&self) -> Vec<&Proposal> {
        let mut held = Vec::new();
        let mut all = Vec::new();
        for p in &self.inbox {
            let id = &p.worker.session_id;
            // Proposals of one worker build on each other, so the ones after it wait too.
            if p.fits_batch() && !held.contains(&id) {
                all.push(p);
            } else if !p.worker.name.is_empty() {
                held.push(id);
            }
        }
        all
    }

    pub(super) fn ask_batch(&mut self) {
        let all = self.batch();
        if all.len() > 1 {
            let batch = Batch::new(&all, self.inbox.len() - all.len());
            self.popups.push(Popup::Batch(batch));
        }
    }

    pub(super) fn batch_answered(&mut self, answer: Answer) {
        match answer {
            Answer::Stay => {}
            Answer::Cancel => self.close_popup(),
            Answer::Approve => {
                let Some(Popup::Batch(batch)) = self.popups.pop() else {
                    return;
                };
                for wanted in batch.pages {
                    // Gone if it was withdrawn, or if a commit before it failed.
                    if let Some(i) = self.inbox.iter().position(|p| page(p) == wanted) {
                        let proposal = self.inbox.remove(i);
                        self.carry_out(proposal);
                    }
                }
                // It would be empty behind an error message.
                if self.waiting().is_empty() {
                    self.popups.retain(|p| !matches!(p, Popup::All(_)));
                }
                self.show_home();
            }
        }
    }
}
