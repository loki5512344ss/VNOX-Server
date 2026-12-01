
use super::{RateLimiter};

#[test]
fn allows_within_burst() {
    // Keep limiting enabled without refilling a token during scheduler stalls.
    let r = RateLimiter::new(f32::MIN_POSITIVE, 3);
    assert!(r.try_consume("s1"));
    assert!(r.try_consume("s1"));
    assert!(r.try_consume("s1"));
    assert!(!r.try_consume("s1")); // bucket empty
}

#[test]
fn independent_buckets_per_session() {
    // Keep limiting enabled without refilling a token during scheduler stalls.
    let r = RateLimiter::new(f32::MIN_POSITIVE, 1);
    assert!(r.try_consume("s1"));
    assert!(!r.try_consume("s1"));
    assert!(r.try_consume("s2"));
}

#[test]
fn disabled_when_rate_zero() {
    let r = RateLimiter::new(0.0, 1);
    for _ in 0..100 {
        assert!(r.try_consume("s1"));
    }
}

#[test]
fn image_history_budget_is_separate_and_removed_with_session() {
    let r = RateLimiter::new(0.1, 1);
    for _ in 0..50 {
        assert!(r.try_consume_attachment_fetch("s1"));
    }
    assert!(!r.try_consume_attachment_fetch("s1"));
    assert!(
        r.try_consume("s1"),
        "downloads must not consume chat tokens"
    );
    assert!(!r.try_consume("s1"));
    assert!(r.try_consume_attachment_fetch("s2"));
    r.remove("s1");
    assert!(r.try_consume_attachment_fetch("s1"));
}

#[test]
fn remove_clears_bucket() {
    let r = RateLimiter::new(0.1, 1);
    assert!(r.try_consume("s1"));
    assert!(!r.try_consume("s1"));
    r.remove("s1");
    // After removal, a fresh bucket is created with full burst.
    assert!(r.try_consume("s1"));
}
