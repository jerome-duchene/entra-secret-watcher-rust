use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct FakeTask {
    running: AtomicUsize,
    max_concurrent: AtomicUsize,
    runs: AtomicUsize,
    fail: bool,
    /// Number of initial runs that fail before the task starts succeeding
    fail_first: usize,
}

#[async_trait]
impl ScanTask for FakeTask {
    async fn run(&self) -> Result<()> {
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(30)).await;
        self.running.fetch_sub(1, Ordering::SeqCst);
        let run = self.runs.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail || run <= self.fail_first { anyhow::bail!("boom") } else { Ok(()) }
    }
}

#[test]
fn invalid_cron_is_rejected() {
    assert!(ScanScheduler::new("nope", Arc::new(FakeTask::default()), false).is_err());
}

#[tokio::test]
async fn triggered_scans_never_overlap() {
    let task = Arc::new(FakeTask::default());
    let scheduler = ScanScheduler::new("0 8 * * *", task.clone(), false).unwrap();

    for _ in 0..3 {
        scheduler.trigger();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(task.runs.load(Ordering::SeqCst), 3);
    assert_eq!(task.max_concurrent.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failing_scan_does_not_break_the_scheduler() {
    let task = Arc::new(FakeTask { fail: true, ..Default::default() });
    let scheduler = ScanScheduler::new("0 8 * * *", task.clone(), false).unwrap();

    scheduler.trigger();
    scheduler.trigger();
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(task.runs.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn run_on_startup_scans_immediately() {
    let task = Arc::new(FakeTask::default());
    let scheduler = ScanScheduler::new("0 8 * * *", task.clone(), true).unwrap();

    let handle = tokio::spawn(scheduler.run());
    tokio::time::sleep(Duration::from_millis(150)).await;
    handle.abort();

    assert_eq!(task.runs.load(Ordering::SeqCst), 1);
}

const FAST: Backoff = Backoff { retries: 3, initial: Duration::from_millis(1), max: Duration::from_millis(4) };

#[tokio::test]
async fn failed_startup_scan_is_retried_until_it_succeeds() {
    let task = Arc::new(FakeTask { fail_first: 2, ..Default::default() });
    let scheduler = ScanScheduler::with_startup_backoff("0 0 1 1 *", task.clone(), true, FAST).unwrap();

    let handle = tokio::spawn(scheduler.run());
    tokio::time::sleep(Duration::from_millis(300)).await;
    handle.abort();

    assert_eq!(task.runs.load(Ordering::SeqCst), 3); // 2 failures + 1 success, then it waits for the cron
}

#[tokio::test]
async fn startup_scan_retries_are_bounded() {
    let task = Arc::new(FakeTask { fail: true, ..Default::default() });
    let scheduler = ScanScheduler::with_startup_backoff("0 0 1 1 *", task.clone(), true, FAST).unwrap();

    let handle = tokio::spawn(scheduler.run());
    tokio::time::sleep(Duration::from_millis(400)).await;
    handle.abort();

    assert_eq!(task.runs.load(Ordering::SeqCst), 4); // first attempt + 3 retries
}

#[tokio::test]
async fn without_run_on_startup_nothing_runs_before_the_schedule() {
    let task = Arc::new(FakeTask::default());
    // Far enough in the future that it cannot fire during the test
    let scheduler = ScanScheduler::new("0 0 1 1 *", task.clone(), false).unwrap();

    let handle = tokio::spawn(scheduler.run());
    tokio::time::sleep(Duration::from_millis(100)).await;
    handle.abort();

    assert_eq!(task.runs.load(Ordering::SeqCst), 0);
}
