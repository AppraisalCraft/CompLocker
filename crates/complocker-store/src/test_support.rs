//! Raw storage checks for CLI integration tests.
use crate::{
    Store,
    schema::{property, sale},
};
use diesel::prelude::*;

impl Store {
    pub fn property_count(&mut self) -> i64 {
        property::table
            .count()
            .get_result(&mut self.connection)
            .unwrap()
    }

    pub fn sale_close_price(&mut self, id: &str) -> i64 {
        sale::table
            .filter(sale::id.eq(id))
            .select(sale::close_price)
            .first::<Option<i64>>(&mut self.connection)
            .unwrap()
            .unwrap()
    }
}
