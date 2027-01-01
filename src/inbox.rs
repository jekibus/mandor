//! Inbox popup: proposals waiting for approval.

mod accounts;
pub mod all;
pub mod batch;
pub mod list;

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::app::{Accounts, Proposal};
use crate::bases::Bases;
use crate::github::LINES;
use crate::language::{en, say, t};

#[derive(Clone, PartialEq)]
pub enum Choice {
    /// Change the base branch of a new worker.
    Base(String),
    MoreBases,
    /// Change the account of a new worker.
    Account(String),
    Later,
    Reject,
    Approve,
}

const BUTTONS: [(Choice, &str); 3] = [
    (Choice::Later, en("[ESC LATER]")),
    (Choice::Reject, en("[R REJECT]")),
    (Choice::Approve, en("[Y APPROVE]")),
];

#[derive(Default)]
pub struct InboxPopup {
    /// The selected branch, for the left and right arrows.
    base: usize,
    /// The next account, for the A key.
    next: Option<Choice>,
    scroll: u16,
    buttons: Vec<(Choice, Rect)>,
}

/// Start of the line above each commit, and above each of several proposals.
const PART: &str = "━━ ";

/// Colours for warnings that start with "!!", and for diffs. A commit message can also have lines
/// that start with "-", so diff colours only start at the first changed file.
fn paint(text: &str) -> Text<'static> {
    let mut diff = false;
    let line = |line: &str| {
        if line.starts_with("diff --git ") || line == t(LINES) {
            diff = true;
        } else if line.starts_with(PART) {
            diff = false;
        }
        let style = match line.as_bytes() {
            _ if line == t(LINES) => Style::new().bold(),
            [b'!', b'!', ..] => Style::new().fg(Color::Yellow).bold(),
            _ if !diff => Style::new(),
            [b'+', ..] => Style::new().fg(Color::Green),
            [b'-', ..] => Style::new().fg(Color::Red),
            [b'@', b'@', ..] => Style::new().fg(Color::Cyan),
            [b'd', ..] => Style::new().bold(),
            _ => Style::new(),
        };
        Line::styled(line.replace('\t', "    "), style)
    };
    text.lines().map(line).collect()
}

/// Who this proposal belongs to.
fn head(p: &Proposal) -> String {
    let w = &p.worker;
    let project = w.project.display();
    if p.about_leader() {
        return say!("Leader   {}", p.leader);
    }
    // A proposal for a project, not from a worker.
    if w.name.is_empty() {
        return say!("Project  {}\nLeader   {}", project, p.leader);
    }
    if p.creates_git() {
        return say!(
            "Project  {}\nWorker   {}\nLeader   {}",
            project,
            w.name,
            p.leader
        );
    }
    let base = match p.bases() {
        Some(bases) => &bases.selected,
        None => w.base.as_deref().unwrap_or("?"),
    };
    say!(
        "Worker   {}, account {}\nProject  {}\nBranch   {} from {}\nLeader   {}",
        w.name,
        w.account,
        project,
        w.branch_label(),
        base,
        p.leader
    )
}

/// Long texts can be scrolled, so that all of it can be read before approving. The hint is in the
/// line below `area`.
fn body(f: &mut Frame, text: &str, area: Rect, scroll: &mut u16) {
    let lines = text
        .lines()
        .map(|l| l.chars().count() as u16 / area.width.max(1) + 1);
    let total: u16 = lines.fold(0, u16::saturating_add);
    *scroll = (*scroll).min(total.saturating_sub(area.height));
    let shown = Paragraph::new(paint(text)).wrap(Wrap { trim: false });
    f.render_widget(shown.scroll((*scroll, 0)), area);
    if total > area.height {
        let hint = Rect::new(area.x, area.bottom(), area.width, 1).intersection(f.area());
        f.render_widget(Paragraph::new(t("scroll to read everything")).dim(), hint);
    }
}

impl InboxPopup {
    pub fn draw(&mut self, f: &mut Frame, p: &Proposal, accounts: &Accounts, count: usize) {
        let (title, text) = (t(p.title()), p.shown());
        let area = f.area();
        let area = area.centered(Constraint::Max(110), Constraint::Percentage(90));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(say!(" Inbox ({}): {} ", count, title));
        let inner = block.inner(area);
        f.render_widget(block, area);

        let head = head(p);
        let x = inner.x + 1;
        let width = inner.width.saturating_sub(2);
        let part =
            |y: u16, height: u16| Rect::new(x, inner.y + y, width, height).intersection(inner);
        f.render_widget(Paragraph::new(head), part(0, 4));
        self.buttons.clear();
        let mut top = 5;
        self.next = None;
        let shown = !accounts.choices.is_empty();
        if shown {
            top += Self::ACCOUNTS;
        }
        // Branch buttons must come first, because the arrows pick them by order.
        if let Some(bases) = p.bases() {
            self.draw_bases(f, bases, part(top, 3));
            top += 4;
        }
        if shown {
            self.draw_accounts(f, accounts, &p.worker.account, part(5, Self::ACCOUNTS));
        }
        let room = inner.height.saturating_sub(top + 2);
        body(f, &text, part(top, room), &mut self.scroll);

        let mut left = x;
        for (choice, label) in BUTTONS.map(|(choice, text)| (choice, t(text))) {
            let label = match choice {
                Choice::Approve if p.creates_git() => t("[Y CREATE GIT]"),
                _ => label,
            };
            let y = inner.bottom().saturating_sub(1);
            let button = Rect::new(left, y, label.len() as u16, 1).intersection(inner);
            let text = Paragraph::new(label);
            let text = match choice {
                Choice::Reject => text.red().bold(),
                Choice::Approve => text.green().bold(),
                _ => text,
            };
            f.render_widget(text, button);
            self.buttons.push((choice, button));
            left += label.len() as u16 + 2;
        }
    }

    fn draw_bases(&mut self, f: &mut Frame, bases: &Bases, area: Rect) {
        let row = |y: u16| {
            Rect {
                height: 1,
                y: area.y + y,
                ..area
            }
            .intersection(area)
        };
        let title = match bases.local {
            true => t("Base branch"),
            false => t("Base branch, also the PR target"),
        };
        f.render_widget(Paragraph::new(title).dim(), row(0));
        f.render_widget(Paragraph::new(paint(&bases.note())), row(2));
        let mut x = area.x;
        let mut button = |x: &mut u16, text: String, choice: Choice| {
            let width = Line::from(text.as_str()).width() as u16;
            let rect = Rect {
                x: *x,
                width,
                ..row(1)
            }
            .intersection(area);
            f.render_widget(Paragraph::new(text), rect);
            self.buttons.push((choice, rect));
            *x += width + 2;
        };
        for (n, name) in bases.shown().into_iter().enumerate() {
            let on = *name == bases.selected;
            if on {
                self.base = n;
            }
            let mark = if on { "(•)" } else { "( )" };
            // Leave room for [M MORE]. The selected one is also written on the Branch line.
            if x + name.chars().count() as u16 + 18 > area.right() {
                break;
            }
            button(&mut x, format!("{mark} {name}"), Choice::Base(name.clone()));
        }
        button(&mut x, t("[M MORE]").into(), Choice::MoreBases);
    }

    fn has_bases(&self) -> bool {
        self.buttons.iter().any(|(c, _)| *c == Choice::MoreBases)
    }

    fn base_at(&self, n: usize) -> Option<Choice> {
        let choice = self.buttons.get(n).map(|(c, _)| c.clone());
        choice.filter(|c| matches!(c, Choice::Base(_)))
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        match k.code {
            KeyCode::Esc => return Some(Choice::Later),
            KeyCode::Char('r' | 'R') => return Some(Choice::Reject),
            KeyCode::Char('y' | 'Y') => return Some(Choice::Approve),
            KeyCode::Char('m' | 'M') if self.has_bases() => return Some(Choice::MoreBases),
            KeyCode::Char('a' | 'A') => return self.next.clone(),
            KeyCode::Left => return self.base_at(self.base.checked_sub(1)?),
            KeyCode::Right => return self.base_at(self.base + 1),
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll += 1,
            _ => {}
        }
        None
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Option<Choice> {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.scroll = self.scroll.saturating_sub(2),
            MouseEventKind::ScrollDown => self.scroll += 2,
            MouseEventKind::Down(_) => {
                let hit = self.buttons.iter().find(|(_, r)| r.contains(pos));
                return hit.map(|(choice, _)| choice.clone());
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_only_the_diff() {
        let text = "fix\n- point\n\ndiff --git a/x b/x\n-old\n+new\n━━ Commit 2 of 2 ━━\n- point\n!! warning";
        let colours: Vec<_> = paint(text).lines.iter().map(|l| l.style.fg).collect();
        let (red, green) = (Some(Color::Red), Some(Color::Green));
        let yellow = Some(Color::Yellow);
        assert_eq!(
            colours,
            [None, None, None, None, red, green, None, None, yellow]
        );
    }
}
