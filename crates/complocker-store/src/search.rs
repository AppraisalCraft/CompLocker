use crate::{
    Store, StoreError, Transaction,
    area::parse_boundary,
    find::primary_address,
    identity::{live, problem},
    location::location_prefilter,
    projection::Projection,
    rows::{ComparableIndexRow, PropertyRow},
    schema::{comparable_index as records, listing, property, resolved_state},
};
use complocker_core::{
    date::PartialDate,
    geography::{AreaReference, GeographicFilter, Near, Viewport},
    id::Id,
    input::Kind,
    money::{Currency, Money},
    problem::{Problem, ProblemCode},
    units::{Area, AreaUnit, to_square_meters},
    vocabulary::{RentBasis, RentPeriod, StandardStatus},
};
use diesel::{
    connection::DefaultLoadingMode,
    dsl::{And, Eq, InnerJoinOn, IntoBoxed, sql},
    expression::SqlLiteral,
    prelude::*,
    query_dsl::methods,
    sql_types::{Bool, Text},
    sqlite::Sqlite,
};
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
    pub area: Option<AreaReference>,
    pub viewport: Option<Viewport>,
    /// A GeoJSON Polygon, MultiPolygon, Feature or FeatureCollection in WGS84 longitude and latitude.
    pub shape: Option<Value>,
    pub text: Option<String>,
    pub exact_state_only: bool,
    pub per_area_unit: Option<AreaUnit>,
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<i64>,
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
        issues.extend(limit_problem(self.limit, 100));
        if let Some(near) = self.near {
            issues.extend(near.validate("near"));
        }
        if let Some(Err(issue)) = self.viewport.map(|viewport| viewport.normalize("viewport")) {
            issues.push(issue);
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

fn limit_problem(limit: Option<i64>, maximum: i64) -> Option<Problem> {
    let limit = limit.filter(|limit| !(1..=maximum).contains(limit))?;
    let mut issue = problem(
        ProblemCode::InvalidValue,
        "limit",
        &format!("Expected a limit from 1 to {maximum}."),
        json!(limit),
    );
    issue.expected = Some(format!("1 to {maximum}"));
    Some(issue)
}

/// A page of matching records. `excluded_without_location` is present only for a
/// geographic search and counts every match left out for lacking coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResults {
    pub records: Vec<Value>,
    pub excluded_without_location: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PropertySearchQuery {
    pub near: Option<Near>,
    pub area: Option<AreaReference>,
    pub viewport: Option<Viewport>,
    /// A GeoJSON Polygon, MultiPolygon, Feature or FeatureCollection in WGS84 longitude and latitude.
    pub shape: Option<Value>,
    pub use_class: Option<String>,
    pub use_type: Option<String>,
    #[schemars(range(min = 1, max = 500))]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PropertyPlace {
    pub property_id: Id,
    pub name: Option<String>,
    pub address: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub use_class: Option<String>,
    pub use_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<u64>,
}

/// A page of matching properties. `excluded_without_location` is as in [`SearchResults`].
#[derive(Debug, Clone, PartialEq)]
pub struct PropertySearchResults {
    pub properties: Vec<PropertyPlace>,
    pub excluded_without_location: Option<usize>,
}

impl Store {
    pub fn search_records(&mut self, query: &SearchQuery) -> Result<SearchResults, StoreError> {
        query.validate()?;
        self.read(|transaction| transaction.search_records(query))
    }

    pub fn search_properties(
        &mut self,
        query: &PropertySearchQuery,
    ) -> Result<PropertySearchResults, StoreError> {
        if let Some(issue) = limit_problem(query.limit, 500) {
            return Err(StoreError::Problems(vec![issue]));
        }
        self.read(|transaction| transaction.search_properties(query))
    }
}

/// The exact geographic check both searches share. `None` leaves the row out;
/// otherwise its whole-meter distance from `near`, when given.
fn place_match(
    filter: &GeographicFilter,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Option<Option<u64>> {
    if filter.is_empty() {
        return Some(None);
    }
    let (latitude, longitude) = latitude.zip(longitude)?;
    filter
        .matching_distance(latitude, longitude)
        .map(|distance| distance.map(|meters| meters.round() as u64))
}

/// Narrows `rows` to candidates in the location tree, or applies the limit when the
/// search is not geographic. The tree only narrows, so with a geographic filter the
/// limit waits for [`place_match`].
fn location_candidates<Rows>(
    rows: Rows,
    column: &str,
    filter: &GeographicFilter,
    limit: i64,
) -> Rows
where
    Rows: methods::FilterDsl<SqlLiteral<Bool>, Output = Rows> + methods::LimitDsl<Output = Rows>,
{
    match location_prefilter(column, &filter.box_sets()) {
        Some(condition) => methods::FilterDsl::filter(rows, sql::<Bool>(&condition)),
        None => methods::LimitDsl::limit(rows, limit),
    }
}

/// Live, unmerged properties of this locker matching the non-geographic filters,
/// shared by the search and by its count of properties without a location.
fn matching_properties<'a>(
    transaction: &Transaction<'_>,
    query: &'a PropertySearchQuery,
) -> property::BoxedQuery<'a, Sqlite> {
    let mut rows = live!(transaction, property)
        .filter(property::merged_into_id.is_null())
        .into_boxed();
    if let Some(use_class) = &query.use_class {
        rows = rows.filter(property::use_class.eq(use_class));
    }
    if let Some(use_type) = &query.use_type {
        rows = rows.filter(property::use_type.eq(use_type));
    }
    rows
}

#[derive(QueryableByName)]
struct TextMatches {
    #[diesel(sql_type=Text)]
    record_references: String,
}

type IndexedRecords = InnerJoinOn<
    records::table,
    resolved_state::table,
    And<
        And<Eq<resolved_state::id, records::id>, Eq<resolved_state::locker_id, records::locker_id>>,
        Eq<resolved_state::property_id, records::property_id>,
    >,
>;

/// Every filter except the geographic ones, shared by the search and by its count
/// of records without a location. `text_matches` is the JSON array of record
/// references matching `query.text`.
fn matching_records<'a>(
    locker: &'a str,
    query: &'a SearchQuery,
    text_matches: Option<&'a str>,
) -> IntoBoxed<'a, IndexedRecords, Sqlite> {
    let mut rows = records::table
        .inner_join(
            resolved_state::table.on(resolved_state::id
                .eq(records::id)
                .and(resolved_state::locker_id.eq(records::locker_id))
                .and(resolved_state::property_id.eq(records::property_id))),
        )
        .into_boxed()
        .filter(records::locker_id.eq(locker));
    if let Some(kind) = query.kind {
        rows = rows.filter(records::kind.eq(kind.as_str()));
    }
    if let Some(id) = query.property_id {
        rows = rows.filter(records::property_id.eq(id.to_string()));
    }
    if let Some(status) = query.standard_status {
        let listings = listing::table
            .filter(listing::locker_id.eq(locker))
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
    if let Some(matches) = text_matches {
        rows = rows.filter(
            sql::<Bool>("comparable_index.id IN (SELECT value FROM json_each(")
                .bind::<Text, _>(matches)
                .sql("))"),
        );
    }
    rows
}

impl Transaction<'_> {
    /// Validates and resolves the geographic part of a search. Problems are reported
    /// at `near.*`, `area`, `viewport.*` and `shape...`.
    pub(crate) fn geographic_filter(
        &mut self,
        near: Option<Near>,
        area: Option<&AreaReference>,
        viewport: Option<Viewport>,
        shape: Option<&Value>,
    ) -> Result<GeographicFilter, StoreError> {
        let mut issues = near.map(|near| near.validate("near")).unwrap_or_default();
        let viewport = match viewport
            .map(|viewport| viewport.normalize("viewport"))
            .transpose()
        {
            Ok(region) => region,
            Err(issue) => {
                issues.push(issue);
                None
            }
        };
        if !issues.is_empty() {
            return Err(StoreError::Problems(issues));
        }
        Ok(GeographicFilter {
            near,
            area: area
                .map(|reference| self.area_boundary(reference, "area"))
                .transpose()?,
            viewport,
            shape: shape
                .map(|shape| parse_boundary(shape, "shape"))
                .transpose()?,
        })
    }

    /// The JSON array of record references matching `query.text`, if it has any words.
    fn text_matches(
        &mut self,
        locker: &str,
        query: &SearchQuery,
    ) -> Result<Option<String>, StoreError> {
        let Some(text) = query.text.as_deref().filter(|text| !text.trim().is_empty()) else {
            return Ok(None);
        };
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
        .bind::<Text, _>(locker)
        .bind::<Text, _>(phrase)
        .get_result::<TextMatches>(self.connection)?;
        Ok(Some(matches.record_references))
    }

    fn search_records(&mut self, query: &SearchQuery) -> Result<SearchResults, StoreError> {
        let filter = self.geographic_filter(
            query.near,
            query.area.as_ref(),
            query.viewport,
            query.shape.as_ref(),
        )?;
        let locker = self.locker_id.to_string();
        let text_matches = self.text_matches(&locker, query)?;
        let limit = query.limit.unwrap_or(25);
        let rows = location_candidates(
            matching_records(&locker, query, text_matches.as_deref())
                .order((records::event_date.desc(), records::id))
                .select((ComparableIndexRow::as_select(), resolved_state::state)),
            "comparable_index.property_id",
            &filter,
            limit,
        );
        let mut results = vec![];
        for pair in
            rows.load_iter::<(ComparableIndexRow, String), DefaultLoadingMode>(self.connection)?
        {
            let (row, state) = pair?;
            let Some(distance_meters) = place_match(&filter, row.latitude, row.longitude) else {
                continue;
            };
            let projection: Projection = serde_json::from_str(&state)?;
            let mut record = json!({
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
            });
            if let Some(distance_meters) = distance_meters {
                record["distance_meters"] = json!(distance_meters);
            }
            results.push(record);
            if results.len() == limit as usize {
                break;
            }
        }
        let excluded_without_location = if filter.is_empty() {
            None
        } else {
            let count = matching_records(&locker, query, text_matches.as_deref())
                .filter(records::latitude.is_null().or(records::longitude.is_null()))
                .count()
                .get_result::<i64>(self.connection)?;
            Some(count as usize)
        };
        Ok(SearchResults {
            records: results,
            excluded_without_location,
        })
    }

    fn search_properties(
        &mut self,
        query: &PropertySearchQuery,
    ) -> Result<PropertySearchResults, StoreError> {
        let filter = self.geographic_filter(
            query.near,
            query.area.as_ref(),
            query.viewport,
            query.shape.as_ref(),
        )?;
        let limit = query.limit.unwrap_or(100);
        let rows = location_candidates(
            matching_properties(self, query)
                .order(property::id)
                .select(PropertyRow::as_select()),
            "property.id",
            &filter,
            limit,
        );
        // The iterator holds the connection, so addresses are read after the loop.
        let mut matched = vec![];
        for row in rows.load_iter::<PropertyRow, DefaultLoadingMode>(self.connection)? {
            let row = row?;
            let Some(distance_meters) = place_match(&filter, row.latitude, row.longitude) else {
                continue;
            };
            matched.push((row, distance_meters));
            if matched.len() == limit as usize {
                break;
            }
        }
        let properties = matched
            .into_iter()
            .map(|(row, distance_meters)| {
                Ok(PropertyPlace {
                    property_id: Id::parse(&row.id)?,
                    address: primary_address(self.connection, self.locker_id, &row.id)?,
                    name: row.name,
                    latitude: row.latitude,
                    longitude: row.longitude,
                    use_class: row.use_class,
                    use_type: row.use_type,
                    distance_meters,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        let excluded_without_location = if filter.is_empty() {
            None
        } else {
            let count = matching_properties(self, query)
                .filter(
                    property::latitude
                        .is_null()
                        .or(property::longitude.is_null()),
                )
                .count()
                .get_result::<i64>(self.connection)?;
            Some(count as usize)
        };
        Ok(PropertySearchResults {
            properties,
            excluded_without_location,
        })
    }
}
