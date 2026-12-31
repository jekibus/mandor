//! A question of Claude with one or more parts, answered step by step in one message.

use serde_json::{Value, json};

use super::{View, clip};
use crate::language::Language;

struct Part {
    question: String,
    header: String,
    several: bool,
    /// Label and description.
    options: Vec<(String, String)>,
    picked: Vec<usize>,
    /// The user's own words.
    typed: Option<String>,
}

pub struct Quiz {
    parts: Vec<Part>,
    /// The part that is shown. After the last one comes the overview.
    at: usize,
}

#[derive(Debug, PartialEq)]
pub enum Next {
    /// Show it again.
    Stay,
    /// A short hint for the user.
    Hint(&'static str),
    Send,
}

impl Part {
    fn done(&self) -> bool {
        self.typed.is_some() || !self.picked.is_empty()
    }

    /// As Claude Code writes it: several labels separated by commas.
    fn answer(&self) -> String {
        let label = |i: &usize| {
            let label = &self.options[*i].0;
            match self.several && label.contains(',') {
                true => format!("\"{label}\""),
                false => label.clone(),
            }
        };
        let labels = self.picked.iter().map(label);
        labels
            .chain(self.typed.clone())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Quiz {
    /// `input` is what Claude gave to its question tool.
    pub fn new(input: &Value) -> Option<Self> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let option = |o: &Value| (text(&o["label"]), text(&o["description"]));
        let part = |q: &Value| Part {
            question: text(&q["question"]),
            header: text(&q["header"]),
            several: q["multiSelect"] == true,
            options: q["options"]
                .as_array()
                .map_or(Vec::new(), |all| all.iter().map(option).collect()),
            picked: Vec::new(),
            typed: None,
        };
        let parts: Vec<_> = input["questions"].as_array()?.iter().map(part).collect();
        (!parts.is_empty()).then_some(Self { parts, at: 0 })
    }

    /// `key` is written in front of what a button sends back. `who` asks.
    pub fn view(&self, key: &str, who: &str, lang: Language) -> View {
        let button = |label: &str, what: &str| (label.to_string(), format!("{key}:{what}"));
        let Some(part) = self.parts.get(self.at) else {
            let mut text = format!("{who} · {}\n", lang.say("your answers"));
            for part in &self.parts {
                text += &format!("\n{}\n→ {}\n", part.question, part.answer());
            }
            let buttons = vec![vec![
                button(lang.say("BACK"), "back"),
                button(lang.say("SEND"), "send"),
            ]];
            return View { text, buttons };
        };
        let count = self.parts.len();
        let place = [(self.at + 1).to_string(), count.to_string()];
        let place = lang.fill("question {} of {}", &[&place[0], &place[1]]);
        let mut text = format!("{who} · {place}");
        if !part.header.is_empty() {
            text += &format!(" · {}", part.header);
        }
        text += &format!("\n\n{}\n", part.question);
        let mut buttons = Vec::new();
        for (i, (label, about)) in part.options.iter().enumerate() {
            text += &format!("\n{}. {label}", i + 1);
            if !about.is_empty() {
                text += &format!("\n{}\n", clip(about, 600));
            }
            let mark = match (part.several, part.picked.contains(&i)) {
                (true, true) => "☑ ",
                (true, false) => "☐ ",
                (false, true) => "● ",
                (false, false) => "",
            };
            let label = format!("{mark}{}. {}", i + 1, clip(label, 40));
            buttons.push(vec![button(&label, &format!("o{}.{i}", self.at))]);
        }
        if let Some(typed) = &part.typed {
            text += &format!("\n{}\n", lang.fill("Your own answer: {}", &[typed]));
        }
        if part.several {
            text += "\n";
            text += lang.say("Pick one or more, then NEXT.");
        }
        buttons.push(vec![button(lang.say("TYPE ANSWER"), "type")]);
        let mut last = Vec::new();
        if self.at > 0 {
            last.push(button(lang.say("BACK"), "back"));
        }
        if part.several || part.done() {
            last.push(button(lang.say("NEXT"), "next"));
        }
        if !last.is_empty() {
            buttons.push(last);
        }
        View { text, buttons }
    }

    pub fn press(&mut self, what: &str) -> Next {
        let at = self.at;
        match (what, self.parts.get_mut(at)) {
            ("back", _) => self.at = at.saturating_sub(1),
            ("send", None) => return Next::Send,
            ("type", Some(_)) => return Next::Hint("Reply to this message with your own answer."),
            ("next", Some(part)) if part.done() => self.at += 1,
            ("next", Some(_)) => {
                return Next::Hint("Pick at least one, or reply with your own answer.");
            }
            (what, Some(part)) => {
                // A button of another part, pressed before the message changed.
                let option = what.strip_prefix('o').and_then(|w| w.split_once('.'));
                let option = option.filter(|(of, _)| of.parse() == Ok(at));
                let i = option.and_then(|(_, i)| i.parse::<usize>().ok());
                let Some(i) = i.filter(|i| *i < part.options.len()) else {
                    return Next::Stay;
                };
                if !part.several {
                    (part.picked, part.typed) = (vec![i], None);
                    self.at += 1;
                } else if let Some(n) = part.picked.iter().position(|p| *p == i) {
                    part.picked.remove(n);
                } else {
                    part.picked.push(i);
                    part.picked.sort_unstable();
                }
            }
            _ => {}
        }
        Next::Stay
    }

    /// The user's own answer to the part that is shown.
    pub fn typed(&mut self, text: &str) {
        let Some(part) = self.parts.get_mut(self.at) else {
            return;
        };
        part.typed = Some(text.into());
        if !part.several {
            part.picked.clear();
            self.at += 1;
        }
    }

    /// The answers by question, as Claude Code wants them.
    pub fn answers(&self) -> Value {
        let pairs = self
            .parts
            .iter()
            .map(|p| (p.question.clone(), json!(p.answer())));
        Value::Object(pairs.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_parts() {
        let input = json!({"questions": [
            {"question": "Branch?", "header": "Base", "options": [{"label": "dev"}, {"label": "main"}]},
            {"question": "Issues?", "multiSelect": true,
             "options": [{"label": "#1, first"}, {"label": "#2"}, {"label": "#3"}]},
            {"question": "Name?", "options": [{"label": "a"}]},
        ]});
        let mut quiz = Quiz::new(&input).unwrap();
        assert!(
            quiz.view("k", "shop", Language::Auto)
                .text
                .contains("question 1 of 3 · Base")
        );
        assert_eq!(
            quiz.view("k", "shop", Language::Auto).buttons[1][0].1,
            "k:o0.1"
        );
        assert_eq!(quiz.press("send"), Next::Stay);
        quiz.press("o0.1");
        // Pressed twice on a slow connection: not an answer to the next part.
        quiz.press("o0.1");
        assert!(matches!(quiz.press("next"), Next::Hint(_)));
        for what in ["o1.2", "o1.1", "o1.0", "o1.1"] {
            quiz.press(what);
        }
        assert!(
            quiz.view("k", "shop", Language::Auto).buttons[0][0]
                .0
                .starts_with('☑')
        );
        quiz.press("next");
        quiz.typed("my own");
        // Going back keeps the answers.
        quiz.press("back");
        quiz.press("back");
        quiz.press("next");
        quiz.press("next");
        assert!(
            quiz.view("k", "shop", Language::Auto)
                .text
                .contains("→ \"#1, first\", #3")
        );
        let want = json!({"Branch?": "main", "Issues?": "\"#1, first\", #3", "Name?": "my own"});
        assert_eq!(quiz.press("o0.0"), Next::Stay);
        assert_eq!(quiz.press("send"), Next::Send);
        assert_eq!(quiz.answers(), want);
        assert!(Quiz::new(&json!({"questions": []})).is_none());
    }
}
