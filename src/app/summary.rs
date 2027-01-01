//! Summary of all sessions in the free space of the bottom row, and the latest news.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Span;
use ratatui::widgets::Paragraph;

use super::App;
use crate::bar;
use crate::language::{say, t};
use crate::notify::{News, Place};
use crate::session::Session;
use crate::text::{ago, clip, now};

/// Between two parts, and around the summary.
const JOIN: &str = " · ";
/// Shorter news says nothing.
const LEAST: usize = 12;

#[derive(Default)]
pub(super) struct Summary {
    hits: Vec<(Go, Rect)>,
}

#[derive(Clone)]
enum Go {
    Working,
    Asking,
    Waiting,
    News,
}

/// Claude is busy, and not because it waits for the user.
pub(super) fn works(s: &Session) -> bool {
    s.working() == Some(true) && !s.attention
}

fn asks(s: &Session) -> bool {
    s.attention && s.alive()
}

/// Nothing to do until the user writes something.
fn waits(s: &Session) -> bool {
    let claude = s.leader.is_some() || s.worker.is_some();
    claude && s.alive() && !works(s) && !asks(s) && !s.checking
}

impl App {
    /// Saved, so that it is still there after Mandor is opened again.
    pub(super) fn add_news(&mut self, text: String, bad: bool, place: Place) {
        let at = now();
        let news = News {
            text,
            bad,
            place,
            at,
        };
        if let Err(e) = self.store.set_news(news) {
            self.notice(&e);
        }
    }

    /// An answer in the session being viewed is not news.
    pub(super) fn finished(&mut self, name: &str, place: Place) {
        if self.session_at(&place) != Some(self.active) {
            self.add_news(say!("{} finished", name), false, place);
        }
    }

    pub(super) fn draw_summary(&mut self, f: &mut Frame) {
        self.summary.hits.clear();
        if self.sessions.is_empty() {
            return;
        }
        let area = bar::gap(self.areas.bar);
        let count = |is: fn(&Session) -> bool| self.sessions.iter().filter(|s| is(s)).count();
        let mut parts = Vec::new();
        match count(works) {
            0 => {}
            n => parts.push((
                Some(Go::Working),
                Span::raw(say!("{} working", n)).light_green(),
            )),
        }
        let color = Style::new().fg(Color::LightMagenta).bold();
        match count(asks) {
            0 => {}
            1 => parts.push((Some(Go::Asking), Span::styled(t("1 needs answer"), color))),
            n => parts.push((
                Some(Go::Asking),
                Span::styled(say!("{} need answer", n), color),
            )),
        }
        match count(waits) {
            n if n > 0 && parts.is_empty() => {
                parts.push((Some(Go::Waiting), Span::raw(say!("{} waiting", n)).dim()));
            }
            _ => {}
        }
        if self.awake.holding() {
            parts.push((None, Span::raw(t("awake")).dim()));
        }
        let join = JOIN.chars().count();
        let used: usize = parts.iter().map(|(_, p)| p.width() + join).sum();
        // Its end is cut first when the screen is narrow.
        let room = usize::from(area.width).saturating_sub(used);
        if let Some(news) = self.store.news().filter(|_| room >= LEAST) {
            let time = ago(now().saturating_sub(news.at));
            let text = clip(&format!("{} {time}", news.text), room);
            let style = match news.bad {
                true => Style::new().fg(Color::LightRed),
                false => Style::new(),
            };
            parts.push((Some(Go::News), Span::styled(text, style)));
        }
        let mut x = area.x;
        for (i, (go, part)) in parts.into_iter().enumerate() {
            let left = area.right().saturating_sub(x);
            let gap = if i > 0 { join as u16 } else { 0 };
            let size = part.width() as u16;
            if gap + size > left {
                break;
            }
            if gap > 0 {
                let place = Rect::new(x, area.y, gap, 1);
                f.render_widget(Paragraph::new(JOIN).dim(), place);
            }
            let place = Rect::new(x + gap, area.y, size, 1);
            f.render_widget(Paragraph::new(part), place);
            self.summary.hits.extend(go.map(|go| (go, place)));
            x += gap + size;
        }
    }

    /// `false` if the click was not on something that can be opened.
    pub(super) fn summary_click(&mut self, pos: Position) -> bool {
        let mut hits = self.summary.hits.iter();
        let Some((go, _)) = hits.find(|(_, area)| area.contains(pos)) else {
            return false;
        };
        match go.clone() {
            Go::Working => self.next_that(works),
            Go::Asking => self.next_that(asks),
            Go::Waiting => self.next_that(waits),
            Go::News => {
                if let Some(place) = self.store.news().map(|n| n.place.clone()) {
                    self.open_place(place);
                }
            }
        }
        true
    }

    /// Also when its session is not open anymore.
    fn open_place(&mut self, place: Place) {
        match (self.session_at(&place), place) {
            (None, Place::Worker(id)) => self.open_stopped(&id),
            (None, Place::Leader(name)) => self.resume(&name),
            (_, place) => self.go_to(place),
        }
    }

    /// Clicking again goes on to the next one.
    fn next_that(&mut self, is: fn(&Session) -> bool) {
        let count = self.sessions.len();
        let mut order = (1..=count).map(|n| (self.active + n) % count);
        if let Some(i) = order.find(|i| is(&self.sessions[*i])) {
            self.show_session(i);
        }
    }
}
