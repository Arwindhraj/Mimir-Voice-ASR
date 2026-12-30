use crate::settings::Settings;
use regex::{NoExpand, Regex};

// Treat user phrases as literals, including dollar signs and backslashes.
fn expand(mut text: String, lines: &str, snippet: bool) -> String {
    for line in lines.lines() {
        let Some((from, to)) = line.split_once('=') else {
            continue;
        };
        let suffix = if snippet { r"[.?!]?" } else { "" };
        let pattern = format!(r"(?i)\b{}\b{}", regex::escape(from.trim()), suffix);
        if let Ok(re) = Regex::new(&pattern) {
            text = re
                .replace_all(&text, NoExpand(&to.trim().replace("\\n", "\n")))
                .into_owned();
        }
    }
    text
}

pub fn render(s: &Settings, raw: String, plain: bool) -> String {
    if plain {
        return raw;
    }
    let mut text = raw;
    if s.cleanup {
        text = Regex::new(r"(?i)\b(?:um+|uh+|erm+|hmm+)\b[,.:;]? *")
            .unwrap()
            .replace_all(&text, "")
            .into_owned();
        text = Regex::new(" +")
            .unwrap()
            .replace_all(&text, " ")
            .into_owned();
    }
    if s.punctuation {
        for (word, mark) in [
            ("new paragraph", "\n\n"),
            ("new line", "\n"),
            ("question mark", "?"),
            ("exclamation mark", "!"),
            ("full stop", "."),
            ("period", "."),
            ("comma", ","),
            ("colon", ":"),
            ("semicolon", ";"),
        ] {
            let tail = if mark.starts_with('\n') { " *" } else { "" };
            let re = Regex::new(&format!(r"(?i)[ ,.!?;:]*\b{word}\b[,.!?;:]*{tail}")).unwrap();
            text = re.replace_all(&text, mark).into_owned();
        }
    }
    text = expand(text, &s.vocabulary, false);
    expand(text, &s.snippets, true)
        .trim_matches(' ')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spoken_commands_and_literal_terms() {
        let s = Settings {
            cleanup: true,
            punctuation: true,
            vocabulary: "rust lang = Rust".into(),
            snippets: "insert email = $me@local.test\\nThanks".into(),
            ..Default::default()
        };
        let raw = "Um, Rust lang comma hello. New paragraph, Insert email.".to_string();
        assert_eq!(
            render(&s, raw.clone(), false),
            "Rust, hello\n\n$me@local.test\nThanks"
        );
        assert_eq!(render(&s, raw.clone(), true), raw);
    }
}
