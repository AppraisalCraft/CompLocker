use serde::Deserialize;
use serde_json::Value;

use crate::{
    BatchArguments, BatchOptions, BatchReply, BatchSummary, Error, Input, ItemResult, ItemStatus,
    Kind, Locker, NewAssessment, NewLease, NewListing, NewOperatingStatement, NewRentObservation,
    NewSale, NewTransfer, ProblemCode, ToolReply,
};

impl Locker {
    /// Submit sales and report outcomes in input order.
    pub fn record_sales(
        &mut self,
        records: &[NewSale],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    /// Submit lease agreements and report outcomes in input order.
    pub fn record_leases(
        &mut self,
        records: &[NewLease],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    /// Submit listings and report outcomes in input order.
    pub fn record_listings(
        &mut self,
        records: &[NewListing],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    /// Submit observed rent quotes and report outcomes in input order.
    pub fn record_rent_observations(
        &mut self,
        records: &[NewRentObservation],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    /// Submit operating statements and report outcomes in input order.
    pub fn record_operating_statements(
        &mut self,
        records: &[NewOperatingStatement],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    /// Submit title transfers and report outcomes in input order.
    pub fn record_transfers(
        &mut self,
        records: &[NewTransfer],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    /// Submit tax assessments and report outcomes in input order.
    pub fn record_assessments(
        &mut self,
        records: &[NewAssessment],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        self.record_typed(records, options)
    }

    fn record_typed<T: Input>(
        &mut self,
        records: &[T],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        let (store, actor) = self.write_context();
        Ok(BatchReply::from_results(
            store.intake_typed(actor, records, options)?,
        ))
    }

    /// Submit JSON evidence of one kind, reporting validation problems per item.
    pub fn record_json(
        &mut self,
        kind: Kind,
        records: &[Value],
        options: &BatchOptions,
    ) -> Result<BatchReply, Error> {
        Ok(BatchReply::from_results(
            self.intake_json(kind, records, options)?,
        ))
    }
}

impl BatchReply {
    fn from_results(results: Vec<ItemResult>) -> Self {
        let mut summary = BatchSummary::default();
        for result in &results {
            match result.status {
                ItemStatus::Created => summary.created += 1,
                ItemStatus::Updated => summary.updated += 1,
                ItemStatus::SkippedDuplicate => summary.skipped_duplicate += 1,
                ItemStatus::Valid => summary.valid += 1,
                ItemStatus::Rejected => summary.rejected += 1,
            }
        }
        let next = if summary.rejected > 0 {
            "Fix the rejected records using each problem's path, expected and hint, then send only those again."
        } else {
            "Tell the user what was added; records stay unverified until they review them."
        };
        Self {
            results,
            summary,
            next: next.into(),
        }
    }
}

pub(crate) fn record_tool(locker: &mut Locker, kind: Kind, arguments: &Value) -> ToolReply {
    if !arguments["records"].is_array() {
        let code = if arguments.get("records").is_none() {
            ProblemCode::MissingRequired
        } else {
            ProblemCode::InvalidValue
        };
        return ToolReply::problem(code, "records", "Expected an array of records.");
    }
    let input = match BatchArguments::<Value>::deserialize(arguments) {
        Ok(input) => input,
        Err(error) => return ToolReply::problem(ProblemCode::InvalidValue, "", &error.to_string()),
    };
    let defaults = BatchOptions::default();
    let options = BatchOptions {
        dry_run: input.dry_run.unwrap_or(defaults.dry_run),
        atomic: input.atomic.unwrap_or(defaults.atomic),
        on_duplicate: input.on_duplicate.unwrap_or(defaults.on_duplicate),
    };
    match locker.record_json(kind, &input.records, &options) {
        Ok(reply) => ToolReply::success(reply),
        Err(error) => ToolReply::from(error),
    }
}
