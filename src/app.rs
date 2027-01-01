//! Application state and input handling.

mod account;
mod alerts;
mod allowed;
mod batch;
mod board;
mod branch;
mod center;
mod change;
mod checks;
mod close;
mod deliver;
mod details;
mod drafts;
mod editing;
mod files;
mod github;
mod gitops;
mod history;
mod inbox;
mod jobs;
mod layout;
mod leaders;
mod limits;
mod manage;
mod merge;
mod mouse;
mod new_issue;
mod phone;
mod popup;
mod pull;
mod remote;
mod rename;
mod rows;
mod runs;
mod start;
mod summary;
mod switch;
mod terms;
mod texts;
mod viewer;
mod waiting;
mod workers;

use std::path::Path;

use anyhow::Result;
use crossterm::event::{Event, KeyEvent, KeyEventKind};
use ratatui::Frame;
use ratatui::layout::Rect;

use self::center::Center;
use self::checks::Checks;
use self::details::Details;
use self::drafts::Kept;
use self::files::Files;
use self::github::GitHub;
use self::gitops::GitOps;
pub use self::inbox::Proposal;
use self::jobs::Jobs;
pub use self::limits::Accounts;
use self::phone::Phone;
use self::popup::Popup;
use self::summary::Summary;
#[cfg(test)]
pub use self::switch::leader_as_worker;
use self::texts::Texts;
use self::workers::Workers;
use crate::awake::Awake;
use crate::bar::{self, Action};
use crate::columns;
use crate::language;
use crate::limits::Limits;
use crate::notify::Alerts;
use crate::phone::Config;
use crate::search::Search;
use crate::session::{Session, Size, Spec};
use crate::store::Store;
use crate::view;
use crate::view::Buttons;

pub type Spawner = Box<dyn FnMut(&Spec, Size) -> Result<Session>>;

pub struct App {
    pub quit: bool,
    /// Let go of the terminal while everything keeps running. Absent in tests.
    pub detach: Option<fn()>,
    sessions: Vec<Session>,
    active: usize,
    store: Store,
    spawner: Spawner,
    panels: view::Panels,
    /// The last one is on top and receives input.
    popups: Vec<Popup>,
    areas: view::Areas,
    workers: Workers,
    inbox: Vec<Proposal>,
    jobs: Jobs,
    pub checks: Checks,
    pub awake: Awake,
    /// Opens an image or PDF in its own app. Absent in tests.
    pub outside: Option<fn(&Path) -> Result<()>>,
    alerts: Alerts,
    limits: Limits,
    pub github: GitHub,
    files: Files,
    details: Details,
    /// First old leader visible in the left column.
    old_first: usize,
    /// Buttons below a session that stopped because of a problem.
    ended: Buttons,
    center: Center,
    texts: Texts,
    kept: Kept,
    git: GitOps,
    summary: Summary,
    pub phone: Phone,
}

impl App {
    pub fn new(store: Store, spawner: Spawner, full: Rect) -> Self {
        language::set(store.language());
        let limits = Limits::load(store.base(), store.accounts());
        let phone = Phone::new(Config::load(store.base()));
        Self {
            quit: false,
            detach: None,
            sessions: Vec::new(),
            active: 0,
            store,
            spawner,
            panels: Default::default(),
            popups: Vec::new(),
            areas: view::areas(full, Default::default()),
            workers: Workers::default(),
            inbox: Vec::new(),
            jobs: Jobs::default(),
            checks: Checks::default(),
            awake: Awake::default(),
            outside: None,
            alerts: Alerts::default(),
            limits,
            github: GitHub::default(),
            files: Files::default(),
            details: Details::default(),
            old_first: 0,
            ended: Buttons::default(),
            center: Center::default(),
            texts: Texts::default(),
            kept: Kept::default(),
            git: GitOps::default(),
            summary: Summary::default(),
            phone,
        }
    }

    /// `wake` is called from another thread as soon as a job finishes.
    pub fn on_ready(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.jobs.wake = Some(std::sync::Arc::new(wake));
    }

    /// Open a new session and show it right away.
    pub fn open(&mut self, spec: &Spec) -> Result<()> {
        let session = (self.spawner)(spec, size_of(self.areas.terminal))?;
        self.sessions.push(session);
        self.active = self.sessions.len() - 1;
        Ok(())
    }

    /// Open a new session without leaving the one being viewed.
    fn open_behind(&mut self, spec: &Spec) -> Result<()> {
        let active = self.active;
        self.open(spec)?;
        if self.sessions.len() > 1 {
            self.active = active;
        }
        Ok(())
    }

    pub fn draw(&mut self, f: &mut Frame) {
        self.finish_jobs();
        self.finish_runs();
        self.sessions.iter_mut().for_each(Session::deliver);
        self.name_leaders();
        self.send_alerts();
        self.update_phone();
        self.keep_awake();
        self.close_finished();
        self.close_empty_list();
        self.group();
        self.areas = self.layout(f.area());
        self.arrange();
        self.keep_drafts();
        let old = self.old_leaders();
        let left = self.areas.left;
        let rows = self.rows();
        let room = columns::old_rows(left, rows.len());
        self.old_first = self.old_first.min(old.len().saturating_sub(room));
        columns::left(f, left, &rows, &old, self.old_first);
        self.draw_sections(f);
        self.clear_details();
        if !self.draw_files(f) && !self.draw_github(f) {
            self.draw_details(f);
        }
        self.draw_center(f);
        self.draw_tabs(f);
        bar::draw(f, self.areas.bar, &self.lit());
        self.draw_summary(f);
        self.draw_popups(f);
    }

    /// Buttons whose function is currently on.
    fn lit(&self) -> Vec<Action> {
        let leader = self.sessions.get(self.active);
        let leader = leader.is_some_and(|s| s.leader.is_some());
        let shown = |want: fn(&Popup) -> bool| self.popups.iter().any(want);
        let states = [
            (leader, Action::Leader),
            (shown(|p| matches!(p, Popup::Form(_))), Action::New),
            (!self.areas.left.is_empty(), Action::Left),
            (!self.areas.right.is_empty(), Action::Right),
            (shown(|p| matches!(p, Popup::Search(_))), Action::Search),
            (!self.waiting().is_empty(), Action::Inbox),
            (!self.store.muted(), Action::Alerts),
            (self.store.awake(), Action::Awake),
            (shown(|p| matches!(p, Popup::Remote(_))), Action::Remote),
            (self.phone.connected(), Action::Phone),
            (shown(|p| matches!(p, Popup::Workers(_))), Action::Workers),
        ];
        states.into_iter().filter(|s| s.0).map(|s| s.1).collect()
    }

    pub fn run(&mut self, action: Action) {
        self.center.held = None;
        match action {
            Action::Leader => self.next_leader(),
            Action::New => self.open_form(),
            Action::Left => {
                let width = self.areas.bar.width;
                self.panels.left = Some(!self.panels.left_shown(width));
            }
            Action::Right => {
                let width = self.areas.bar.width;
                self.panels.right = Some(!self.panels.right_shown(width));
            }
            Action::Search => self.popups.push(Popup::Search(Search::default())),
            Action::Inbox => self.open_waiting(),
            Action::Workers => self.open_manager(),
            Action::Alerts => self.toggle_alerts(),
            Action::Awake => self.toggle_awake(),
            Action::Remote => self.open_remote(),
            Action::Phone => self.open_phone(),
            Action::Quit
                if self.count_terminals() > 0
                    || !self.git.running.is_empty()
                    || self.sessions.iter().any(Session::alive) =>
            {
                self.popups.push(Popup::Quit(Buttons::default()));
            }
            Action::Quit => self.quit = true,
        }
    }

    /// Returns `true` if the screen needs to be redrawn.
    pub fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.on_key(k),
            Event::Mouse(m) => return self.on_mouse(m),
            Event::Paste(text) => match self.popups.last_mut() {
                Some(Popup::Search(search)) => search.paste(&text),
                Some(Popup::Form(form)) => form.paste(&text),
                Some(Popup::Ask(ask)) => ask.paste(&text),
                Some(Popup::Rename(rename)) => rename.paste(&text),
                Some(Popup::Git(popup)) => popup.paste(&text),
                Some(Popup::Pull(popup)) => popup.paste(&text),
                Some(Popup::Remote(popup)) => popup.paste(&text),
                Some(Popup::Phone(popup)) => popup.paste(&text),
                Some(_) => {}
                None => self.center_paste(&text),
            },
            Event::FocusGained => self.focus(true),
            Event::FocusLost => self.focus(false),
            Event::Resize(..) => {}
            _ => return false,
        }
        true
    }

    fn on_key(&mut self, k: KeyEvent) {
        let action = bar::from_key(&k);
        if !self.popups.is_empty() {
            return self.popup_key(&k, action);
        }
        match action {
            Some(action) => self.run(action),
            None => self.center_key(&k),
        }
    }
}

fn size_of(area: Rect) -> Size {
    Size {
        rows: area.height.max(1),
        cols: area.width.max(1),
    }
}
