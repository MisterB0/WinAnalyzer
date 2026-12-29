//! Hands a question about a file or folder to an AI assistant.
//!
//! The app itself sends nothing. It opens a link that contains the question, and the user
//! decides in the assistant whether to send it.

use serde::{Deserialize, Serialize};

use crate::text;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Assistant {
    #[default]
    Claude,
    /// Can work on the computer itself, instead of only explaining what to do.
    ClaudeCode,
    ChatGpt,
}

impl Assistant {
    pub fn name(self) -> &'static str {
        match self {
            Assistant::Claude => "Claude",
            Assistant::ClaudeCode => "Claude Code",
            Assistant::ChatGpt => "ChatGPT",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Question {
    pub link: String,
    /// To be copied as well, because the website might ignore the text in the link.
    pub copy: Option<String>,
}

/// `has_app` tells whether links to the Claude app work on this computer.
pub fn question(assistant: Assistant, prompt: &str, has_app: bool) -> Question {
    // Windows and browsers do not accept links of any length.
    const LONGEST: usize = 8_000;
    let (base, in_app) = match (assistant, has_app) {
        (Assistant::Claude, true) => ("claude://claude.ai/new", true),
        (Assistant::ClaudeCode, true) => ("claude://code/new", true),
        (Assistant::Claude | Assistant::ClaudeCode, false) => ("https://claude.ai/new", false),
        (Assistant::ChatGpt, _) => ("https://chatgpt.com/", false),
    };
    let link = format!("{base}?q={}", encode(prompt));
    let fits = link.len() <= LONGEST;
    Question {
        link: if fits { link } else { base.to_owned() },
        copy: (!in_app || !fits).then(|| prompt.to_owned()),
    }
}

/// Fills in the template from the settings.
pub fn prompt(template: &str, path: &str, bytes: u64) -> String {
    // In one pass, so that a folder called "{size}" stays what it is.
    let mut out = String::with_capacity(template.len() + path.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(after) = rest.strip_prefix("{path}") {
            out.push_str(path);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{size}") {
            out.push_str(&text::size(bytes));
            rest = after;
        } else {
            out.push('{');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    // Without the path, the question makes no sense.
    if !template.contains("{path}") {
        out.push_str("\n\n");
        out.push_str(path);
    }
    out
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte.into());
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_break_the_link() {
        let prompt = "Weg damit:\nC:\\Spiele & Co\\50% #1\\ä?q=x\"'";
        let question = question(Assistant::Claude, prompt, true);
        assert_eq!(
            question.link,
            "claude://claude.ai/new?q=Weg%20damit%3A%0AC%3A%5CSpiele%20%26%20Co%5C50%25%20%231\
             %5C%C3%A4%3Fq%3Dx%22%27"
        );
        assert_eq!(question.copy, None);
    }

    #[test]
    fn every_assistant_has_a_way() {
        let link = |a, app| question(a, "x", app);
        assert_eq!(
            link(Assistant::ClaudeCode, true).link,
            "claude://code/new?q=x"
        );
        assert_eq!(
            link(Assistant::Claude, false).link,
            "https://claude.ai/new?q=x"
        );
        assert_eq!(link(Assistant::Claude, false).copy.as_deref(), Some("x"));
        assert_eq!(
            link(Assistant::ChatGpt, true).link,
            "https://chatgpt.com/?q=x"
        );
        assert_eq!(link(Assistant::ChatGpt, true).copy.as_deref(), Some("x"));
    }

    #[test]
    fn long_questions_go_through_the_clipboard() {
        let long = "ä".repeat(5000);
        let question = question(Assistant::Claude, &long, true);
        assert_eq!(question.link, "claude://claude.ai/new");
        assert_eq!(question.copy, Some(long));
    }

    #[test]
    fn templates() {
        assert_eq!(
            prompt("{path} ({size}) {x} {", r"C:\{size}", 0),
            r"C:\{size} (0 B) {x} {"
        );
        assert_eq!(prompt("Hilfe", r"C:\a", 0), "Hilfe\n\nC:\\a");
    }
}
