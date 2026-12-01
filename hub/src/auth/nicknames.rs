//! First-registration display names, independent of provider names and public handles.
use rand::RngExt;
use std::sync::LazyLock;
static WORDS: LazyLock<Vec<String>> = LazyLock::new(|| {
    match serde_json::from_str::<Vec<String>>(include_str!(
        "../../assets/nicknames/friendly-ru.json"
    )) {
        Ok(words) if !words.is_empty() => words,
        Ok(_) => {
            tracing::error!("bundled nickname list is empty; using a fallback word");
            vec!["друг".to_owned()]
        }
        Err(error) => {
            tracing::error!(%error, "could not load bundled nickname list; using a fallback word");
            vec!["друг".to_owned()]
        }
    }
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
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/unit/auth_nicknames.rs"
    ));
}
