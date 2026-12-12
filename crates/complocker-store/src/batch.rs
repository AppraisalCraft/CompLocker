use std::borrow::Cow;

use crate::{Store, StoreError, Transaction, WriteActor, WriteStatus, Written, identity::problem};
use complocker_core::{
    id::Id,
    input::*,
    problem::{Problem, ProblemCode},
    validate,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAXIMUM_BATCH: usize = 100;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct BatchOptions {
    pub dry_run: bool,
    pub atomic: bool,
    pub on_duplicate: OnDuplicate,
}
impl Default for BatchOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            atomic: false,
            on_duplicate: OnDuplicate::Skip,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Created,
    Updated,
    SkippedDuplicate,
    Valid,
    Rejected,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ItemResult {
    pub index: usize,
    pub client_reference: Option<String>,
    pub status: ItemStatus,
    pub id: Option<Id>,
    pub revision: Option<i32>,
    pub review_reset: bool,
    pub cited: bool,
    pub problems: Vec<Problem>,
}

struct PreparedRecord<'a> {
    value: Cow<'a, Value>,
    problems: Vec<Problem>,
}

impl Store {
    pub fn intake_json<'a>(
        &mut self,
        actor: impl Into<WriteActor<'a>>,
        kind: Kind,
        records: &[Value],
        options: &BatchOptions,
    ) -> Result<Vec<ItemResult>, StoreError> {
        self.intake(actor.into(), kind, records, options, |record| {
            Ok(PreparedRecord {
                value: Cow::Borrowed(record),
                problems: Vec::new(),
            })
        })
    }

    pub fn intake_typed<'a, T: Input>(
        &mut self,
        actor: impl Into<WriteActor<'a>>,
        records: &[T],
        options: &BatchOptions,
    ) -> Result<Vec<ItemResult>, StoreError> {
        self.intake(actor.into(), T::KIND, records, options, |record| {
            // Check before serialization turns nonfinite numbers into null.
            let problems = record.check();
            Ok(PreparedRecord {
                value: Cow::Owned(serde_json::to_value(record)?),
                problems,
            })
        })
    }

    fn intake<T>(
        &mut self,
        actor: WriteActor<'_>,
        kind: Kind,
        records: &[T],
        options: &BatchOptions,
        prepare: impl Fn(&T) -> Result<PreparedRecord<'_>, StoreError>,
    ) -> Result<Vec<ItemResult>, StoreError> {
        if records.len() > MAXIMUM_BATCH {
            return Err(problem(
                ProblemCode::InvalidValue,
                "records",
                &format!("Supply at most {MAXIMUM_BATCH} records."),
                json!(records.len()),
            )
            .into());
        }
        crate::records::reviewable(kind)?;
        let records = records.iter().map(prepare).collect::<Result<Vec<_>, _>>()?;
        let mut results: Vec<_> = records
            .iter()
            .enumerate()
            .map(|(index, record)| ItemResult {
                index,
                client_reference: record.value["client_reference"].as_str().map(str::to_owned),
                status: ItemStatus::Rejected,
                id: None,
                revision: None,
                review_reset: false,
                cited: false,
                problems: vec![],
            })
            .collect();
        if options.atomic {
            let mut rejected = false;
            let apply = |transaction: &mut Transaction<'_>| {
                for (item, record) in results.iter_mut().zip(records) {
                    // A rejected item may have already written some children.
                    // A savepoint keeps them out of later duplicate checks.
                    let result = transaction.savepoint(|item_transaction| {
                        item_transaction.write_json(kind, record, options.on_duplicate)
                    });
                    item.finish(result, options.dry_run)?;
                }
                if let Some(item) = results
                    .iter()
                    .find(|item| item.status == ItemStatus::Rejected)
                {
                    rejected = true;
                    return Err(StoreError::Problems(item.problems.clone()));
                }
                Ok(())
            };
            let outcome = if options.dry_run {
                self.dry_run(actor, apply)
            } else {
                self.write(actor, apply)
            };
            match outcome {
                Err(StoreError::Problems(_)) if rejected => {
                    for item in &mut results {
                        if item.status != ItemStatus::Rejected {
                            item.reject();
                        }
                    }
                }
                other => other?,
            }
        } else {
            for (item, record) in results.iter_mut().zip(records) {
                let write = |transaction: &mut Transaction<'_>| {
                    transaction.write_json(kind, record, options.on_duplicate)
                };
                let result = if options.dry_run {
                    self.dry_run(actor, write)
                } else {
                    self.write(actor, write)
                };
                item.finish(result, options.dry_run)?;
            }
        }
        Ok(results)
    }
}

impl ItemResult {
    fn reject(&mut self) {
        self.id = None;
        self.revision = None;
        self.review_reset = false;
        self.cited = false;
        self.problems.clear();
        self.status = ItemStatus::Rejected;
    }
    fn finish(
        &mut self,
        result: Result<Written, StoreError>,
        dry_run: bool,
    ) -> Result<(), StoreError> {
        self.problems = match result {
            Ok(written) => {
                if dry_run {
                    self.status = ItemStatus::Valid;
                } else {
                    self.status = match written.status {
                        WriteStatus::Created => ItemStatus::Created,
                        WriteStatus::Updated => ItemStatus::Updated,
                        WriteStatus::SkippedDuplicate | WriteStatus::AlreadyRegistered => {
                            ItemStatus::SkippedDuplicate
                        }
                    };
                    self.id = Some(written.id);
                    self.revision = Some(written.revision);
                    self.review_reset = written.review_reset;
                    self.cited = written.cited;
                }
                written.notes
            }
            Err(StoreError::Problems(problems)) => problems,
            Err(error) => return Err(error),
        };
        for issue in &mut self.problems {
            let base = format!("records[{}]", self.index);
            issue.path = if issue.path.is_empty() {
                base
            } else {
                format!("{base}.{}", issue.path)
            };
        }
        Ok(())
    }
}
impl Transaction<'_> {
    fn write_json(
        &mut self,
        kind: Kind,
        prepared: PreparedRecord<'_>,
        policy: OnDuplicate,
    ) -> Result<Written, StoreError> {
        if !prepared.problems.is_empty() {
            return Err(StoreError::Problems(prepared.problems));
        }
        let record = prepared.value.as_ref();
        macro_rules! write {
            ($method:ident,$option:expr) => {{
                let parsed =
                    validate::parse(record, "", self.catalog).map_err(StoreError::Problems)?;
                let mut written = self.$method(&parsed.value, $option)?;
                // Typed writes revalidate normalized values. Retain the source
                // spelling from the original parse and all store-only notes.
                written
                    .notes
                    .retain(|issue| issue.code != ProblemCode::NonStandardValue);
                written.notes.extend(parsed.notes);
                Ok(written)
            }};
        }
        match kind {
            Kind::Observation => write!(write_observation, ""),
            Kind::Sale => write!(write_sale, policy),
            Kind::Lease => write!(write_lease, policy),
            Kind::Listing => write!(write_listing, policy),
            Kind::OperatingStatement => write!(write_operating_statement, policy),
            Kind::RentObservation => write!(write_rent_observation, policy),
            Kind::Assessment => write!(write_assessment, policy),
            Kind::Transfer => write!(write_transfer, policy),
            Kind::Property | Kind::Document => unreachable!(),
        }
    }
}
