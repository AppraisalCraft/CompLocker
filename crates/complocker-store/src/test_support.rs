//! Raw storage checks for CLI integration tests.
use crate::{
    Store,
    schema::{property, sale},
};
use complocker_core::{id::Id, vocabulary::ActorKind};
use diesel::{
    prelude::*,
    sql_types::{Double, Text},
};

#[derive(QueryableByName)]
struct LocationEntry {
    #[diesel(sql_type = Text)]
    property_id: String,
    #[diesel(sql_type = Double)]
    minimum_longitude: f64,
    #[diesel(sql_type = Double)]
    maximum_longitude: f64,
    #[diesel(sql_type = Double)]
    minimum_latitude: f64,
    #[diesel(sql_type = Double)]
    maximum_latitude: f64,
}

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

    pub fn location_entries(&mut self) -> Vec<(String, [f64; 4])> {
        diesel::sql_query(
            "SELECT property_id, minimum_longitude, maximum_longitude, minimum_latitude, maximum_latitude
             FROM property_location_key JOIN property_location_tree USING (key)
             ORDER BY property_id",
        )
        .load::<LocationEntry>(&mut self.connection)
        .unwrap()
        .into_iter()
        .map(|entry| {
            (
                entry.property_id,
                [
                    entry.minimum_longitude,
                    entry.maximum_longitude,
                    entry.minimum_latitude,
                    entry.maximum_latitude,
                ],
            )
        })
        .collect()
    }

    pub fn update_property_for_test(&mut self, property_id: &Id, assignments: &str) {
        let actor = self.actor(ActorKind::System, "System").unwrap();
        self.write(&actor, |transaction| {
            diesel::sql_query(format!("UPDATE property SET {assignments} WHERE id = ?"))
                .bind::<Text, _>(property_id.to_string())
                .execute(transaction.connection)?;
            crate::projection::refresh_properties(transaction, [*property_id].into())
        })
        .unwrap();
    }
}
