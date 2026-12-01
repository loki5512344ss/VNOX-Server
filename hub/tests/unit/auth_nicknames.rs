use super::{WORDS, generate};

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
