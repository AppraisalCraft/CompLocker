use crate::{
    Store, StoreError, Transaction, Written,
    identity::{insert, live, new_row, problem},
    observation::area,
    rows::*,
    schema::{property, *},
};
use complocker_core::{
    date::PartialDate,
    id::Id,
    input::*,
    problem::ProblemCode,
    validate,
    vocabulary::{ActorKind, LookupCode},
};
use diesel::{
    prelude::*,
    sql_types::{BigInt, Integer, Nullable, Text},
};
use serde_json::{Value, json, to_value};

#[derive(Default, Debug, Clone)]
pub struct UnverifiedFilter {
    pub source_record_id: Option<Id>,
    pub created_by: Option<Id>,
    pub created_since: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(QueryableByName)]
struct Record {
    #[diesel(sql_type=Integer)]
    revision: i32,
    #[diesel(sql_type=Text)]
    review_status: String,
    #[diesel(sql_type=Nullable<Text>)]
    created_by: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    property_id: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    observation_id: Option<String>,
}

pub(crate) fn reviewable(kind: Kind) -> Result<&'static str, StoreError> {
    match kind {
        Kind::Property | Kind::Document => Err(problem(
            ProblemCode::InvalidValue,
            "kind",
            "Expected evidence or an observation.",
            json!(kind),
        )
        .into()),
        _ => Ok(kind.as_str()),
    }
}

impl Transaction<'_> {
    fn record(&mut self, kind: Kind, id: &Id) -> Result<Record, StoreError> {
        let table = reviewable(kind)?;
        let observation = match kind {
            Kind::Sale | Kind::Lease | Kind::Listing => "observation_id",
            _ => "NULL",
        };
        diesel::sql_query(format!(
            "SELECT revision, review_status, created_by, property_id, {observation} AS observation_id
             FROM {table} WHERE id=? AND locker_id=? AND deleted_at IS NULL"
        ))
        .bind::<Text, _>(id.to_string())
        .bind::<Text, _>(self.locker_id.to_string())
        .get_result(self.connection)
        .optional()?
        .ok_or_else(|| {
            problem(ProblemCode::NotFound, "id", "Record is not in this locker.", json!(id)).into()
        })
    }
    fn input_json(&mut self, kind: Kind, id: &Id) -> Result<Value, StoreError> {
        Ok(match kind {
            Kind::Observation => to_value(self.load_observation(id)?)?,
            Kind::Sale => to_value(self.load_sale(id)?)?,
            Kind::Lease => to_value(self.load_lease(id)?)?,
            Kind::Listing => to_value(self.load_listing(id)?)?,
            Kind::RentObservation => to_value(self.load_rent_observation(id)?)?,
            Kind::OperatingStatement => to_value(self.load_operating_statement(id)?)?,
            Kind::Assessment => to_value(self.load_assessment(id)?)?,
            Kind::Transfer => to_value(self.load_transfer(id)?)?,
            Kind::Property | Kind::Document => {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    "kind",
                    "Expected evidence or an observation.",
                    json!(kind),
                )
                .into());
            }
        })
    }
    fn document_json(&mut self, id: &Id) -> Result<Value, StoreError> {
        let (row, source_kind, source_name) = live!(self, source_record)
            .inner_join(source::table)
            .filter(source_record::id.eq(id.to_string()))
            .filter(source_record::record_kind.eq("document"))
            .filter(source::locker_id.eq(self.locker_id.to_string()))
            .filter(source::deleted_at.is_null())
            .select((SourceRecordRow::as_select(), source::kind, source::name))
            .first::<(SourceRecordRow, String, String)>(self.connection)
            .optional()?
            .ok_or_else(|| {
                problem(
                    ProblemCode::NotFound,
                    "id",
                    "Document is not in this locker.",
                    json!(id),
                )
            })?;
        let mut value = to_value(NewDocument {
            file_name: row
                .file_name
                .ok_or_else(|| StoreError::Database("Missing document file name.".into()))?,
            media_type: row.media_type,
            sha256: row.payload_sha256,
            byte_length: row.byte_length,
            document_date: crate::evidence::date(row.document_date, &row.document_date_precision)?,
            source_kind,
            source_name,
            reuse: false,
            distinct: false,
        })?;
        value["revision"] = json!(row.revision);
        Ok(value)
    }
    fn property_json(&mut self, id: &Id) -> Result<Value, StoreError> {
        self.require_in_locker("property", id, "id")?;
        let row = live!(self, property)
            .filter(property::id.eq(id.to_string()))
            .select(PropertyRow::as_select())
            .first(self.connection)?;
        let address = live!(self, property_address)
            .inner_join(address::table)
            .filter(property_address::property_id.eq(&row.id))
            .filter(property_address::role.eq("situs"))
            .filter(address::locker_id.eq(&row.locker_id))
            .filter(address::deleted_at.is_null())
            .order((property_address::is_primary.desc(), address::id))
            .select(AddressRow::as_select())
            .first(self.connection)
            .optional()?;
        let address_id = address.as_ref().map(|address| address.id.clone());
        let address = if let Some(address) = address {
            Some(AddressInput {
                country: address.country,
                unparsed_address: address.unparsed_address,
                street_number: address.street_number,
                street_dir_prefix: address.street_direction_prefix,
                street_name: address.street_name,
                street_suffix: address.street_suffix,
                street_dir_suffix: address.street_direction_suffix,
                unit_number: address.unit_number,
                unit_type: address.unit_type,
                city: address.city,
                sublocality: address.sublocality,
                region: address.region,
                administrative_area: address.administrative_area,
                administrative_area_code: address.administrative_area_code,
                postal_code: address.postal_code,
                latitude: address.latitude,
                longitude: address.longitude,
                geocode_accuracy: address.geocode_accuracy,
                attributes: serde_json::from_str(&address.attributes)?,
            })
        } else {
            None
        };
        let parcels = live!(self, property_parcel)
            .inner_join(parcel::table)
            .filter(property_parcel::property_id.eq(&row.id))
            .filter(parcel::locker_id.eq(&row.locker_id))
            .filter(parcel::deleted_at.is_null())
            .order((property_parcel::is_primary.desc(), parcel::id))
            .select(ParcelRow::as_select())
            .load(self.connection)?;
        let parcel_ids: Vec<_> = parcels.iter().map(|parcel| parcel.id.clone()).collect();
        let parcel = if let Some(parcel) = parcels.into_iter().next() {
            Some(ParcelInput {
                jurisdiction_code: parcel.jurisdiction_code,
                parcel_number: parcel.parcel_number,
                unit_designator: parcel.unit_designator,
                legal_description: parcel.legal_description,
                land_area: area(parcel.land_area, parcel.land_area_unit)?,
                boundary_geojson: parcel
                    .boundary_geojson
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
                retired_date: parcel
                    .retired_date
                    .as_deref()
                    .map(PartialDate::parse)
                    .transpose()?,
                attributes: serde_json::from_str(&parcel.attributes)?,
                identifiers: self.load_identifiers("parcel", &parcel.id)?,
            })
        } else {
            None
        };
        let mut value = to_value(PropertyInput {
            name: row.name,
            use_class: row.use_class.map(LookupCode),
            use_type: row.use_type.map(LookupCode),
            parent_property_id: row
                .parent_property_id
                .as_deref()
                .map(Id::parse)
                .transpose()?,
            latitude: row.latitude,
            longitude: row.longitude,
            geocode_accuracy: row.geocode_accuracy,
            address,
            parcel,
            identifiers: self.load_identifiers("property", &row.id)?,
        })?;
        value["parcel_ids"] = json!(parcel_ids);
        value["address_id"] = json!(address_id);
        value["revision"] = json!(row.revision);
        Ok(value)
    }
}

impl Store {
    pub fn get_record(&mut self, kind: Kind, id: &Id) -> Result<Value, StoreError> {
        self.get_record_with(kind, id, None, false)
    }
    pub fn get_record_with(
        &mut self,
        kind: Kind,
        id: &Id,
        per_area_unit: Option<complocker_core::units::AreaUnit>,
        allow_later: bool,
    ) -> Result<Value, StoreError> {
        self.read(|transaction| {
            let mut value = if kind == Kind::Document {
                transaction.document_json(id)?
            } else if kind == Kind::Property {
                transaction.property_json(id)?
            } else {
                let row = transaction.record(kind, id)?;
                let mut input = transaction.input_json(kind, id)?;
                input["revision"] = json!(row.revision);
                input["review_status"] = json!(row.review_status);
                if let Some(fields) = input.as_object_mut()
                    && fields.remove("observation").is_some()
                {
                    fields.insert("observation_id".into(), json!(row.observation_id));
                }
                input
            };
            if matches!(kind, Kind::Sale | Kind::Lease) {
                value["derived"] = transaction
                    .projection(kind, id, allow_later)?
                    .derived(per_area_unit);
            }
            value["kind"] = json!(kind);
            value["id"] = json!(id);
            Ok(value)
        })
    }

    pub fn update_record(
        &mut self,
        actor: &Id,
        kind: Kind,
        id: &Id,
        base_revision: i32,
        patch: &Value,
        reset_review: bool,
    ) -> Result<Written, StoreError> {
        self.write(actor, |transaction| {
            let mut input = transaction.input_json(kind, id)?;
            for key in [
                "kind",
                "id",
                "revision",
                "review_status",
                "observation_id",
                "derived",
                "address_id",
                "parcel_ids",
            ] {
                if let Some(value) = patch.get(key) {
                    return Err(problem(
                        ProblemCode::UnknownField,
                        key,
                        "This field is read-only.",
                        value.clone(),
                    )
                    .into());
                }
            }
            // The document and locator determine the replay identity. A patch
            // may repeat them, but must not give that identity to another row.
            let source = input["source"].clone();
            json_patch::merge(&mut input, patch);
            if !source.is_null() {
                for field in ["source_record_id", "locator"] {
                    if source[field] != input["source"][field] {
                        return Err(problem(
                            ProblemCode::LocatorConflict,
                            &format!("source.{field}"),
                            "A correction cannot change the source document or locator.",
                            input["source"][field].clone(),
                        ).into());
                    }
                }
            }
            macro_rules! save {
                ($record:ty,$method:ident $(,$children:ident)?) => {{
                    let mut parsed = validate::parse::<$record>(&input, "", transaction.catalog)
                        .map_err(StoreError::Problems)?;
                    parsed.value.revision = Some(base_revision);
                    parsed.value.reset_review = Some(reset_review);
                    // A full typed update uses None to leave children alone.
                    // Translate an explicit JSON null to an empty replacement.
                    $(
                        match patch.get(stringify!($children)) {
                            None => parsed.value.$children = None,
                            Some(Value::Null) => parsed.value.$children = Some(vec![]),
                            _ => {}
                        }
                    )?
                    let clear_parties = patch.get("parties").is_some() && parsed.value.parties.is_empty();
                    if patch.get("parties").is_none() {
                        parsed.value.parties.clear();
                    }
                    let mut written =
                        transaction.$method(&parsed.value, OnDuplicate::Update, Some(id))?;
                    if clear_parties {
                        transaction.soft_delete("party_role","subject_id",id,Some(kind.as_str()))?;
                    }
                    written.notes = parsed.notes;
                    Ok(written)
                }};
            }
            match kind {
                Kind::Observation => {
                    transaction.update_observation(id, base_revision, &input, reset_review)
                }
                Kind::Sale => save!(NewSale, save_sale, components),
                Kind::Lease => save!(NewLease, save_lease, terms),
                Kind::Listing => save!(NewListing, save_listing, events),
                Kind::RentObservation => save!(NewRentObservation, save_rent_observation),
                Kind::OperatingStatement => save!(NewOperatingStatement, save_operating_statement, lines),
                Kind::Transfer => save!(NewTransfer, save_transfer),
                Kind::Assessment => save!(NewAssessment, save_assessment),
                Kind::Property | Kind::Document => unreachable!(),
            }
        })
    }
}

impl Store {
    pub fn verify_record(
        &mut self,
        actor: &Id,
        kind: Kind,
        id: &Id,
        method: Option<&str>,
        note: Option<&str>,
    ) -> Result<(), StoreError> {
        self.write(actor, |transaction| {
            if transaction.actor_kind != ActorKind::User {
                return Err(problem(
                    ProblemCode::ToolDisabled,
                    "",
                    "Only the owner can verify a record.",
                    json!(id),
                )
                .into());
            }
            let table = reviewable(kind)?;
            let record = transaction.record(kind, id)?;
            let revision = record
                .revision
                .checked_add(1)
                .ok_or_else(|| StoreError::Database("Record revision overflow".into()))?;
            diesel::sql_query(format!(
                "UPDATE {table} SET review_status='verified', revision=?, updated_at=?
                 WHERE id=? AND locker_id=? AND deleted_at IS NULL"
            ))
            .bind::<Integer, _>(revision)
            .bind::<BigInt, _>(transaction.now_milliseconds)
            .bind::<Text, _>(id.to_string())
            .bind::<Text, _>(transaction.locker_id.to_string())
            .execute(transaction.connection)?;
            transaction.log_update(
                table,
                id,
                record.revision,
                revision,
                json!({"review_status":[record.review_status,"verified"]}),
            )?;
            let confirmation = new_row!(
                transaction,
                Id::new_v7(),
                VerificationRow {
                    subject_kind: table.to_owned(),
                    subject_id: id.to_string(),
                    field: None,
                    status: "verified".into(),
                    method: method.map(str::to_owned),
                    verified_with: None,
                    verified_date: None,
                    note: note.map(str::to_owned),
                }
            );
            insert!(transaction, verification, confirmation);
            if let Some(property) = record.property_id {
                transaction.touch(&Id::parse(&property)?);
            }
            Ok(())
        })
    }

    pub fn retract_record(&mut self, actor: &Id, kind: Kind, id: &Id) -> Result<(), StoreError> {
        self.write(actor, |transaction| {
            let table = reviewable(kind)?;
            let record = transaction.record(kind, id)?;
            if transaction.actor_kind != ActorKind::User
                && (record.review_status != "unverified"
                    || record.created_by != Some(actor.to_string()))
            {
                let mut issue = problem(
                    ProblemCode::InvalidValue,
                    "id",
                    "Automated callers can retract only their own unverified records.",
                    json!(id),
                );
                issue.hint = Some("Only the owner can retract this record.".into());
                return Err(issue.into());
            }
            let linked_sales = live!(transaction, sale);
            let key = id.to_string();
            let linked = match kind {
                Kind::Transfer => {
                    Some(linked_sales.filter(sale::transfer_id.eq(&key)).into_boxed())
                }
                Kind::Listing => Some(linked_sales.filter(sale::listing_id.eq(&key)).into_boxed()),
                Kind::OperatingStatement => Some(
                    linked_sales
                        .filter(sale::statement_id.eq(&key))
                        .into_boxed(),
                ),
                _ => None,
            };
            if let Some(query) = linked
                && diesel::select(diesel::dsl::exists(query))
                    .get_result::<bool>(transaction.connection)?
            {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    "id",
                    "Unlink this record from its sales before retracting it.",
                    json!(id),
                )
                .into());
            }
            let children: &[(&str, &str)] = match kind {
                Kind::Sale => &[("sale_component", "sale_id")],
                Kind::Lease => &[("lease_term", "lease_id")],
                Kind::Listing => &[("listing_event", "listing_id")],
                Kind::OperatingStatement => &[("statement_line", "statement_id")],
                Kind::Observation => &[
                    ("feature", "observation_id"),
                    ("space_state", "observation_id"),
                    ("structure_state", "observation_id"),
                    ("site_state", "observation_id"),
                ],
                _ => &[],
            };
            for (child, column) in children {
                transaction.soft_delete(child, column, id, None)?;
            }
            for link in ["party_role", "citation", "identifier", "artifact_link"] {
                transaction.soft_delete(link, "subject_id", id, Some(table))?;
            }
            transaction.soft_delete(table, "id", id, None)?;
            if let Some(property) = record.property_id {
                transaction.touch(&Id::parse(&property)?);
            }
            Ok(())
        })
    }
}

impl Transaction<'_> {
    fn soft_delete(
        &mut self,
        table: &str,
        column: &str,
        id: &Id,
        subject: Option<&str>,
    ) -> Result<(), StoreError> {
        #[derive(QueryableByName)]
        struct Deleted {
            #[diesel(sql_type=Text)]
            id: String,
            #[diesel(sql_type=BigInt)]
            revision: i64,
        }
        let scope = if subject.is_some() {
            "subject_kind = ?"
        } else {
            "? IS NULL"
        };
        let deleted = diesel::sql_query(format!(
            "UPDATE {table} SET deleted_at=?1,updated_at=?1,revision=revision+1
             WHERE locker_id=? AND {column}=? AND deleted_at IS NULL AND {scope} RETURNING id,revision"
        ))
        .bind::<BigInt, _>(self.now_milliseconds)
        .bind::<Text, _>(self.locker_id.to_string())
        .bind::<Text, _>(id.to_string())
        .bind::<Nullable<Text>, _>(subject)
        .load::<Deleted>(self.connection)?;
        for row in deleted {
            let revision = i32::try_from(row.revision)
                .map_err(|_| StoreError::Database("Record revision overflow".into()))?;
            self.log_delete(table, &Id::parse(&row.id)?, revision - 1)?;
        }
        Ok(())
    }
}

impl UnverifiedFilter {
    pub fn validated_limit(&self) -> Result<i64, StoreError> {
        let limit = self.limit.unwrap_or(25);
        if !(1..=100).contains(&limit) {
            return Err(problem(
                ProblemCode::InvalidValue,
                "limit",
                "Supply a limit from 1 to 100.",
                json!(limit),
            )
            .into());
        }
        Ok(limit)
    }
}

impl Store {
    pub fn list_unverified(&mut self, filter: &UnverifiedFilter) -> Result<Vec<Value>, StoreError> {
        let limit = filter.validated_limit()?;
        #[derive(QueryableByName)]
        struct Summary {
            #[diesel(sql_type=Text)]
            record: String,
        }
        let sources = [
            ("observation", "method"),
            ("sale", "status"),
            ("listing", "offering_type"),
            ("lease", "lease_type"),
            ("transfer", "document_number"),
            ("rent_observation", "observed_date"),
            ("operating_statement", "period_end_date"),
            ("assessment", "tax_year"),
        ];
        let sources = sources.map(|(table, label)| {
            format!(
                "SELECT '{table}' AS kind, id, property_id, source_record_id, source_locator,
                        created_at, created_by, review_status, trim('{table} ' || coalesce({label},'')) AS summary
                 FROM {table}
                 WHERE locker_id=?1 AND deleted_at IS NULL AND review_status='unverified'
                   AND (?2 IS NULL OR source_record_id=?2) AND (?3 IS NULL OR created_by=?3)
                   AND (?4 IS NULL OR created_at>=?4)"
            )
        }).join(" UNION ALL ");
        let query = format!(
            "WITH records AS ({sources})
             SELECT json_object(
                 'kind', records.kind, 'id', records.id, 'property_id', property_id,
                 'source_record_id', source_record_id, 'source_locator', source_locator,
                 'created_at', records.created_at, 'summary', summary,
                 'review_status', review_status, 'created_by', actor.display_name
             ) AS record
             FROM records LEFT JOIN actor
               ON actor.id=records.created_by AND actor.locker_id=?1 AND actor.deleted_at IS NULL
             ORDER BY records.created_at DESC, records.id DESC LIMIT ?5"
        );
        let rows = diesel::sql_query(query)
            .bind::<Text, _>(self.locker_id.to_string())
            .bind::<Nullable<Text>, _>(filter.source_record_id.map(|id| id.to_string()))
            .bind::<Nullable<Text>, _>(filter.created_by.map(|id| id.to_string()))
            .bind::<Nullable<BigInt>, _>(filter.created_since)
            .bind::<BigInt, _>(limit)
            .load::<Summary>(&mut self.connection)?;
        rows.into_iter()
            .map(|row| Ok(serde_json::from_str(&row.record)?))
            .collect()
    }
}
