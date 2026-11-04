use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

const FAST: Backoff = Backoff { retries: 3, initial: Duration::from_millis(1), max: Duration::from_millis(4) };

#[test]
fn delay_doubles_and_is_capped() {
    let backoff = Backoff { retries: 10, initial: Duration::from_secs(5), max: Duration::from_secs(60) };
    let delays: Vec<u64> = (0..6).map(|a| backoff.delay(a).as_secs()).collect();
    assert_eq!(delays, [5, 10, 20, 40, 60, 60]);
    assert_eq!(backoff.delay(500), Duration::from_secs(60));
}

#[tokio::test]
async fn retries_until_success() {
    let calls = AtomicU32::new(0);
    let result: Result<u32, String> = retry(
        "op",
        FAST,
        |_| true,
        || async {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            if n < 3 { Err("down".to_string()) } else { Ok(n) }
        },
    )
    .await;

    assert_eq!(result, Ok(3));
}

#[tokio::test]
async fn gives_up_after_the_configured_retries() {
    let calls = AtomicU32::new(0);
    let result: Result<(), String> = retry(
        "op",
        FAST,
        |_| true,
        || async {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("down".to_string())
        },
    )
    .await;

    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 4); // first attempt + 3 retries
}

#[tokio::test]
async fn non_transient_errors_are_not_retried() {
    let calls = AtomicU32::new(0);
    let result: Result<(), String> = retry(
        "op",
        FAST,
        |e: &String| e != "fatal",
        || async {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("fatal".to_string())
        },
    )
    .await;

    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
