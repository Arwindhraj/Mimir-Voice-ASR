use anyhow::{Context, Result, anyhow, ensure};
use std::{fs, path::Path, thread};
use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription, Word};

pub struct Recognizer {
    models: Backend,
    language: String,
}
enum Backend {
    Tiny(Box<Models>),
    Miskal(Box<lct_engine::model::Model>, lct_engine::spm::Spm),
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
        if pack == "miskal-en" {
            return Ok(vec!["en".into()]);
        }
        Ok(Self::models(dir, pack)?
            .langs()
            .into_iter()
            .map(str::to_string)
            .collect())
    }
    pub fn load(dir: &Path, pack: &str, language: String) -> Result<Self> {
        if pack == "miskal-en" {
            ensure!(language == "en", "Miskal supports English only");
            let model =
                lct_engine::model::Model::load(&dir.join("miskal-en.fry").to_string_lossy())
                    .map_err(|e| anyhow!("Miskal model: {e}"))?;
            let spm =
                lct_engine::spm::Spm::load(&dir.join("spm-en-1024-v1.model").to_string_lossy())
                    .map_err(|e| anyhow!("Miskal tokenizer: {e}"))?;
            return Ok(Self {
                models: Backend::Miskal(Box::new(model), spm),
                language,
            });
        }
        let mut models = Self::models(dir, pack)?;
        // TinyASR v0.1 falls back to all languages on an unrecognized code.
        let langs = models.langs();
        ensure!(
            langs.iter().any(|l| l.eq_ignore_ascii_case(&language)),
            "{pack} does not support '{language}'. Choose one of {}",
            langs.join(", ")
        );
        models.set_threads(thread::available_parallelism().map_or(1, |n| n.get().min(4)));
        Ok(Self {
            models: Backend::Tiny(Box::new(models)),
            language,
        })
    }

    pub fn transcribe(&self, audio: &[f32]) -> String {
        match &self.models {
            Backend::Tiny(models) => join_words(
                Transcription::new(models, audio, &[&self.language], DEFAULT_BEAM).flatten(),
            ),
            Backend::Miskal(model, spm) => {
                let opts = lct_engine::Opts {
                    loops: model.cfg.loops_eval,
                    decoder: lct_engine::Decoder::RnntGreedy,
                    blank_bias: 0.,
                    max_sym: 3,
                    lm: None,
                };
                spm.decode(&lct_engine::decode_ids(model, audio, &opts, None))
                    .trim()
                    .to_owned()
            }
        }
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
