use complocker::{ActorKind, Caller, Dispatcher, Locker, ToolReply};
use complocker_core::data_dictionary::NOTICE;
use serde_json::{Value, json};

fn request(arguments: Value) -> ToolReply {
    Dispatcher::new(Locker::open_in_memory().unwrap()).call(
        &Caller {
            kind: ActorKind::Mcp,
            name: "mcp:example-agent".into(),
            started_at: 0,
        },
        "map_source_fields",
        &arguments,
    )
}

#[track_caller]
fn map(arguments: Value) -> Value {
    let reply = request(arguments);
    assert!(!reply.is_error, "{}", reply.body);
    reply.body
}

fn mapping<'a>(body: &'a Value, header: &str) -> &'a Value {
    body["mappings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["header"] == header)
        .unwrap_or_else(|| panic!("missing {header}"))
}

fn single<'a>(body: &'a Value, header: &str) -> &'a Value {
    let matches = mapping(body, header)["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 1, "{header}");
    &matches[0]
}

#[test]
fn dictionary_names_and_synonyms_map_to_fields() {
    let fields = [
        ("ClosePrice", "close_price"),
        ("Sold Price", "close_price"),
        ("LivingArea", "observation.structures[].living_area"),
        ("BedroomsTotal", "observation.structures[].bedrooms_total"),
        (
            "BathroomsThreeQuarter",
            "observation.structures[].bathrooms_three_quarter",
        ),
        ("StandardStatus", "standard_status"),
        ("SubdivisionName", "observation.subdivision_name"),
        ("LotSizeArea", "observation.site.lot_size_area"),
    ];
    let body = map(
        json!({"headers":fields.map(|(header,_)|header),"record_type":"sale","property_type":"Residential Lease"}),
    );
    for (header, path) in fields {
        assert_eq!(single(&body, header)["field"], path);
    }
    assert_eq!(single(&body, "ClosePrice")["tool"], "record_sales");
    assert_eq!(single(&body, "ClosePrice")["transform"], "money");
    assert_eq!(single(&body, "LivingArea")["transform"], "area");
    assert_eq!(single(&body, "StandardStatus")["kind"], "listing");
    assert_eq!(single(&body, "StandardStatus")["transform"], "lookup");
}

#[test]
fn close_price_on_a_lease_maps_to_rent_never_close_price() {
    for mut arguments in [
        json!({"record_type":"lease"}),
        json!({"property_type":"Residential Lease"}),
    ] {
        arguments["headers"] = json!(["ClosePrice", "ListPrice"]);
        let body = map(arguments);
        assert_eq!(single(&body, "ClosePrice")["kind"], "lease");
        assert_eq!(single(&body, "ClosePrice")["field"], "rent");
        assert_eq!(single(&body, "ListPrice")["kind"], "listing");
        assert_eq!(single(&body, "ListPrice")["field"], "asking_rent");
    }
    let body = map(json!({"headers":["ClosePrice"]}));
    let matches = mapping(&body, "ClosePrice")["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    for (entry, (kind, path)) in matches
        .iter()
        .zip([("sale", "close_price"), ("lease", "rent")])
    {
        assert_eq!(entry["kind"], kind);
        assert_eq!(entry["when"], kind);
        assert_eq!(entry["field"], path);
    }
    assert!(request(json!({"headers":["ClosePrice"],"record_type":"always"})).is_error);
}

#[test]
fn opinion_and_remark_headings_are_flagged() {
    let body = map(
        json!({"headers":["View","YearBuiltEffective","BedroomsPossible","WalkScore","BuildingClass","PublicRemarks"]}),
    );
    for header in [
        "View",
        "YearBuiltEffective",
        "BedroomsPossible",
        "WalkScore",
        "BuildingClass",
    ] {
        let entry = mapping(&body, header);
        assert_eq!(entry["not_a_fact"], true);
        assert_eq!(entry["matches"], json!([]));
    }
    let remarks = mapping(&body, "PublicRemarks");
    assert_eq!(remarks["not_stored"], true);
    assert!(
        remarks["note"]
            .as_str()
            .unwrap()
            .contains("Source remarks are not stored")
    );
}

#[test]
fn identifiers_map_to_identifier_schemes() {
    let body = map(json!({"headers":["ListingKey","UniversalParcelId","UniversalPropertyId"]}));
    for (header, kind, tool, path, scheme) in [
        (
            "ListingKey",
            "listing",
            "record_listings",
            "identifiers[]",
            "reso_listing_key",
        ),
        (
            "UniversalParcelId",
            "property",
            "upsert_property",
            "parcel.identifiers[]",
            "universal_parcel_id",
        ),
        (
            "UniversalPropertyId",
            "property",
            "upsert_property",
            "identifiers[]",
            "universal_property_id",
        ),
    ] {
        let entry = single(&body, header);
        assert_eq!(entry["kind"], kind);
        assert_eq!(entry["tool"], tool);
        assert_eq!(entry["field"], path);
        assert!(entry["note"].as_str().unwrap().contains(scheme));
    }
}

#[test]
fn unknown_headings_are_listed_not_refused() {
    let body = map(json!({"headers":["Agent Hair Color"]}));
    assert_eq!(body["unmatched"], json!(["Agent Hair Color"]));
    assert_eq!(body["mappings"], json!([]));
}

#[test]
fn map_source_fields_maps_simulated_mls_export_headers() {
    let golden: Value = serde_json::from_str(include_str!(
        "../../../fixtures/mls/residential-export.expected-mapping.json"
    ))
    .unwrap();
    let mut arguments = golden["arguments"].clone();
    assert_eq!(arguments["headers"].as_array().unwrap().len(), 26);
    assert_eq!(arguments.as_object().unwrap().len(), 1);
    let mut body = map(arguments.clone());
    assert_eq!(
        body.as_object_mut().unwrap().remove("notice"),
        Some(json!(NOTICE))
    );
    assert_eq!(body, golden["reply"]);
    assert_eq!(body["mappings"].as_array().unwrap().len(), 25);
    assert_eq!(body["unmatched"], json!(["Open House Flag"]));
    assert_eq!(body["standard"], "reso_data_dictionary");
    let sold = single(&body, "Sold Price");
    assert_eq!(sold["tool"], "record_sales");
    assert_eq!(sold["field"], "close_price");
    assert_eq!(sold["when"], "sale");
    assert_eq!(single(&body, "SqFt"), single(&body, "LivingArea"));
    for (header, path) in [
        ("SqFt", "observation.structures[].living_area"),
        ("Baths Full", "observation.structures[].bathrooms_full"),
        ("Lot Acres", "observation.site.lot_size_area"),
        ("DOM", "days_on_market"),
    ] {
        assert_eq!(single(&body, header)["field"], path);
    }
    assert_eq!(mapping(&body, "View")["not_a_fact"], true);
    assert_eq!(mapping(&body, "View")["matches"], json!([]));
    assert_eq!(mapping(&body, "PropertyCondition")["not_a_fact"], false);
    assert!(
        single(&body, "PropertyCondition")["note"]
            .as_str()
            .unwrap()
            .contains("Fixer")
    );
    arguments["property_type"] = json!("Residential Lease");
    let lease = map(arguments);
    for (header, path) in [
        ("ClosePrice", "rent"),
        ("CloseDate", "execution_date"),
        ("ListPrice", "asking_rent"),
    ] {
        let matches = mapping(&body, header)["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0]["when"], "sale");
        assert_eq!(matches[1]["when"], "lease");
        assert_eq!(matches[1]["fit"], "lossy");
        assert_eq!(single(&lease, header)["field"], path);
    }
}

#[test]
fn reply_carries_the_notice_and_no_claims() {
    let mut body = map(json!({"headers":["ClosePrice","View"]}));
    assert_eq!(
        body.as_object_mut().unwrap().remove("notice"),
        Some(json!(NOTICE))
    );
    let text = body.to_string().to_lowercase();
    for claim in ["compliant", "compatible", "certified"] {
        assert!(!text.contains(claim));
    }
}

#[test]
fn too_many_headers_is_rejected() {
    let reply = request(json!({"headers":vec!["City";501]}));
    assert!(reply.is_error);
    let problem = &reply.body["problems"][0];
    assert_eq!(problem["code"], "invalid_value");
    assert_eq!(problem["path"], "headers");
    assert_eq!(
        map(json!({"headers":vec!["City";500]}))["mappings"]
            .as_array()
            .unwrap()
            .len(),
        500
    );
}

#[test]
fn export_labels_preserve_units_and_ambiguous_headings() {
    let fields = [
        ("MLS #", "identifiers[]"),
        ("Closing Date", "close_date"),
        ("Beds", "observation.structures[].bedrooms_total"),
        ("Acres", "observation.site.lot_size_area"),
        ("Lot Size SqFt", "observation.site.lot_size_area"),
        ("Garage Capacity", "observation.features[]"),
    ];
    let mut headers = fields.map(|(header, _)| header).to_vec();
    headers.extend(["Baths", "GLA", "ModificationTimestamp"]);
    let body = map(json!({"headers":headers, "record_type":"sale"}));
    for (header, field) in fields {
        assert_eq!(single(&body, header)["field"], field);
    }
    assert_eq!(
        body["unmatched"],
        json!(["Baths", "GLA", "ModificationTimestamp"])
    );
    for (header, unit) in [("Acres", "acres"), ("Lot Size SqFt", "square feet")] {
        assert!(
            single(&body, header)["note"]
                .as_str()
                .unwrap()
                .contains(&format!("unit is {unit}."))
        );
    }
    let lease = map(json!({"headers":["Closing Date"], "record_type":"lease"}));
    assert_eq!(single(&lease, "Closing Date")["field"], "execution_date");
    assert_eq!(single(&lease, "Closing Date")["fit"], "lossy");
}
