use crate::{StoreError, Transaction, WriteStatus, Written, rows::*, schema::*};
use complocker_core::{
    address::{MATCH_SCHEME, address_keys, name_normalized},
    catalog::AttributeDefinition,
    date::{PartialDate, Precision},
    id::Id,
    input::{
        AddressInput, IdentifierInput, Input, NewDocument, ParcelInput, PortfolioInput,
        PropertyInput, SourceReference, StructureInput,
    },
    money::Currency,
    problem::{Problem, ProblemCode},
    validate,
    vocabulary::{ActorKind, PartyKind},
};
use diesel::prelude::*;
use serde_json::{Value, json, to_value};

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyWritten {
    pub written: Written,
    pub address_id: Option<Id>,
    pub parcel_ids: Vec<Id>,
}

pub fn normalize_parcel_number(text: &str) -> String {
    uppercase_alphanumeric(text)
}

pub(crate) fn uppercase_alphanumeric(text: &str) -> String {
    text.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

pub(crate) fn written(id: Id, status: WriteStatus, revision: i32) -> Written {
    Written {
        id,
        status,
        revision,
        review_reset: false,
        cited: false,
        notes: vec![],
    }
}

pub(crate) fn problem(code: ProblemCode, path: &str, message: &str, received: Value) -> Problem {
    Problem {
        code,
        path: path.into(),
        message: message.into(),
        expected: None,
        received: Some(received),
        hint: None,
    }
}

macro_rules! live {
    ($transaction:expr, $table:ident) => {
        $table::table
            .filter($table::locker_id.eq($transaction.locker_id.to_string()))
            .filter($table::deleted_at.is_null())
    };
}

macro_rules! new_row {
    ($transaction:expr, $id:expr, $model:ident { $($field:ident: $value:expr),+ $(,)? } $(,)?) => {
        $model {
            id: $id.to_string(),
            locker_id: $transaction.locker_id.to_string(),
            revision: 1,
            created_at: $transaction.now_milliseconds,
            updated_at: $transaction.now_milliseconds,
            deleted_at: None,
            created_by: Some($transaction.actor_id.to_string()),
            origin_id: None,
            $($field: $value,)+
        }
    };
}

macro_rules! insert {
    ($transaction:expr, $table:ident, $row:expr) => {{
        let row = $row;
        let id = Id::parse(&row.id)?;
        diesel::insert_into($table::table)
            .values(&row)
            .execute($transaction.connection)?;
        $transaction.log_insert(stringify!($table), &id, &to_value(&row)?)?;
        id
    }};
}

pub(crate) use {insert, live, new_row};

// Match the observed revision and deletion state, including child restorations.
macro_rules! update {
    ($transaction:expr, $table:ident, $before:expr, $row:ident) => {{
        let id = Id::parse(&$row.id)?;
        let base = $row.revision;
        $row.revision = base
            .checked_add(1)
            .ok_or_else(|| StoreError::Database("Record revision overflow".into()))?;
        $row.updated_at = $transaction.now_milliseconds;
        let count = diesel::update(
            $table::table
                .filter($table::locker_id.eq($transaction.locker_id.to_string()))
                .filter($table::deleted_at.is($before["deleted_at"].as_i64()))
                .filter($table::id.eq(&$row.id))
                .filter($table::revision.eq(base)),
        )
        .set(&$row)
        .execute($transaction.connection)?;
        if count != 1 {
            return Err(StoreError::Database("Expected to update one row".into()));
        }
        let mut patch = json!({});
        for (key, value) in to_value(&$row)?.as_object().expect("serialized row") {
            if key != "revision" && key != "updated_at" && $before[key] != *value {
                patch[key] = json!([$before[key], value]);
            }
        }
        $transaction.log_update(stringify!($table), &id, base, $row.revision, patch)?;
    }};
}

pub(crate) use update;

impl SpaceRow {
    pub(crate) fn matches_structure(&self, structure: Option<&Id>) -> bool {
        structure.is_none_or(|id| self.structure_id.as_ref() == Some(&id.to_string()))
    }
}

pub(crate) fn portfolio_id(source: &SourceReference, input: &PortfolioInput) -> Id {
    Id::derived(
        &source.source_record_id,
        "sale_portfolio",
        &input.reference,
        "",
    )
}

impl SalePortfolioRow {
    // An omitted field makes no claim about the shared portfolio. Explicit
    // facts must agree because writing a sale cannot edit other sales.
    pub(crate) fn check_facts(
        &self,
        currency: &Currency,
        input: &PortfolioInput,
    ) -> Result<(), Problem> {
        let (path, received) = if currency.as_str() != self.currency {
            ("currency", json!(currency))
        } else if input.total_price.is_some()
            && input.total_price.map(|price| price.0) != self.total_price
        {
            ("portfolio.total_price", json!(input.total_price))
        } else if input.property_count.is_some() && input.property_count != self.property_count {
            ("portfolio.property_count", json!(input.property_count))
        } else if input.name.is_some() && input.name != self.name {
            ("portfolio.name", json!(input.name))
        } else {
            return Ok(());
        };
        Err(problem(
            ProblemCode::InvalidValue,
            path,
            "The reported value disagrees with the shared portfolio for this reference.",
            received,
        ))
    }
}

impl Transaction<'_> {
    pub(crate) fn require_in_locker(
        &mut self,
        table: &str,
        id: &Id,
        path: &str,
    ) -> Result<(), Problem> {
        macro_rules! lookup {
            ($($name:ident),+) => {
                match table {
                    $(stringify!($name) => live!(self, $name)
                        .filter($name::id.eq(id.to_string()))
                        .count()
                        .get_result::<i64>(self.connection),)+
                    _ => return Err(problem(
                        ProblemCode::Internal, path, "Unknown reference table.", json!(table)
                    )),
                }
            };
        }
        match lookup!(
            property,
            source_record,
            parcel,
            structure,
            space,
            party,
            sale_portfolio,
            listing,
            transfer,
            observation,
            sale,
            assessment,
            lease,
            rent_observation,
            operating_statement,
            address,
            source,
            actor,
            area
        ) {
            Ok(1) => Ok(()),
            Ok(_) => {
                let mut issue = problem(
                    ProblemCode::NotFound,
                    path,
                    "Record is not in this locker.",
                    json!(id),
                );
                if table == "source_record" {
                    issue.hint =
                        Some("Register this source with register_source_document first.".into());
                }
                Err(issue)
            }
            Err(error) => Err(problem(
                ProblemCode::Internal,
                path,
                &error.to_string(),
                json!(id),
            )),
        }
    }

    pub fn register_document(&mut self, document: &NewDocument) -> Result<Written, StoreError> {
        let problems = document.check();
        if !problems.is_empty() {
            return Err(StoreError::Problems(problems));
        }
        let documents =
            live!(self, source_record).filter(source_record::record_kind.eq("document"));
        let id = if let Some(hash) = &document.sha256 {
            let id = Id::for_document(&self.locker_id, hash);
            if let Some(revision) = documents
                .filter(source_record::id.eq(id.to_string()))
                .select(source_record::revision)
                .first(self.connection)
                .optional()?
            {
                return Ok(written(id, WriteStatus::AlreadyRegistered, revision));
            }
            id
        } else {
            if !document.distinct
                && let Some((existing, revision)) = documents
                    .filter(source_record::file_name.eq(&document.file_name))
                    .filter(source_record::byte_length.is(document.byte_length))
                    .order((source_record::created_at, source_record::id))
                    .select((source_record::id, source_record::revision))
                    .first::<(String, i32)>(self.connection)
                    .optional()?
            {
                let id = Id::parse(&existing)?;
                if document.reuse {
                    return Ok(written(id, WriteStatus::AlreadyRegistered, revision));
                }
                let mut issue = problem(
                    ProblemCode::PossibleDuplicate,
                    "sha256",
                    "A document with this name and length exists.",
                    json!(id),
                );
                issue.hint = Some(
                    "Pass sha256, or reuse: true if this is the same file, or distinct: true if it is a different file.".into(),
                );
                return Err(issue.into());
            }
            Id::new_v7()
        };
        let existing = live!(self, source)
            .filter(source::kind.eq(&document.source_kind))
            .filter(source::name.eq(&document.source_name))
            .order(source::id)
            .select(source::id)
            .first::<String>(self.connection)
            .optional()?;
        let source_id = match existing {
            Some(value) => value,
            None => {
                let row = new_row!(
                    self,
                    Id::new_v7(),
                    SourceRow {
                        kind: document.source_kind.clone(),
                        name: document.source_name.clone(),
                        namespace: None,
                        redistributable: None,
                        license_note: None
                    }
                );
                insert!(self, source, row).to_string()
            }
        };
        let capture_method = match self.actor_kind {
            ActorKind::Mcp => "language_model_extraction",
            ActorKind::User => "manual",
            ActorKind::Rest | ActorKind::Import | ActorKind::Sync | ActorKind::System => "import",
        };
        let row = new_row!(
            self,
            id,
            SourceRecordRow {
                source_id: source_id,
                record_kind: "document".into(),
                external_id: None,
                file_name: Some(document.file_name.clone()),
                media_type: document.media_type.clone(),
                byte_length: document.byte_length,
                document_date: document.document_date.map(|date| date.start.to_string()),
                document_date_precision: document
                    .document_date
                    .map_or(Precision::Day, |date| date.precision)
                    .to_string(),
                capture_method: capture_method.into(),
                retrieved_at: self.now_milliseconds,
                source_modified_at: None,
                url: None,
                payload: None,
                payload_sha256: document.sha256.clone(),
                artifact_id: None,
                confidence: None,
                supersedes_id: None
            }
        );
        insert!(self, source_record, row);
        Ok(written(id, WriteStatus::Created, 1))
    }

    pub fn define_attribute(&mut self, definition: &AttributeDefinition) -> Result<Id, StoreError> {
        self.define_attribute_with_label(definition, &definition.key)
    }

    pub fn define_attribute_with_label(
        &mut self,
        definition: &AttributeDefinition,
        label: &str,
    ) -> Result<Id, StoreError> {
        self.catalog.with_attributes(vec![definition.clone()])?;
        let row = new_row!(
            self,
            Id::new_v7(),
            FieldDefinitionRow {
                applies_to: definition.applies_to.clone(),
                key: definition.key.clone(),
                value_type: definition.value_type.clone(),
                unit: None,
                options: Some(serde_json::to_string(&definition.allowed)?),
                use_scope: None,
                label: label.into(),
                description: Some(definition.description.clone()),
                mappings: None
            }
        );
        let id = insert!(self, field_definition, row);
        self.catalog_dirty = true;
        Ok(id)
    }

    pub fn create_property(
        &mut self,
        input: &PropertyInput,
    ) -> Result<PropertyWritten, StoreError> {
        self.write_property(Id::new_v7(), None, input)
    }

    pub fn update_property(
        &mut self,
        id: &Id,
        base_revision: i32,
        input: &PropertyInput,
    ) -> Result<PropertyWritten, StoreError> {
        self.write_property(*id, Some(base_revision), input)
    }

    fn write_property(
        &mut self,
        id: Id,
        base_revision: Option<i32>,
        input: &PropertyInput,
    ) -> Result<PropertyWritten, StoreError> {
        // JSON encodes nonfinite floats as null, losing invalid typed coordinates.
        let problems = input.check();
        if !problems.is_empty() {
            return Err(StoreError::Problems(problems));
        }
        let parsed = validate::parse::<PropertyInput>(&to_value(input)?, "", self.catalog)
            .map_err(StoreError::Problems)?;
        let input = parsed.value;
        let parcel = if let Some(parcel) = &input.parcel {
            let normalized = normalize_parcel_number(&parcel.parcel_number);
            if normalized.is_empty() {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    "parcel.parcel_number",
                    "A parcel number needs at least one letter or digit.",
                    json!(parcel.parcel_number),
                )
                .into());
            }
            Some((parcel, normalized))
        } else {
            None
        };
        if let Some(parent) = input.parent_property_id {
            self.require_in_locker("property", &parent, "parent_property_id")?;
            if parent == id {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    "parent_property_id",
                    "A property cannot contain itself.",
                    json!(parent),
                )
                .into());
            }
        }
        let identifiers =
            input
                .identifiers
                .iter()
                .enumerate()
                .map(|(index, value)| (format!("identifiers[{index}].scheme"), value))
                .chain(input.parcel.iter().flat_map(|parcel| {
                    parcel.identifiers.iter().enumerate().map(|(index, value)| {
                        (format!("parcel.identifiers[{index}].scheme"), value)
                    })
                }));
        for (path, value) in identifiers {
            match value.scheme.as_str() {
                "reso_listing_key" | "reso_listing_id" => {
                    let mut issue = problem(
                        ProblemCode::InvalidValue,
                        &path,
                        "This identifier belongs to a listing.",
                        json!(value.scheme),
                    );
                    issue.hint = Some("Put listing identifiers on the listing.".into());
                    return Err(issue.into());
                }
                "universal_parcel_id" if input.parcel.is_none() => {
                    return Err(problem(
                        ProblemCode::MissingRequired,
                        "parcel",
                        "A parcel identifier requires a parcel.",
                        Value::Null,
                    )
                    .into());
                }
                _ => {}
            }
        }
        let mut row = if let Some(base) = base_revision {
            self.require_in_locker("property", &id, "property_id")?;
            let row = live!(self, property)
                .filter(property::id.eq(id.to_string()))
                .select(PropertyRow::as_select())
                .first(self.connection)?;
            if row.revision != base {
                return Err(problem(
                    ProblemCode::StaleRevision,
                    "base_revision",
                    "The property has changed.",
                    json!(row.revision),
                )
                .into());
            }
            row
        } else {
            new_row!(
                self,
                id,
                PropertyRow {
                    merged_into_id: None,
                    name: None,
                    name_normalized: None,
                    use_class: None,
                    use_type: None,
                    parent_property_id: None,
                    latitude: None,
                    longitude: None,
                    geocode_accuracy: None
                }
            )
        };
        let before = to_value(&row)?;
        if let Some(name) = input.name {
            row.name_normalized = name_normalized(&name);
            row.name = Some(name);
        }
        row.use_class = input.use_class.map(|code| code.0).or(row.use_class);
        row.use_type = input.use_type.map(|code| code.0).or(row.use_type);
        row.parent_property_id = input
            .parent_property_id
            .map(|parent| parent.to_string())
            .or(row.parent_property_id);
        row.latitude = input.latitude.or(row.latitude);
        row.longitude = input.longitude.or(row.longitude);
        row.geocode_accuracy = input.geocode_accuracy.or(row.geocode_accuracy);
        let mut result = if base_revision.is_some() {
            update!(self, property, before, row);
            written(id, WriteStatus::Updated, row.revision)
        } else {
            insert!(self, property, row);
            written(id, WriteStatus::Created, 1)
        };
        result.notes = parsed.notes;
        let address_id = input
            .address
            .as_ref()
            .map(|address| self.link_address(&id, address))
            .transpose()?;
        let parcel_id = parcel
            .map(|(parcel, normalized)| self.link_parcel(&id, parcel, normalized))
            .transpose()?;
        for identifier in input
            .identifiers
            .iter()
            .chain(input.parcel.iter().flat_map(|parcel| &parcel.identifiers))
        {
            if let Some(parcel) = parcel_id
                && identifier.scheme == "universal_parcel_id"
            {
                self.ensure_identifier("parcel", &parcel, identifier)?;
            } else {
                self.ensure_identifier("property", &id, identifier)?;
            }
        }
        self.touch(&id);
        Ok(PropertyWritten {
            written: result,
            address_id,
            parcel_ids: parcel_id.into_iter().collect(),
        })
    }

    fn link_address(&mut self, property_id: &Id, input: &AddressInput) -> Result<Id, StoreError> {
        let keys = address_keys(input);
        let row = new_row!(
            self,
            Id::new_v7(),
            AddressRow {
                merged_into_id: None,
                country: input.country.clone(),
                unparsed_address: input.unparsed_address.clone(),
                street_number: input.street_number.clone(),
                street_direction_prefix: input.street_dir_prefix.clone(),
                street_name: input.street_name.clone(),
                street_suffix: input.street_suffix.clone(),
                street_direction_suffix: input.street_dir_suffix.clone(),
                unit_type: input.unit_type.clone(),
                unit_number: input.unit_number.clone(),
                sublocality: input.sublocality.clone(),
                city: input.city.clone(),
                region: input.region.clone(),
                postal_code: input.postal_code.clone(),
                administrative_area: input.administrative_area.clone(),
                administrative_area_code: input.administrative_area_code.clone(),
                latitude: input.latitude,
                longitude: input.longitude,
                geocode_accuracy: input.geocode_accuracy.clone(),
                street_key: keys.as_ref().map(|keys| keys.street_key.clone()),
                postal_key: keys.as_ref().and_then(|keys| keys.postal_key.clone()),
                locality_key: keys.and_then(|keys| keys.locality_key),
                match_scheme: Some(MATCH_SCHEME.into()),
                attributes: serde_json::to_string(&input.attributes)?
            }
        );
        let linked = live!(self, property_address)
            .filter(property_address::property_id.eq(property_id.to_string()))
            .filter(property_address::role.eq("situs"))
            .select(property_address::address_id);
        let addresses = live!(self, address)
            .filter(address::id.eq_any(linked))
            .select(AddressRow::as_select())
            .load(self.connection)?;
        let primary = addresses.is_empty();
        for existing in addresses {
            if same_address(&existing, &row) {
                return Ok(Id::parse(&existing.id)?);
            }
        }
        let id = insert!(self, address, row);
        let link = new_row!(
            self,
            Id::new_v7(),
            PropertyAddressRow {
                property_id: property_id.to_string(),
                address_id: id.to_string(),
                role: "situs".into(),
                is_primary: primary,
                valid_from_date: None,
                valid_to_date: None
            }
        );
        insert!(self, property_address, link);
        Ok(id)
    }

    fn link_parcel(
        &mut self,
        property_id: &Id,
        input: &ParcelInput,
        normalized: String,
    ) -> Result<Id, StoreError> {
        let existing = live!(self, parcel)
            .filter(parcel::jurisdiction_code.eq(&input.jurisdiction_code))
            .filter(parcel::parcel_number_normalized.eq(&normalized))
            .order(parcel::id)
            .select(parcel::id)
            .first::<String>(self.connection)
            .optional()?;
        let id = if let Some(existing) = existing {
            Id::parse(&existing)?
        } else {
            let row = new_row!(
                self,
                Id::new_v7(),
                ParcelRow {
                    merged_into_id: None,
                    jurisdiction_code: input.jurisdiction_code.clone(),
                    parcel_number: input.parcel_number.clone(),
                    parcel_number_normalized: normalized,
                    unit_designator: input.unit_designator.clone(),
                    legal_description: input.legal_description.clone(),
                    land_area: input.land_area.map(|area| area.value),
                    land_area_unit: input.land_area.map(|area| area.unit.to_string()),
                    boundary_geojson: input.boundary_geojson.as_ref().map(Value::to_string),
                    retired_date: input.retired_date.map(|date| date.start.to_string()),
                    attributes: serde_json::to_string(&input.attributes)?
                }
            );
            insert!(self, parcel, row)
        };
        let links = live!(self, property_parcel)
            .filter(property_parcel::property_id.eq(property_id.to_string()))
            .select(property_parcel::parcel_id)
            .load::<String>(self.connection)?;
        if !links.contains(&id.to_string()) {
            let link = new_row!(
                self,
                Id::new_v7(),
                PropertyParcelRow {
                    property_id: property_id.to_string(),
                    parcel_id: id.to_string(),
                    is_primary: links.is_empty(),
                    valid_from_date: None,
                    valid_to_date: None
                }
            );
            insert!(self, property_parcel, link);
        }
        Ok(id)
    }

    pub(crate) fn ensure_identifier(
        &mut self,
        kind: &str,
        id: &Id,
        input: &IdentifierInput,
    ) -> Result<(), StoreError> {
        let namespace = input.namespace.as_deref().unwrap_or_default();
        let normalized = uppercase_alphanumeric(&input.value);
        let existing = live!(self, identifier)
            .filter(identifier::subject_kind.eq(kind))
            .filter(identifier::subject_id.eq(id.to_string()))
            .filter(identifier::scheme.eq(&input.scheme))
            .filter(identifier::namespace.eq(namespace))
            .filter(identifier::value_normalized.eq(&normalized))
            .count()
            .get_result::<i64>(self.connection)?;
        if existing == 0 {
            let row = new_row!(
                self,
                Id::new_v7(),
                IdentifierRow {
                    subject_kind: kind.into(),
                    subject_id: id.to_string(),
                    scheme: input.scheme.clone(),
                    namespace: namespace.into(),
                    value: input.value.clone(),
                    value_normalized: normalized
                }
            );
            insert!(self, identifier, row);
        }
        Ok(())
    }

    pub(crate) fn find_structure(
        &mut self,
        property: &Id,
        input: &StructureInput,
    ) -> Result<Option<StructureRow>, StoreError> {
        Ok(live!(self, structure)
            .filter(structure::property_id.eq(property.to_string()))
            .filter(structure::kind.eq(&input.kind))
            .filter(structure::ordinal.eq(input.ordinal))
            .order(structure::id)
            .select(StructureRow::as_select())
            .first(self.connection)
            .optional()?)
    }

    pub fn ensure_structure(
        &mut self,
        property: &Id,
        input: &StructureInput,
    ) -> Result<Id, StoreError> {
        self.require_in_locker("property", property, "property_id")?;
        let from = day(input.valid_from_date.as_ref(), "valid_from_date")?;
        let to = day(input.valid_to_date.as_ref(), "valid_to_date")?;
        let existing = self.find_structure(property, input)?;
        if let Some(mut row) = existing {
            let before = to_value(&row)?;
            if merge_dates(&mut row.valid_from_date, &mut row.valid_to_date, from, to) {
                update!(self, structure, before, row);
                self.touch(property);
            }
            return Ok(Id::parse(&row.id)?);
        }
        let row = new_row!(
            self,
            Id::new_v7(),
            StructureRow {
                property_id: property.to_string(),
                kind: input.kind.clone(),
                label: input.label.clone(),
                ordinal: input.ordinal,
                valid_from_date: from,
                valid_to_date: to
            }
        );
        let id = insert!(self, structure, row);
        self.touch(property);
        Ok(id)
    }

    pub(crate) fn find_space(
        &mut self,
        property: &Id,
        identifier: &str,
    ) -> Result<Option<SpaceRow>, StoreError> {
        Ok(live!(self, space)
            .filter(space::property_id.eq(property.to_string()))
            .filter(space::identifier.eq(identifier))
            .order(space::id)
            .select(SpaceRow::as_select())
            .first(self.connection)
            .optional()?)
    }

    pub fn ensure_space(
        &mut self,
        property: &Id,
        structure: Option<&Id>,
        identifier: &str,
        kind: &str,
        valid_from: Option<&PartialDate>,
        valid_to: Option<&PartialDate>,
    ) -> Result<Id, StoreError> {
        self.require_in_locker("property", property, "property_id")?;
        if let Some(building) = structure {
            self.require_in_locker("structure", building, "structure_id")?;
            let owner = live!(self, structure)
                .filter(structure::id.eq(building.to_string()))
                .select(structure::property_id)
                .first::<String>(self.connection)?;
            if owner != property.to_string() {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    "structure_id",
                    "Structure belongs to another property.",
                    json!(building),
                )
                .into());
            }
        }
        let from = day(valid_from, "valid_from_date")?;
        let to = day(valid_to, "valid_to_date")?;
        let existing = self.find_space(property, identifier)?;
        if let Some(mut row) = existing {
            if !row.matches_structure(structure) {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    "structure_id",
                    "This space is not linked to the specified structure.",
                    json!(structure),
                )
                .into());
            }
            let before = to_value(&row)?;
            if merge_dates(&mut row.valid_from_date, &mut row.valid_to_date, from, to) {
                update!(self, space, before, row);
                self.touch(property);
            }
            return Ok(Id::parse(&row.id)?);
        }
        let row = new_row!(
            self,
            Id::new_v7(),
            SpaceRow {
                property_id: property.to_string(),
                structure_id: structure.map(Id::to_string),
                identifier: identifier.into(),
                kind: kind.into(),
                valid_from_date: from,
                valid_to_date: to
            }
        );
        let id = insert!(self, space, row);
        self.touch(property);
        Ok(id)
    }

    pub fn ensure_party(&mut self, kind: PartyKind, name: &str) -> Result<Id, StoreError> {
        let normalized = uppercase_alphanumeric(name);
        if normalized.is_empty() {
            return Err(problem(
                ProblemCode::InvalidValue,
                "name",
                "A party needs a name.",
                json!(name),
            )
            .into());
        }
        if let Some(id) = live!(self, party)
            .filter(party::kind.eq(kind.as_str()))
            .filter(party::name_normalized.eq(&normalized))
            .order(party::id)
            .select(party::id)
            .first::<String>(self.connection)
            .optional()?
        {
            return Ok(Id::parse(&id)?);
        }
        let row = new_row!(
            self,
            Id::new_v7(),
            PartyRow {
                merged_into_id: None,
                kind: kind.to_string(),
                name: name.into(),
                name_normalized: normalized
            }
        );
        Ok(insert!(self, party, row))
    }

    pub(crate) fn find_portfolio(
        &mut self,
        id: &Id,
    ) -> Result<Option<SalePortfolioRow>, StoreError> {
        Ok(live!(self, sale_portfolio)
            .filter(sale_portfolio::id.eq(id.to_string()))
            .select(SalePortfolioRow::as_select())
            .first(self.connection)
            .optional()?)
    }

    pub fn ensure_portfolio(
        &mut self,
        source: &SourceReference,
        currency: &Currency,
        input: &PortfolioInput,
    ) -> Result<Id, StoreError> {
        self.require_in_locker(
            "source_record",
            &source.source_record_id,
            "source.source_record_id",
        )?;
        let id = portfolio_id(source, input);
        if let Some(stored) = self.find_portfolio(&id)? {
            stored.check_facts(currency, input)?;
            return Ok(id);
        }
        let row = new_row!(
            self,
            id,
            SalePortfolioRow {
                source_record_id: source.source_record_id.to_string(),
                // The portfolio has its own shared locator, independent of the sale.
                source_locator: Some(input.reference.clone()),
                name: input.name.clone(),
                currency: currency.as_str().into(),
                total_price: input.total_price.map(|price| price.0),
                property_count: input.property_count
            }
        );
        Ok(insert!(self, sale_portfolio, row))
    }
}

fn day(date: Option<&PartialDate>, path: &str) -> Result<Option<String>, StoreError> {
    match date {
        Some(date) if date.precision != Precision::Day => Err(problem(
            ProblemCode::InvalidValue,
            path,
            "Expected a full date.",
            json!(date),
        )
        .into()),
        _ => Ok(date.map(|date| date.start.to_string())),
    }
}

fn merge_dates(
    start: &mut Option<String>,
    end: &mut Option<String>,
    from: Option<String>,
    to: Option<String>,
) -> bool {
    let changed = (from.is_some() && from != *start) || (to.is_some() && to != *end);
    if from.is_some() {
        *start = from;
    }
    if to.is_some() {
        *end = to;
    }
    changed
}

// Match the supplied address, including keyless addresses, only within this property's links.
fn same_address(first: &AddressRow, second: &AddressRow) -> bool {
    first.country == second.country
        && first.unparsed_address == second.unparsed_address
        && first.street_number == second.street_number
        && first.street_direction_prefix == second.street_direction_prefix
        && first.street_name == second.street_name
        && first.street_suffix == second.street_suffix
        && first.street_direction_suffix == second.street_direction_suffix
        && first.unit_type == second.unit_type
        && first.unit_number == second.unit_number
        && first.sublocality == second.sublocality
        && first.city == second.city
        && first.region == second.region
        && first.postal_code == second.postal_code
        && first.administrative_area == second.administrative_area
        && first.administrative_area_code == second.administrative_area_code
        && first.latitude == second.latitude
        && first.longitude == second.longitude
        && first.geocode_accuracy == second.geocode_accuracy
        && first.attributes == second.attributes
}
