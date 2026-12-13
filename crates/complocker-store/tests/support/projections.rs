use super::*;
use complocker_store::{
    PropertySearchQuery, PropertySearchResults, SearchQuery, SearchResults, Store,
};
impl Fixture {
    pub fn sale(&mut self) -> Id {
        let input = self.record(json!({"close_date":"2025-03-14","close_price":"12500000"}));
        self.store
            .write(&self.actor, |transaction| {
                transaction.write_sale(&input, OnDuplicate::Skip)
            })
            .unwrap()
            .id
    }
    pub fn observe(&mut self, date: &str) {
        let input = from_value(json!({
            "property_id":self.property,
            "source":{"source_record_id":self.second},
            "method":"document",
            "as_of_date":date,
            "structures":[{
                "kind":"building","year_built":1987,
                "building_area_total":{"value":48200,"unit":"square_feet"}
            }],
            "site":{"lot_size_area":{"value":0.85,"unit":"acres"}}
        }))
        .unwrap();
        self.store
            .write(&self.actor, |transaction| {
                transaction.write_observation(&input, "")
            })
            .unwrap();
    }
    #[allow(dead_code)]
    pub fn listing(&mut self, status: &str) -> Id {
        let input = self.record(json!({"offering_type":"for_sale","standard_status":status}));
        self.store
            .write(&self.actor, |transaction| {
                transaction.write_listing(&input, OnDuplicate::Skip)
            })
            .unwrap()
            .id
    }
    pub fn search(&mut self, values: Value) -> Vec<Value> {
        self.search_results(values).records
    }
    pub fn search_results(&mut self, values: Value) -> SearchResults {
        let query: SearchQuery = from_value(values).unwrap();
        self.store.search_records(&query).unwrap()
    }
    #[allow(dead_code)]
    pub fn search_places(&mut self, values: Value) -> PropertySearchResults {
        let query: PropertySearchQuery = from_value(values).unwrap();
        self.store.search_properties(&query).unwrap()
    }
    #[allow(dead_code)]
    pub fn property_at(&mut self, latitude: Option<f64>, longitude: Option<f64>) -> Id {
        self.property_with(json!({"latitude": latitude, "longitude": longitude}))
    }
    #[allow(dead_code)]
    pub fn property_with(&mut self, values: Value) -> Id {
        let input: PropertyInput = from_value(values).unwrap();
        self.store
            .write(&self.actor, |transaction| {
                transaction.create_property(&input)
            })
            .unwrap()
            .written
            .id
    }
    #[allow(dead_code)]
    pub fn reopen(&mut self) {
        let path = self.directory.join("test.sqlite");
        self.store = Store::open_in_memory().unwrap();
        self.store = Store::open(path.to_str().unwrap()).unwrap();
    }
}
