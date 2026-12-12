use complocker::{ActorKind, Caller, Dispatcher, Locker};
use serde_json::{Value, json};

pub fn caller() -> Caller {
    Caller {
        kind: ActorKind::Mcp,
        name: "mcp:example-agent".into(),
        started_at: 0,
    }
}

#[track_caller]
pub fn call(dispatcher: &mut Dispatcher, tool: &str, arguments: Value) -> Value {
    let reply = dispatcher.call(&caller(), tool, &arguments);
    assert!(!reply.is_error, "{tool}: {}", reply.body);
    reply.body
}

pub fn document(dispatcher: &mut Dispatcher, name: &str) -> Value {
    call(
        dispatcher,
        "register_source_document",
        json!({"file_name":name,"source_kind":"broker","source_name":"Midtown Brokerage"}),
    )["source_record_id"]
        .take()
}

pub fn fixture() -> (Dispatcher, Value, Value) {
    let mut dispatcher = Dispatcher::new(Locker::open_in_memory().unwrap());
    let source = document(&mut dispatcher, "report.pdf");
    let property = call(
        &mut dispatcher,
        "upsert_property",
        json!({"name":"Midtown Tower"}),
    );
    let sale = json!({
        "client_reference":"comp 1","property_id":property["property_id"],
        "source":{"source_record_id":source,"locator":"p. 1 #1"},"currency":"USD",
        "close_price":"12500000.00","close_date":"2025-03-14",
        "special_listing_conditions":["Real Estate Owned"],
        "net_operating_income":"812500.00","capitalization_rate_percent":6.5,
        "observation":{"method":"document","structures":[{"kind":"building",
            "building_area_total":{"value":48200,"unit":"square_feet"},"year_built":1987}]},
        "parties":[{"name":"Example Bank NA","kind":"organization","role":"seller"}]
    });
    let lease = json!({
        "property_id":property["property_id"],"source":{"source_record_id":source,"locator":"row 1"},"currency":"USD",
        "parties":[{"name":"Acme Law LLP","kind":"organization","role":"tenant"}],
        "space":{"identifier":"1400"},"leased_area":{"value":12500,"unit":"square_feet"},
        "rent":{"amount":"38.50","basis":"per_square_foot","period":"year"},
        "lease_type":"triple_net","commencement_date":"2025-01-01","term_months":84,"free_rent_months":4,
        "tenant_improvement_allowance":{"amount":"65.00","basis":"per_square_foot"}
    });
    (dispatcher, sale, lease)
}

pub fn write(dispatcher: &mut Dispatcher, tool: &str, input: Value) -> Value {
    let mut result = call(dispatcher, tool, json!({"records":[input]}))["results"][0].take();
    assert_eq!(result["status"], "created", "{result}");
    result["id"].take()
}
