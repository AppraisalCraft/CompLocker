use complocker_core::address::{address_keys, name_normalized};
use complocker_store::{StoreError, Transaction, normalize_parcel_number};
use serde_json::json;

use crate::{
    BatchOptions, DocumentRegistered, DocumentStatus, Error, Input, ItemStatus, Kind, Locker,
    NewDocument, ObservationInput, ObservationRecorded, ObservationStatus, Problem, ProblemCode,
    PropertyCandidates, PropertyQuery, PropertyStatus, PropertyUpserted, UpsertProperty,
    WriteStatus,
};

fn has_hint(query: &PropertyQuery) -> bool {
    let identifier_usable = |identifier: &crate::IdentifierInput| {
        !identifier.scheme.trim().is_empty() && identifier.value.chars().any(char::is_alphanumeric)
    };
    let coordinates_usable = |(latitude, longitude)| {
        (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude)
    };
    query.name.as_deref().and_then(name_normalized).is_some()
        || query.address.as_ref().and_then(address_keys).is_some()
        || query.identifier.as_ref().is_some_and(identifier_usable)
        || query.parcel.as_ref().is_some_and(|parcel| {
            (!parcel.jurisdiction_code.trim().is_empty()
                && !normalize_parcel_number(&parcel.parcel_number).is_empty())
                || parcel.identifiers.iter().any(identifier_usable)
        })
        || query
            .latitude
            .zip(query.longitude)
            .is_some_and(coordinates_usable)
        || query
            .address
            .as_ref()
            .and_then(|address| address.latitude.zip(address.longitude))
            .is_some_and(coordinates_usable)
}

impl Locker {
    pub(crate) fn write_or_validate<T>(
        &mut self,
        dry_run: bool,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, Error> {
        let (store, actor) = self.write_context();
        Ok(if dry_run {
            store.dry_run(actor, operation)?
        } else {
            store.write(actor, operation)?
        })
    }

    /// Register a source for citation, or validate it without saving.
    pub fn register_source_document(
        &mut self,
        document: &NewDocument,
        dry_run: bool,
    ) -> Result<DocumentRegistered, Error> {
        let written = self.write_or_validate(dry_run, |transaction| {
            transaction.register_document(document)
        })?;
        Ok(DocumentRegistered {
            source_record_id: (!dry_run).then_some(written.id),
            status: if dry_run {
                DocumentStatus::Valid
            } else if written.status == WriteStatus::AlreadyRegistered {
                DocumentStatus::AlreadyRegistered
            } else {
                DocumentStatus::Created
            },
        })
    }

    /// Return matching properties for caller review.
    pub fn find_property(&mut self, query: &PropertyQuery) -> Result<PropertyCandidates, Error> {
        if !has_hint(query) {
            return Err(Error::Problems(vec![Problem {
                code: ProblemCode::MissingRequired,
                path: String::new(),
                message: "Supply a property search hint.".into(),
                expected: Some(
                    "address, parcel, identifier, name, or latitude and longitude".into(),
                ),
                received: None,
                hint: None,
            }]));
        }
        Ok(PropertyCandidates {
            candidates: self.store.find_property(query)?,
        })
    }

    /// Create a property or update the supplied revision.
    pub fn upsert_property(&mut self, request: &UpsertProperty) -> Result<PropertyUpserted, Error> {
        let result = self.write_or_validate(request.dry_run, |transaction| {
            match (request.property_id, request.revision) {
                (Some(id), Some(revision)) => transaction
                    .update_property(&id, revision, &request.property)
                    .map_err(revision_path),
                (None, None) => create_property(transaction, request),
                _ => Err(Problem {
                    code: ProblemCode::MissingRequired,
                    path: if request.property_id.is_some() {
                        "revision"
                    } else {
                        "property_id"
                    }
                    .into(),
                    message: "Supply both property_id and revision to update a property.".into(),
                    expected: None,
                    received: None,
                    hint: None,
                }
                .into()),
            }
        })?;
        if request.dry_run {
            return Ok(PropertyUpserted {
                property_id: None,
                status: PropertyStatus::Valid,
                revision: None,
                address_id: None,
                parcel_ids: vec![],
                problems: result.written.notes,
            });
        }
        Ok(PropertyUpserted {
            property_id: Some(result.written.id),
            status: if result.written.status == WriteStatus::Created {
                PropertyStatus::Created
            } else {
                PropertyStatus::Updated
            },
            revision: Some(result.written.revision),
            address_id: result.address_id,
            parcel_ids: result.parcel_ids,
            problems: result.written.notes,
        })
    }

    /// Submit a standalone observation with dated source facts.
    pub fn record_observation(
        &mut self,
        observation: &ObservationInput,
        dry_run: bool,
    ) -> Result<ObservationRecorded, Error> {
        let issues = observation.check();
        if !issues.is_empty() {
            return Err(Error::Problems(issues));
        }
        let observation = serde_json::to_value(observation).map_err(StoreError::from)?;
        self.record_observation_json(observation, dry_run)
    }

    pub(crate) fn record_observation_json(
        &mut self,
        observation: serde_json::Value,
        dry_run: bool,
    ) -> Result<ObservationRecorded, Error> {
        let options = BatchOptions {
            dry_run,
            ..Default::default()
        };
        let mut results = self.intake_json(Kind::Observation, &[observation], &options)?;
        let mut result = results.pop().expect("one result per observation");
        for issue in &mut result.problems {
            issue.path = issue
                .path
                .trim_start_matches("records[0]")
                .trim_start_matches('.')
                .into();
        }
        let status = match result.status {
            ItemStatus::Created => ObservationStatus::Created,
            ItemStatus::SkippedDuplicate => ObservationStatus::SkippedDuplicate,
            ItemStatus::Valid => ObservationStatus::Valid,
            ItemStatus::Rejected => {
                return Err(Error::Problems(result.problems));
            }
            ItemStatus::Updated => {
                return Err(Error::Database("Unexpected observation update.".into()));
            }
        };
        Ok(ObservationRecorded {
            status,
            observation_id: result.id,
            problems: result.problems,
        })
    }
}

fn revision_path(mut error: StoreError) -> StoreError {
    if let StoreError::Problems(issues) = &mut error {
        for issue in issues {
            if issue.path == "base_revision" {
                issue.path = "revision".into();
            }
        }
    }
    error
}

fn create_property(
    transaction: &mut Transaction<'_>,
    request: &UpsertProperty,
) -> Result<complocker_store::PropertyWritten, StoreError> {
    let input = &request.property;
    if !request.confirm_new {
        // Resolve every hint while holding the write lock, before inserting any rows.
        let query = PropertyQuery {
            address: input.address.clone(),
            parcel: input.parcel.clone(),
            identifier: None,
            latitude: input.latitude,
            longitude: input.longitude,
            name: input.name.clone(),
        };
        let candidates = transaction.find_property(&query, &input.identifiers)?;
        if !candidates.is_empty() {
            return Err(Problem {
                code: ProblemCode::PropertyAmbiguous,
                path: String::new(),
                message: "One or more existing properties may match.".into(),
                expected: None,
                received: Some(json!(candidates)),
                hint: Some(
                    concat!(
                        "Pass the property_id of the right candidate to the record tools, ",
                        "or repeat with confirm_new: true if this is a different property. ",
                        "Ask the user when unsure."
                    )
                    .into(),
                ),
            }
            .into());
        }
    }
    transaction.create_property(input)
}
