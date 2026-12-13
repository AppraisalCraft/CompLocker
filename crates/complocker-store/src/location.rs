use crate::{StoreError, Transaction, rows::PropertyRow, schema::property_location_key};
use complocker_core::geography::BoundingBox;
use diesel::{
    prelude::*,
    sql_types::{BigInt, Double, Text},
};

impl Transaction<'_> {
    // A property's entry is its point; the tree has no cascade, so callers clear before indexing.
    pub(crate) fn index_location(&mut self, property: &PropertyRow) -> Result<(), StoreError> {
        let (Some(latitude), Some(longitude)) = (property.latitude, property.longitude) else {
            return Ok(());
        };
        let key = diesel::insert_into(property_location_key::table)
            .values((
                property_location_key::property_id.eq(&property.id),
                property_location_key::locker_id.eq(&property.locker_id),
            ))
            .returning(property_location_key::key)
            .get_result::<i64>(self.connection)?;
        diesel::sql_query(
            "INSERT INTO property_location_tree
             (key, minimum_longitude, maximum_longitude, minimum_latitude, maximum_latitude)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind::<BigInt, _>(key)
        .bind::<Double, _>(longitude)
        .bind::<Double, _>(longitude)
        .bind::<Double, _>(latitude)
        .bind::<Double, _>(latitude)
        .execute(self.connection)?;
        Ok(())
    }

    // Clears one property's entry in this locker, or with `None` every entry in it.
    // SQLite reuses integer keys, so the tree row goes before its key row.
    pub(crate) fn clear_location(&mut self, property_id: Option<&str>) -> Result<(), StoreError> {
        let locker = self.locker_id.to_string();
        // Naming the property keeps the delete a lookup on its unique index.
        let keys = match property_id {
            Some(_) => "locker_id = ? AND property_id = ?",
            None => "locker_id = ?",
        };
        for statement in [
            format!(
                "DELETE FROM property_location_tree WHERE key IN
                 (SELECT key FROM property_location_key WHERE {keys})"
            ),
            format!("DELETE FROM property_location_key WHERE {keys}"),
        ] {
            let mut delete = diesel::sql_query(statement)
                .into_boxed()
                .bind::<Text, _>(&locker);
            if let Some(property_id) = property_id {
                delete = delete.bind::<Text, _>(property_id);
            }
            delete.execute(self.connection)?;
        }
        Ok(())
    }
}

/// One `IN` per box set, each matching a property whose point overlaps any of its boxes.
/// `column` is a qualified column constant chosen by the caller, never caller input.
pub(crate) fn location_prefilter(column: &str, box_sets: &[Vec<BoundingBox>]) -> Option<String> {
    if box_sets.is_empty() {
        return None;
    }
    let conditions = box_sets
        .iter()
        .map(|boxes| {
            let overlaps = boxes
                .iter()
                .map(|bounds| {
                    format!(
                        "(maximum_longitude >= {} AND minimum_longitude <= {} AND maximum_latitude >= {} AND minimum_latitude <= {})",
                        literal(bounds.west),
                        literal(bounds.east),
                        literal(bounds.south),
                        literal(bounds.north),
                    )
                })
                .collect::<Vec<_>>();
            // An empty set matches nothing rather than producing invalid SQL.
            let overlaps = if overlaps.is_empty() {
                "0".to_string()
            } else {
                overlaps.join(" OR ")
            };
            format!(
                "{column} IN (SELECT property_id FROM property_location_key JOIN property_location_tree USING (key) WHERE ({overlaps}))"
            )
        })
        .collect::<Vec<_>>();
    Some(conditions.join(" AND "))
}

// Debug formatting of a finite f64 is the shortest text that parses back to the same value.
fn literal(value: f64) -> String {
    assert!(value.is_finite(), "bounding boxes are validated finite");
    format!("{value:?}")
}
