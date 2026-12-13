use config::{Config, ConfigError, File};

#[derive(Debug, Deserialize, Default)]
pub struct WordFilter {
    #[serde(default)]
    pub words: Vec<String>,
}

impl WordFilter {
    pub fn new() -> Result<Self, ConfigError> {
        let s = Config::builder()
            .add_source(File::with_name("config/WordFilter.ron"))
            .add_source(File::with_name("config/WordFilter.local.ron").required(false))
            .build()?;

        s.try_deserialize()
    }

    pub fn reload() -> Result<Self, ConfigError> {
        Self::new()
    }

    // The original matches a filtered word anywhere in the (lower-cased) name.
    pub fn passes(&self, name: &str) -> bool {
        let name = name.to_lowercase();

        !self.words.iter().any(|word| {
            let word = word.to_lowercase();
            !word.is_empty() && name.contains(&word)
        })
    }
}

pub fn passes_word_filter(name: &str) -> bool {
    crate::WORD_FILTER.load().passes(name)
}

#[cfg(test)]
mod tests {
    use super::WordFilter;

    fn filter(words: &[&str]) -> WordFilter {
        WordFilter {
            words: words.iter().map(|word| word.to_string()).collect(),
        }
    }

    #[test]
    fn empty_filter_passes_everything() {
        assert!(filter(&[]).passes("anything"));
    }

    #[test]
    fn rejects_a_filtered_substring() {
        assert!(!filter(&["bad"]).passes("a bad name"));
    }

    #[test]
    fn matches_ignoring_case() {
        assert!(!filter(&["bad"]).passes("A BAD NAME"));
    }

    #[test]
    fn ignores_words_longer_than_the_name() {
        assert!(filter(&["longword"]).passes("short"));
    }

    #[test]
    fn ignores_empty_words() {
        assert!(filter(&[""]).passes("anything"));
    }

    #[test]
    fn loads_the_shipped_config() {
        let filter = WordFilter::new().expect("config/WordFilter.ron should load");

        assert!(filter.words.is_empty());
    }
}
