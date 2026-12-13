use crate::{
    Store, StoreError, Transaction,
    identity::{live, problem},
    rows::*,
    schema::*,
};
use complocker_core::{
    date::PartialDate,
    derived::{LeaseFacts, RentStep, SaleFacts, lease_metrics, sale_metrics},
    id::Id,
    input::{FeatureInput, GrossRent, Kind, NewLease, PartyInput, SourceReference},
    money::Money,
    problem::ProblemCode,
    resolver::{
        self, FeatureFact, Lifecycle, ObservationFacts, RESOLVER_VERSION, ResolveInput,
        ResolvedState, Subject, Value as Fact,
    },
    units::{Area, AreaUnit, to_square_meters},
    vocabulary::{ActorKind, LeaseTermKind, OfferingType},
};
use diesel::{prelude::*, sql_types::Text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value, json, to_value};

impl Store {
    pub fn resolve_for(
        &mut self,
        kind: Kind,
        evidence_id: &Id,
        allow_later: bool,
    ) -> Result<ResolvedState, StoreError> {
        self.read(|transaction| {
            Ok(transaction
                .projection(kind, evidence_id, allow_later)?
                .state)
        })
    }
    pub fn rebuild_projections(&mut self) -> Result<usize, StoreError> {
        let actor = self.actor(ActorKind::System, "System")?;
        self.write(&actor, |transaction| {
            let locker = transaction.locker_id.to_string();
            diesel::delete(comparable_index::table.filter(comparable_index::locker_id.eq(&locker)))
                .execute(transaction.connection)?;
            diesel::delete(resolved_state::table.filter(resolved_state::locker_id.eq(&locker)))
                .execute(transaction.connection)?;
            diesel::sql_query("DELETE FROM search_full_text WHERE locker_id=?")
                .bind::<Text, _>(&locker)
                .execute(transaction.connection)?;
            transaction.clear_location(None)?;
            let properties = live!(transaction, property)
                .select(PropertyRow::as_select())
                .load(transaction.connection)?;
            let mut total = 0;
            for property in properties {
                total += transaction.index_property(&property)?;
            }
            crate::store::set_metadata(
                transaction.connection,
                "resolver_version",
                &RESOLVER_VERSION.to_string(),
            )?;
            Ok(total)
        })
    }
}

pub(crate) fn refresh_properties(
    transaction: &mut Transaction<'_>,
    mut touched: std::collections::BTreeSet<Id>,
) -> Result<(), StoreError> {
    if touched.is_empty() {
        return Ok(());
    }
    let locker = transaction.locker_id.to_string();
    let children = live!(transaction, property)
        .filter(property::parent_property_id.eq_any(touched.iter().map(Id::to_string)))
        .select(property::id)
        .load::<String>(transaction.connection)?;
    for child in children {
        touched.insert(Id::parse(&child)?);
    }
    // Evidence keeps its ID when moved. Clear every old location before inserting at any new one.
    for id in &touched {
        let property_id = id.to_string();
        diesel::delete(
            comparable_index::table
                .filter(comparable_index::locker_id.eq(&locker))
                .filter(comparable_index::property_id.eq(&property_id)),
        )
        .execute(transaction.connection)?;
        diesel::delete(
            resolved_state::table
                .filter(resolved_state::locker_id.eq(&locker))
                .filter(resolved_state::property_id.eq(&property_id)),
        )
        .execute(transaction.connection)?;
        diesel::sql_query("DELETE FROM search_full_text WHERE locker_id=? AND property_id=?")
            .bind::<Text, _>(&locker)
            .bind::<Text, _>(&property_id)
            .execute(transaction.connection)?;
        transaction.clear_location(Some(&property_id))?;
    }
    for id in touched {
        refresh_property(transaction, &id)?;
    }
    Ok(())
}

pub(crate) fn refresh_property(
    transaction: &mut Transaction<'_>,
    id: &Id,
) -> Result<(), StoreError> {
    if let Some(row) = live!(transaction, property)
        .filter(property::id.eq(id.to_string()))
        .select(PropertyRow::as_select())
        .first(transaction.connection)
        .optional()?
    {
        transaction.index_property(&row)?;
    }
    Ok(())
}

// The cached state carries the facts needed to render a result without loading its children again.
#[derive(Serialize, Deserialize)]
pub(crate) struct Projection {
    #[serde(flatten)]
    state: ResolvedState,
    primary: Option<Subject>,
    pub property_name: Option<String>,
    pub address: Option<String>,
    pub source_record_id: Id,
    pub source_name: String,
    pub target: Option<PartialDate>,
    event_end_date: Option<String>,
    linked_observation: Option<Id>,
    price: Option<Money>,
    gross_rent: Option<GrossRent>,
    lease: Option<LeaseFacts>,
}
impl Projection {
    fn field(&self, subject: Subject, name: &str) -> Option<&Fact> {
        self.state
            .fields
            .iter()
            .find(|field| field.subject == subject && field.name == name)
            .map(|field| &field.value)
    }
    fn integer(&self, subject: Option<Subject>, name: &str) -> Option<i32> {
        match self.field(subject?, name)? {
            Fact::Integer(value) => i32::try_from(*value).ok(),
            _ => None,
        }
    }
    fn unit_count(&self) -> Option<i32> {
        self.integer(Some(Subject::Property), "number_of_units_total")
            .or_else(|| self.integer(self.primary, "number_of_units_total"))
    }
    pub fn building_area(&self) -> Option<Area> {
        [
            "building_area_total",
            "living_area",
            "finished_area",
            "above_grade_finished_area",
            "rentable_area",
        ]
        .iter()
        .find_map(|name| match self.field(self.primary?, name)? {
            Fact::Area(area) => Some(*area),
            _ => None,
        })
    }
    pub fn land_area(&self) -> Option<Area> {
        match self.field(Subject::Site, "lot_size_area")? {
            Fact::Area(area) => Some(*area),
            _ => None,
        }
    }
    pub fn derived(&self, per_area_unit: Option<AreaUnit>) -> Value {
        if let Some(lease) = &self.lease {
            return Value::Object(lease_metrics(lease));
        }
        Value::Object(sale_metrics(&SaleFacts {
            price: self.price,
            gross_rent: self.gross_rent.clone(),
            building_area: self.building_area(),
            land_area: self.land_area(),
            per_area_unit,
            unit_count: self.unit_count().map(i64::from),
        }))
    }
}

struct Evidence {
    kind: &'static str,
    id: String,
    review_status: String,
    currency: Option<String>,
    source: SourceReference,
    parties: Vec<PartyInput>,
    event: Event,
}
#[derive(Default)]
struct Event {
    target: Option<PartialDate>,
    amount: Option<Money>,
    basis: Option<String>,
    period: Option<String>,
    remarks: Option<String>,
    gross_rent: Option<GrossRent>,
    lease: Option<LeaseFacts>,
    linked: Option<Id>,
    space_id: Option<String>,
}
fn lease_facts(lease: &NewLease) -> Option<LeaseFacts> {
    let months = lease.term_months?;
    let mut terms: Vec<_> = lease.terms.iter().flatten().collect();
    terms.sort_by_key(|term| term.from_month);
    let mut steps = Vec::with_capacity(terms.len());
    for (index, term) in terms.iter().enumerate() {
        // The calculator carries each step to the next one or lease end.
        // Gaps, overlaps, abatements and escalation rules need a richer schedule.
        if term.kind != LeaseTermKind::BaseRent {
            return None;
        }
        let from_month = term.from_month?;
        let end = match terms.get(index + 1) {
            Some(next) => next.from_month?.checked_sub(1)?,
            None => months,
        };
        if from_month < 1 || from_month > end || term.to_month.is_some_and(|to| to != end) {
            return None;
        }
        steps.push(RentStep {
            from_month,
            rent: term.rent?,
        });
    }
    Some(LeaseFacts {
        rent: lease.rent.clone(),
        term_months: lease.term_months,
        free_rent_months: lease.free_rent_months,
        steps,
        has_escalation_rules: false,
    })
}

impl Transaction<'_> {
    pub(crate) fn projection(
        &mut self,
        kind: Kind,
        id: &Id,
        allow_later: bool,
    ) -> Result<Projection, StoreError> {
        let (property_id, state) = resolved_state::table
            .filter(resolved_state::locker_id.eq(self.locker_id.to_string()))
            .filter(resolved_state::id.eq(format!("{kind}:{id}")))
            .select((resolved_state::property_id, resolved_state::state))
            .first::<(String, String)>(self.connection)
            .optional()?
            .ok_or_else(|| {
                problem(
                    ProblemCode::NotFound,
                    "id",
                    "No projected evidence in this locker.",
                    json!(id),
                )
            })?;
        let mut projection: Projection = serde_json::from_str(&state)?;
        if allow_later {
            let mut input = self.resolution_input(&property_id)?;
            input.target = projection.target;
            input.linked_observation = projection.linked_observation;
            input.allow_later = true;
            projection.state = resolver::resolve(&input);
        }
        Ok(projection)
    }

    fn index_property(&mut self, property: &PropertyRow) -> Result<usize, StoreError> {
        // A merged property is in neither local index; its records belong to the survivor.
        if property.merged_into_id.is_some() {
            return Ok(0);
        }
        self.index_location(property)?;
        let address = crate::find::primary_address(self.connection, self.locker_id, &property.id)?;
        let mut count = 0;
        let mut input = None;
        // Read each table once per property. Reuse its typed decoder for date precision, parties and rent terms.
        macro_rules! events {
            ($table:ident, $model:ident, $record:ident, $event:ident, $body:block
                $(, linked=$linked:ident)? $(, space=$space:ident)?) => {
                for row in live!(self, $table)
                    .filter($table::property_id.eq(&property.id))
                    .select($model::as_select())
                    .load(self.connection)?
                {
                    let mut $event = Event::default();
                    $($event.linked = row.$linked.as_deref().map(Id::parse).transpose()?;)?
                    $($event.space_id = row.$space.clone();)?
                    let id = row.id.clone();
                    let review_status = row.review_status.clone();
                    let currency = row.currency.clone().into();
                    let $record = row.into_input(self)?;
                    $body
                    let evidence = Evidence {
                        kind: stringify!($table), id, review_status, currency,
                        source: $record.source, parties: $record.parties, event: $event,
                    };
                    let resolution = match &mut input {
                        Some(existing) => existing,
                        None => input.insert(self.resolution_input(&property.id)?),
                    };
                    self.index_event(property, &address, resolution, evidence)?;
                    count += 1;
                }
            };
        }
        events!(
            sale,
            SaleRow,
            record,
            event,
            {
                event.target = record.close_date.or(record.purchase_contract_date);
                event.amount = record.close_price;
                event.gross_rent = record.gross_rent;
                event.remarks = record.remarks;
            },
            linked = observation_id
        );
        events!(
            lease,
            LeaseRow,
            record,
            event,
            {
                event.target = record.commencement_date.or(record.execution_date);
                event.lease = lease_facts(&record);
                if let Some(rate) = record.rent {
                    event.amount = Some(rate.amount);
                    event.basis = Some(rate.basis.to_string());
                    event.period = Some(rate.period.to_string());
                }
                event.remarks = record.remarks;
            },
            linked = observation_id,
            space = space_id
        );
        events!(
            listing,
            ListingRow,
            record,
            event,
            {
                event.target = record
                    .on_market_date
                    .or(record.listing_contract_date)
                    .or(record.purchase_contract_date);
                match record.offering_type {
                    OfferingType::ForSale => event.amount = record.list_price,
                    OfferingType::ForLease => {
                        if let Some(rate) = record.asking_rent {
                            event.amount = Some(rate.amount);
                            event.basis = Some(rate.basis.to_string());
                            event.period = Some(rate.period.to_string());
                        }
                    }
                }
                event.remarks = record.remarks;
            },
            linked = observation_id,
            space = space_id
        );
        events!(
            rent_observation,
            RentObservationRow,
            record,
            event,
            {
                event.target = Some(record.observed_date);
                event.amount = Some(record.rate.amount);
                event.basis = Some(record.rate.basis.to_string());
                event.period = Some(record.rate.period.to_string());
            },
            space = space_id
        );
        events!(operating_statement, OperatingStatementRow, record, event, {
            event.target = Some(record.period_end_date);
            event.amount = record.net_operating_income;
        });
        events!(transfer, TransferRow, record, event, {
            event.target = record.recorded_date.or(record.instrument_date);
            event.amount = record.consideration;
        });
        events!(assessment, AssessmentRow, record, event, {
            event.target = Some(PartialDate::parse(&format!("{:04}", record.tax_year))?);
            event.amount = record.assessed_total;
        });
        Ok(count)
    }
    fn index_event(
        &mut self,
        property: &PropertyRow,
        address: &Option<String>,
        resolution: &mut ResolveInput,
        evidence: Evidence,
    ) -> Result<(), StoreError> {
        let Evidence {
            kind,
            id,
            review_status,
            currency,
            source,
            parties,
            event,
        } = evidence;
        resolution.target = event.target;
        resolution.linked_observation = event.linked;
        let projection = Projection {
            state: resolver::resolve(resolution),
            primary: primary_structure(resolution),
            property_name: property.name.clone(),
            address: address.clone(),
            source_record_id: source.source_record_id,
            source_name: self.observation_source_name(&source)?,
            target: event.target,
            event_end_date: event.target.map(|date| date.interval().1.to_string()),
            linked_observation: event.linked,
            price: if kind == "sale" { event.amount } else { None },
            gross_rent: event.gross_rent,
            lease: event.lease,
        };
        let body = projection
            .property_name
            .iter()
            .chain(projection.address.iter())
            .chain(parties.iter().map(|party| &party.name))
            .chain(event.remarks.iter())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let row = ComparableIndexRow {
            id: format!("{kind}:{id}"),
            kind: kind.into(),
            locker_id: property.locker_id.clone(),
            property_id: property.id.clone(),
            evidence_id: id,
            space_id: event.space_id,
            event_date: event.target.map(|date| date.start.to_string()),
            currency,
            amount: event.amount.map(|money| money.0),
            amount_basis: event.basis,
            amount_period: event.period,
            latitude: property.latitude,
            longitude: property.longitude,
            building_area_square_meters: projection.building_area().map(normalize),
            land_area_square_meters: projection.land_area().map(normalize),
            year_built: projection.integer(projection.primary, "year_built"),
            bedrooms: projection.integer(projection.primary, "bedrooms_total"),
            unit_count: projection.unit_count(),
            state_status: projection.state.status.to_string(),
            review_status,
        };
        self.save_projection(&row, &projection, &body)
    }
    fn save_projection(
        &mut self,
        row: &ComparableIndexRow,
        projection: &Projection,
        body: &str,
    ) -> Result<(), StoreError> {
        diesel::insert_into(resolved_state::table)
            .values(ResolvedStateRow {
                id: row.id.clone(),
                locker_id: row.locker_id.clone(),
                property_id: row.property_id.clone(),
                as_of_date: row.event_date.clone(),
                resolver_version: RESOLVER_VERSION,
                state: serde_json::to_string(projection)?,
            })
            .execute(self.connection)?;
        diesel::insert_into(comparable_index::table)
            .values(row)
            .execute(self.connection)?;
        diesel::sql_query(
            "INSERT INTO search_full_text(record_reference,locker_id,property_id,body)
             VALUES(?,?,?,?)",
        )
        .bind::<Text, _>(&row.id)
        .bind::<Text, _>(&row.locker_id)
        .bind::<Text, _>(&row.property_id)
        .bind::<Text, _>(body)
        .execute(self.connection)?;
        Ok(())
    }
}
fn normalize(area: Area) -> f64 {
    to_square_meters(area.value, area.unit)
}

fn primary_structure(input: &ResolveInput) -> Option<Subject> {
    input
        .lifecycles
        .iter()
        .find(|life| {
            matches!(life.subject, Subject::Structure(_))
                && input
                    .target
                    .is_none_or(|date| resolver::overlaps(life, date.interval()))
        })
        .map(|life| life.subject)
}

fn lifecycle(
    subject: Subject,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Lifecycle, StoreError> {
    Ok(Lifecycle {
        subject,
        valid_from: from
            .map(PartialDate::parse)
            .transpose()?
            .map(|date| date.start),
        valid_to: to
            .map(PartialDate::parse)
            .transpose()?
            .map(|date| date.start),
    })
}
impl Transaction<'_> {
    fn resolution_input(&mut self, property_id: &str) -> Result<ResolveInput, StoreError> {
        let mut input = ResolveInput::default();
        let mut structures = live!(self, structure)
            .filter(structure::property_id.eq(property_id))
            .select(StructureRow::as_select())
            .load(self.connection)?;
        structures.sort_by_key(|row| {
            (
                !matches!(row.kind.as_str(), "building" | "dwelling"),
                row.ordinal,
            )
        });
        for row in &structures {
            input.lifecycles.push(lifecycle(
                Subject::Structure(Id::parse(&row.id)?),
                row.valid_from_date.as_deref(),
                row.valid_to_date.as_deref(),
            )?);
        }
        let spaces = live!(self, space)
            .filter(space::property_id.eq(property_id))
            .select(SpaceRow::as_select())
            .load(self.connection)?;
        for row in &spaces {
            let id = Id::parse(&row.id)?;
            input.lifecycles.push(lifecycle(
                Subject::Space(id),
                row.valid_from_date.as_deref(),
                row.valid_to_date.as_deref(),
            )?);
            if let Some(parent) = &row.structure_id {
                input.space_parents.push((id, Id::parse(parent)?));
            }
        }
        let ids = live!(self, observation)
            .filter(observation::property_id.eq(property_id))
            .select(observation::id)
            .load::<String>(self.connection)?;
        for id in ids {
            let id = Id::parse(&id)?;
            let facts = self.load_observation(&id)?.facts;
            let mut report = ObservationFacts {
                id,
                as_of: facts
                    .as_of_date
                    .ok_or_else(|| StoreError::Database("Observation date missing".into()))?,
                method: facts.method,
                fields: vec![],
                features: vec![],
            };
            add_facts(
                self.catalog,
                &mut report,
                Subject::Property,
                &facts,
                &facts.features,
            )?;
            if let Some(site) = facts.site {
                add_facts(
                    self.catalog,
                    &mut report,
                    Subject::Site,
                    &site,
                    &site.features,
                )?;
            }
            for structure in facts.structures {
                let identity = structures
                    .iter()
                    .find(|row| row.kind == structure.kind && row.ordinal == structure.ordinal)
                    .ok_or_else(|| StoreError::Database("Missing structure".into()))?;
                add_facts(
                    self.catalog,
                    &mut report,
                    Subject::Structure(Id::parse(&identity.id)?),
                    &structure,
                    &structure.features,
                )?;
            }
            for space in facts.spaces {
                let identity = spaces
                    .iter()
                    .find(|row| row.identifier == space.identifier)
                    .ok_or_else(|| StoreError::Database("Missing space".into()))?;
                add_facts(
                    self.catalog,
                    &mut report,
                    Subject::Space(Id::parse(&identity.id)?),
                    &space,
                    &space.features,
                )?;
            }
            input.observations.push(report);
        }
        Ok(input)
    }
}

fn is_observation_metadata(name: &str) -> bool {
    matches!(
        name,
        "method"
            | "as_of_date"
            | "site"
            | "structures"
            | "spaces"
            | "features"
            | "kind"
            | "identifier"
            | "ordinal"
            | "label"
            | "structure_ordinal"
            | "valid_from_date"
            | "valid_to_date"
    )
}

// Input serialization preserves the catalog's field names and reported measurement units.
fn add_facts(
    catalog: &complocker_core::catalog::Catalog,
    report: &mut ObservationFacts,
    subject: Subject,
    input: &impl Serialize,
    features: &[FeatureInput],
) -> Result<(), StoreError> {
    for feature in features {
        report.features.push((
            subject,
            feature.category.clone(),
            FeatureFact {
                code: feature.code.clone(),
                count: feature.count,
                quantity: feature.quantity,
                unit: feature.unit.clone(),
                year: feature.year,
                detail: feature.detail.clone(),
            },
        ));
    }
    let Value::Object(mut fields) = to_value(input)? else {
        return Err(StoreError::Database("Expected observation facts".into()));
    };
    if let Some(Value::Object(attributes)) = fields.remove("attributes") {
        let applies_to = match subject {
            Subject::Property => "observation",
            Subject::Site => "site",
            Subject::Structure(_) => "structure",
            Subject::Space(_) => "space",
        };
        for (name, value) in attributes {
            let definition = catalog.attribute(applies_to, &name);
            // Optional fields serialize even when absent. Reserve their names
            // across observations, and escape the prefix to keep keys distinct.
            let name = if fields.contains_key(&name)
                || is_observation_metadata(&name)
                || matches!(
                    name.as_str(),
                    "attributes" | "association_fee_frequency" | "association_fee"
                )
                || name.starts_with("attributes.")
            {
                format!("attributes.{name}")
            } else {
                name
            };
            let fact = match definition.map(|attribute| attribute.value_type.as_str()) {
                Some("money") => Fact::Money(from_value(value)?),
                Some("number" | "percent") => Fact::Number(from_value(value)?),
                _ => {
                    fields.insert(name, value);
                    continue;
                }
            };
            report.fields.push((subject, name, fact));
        }
    }
    for (name, value) in fields {
        if is_observation_metadata(&name) {
            continue;
        }
        let fact = match value {
            Value::Null => continue,
            Value::Bool(value) => Fact::Boolean(value),
            Value::String(value) => Fact::Text(value),
            Value::Number(number) => {
                if let Some(value) = number.as_i64() {
                    Fact::Integer(value)
                } else {
                    Fact::Number(from_value(Value::Number(number))?)
                }
            }
            Value::Array(values) => Fact::List(from_value(Value::Array(values))?),
            Value::Object(_) if name == "association_fee" => {
                let fee: complocker_core::input::FeeAmount = from_value(value)?;
                report.fields.push((
                    subject,
                    "association_fee_frequency".into(),
                    Fact::Text(fee.frequency.0),
                ));
                Fact::Money(fee.amount)
            }
            Value::Object(_) => {
                if let Ok(area) = serde_json::from_value(value.clone()) {
                    Fact::Area(area)
                } else {
                    Fact::Length(from_value(value)?)
                }
            }
        };
        report.fields.push((subject, name, fact));
    }
    Ok(())
}
