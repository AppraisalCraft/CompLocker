#![cfg(not(target_arch = "wasm32"))]

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use complocker_core::{id::Id, vocabulary::ActorKind};
use complocker_store::Store;

#[test]
fn second_writer_waits_instead_of_failing() {
    let directory = std::env::temp_dir().join(format!("complocker-test-{}", Id::new_v7()));
    std::fs::create_dir(&directory).unwrap();
    let database = directory.join("locker.sqlite");
    let path = database.to_str().unwrap();
    let mut second = Store::open(path).unwrap();
    let actor = second.actor(ActorKind::User, "Owner").unwrap();

    let (locked_sender, locked_receiver) = mpsc::channel();
    let (attempt_sender, attempt_receiver) = mpsc::channel();
    thread::scope(|scope| {
        let writer = scope.spawn(move || {
            let mut first = Store::open(path).unwrap();
            first
                .write(&actor, |_| {
                    locked_sender.send(()).unwrap();
                    attempt_receiver.recv().unwrap();
                    thread::sleep(Duration::from_millis(300));
                    Ok(())
                })
                .unwrap();
        });
        locked_receiver.recv().unwrap();
        let started = Instant::now();
        attempt_sender.send(()).unwrap();
        second.write(&actor, |_| Ok(())).unwrap();
        assert!(started.elapsed() >= Duration::from_millis(250));
        writer.join().unwrap();
    });

    drop(second);
    std::fs::remove_dir_all(directory).unwrap();
}
