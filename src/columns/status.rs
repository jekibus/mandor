//! What a session is doing, in words and colour. Sessions that work or need an answer stand out.

use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::style::{Color, Style};

use crate::language::{say, t};
use crate::session::Session;
use crate::text::{now, short_time};

const DOT: &str = "●";
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// Milliseconds per step. Not a divisor of the slowest redraw, so that it never seems to stand still.
const STEP: u128 = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// In front of the name.
    pub mark: &'static str,
    pub color: Color,
    text: String,
    /// How long it has been like this. Empty if not known.
    time: String,
    /// It stands out.
    strong: bool,
}

impl Status {
    fn new(text: impl Into<String>, color: Color) -> Self {
        Self {
            mark: DOT,
            color,
            text: text.into(),
            time: String::new(),
            strong: false,
        }
    }

    pub fn stopped() -> Self {
        Self {
            mark: "○",
            ..Self::new(t("stopped"), Color::DarkGray)
        }
    }

    pub fn of(s: &Session) -> Self {
        // Copy first: `busy` locks `info` again.
        let exit = s.info().exit;
        let mut status = label(exit, s.attention, s.checking, s.working(), s.busy());
        let since = if s.attention { s.asked } else { s.since };
        if let Some(at) = since.filter(|_| exit.is_none() && !s.checking) {
            status.time = short_time(now().saturating_sub(at));
        }
        status
    }

    pub fn style(&self) -> Style {
        match self.strong {
            true => Style::new().fg(self.color).bold(),
            false => Style::new().dim(),
        }
    }

    /// The time is left out if it does not fit.
    pub fn text(&self, room: usize) -> String {
        let full = format!("{} {}", self.text, self.time);
        match full.chars().count() <= room {
            true => full.trim_end().into(),
            false => self.text.clone(),
        }
    }
}

/// "Needs an answer" comes first, because Claude's permission dialog keeps blinking,
/// which makes the session look busy. `working`: not known for programs other than Claude.
fn label(
    exit: Option<u32>,
    attention: bool,
    checking: bool,
    working: Option<bool>,
    busy: bool,
) -> Status {
    let strong = |status| Status {
        strong: true,
        ..status
    };
    match (exit, working) {
        (Some(code), _) => Status::new(say!("stopped ({})", code), Color::Red),
        _ if attention => strong(Status::new(t("NEEDS ANSWER"), Color::LightMagenta)),
        _ if checking => Status::new(t("checking"), Color::Cyan),
        (_, Some(true)) => Status {
            mark: spinner(),
            ..strong(Status::new(t("WORKING"), Color::LightGreen))
        },
        (_, None) if busy => Status::new(t("active"), Color::Green),
        _ => Status::new(t("waiting"), Color::Yellow),
    }
}

pub fn spinner() -> &'static str {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    let step = time.map_or(0, |t| t.as_millis() / STEP);
    SPINNER[(step % SPINNER.len() as u128) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_wins_over_blinking_screen() {
        let text = |status: Status| status.text(40);
        let working = Some(true);
        assert_eq!(text(label(None, true, true, working, true)), "NEEDS ANSWER");
        assert_eq!(text(label(None, false, true, working, true)), "checking");
        assert_eq!(text(label(None, false, false, working, true)), "WORKING");
        // The user types, which also changes the screen.
        assert_eq!(
            text(label(None, false, false, Some(false), true)),
            "waiting"
        );
        assert_eq!(text(label(None, false, false, None, true)), "active");
        assert_eq!(
            text(label(Some(1), true, true, working, true)),
            "stopped (1)"
        );
    }

    #[test]
    fn leaves_out_the_time_when_narrow() {
        let status = Status {
            time: "12m".into(),
            ..label(None, true, false, None, false)
        };
        assert_eq!(status.text(20), "NEEDS ANSWER 12m");
        assert_eq!(status.text(14), "NEEDS ANSWER");
    }
}
