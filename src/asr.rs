use anyhow::{Context, Result, anyhow, ensure};
use std::{fs, path::Path, thread};
use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription, Word};

pub struct Recognizer {
    models: Models,
    language: String,
}

impl Recognizer {
    fn models(dir: &Path, pack: &str) -> Result<Models> {
        ensure!(
            !pack.is_empty() && pack.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
            "use a pack name like en-ru-uk"
        );
        let read = |name: &str| {
            let path = dir.join(name);
            fs::read(&path).with_context(|| {
                format!(
                    "cannot read {}. Run ./scripts/setup-models.sh {pack}",
                    path.display()
                )
            })
        };
        let models = Models::load(Files {
            asr: &read(&format!("{pack}.tzf"))?,
            vad: &read("silero_vad.onnx")?,
        })
        .map_err(|e| anyhow!("TinyASR could not load {pack}: {e}"))?;
        Ok(models)
    }
    pub fn languages(dir: &Path, pack: &str) -> Result<Vec<String>> {
        Ok(Self::models(dir, pack)?
            .langs()
            .into_iter()
            .map(str::to_string)
            .collect())
    }
    pub fn load(dir: &Path, pack: &str, language: String) -> Result<Self> {
        let mut models = Self::models(dir, pack)?;
        // TinyASR v0.1 falls back to all languages on an unrecognized code.
        let langs = models.langs();
        ensure!(
            langs.iter().any(|l| l.eq_ignore_ascii_case(&language)),
            "{pack} does not support '{language}'. Choose one of {}",
            langs.join(", ")
        );
        models.set_threads(thread::available_parallelism().map_or(1, |n| n.get().min(4)));
        Ok(Self { models, language })
    }

    pub fn transcribe(&self, audio: &[f32]) -> String {
        let pieces = Transcription::new(&self.models, audio, &[&self.language], DEFAULT_BEAM);
        join_words(pieces.flatten())
    }
}

fn join_words(words: impl Iterator<Item = Word>) -> String {
    let mut text = String::new();
    for word in words {
        if !word.join && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    // Never paste a line break that could submit a terminal command.
    text.replace(['\r', '\n'], " ").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_punctuation_and_spacing_across_pieces() {
        let words = [
            ("Hello,", false),
            ("world!", false),
            ("你", false),
            ("好", true),
            ("。\n", true),
        ];
        assert_eq!(
            join_words(words.into_iter().map(|(text, join)| Word {
                text: text.into(),
                join,
                start: 0.,
                end: 0.
            })),
            "Hello, world! 你好。"
        );
        assert!(join_words(std::iter::empty()).is_empty());
    }
}
