use complocker_core::{id::Id, money::Money};
use diesel::{dsl::max, prelude::*};
use serde_json::{Value, json};

use crate::{
    StoreError, Transaction,
    rows::{ChangeLogRow, MONEY_COLUMNS},
    schema::change_log,
};

impl Transaction<'_> {
    pub(crate) fn log_insert(
        &mut self,
        table: &str,
        row_id: &Id,
        row: &Value,
    ) -> Result<(), StoreError> {
        let row = row
            .as_object()
            .ok_or_else(|| StoreError::Database("An inserted row must be a JSON object".into()))?;
        let patch = row
            .iter()
            .map(|(column, value)| (column.clone(), json!([null, value])))
            .collect();
        self.append_change(table, row_id, "insert", None, 1, patch)
    }

    pub(crate) fn log_update(
        &mut self,
        table: &str,
        row_id: &Id,
        base_revision: i32,
        new_revision: i32,
        patch: Value,
    ) -> Result<(), StoreError> {
        self.append_change(
            table,
            row_id,
            "update",
            Some(base_revision),
            new_revision,
            patch,
        )
    }

    #[allow(dead_code)]
    pub(crate) fn log_delete(
        &mut self,
        table: &str,
        row_id: &Id,
        base_revision: i32,
    ) -> Result<(), StoreError> {
        let revision = base_revision
            .checked_add(1)
            .ok_or_else(|| StoreError::Database("Record revision overflow".into()))?;
        let patch = json!({"deleted_at": [null, self.now_milliseconds]});
        self.append_change(
            table,
            row_id,
            "delete",
            Some(base_revision),
            revision,
            patch,
        )
    }

    fn append_change(
        &mut self,
        table: &str,
        row_id: &Id,
        operation: &str,
        base_revision: Option<i32>,
        revision: i32,
        mut patch: Value,
    ) -> Result<(), StoreError> {
        encode_money(table, &mut patch)?;
        let replica_id = self.replica_id.to_string();
        let previous_sequence: Option<i64> = change_log::table
            .filter(change_log::replica_id.eq(&replica_id))
            .select(max(change_log::replica_sequence))
            .first(self.connection)?;
        let replica_sequence = previous_sequence
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| StoreError::Database("Replica sequence overflow".into()))?;
        let row = ChangeLogRow {
            sequence: None,
            change_id: Id::new_v7().to_string(),
            transaction_id: self.transaction_id.to_string(),
            replica_id,
            replica_sequence,
            locker_id: self.locker_id.to_string(),
            table_name: table.into(),
            row_id: row_id.to_string(),
            operation: operation.into(),
            base_revision,
            revision,
            patch: patch.to_string(),
            actor_id: self.actor_id.to_string(),
            changed_at: self.now_milliseconds,
        };
        diesel::insert_into(change_log::table)
            .values(&row)
            .execute(self.connection)?;
        Ok(())
    }
}

fn encode_money(table: &str, patch: &mut Value) -> Result<(), StoreError> {
    let columns = patch
        .as_object_mut()
        .ok_or_else(|| StoreError::Database("Change patch must be a JSON object".into()))?;
    let money_columns = MONEY_COLUMNS
        .iter()
        .find_map(|(name, columns)| (*name == table).then_some(*columns))
        .unwrap_or_default();
    for (column, change) in columns {
        let values = change
            .as_array_mut()
            .filter(|values| values.len() == 2)
            .ok_or_else(|| {
                StoreError::Database(format!(
                    "Change patch for {table}.{column} must contain old and new values"
                ))
            })?;
        if !money_columns.contains(&column.as_str()) {
            continue;
        }
        for value in values.iter_mut().filter(|value| !value.is_null()) {
            let amount = value.as_i64().ok_or_else(|| {
                StoreError::Database(format!(
                    "Change patch for {table}.{column} must use integer money amounts"
                ))
            })?;
            *value = Value::String(Money(amount).to_decimal_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Store, store::tests::insert_test_actor};
    use complocker_core::vocabulary::ActorKind;
    use serde_json::json;

    #[test]
    fn change_log_rows_share_a_transaction_and_count_up() {
        let mut store = Store::open_in_memory().unwrap();
        let acting = store.actor(ActorKind::User, "Owner").unwrap();

        let replica = store.get_metadata("replica_id").unwrap().unwrap();
        let mut remote = change_log::table
            .select(ChangeLogRow::as_select())
            .first(&mut store.connection)
            .unwrap();
        remote.sequence = None;
        remote.replica_id = Id::new_v7().to_string();
        remote.change_id = Id::new_v7().to_string();
        remote.replica_sequence = 100;
        diesel::insert_into(change_log::table)
            .values(&remote)
            .execute(&mut store.connection)
            .unwrap();

        let previous_maximum: Option<i64> = change_log::table
            .filter(change_log::replica_id.eq(&replica))
            .select(diesel::dsl::max(change_log::replica_sequence))
            .first(&mut store.connection)
            .unwrap();
        let previous_maximum = previous_maximum.unwrap_or(0);
        let (first, second) = store
            .write(&acting, |transaction| {
                let first = insert_test_actor(transaction, "First")?;
                let second = insert_test_actor(transaction, "Second")?;
                Ok((first, second))
            })
            .unwrap();

        let rows = change_log::table
            .filter(change_log::replica_id.eq(&replica))
            .filter(change_log::replica_sequence.gt(previous_maximum))
            .order(change_log::replica_sequence.asc())
            .select(ChangeLogRow::as_select())
            .load(&mut store.connection)
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].transaction_id, rows[1].transaction_id);
        assert_eq!(rows[0].changed_at, rows[1].changed_at);
        assert_ne!(rows[0].change_id, rows[1].change_id);
        for (index, (row, id)) in rows.iter().zip([first, second]).enumerate() {
            assert_eq!(row.row_id, id.to_string());
            assert_eq!(row.replica_sequence, previous_maximum + index as i64 + 1);
            assert_eq!(row.operation, "insert");
            assert_eq!(row.base_revision, None);
            assert_eq!(row.revision, 1);
            assert_eq!(row.actor_id, acting.to_string());
            let patch: Value = serde_json::from_str(&row.patch).unwrap();
            assert_eq!(patch["id"], json!([null, id.to_string()]));
        }
    }

    #[test]
    fn change_log_writes_money_as_decimal_strings() {
        let mut store = Store::open_in_memory().unwrap();
        let acting = store.actor(ActorKind::User, "Owner").unwrap();
        let sale = Id::new_v7();
        store
            .write(&acting, |transaction| {
                transaction.log_update(
                    "sale",
                    &sale,
                    1,
                    2,
                    json!({"close_price": [243750, 250000]}),
                )
            })
            .unwrap();
        let patch: String = change_log::table
            .filter(change_log::row_id.eq(sale.to_string()))
            .select(change_log::patch)
            .first(&mut store.connection)
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&patch).unwrap(),
            json!({"close_price": ["24.375", "25.00"]}),
        );
    }

    #[test]
    fn every_bigint_is_classified() {
        use crate::rows::MONEY_COLUMNS;
        use std::collections::BTreeSet;

        const NOT_MONEY: &[&str] = &[
            "actor.created_at",
            "actor.updated_at",
            "actor.deleted_at",
            "address.created_at",
            "address.updated_at",
            "address.deleted_at",
            "area.created_at",
            "area.updated_at",
            "area.deleted_at",
            "artifact.created_at",
            "artifact.updated_at",
            "artifact.deleted_at",
            "artifact.byte_length",
            "artifact_link.created_at",
            "artifact_link.updated_at",
            "artifact_link.deleted_at",
            "assessment.created_at",
            "assessment.updated_at",
            "assessment.deleted_at",
            "change_log.sequence",
            "change_log.replica_sequence",
            "change_log.changed_at",
            "citation.created_at",
            "citation.updated_at",
            "citation.deleted_at",
            "feature.created_at",
            "feature.updated_at",
            "feature.deleted_at",
            "field_definition.created_at",
            "field_definition.updated_at",
            "field_definition.deleted_at",
            "identifier.created_at",
            "identifier.updated_at",
            "identifier.deleted_at",
            "lease.created_at",
            "lease.updated_at",
            "lease.deleted_at",
            "lease_term.created_at",
            "lease_term.updated_at",
            "lease_term.deleted_at",
            "listing.created_at",
            "listing.updated_at",
            "listing.deleted_at",
            "listing_event.created_at",
            "listing_event.updated_at",
            "listing_event.deleted_at",
            "locker.created_at",
            "locker.updated_at",
            "locker.deleted_at",
            "observation.created_at",
            "observation.updated_at",
            "observation.deleted_at",
            "operating_statement.created_at",
            "operating_statement.updated_at",
            "operating_statement.deleted_at",
            "parcel.created_at",
            "parcel.updated_at",
            "parcel.deleted_at",
            "party.created_at",
            "party.updated_at",
            "party.deleted_at",
            "party_role.created_at",
            "party_role.updated_at",
            "party_role.deleted_at",
            "property.created_at",
            "property.updated_at",
            "property.deleted_at",
            "property_address.created_at",
            "property_address.updated_at",
            "property_address.deleted_at",
            "property_location_key.key",
            "property_parcel.created_at",
            "property_parcel.updated_at",
            "property_parcel.deleted_at",
            "rent_observation.created_at",
            "rent_observation.updated_at",
            "rent_observation.deleted_at",
            "sale.created_at",
            "sale.updated_at",
            "sale.deleted_at",
            "sale_component.created_at",
            "sale_component.updated_at",
            "sale_component.deleted_at",
            "sale_portfolio.created_at",
            "sale_portfolio.updated_at",
            "sale_portfolio.deleted_at",
            "site_state.created_at",
            "site_state.updated_at",
            "site_state.deleted_at",
            "source.created_at",
            "source.updated_at",
            "source.deleted_at",
            "source_record.created_at",
            "source_record.updated_at",
            "source_record.deleted_at",
            "source_record.byte_length",
            "source_record.retrieved_at",
            "source_record.source_modified_at",
            "space.created_at",
            "space.updated_at",
            "space.deleted_at",
            "space_state.created_at",
            "space_state.updated_at",
            "space_state.deleted_at",
            "statement_line.created_at",
            "statement_line.updated_at",
            "statement_line.deleted_at",
            "structure.created_at",
            "structure.updated_at",
            "structure.deleted_at",
            "structure_state.created_at",
            "structure_state.updated_at",
            "structure_state.deleted_at",
            "transfer.created_at",
            "transfer.updated_at",
            "transfer.deleted_at",
            "verification.created_at",
            "verification.updated_at",
            "verification.deleted_at",
        ];
        let listed_money: BTreeSet<_> = MONEY_COLUMNS
            .iter()
            .flat_map(|(table, columns)| {
                columns
                    .iter()
                    .map(move |column| format!("{table}.{column}"))
            })
            .collect();
        let listed_other: BTreeSet<_> = NOT_MONEY.iter().map(ToString::to_string).collect();
        assert!(listed_money.is_disjoint(&listed_other));
        let mut schema_bigints = BTreeSet::new();
        let mut table = "";
        for line in include_str!("schema.rs").lines() {
            let line = line.trim();
            if let Some((name, _)) = line.split_once(" (") {
                table = name;
            }
            if let Some((column, kind)) = line.split_once(" -> ") {
                if matches!(kind, "BigInt," | "Nullable<BigInt>,") {
                    schema_bigints.insert(format!("{table}.{column}"));
                }
            }
        }
        assert_eq!(
            listed_money
                .union(&listed_other)
                .cloned()
                .collect::<BTreeSet<_>>(),
            schema_bigints
        );
    }
}
