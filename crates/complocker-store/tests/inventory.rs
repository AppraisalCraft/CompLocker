#![cfg(not(target_arch = "wasm32"))]
mod support;
use complocker_core::{
    catalog::AttributeDefinition,
    date::PartialDate,
    input::*,
    vocabulary::{PriceBasis, RentBasis, RentPeriod, SaleStatus},
};
use complocker_store::WriteStatus::*;
use diesel::{
    prelude::*,
    sql_types::{BigInt, Nullable, Text},
};
use serde_json::{from_value, json};
use support::{fixture, write};

const INGESTIBLE: &[&str] = &[
    "source_record",
    "property",
    "address",
    "property_address",
    "parcel",
    "property_parcel",
    "identifier",
    "structure",
    "space",
    "party",
    "observation",
    "site_state",
    "structure_state",
    "space_state",
    "feature",
    "transfer",
    "assessment",
    "listing",
    "listing_event",
    "operating_statement",
    "statement_line",
    "sale_portfolio",
    "sale",
    "sale_component",
    "lease",
    "lease_term",
    "rent_observation",
    "party_role",
    "citation",
];
const MANAGED: &[&str] = &[
    "locker",
    "area",
    "actor",
    "source",
    "artifact",
    "artifact_link",
    "verification",
    "field_definition",
    "change_log",
];
const EXCLUDED: &[&str] = &[
    "deleted_at",
    "origin_id",
    "merged_into_id", // Lifecycle metadata.
    "source_record.external_id",
    "source_record.url",
    "source_record.payload",
    "source_record.artifact_id",
    "source_record.confidence",
    "source_record.supersedes_id",
    "source_record.source_modified_at", // Other capture methods.
    "property_address.valid_from_date",
    "property_address.valid_to_date",
    "property_parcel.valid_from_date",
    "property_parcel.valid_to_date", // Set when a link ends.
    "citation.field",                // Supporting evidence cites the whole record.
];
#[derive(QueryableByName)]
struct Column {
    #[diesel(sql_type=Text)]
    name: String,
    #[diesel(sql_type=Nullable<Text>)]
    default_value: Option<String>,
}
#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type=BigInt)]
    total: i64,
}

#[test]
fn every_ingestible_column_is_written_by_an_example() {
    let mut example = fixture();
    for kind in [
        "space",
        "assessment",
        "listing",
        "rent_observation",
        "operating_statement",
        "transfer",
    ] {
        example
            .store
            .write(&example.actor, |transaction| {
                transaction.define_attribute(&AttributeDefinition {
                    applies_to: kind.into(),
                    key: format!("{kind}.report_section"),
                    value_type: "text".into(),
                    allowed: vec![],
                    description: "Source section".into(),
                    example: json!("A"),
                })
            })
            .unwrap();
    }
    macro_rules! record {
        ($kind:ty) => {{
            let mut input = <$kind>::example();
            input.source.source_record_id = example.source;
            input.property_id = example.property.into();
            input.on_duplicate = None;
            if input.attributes.is_empty() {
                input
                    .attributes
                    .insert(format!("{}.report_section", <$kind>::KIND), json!("A"));
            }
            input
        }};
    }
    let mut observation = ObservationInput::example();
    observation.property_id = example.property;
    observation.source.source_record_id = example.source;
    observation.facts.as_of_date = Some(PartialDate::parse("2025-01").unwrap());
    observation.facts.structures[0].ordinal = 2;
    observation.facts.spaces[0].structure_ordinal = Some(2);
    observation.facts.spaces[0]
        .attributes
        .insert("space.report_section".into(), json!("A"));
    observation
        .facts
        .features
        .push(observation.facts.features[0].clone());
    example
        .store
        .write(&example.actor, |transaction| {
            transaction.write_observation(&observation, "")
        })
        .unwrap();
    let mut transfer = record!(NewTransfer);
    transfer.parcel_id = Some(example.parcel);
    let transfer_id = write!(example, write_transfer, transfer).unwrap().id;
    let original = transfer.clone();
    transfer.document_number = None;
    transfer.source.locator = None;
    write!(example, write_transfer, transfer, OnDuplicate::Create).unwrap();
    let mut assessment = record!(NewAssessment);
    assessment.parcel_id = Some(example.parcel);
    write!(example, write_assessment, assessment).unwrap();
    let mut statement = record!(NewOperatingStatement);
    statement.period_months = 6;
    statement.is_annualized = true;
    statement.lines.as_mut().unwrap()[0].sort_order = 2;
    let statement_id = write!(example, write_operating_statement, statement)
        .unwrap()
        .id;
    let mut listing = record!(NewListing);
    listing.on_market_date = Some(PartialDate::parse("2025-01").unwrap());
    let listing_id = write!(example, write_listing, listing).unwrap().id;
    listing.source.locator = Some("lease listing".into());
    listing.asking_rent = Some(
        from_value(json!({"amount":"28","maximum":"32","basis":"per_square_foot","period":"year"}))
            .unwrap(),
    );
    write!(example, write_listing, listing, OnDuplicate::Create).unwrap();
    let mut lease = record!(NewLease);
    lease.commencement_date = Some(PartialDate::parse("2025-01").unwrap());
    write!(example, write_lease, lease).unwrap();
    let mut rent = record!(NewRentObservation);
    rent.rate.basis = RentBasis::PerSquareFoot;
    rent.rate.period = RentPeriod::Year;
    write!(example, write_rent_observation, rent).unwrap();
    let mut sale = record!(NewSale);
    sale.transfer_id = Some(transfer_id);
    sale.listing_id = Some(listing_id);
    sale.statement_id = Some(statement_id);
    sale.close_date = Some(PartialDate::parse("2025-03").unwrap());
    sale.purchase_contract_date = Some(PartialDate::parse("2025-02").unwrap());
    sale.price_basis = PriceBasis::Allocated;
    let first = write!(example, write_sale, sale).unwrap();
    assert_eq!(first.revision, 1);
    macro_rules! replay {
        ($method:ident, $input:ident) => {{
            let replay = write!(example, $method, $input).unwrap();
            assert_eq!(replay.status, SkippedDuplicate);
            assert!(replay.notes.is_empty());
        }};
    }
    let changes = example.read("count(*) FROM change_log");
    replay!(write_sale, sale);
    replay!(write_lease, lease);
    replay!(write_listing, listing);
    replay!(write_operating_statement, statement);
    replay!(write_rent_observation, rent);
    replay!(write_assessment, assessment);
    replay!(write_transfer, original);
    assert_eq!(example.read("count(*) FROM change_log"), changes);
    let mut copy = sale.clone();
    copy.source.source_record_id = example.second;
    assert!(write!(example, write_sale, copy).unwrap().cited);
    sale.status = SaleStatus::InContract;
    sale.revision = Some(1);
    let updated = write!(example, write_sale, sale, OnDuplicate::Update).unwrap();
    assert_eq!((updated.status, updated.revision), (Updated, 2));
    assert_eq!(example.read("revision FROM sale"), json!([2]));
    let mut missing = vec![];
    let connection = &mut example.connection;
    let total = diesel::sql_query(
        "SELECT count(*) AS total FROM pragma_table_list
         WHERE schema='main' AND type='table' AND name NOT LIKE 'sqlite_%'
         AND name NOT IN ('__diesel_schema_migrations','local_metadata','comparable_index','property_location_key','resolved_state')"
    ).get_result::<Count>(connection).unwrap().total;
    assert_eq!(total as usize, INGESTIBLE.len() + MANAGED.len());
    for table in INGESTIBLE.iter().chain(MANAGED) {
        let columns = diesel::sql_query(format!(
            "SELECT name,dflt_value AS default_value FROM pragma_table_info('{table}')"
        ))
        .load::<Column>(connection)
        .unwrap();
        assert!(!columns.is_empty(), "{table}");
        if MANAGED.contains(table) {
            continue;
        }
        for column in columns {
            let name = column.name;
            let path = format!("{table}.{name}");
            if EXCLUDED.contains(&name.as_str()) || EXCLUDED.contains(&path.as_str()) {
                continue;
            }
            let condition = match (*table, name.as_str()) {
                ("sale", "revision") => "revision=2".into(),
                (_, "revision") => "revision=1".into(),
                (_, "review_status") => "review_status='unverified'".into(),
                ("property_address", "role") => "role='situs'".into(),
                ("citation", "role") => "role='supporting'".into(),
                _ => format!(
                    "\"{name}\" IS NOT NULL AND \"{name}\" IS NOT {}",
                    column.default_value.as_deref().unwrap_or("NULL")
                ),
            };
            if diesel::sql_query(format!(
                "SELECT count(*) AS total FROM {table} WHERE {condition}"
            ))
            .get_result::<Count>(connection)
            .unwrap()
            .total
                == 0
            {
                missing.push(path);
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}
