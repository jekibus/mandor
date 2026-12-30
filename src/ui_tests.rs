//! UI tests: a fake screen used with mouse and keyboard.

use std::path::Path;
use std::time::{Duration, Instant};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;

use crate::app::App;
use crate::session::{Session, Size, Spec};
use crate::store::Store;
use crate::tests::{sh_spec, temp_dir};

/// The app drawn on a fake 104x20 screen and used with only a mouse.
pub struct Ui {
    pub app: App,
    term: Terminal<TestBackend>,
}

impl Ui {
    /// Two shell sessions that are already open.
    pub fn new() -> Self {
        let mut ui = Self::empty(&temp_dir());
        for text in ["text-one", "text-two"] {
            ui.app
                .open(&sh_spec(&format!("echo {text}; cat"), vec![]))
                .unwrap();
        }
        ui.app.handle(Event::Mouse(click_at(3, 2)));
        ui
    }

    /// No session yet. `claude` is replaced by a program that prints its arguments.
    pub fn empty(home: &Path) -> Self {
        let store = Store::load(home, &home.join(".mandor")).unwrap();
        let spawner = |spec: &Spec, size: Size| {
            let mut spec = spec.clone();
            if spec.program == "claude" {
                let quote = |text: &str| text.replace('\'', r"'\''");
                let args = quote(&spec.args.join(" "));
                // The worker's task and folder are written again on their own line, so that they are not cut.
                let task = spec.args.last().filter(|_| spec.worker.is_some());
                let task = task.map_or(String::new(), |t| quote(t));
                spec.program = "sh".into();
                spec.args = vec![
                    "-c".into(),
                    format!("pwd; echo '{args}'; echo '{task}'; pwd; printf '❯\u{a0}\n'; cat"),
                ];
            }
            // A plain terminal: without the user's shell settings.
            if spec.args == ["-l"] {
                (spec.program, spec.args) = ("sh".into(), Vec::new());
            }
            Session::spawn(&spec, size, || {})
        };
        Self {
            app: App::new(store, Box::new(spawner), Rect::new(0, 0, 104, 20)),
            term: Terminal::new(TestBackend::new(104, 20)).unwrap(),
        }
    }

    /// Another height, for columns with much content.
    pub fn tall(&mut self, rows: u16) {
        self.size(104, rows);
    }

    pub fn size(&mut self, columns: u16, rows: u16) {
        self.term = Terminal::new(TestBackend::new(columns, rows)).unwrap();
    }

    pub fn scroll_down(&mut self, column: u16, row: u16) {
        let kind = MouseEventKind::ScrollDown;
        let event = MouseEvent {
            kind,
            ..click_at(column, row)
        };
        self.app.handle(Event::Mouse(event));
        self.screen();
    }

    pub fn screen(&mut self) -> String {
        self.term.draw(|f| self.app.draw(f)).unwrap();
        self.term.backend().to_string()
    }

    pub fn shows(&mut self, want: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let screen = self.screen();
            if screen.contains(want) {
                return;
            }
            assert!(Instant::now() < deadline, "{want} not shown:\n{screen}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn hides(&mut self, text: &str) {
        assert!(!self.screen().contains(text), "{text} still shown");
    }

    pub fn click(&mut self, label: &str) {
        self.click_in(label, label);
    }

    pub fn click_when(&mut self, label: &str) {
        self.shows(label);
        self.click(label);
    }

    /// Click `label` on the line that contains `row`.
    pub fn click_in(&mut self, row: &str, label: &str) {
        self.click_at_line(row, label, 0);
    }

    /// Click `label` right below the line that contains `row`.
    pub fn click_below(&mut self, row: &str, label: &str) {
        self.click_at_line(row, label, 1);
    }

    fn click_at_line(&mut self, row: &str, label: &str, below: usize) {
        let screen = self.screen();
        let rows = screen.lines();
        let mut lines = screen.lines().enumerate().skip(below).zip(rows);
        let hit = lines.find(|((_, l), above)| above.contains(row) && l.contains(label));
        let hit = hit.map(|(line, _)| line);
        let Some((y, line)) = hit else {
            panic!("button {label} is missing:\n{screen}");
        };
        // Subtract the opening quote that TestBackend adds.
        let x = line[..line.find(label).unwrap()].chars().count() as u16 - 1;
        self.app.handle(Event::Mouse(click_at(x, y as u16)));
    }
}

fn click_at(column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn everything_works_with_mouse_only() {
    let mut ui = Ui::new();
    ui.shows("text-one");
    ui.click("LEFT");
    ui.hides("SESSIONS");
    ui.click("LEFT");
    ui.shows("SESSIONS");
    ui.click("RIGHT");
    ui.shows("DETAIL");
    ui.click("RIGHT");
    ui.hides("DETAIL");

    ui.click("FIND");
    ui.click("[ESC CLOSE");
    ui.hides("Find a session");
    ui.click("FIND");
    ui.app.handle(Event::Paste("not-present".into()));
    ui.shows("no matches");
    ui.click("[ESC CLOSE");
    ui.click("F4");
    ui.shows("Find a session");
    ui.app.handle(Event::Mouse(click_at(40, 5)));
    ui.shows("text-two");
    ui.click("QUIT]");
    ui.click("[ESC CANCEL");
    ui.hides("Quit Mandor");
    ui.click("QUIT]");
    ui.hides("DETACH");
    ui.click("[ESC CANCEL");
    ui.app.detach = Some(|| {});
    ui.click("QUIT]");
    ui.shows("Running sessions: 2");
    ui.click("[D DETACH");
    ui.hides("Quit Mandor");
    assert!(!ui.app.quit);
    ui.click("QUIT]");
    ui.click("[Y QUIT");
    assert!(ui.app.quit);
}

#[test]
fn everything_works_with_keyboard() {
    let mut ui = Ui::new();
    let press = |ui: &mut Ui, code: KeyCode| ui.app.handle(Event::Key(code.into()));
    press(&mut ui, KeyCode::F(2));
    ui.hides("SESSIONS");
    press(&mut ui, KeyCode::F(3));
    ui.shows("DETAIL");
    press(&mut ui, KeyCode::F(4));
    press(&mut ui, KeyCode::Down);
    press(&mut ui, KeyCode::Enter);
    ui.shows("text-two");
    let quit = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
    ui.app.handle(Event::Key(quit));
    press(&mut ui, KeyCode::Char('y'));
    assert!(ui.app.quit);
}
