use std::{path::Path, process::Command};

use complocker::{
    ActorKind, Caller, Input, Locker, NewDocument, NewSale, OnDuplicate, PropertyInput,
    SessionScope, UnverifiedQuery,
};
use complocker_store::Store;
use serde_json::{Value, json};

fn run(path: &Path, arguments: &[&str], status: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_complocker"))
        .arg("--database")
        .arg(path)
        .args(arguments)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    String::from_utf8(if status == 0 {
        output.stdout
    } else {
        output.stderr
    })
    .unwrap()
}

#[test]
fn init_is_idempotent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    assert_eq!(
        run(&path, &["init"], 0),
        format!("Created {}\n", path.display())
    );
    assert_eq!(
        run(&path, &["init"], 0),
        format!("Already initialised {}\n", path.display())
    );
}

#[test]
fn check_reports_ok_on_fresh_database() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    assert_eq!(run(&path, &["check"], 0), "OK\n");
    assert_eq!(run(&path, &["rebuild"], 0), "Rebuilt 0 rows\n");
}

#[test]
fn verify_moves_a_record_out_of_unverified() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    let mut store = Store::open(path.to_str().unwrap()).unwrap();
    let actor = store.actor(ActorKind::Import, "county").unwrap();
    let (source, id) = store
        .write(&actor, |transaction| {
            let source = transaction.register_document(&NewDocument::example())?.id;
            let property = transaction
                .create_property(&PropertyInput::default())?
                .written
                .id;
            let sale: NewSale = serde_json::from_value(json!({
                "source":{"source_record_id":source}, "property_id":property,
                "currency":"USD", "close_date":"2025-03-14", "close_price":"258000.00"
            }))?;
            Ok((source, transaction.write_sale(&sale, OnDuplicate::Skip)?.id))
        })
        .unwrap();
    let mut locker = Locker::open(&path).unwrap();
    let session = UnverifiedQuery {
        session: Some(SessionScope::Current),
        ..Default::default()
    };
    assert_eq!(locker.list_unverified(&session).unwrap().count, 0);
    let mut caller = Caller {
        kind: ActorKind::Import,
        name: "county".into(),
        started_at: 0,
    };
    locker.set_caller(caller.clone()).unwrap();
    assert_eq!(locker.list_unverified(&session).unwrap().count, 1);
    caller.started_at = i64::MAX;
    locker.set_caller(caller).unwrap();
    assert_eq!(locker.list_unverified(&session).unwrap().count, 0);
    let id = id.to_string();
    for arguments in [
        &[
            "unverified",
            "--source",
            &source.to_string(),
            "--limit",
            "1",
        ][..],
        &["search", "--kind", "sale", "--from", "2025", "--to", "2025"],
    ] {
        let record: Value = serde_json::from_str(&run(&path, arguments, 0)).unwrap();
        assert_eq!(record["id"], id, "{record}");
    }
    assert_eq!(
        run(
            &path,
            &[
                "verify",
                "sale",
                &id,
                "--method",
                "phone",
                "--note",
                "Confirmed"
            ],
            0
        ),
        format!("Verified sale {id}\n")
    );
    assert_eq!(run(&path, &["unverified"], 0), "");
}

#[test]
fn field_add_refuses_a_rating() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    let add = |name, status| {
        run(
            &path,
            &[
                "field",
                "add",
                name,
                "--type",
                "text",
                "--label",
                "Reference",
                "--description",
                "Registry reference",
            ],
            status,
        )
    };
    assert!(add("sale.condition", 1).to_lowercase().contains("ratings"));
    assert_eq!(
        add("sale.registry_reference", 0),
        "Registered sale.registry_reference\n"
    );
}

#[test]
fn unknown_kind_is_a_usage_error() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    assert!(run(&path, &["verify", "nonsense", "x"], 2).contains("nonsense"));
    assert!(!path.exists());
}
