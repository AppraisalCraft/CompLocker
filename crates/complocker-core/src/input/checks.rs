use super::*;
use crate::{
    catalog::{Catalog, schema_example},
    date::{PartialDate, Precision},
    problem::ProblemCode::{InvalidValue, MissingRequired},
    validate::{normalize_fact_code, unknown_feature_category},
    vocabulary::LeaseTermKind,
};
use serde_json::json;

macro_rules! numeric {
    ($checks:expr, $path:expr, $record:expr, nonnegative_int: $($field:ident),+ $(,)?) => {
        $($checks.number($path, stringify!($field), $record.$field.map(f64::from), 0.0, f64::INFINITY);)+
    };
}
macro_rules! days {
    ($checks:expr, $path:expr, $record:expr, $($field:ident),+ $(,)?) => {
        $($checks.day($path, stringify!($field), $record.$field);)+
    };
}
macro_rules! areas {
    ($checks:expr, $path:expr, $record:expr, $($field:ident),+ $(,)?) => {
        $($checks.area($path, stringify!($field), $record.$field);)+
    };
}
macro_rules! rooms {
    ($checks:expr, $path:expr, $record:expr) => {
        numeric!($checks, $path, $record, nonnegative_int:
            bedrooms_total, bedrooms_above_grade, bathrooms_full, bathrooms_full_above_grade,
            bathrooms_three_quarter, bathrooms_half, bathrooms_half_above_grade, rooms_above_grade
        );
    };
}

struct Checks {
    issues: Vec<Problem>,
}

impl Checks {
    fn invalid(&mut self, path: &str, expected: &str, received: Value) {
        let mut issue = problem(
            InvalidValue,
            path,
            "Value is outside the supported range or format.",
        );
        issue.expected = Some(expected.into());
        issue.received = Some(received);
        self.issues.push(issue);
    }

    fn require(&mut self, condition: bool, path: &str, message: &str) {
        if !condition {
            self.issues.push(problem(MissingRequired, path, message));
        }
    }

    fn number(&mut self, prefix: &str, name: &str, value: Option<f64>, minimum: f64, maximum: f64) {
        if let Some(number) = value
            && (!number.is_finite() || number < minimum || number > maximum)
        {
            let expected = match (minimum.is_finite(), maximum.is_finite()) {
                (true, true) => format!("finite number from {minimum} to {maximum}"),
                (true, false) => format!("finite number at least {minimum}"),
                _ => "finite number".into(),
            };
            self.invalid(&field_path(prefix, name), &expected, json!(number));
        }
    }

    fn day(&mut self, prefix: &str, name: &str, value: Option<PartialDate>) {
        if let Some(date) = value
            && date.precision != Precision::Day
        {
            self.invalid(&field_path(prefix, name), "YYYY-MM-DD", json!(date));
        }
    }

    fn area(&mut self, prefix: &str, name: &str, value: Option<crate::units::Area>) {
        self.number(
            &field_path(prefix, name),
            "value",
            value.map(|area| area.value),
            0.0,
            f64::INFINITY,
        );
    }

    fn length(&mut self, prefix: &str, name: &str, value: Option<crate::units::Length>) {
        self.number(
            &field_path(prefix, name),
            "value",
            value.map(|length| length.value),
            0.0,
            f64::INFINITY,
        );
    }

    fn area_range(&mut self, prefix: &str, name: &str, value: Option<&AreaRange>) {
        if let Some(range) = value {
            let path = field_path(prefix, name);
            self.number(&path, "minimum", range.minimum, 0.0, f64::INFINITY);
            self.number(&path, "maximum", range.maximum, 0.0, f64::INFINITY);
            self.require(
                range.minimum.is_some() || range.maximum.is_some(),
                &field_path(&path, "minimum"),
                "Supply at least one area.",
            );
            if let (Some(minimum), Some(maximum)) = (range.minimum, range.maximum)
                && minimum > maximum
            {
                self.invalid(
                    &field_path(&path, "maximum"),
                    "maximum at least as large as minimum",
                    json!(maximum),
                );
            }
        }
    }

    fn rent_range(&mut self, name: &str, range: &RangeRate) {
        if let Some(maximum) = range.maximum
            && maximum.0 < range.amount.0
        {
            self.invalid(
                &field_path(name, "maximum"),
                "maximum at least as large as amount",
                json!(maximum),
            );
        }
    }

    fn observation(&mut self, facts: &ObservationFacts, prefix: &str) {
        self.require(
            facts.currency.is_some() || facts.association_fee.is_none(),
            &field_path(prefix, "currency"),
            "An observation with an association fee requires currency.",
        );
        numeric!(self, prefix, facts, nonnegative_int: number_of_units_total, number_of_buildings);
        self.number(
            prefix,
            "occupancy_percent",
            facts.occupancy_percent,
            0.0,
            100.0,
        );
        if let Some(site) = &facts.site {
            let path = field_path(prefix, "site");
            areas!(
                self,
                &path,
                site,
                lot_size_area,
                usable_land_area,
                buildable_area
            );
            self.length(&path, "frontage_length", site.frontage_length);
            self.length(&path, "depth", site.depth);
            numeric!(self, &path, site, nonnegative_int: buildable_units);
            self.features(&path, &site.features);
        }
        for (index, structure) in facts.structures.iter().enumerate() {
            let path = format!("{}[{index}]", field_path(prefix, "structures"));
            days!(self, &path, structure, valid_from_date, valid_to_date);
            areas!(
                self,
                &path,
                structure,
                living_area,
                above_grade_finished_area,
                finished_area,
                building_area_total,
                rentable_area,
                below_grade_unfinished_area,
                below_grade_finished_area
            );
            if let Some(status) = &structure.construction_status {
                self.fact_code(
                    "PropertyCondition",
                    &status.0,
                    &field_path(&path, "construction_status"),
                );
            }
            self.length(&path, "clear_height", structure.clear_height);
            self.number(
                &path,
                "stories_total",
                structure.stories_total,
                0.0,
                f64::INFINITY,
            );
            rooms!(self, &path, structure);
            numeric!(self, &path, structure, nonnegative_int: number_of_units_total, number_of_dock_doors, number_of_drive_in_doors, parking_total);
            self.features(&path, &structure.features);
        }
        for (index, space) in facts.spaces.iter().enumerate() {
            let path = format!("{}[{index}]", field_path(prefix, "spaces"));
            days!(self, &path, space, valid_from_date, valid_to_date);
            areas!(
                self,
                &path,
                space,
                living_area,
                above_grade_finished_area,
                above_grade_unfinished_area,
                below_grade_finished_area,
                below_grade_unfinished_area,
                rentable_area,
                usable_area
            );
            rooms!(self, &path, space);
            numeric!(self, &path, space, nonnegative_int: stories);
            self.features(&path, &space.features);
        }
        self.features(prefix, &facts.features);
    }

    fn features(&mut self, prefix: &str, features: &[FeatureInput]) {
        for (index, feature) in features.iter().enumerate() {
            let path = format!("{}[{index}]", field_path(prefix, "features"));
            self.number(&path, "quantity", feature.quantity, 0.0, f64::INFINITY);
            numeric!(self, &path, feature, nonnegative_int: count);
            let catalog = Catalog::builtin();
            if let Some(definition) = catalog.feature(&feature.category) {
                self.fact_code(
                    &definition.category,
                    &feature.code,
                    &field_path(&path, "code"),
                );
            } else {
                self.issues.push(unknown_feature_category(
                    catalog,
                    &json!(feature.category),
                    &field_path(&path, "category"),
                ));
            }
        }
    }

    fn fact_code(&mut self, lookup: &str, text: &str, path: &str) {
        if let Err(issue) = normalize_fact_code(lookup, text, path, Catalog::builtin()) {
            self.issues.push(issue);
        }
    }

    fn parties(&mut self, parties: &[PartyInput]) {
        for (index, party) in parties.iter().enumerate() {
            self.number(
                &format!("parties[{index}]"),
                "interest_percent",
                party.interest_percent,
                0.0,
                100.0,
            );
        }
    }
}

macro_rules! input {
    ($kind:ident, $ty:ty, $record:ident, $checks:ident, $body:block $(, $sample:expr)?) => {
        impl Input for $ty {
            const KIND: Kind = Kind::$kind;

            fn example() -> Self {
                let example = schema_example::<Self>();
                $(let example = ($sample)(example);)?
                serde_json::from_value(example).expect(concat!("example fits ", stringify!($ty), " input"))
            }

            fn check(&$record) -> Vec<Problem> {
                let mut $checks = Checks { issues: Vec::new() };
                $body
                $checks.issues
            }
        }
    };
}

input!(Document, NewDocument, self, checks, {
    if self.reuse && self.distinct {
        checks.invalid(
            "distinct",
            "at most one of reuse and distinct",
            json!(self.distinct),
        );
    }
    if let Some(bytes) = self.byte_length
        && bytes < 0
    {
        checks.invalid("byte_length", "integer at least zero", json!(bytes));
    }
    if let Some(digest) = &self.sha256
        && !(digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        checks.invalid("sha256", "64 hexadecimal digits", json!(digest));
    }
});

input!(Property, PropertyInput, self, checks, {
    checks.number("", "latitude", self.latitude, -90.0, 90.0);
    checks.number("", "longitude", self.longitude, -180.0, 180.0);
    if let Some(address) = &self.address {
        checks.number("address", "latitude", address.latitude, -90.0, 90.0);
        checks.number("address", "longitude", address.longitude, -180.0, 180.0);
        if !(address.country.len() == 2
            && address
                .country
                .bytes()
                .all(|byte| byte.is_ascii_uppercase()))
        {
            checks.invalid(
                "address.country",
                "two uppercase country-code letters",
                json!(address.country),
            );
        }
    }
    if let Some(parcel) = &self.parcel {
        checks.area("parcel", "land_area", parcel.land_area);
        checks.day("parcel", "retired_date", parcel.retired_date);
        if let Some(boundary) = &parcel.boundary_geojson
            && !boundary.is_object()
        {
            checks.invalid(
                "parcel.boundary_geojson",
                "GeoJSON object",
                boundary.clone(),
            );
        }
    }
});

input!(Observation, ObservationInput, self, checks, {
    checks.require(
        self.facts.as_of_date.is_some(),
        "as_of_date",
        "A standalone observation requires its date.",
    );
    checks.observation(&self.facts, "");
});

input!(Sale, NewSale, self, checks, {
    checks.require(
        self.status != SaleStatus::Closed || self.close_date.is_some(),
        "close_date",
        "A closed sale requires a close date.",
    );
    checks.require(
        self.price_basis == PriceBasis::Actual || self.portfolio.is_some(),
        "portfolio",
        "This price basis requires a portfolio.",
    );
    if self.price_basis == PriceBasis::PortfolioUnallocated
        && let Some(price) = self.close_price
    {
        checks.invalid(
            "close_price",
            "omit price for unallocated portfolio sales",
            json!(price),
        );
    }
    checks.number("", "interest_percent", self.interest_percent, 0.0, 100.0);
    checks.number("", "occupancy_percent", self.occupancy_percent, 0.0, 100.0);
    checks.number(
        "",
        "capitalization_rate_percent",
        self.capitalization_rate_percent,
        f64::NEG_INFINITY,
        f64::INFINITY,
    );
    if let Some(portfolio) = &self.portfolio {
        checks.number(
            "portfolio",
            "property_count",
            portfolio.property_count.map(f64::from),
            1.0,
            f64::INFINITY,
        );
    }
    if let Some(observation) = &self.observation {
        checks.observation(&observation.facts, "observation");
    }
    checks.parties(&self.parties);
});

input!(
    Lease,
    NewLease,
    self,
    checks,
    {
        days!(checks, "", self, execution_date, expiration_date);
        checks.area("", "leased_area", self.leased_area);
        checks.number(
            "",
            "term_months",
            self.term_months.map(f64::from),
            1.0,
            f64::INFINITY,
        );
        checks.number(
            "",
            "free_rent_months",
            self.free_rent_months,
            0.0,
            f64::INFINITY,
        );
        checks.require(
            self.effective_rent.is_none() || self.rent.is_some(),
            "rent",
            "Effective rent requires the parent rent basis and period.",
        );
        for (index, term) in self.terms.iter().flatten().enumerate() {
            let path = format!("terms[{index}]");
            if let Some(month) = term.from_month
                && term.from_date.is_some()
            {
                checks.invalid(
                    &field_path(&path, "from_month"),
                    "either from_date or from_month",
                    json!(month),
                );
            }
            checks.require(
                term.from_date.is_some() || term.from_month.is_some(),
                &field_path(&path, "from_month"),
                "A lease term requires from_date or from_month.",
            );
            checks.require(
                term.kind != LeaseTermKind::BaseRent || term.rent.is_some(),
                &field_path(&path, "rent"),
                "A base rent term requires an amount.",
            );
            checks.require(
                term.rent.is_none() || self.rent.is_some(),
                "rent",
                "Term rent requires the parent rent basis and period.",
            );
            checks.day(&path, "from_date", term.from_date);
            checks.number(
                &path,
                "interval_months",
                term.interval_months.map(f64::from),
                1.0,
                f64::INFINITY,
            );
            checks.number(
                &path,
                "abatement_percent",
                term.abatement_percent,
                0.0,
                100.0,
            );
            checks.number(
                &path,
                "escalation_percent",
                term.escalation_percent,
                f64::NEG_INFINITY,
                f64::INFINITY,
            );
            checks.number(
                &path,
                "floor_percent",
                term.floor_percent,
                f64::NEG_INFINITY,
                f64::INFINITY,
            );
            checks.number(
                &path,
                "ceiling_percent",
                term.ceiling_percent,
                f64::NEG_INFINITY,
                f64::INFINITY,
            );
        }
        if let Some(observation) = &self.observation {
            checks.observation(&observation.facts, "observation");
        }
        checks.parties(&self.parties);
    },
    |mut example: Value| {
        let mut escalation = example["terms"][0].clone();
        escalation["kind"] = json!("escalation");
        escalation["from_date"] = Value::Null;
        escalation["rent"] = Value::Null;
        let term = &mut example["terms"][0];
        term["from_month"] = Value::Null;
        term["to_month"] = json!(12);
        for name in [
            "escalation_type",
            "escalation_percent",
            "escalation_amount",
            "interval_months",
            "index_name",
            "floor_percent",
            "ceiling_percent",
            "abatement_percent",
        ] {
            term[name] = Value::Null;
        }
        let mut abatement = escalation.clone();
        abatement["kind"] = json!("abatement");
        abatement["from_month"] = json!(1);
        abatement["to_month"] = json!(4);
        escalation["abatement_percent"] = Value::Null;
        for name in [
            "escalation_type",
            "escalation_percent",
            "escalation_amount",
            "interval_months",
            "index_name",
            "floor_percent",
            "ceiling_percent",
        ] {
            abatement[name] = Value::Null;
        }
        example["terms"]
            .as_array_mut()
            .unwrap()
            .extend([escalation, abatement]);
        example
    }
);

input!(Listing, NewListing, self, checks, {
    days!(
        checks,
        "",
        self,
        listing_contract_date,
        purchase_contract_date,
        off_market_date,
        available_date
    );
    checks.area_range("", "available_area", self.available_area.as_ref());
    if let Some(rent) = &self.asking_rent {
        checks.rent_range("asking_rent", rent);
    }
    numeric!(checks, "", self, nonnegative_int: days_on_market, cumulative_days_on_market);
    for (index, event) in self.events.iter().flatten().enumerate() {
        let path = format!("events[{index}]");
        checks.day(&path, "event_date", Some(event.event_date));
        checks.require(
            event.rent.is_none() || self.asking_rent.is_some(),
            "asking_rent",
            "An event rent requires the listing rent basis and period.",
        );
    }
    if let Some(observation) = &self.observation {
        checks.observation(&observation.facts, "observation");
    }
    checks.parties(&self.parties);
});

input!(RentObservation, NewRentObservation, self, checks, {
    checks.day("", "observed_date", Some(self.observed_date));
    checks.area_range("", "unit_area", self.unit_area.as_ref());
    checks.rent_range("rate", &self.rate);
    numeric!(checks, "", self, nonnegative_int: bedrooms_total, bathrooms_full, bathrooms_three_quarter, bathrooms_half, unit_count, units_available);
    checks.parties(&self.parties);
});

input!(OperatingStatement, NewOperatingStatement, self, checks, {
    checks.day("", "period_start_date", self.period_start_date);
    checks.day("", "period_end_date", Some(self.period_end_date));
    checks.number(
        "",
        "period_months",
        Some(f64::from(self.period_months)),
        1.0,
        f64::INFINITY,
    );
    checks.number(
        "",
        "vacancy_percent",
        self.vacancy_percent,
        f64::NEG_INFINITY,
        f64::INFINITY,
    );
    checks.parties(&self.parties);
});

input!(Transfer, NewTransfer, self, checks, {
    days!(checks, "", self, instrument_date, recorded_date);
    checks.require(
        self.currency.is_some() || (self.consideration.is_none() && self.transfer_tax.is_none()),
        "currency",
        "A transfer with monetary amounts requires currency.",
    );
    checks.number("", "interest_percent", self.interest_percent, 0.0, 100.0);
    checks.parties(&self.parties);
});

input!(Assessment, NewAssessment, self, checks, {
    if !(0..=9999).contains(&self.tax_year) {
        checks.invalid("tax_year", "0000 to 9999", json!(self.tax_year));
    }
    days!(checks, "", self, period_start_date, period_end_date);
    checks.require(
        self.property_id.is_some() || self.parcel_id.is_some(),
        "property_id",
        "An assessment requires either property_id or parcel_id.",
    );
    checks.parties(&self.parties);
});
