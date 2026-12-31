//! The language of Claude's answers and of the messages on the phone.

mod indonesian;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Language {
    /// Claude answers in the language of the chat, and Mandor writes English.
    #[default]
    Auto,
    English,
    Indonesian,
}

impl Language {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::English,
            Self::English => Self::Indonesian,
            Self::Indonesian => Self::Auto,
        }
    }

    pub fn button(self) -> &'static str {
        match self {
            Self::Auto => "[LANGUAGE AUTO]",
            Self::English => "[LANGUAGE ENGLISH]",
            Self::Indonesian => "[LANGUAGE INDONESIA]",
        }
    }

    /// Added to the instructions of leaders and workers.
    pub fn guide(self) -> String {
        let name = match self {
            Self::Auto => return String::new(),
            Self::English => "English",
            Self::Indonesian => "Indonesian (Bahasa Indonesia)",
        };
        format!(
            "\n\nThe user has set {name} as the language of Mandor. Write everything the user reads \
in Mandor in it: replies, plans, questions with their options, summaries, and tasks for workers. \
This is not about code, commits, issues, and PRs, which follow the project."
        )
    }

    /// Text without a translation stays English.
    pub fn say(self, english: &'static str) -> &'static str {
        let all = match self {
            Self::Auto | Self::English => return english,
            Self::Indonesian => indonesian::TEXTS,
        };
        let found = all.iter().find(|(key, _)| *key == english);
        found.map_or(english, |(_, text)| text)
    }

    /// Puts `values` in the places of `{}`.
    pub fn fill(self, english: &'static str, values: &[&str]) -> String {
        let mut parts = self.say(english).split("{}");
        let mut out = parts.next().unwrap_or_default().to_string();
        for (part, value) in parts.zip(values) {
            out += value;
            out += part;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_fit() {
        for (english, other) in indonesian::TEXTS {
            let places = |text: &str| text.matches("{}").count();
            assert_eq!(places(english), places(other), "{english}");
        }
        let text = "Question {} of {}";
        assert_eq!(Language::Auto.fill(text, &["1", "{}"]), "Question 1 of {}");
        assert_eq!(
            Language::Indonesian.fill(text, &["1", "2"]),
            "Pertanyaan 1 dari 2"
        );
        assert_eq!(Language::Indonesian.say("unknown"), "unknown");
        assert!(Language::Auto.guide().is_empty());
    }

    /// Every text that the phone code asks for has a translation.
    #[test]
    fn nothing_is_missing() {
        let code = [
            include_str!("app/phone.rs"),
            include_str!("app/phone/plan.rs"),
            include_str!("app/phone/press.rs"),
            include_str!("app/phone/tell.rs"),
            include_str!("app/phone/view.rs"),
            include_str!("phone/quiz.rs"),
        ];
        for part in code
            .iter()
            .flat_map(|c| c.split("say(\"").skip(1).chain(c.split("fill(\"").skip(1)))
        {
            let text = part.split('"').next().unwrap();
            let known = indonesian::TEXTS.iter().any(|(key, _)| *key == text);
            assert!(known, "no translation: {text}");
        }
    }
}
