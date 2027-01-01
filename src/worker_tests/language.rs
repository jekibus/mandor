//! Tests the screen in another language than English.

use crossterm::event::{Event, KeyCode};

use super::{ask, propose, setup};
use crate::language::{Language, set};

#[test]
fn the_whole_screen_follows_the_language_at_once() {
    let (mut ui, _) = setup();
    ui.size(130, 44);
    propose(&mut ui, "one");
    ui.shows("new worker one");
    ui.click("[INFO]");
    ui.click("[LANGUAGE AUTO]");
    ui.click("[LANGUAGE ENGLISH]");
    // Also what was already waiting.
    ui.shows("worker baru one");
    ui.click("[BAHASA INDONESIA]");
    ui.shows("new worker one");
    ui.click("[LANGUAGE AUTO]");
    ui.click("[LANGUAGE ENGLISH]");
    ui.click("[ESC TUTUP]");
    for text in ["SESI ──", "KOTAK MASUK (1)", "LIMIT ──", "[F4 CARI]"] {
        ui.shows(text);
    }
    ui.click("KOTAK]");
    ui.shows("Kotak masuk (1): worker baru");
    ui.click("[R TOLAK]");
    ui.hides("KOTAK MASUK (");
    // The keys stay the same.
    propose(&mut ui, "two");
    ui.click("KOTAK]");
    ui.shows("[Y SETUJU]");
    ui.app.handle(Event::Key(KeyCode::Char('y').into()));
    ui.shows("└─ ●  two job");
    ui.click("[DETAIL]");
    ui.shows("PROJEK");
    // Leaders read English, whatever the user sees.
    let reply = ask(&mut ui, &["worker", "new", "--project", "none"]);
    assert!(
        !reply.ok && !reply.text.contains("projek"),
        "{}",
        reply.text
    );
}

#[test]
fn a_stopped_worker_keeps_its_buttons_in_a_narrow_column() {
    let (mut ui, _) = setup();
    set(Language::Indonesian);
    propose(&mut ui, "one");
    ui.click("KOTAK]");
    ui.click("[Y SETUJU]");
    ui.shows("●  one job");
    ui.click_below("one job", "[TUTUP]");
    ui.click("[Y TUTUP]");
    ui.shows("stop    [BUKA] [HAPUS]");
}
