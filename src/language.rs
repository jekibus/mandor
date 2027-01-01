//! The language of the screen, of Claude's answers, and of the messages on the phone. Text in the
//! code is English. `t` and `say!` write it in the language the user picked.

mod indonesian;

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub use self::now::{current, set};

/// Like `format!` with only `{}`, in the language of the screen.
macro_rules! say {
    ($text:literal $(, $value:expr)* $(,)?) => {
        $crate::language::current().fill($text, &[$(&$value.to_string()),*])
    };
}
pub(crate) use say;

/// A text of the screen in the language the user picked.
pub fn t(english: &'static str) -> &'static str {
    current().say(english)
}

/// Marks a text in a constant that `t` translates later.
pub const fn en(english: &'static str) -> &'static str {
    english
}

/// Files and commits, which have the same name in every language.
pub fn many(n: usize, what: &str) -> String {
    match current() {
        Language::Indonesian => format!("{n} {what}"),
        _ => format!("{n} {what}{}", if n == 1 { "" } else { "s" }),
    }
}

/// An error for the screen. Messages of other programs stay as they are.
pub fn error(e: &anyhow::Error) -> String {
    let all = e.chain().map(|cause| current().explain(&cause.to_string()));
    all.collect::<Vec<_>>().join(": ")
}

/// The language of this process, because text is written in many places.
#[cfg(not(test))]
mod now {
    use std::sync::atomic::{AtomicU8, Ordering};

    use super::Language;

    static NOW: AtomicU8 = AtomicU8::new(0);

    pub fn set(language: Language) {
        NOW.store(language as u8, Ordering::Relaxed);
    }

    pub fn current() -> Language {
        match NOW.load(Ordering::Relaxed) {
            2 => Language::Indonesian,
            1 => Language::English,
            _ => Language::Auto,
        }
    }
}

/// Tests run at the same time, so each thread has its own.
#[cfg(test)]
mod now {
    use std::cell::Cell;

    use super::Language;

    thread_local!(static NOW: Cell<Language> = const { Cell::new(Language::Auto) });

    pub fn set(language: Language) {
        NOW.set(language);
    }

    pub fn current() -> Language {
        NOW.get()
    }
}

fn indonesian() -> &'static HashMap<&'static str, &'static str> {
    static ALL: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    ALL.get_or_init(|| {
        indonesian::ALL
            .iter()
            .flat_map(|part| part.iter().copied())
            .collect()
    })
}

/// The values at the places of `{}` if `text` was made from `pattern`.
fn values<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = pattern.split("{}");
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut found = Vec::new();
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        let at = match parts.peek() {
            Some(_) => rest.find(part)?,
            None => rest.strip_suffix(part)?.len(),
        };
        found.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(found)
}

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
            Self::Auto => en("[LANGUAGE AUTO]"),
            Self::English => en("[LANGUAGE ENGLISH]"),
            Self::Indonesian => en("[LANGUAGE INDONESIA]"),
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

    /// The instructions of a leader, with the button names that the user sees.
    pub fn buttons(self, guide: &str) -> String {
        let mut guide = guide.to_string();
        if self == Self::Indonesian {
            let all = indonesian().iter().filter(|(text, _)| {
                text.starts_with('[') && text.ends_with(']') && !text.contains("{}")
            });
            for (english, text) in all {
                guide = guide.replace(english, text);
            }
            let places = [("under RUN", "RUN"), ("[DETAILS]", "DETAILS")];
            for (place, name) in places {
                guide = guide.replace(place, &place.replace(name, self.say(name)));
            }
            guide = guide.replace("the Inbox", "the Inbox (KOTAK MASUK)");
        }
        guide
    }

    /// Text without a translation stays English.
    pub fn say(self, english: &'static str) -> &'static str {
        match self {
            Self::Auto | Self::English => english,
            Self::Indonesian => indonesian().get(english).copied().unwrap_or(english),
        }
    }

    /// An error message that is already filled in.
    fn explain(self, english: &str) -> String {
        if self != Self::Indonesian {
            return english.into();
        }
        for (key, text) in indonesian::ERRORS.into_iter().flatten() {
            if let Some(values) = values(key, english) {
                return put(text, &values);
            }
        }
        english.into()
    }

    /// Puts `values` in the places of `{}`.
    pub fn fill(self, english: &'static str, values: &[&str]) -> String {
        put(self.say(english), values)
    }
}

fn put(text: &str, values: &[&str]) -> String {
    let mut parts = text.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    for (part, value) in parts.zip(values) {
        out += value;
        out += part;
    }
    out
}

#[cfg(test)]
mod tests;
