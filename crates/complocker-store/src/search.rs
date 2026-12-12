use crate::{
    Store, StoreError, Transaction,
    identity::problem,
    projection::Projection,
    rows::ComparableIndexRow,
    schema::{comparable_index as records, listing, resolved_state},
};
use complocker_core::{
    date::PartialDate,
    id::Id,
    input::Kind,
    matching::{EARTH_RADIUS_METERS, haversine_meters},
    money::{Currency, Money},
    problem::{Problem, ProblemCode},
    units::{Area, AreaUnit, to_square_meters},
    vocabulary::{RentBasis, RentPeriod, StandardStatus},
};
use diesel::{prelude::*, sql_types::Text};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SearchQuery {
    pub kind: Option<Kind>,
    pub property_id: Option<Id>,
    pub standard_status: Option<StandardStatus>,
    pub date_from: Option<PartialDate>,
    pub date_to: Option<PartialDate>,
    pub include_undated: bool,
    pub currency: Option<Currency>,
    pub amount_minimum: Option<Money>,
    pub amount_maximum: Option<Money>,
    pub amount_basis: Option<RentBasis>,
    pub amount_period: Option<RentPeriod>,
    pub building_area_minimum: Option<Area>,
    pub building_area_maximum: Option<Area>,
    pub land_area_minimum: Option<Area>,
    pub land_area_maximum: Option<Area>,
    pub near: Option<Near>,
    pub text: Option<String>,
    pub exact_state_only: bool,
    pub per_area_unit: Option<AreaUnit>,
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Near {
    #[schemars(range(min=-90,max=90))]
    pub latitude: f64,
    #[schemars(range(min=-180,max=180))]
    pub longitude: f64,
    #[schemars(range(min = 0))]
    pub radius_meters: f64,
}

impl SearchQuery {
    fn comparing(&self) -> bool {
        self.amount_minimum.is_some() || self.amount_maximum.is_some()
    }
    fn validate(&self) -> Result<(), StoreError> {
        let mut issues = vec![];
        if self.comparing() {
            let mut require = |missing: bool, path: &str| {
                if missing {
                    issues.push(Problem {
                        code: ProblemCode::MissingRequired,
                        path: path.into(),
                        message: format!("An amount filter requires {path}."),
                        hint: Some(
                            "Amounts are compared only within one currency, basis and period."
                                .into(),
                        ),
                        expected: None,
                        received: None,
                    })
                }
            };
            require(self.kind.is_none(), "kind");
            require(self.currency.is_none(), "currency");
            if matches!(self.kind, Some(Kind::Lease | Kind::RentObservation))
                || self.kind == Some(Kind::Listing)
                    && (self.amount_basis.is_some() || self.amount_period.is_some())
            {
                require(self.amount_basis.is_none(), "amount_basis");
                require(self.amount_period.is_none(), "amount_period");
            }
        }
        if let Some(limit) = self.limit
            && !(1..=100).contains(&limit)
        {
            let mut issue = problem(
                ProblemCode::InvalidValue,
                "limit",
                "Expected a limit from 1 to 100.",
                json!(limit),
            );
            issue.expected = Some("1 to 100".into());
            issues.push(issue);
        }
        if let Some(near) = self.near {
            for (name, value, valid) in [
                (
                    "near.latitude",
                    near.latitude,
                    (-90.0..=90.0).contains(&near.latitude),
                ),
                (
                    "near.longitude",
                    near.longitude,
                    (-180.0..=180.0).contains(&near.longitude),
                ),
                (
                    "near.radius_meters",
                    near.radius_meters,
                    near.radius_meters >= 0.0 && near.radius_meters.is_finite(),
                ),
            ] {
                if !valid {
                    issues.push(problem(
                        ProblemCode::InvalidValue,
                        name,
                        "Invalid search coordinate or radius.",
                        json!(value),
                    ));
                }
            }
        }
        for (path, bound) in [
            ("land_area_minimum", self.land_area_minimum),
            ("land_area_maximum", self.land_area_maximum),
            ("building_area_minimum", self.building_area_minimum),
            ("building_area_maximum", self.building_area_maximum),
        ] {
            if let Some(area) = bound
                && (!area.value.is_finite() || area.value < 0.0)
            {
                issues.push(problem(
                    ProblemCode::InvalidValue,
                    path,
                    "Expected a finite, non-negative area.",
                    json!(area),
                ));
            }
        }
        if issues.is_empty() {
            Ok(())
        } else {
            Err(StoreError::Problems(issues))
        }
    }
}

impl Store {
    pub fn search_records(&mut self, query: &SearchQuery) -> Result<Vec<Value>, StoreError> {
        query.validate()?;
        self.read(|transaction| transaction.search_records(query))
    }
}

#[derive(QueryableByName)]
struct TextMatches {
    #[diesel(sql_type=Text)]
    record_references: String,
}

impl Transaction<'_> {
    fn search_records(&mut self, query: &SearchQuery) -> Result<Vec<Value>, StoreError> {
        let locker = self.locker_id.to_string();
        let limit = query.limit.unwrap_or(25);
        let mut rows = records::table
            .inner_join(
                resolved_state::table.on(resolved_state::id
                    .eq(records::id)
                    .and(resolved_state::locker_id.eq(records::locker_id))
                    .and(resolved_state::property_id.eq(records::property_id))),
            )
            .filter(records::locker_id.eq(&locker))
            .order((records::event_date.desc(), records::id))
            .select((ComparableIndexRow::as_select(), resolved_state::state))
            .into_boxed();
        if let Some(kind) = query.kind {
            rows = rows.filter(records::kind.eq(kind.as_str()));
        }
        if let Some(id) = query.property_id {
            rows = rows.filter(records::property_id.eq(id.to_string()));
        }
        if let Some(status) = query.standard_status {
            let listings = listing::table
                .filter(listing::locker_id.eq(&locker))
                .filter(listing::deleted_at.is_null())
                .filter(listing::standard_status.eq(status.as_str()))
                .select(listing::id);
            rows = rows
                .filter(records::kind.eq("listing"))
                .filter(records::evidence_id.eq_any(listings));
        }
        if query.exact_state_only {
            rows = rows.filter(records::state_status.eq("exact"));
        }
        if let Some(date) = query.date_from {
            // An event intersects a date window when it ends on or after the lower
            // bound and starts on or before the upper bound. Filter before the limit.
            let bound = diesel::dsl::sql::<diesel::sql_types::Nullable<Text>>(
                "json_extract(resolved_state.state, '$.event_end_date')",
            )
            .ge(date.start.to_string());
            rows = if query.include_undated {
                rows.filter(bound.or(records::event_date.is_null()))
            } else {
                rows.filter(bound)
            };
        }
        if let Some(date) = query.date_to {
            let bound = records::event_date.le(date.interval().1.to_string());
            rows = if query.include_undated {
                rows.filter(bound.or(records::event_date.is_null()))
            } else {
                rows.filter(bound)
            };
        }
        if let Some(currency) = &query.currency {
            rows = rows.filter(records::currency.eq(currency.as_str()));
        }
        if let Some(basis) = query.amount_basis {
            rows = rows.filter(records::amount_basis.eq(basis.as_str()));
        }
        if let Some(period) = query.amount_period {
            rows = rows.filter(records::amount_period.eq(period.as_str()));
        }
        if query.comparing() && query.kind == Some(Kind::Listing) && query.amount_basis.is_none() {
            rows = rows
                .filter(records::amount_basis.is_null())
                .filter(records::amount_period.is_null());
        }
        if let Some(minimum) = query.amount_minimum {
            rows = rows.filter(records::amount.ge(minimum.0));
        }
        if let Some(maximum) = query.amount_maximum {
            rows = rows.filter(records::amount.le(maximum.0));
        }
        const TOLERANCE: f64 = 1e-9;
        macro_rules! bounds {
            ($column:ident,$minimum:ident,$maximum:ident) => {
                if let Some(area) = query.$minimum {
                    rows = rows.filter(
                        records::$column
                            .ge(to_square_meters(area.value, area.unit) * (1.0 - TOLERANCE)),
                    );
                }
                if let Some(area) = query.$maximum {
                    rows = rows.filter(
                        records::$column
                            .le(to_square_meters(area.value, area.unit) * (1.0 + TOLERANCE)),
                    );
                }
            };
        }
        bounds!(
            building_area_square_meters,
            building_area_minimum,
            building_area_maximum
        );
        bounds!(
            land_area_square_meters,
            land_area_minimum,
            land_area_maximum
        );
        if let Some(text) = &query.text
            && !text.trim().is_empty()
        {
            let phrase = text
                .split_whitespace()
                .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(" ");
            // One bound value avoids SQLite's variable limit even for a common token.
            let matches = diesel::sql_query(
                "SELECT json_group_array(record_reference) AS record_references
                 FROM search_full_text WHERE locker_id=? AND search_full_text MATCH ?",
            )
            .bind::<Text, _>(&locker)
            .bind::<Text, _>(phrase)
            .get_result::<TextMatches>(self.connection)?;
            rows = rows.filter(
                diesel::dsl::sql::<diesel::sql_types::Bool>(
                    "comparable_index.id IN (SELECT value FROM json_each(",
                )
                .bind::<Text, _>(matches.record_references)
                .sql("))"),
            );
        }
        if let Some(near) = query.near {
            let angle = near.radius_meters / EARTH_RADIUS_METERS;
            let margin = angle.to_degrees() + 1e-10;
            rows = rows
                .filter(records::latitude.between(near.latitude - margin, near.latitude + margin));
            // A cap containing either pole spans every longitude.
            if near.latitude.abs() + margin < 90.0 {
                let width = (angle.sin() / near.latitude.to_radians().cos())
                    .clamp(0.0, 1.0)
                    .asin()
                    .to_degrees()
                    + 1e-10;
                let west = near.longitude - width;
                let east = near.longitude + width;
                rows = rows.filter(
                    records::longitude
                        .between(west, east)
                        .or(records::longitude.ge(west + 360.0))
                        .or(records::longitude.le(east - 360.0)),
                );
            }
        } else {
            rows = rows.limit(limit);
        }
        let mut results = vec![];
        for pair in rows
            .load_iter::<(ComparableIndexRow, String), diesel::connection::DefaultLoadingMode>(
                self.connection,
            )?
        {
            let (row, state) = pair?;
            if let Some(near) = query.near
                && !row
                    .latitude
                    .zip(row.longitude)
                    .is_some_and(|(latitude, longitude)| {
                        haversine_meters(near.latitude, near.longitude, latitude, longitude)
                            <= near.radius_meters
                    })
            {
                continue;
            }
            let projection: Projection = serde_json::from_str(&state)?;
            results.push(json!({
                "kind": row.kind,
                "id": row.evidence_id,
                "property_id": row.property_id,
                "space_id": row.space_id,
                "event_date": projection.target,
                "property_name": projection.property_name,
                "address": projection.address,
                "source_record_id": projection.source_record_id,
                "source_name": projection.source_name,
                "currency": row.currency,
                "amount": row.amount.map(Money),
                "amount_basis": row.amount_basis,
                "amount_period": row.amount_period,
                "building_area": projection.building_area(),
                "land_area": projection.land_area(),
                "year_built": row.year_built,
                "state_status": row.state_status,
                "review_status": row.review_status,
                "derived": projection.derived(query.per_area_unit)
            }));
            if results.len() == limit as usize {
                break;
            }
        }
        Ok(results)
    }
}
