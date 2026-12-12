#![cfg(not(target_arch = "wasm32"))]
mod support;
use complocker_core::input::{Kind, OnDuplicate};
use diesel::{prelude::*, sql_types::Text};
use serde_json::json;
use support::{fixture, write};

#[test]
fn fresh_and_retracted_data_is_clean() {
    let mut example = fixture();
    let sale = write!(
        example,
        write_sale,
        example.record(json!({
            "close_date":"2025",
            "parties":[{"kind":"person","name":"Alice","role":"seller"}]
        }))
    )
    .unwrap();
    assert_eq!(
        example.store.integrity_check().unwrap(),
        Vec::<String>::new()
    );
    example
        .store
        .retract_record(&example.actor, Kind::Sale, &sale.id)
        .unwrap();
    assert_eq!(
        example.store.integrity_check().unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn dangling_polymorphic_link_is_found() {
    let mut example = fixture();
    diesel::sql_query(
        "INSERT INTO identifier(id,locker_id,created_at,updated_at,subject_kind,subject_id,
                                scheme,value,value_normalized)
         VALUES('broken',?,1,1,'property','missing','sample','A','A')",
    )
    .bind::<Text, _>(example.store.locker_id().to_string())
    .execute(&mut example.connection)
    .unwrap();
    assert_eq!(
        example.read("count(*) FROM identifier WHERE id='broken'"),
        json!([1])
    );
    let lines = example.store.integrity_check().unwrap();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("identifier") && lines[0].contains("missing"));
    diesel::sql_query(
        "INSERT INTO locker(id,kind,name,created_at,updated_at)
                       VALUES('other','personal','Other',1,1)",
    )
    .execute(&mut example.connection)
    .unwrap();
    diesel::sql_query("UPDATE property SET locker_id='other' WHERE id=?")
        .bind::<Text, _>(example.property.to_string())
        .execute(&mut example.connection)
        .unwrap();
    assert!(matches!(
        example.store.get_record(Kind::Property,&example.property),
        Err(complocker_store::StoreError::Problems(issues))
            if issues[0].code==complocker_core::problem::ProblemCode::NotFound
    ));
    let lines = example.store.integrity_check().unwrap();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("property_address") && line.contains("another locker"))
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("property_parcel") && line.contains("another locker"))
    );
}
