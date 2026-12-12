#![cfg(not(target_arch = "wasm32"))]
mod support;
use complocker_core::{input::*, problem::ProblemCode, vocabulary::ActorKind};
use complocker_store::{BatchOptions, ItemStatus, StoreError, UnverifiedFilter};
use serde_json::{Value, json};
use support::{fixture, problem, write};

#[test]
fn get_record_round_trips_the_written_shape() {
    let mut example = fixture();
    let property = example
        .store
        .get_record(Kind::Property, &example.property)
        .unwrap();
    let mut input = json!(PropertyInput::example());
    input["parent_property_id"] = property["parent_property_id"].clone();
    for (key, value) in input.as_object().unwrap() {
        assert_eq!(&property[key], value, "{key}");
    }
    assert_eq!(property["parcel_ids"], json!([example.parcel]));
    assert!(property["address_id"].is_string());
    for (kind, mut input) in [
        (Kind::Observation, json!(ObservationInput::example())),
        (Kind::Transfer, json!(NewTransfer::example())),
        (Kind::Assessment, json!(NewAssessment::example())),
        (Kind::Listing, json!(NewListing::example())),
        (
            Kind::OperatingStatement,
            json!(NewOperatingStatement::example()),
        ),
        (Kind::Sale, json!(NewSale::example())),
        (Kind::Lease, json!(NewLease::example())),
        (Kind::RentObservation, json!(NewRentObservation::example())),
    ] {
        input["property_id"] = json!(example.property);
        input["source"]["source_record_id"] = json!(example.source);
        if input.get("parcel_id").is_some() {
            input["parcel_id"] = json!(example.parcel);
        }
        for key in [
            "revision",
            "reset_review",
            "on_duplicate",
            "client_reference",
            "transfer_id",
            "listing_id",
            "statement_id",
        ] {
            if input.get(key).is_some() {
                input[key] = Value::Null;
            }
        }
        let results = example
            .store
            .intake_json(
                &example.actor,
                kind,
                std::slice::from_ref(&input),
                &BatchOptions::default(),
            )
            .unwrap();
        assert_eq!(
            results[0].status,
            ItemStatus::Created,
            "{kind}: {results:?}"
        );
        let id = results[0].id.unwrap();
        let mut record = example.store.get_record(kind, &id).unwrap();
        assert_eq!(record["id"], json!(id));
        assert_eq!(record["kind"], json!(kind));
        assert_eq!(record["revision"], 1);
        assert_eq!(record["review_status"], "unverified");
        if input.get("observation").is_some() {
            assert!(record["observation_id"].is_string());
        }
        for key in [
            "kind",
            "id",
            "revision",
            "review_status",
            "observation_id",
            "observation",
            "derived",
        ] {
            record.as_object_mut().unwrap().remove(key);
            input.as_object_mut().unwrap().remove(key);
        }
        assert_eq!(record, input, "{kind}");
        if kind == Kind::Observation {
            let owner = example.store.actor(ActorKind::User, "Owner").unwrap();
            example
                .store
                .verify_record(&owner, kind, &id, None, None)
                .unwrap();
            let patch = json!({"site":null,"features":[],"number_of_units_total":4});
            problem(
                example
                    .store
                    .update_record(&example.actor, kind, &id, 2, &patch, false),
                ProblemCode::InvalidValue,
                "reset_review",
            );
            let change = example
                .store
                .update_record(&example.actor, kind, &id, 2, &patch, true)
                .unwrap();
            assert!(change.review_reset);
            let observed = example.store.get_record(kind, &id).unwrap();
            assert_eq!(observed["features"], json!([]));
            assert_eq!(observed["number_of_units_total"], 4);
            assert!(observed["site"].is_null());
            assert_eq!(observed["structures"], input["structures"]);
        }
    }
}

#[test]
fn month_precision_date_reads_back_as_month() {
    let mut example = fixture();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({"close_date":"2024-06"}))
    )
    .unwrap();
    assert_eq!(
        example.store.get_record(Kind::Sale, &sale.id).unwrap()["close_date"],
        "2024-06"
    );
}

#[test]
fn update_merges_a_patch() {
    let mut example = fixture();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({
            "close_date":"2024","close_price":"100.00","remarks":"Note",
            "components":[{"kind":"other","amount":"10"}],
            "parties":[{"name":"Alice","kind":"person","role":"seller"}]
        }))
    )
    .unwrap();
    let update = example
        .store
        .update_record(
            &example.actor,
            Kind::Sale,
            &sale.id,
            1,
            &json!({"close_price":"12400000.00","remarks":null}),
            false,
        )
        .unwrap();
    assert_eq!(update.revision, 2);
    let record = example.store.get_record(Kind::Sale, &sale.id).unwrap();
    assert_eq!(record["close_price"], "12400000.00");
    assert_eq!(record["close_date"], "2024");
    assert!(record["remarks"].is_null());
    assert_eq!(
        example.read(
            "count(*) FROM change_log,json_each(patch)
                      WHERE table_name='sale' AND operation='update'"
        ),
        json!([2])
    );
    problem(
        example.store.update_record(
            &example.actor,
            Kind::Sale,
            &sale.id,
            2,
            &json!({"revision":null}),
            false,
        ),
        ProblemCode::UnknownField,
        "revision",
    );
    let Err(StoreError::Problems(issues)) = example.store.update_record(
        &example.actor,
        Kind::Sale,
        &sale.id,
        1,
        &json!({"remarks":"later"}),
        false,
    ) else {
        panic!()
    };
    assert_eq!(issues[0].code, ProblemCode::StaleRevision);
    assert_eq!(issues[0].path, "revision");
    assert_eq!(issues[0].received, Some(json!(2)));
    assert_eq!(
        issues[0].hint.as_deref(),
        Some("Read the record again and reapply the change.")
    );
    assert_eq!(example.read("count(*) FROM sale_component"), json!([1]));
    assert_eq!(example.read("count(*) FROM party_role"), json!([1]));
    example
        .store
        .update_record(
            &example.actor,
            Kind::Sale,
            &sale.id,
            2,
            &json!({"components":null,"parties":[]}),
            false,
        )
        .unwrap();
    assert_eq!(
        example.read("count(*) FROM sale_component WHERE deleted_at IS NULL"),
        json!([0])
    );
    assert_eq!(
        example.read("count(*) FROM party_role WHERE deleted_at IS NULL"),
        json!([0])
    );
}

#[test]
fn retract_cascades_and_respects_review() {
    let mut example = fixture();
    let owner = example.store.actor(ActorKind::User, "Owner").unwrap();
    let other = example.store.actor(ActorKind::Rest, "Intake").unwrap();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({
            "close_date":"2025",
            "components":[{"kind":"other","amount":"10"}],
            "parties":[{"name":"Alice","kind":"person","role":"seller"}]
        }))
    )
    .unwrap();
    assert!(
        example
            .store
            .retract_record(&other, Kind::Sale, &sale.id)
            .is_err()
    );
    example
        .store
        .retract_record(&example.actor, Kind::Sale, &sale.id)
        .unwrap();
    for table in ["sale", "sale_component", "party_role"] {
        assert_eq!(
            example.read(&format!("count(deleted_at) FROM {table}")),
            json!([1])
        );
    }
    assert!(matches!(
        example.store.get_record(Kind::Sale, &sale.id),
        Err(StoreError::Problems(issues)) if issues[0].code == ProblemCode::NotFound
    ));
    let sale = write!(
        example,
        write_sale,
        example.record(json!({"close_date":"2024"}))
    )
    .unwrap();
    example
        .store
        .verify_record(
            &owner,
            Kind::Sale,
            &sale.id,
            Some("document"),
            Some("Checked"),
        )
        .unwrap();
    assert_eq!(
        example.read("method,note FROM verification"),
        json!(["document", "Checked"])
    );
    assert!(matches!(
        example.store.retract_record(&example.actor, Kind::Sale, &sale.id),
        Err(StoreError::Problems(issues)) if issues[0].code == ProblemCode::InvalidValue
            && issues[0].path == "id"
            && issues[0].hint.as_deref() == Some("Only the owner can retract this record.")
    ));
    example
        .store
        .retract_record(&owner, Kind::Sale, &sale.id)
        .unwrap();
    assert_eq!(
        example.read("method,note,deleted_at FROM verification"),
        json!(["document", "Checked", null])
    );
    assert!(example.store.integrity_check().unwrap()[0].contains("verification"));
}

#[test]
fn mcp_actor_cannot_verify() {
    let mut example = fixture();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({"close_date":"2025"}))
    )
    .unwrap();
    for kind in [
        ActorKind::Mcp,
        ActorKind::Rest,
        ActorKind::Sync,
        ActorKind::Import,
        ActorKind::System,
    ] {
        let actor = example.store.actor(kind, "Intake").unwrap();
        assert!(matches!(
            example.store.verify_record(&actor, Kind::Sale, &sale.id, None, None),
            Err(StoreError::Problems(issues)) if issues[0].code == ProblemCode::ToolDisabled
        ));
    }
    assert_eq!(example.read("count(*) FROM verification"), json!([0]));
}

#[test]
fn list_unverified_filters() {
    let mut example = fixture();
    let owner = example.store.actor(ActorKind::User, "Owner").unwrap();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({
            "close_date":"2025",
            "source":{"source_record_id":example.source,"locator":"row 2"}
        }))
    )
    .unwrap();
    let mut second: NewSale = example.record(json!({"close_date":"2023"}));
    second.source.source_record_id = example.second;
    let second = example
        .store
        .write(&owner, |transaction| {
            transaction.write_sale(&second, OnDuplicate::Skip)
        })
        .unwrap();
    let mut filter = UnverifiedFilter {
        source_record_id: Some(example.source),
        ..Default::default()
    };
    let rows = example.store.list_unverified(&filter).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], json!(sale.id));
    assert_eq!(rows[0]["source_locator"], "row 2");
    assert_eq!(rows[0]["created_by"], "Intake");
    assert_eq!(rows[0]["review_status"], "unverified");
    filter.source_record_id = None;
    filter.created_by = Some(example.actor);
    filter.created_since = rows[0]["created_at"].as_i64();
    assert_eq!(example.store.list_unverified(&filter).unwrap(), rows);
    filter.created_since = Some(i64::MAX);
    assert!(example.store.list_unverified(&filter).unwrap().is_empty());
    example
        .store
        .verify_record(&owner, Kind::Sale, &second.id, None, None)
        .unwrap();
    assert_eq!(
        example.store.list_unverified(&Default::default()).unwrap(),
        rows
    );
    filter.limit = Some(101);
    assert!(example.store.list_unverified(&filter).is_err());
}

#[test]
fn unrelated_patch_keeps_observation_features_without_locator() {
    let mut example = fixture();
    let mut input = ObservationInput::example();
    input.property_id = example.property;
    input.source.source_record_id = example.source;
    input.source.locator = None;
    let observation = example
        .store
        .write(&example.actor, |transaction| {
            transaction.write_observation(&input, "")
        })
        .unwrap();
    let query = "count(*),count(deleted_at),sum(revision),group_concat(id) FROM feature";
    let before = example.read(query);
    assert!(before[0].as_i64().unwrap() > 0);
    example
        .store
        .update_record(
            &example.actor,
            Kind::Observation,
            &observation.id,
            1,
            &json!({"number_of_units_total":42}),
            false,
        )
        .unwrap();
    assert_eq!(example.read(query), before);
}

#[test]
fn patch_cannot_redirect_a_source_locator() {
    let mut example = fixture();
    let mut sales = Vec::new();
    for (locator, date) in [("first", "2024"), ("second", "2025")] {
        let input = example.record(json!({"close_date":date,"source":{"source_record_id":example.source,"locator":locator}}));
        sales.push(write!(example, write_sale, input).unwrap());
    }
    for (patch, path) in [
        (json!({"source":{"locator":"second"}}), "source.locator"),
        (
            json!({"source":{"source_record_id":example.second}}),
            "source.source_record_id",
        ),
    ] {
        problem(
            example
                .store
                .update_record(&example.actor, Kind::Sale, &sales[0].id, 1, &patch, false),
            ProblemCode::LocatorConflict,
            path,
        );
    }
    let record = example.store.get_record(Kind::Sale, &sales[0].id).unwrap();
    assert_eq!(record["source"]["locator"], "first");
    assert_eq!(record["revision"], 1);
}

#[test]
fn referenced_transfer_cannot_be_retracted_until_unlinked() {
    let mut example = fixture();
    let transfer = write!(
        example,
        write_transfer,
        example.record(json!({"instrument_type":"warranty_deed"}))
    )
    .unwrap();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({"transfer_id":transfer.id,"close_date":"2025"}))
    )
    .unwrap();
    let result = example
        .store
        .retract_record(&example.actor, Kind::Transfer, &transfer.id);
    assert!(
        matches!(result,Err(StoreError::Problems(ref issues)) if issues[0].code == ProblemCode::InvalidValue && issues[0].path == "id"),
        "{result:?}"
    );
    example
        .store
        .update_record(
            &example.actor,
            Kind::Sale,
            &sale.id,
            1,
            &json!({"transfer_id":null}),
            false,
        )
        .unwrap();
    example
        .store
        .retract_record(&example.actor, Kind::Transfer, &transfer.id)
        .unwrap();
}
