use complocker::{ActorKind, AttributeDefinition, Error, Id, Input, Kind, Locker, ProblemCode};

#[test]
fn open_acts_as_the_user() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    for created in [true, false] {
        let locker = Locker::open(&path).unwrap();
        assert_eq!(locker.was_created(), created);
        assert_eq!(locker.caller().kind, ActorKind::User);
        assert_eq!(locker.caller().name, "owner");
    }
}

fn field(key: &str) -> AttributeDefinition {
    AttributeDefinition {
        applies_to: "sale".into(),
        key: key.into(),
        value_type: "text".into(),
        allowed: vec![],
        description: "Registry reference".into(),
        example: "Q-15".into(),
    }
}

#[test]
fn acting_as_changes_who_writes() {
    let mut locker = Locker::open_in_memory()
        .unwrap()
        .acting_as(ActorKind::Import, "county-loader")
        .unwrap();
    locker
        .define_attribute(&field("sale.registry_reference"))
        .unwrap();
    assert_eq!(locker.caller().kind, ActorKind::Import);
    assert_eq!(locker.caller().name, "county-loader");
    assert!(
        locker
            .catalog()
            .attribute("sale", "sale.registry_reference")
            .is_some()
    );
}

#[test]
fn automated_callers_cannot_verify() {
    let mut locker = Locker::open_in_memory()
        .unwrap()
        .acting_as(ActorKind::Mcp, "mcp:test")
        .unwrap();
    let error = locker
        .verify_record(Kind::Sale, &Id::new_v7(), None, None)
        .unwrap_err();
    assert!(matches!(error, Error::Problems(_)));
    assert_eq!(error.problems().len(), 1);
    assert_eq!(error.problems()[0].code, ProblemCode::ToolDisabled);
    assert_eq!(error.problems()[0].path, "");
}

#[test]
fn store_errors_become_problems() {
    let mut locker = Locker::open_in_memory().unwrap();
    let error = locker
        .define_attribute(&field("sale.condition"))
        .unwrap_err();
    assert!(matches!(error, Error::Problems(_)));
    assert_eq!(error.problems()[0].code, ProblemCode::NotAFact);
    assert!(Error::Database("locked".into()).problems().is_empty());
}

#[test]
fn inputs_are_available_from_the_public_library() {
    fn check<T: Input>() {
        assert!(T::example().check().is_empty());
    }
    check::<complocker::NewDocument>();
    check::<complocker::PropertyInput>();
    check::<complocker::ObservationInput>();
    check::<complocker::NewSale>();
    check::<complocker::NewLease>();
    check::<complocker::NewListing>();
    check::<complocker::NewRentObservation>();
    check::<complocker::NewOperatingStatement>();
    check::<complocker::NewTransfer>();
    check::<complocker::NewAssessment>();
    let _ = complocker::PropertyQuery::default();
    let _ = complocker::BatchOptions::default();
    let _ = complocker::SearchQuery::default();
    let _ = complocker::UnverifiedQuery::default();
}

#[test]
fn settings_reject_unrecognized_keys() {
    let mut locker = Locker::open_in_memory().unwrap();
    for key in [
        "mcp.enabled",
        "rest.enabled",
        "remote.writes",
        "remote.tool.list_unverified",
    ] {
        locker.set_setting(key, false).unwrap();
    }
    for key in [
        "replica_id",
        "remote.tool.verify_record",
        "remote.tool.unknown",
    ] {
        assert_eq!(
            locker.set_setting(key, false).unwrap_err().problems()[0].code,
            ProblemCode::InvalidValue
        );
    }
}

#[test]
fn dispatch_sees_fields_registered_by_another_connection() {
    use complocker::{Caller, Dispatcher};
    use serde_json::json;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    let mut dispatcher = Dispatcher::new(Locker::open(&path).unwrap());
    let mut owner = Locker::open(&path).unwrap();
    let caller = Caller {
        kind: ActorKind::Mcp,
        name: "mcp:test".into(),
        started_at: 0,
    };
    owner
        .define_attribute(&field("sale.registry_reference"))
        .unwrap();
    let reply = dispatcher.call(&caller, "describe_fields", &json!({"kind":"sale"}));
    assert!(
        reply.body["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["key"] == "sale.registry_reference")
    );

    owner
        .define_attribute(&AttributeDefinition {
            applies_to: "address".into(),
            ..field("address.block_code")
        })
        .unwrap();
    let reply = dispatcher.call(&caller, "upsert_property", &json!({
        "name":"Midtown Tower", "address":{"attributes":{"address.block_code":"A"}}, "dry_run":true
    }));
    assert_eq!(reply.body["status"], "valid", "{}", reply.body);
}

#[test]
fn dispatch_reads_do_not_register_clients_or_reuse_another_identity() {
    use complocker::{Caller, Dispatcher};
    use complocker_store::Store;
    use serde_json::json;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    let mut dispatcher = Dispatcher::new(Locker::open(&path).unwrap());
    let mut observer = Store::open(path.to_str().unwrap()).unwrap();
    dispatcher
        .locker()
        .set_setting("remote.writes", false)
        .unwrap();
    for kind in [ActorKind::Mcp, ActorKind::Rest, ActorKind::Import] {
        let caller = Caller {
            kind,
            name: format!("{kind}:reader"),
            started_at: 0,
        };
        assert!(
            !dispatcher
                .call(&caller, "describe_schema", &json!({}))
                .is_error
        );
        let reply = dispatcher.call(&caller, "list_unverified", &json!({"session":"current"}));
        assert_eq!(reply.body["count"], 0);
        assert!(
            dispatcher
                .call(
                    &caller,
                    "list_unverified",
                    &json!({"session":"current","limit":0})
                )
                .is_error
        );
        assert!(observer.find_actor(kind, &caller.name).unwrap().is_none());
        assert_eq!(dispatcher.locker().caller().kind, ActorKind::User);
    }
}

#[test]
fn dispatched_writes_restore_the_embedding_caller() {
    use complocker::{Caller, Dispatcher};
    use serde_json::json;

    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    let client = Caller {
        kind: ActorKind::Mcp,
        name: "mcp:test".into(),
        started_at: 0,
    };
    for name in ["owner", "other-owner"] {
        dispatcher
            .locker()
            .set_caller(Caller {
                kind: ActorKind::User,
                name: name.into(),
                started_at: 42,
            })
            .unwrap();
        for (arguments, error) in [
            (json!({"name":name}), false),
            (json!({"unknown":true}), true),
        ] {
            let reply = dispatcher.call(&client, "upsert_property", &arguments);
            assert_eq!(reply.is_error, error, "{}", reply.body);
            let original = dispatcher.locker().caller();
            assert_eq!(original.name, name);
            assert_eq!(original.started_at, 42);
            assert_eq!(original.kind, ActorKind::User);
        }
    }
}
