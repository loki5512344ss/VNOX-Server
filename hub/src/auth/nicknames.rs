//! First-registration display names, independent of provider names and public handles.
use rand::RngExt;
use std::sync::LazyLock;
static WORDS: LazyLock<Vec<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/nicknames/friendly-ru.json"))
        .expect("checked-in nickname words are validated by tests")
});

pub(super) fn generate() -> String {
    // ThreadRng is the OS-seeded cryptographic generator; rejection-sampled ranges
    // avoid biased suffixes. Display names deliberately need not be unique handles.
    let mut random = rand::rng();
    format!(
        "{}_{:04}",
        WORDS[random.random_range(0..WORDS.len())],
        random.random_range(0..10_000)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_words_and_generated_names_are_bounded_friendly_forms() {
        assert!(WORDS.len() >= 300);
        let unique: std::collections::HashSet<_> = WORDS.iter().collect();
        assert_eq!(unique.len(), WORDS.len());
        for word in WORDS.iter() {
            assert!(word.chars().all(|c| ('а'..='я').contains(&c) || c == 'ё'));
            assert!(word.chars().count() <= 59);
        }
        for _ in 0..1000 {
            let name = generate();
            let (word, suffix) = name.rsplit_once('_').unwrap();
            assert!(WORDS.iter().any(|candidate| candidate == word));
            assert_eq!(suffix.len(), 4);
            assert!(suffix.bytes().all(|c| c.is_ascii_digit()));
            assert!(name.chars().count() <= 64);
        }
    }
}
