use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use kelvin_engine::sim::worker::{Limits, Request, Stop};
use serde_json::json;

#[path = "common/sim.rs"]
mod sim;
#[path = "common/watch.rs"]
mod watch;

use sim::*;
use watch::{WORKER_IS_GONE_WITHIN, WorkerWatch};

#[test]
fn contract_the_worker_process_is_gone_after_a_cancel_and_after_the_deadline() {
    let (engine, folder) = project("end", "sim-divider");
    let request = Request::of(&engine, "probe.hang", json!({})).unwrap();
    let cancel = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| {
            let said = run(&request, &folder, limits(), &|| cancel.load(Ordering::Relaxed));
            (said, Instant::now())
        });
        let worker = WorkerWatch::of_the_running_worker();
        std::thread::sleep(Duration::from_secs(1));
        assert!(worker.still_runs());
        let asked = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        let (said, answered) = running.join().unwrap();
        let ended = worker.ended_since(asked);
        println!("cancel: answered after {:?}, process gone after {ended:?}", answered - asked);
        assert_eq!(said, Err(Stop::Cancelled));
        assert!(answered - asked < Duration::from_secs(1) && ended < WORKER_IS_GONE_WITHIN);
    });

    let whole_call = Duration::from_secs(12);
    let limits = Limits::from_now(whole_call, 2048 * MB);
    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    std::thread::scope(|scope| {
        let running = scope.spawn(|| (run(&request, &folder, limits, &|| false), started.elapsed()));
        let worker = WorkerWatch::of_the_running_worker();
        let (said, answered) = running.join().unwrap();
        let ended = worker.ended_since(started);
        println!("deadline of {whole_call:?}, 2 s of it before the start: answered after {answered:?}, process gone after {ended:?}");
        assert!(matches!(&said, Err(Stop::Broken(why)) if why.contains("did not finish within 12 s")), "{said:?}");
        assert!(answered >= whole_call && answered < whole_call + Duration::from_secs(1), "the time before the start counts: {answered:?}");
        assert!(ended < whole_call + WORKER_IS_GONE_WITHIN);
    });
}
