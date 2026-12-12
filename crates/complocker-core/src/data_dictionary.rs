use crate::dictionary_names::loose;
pub use crate::dictionary_names::snake;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

pub const NOTICE: &str = "Residential field names and lookup values in CompLocker are derived from the RESO Data Dictionary 2.1, published by the Real Estate Standards Organization (RESO), and converted to snake_case. CompLocker is an independent project. It is not certified by, endorsed by, sponsored by, or affiliated with RESO. \"RESO\" is a trademark of the Real Estate Standards Organization.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CodeOrigin {
    Standard,
    Extension,
    Local,
    Ambiguous,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Code {
    pub key: String,
    pub origin: CodeOrigin,
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, Eq, PartialEq, serde::Serialize, Deserialize, schemars::JsonSchema)]
pub struct LookupValue {
    pub value: String,
    pub dictionary_value: String,
}

#[derive(
    Clone, Copy, Debug, serde::Serialize, Deserialize, schemars::JsonSchema, Eq, PartialEq,
)]
#[serde(rename_all = "snake_case")]
pub enum RecordContext {
    Sale,
    Lease,
    #[serde(rename = "always")]
    Unknown,
}

#[derive(
    Clone, Copy, Debug, serde::Serialize, Deserialize, schemars::JsonSchema, Eq, PartialEq,
)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Exact,
    Renamed,
    UnitConverted,
    LookupMapped,
    Lossy,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Route {
    pub data_dictionary_field: &'static str,
    pub target: &'static str,
    pub relative_path: bool,
    pub transform: &'static str,
    pub fit: Fit,
    pub when: RecordContext,
    pub note: Option<&'static str>,
}

#[derive(Debug)]
pub struct LabelMatch {
    pub routes: Vec<&'static Route>,
    pub not_a_fact: Option<&'static str>,
    pub not_stored: Option<&'static str>,
}

#[derive(Deserialize)]
struct Dictionary {
    fields: Vec<Field>,
    lookups: BTreeMap<String, Lookup>,
}

#[derive(Deserialize)]
struct Field {
    resource: String,
    name: String,
    snake_name: String,
    display_name: String,
    synonyms: Vec<String>,
    lookup: Option<String>,
}

#[derive(Deserialize)]
struct Lookup {
    values: Vec<DictionaryValue>,
    ambiguous_synonyms: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct DictionaryValue {
    key: String,
    snake_key: String,
    display_name: String,
    synonyms: Vec<String>,
}

#[derive(Deserialize)]
struct Routing {
    route: Vec<RouteSource>,
    not_a_fact: Vec<FieldRefusal>,
    not_stored: Vec<FieldRefusal>,
    excluded_value: Vec<ValueRule>,
    refused_value: Vec<ValueRule>,
    extension_code: Vec<ValueRule>,
    property_type: PropertyType,
    fee_frequency: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
struct FieldReference {
    #[serde(default = "property_resource")]
    resource: String,
    data_dictionary_field: String,
}

#[derive(Deserialize)]
struct RouteSource {
    #[serde(flatten)]
    field: FieldReference,
    target: String,
    #[serde(default)]
    relative_path: bool,
    transform: String,
    fit: Fit,
    when: RecordContext,
    note: Option<String>,
    #[serde(default)]
    source_labels: Vec<String>,
    #[serde(default)]
    excluded_source_labels: Vec<String>,
    #[serde(default)]
    qualified_only: bool,
    #[serde(default)]
    fallback: bool,
}

#[derive(Deserialize)]
struct FieldRefusal {
    #[serde(flatten)]
    field: FieldReference,
    note: String,
}

#[derive(Deserialize)]
struct ValueRule {
    lookup: String,
    key: String,
}

#[derive(Deserialize)]
struct PropertyType {
    lease: Vec<String>,
}

fn property_resource() -> String {
    "Property".into()
}

static DICTIONARY: LazyLock<Dictionary> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../registry/standards/data_dictionary/data-dictionary-2.1-subset.json"
    ))
    .expect("valid generated dictionary subset")
});

static ROUTING: LazyLock<Routing> = LazyLock::new(|| {
    toml::from_str(include_str!(
        "../../../registry/standards/data_dictionary/routing.toml"
    ))
    .expect("valid dictionary routing")
});

struct LabelIndex {
    routes: Vec<Route>,
    by_target: BTreeMap<String, Vec<usize>>,
    by_field_name: BTreeMap<String, Vec<usize>>,
    by_label: BTreeMap<String, Vec<usize>>,
    not_a_fact: BTreeMap<String, &'static str>,
    not_stored: BTreeMap<String, &'static str>,
}

static LABELS: LazyLock<LabelIndex> = LazyLock::new(|| {
    let mut routes = Vec::new();
    let mut by_target = BTreeMap::<String, Vec<usize>>::new();
    let mut by_field_name = BTreeMap::<String, Vec<usize>>::new();
    let mut by_label = BTreeMap::<String, Vec<usize>>::new();
    for source in &ROUTING.route {
        let field = find_field(&source.field);
        let target = source.target.as_str();
        // Units fill the measure target but have a distinct house label.
        let house_label = if source.transform == "unit" {
            format!("{target}_unit")
        } else {
            target.to_owned()
        };
        if !source.fallback {
            by_target
                .entry(loose(&house_label))
                .or_default()
                .push(routes.len());
        }
        let mut labels = Vec::new();
        labels.extend(source.source_labels.iter().map(String::as_str));
        if !source.qualified_only {
            by_field_name
                .entry(loose(&field.name))
                .or_default()
                .push(routes.len());
            labels.extend(field_labels(field));
            if !source.fallback {
                labels.extend(
                    house_label
                        .rsplit('.')
                        .next()
                        .filter(|name| !name.ends_with("[]")),
                );
            }
        }
        let excluded: Vec<_> = source
            .excluded_source_labels
            .iter()
            .map(|label| loose(label))
            .collect();
        for label in labels {
            let label = loose(label);
            if !excluded.contains(&label) {
                let matches = by_label.entry(label).or_default();
                if matches.last() != Some(&routes.len()) {
                    matches.push(routes.len());
                }
            }
        }
        routes.push(Route {
            data_dictionary_field: &field.name,
            target,
            relative_path: source.relative_path,
            transform: &source.transform,
            fit: source.fit,
            when: source.when,
            note: source.note.as_deref(),
        });
    }
    LabelIndex {
        routes,
        by_target,
        by_field_name,
        by_label,
        not_a_fact: index_refusals(&ROUTING.not_a_fact),
        not_stored: index_refusals(&ROUTING.not_stored),
    }
});

fn index_refusals(entries: &'static [FieldRefusal]) -> BTreeMap<String, &'static str> {
    entries
        .iter()
        .flat_map(|entry| {
            field_labels(find_field(&entry.field)).map(|label| (loose(label), entry.note.as_str()))
        })
        .collect()
}

fn field_labels(field: &Field) -> impl Iterator<Item = &str> {
    [field.name.as_str(), &field.snake_name, &field.display_name]
        .into_iter()
        .chain(field.synonyms.iter().map(String::as_str))
}

fn find_field(reference: &FieldReference) -> &'static Field {
    DICTIONARY
        .fields
        .iter()
        .find(|field| {
            field.resource == reference.resource && field.name == reference.data_dictionary_field
        })
        .expect("routed field in generated dictionary")
}

fn lookup_name(input: &str) -> Option<&'static str> {
    let name = loose(input);
    DICTIONARY
        .lookups
        .keys()
        .find(|key| loose(key) == name)
        .map(String::as_str)
        .or_else(|| {
            DICTIONARY
                .fields
                .iter()
                .find(|field| field.lookup.is_some() && loose(&field.name) == name)
                .and_then(|field| field.lookup.as_deref())
        })
}

fn value_rule_matches(rule: &ValueRule, lookup: &str, key: &str) -> bool {
    loose(&rule.lookup) == loose(lookup) && loose(&rule.key) == loose(key)
}

pub fn normalize_code(lookup: &str, input: &str) -> Code {
    let canonical_name = lookup_name(lookup).unwrap_or(lookup);
    let entry = DICTIONARY.lookups.get(canonical_name);
    let normalized = loose(input);
    let code = |key: &str, origin| Code {
        key: key.to_owned(),
        origin,
        candidates: Vec::new(),
    };

    if let Some(value) = entry.and_then(|lookup| {
        lookup.values.iter().find(|value| {
            [&value.key, &value.snake_key, &value.display_name]
                .iter()
                .any(|label| loose(label) == normalized)
        })
    }) {
        return code(&value.snake_key, CodeOrigin::Standard);
    }
    if let Some(extension) = ROUTING
        .extension_code
        .iter()
        .find(|rule| value_rule_matches(rule, canonical_name, input))
    {
        return code(&extension.key, CodeOrigin::Extension);
    }
    if let Some(lookup) = entry {
        if let Some((_, candidates)) = lookup
            .ambiguous_synonyms
            .iter()
            .find(|(synonym, _)| loose(synonym) == normalized)
        {
            return Code {
                key: local_key(input),
                origin: CodeOrigin::Ambiguous,
                candidates: candidates.clone(),
            };
        }
        if let Some(value) = lookup.values.iter().find(|value| {
            value
                .synonyms
                .iter()
                .any(|synonym| loose(synonym) == normalized)
        }) {
            return code(&value.snake_key, CodeOrigin::Standard);
        }
    }
    Code {
        key: local_key(input),
        origin: CodeOrigin::Local,
        candidates: Vec::new(),
    }
}

fn local_key(input: &str) -> String {
    input
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(snake)
        .collect::<Vec<_>>()
        .join("_")
}

pub fn export_code(lookup: &str, key: &str) -> Option<&'static str> {
    DICTIONARY
        .lookups
        .get(lookup_name(lookup)?)?
        .values
        .iter()
        .find(|value| value.snake_key == key)
        .map(|value| value.display_name.as_str())
}

pub fn lookup_values(lookup: &str) -> Vec<LookupValue> {
    let Some(name) = lookup_name(lookup) else {
        return Vec::new();
    };
    DICTIONARY.lookups[name]
        .values
        .iter()
        .filter(|value| {
            !ROUTING
                .excluded_value
                .iter()
                .any(|rule| value_rule_matches(rule, name, &value.snake_key))
        })
        .map(|value| LookupValue {
            value: value.snake_key.clone(),
            dictionary_value: value.display_name.clone(),
        })
        .collect()
}

pub fn ambiguous_synonyms(lookup: &str) -> Vec<(&'static str, Vec<&'static str>)> {
    let Some(name) = lookup_name(lookup) else {
        return Vec::new();
    };
    DICTIONARY.lookups[name]
        .ambiguous_synonyms
        .iter()
        .map(|(synonym, candidates)| {
            (
                synonym.as_str(),
                candidates.iter().map(String::as_str).collect(),
            )
        })
        .collect()
}

pub fn refused_value(lookup: &str, key: &str) -> bool {
    let name = lookup_name(lookup).unwrap_or(lookup);
    ROUTING
        .refused_value
        .iter()
        .any(|rule| value_rule_matches(rule, name, key))
}

pub fn record_context(property_type: &str) -> RecordContext {
    let code = normalize_code("PropertyType", property_type);
    if ROUTING.property_type.lease.contains(&code.key) {
        RecordContext::Lease
    } else if code.origin == CodeOrigin::Standard {
        RecordContext::Sale
    } else {
        RecordContext::Unknown
    }
}

pub fn resolve_label(label: &str, context: RecordContext) -> LabelMatch {
    let key = loose(label);
    let matches = LABELS
        .by_target
        .get(&key)
        .or_else(|| LABELS.by_field_name.get(&key))
        .or_else(|| LABELS.by_label.get(&key));
    let routes = matches
        .into_iter()
        .flatten()
        .map(|index| &LABELS.routes[*index])
        .filter(|route| {
            context == RecordContext::Unknown
                || route.when == RecordContext::Unknown
                || route.when == context
        })
        .collect();
    LabelMatch {
        routes,
        not_a_fact: LABELS.not_a_fact.get(&key).copied(),
        not_stored: LABELS.not_stored.get(&key).copied(),
    }
}

pub fn routes_for_target(target: &str) -> Vec<&'static Route> {
    LABELS
        .routes
        .iter()
        .filter(|route| route.target == target)
        .collect()
}

pub fn fee_frequency_months(key: &str) -> Option<f64> {
    let key = loose(key);
    ROUTING
        .fee_frequency
        .iter()
        .find(|(label, _)| loose(label) == key)
        .map(|(_, months)| *months)
}

#[cfg(test)]
fn dictionary() -> &'static Dictionary {
    &DICTIONARY
}

#[cfg(test)]
fn routes() -> &'static [Route] {
    &LABELS.routes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(result: LabelMatch) -> Vec<&'static str> {
        result
            .routes
            .into_iter()
            .map(|route| route.target)
            .collect()
    }

    #[test]
    fn snake_follows_the_three_rules() {
        for (input, expected) in [
            ("ClosePrice", "close_price"),
            ("ActiveUnderContract", "active_under_contract"),
            ("MLSAreaMajor", "mls_area_major"),
            ("PoolPrivateYN", "pool_private_yn"),
            ("PostalCodePlus4", "postal_code_plus4"),
            ("BuyerAgentAOR", "buyer_agent_aor"),
        ] {
            assert_eq!(snake(input), expected);
        }
    }

    #[test]
    fn lookup_values_normalize_from_any_spelling() {
        for spelling in [
            "ActiveUnderContract",
            "Active Under Contract",
            "active_under_contract",
            "ACTIVE UNDER CONTRACT",
        ] {
            let code = normalize_code("StandardStatus", spelling);
            assert_eq!(
                (code.key.as_str(), code.origin),
                ("active_under_contract", CodeOrigin::Standard)
            );
        }
        assert_eq!(
            normalize_code("SpecialListingConditions", "Real Estate Owned").key,
            "real_estate_owned"
        );
        assert_eq!(
            normalize_code("CommonInterest", "Planned Development").key,
            "planned_development"
        );
    }

    #[test]
    fn every_subset_value_round_trips_exactly() {
        for (lookup, entry) in &dictionary().lookups {
            for value in &entry.values {
                assert_eq!(
                    export_code(lookup, &value.snake_key),
                    Some(value.display_name.as_str())
                );
                for label in [&value.key, &value.snake_key, &value.display_name] {
                    let code = normalize_code(lookup, label);
                    assert_eq!(
                        (code.key.as_str(), code.origin),
                        (value.snake_key.as_str(), CodeOrigin::Standard),
                        "{lookup}.{label}"
                    );
                }
                for synonym in &value.synonyms {
                    let shared = entry
                        .values
                        .iter()
                        .filter(|other| {
                            other
                                .synonyms
                                .iter()
                                .any(|claim| loose(claim) == loose(synonym))
                        })
                        .count()
                        > 1;
                    let exact = entry.values.iter().any(|other| {
                        [&other.key, &other.snake_key, &other.display_name]
                            .iter()
                            .any(|label| loose(label) == loose(synonym))
                    });
                    if !shared && !exact {
                        assert_eq!(
                            normalize_code(lookup, synonym).key,
                            value.snake_key,
                            "{lookup}.{synonym}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn snake_is_mechanical_and_overrides_are_routes() {
        use std::collections::BTreeSet;
        let renamed = routes()
            .iter()
            .filter(|route| route.fit == Fit::Renamed)
            .map(|route| (route.data_dictionary_field, route.target))
            .collect::<BTreeSet<_>>();
        assert_eq!(
            renamed,
            BTreeSet::from([
                ("StateOrProvince", "property.address.region"),
                ("CountyOrParish", "property.address.administrative_area"),
                ("TaxLegalDescription", "property.parcel.legal_description"),
                ("PropertyType", "observation.use_class"),
                ("PropertySubType", "observation.use_type"),
                ("CapRate", "sale.capitalization_rate_percent"),
                ("FrontageLengthNumeric", "observation.site.frontage_length"),
                ("LotSizeAcres", "observation.site.lot_size_area"),
                ("LotSizeSquareFeet", "observation.site.lot_size_area"),
                ("TaxAnnualAmount", "assessment.tax_amount"),
                ("TaxAssessedValue", "assessment.assessed_total"),
                ("LeaseRate", "lease.rent"),
                ("LeaseAmount", "lease.rent"),
                ("LeaseTerm", "lease.term_months"),
                ("OriginalListPrice", "listing.events[].rent"),
                ("UnitTypeBedsTotal", "rent_observation.bedrooms_total"),
                ("UnitTypeUnitsTotal", "rent_observation.unit_count"),
                ("UnitTypeActualRent", "rent_observation.rate"),
            ])
        );
        let exceptions = routes()
            .iter()
            .filter(|route| {
                route.fit != Fit::Renamed
                    && route.target.rsplit('.').next().unwrap()
                        != snake(route.data_dictionary_field)
            })
            .map(|route| (route.data_dictionary_field, route.target))
            .collect::<BTreeSet<_>>();
        let feature_fields = [
            "AccessibilityFeatures",
            "Appliances",
            "AssociationAmenities",
            "AssociationFeeIncludes",
            "Basement",
            "CarportSpaces",
            "CommonWalls",
            "ConstructionMaterials",
            "Cooling",
            "ExteriorFeatures",
            "FireplaceFeatures",
            "Flooring",
            "FoundationDetails",
            "GarageSpaces",
            "GreenEnergyEfficient",
            "Heating",
            "Levels",
            "LotFeatures",
            "ParkingFeatures",
            "PatioAndPorchFeatures",
            "PoolFeatures",
            "Roof",
            "Sewer",
            "Utilities",
            "WaterSource",
            "WaterfrontFeatures",
        ];
        let expected = [
            (
                "AboveGradeFinishedAreaUnits",
                "observation.spaces[].above_grade_finished_area",
            ),
            (
                "AboveGradeFinishedAreaUnits",
                "observation.structures[].above_grade_finished_area",
            ),
            (
                "AboveGradeUnfinishedAreaUnits",
                "observation.spaces[].above_grade_unfinished_area",
            ),
            ("AssociationFee", "observation.association_fee.amount"),
            (
                "AssociationFeeFrequency",
                "observation.association_fee.frequency",
            ),
            ("BackOnMarketDate", "listing.events[].event_date"),
            (
                "BelowGradeFinishedAreaUnits",
                "observation.spaces[].below_grade_finished_area",
            ),
            (
                "BelowGradeFinishedAreaUnits",
                "observation.structures[].below_grade_finished_area",
            ),
            (
                "BelowGradeUnfinishedAreaUnits",
                "observation.spaces[].below_grade_unfinished_area",
            ),
            (
                "BelowGradeUnfinishedAreaUnits",
                "observation.structures[].below_grade_unfinished_area",
            ),
            (
                "BuildingAreaUnits",
                "observation.structures[].building_area_total",
            ),
            ("CancellationDate", "listing.events[].event_date"),
            ("CloseDate", "lease.execution_date"),
            ("ClosePrice", "lease.rent"),
            ("ContractStatusChangeDate", "listing.events[].event_date"),
            (
                "FrontageLengthNumericUnit",
                "observation.site.frontage_length",
            ),
            ("LeaseAmountFrequency", "lease.rent.period"),
            ("LeaseRateFrequency", "lease.rent.period"),
            ("LeaseRateUnit", "lease.rent.basis"),
            ("ListPrice", "listing.asking_rent"),
            ("ListingId", "listing.identifiers[]"),
            ("ListingKey", "listing.identifiers[]"),
            ("LivingAreaUnits", "observation.spaces[].living_area"),
            ("LivingAreaUnits", "observation.structures[].living_area"),
            ("LotSizeUnits", "observation.site.lot_size_area"),
            ("PreviousListPrice", "listing.events[].list_price"),
            ("PreviousListPrice", "listing.events[].rent"),
            ("PriceChangeTimestamp", "listing.events[].event_date"),
            (
                "PropertyCondition",
                "observation.structures[].construction_status",
            ),
            ("TaxBlock", "property.parcel.attributes"),
            ("TaxLot", "property.parcel.attributes"),
            ("UniversalParcelId", "property.parcel.identifiers[]"),
            ("UniversalPropertyId", "property.identifiers[]"),
            ("WithdrawnDate", "listing.events[].event_date"),
        ]
        .into_iter()
        .chain(feature_fields.map(|field| (field, "observation.features[]")));
        assert_eq!(exceptions, expected.collect());
    }

    #[test]
    fn dictionary_synonyms_resolve_when_unambiguous() {
        assert_eq!(normalize_code("StandardStatus", "Sold").key, "closed");
        assert_eq!(
            normalize_code("StandardStatus", "Contingent").key,
            "active_under_contract"
        );
    }

    #[test]
    fn ambiguous_synonyms_are_never_guessed() {
        for (lookup, synonym, candidates) in [
            ("StandardStatus", "Temp Off Market", ["hold", "withdrawn"]),
            ("PropertySubType", "Flat", ["apartment", "condominium"]),
        ] {
            let code = normalize_code(lookup, synonym);
            assert_eq!(code.origin, CodeOrigin::Ambiguous);
            assert_eq!(code.candidates, candidates);
            assert!(ambiguous_synonyms(lookup).contains(&(synonym, candidates.to_vec())));
        }
        assert_eq!(
            normalize_code("StandardStatus", "Hold").origin,
            CodeOrigin::Standard
        );
        assert_eq!(
            normalize_code("StandardStatus", "Temp Off Market").key,
            "temp_off_market"
        );
    }

    #[test]
    fn excluded_values_are_not_advertised() {
        let values = lookup_values("StandardStatus");
        assert_eq!(values.len(), 9);
        assert!(
            !values
                .iter()
                .any(|value| ["delete", "incomplete"].contains(&value.value.as_str()))
        );
    }

    #[test]
    fn lease_fields_route_with_their_dimensions() {
        for (label, target, transform) in [
            ("LeaseRate", "lease.rent", "lease_rate"),
            ("LeaseTerm", "lease.term_months", "lease_term"),
            ("LeaseRateUnit", "lease.rent.basis", "lease_rate"),
            ("LeaseRateFrequency", "lease.rent.period", "lease_rate"),
            ("LeaseAmountFrequency", "lease.rent.period", "lease_rate"),
            ("OriginalListPrice", "listing.events[].rent", "money"),
            (
                "FrontageLengthNumericUnit",
                "observation.site.frontage_length",
                "unit",
            ),
        ] {
            let result = resolve_label(label, RecordContext::Lease);
            assert_eq!(result.routes.len(), 1, "{label}");
            assert_eq!(
                (result.routes[0].target, result.routes[0].transform),
                (target, transform)
            );
        }
        let result = resolve_label("CloseDate", RecordContext::Lease);
        assert_eq!(result.routes.len(), 1);
        assert_eq!(
            (result.routes[0].target, result.routes[0].fit),
            ("lease.execution_date", Fit::Lossy)
        );
        for label in [
            "Residential Lease",
            "ResidentialLease",
            "Commercial Lease",
            "CommercialLease",
        ] {
            assert_eq!(record_context(label), RecordContext::Lease);
        }
        assert_eq!(record_context("Residential"), RecordContext::Sale);
        assert_eq!(record_context(""), RecordContext::Unknown);
    }

    #[test]
    fn unknown_values_are_kept_as_local() {
        let code = normalize_code("SpecialListingConditions", "Estate Sale - As Is");
        assert_eq!(
            (code.key.as_str(), code.origin),
            ("estate_sale_as_is", CodeOrigin::Local)
        );
        assert_eq!(
            normalize_code("LocalLookup", "Area 51 / LOFT").key,
            "area_51_loft"
        );
    }

    #[test]
    fn extension_codes_are_recognised() {
        let code = normalize_code("SpecialListingConditions", "Related Party");
        assert_eq!(
            (code.key.as_str(), code.origin),
            ("related_party", CodeOrigin::Extension)
        );
        assert_eq!(export_code("SpecialListingConditions", &code.key), None);
    }

    #[test]
    fn close_price_on_a_lease_is_rent() {
        assert_eq!(
            targets(resolve_label("ClosePrice", RecordContext::Sale)),
            ["sale.close_price"]
        );
        assert_eq!(
            targets(resolve_label("ClosePrice", RecordContext::Lease)),
            ["lease.rent"]
        );
        assert_eq!(
            targets(resolve_label("ListPrice", RecordContext::Lease)),
            ["listing.asking_rent"]
        );
        assert_eq!(
            targets(resolve_label("ClosePrice", RecordContext::Unknown)),
            ["sale.close_price", "lease.rent"]
        );
        assert_eq!(
            targets(resolve_label("Sold Price", RecordContext::Unknown)),
            ["sale.close_price"]
        );
    }

    #[test]
    fn labels_resolve_through_synonyms() {
        for (label, target) in [
            ("Sold Price", "sale.close_price"),
            ("SoldPrice", "sale.close_price"),
            ("sale price", "sale.close_price"),
            ("LivingArea", "observation.structures[].living_area"),
            ("SqFt", "observation.structures[].living_area"),
            ("Baths Full", "observation.structures[].bathrooms_full"),
            ("Lot Acres", "observation.site.lot_size_area"),
            ("DOM", "listing.days_on_market"),
            ("BedroomsTotal", "observation.structures[].bedrooms_total"),
            (
                "administrative_area",
                "property.address.administrative_area",
            ),
        ] {
            assert_eq!(
                targets(resolve_label(label, RecordContext::Unknown)),
                [target],
                "{label}"
            );
        }
        assert!(
            resolve_label("Open House Flag", RecordContext::Unknown)
                .routes
                .is_empty()
        );
        assert_eq!(
            routes_for_target("observation.site.lot_size_area")[0].data_dictionary_field,
            "LotSizeArea"
        );
    }

    #[test]
    fn qualified_labels_distinguish_primary_routes_from_companions() {
        for (label, field, transform) in [
            ("observation.structures[].living_area", "LivingArea", "area"),
            ("observation.spaces[].living_area", "LivingArea", "area"),
            (
                "observation.structures[].living_area_unit",
                "LivingAreaUnits",
                "unit",
            ),
            (
                "observation.spaces[].living_area_unit",
                "LivingAreaUnits",
                "unit",
            ),
            ("observation.site.lot_size_area", "LotSizeArea", "area"),
            (
                "observation.site.lot_size_area_unit",
                "LotSizeUnits",
                "unit",
            ),
            (
                "observation.site.frontage_length_unit",
                "FrontageLengthNumericUnit",
                "unit",
            ),
            ("listing.list_price", "ListPrice", "money"),
        ] {
            let matched = resolve_label(label, RecordContext::Unknown);
            assert_eq!(matched.routes.len(), 1, "{label}");
            assert_eq!(
                (
                    matched.routes[0].data_dictionary_field,
                    matched.routes[0].transform
                ),
                (field, transform),
                "{label}"
            );
        }
        for label in [
            "LivingAreaUnits",
            "Living Area Units",
            "FrontageLengthNumericUnit",
        ] {
            let matched = resolve_label(label, RecordContext::Unknown);
            assert_eq!(matched.routes.len(), 1, "{label}");
            assert_eq!(matched.routes[0].transform, "unit");
        }
    }

    #[test]
    fn qualified_collections_preserve_categories_and_identifier_schemes() {
        let features = resolve_label("observation.features[]", RecordContext::Unknown);
        assert_eq!(features.routes, routes_for_target("observation.features[]"));
        assert!(
            features
                .routes
                .iter()
                .any(|route| route.data_dictionary_field == "Heating")
        );
        assert!(
            features
                .routes
                .iter()
                .any(|route| route.data_dictionary_field == "Cooling")
        );
        for target in ["listing.events[].event_date", "property.parcel.attributes"] {
            let aggregate = resolve_label(target, RecordContext::Unknown);
            assert_eq!(aggregate.routes, routes_for_target(target));
            assert!(aggregate.routes.len() > 1, "{target}");
        }
        let identifiers = resolve_label("listing.identifiers[]", RecordContext::Unknown);
        assert_eq!(
            identifiers.routes,
            routes_for_target("listing.identifiers[]")
        );
        for (field, scheme) in [
            ("ListingId", "reso_listing_id"),
            ("ListingKey", "reso_listing_key"),
        ] {
            let route = identifiers
                .routes
                .iter()
                .find(|route| route.data_dictionary_field == field)
                .unwrap();
            assert!(route.note.unwrap().contains(scheme));
        }
    }

    #[test]
    fn opinion_and_remark_fields_are_flagged() {
        for label in [
            "View",
            "YearBuiltEffective",
            "BedroomsPossible",
            "WalkScore",
            "GeneralCondition",
        ] {
            let result = resolve_label(label, RecordContext::Unknown);
            assert!(
                result.routes.is_empty() && result.not_a_fact.is_some(),
                "{label}"
            );
        }
        let baths = resolve_label("UnitTypeBathsTotal", RecordContext::Unknown);
        assert!(baths.routes.is_empty());
        assert!(
            baths
                .not_stored
                .unwrap()
                .contains("full, three-quarter, or half")
        );
        let result = resolve_label("PublicRemarks", RecordContext::Unknown);
        assert!(result.routes.is_empty() && result.not_stored.is_some());
        assert!(refused_value("LotFeatures", "secluded"));
        assert!(refused_value("ExteriorFeatures", "Private Yard"));
        assert!(!refused_value("PropertyCondition", "new_construction"));
    }

    #[test]
    fn fee_frequencies_convert_to_months() {
        for (key, months) in [
            ("monthly", Some(1.0)),
            ("quarterly", Some(3.0)),
            ("annually", Some(12.0)),
            ("bi_monthly", Some(2.0)),
            ("one_time", None),
            ("seasonal", None),
        ] {
            assert_eq!(fee_frequency_months(key), months, "{key}");
        }
    }

    #[test]
    fn notice_never_claims_a_relationship() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let spec = std::fs::read_to_string(
            root.join("docs/superpowers/specs/2026-12-12-complocker-v1-schema-design.md"),
        )
        .unwrap();
        let paragraph = spec
            .lines()
            .find_map(|line| line.strip_prefix("> Residential field names"))
            .map(|rest| format!("Residential field names{rest}"))
            .unwrap();
        assert_eq!(NOTICE, paragraph);
        let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
        let notice =
            std::fs::read_to_string(root.join("registry/standards/data_dictionary/NOTICE.md"))
                .unwrap();
        assert!(notice.contains("https://www.reso.org/eula/"));
        for text in [NOTICE, &readme, &notice] {
            assert!(text.contains(&paragraph));
            let rest = text.replace(&paragraph, "").to_lowercase();
            for word in ["compliant", "compatible", "certified"] {
                assert!(!rest.contains(word));
            }
        }
    }
}
