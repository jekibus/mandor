//! Content of one tab in the center column.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::files::{History, Mode, Timer, Viewer};
use crate::language::{say, t};
use crate::run::State;
use crate::session::Session;

pub struct FileTab {
    /// Stays the same as long as the tab is open.
    pub key: u64,
    /// Changes whenever the content changes, so that late old results are ignored.
    pub id: u64,
    pub viewer: Viewer,
    pub timer: Timer,
}

impl FileTab {
    pub fn new(viewer: Viewer) -> Self {
        Self {
            key: fresh(),
            id: fresh(),
            viewer,
            timer: Timer::default(),
        }
    }

    pub fn toggle(&mut self) {
        self.viewer.toggle();
        self.id = fresh();
        self.timer = Timer::default();
    }
}

pub struct HistoryTab {
    pub id: u64,
    pub dir: PathBuf,
    pub history: History,
    pub timer: Timer,
}

impl HistoryTab {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            id: fresh(),
            dir,
            history: History::default(),
            timer: Timer::default(),
        }
    }
}

/// What belongs to a command of the project, started from RUN or by a leader.
pub struct Running {
    pub project: PathBuf,
    /// The leader that hears when it ends by itself.
    pub tell: Option<String>,
    /// Somebody stopped it.
    pub stopped: bool,
}

/// The user's plain terminal, or a command of the project.
pub struct Term {
    pub id: u64,
    pub name: String,
    pub run: Option<Running>,
    pub session: Session,
}

impl Term {
    pub fn new(name: String, session: Session) -> Self {
        let id = fresh();
        Self {
            id,
            name,
            run: None,
            session,
        }
    }

    pub fn state(&self) -> State {
        match (self.session.info().exit, &self.run) {
            (None, _) => State::Running,
            (_, Some(run)) if run.stopped => State::Stopped,
            (Some(code), _) => State::Ended(code),
        }
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        self.session.hang_up();
    }
}

fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub enum Tab {
    /// Claude Code's screen for this session. Always there, and always in the top row.
    Claude,
    File(Box<FileTab>),
    Term(Box<Term>),
    History(Box<HistoryTab>),
}

impl Tab {
    /// `worker`: the tab is in a worker's session.
    pub fn title(&self, worker: bool) -> String {
        match self {
            Self::Claude if worker => t("WORKER").into(),
            Self::Claude => t("MANDOR").into(),
            Self::Term(term) if term.run.is_some() => {
                format!("{} {}", term.state().mark(), term.name)
            }
            Self::Term(term) => term.name.clone(),
            Self::History(_) => t("GIT TREE").into(),
            Self::File(tab) => {
                let path = &tab.viewer.path;
                let name = path.rsplit('/').next().unwrap_or(path);
                match tab.viewer.mode {
                    _ if tab.viewer.doc.dirty() => format!("● {name}"),
                    Mode::Full => name.into(),
                    Mode::Diff => say!("DIFF {}", name),
                    Mode::Commit => say!("COMMIT {}", name),
                }
            }
        }
    }

    pub fn fixed(&self) -> bool {
        matches!(self, Self::Claude)
    }
}
