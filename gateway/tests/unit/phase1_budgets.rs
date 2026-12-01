use super::*;

#[test]
fn aligned_windows_and_clock_rollback() {
    let b = Budget {
        clock: 599_999,
        window: 0,
        claims: 16,
        sends: 64,
    };
    assert_eq!(b.advance(599_999).unwrap().claims, 16);
    let fresh = b.advance(600_000).unwrap();
    assert_eq!(
        (fresh.clock, fresh.window, fresh.claims, fresh.sends),
        (600_000, 1, 0, 0)
    );
    let spent = Budget {
        claims: 16,
        sends: 64,
        ..fresh
    };
    for wall in [-1, 0, 599_999, 600_000] {
        let b = spent.advance(wall).unwrap();
        assert_eq!((b.clock, b.claims, b.sends), (600_000, 16, 64));
    }
    assert_eq!(spent.advance(3_599_999).unwrap().hour(), 0);
    let forward = spent.advance(3_600_000).unwrap();
    assert_eq!(forward.hour(), 1);
    assert_eq!(forward.advance(0).unwrap().hour(), 1);
    assert!(Budget { clock: -1, ..spent }.advance(0).is_err());
    assert!(
        Budget {
            claims: i64::MAX,
            ..spent
        }
        .charge(true)
        .is_err()
    );
    assert!(
        Budget {
            sends: i64::MAX,
            ..spent
        }
        .charge(false)
        .is_err()
    );
    assert!(spent.charge(true).is_err());
    assert!(spent.charge(false).is_err());
    let separate = Budget {
        claims: 16,
        sends: 0,
        ..spent
    }
    .charge(false)
    .unwrap();
    assert_eq!(separate.sends, 1);
    assert!(target_admission(0).is_ok());
    assert!(target_admission(1).is_ok());
    assert_eq!(target_admission(2).unwrap_err().code, 10);
    assert_eq!(target_admission(i64::MAX).unwrap_err().code, 11);
    assert_eq!(target_admission(-1).unwrap_err().code, 11);
    assert_eq!(checked_wall_ms(i64::MAX as u128).unwrap(), i64::MAX);
    assert_eq!(checked_wall_ms(i64::MAX as u128 + 1).unwrap_err().code, 11);
}
