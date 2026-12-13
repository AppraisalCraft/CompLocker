use crate::{
    Store, StoreError, Transaction, WriteStatus, Written,
    duplicate::check_revision,
    identity::{insert, live, new_row, problem, update, uppercase_alphanumeric, written},
    rows::AreaRow,
    schema::area,
};
use complocker_core::{
    geography::{
        AreaDeletion, AreaInput, AreaListing, AreaReference, AreaSummary, AreaView, Boundary,
    },
    id::Id,
    problem::ProblemCode,
};
use diesel::prelude::*;
use serde_json::{Value, json, to_value};

type ListingColumns = (
    String,
    i32,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn listing(
    (id, revision, name, category, description, source_record_id): ListingColumns,
) -> Result<AreaListing, StoreError> {
    Ok(AreaListing {
        id: Id::parse(&id)?,
        revision,
        name,
        category,
        description,
        source_record_id: source_record_id.as_deref().map(Id::parse).transpose()?,
    })
}

pub(crate) fn parse_boundary(value: &Value, path: &str) -> Result<Boundary, StoreError> {
    Boundary::parse(value, path).map_err(StoreError::Problems)
}

impl Transaction<'_> {
    pub fn save_area(&mut self, input: &AreaInput) -> Result<(Written, AreaSummary), StoreError> {
        let normalized = uppercase_alphanumeric(&input.name);
        if normalized.is_empty() {
            return Err(problem(
                ProblemCode::InvalidValue,
                "name",
                "An area needs a name with at least one letter or digit.",
                json!(input.name),
            )
            .into());
        }
        let boundary = parse_boundary(&input.boundary, "boundary")?;
        if let Some(source) = &input.source_record_id {
            self.require_in_locker("source_record", source, "source_record_id")?;
        }
        let stored = match (input.id, input.revision) {
            (None, Some(_)) => {
                return Err(problem(
                    ProblemCode::MissingRequired,
                    "id",
                    "A revision needs the id of the area to replace.",
                    json!(null),
                )
                .into());
            }
            (None, None) => None,
            (Some(id), revision) => {
                let row = self.live_area(&id, "id")?;
                check_revision(revision, row.revision)?;
                Some(row)
            }
        };
        let mut taken = live!(self, area)
            .filter(area::name_normalized.eq(&normalized))
            .into_boxed();
        if let Some(row) = &stored {
            taken = taken.filter(area::id.ne(&row.id));
        }
        if let Some((id, revision)) = taken
            .select((area::id, area::revision))
            .first::<(String, i32)>(self.connection)
            .optional()?
        {
            let mut issue = problem(
                ProblemCode::PossibleDuplicate,
                "name",
                "An area with this name exists.",
                json!(input.name),
            );
            issue.hint = Some(format!(
                "Area {id} at revision {revision} has this name. To replace it, pass that id and revision."
            ));
            return Err(issue.into());
        }
        let summary = AreaSummary::from(&boundary);
        let source_record_id = input.source_record_id.as_ref().map(Id::to_string);
        let written = match stored {
            None => {
                let row = new_row!(
                    self,
                    Id::new_v7(),
                    AreaRow {
                        name: input.name.clone(),
                        name_normalized: normalized,
                        category: input.category.clone(),
                        description: input.description.clone(),
                        boundary_geojson: boundary.canonical_json(),
                        source_record_id: source_record_id
                    }
                );
                let id = insert!(self, area, row);
                written(id, WriteStatus::Created, 1)
            }
            Some(mut row) => {
                let before = to_value(&row)?;
                row.name = input.name.clone();
                row.name_normalized = normalized;
                row.category = input.category.clone();
                row.description = input.description.clone();
                row.boundary_geojson = boundary.canonical_json();
                row.source_record_id = source_record_id;
                update!(self, area, before, row);
                written(Id::parse(&row.id)?, WriteStatus::Updated, row.revision)
            }
        };
        Ok((written, summary))
    }

    pub fn delete_area(&mut self, deletion: &AreaDeletion) -> Result<(), StoreError> {
        let row = self.live_area(&deletion.id, "id")?;
        check_revision(Some(deletion.revision), row.revision)?;
        let revision = row
            .revision
            .checked_add(1)
            .ok_or_else(|| StoreError::Database("Record revision overflow".into()))?;
        let count = diesel::update(
            live!(self, area)
                .filter(area::id.eq(&row.id))
                .filter(area::revision.eq(row.revision)),
        )
        .set((
            area::deleted_at.eq(self.now_milliseconds),
            area::updated_at.eq(self.now_milliseconds),
            area::revision.eq(revision),
        ))
        .execute(self.connection)?;
        if count != 1 {
            return Err(StoreError::Database("Expected to update one row".into()));
        }
        self.log_delete("area", &deletion.id, row.revision)
    }

    // Used by geographic search, where both paths are `area`.
    pub(crate) fn area_boundary(
        &mut self,
        reference: &AreaReference,
        path: &str,
    ) -> Result<Boundary, StoreError> {
        let row = self.find_area(reference, path, path)?;
        parse_boundary(&serde_json::from_str(&row.boundary_geojson)?, path)
    }

    fn live_area(&mut self, id: &Id, path: &str) -> Result<AreaRow, StoreError> {
        live!(self, area)
            .filter(area::id.eq(id.to_string()))
            .select(AreaRow::as_select())
            .first(self.connection)
            .optional()?
            .ok_or_else(|| {
                problem(
                    ProblemCode::NotFound,
                    path,
                    "No live area has this id.",
                    json!(id),
                )
                .into()
            })
    }

    fn find_area(
        &mut self,
        reference: &AreaReference,
        id_path: &str,
        name_path: &str,
    ) -> Result<AreaRow, StoreError> {
        reference.validate(name_path, id_path)?;
        let name = match (&reference.id, &reference.name) {
            (Some(id), _) => return self.live_area(id, id_path),
            (None, name) => name.as_deref().unwrap_or_default(),
        };
        live!(self, area)
            .filter(area::name_normalized.eq(uppercase_alphanumeric(name)))
            .select(AreaRow::as_select())
            .first(self.connection)
            .optional()?
            .ok_or_else(|| {
                problem(
                    ProblemCode::NotFound,
                    name_path,
                    "No live area has this name.",
                    json!(name),
                )
                .into()
            })
    }
}

impl Store {
    pub fn list_areas(&mut self) -> Result<Vec<AreaListing>, StoreError> {
        self.read(|transaction| {
            live!(transaction, area)
                .order((area::name_normalized, area::id))
                .select((
                    area::id,
                    area::revision,
                    area::name,
                    area::category,
                    area::description,
                    area::source_record_id,
                ))
                .load::<ListingColumns>(transaction.connection)?
                .into_iter()
                .map(listing)
                .collect()
        })
    }

    pub fn get_area(&mut self, reference: &AreaReference) -> Result<AreaView, StoreError> {
        self.read(|transaction| {
            let row = transaction.find_area(reference, "id", "name")?;
            let stored: Value = serde_json::from_str(&row.boundary_geojson)?;
            let boundary = parse_boundary(&stored, "boundary")?;
            Ok(AreaView {
                summary: AreaSummary::from(&boundary),
                boundary: stored,
                listing: listing((
                    row.id,
                    row.revision,
                    row.name,
                    row.category,
                    row.description,
                    row.source_record_id,
                ))?,
            })
        })
    }
}
