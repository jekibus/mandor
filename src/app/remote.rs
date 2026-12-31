//! The [REMOTE] button.

use super::{App, Popup};
use crate::notify;
use crate::remote::popup::{Choice, RemotePopup};
use crate::remote::{self, Remote};

impl App {
    pub(super) fn open_remote(&mut self) {
        let address = Remote::load(self.store.base()).address;
        self.popups.push(Popup::Remote(RemotePopup::new(address)));
    }

    pub(super) fn remote_chosen(&mut self, choice: Option<Choice>) {
        let base = self.store.base().to_path_buf();
        let (Some(choice), Some(Popup::Remote(popup))) = (choice, self.popups.last_mut()) else {
            return;
        };
        if choice == Choice::Close {
            return self.close_popup();
        }
        if let Err(e) = Remote::set(&base, &popup.address) {
            popup.note = format!("{e:#}");
            return;
        }
        popup.busy = true;
        let job = move || match choice {
            Choice::Lock => remote::lock(&base),
            _ => remote::window(&base, notify::terminal().as_deref()).map(|()| String::new()),
        };
        self.work(job, move |app, result| {
            let mut popups = app.popups.iter_mut();
            let place = popups.position(|p| matches!(p, Popup::Remote(_)));
            match (place, result) {
                (Some(i), Ok(_)) if choice == Choice::Open => {
                    app.popups.remove(i);
                    app.show_home();
                }
                (Some(i), result) => {
                    if let Popup::Remote(popup) = &mut app.popups[i] {
                        popup.busy = false;
                        popup.note = result.unwrap_or_else(|e| format!("{e:#}"));
                    }
                }
                // Closed meanwhile. Only a failure still matters.
                (None, Err(e)) => app.notice(&e),
                (None, Ok(_)) => {}
            }
        });
    }
}
