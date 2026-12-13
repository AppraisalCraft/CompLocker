use crate::{
    StoreError, Transaction, WriteStatus, Written,
    identity::{insert, live, new_row, problem, written},
    rows::*,
    schema::*,
};
use complocker_core::{
    id::Id, input::SourceReference, problem::ProblemCode, vocabulary::ActorKind,
};
use diesel::prelude::*;
use serde_json::{json, to_value};

// A locator-derived ID is reserved even when the row is not visible.
// Only a live local row can participate in replay or update.
macro_rules! locator_record {
    ($transaction:expr, $table:ident, $model:ident, $id:expr, $source:expr) => {{
        let key = $id.to_string();
        let existing = live!($transaction, $table)
            .filter($table::id.eq(&key))
            .select($model::as_select())
            .first($transaction.connection)
            .optional()?;
        if existing.is_none()
            && $source.locator.is_some()
            && diesel::select(diesel::dsl::exists(
                $table::table.filter($table::id.eq(key)),
            ))
            .get_result::<bool>($transaction.connection)?
        {
            let mut issue = problem(
                ProblemCode::LocatorConflict,
                "source.locator",
                "This locator is unavailable.",
                json!($source.locator),
            );
            issue.hint = Some("Give each record its own locator, such as 'p. 3 #2'.".into());
            return Err(issue.into());
        }
        existing
    }};
}

pub(crate) use locator_record;

/// Nullable key parts use SQLite IS so two missing values agree.
macro_rules! similar {
    ($transaction:expr, $table:ident, $row:expr, $($column:ident),+) => {{
        let existing = live!($transaction, $table)
            $(.filter($table::$column.is($row.$column.clone())))+
            .order(($table::created_at, $table::id))
            .select($table::id)
            .first::<String>($transaction.connection)
            .optional()?;
        let fields = concat!($(stringify!($column), ", "),+).trim_end_matches(", ");
        Ok(existing.map(|id| (id, fields)))
    }};
}

macro_rules! similarity_key {
    ($model:ident, $table:ident, [$($required:ident),*], $($column:ident),+) => {
        impl $model {
            pub(super) fn similar(
                &self,
                transaction: &mut Transaction<'_>,
            ) -> Result<Option<(String, &'static str)>, StoreError> {
                $(
                    if self.$required.is_none() {
                        return Ok(None);
                    }
                )*
                similar!(transaction, $table, self, $($column),+)
            }
        }
    };
}

similarity_key!(
    SaleRow,
    sale,
    [close_date, close_price],
    property_id,
    close_date,
    close_date_precision,
    currency,
    close_price
);
similarity_key!(
    LeaseRow,
    lease,
    [commencement_date, rent],
    property_id,
    space_id,
    commencement_date,
    commencement_date_precision,
    currency,
    rent,
    rent_basis,
    rent_period
);
similarity_key!(
    ListingRow,
    listing,
    [on_market_date],
    property_id,
    space_id,
    offering_type,
    on_market_date,
    on_market_date_precision
);
similarity_key!(
    RentObservationRow,
    rent_observation,
    [],
    property_id,
    space_id,
    unit_type,
    observed_date,
    rate_type,
    currency,
    rate,
    rate_basis,
    rate_period
);
similarity_key!(
    OperatingStatementRow,
    operating_statement,
    [],
    property_id,
    period_end_date,
    period_months,
    basis,
    currency
);
similarity_key!(
    AssessmentRow,
    assessment,
    [],
    property_id,
    parcel_id,
    tax_year,
    taxing_authority,
    roll_type
);

impl TransferRow {
    pub(super) fn similar(
        &self,
        transaction: &mut Transaction<'_>,
    ) -> Result<Option<(String, &'static str)>, StoreError> {
        if self.document_number.is_some() {
            similar!(
                transaction,
                transfer,
                self,
                property_id,
                jurisdiction_code,
                document_number
            )
        } else if self.recorded_date.is_some() && self.consideration.is_some() {
            // Recorded dates are always day precision.
            similar!(
                transaction,
                transfer,
                self,
                property_id,
                recorded_date,
                instrument_type,
                currency,
                consideration
            )
        } else {
            Ok(None)
        }
    }
}

impl Transaction<'_> {
    pub(super) fn skipped_match(
        &mut self,
        kind: &str,
        id: Id,
        revision: i32,
        matched: &str,
        previous_source: &str,
        source: &SourceReference,
    ) -> Result<Written, StoreError> {
        let mut result = written(id, WriteStatus::SkippedDuplicate, revision);
        let mut note = problem(
            ProblemCode::PossibleDuplicate,
            "",
            &format!("Record {id} matches on {matched}."),
            json!(id),
        );
        note.hint = Some(
            "Pass on_duplicate: create to keep both or update with the existing revision.".into(),
        );
        result.notes.push(note);
        let source_id = source.source_record_id.to_string();
        if previous_source != source_id {
            self.cite_document(kind, id, &source_id, source.locator.clone())?;
            result.cited = true;
        }
        Ok(result)
    }

    pub(super) fn cite_document(
        &mut self,
        kind: &str,
        id: Id,
        source_id: &str,
        note: Option<String>,
    ) -> Result<(), StoreError> {
        let locator = note.as_deref().unwrap_or_default();
        let citation_id = Id::derived(&id, "citation", &format!("{source_id}{locator}"), "");
        if live!(self, citation)
            .filter(citation::id.eq(citation_id.to_string()))
            .count()
            .get_result::<i64>(self.connection)?
            == 0
        {
            insert!(
                self,
                citation,
                new_row!(
                    self,
                    citation_id,
                    CitationRow {
                        subject_kind: kind.into(),
                        subject_id: id.to_string(),
                        field: None,
                        source_record_id: source_id.into(),
                        role: "supporting".into(),
                        note: note
                    }
                )
            );
        }
        Ok(())
    }

    pub(super) fn check_update(
        &self,
        revision: Option<i32>,
        current: i32,
        review_status: &str,
        reset_review: Option<bool>,
    ) -> Result<bool, StoreError> {
        check_revision(revision, current)?;
        let reset = self.actor_kind != ActorKind::User && review_status == "verified";
        if reset && reset_review != Some(true) {
            let mut issue = problem(
                ProblemCode::InvalidValue,
                "reset_review",
                "Changing a verified record requires a review reset.",
                json!(reset_review),
            );
            issue.hint=Some("This record was verified by the owner. Pass reset_review: true to change it; it will need review again.".into());
            return Err(issue.into());
        }
        Ok(reset)
    }
}

/// The caller's revision must be given and must be the stored one.
pub(crate) fn check_revision(revision: Option<i32>, current: i32) -> Result<(), StoreError> {
    let Some(revision) = revision else {
        let mut issue = problem(
            ProblemCode::MissingRequired,
            "revision",
            "An update requires a revision.",
            json!(null),
        );
        issue.hint = Some("Read the record first and pass its revision.".into());
        return Err(issue.into());
    };
    if revision != current {
        let mut issue = problem(
            ProblemCode::StaleRevision,
            "revision",
            "This record has changed.",
            json!(current),
        );
        issue.expected = Some(current.to_string());
        issue.hint = Some("Read the record again and reapply the change.".into());
        return Err(issue.into());
    }
    Ok(())
}
