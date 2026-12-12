use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    process::Command,
};

#[path = "support/client.rs"]
mod client;
#[path = "support/mls_fixture.rs"]
mod mls_fixture;
#[path = "support/pdf_fixture.rs"]
mod pdf_fixture;
use client::Client;

const GOLDEN: &str = include_str!("fixtures/sale_comparables.golden.txt");
const PDF: &str = "tests/fixtures/sale_comparables.pdf";
const EXPORT: &str = "../../fixtures/mls/residential-export.csv";

fn mapping() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/mls/residential-export.expected-mapping.json"
    ))
    .unwrap()
}

fn normalized(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

#[test]
fn pdf_fixture_is_a_pdf_and_matches_the_golden_text() {
    let bytes = fs::read(PDF).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert_eq!(
        normalized(&pdf_fixture::extract_text(&bytes)),
        normalized(GOLDEN)
    );
    assert_eq!(
        bytes,
        pdf_fixture::write_text_pdf(&GOLDEN.lines().collect::<Vec<_>>())
    );
}

#[test]
#[ignore]
fn regenerate_sale_comparables_pdf() {
    fs::write(
        PDF,
        pdf_fixture::write_text_pdf(&GOLDEN.lines().collect::<Vec<_>>()),
    )
    .unwrap();
}

#[test]
fn residential_export_fixture_matches_the_generator() {
    let bytes = fs::read(EXPORT).unwrap();
    assert_eq!(bytes, mls_fixture::residential_export());
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    assert_eq!(
        json!(reader.headers().unwrap().iter().collect::<Vec<_>>()),
        mapping()["arguments"]["headers"]
    );
    let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows.len(), 25);
    assert_eq!(&rows[0][9], "$425,000");
    assert_eq!(&rows[0][19], "Forced Air;Heat Pump");
    assert_eq!(rows[3], rows[0]);
    let mut streets = HashSet::new();
    for (index, (row, expected)) in rows.iter().zip(mls_fixture::rows()).enumerate() {
        assert_eq!(row.len(), 26);
        assert!(row.iter().eq(expected));
        assert!(row.iter().all(|cell| !cell.to_lowercase().contains("reso")));
        assert_eq!(
            &row[0],
            format!("TST-{:05}", if index == 3 { 10002 } else { 10002 + index })
        );
        assert_eq!(&row[5], "Marlowe Springs");
        assert!((39990..=39999).contains(&row[6].parse::<u32>().unwrap()));
        assert!(matches!(&row[25], "Y" | "N"));
        assert_eq!(streets.insert(&row[4]), index != 3);
    }
}

#[test]
#[ignore]
fn regenerate_residential_export_csv() {
    mls_fixture::write_residential_export(Path::new(EXPORT));
}

fn register(
    client: &mut Client,
    name: &str,
    media: &str,
    bytes: &[u8],
    kind: &str,
    source: &str,
) -> Value {
    let hash = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let reply = client.ok(
        "register_source_document",
        json!({
            "file_name":name, "media_type":media, "sha256":hash,
            "byte_length":bytes.len(), "source_kind":kind, "source_name":source
        }),
    );
    assert_eq!(reply["status"], "created");
    reply["source_record_id"].clone()
}

fn check(database: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_complocker"))
        .arg("--database")
        .arg(database)
        .arg("check")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "OK");
}

fn remove_opinions(records: &mut [Value], result: &Value) {
    for issue in result["problems"].as_array().unwrap() {
        if issue["code"] == "non_standard_value" {
            continue;
        }
        assert_eq!(issue["code"], "not_a_fact");
        let path = issue["path"]
            .as_str()
            .unwrap()
            .replace('[', ".")
            .replace(']', "");
        let mut parts = path.split('.');
        assert_eq!(parts.next(), Some("records"));
        let mut target = &mut records[parts.next().unwrap().parse::<usize>().unwrap()];
        let key = parts.next_back().unwrap();
        for part in parts {
            target = if let Ok(index) = part.parse::<usize>() {
                &mut target[index]
            } else {
                &mut target[part]
            };
        }
        assert!(target.as_object_mut().unwrap().remove(key).is_some());
    }
}

#[track_caller]
fn issue<'a>(record: &'a Value, code: &str, path: &str) -> &'a Value {
    record["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|problem| problem["code"] == code && problem["path"] == path)
        .unwrap_or_else(|| panic!("missing {code} at {path}: {record}"))
}

fn number(value: &str) -> u32 {
    value.replace(',', "").parse().unwrap()
}

#[test]
fn agent_extracts_sales_and_leases_and_recovers_from_mistakes() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("locker.sqlite");
    let mut client = Client::spawn(&database, "document-agent");
    client.ok("describe_schema", json!({}));
    for kind in ["sale", "lease"] {
        client.ok("describe_fields", json!({"kind":kind}));
    }

    let bytes = fs::read(PDF).unwrap();
    let lines = normalized(&pdf_fixture::extract_text(&bytes));
    let source = register(
        &mut client,
        "sale_comparables.pdf",
        "application/pdf",
        &bytes,
        "broker",
        "Example Brokerage",
    );
    let mut sales = vec![];
    for (index, line) in [1, 5, 7].into_iter().enumerate() {
        let mut address = lines[line].split_once(") ").unwrap().1;
        let mut property = json!({});
        if index == 0 {
            let (name, street) = address.split_once(", ").unwrap();
            address = street;
            property["name"] = json!(name);
            property["parcel"] = json!({"jurisdiction_code":"US-GA/13121","parcel_number":lines[2].split_whitespace().nth(1).unwrap()});
        }
        property["address"] = json!(address);
        assert_eq!(
            client.ok("find_property", json!({"address":address}))["candidates"],
            json!([])
        );
        let created = client.ok("upsert_property", property);
        assert_eq!(created["status"], "created");
        let (date, details) = lines[line + 1]
            .split_once("Sold ")
            .unwrap()
            .1
            .split_once(" $")
            .unwrap();
        let date = match date {
            "June 2024" => "2024-06",
            "Q2 2023" => "2023-Q2",
            other => other,
        };
        let price = details.split_whitespace().next().unwrap();
        let mut sale = json!({
            "property_id":created["property_id"],
            "source":{"source_record_id":source,"locator":format!("p. 1 #{}",index+1)},
            "currency":"USD", "close_date":date,
            "close_price":if index==1 {price.to_owned()} else {price.replace(',',"")},
            "observation":{"method":"document"}
        });
        if index == 2 {
            let acres = details
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<f64>()
                .unwrap();
            sale["observation"]["site"] = json!({"lot_size_area":{"value":acres,"unit":"acres"}});
        } else {
            let description = if index == 0 {
                &lines[3]
            } else {
                details.split_once(' ').unwrap().1
            };
            let area = number(description.split_whitespace().next().unwrap());
            let built = description.split_once("Built ").unwrap().1;
            sale["observation"]["structures"] = json!([{
                "kind":"building", "building_area_total":{"value":area,"unit":"square_feet"},
                "year_built":number(built.split_whitespace().next().unwrap())
            }]);
            if index == 0 {
                let (condition, seller) = built
                    .split_once(' ')
                    .unwrap()
                    .1
                    .split_once(" Seller: ")
                    .unwrap();
                sale["parties"] = json!([{"name":seller,"kind":"organization","role":"seller"}]);
                sale["special_listing_conditions"] = json!([condition]);
                let (income, rest) = lines[4]
                    .strip_prefix("NOI at sale $")
                    .unwrap()
                    .split_once(" Cap rate ")
                    .unwrap();
                let (rate, rating) = rest.split_once("% Condition: ").unwrap();
                sale["condition"] = json!(rating);
                sale["capitalization_rate_percent"] = json!(rate.parse::<f64>().unwrap());
                sale["net_operating_income"] = json!(income.replace(',', ""));
            }
        }
        sales.push(sale);
    }
    let first = client.batch("record_sales", &sales, 1, 0, 2);
    assert_eq!(first[0]["status"], "rejected");
    assert_eq!(first[1]["status"], "rejected");
    assert_eq!(first[2]["status"], "created");
    assert_eq!(first[1]["problems"][0]["path"], "records[1].close_price");
    assert_eq!(first[0]["problems"][0]["code"], "not_a_fact");
    issue(&first[0], "not_a_fact", "records[0].condition");
    remove_opinions(&mut sales, &first[0]);
    let price = issue(&first[1], "invalid_value", "records[1].close_price");
    assert!(price["expected"].as_str().unwrap().contains("decimal"));
    sales[1]["close_price"] = json!(sales[1]["close_price"].as_str().unwrap().replace(',', ""));
    let corrected = client.batch("record_sales", &sales[..2], 2, 0, 0);
    assert_eq!(corrected[0]["problems"].as_array().unwrap().len(), 1);
    let note = issue(
        &corrected[0],
        "non_standard_value",
        "records[0].special_listing_conditions[0]",
    );
    assert_eq!(note["received"], "REO sale");
    assert_eq!(
        client.get("sale", &corrected[0]["id"])["special_listing_conditions"],
        json!(["reo_sale"])
    );
    assert!(
        note["expected"]
            .as_str()
            .unwrap()
            .contains("real_estate_owned")
    );
    sales[0]["special_listing_conditions"] = json!(["Real Estate Owned"]);
    let mut update = sales[0].clone();
    update["revision"] = corrected[0]["revision"].clone();
    update["on_duplicate"] = json!("update");
    let updated = client.ok("record_sales", json!({"records":[update]}));
    assert_eq!(updated["results"][0]["status"], "updated", "{updated}");
    for record in client.batch("record_sales", &sales, 0, 3, 0) {
        assert_eq!(record["problems"], json!([]));
    }

    let csv = include_bytes!("fixtures/lease_comparables.csv");
    let leases_source = register(
        &mut client,
        "lease_comparables.csv",
        "text/csv",
        csv,
        "broker",
        "Example Brokerage",
    );
    let mut leases = vec![];
    let mut reader = csv::Reader::from_reader(csv.as_slice());
    assert_eq!(
        &reader.headers().unwrap()[6],
        "rent_per_square_foot_per_year"
    );
    for (index, row) in reader.records().enumerate() {
        let row = row.unwrap();
        let found = client.ok("find_property", json!({"address":&row[1]}));
        assert_eq!(found["candidates"].as_array().unwrap().len(), 1);
        let candidate = &found["candidates"][0];
        assert_eq!(candidate["property_id"], sales[index.min(1)]["property_id"]);
        assert_eq!(candidate["reason"], "address");
        assert_eq!(candidate["confidence"], "medium");
        let lease_type = match &row[7] {
            "NNN" => "triple_net",
            "Modified Gross" => "modified_gross",
            other => panic!("unexpected lease type {other}"),
        };
        let mut lease = json!({
            "property_id":candidate["property_id"],
            "source":{"source_record_id":leases_source,"locator":format!("row {}",index+2)},
            "currency":"USD", "parties":[{"name":&row[0],"role":"tenant","kind":"organization"}],
            "space":{"identifier":&row[2]}, "leased_area":{"value":number(&row[3]),"unit":"square_feet"},
            "commencement_date":&row[4], "term_months":number(&row[5]),
            "rent":{"amount":&row[6]}, "lease_type":lease_type, "free_rent_months":number(&row[8])
        });
        if !row[9].is_empty() {
            lease["tenant_improvement_allowance"] =
                json!({"amount":&row[9],"basis":"per_square_foot"});
        }
        leases.push(lease);
    }
    let rejected = client.batch("record_leases", &leases, 0, 0, 3);
    for (index, result) in rejected.iter().enumerate() {
        for (key, unit) in [("basis", "per_square_foot"), ("period", "year")] {
            let error = issue(
                result,
                "unit_required",
                &format!("records[{index}].rent.{key}"),
            );
            assert!(error["expected"].as_str().unwrap().contains(unit));
            leases[index]["rent"][key] = json!(unit);
        }
    }
    let written = client.batch("record_leases", &leases, 3, 0, 0);
    let review = client.ok("list_unverified", json!({"session":"current"}));
    assert_eq!(review["count"], 9);
    for kind in ["sale", "observation", "lease"] {
        assert_eq!(
            review["records"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["kind"] == kind && item["review_status"] == "unverified")
                .count(),
            3
        );
    }
    assert_eq!(
        client.ok("list_unverified", json!({"source_record_id":leases_source}))["count"],
        3
    );
    assert_eq!(
        client.ok("search_records", json!({"kind":"sale"}))["count"],
        3
    );
    let tower = client.get("sale", &corrected[0]["id"]);
    assert_eq!(tower["close_price"], "12500000.00");
    assert_eq!(
        tower["special_listing_conditions"],
        json!(["real_estate_owned"])
    );
    assert_eq!(tower["capitalization_rate_percent"], 6.5);
    assert_eq!(tower["net_operating_income"], "812500.00");
    assert_eq!(
        tower["derived"]["price_per_building_area"],
        json!({"amount":"259.34","per":"square_feet"})
    );
    assert_eq!(
        client.get("sale", &corrected[1]["id"])["close_date"],
        "2024-06"
    );
    let land = client.get("sale", &first[2]["id"]);
    assert_eq!(land["close_date"], "2023-Q2");
    assert_eq!(
        land["derived"]["price_per_land_area"],
        json!({"amount":"6000000.00","per":"acres"})
    );
    assert_eq!(
        client.get("observation", &land["observation_id"])["site"]["lot_size_area"],
        json!({"value":0.85,"unit":"acres"})
    );
    let filtered = client.ok(
        "search_records",
        json!({
            "kind":"lease", "currency":"USD", "amount_basis":"per_square_foot",
            "amount_period":"year", "amount_minimum":"38.00", "amount_maximum":"39.00"
        }),
    );
    assert_eq!(filtered["count"], 1);
    assert_eq!(filtered["records"][0]["id"], written[0]["id"]);
    let lease = client.get("lease", &written[0]["id"]);
    assert_eq!(
        lease["rent"],
        json!({"amount":"38.50","basis":"per_square_foot","period":"year"})
    );
    assert_eq!(
        lease["leased_area"],
        json!({"value":12500.0,"unit":"square_feet"})
    );
    assert_eq!(lease["lease_type"], "triple_net");
    assert_eq!(lease["free_rent_months"], 4.0);
    assert_eq!(lease["space"]["identifier"], "1400");
    assert_eq!(lease["derived"]["net_effective_rent"]["amount"], "36.67");
    assert_eq!(
        client.get("lease", &written[2]["id"])["commencement_date"],
        "2024-11"
    );
    let suites = client.ok(
        "search_records",
        json!({"kind":"lease","property_id":sales[1]["property_id"]}),
    );
    assert_eq!(suites["count"], 2);
    assert!(
        suites["records"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["space_id"].is_string())
    );
    assert_ne!(
        suites["records"][0]["space_id"],
        suites["records"][1]["space_id"]
    );
    drop(client);
    assert_eq!(
        complocker_store::Store::open(database.to_str().unwrap())
            .unwrap()
            .property_count(),
        3
    );
    check(&database);
}

fn money(value: &str) -> String {
    let amount = value.replace(['$', ','], "");
    if amount.contains('.') {
        amount
    } else {
        format!("{amount}.00")
    }
}

fn date(value: &str) -> String {
    let [month, day, year]: [&str; 3] = value.split('/').collect::<Vec<_>>().try_into().unwrap();
    format!("{year}-{month}-{day}")
}

type Row<'a> = BTreeMap<&'a str, &'a str>;

fn map_sale(mut sale: Value, row: &Row) -> Value {
    sale["close_date"] = json!(date(row["CloseDate"]));
    if !row["Sold Price"].is_empty() {
        sale["close_price"] = json!(money(row["Sold Price"]));
    }
    if !row["SpecialListingConditions"].is_empty() {
        sale["special_listing_conditions"] = json!(
            row["SpecialListingConditions"]
                .split(';')
                .collect::<Vec<_>>()
        );
    }
    let mut observation = json!({"method":"document","use_class":row["PropertyType"]});
    if !row["PropertySubType"].is_empty() {
        observation["use_type"] = json!(row["PropertySubType"]);
    }
    if let Some(area) = [row["LivingArea"], row["SqFt"]]
        .into_iter()
        .find(|value| !value.is_empty())
    {
        let mut building =
            json!({"kind":"building","living_area":{"value":number(area),"unit":"square_feet"}});
        for (column, key) in [
            ("BedroomsTotal", "bedrooms_total"),
            ("Baths Full", "bathrooms_full"),
        ] {
            if !row[column].is_empty() {
                building[key] = json!(number(row[column]));
            }
        }
        if !row["PropertyCondition"].is_empty() {
            building["construction_status"] = json!(row["PropertyCondition"]);
        }
        observation["structures"] = json!([building]);
    }
    if !row["View"].is_empty() {
        observation["view"] = json!(row["View"]);
    }
    if !row["Lot Acres"].is_empty() {
        observation["site"] = json!({"lot_size_area":{"value":row["Lot Acres"].parse::<f64>().unwrap(),"unit":"acres"}});
    }
    if !row["Heating"].is_empty() {
        observation["features"] = json!(
            row["Heating"]
                .split(';')
                .map(|code| json!({"category":"heating","code":code}))
                .collect::<Vec<_>>()
        );
    }
    if !row["AssociationFee"].is_empty() {
        observation["currency"] = json!("USD");
        observation["association_fee"] = json!({"amount":money(row["AssociationFee"]),"frequency":row["AssociationFeeFrequency"]});
    }
    sale["observation"] = observation;
    sale
}

fn assert_facts(value: &Value) {
    match value {
        Value::Object(fields) => {
            for (key, child) in fields {
                assert!(
                    !matches!(key.as_str(), "view" | "condition" | "quality"),
                    "{fields:?}"
                );
                if key == "remarks" {
                    assert!(child.is_null());
                }
                assert_facts(child);
            }
        }
        Value::Array(items) => items.iter().for_each(assert_facts),
        Value::String(text) => assert!(!matches!(
            text.as_str(),
            "Lake" | "lake" | "Fixer" | "fixer"
        )),
        _ => {}
    }
}

#[test]
fn end_to_end_ingests_simulated_mls_export() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("locker.sqlite");
    let mut client = Client::spawn(&database, "mls-agent");
    let bytes = fs::read(EXPORT).unwrap();
    let source = register(
        &mut client,
        "residential-export.csv",
        "text/csv",
        &bytes,
        "mls",
        "Simulated MLS export",
    );
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let headers = reader.headers().unwrap().clone();
    let mut arguments = json!({"headers":headers.iter().collect::<Vec<_>>()});
    let mut mapped = client.ok("map_source_fields", arguments.clone());
    let naming = client.ok("describe_schema", json!({}))["naming"].clone();
    assert!(naming.is_string());
    assert_eq!(
        mapped.as_object_mut().unwrap().remove("notice"),
        Some(naming)
    );
    assert_eq!(mapped, mapping()["reply"]);
    assert_eq!(mapped["unmatched"], json!(["Open House Flag"]));
    let route = |reply: &Value, header: &str| {
        reply["mappings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["header"] == header)
            .unwrap()
            .clone()
    };
    assert_eq!(route(&mapped, "View")["not_a_fact"], true);
    arguments["property_type"] = json!("Residential Lease");
    let lease_map = client.ok("map_source_fields", arguments);
    let prices = route(&lease_map, "ClosePrice");
    assert_eq!(prices["matches"].as_array().unwrap().len(), 1);
    assert_eq!(prices["matches"][0]["kind"], "lease");
    assert_eq!(prices["matches"][0]["field"], "rent");
    let mut properties = BTreeMap::new();
    let mut sales = vec![];
    let mut listings = vec![];
    let mut leases = vec![];
    for (index, record) in reader.records().enumerate() {
        let line = index + 2;
        let record = record.unwrap();
        let row: Row = headers.iter().zip(record.iter()).collect();
        let address = json!({"unparsed_address":row["UnparsedAddress"],"city":row["City"],"postal_code":row["PostalCode"]});
        let mut query = json!({"address":address});
        // Distinct units have distinct address keys. Ask for building candidates too.
        if row["PropertySubType"] == "Condominium" {
            query["name"] = json!(row["UnparsedAddress"].split_once(" #").unwrap().0);
        }
        let (error, found) = client.call("find_property", query.clone());
        assert!(!error, "row {line}: {found}");
        let candidates = found["candidates"].as_array().unwrap();
        let property = if line == 5 {
            assert_eq!(candidates.len(), 1);
            assert_eq!(candidates[0]["reason"], "address");
            assert_eq!(candidates[0]["property_id"], properties[&2]);
            candidates[0]["property_id"].clone()
        } else {
            let mut input = query;
            if !row["ParcelNumber"].is_empty() {
                input["parcel"] =
                    json!({"jurisdiction_code":"US-GA/99999","parcel_number":row["ParcelNumber"]});
            }
            if line == 21 {
                let unit = client.ok("find_property", json!({"address":address}));
                assert_eq!(unit["candidates"], json!([]));
                assert_eq!(candidates.len(), 1);
                assert_eq!(candidates[0]["property_id"], properties[&7]);
                assert_eq!(candidates[0]["reason"], "name");
                assert_eq!(candidates[0]["confidence"], "low");
                let (error, body) = client.call("upsert_property", input.clone());
                assert!(error);
                assert_eq!(body["problems"].as_array().unwrap().len(), 1);
                let problem = &body["problems"][0];
                assert_eq!(problem["code"], "property_ambiguous");
                assert_eq!(problem["received"][0]["property_id"], properties[&7]);
                assert!(candidates[0]["address"].as_str().unwrap().contains("#4B"));
                assert!(row["UnparsedAddress"].ends_with("#6A"));
                input["confirm_new"] = json!(true);
            } else {
                assert!(candidates.is_empty(), "{line}: {found}");
            }
            let created = client.ok("upsert_property", input);
            assert_eq!(created["status"], "created");
            created["property_id"].clone()
        };
        let base = json!({"property_id":property,"source":{"source_record_id":source,"locator":format!("row {line}")},"currency":"USD"});
        properties.insert(line, property);
        if row["StandardStatus"] == "Sold" {
            sales.push(map_sale(base.clone(), &row));
        }
        if !row["ListPrice"].is_empty() {
            let mut listing = base.clone();
            listing["offering_type"] = json!("for_sale");
            listing["standard_status"] = json!(row["StandardStatus"]);
            listing["list_price"] = json!(money(row["ListPrice"]));
            listing["identifiers"] = json!([{"scheme":"reso_listing_id","value":row["ListingId"]}]);
            if !row["DOM"].is_empty() {
                listing["days_on_market"] = json!(number(row["DOM"]));
            }
            listings.push(listing);
        }
        if row["PropertyType"] == "Residential Lease" {
            let mut lease = base;
            lease[prices["matches"][0]["field"].as_str().unwrap()] =
                json!({"amount":money(row["ClosePrice"]),"basis":"total"});
            if row["LeaseRateFrequency"] == "Monthly" {
                lease["rent"]["period"] = json!("month");
            }
            if !row["CloseDate"].is_empty() {
                lease["execution_date"] = json!(date(row["CloseDate"]));
            }
            leases.push(lease);
        }
    }

    for (batch, lines) in [
        (&sales, vec![2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 19, 20, 21, 22]),
        (&listings, vec![2, 5, 12, 13, 14, 15, 23, 24, 25]),
        (&leases, vec![16, 17, 18, 26]),
    ] {
        assert_eq!(batch.len(), lines.len());
        for (record, line) in batch.iter().zip(lines) {
            assert_eq!(record["source"]["locator"], format!("row {line}"));
            assert!(!record.to_string().contains("Open House Flag"));
        }
    }
    assert!(sales[4].get("close_price").is_none());
    let results = client.batch("record_sales", &sales, 12, 1, 1);
    assert_eq!(results[3]["status"], "skipped_duplicate");
    assert_eq!(results[3]["id"], results[0]["id"]);
    assert_eq!(results[3]["problems"].as_array().unwrap().len(), 1);
    assert_eq!(results[3]["problems"][0]["code"], "possible_duplicate");
    assert_eq!(results[3]["problems"][0]["received"], results[0]["id"]);
    assert_eq!(results[6]["status"], "rejected");
    assert_eq!(results[6]["problems"].as_array().unwrap().len(), 2);
    issue(&results[6], "not_a_fact", "records[6].observation.view");
    issue(
        &results[6],
        "not_a_fact",
        "records[6].observation.structures[0].construction_status",
    );
    assert_eq!(results[2]["status"], "created");
    assert_eq!(results[2]["problems"].as_array().unwrap().len(), 1);
    let note = issue(
        &results[2],
        "non_standard_value",
        "records[2].special_listing_conditions[1]",
    );
    assert!(note["expected"].as_str().unwrap().contains("short_sale"));
    assert_eq!(results[4]["status"], "created");
    remove_opinions(&mut sales, &results[6]);
    client.batch("record_sales", &sales[6..7], 1, 0, 0);

    let results = client.batch("record_listings", &listings, 7, 1, 1);
    assert_eq!(results[1]["status"], "skipped_duplicate");
    assert_eq!(results[1]["id"], results[0]["id"]);
    assert_eq!(results[5]["status"], "rejected");
    assert_eq!(results[5]["problems"].as_array().unwrap().len(), 1);
    issue(&results[5], "invalid_value", "records[5].standard_status");

    assert_eq!(
        leases[2]["rent"],
        json!({"amount":"1800.00","basis":"total"})
    );
    let results = client.batch("record_leases", &leases, 3, 0, 1);
    assert_eq!(results[2]["status"], "rejected");
    assert_eq!(results[2]["problems"].as_array().unwrap().len(), 1);
    let expected = issue(&results[2], "unit_required", "records[2].rent.period")["expected"]
        .as_str()
        .unwrap();
    assert!(expected.contains("month") && expected.contains("year"));
    assert!(!json!(results).to_string().contains("close_price"));

    let review = client.ok(
        "list_unverified",
        json!({"source_record_id":source,"limit":100}),
    );
    assert_eq!(review["count"], 36);
    let mut records = BTreeMap::new();
    for item in review["records"].as_array().unwrap() {
        assert_eq!(item["review_status"], "unverified");
        assert_eq!(item["created_by"], "mcp:mls-agent");
        assert_eq!(item["source_record_id"], source);
        let line = item["source_locator"]
            .as_str()
            .unwrap()
            .strip_prefix("row ")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let kind = item["kind"].as_str().unwrap();
        let record = client.get(kind, &item["id"]);
        assert_eq!(record["property_id"], properties[&line]);
        assert_facts(&record);
        assert!(records.insert((kind, line), record).is_none());
    }
    for (kind, count) in [
        ("sale", 13),
        ("observation", 13),
        ("listing", 7),
        ("lease", 3),
    ] {
        assert_eq!(
            records.keys().filter(|(name, _)| *name == kind).count(),
            count
        );
    }
    let sale = |line| &records[&("sale", line)];
    let observation = |line| &records[&("observation", line)];
    let listing = |line| &records[&("listing", line)];
    let lease = |line| &records[&("lease", line)];
    for line in [2, 3, 4, 6, 7, 8, 9, 10, 11, 19, 20, 21, 22] {
        assert_eq!(sale(line)["observation_id"], observation(line)["id"]);
    }
    assert_eq!(sale(2)["close_price"], "425000.00");
    assert_eq!(sale(3)["close_price"], "210500.50");
    assert_eq!(
        sale(3)["special_listing_conditions"],
        json!(["real_estate_owned"])
    );
    assert_eq!(
        sale(4)["special_listing_conditions"],
        json!(["short_sale", "estate_sale_as_is"])
    );
    assert_eq!(sale(20)["special_listing_conditions"], json!([]));
    assert!(sale(6)["close_price"].is_null());
    assert_eq!(sale(6)["status"], "closed");
    assert_eq!(sale(6)["close_date"], "2025-05-09");
    let building = &observation(2)["structures"][0];
    assert_eq!(
        building["living_area"],
        json!({"value":1850.0,"unit":"square_feet"})
    );
    assert_eq!(building["bedrooms_total"], 3);
    assert_eq!(building["bathrooms_full"], 2);
    assert_eq!(
        observation(2)["site"]["lot_size_area"],
        json!({"value":0.25,"unit":"acres"})
    );
    let heating = observation(2)["features"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|feature| feature["category"] == "heating")
        .map(|feature| feature["code"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(heating, ["forced_air", "heat_pump"]);
    assert_eq!(observation(10)["structures"], json!([]));
    assert_eq!(
        observation(10)["site"]["lot_size_area"],
        json!({"value":5.5,"unit":"acres"})
    );
    assert_eq!(
        sale(10)["derived"]["price_per_land_area"],
        json!({"amount":"17272.73","per":"acres"})
    );
    assert!(!observation(10).to_string().contains("living_area"));
    assert_eq!(
        observation(7)["association_fee"],
        json!({"amount":"310.00","frequency":"monthly"})
    );
    assert_eq!(
        observation(21)["association_fee"],
        json!({"amount":"900.00","frequency":"quarterly"})
    );
    assert_eq!(
        observation(9)["structures"][0]["construction_status"],
        "new_construction"
    );
    assert!(observation(8)["structures"][0]["construction_status"].is_null());
    for (line, status) in [
        (2, "closed"),
        (12, "active"),
        (13, "pending"),
        (14, "withdrawn"),
        (23, "active"),
        (24, "active"),
        (25, "pending"),
    ] {
        assert_eq!(listing(line)["standard_status"], status);
    }
    assert_eq!(listing(12)["days_on_market"], 12);
    assert_eq!(listing(12)["identifiers"][0]["scheme"], "reso_listing_id");
    assert_eq!(listing(12)["identifiers"][0]["value"], "TST-10012");
    assert_eq!(
        client.ok(
            "search_records",
            json!({"kind":"listing","standard_status":"closed"})
        )["count"],
        1
    );
    assert_eq!(
        client.ok("search_records", json!({"kind":"lease"}))["count"],
        3
    );
    assert_eq!(lease(16)["execution_date"], "2025-01-10");
    assert_eq!(
        client.ok(
            "search_records",
            json!({"kind":"sale","property_id":properties[&16]})
        )["count"],
        0
    );
    for (line, amount) in [(16, "2150.00"), (17, "1950.00"), (26, "2400.00")] {
        assert_eq!(
            lease(line)["rent"],
            json!({"amount":amount,"basis":"total","period":"month"})
        );
        assert!(lease(line)["commencement_date"].is_null());
        assert!(lease(line).get("close_price").is_none());
    }
    let filtered = client.ok("search_records",json!({
        "kind":"sale", "currency":"USD", "amount_minimum":"150000.00", "amount_maximum":"300000.00"
    }));
    assert_eq!(filtered["count"], 7);
    for line in [3, 4, 7, 8, 19, 21, 22] {
        assert!(
            filtered["records"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == sale(line)["id"])
        );
    }
    drop(client);
    let mut store = complocker_store::Store::open(database.to_str().unwrap()).unwrap();
    assert_eq!(store.property_count(), 24);
    assert_eq!(
        store.sale_close_price(sale(2)["id"].as_str().unwrap()),
        4_250_000_000
    );
    check(&database);
}
