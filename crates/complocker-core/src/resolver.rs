use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use crate::{
    date::PartialDate,
    id::Id,
    money::Money,
    units::{Area, AreaUnit, Length, to_square_meters},
    vocabulary::Method,
};
use jiff::civil::Date;

pub const RESOLVER_VERSION: i32 = 2;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Property,
    Site,
    Structure(Id),
    Space(Id),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Integer(i64),
    Number(f64),
    Text(String),
    Boolean(bool),
    Area(Area),
    Length(Length),
    Money(Money),
    List(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct FeatureFact {
    pub code: String,
    pub count: Option<i32>,
    pub quantity: Option<f64>,
    pub unit: Option<String>,
    pub year: Option<i32>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ObservationFacts {
    pub id: Id,
    pub as_of: PartialDate,
    pub method: Method,
    pub fields: Vec<(Subject, String, Value)>,
    pub features: Vec<(Subject, String, FeatureFact)>,
}

#[derive(Debug, Clone)]
pub struct Lifecycle {
    pub subject: Subject,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
}

#[derive(Debug, Default)]
pub struct ResolveInput {
    pub target: Option<PartialDate>,
    pub linked_observation: Option<Id>,
    pub observations: Vec<ObservationFacts>,
    pub lifecycles: Vec<Lifecycle>,
    pub space_parents: Vec<(Id, Id)>,
    pub allow_later: bool,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    // Ordered from strongest to weakest provenance.
    Exact,
    CarriedForward,
    FromLater,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ResolvedField {
    pub subject: Subject,
    pub name: String,
    pub value: Value,
    pub observation_id: Id,
    pub origin: Origin,
    pub age_days: i64,
    pub summed_units: u32,
    /// The observation behind each part, ordered by space ID.
    pub summed_from: Vec<Id>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ResolvedFeatures {
    pub subject: Subject,
    pub category: String,
    pub rows: Vec<FeatureFact>,
    pub observation_id: Id,
    pub origin: Origin,
    pub age_days: i64,
}

crate::vocabulary::vocabulary!(StateStatus {
    Exact = "exact",
    Carried = "carried",
    Later = "later",
    None = "none",
    Undated = "undated",
});

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ResolvedState {
    pub fields: Vec<ResolvedField>,
    pub features: Vec<ResolvedFeatures>,
    pub status: StateStatus,
    pub version: i32,
}

pub fn resolve(input: &ResolveInput) -> ResolvedState {
    let target = input.target.as_ref().map(PartialDate::interval);
    let lifecycles: BTreeMap<_, _> = input
        .lifecycles
        .iter()
        .map(|life| (life.subject, life))
        .collect();
    let mut candidates: Vec<_> = input
        .observations
        .iter()
        .filter_map(|observation| {
            Candidate::new(
                observation,
                input.linked_observation,
                target,
                input.allow_later,
            )
        })
        .collect();
    candidates.sort_by_key(|candidate| {
        (
            candidate.class,
            method_rank(candidate.observation.method),
            candidate.observation.id,
        )
    });

    // A later currency alone cannot redenominate an earlier fee.
    let fee_source = candidates
        .iter()
        .find(|candidate| {
            candidate
                .observation
                .fields
                .iter()
                .any(|(subject, name, _)| {
                    *subject == Subject::Property && name == "association_fee"
                })
        })
        .map(|candidate| candidate.observation.id);
    let mut fields = BTreeMap::new();
    let mut features = BTreeMap::new();
    for candidate in &candidates {
        let observation = candidate.observation;
        let usable = |subject| {
            target.is_none_or(|interval| {
                lifecycles.get(&subject).is_none_or(|life| {
                    overlaps(life, interval) && overlaps(life, candidate.interval)
                })
            })
        };
        for (subject, name, value) in &observation.fields {
            if *subject == Subject::Property
                && matches!(name.as_str(), "currency" | "association_fee_frequency")
                && fee_source.is_some_and(|id| id != observation.id)
            {
                continue;
            }
            if usable(*subject) {
                fields
                    .entry((*subject, name.as_str()))
                    .or_insert_with(|| ResolvedField {
                        subject: *subject,
                        name: name.clone(),
                        value: value.clone(),
                        observation_id: observation.id,
                        origin: candidate.origin(),
                        age_days: candidate.age_days,
                        summed_units: 0,
                        summed_from: Vec::new(),
                    });
            }
        }
        for (subject, category, row) in &observation.features {
            if !usable(*subject) {
                continue;
            }
            let resolved = features
                .entry((*subject, category.as_str()))
                .or_insert_with(|| ResolvedFeatures {
                    subject: *subject,
                    category: category.clone(),
                    rows: Vec::new(),
                    observation_id: observation.id,
                    origin: candidate.origin(),
                    age_days: candidate.age_days,
                });
            if resolved.observation_id == observation.id {
                resolved.rows.push(row.clone());
            }
        }
    }
    for resolved in features.values_mut() {
        if matches!(resolved.rows.as_slice(), [row] if row.code == "none") {
            resolved.rows.clear();
        }
    }

    if let Some(interval) = target {
        let mut spaces = BTreeMap::<Id, BTreeSet<Id>>::new();
        for &(space, structure) in &input.space_parents {
            if [Subject::Space(space), Subject::Structure(structure)]
                .into_iter()
                .all(|subject| {
                    lifecycles
                        .get(&subject)
                        .is_none_or(|life| overlaps(life, interval))
                })
            {
                spaces.entry(structure).or_default().insert(space);
            }
        }
        let observation_dates: BTreeMap<_, _> = candidates
            .iter()
            .map(|candidate| (candidate.observation.id, candidate.interval))
            .collect();
        sum_units(&mut fields, spaces, &observation_dates);
    }

    let status = if target.is_none() {
        StateStatus::Undated
    } else {
        match fields.values().map(|field| field.origin).max() {
            Some(Origin::Exact) => StateStatus::Exact,
            Some(Origin::CarriedForward) => StateStatus::Carried,
            Some(Origin::FromLater) => StateStatus::Later,
            None => StateStatus::None,
        }
    };
    ResolvedState {
        fields: fields.into_values().collect(),
        features: features.into_values().collect(),
        status,
        version: RESOLVER_VERSION,
    }
}

type Interval = (Date, Date);

pub fn overlaps(life: &Lifecycle, (start, end): Interval) -> bool {
    life.valid_from.is_none_or(|from| from <= end) && life.valid_to.is_none_or(|to| to >= start)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ObservationClass {
    Exact,
    Earlier(Reverse<Date>),
    Overlapping(Date),
    Later(Date),
}

struct Candidate<'a> {
    observation: &'a ObservationFacts,
    interval: Interval,
    class: ObservationClass,
    age_days: i64,
}

impl<'a> Candidate<'a> {
    fn new(
        observation: &'a ObservationFacts,
        linked: Option<Id>,
        target: Option<Interval>,
        allow_later: bool,
    ) -> Option<Self> {
        use ObservationClass::*;
        let interval = observation.as_of.interval();
        let (start, end) = interval;
        let (class, age_days) = if linked == Some(observation.id) {
            (Exact, 0)
        } else {
            let (target_start, target_end) = target?;
            if end <= target_start {
                (Earlier(Reverse(end)), days_between(end, target_start))
            } else if !allow_later {
                return None;
            } else if start <= target_end {
                (Overlapping(start), 0)
            } else {
                (Later(start), days_between(start, target_end))
            }
        };
        Some(Self {
            observation,
            interval,
            class,
            age_days,
        })
    }

    fn origin(&self) -> Origin {
        match self.class {
            ObservationClass::Exact => Origin::Exact,
            ObservationClass::Earlier(_) => Origin::CarriedForward,
            ObservationClass::Overlapping(_) | ObservationClass::Later(_) => Origin::FromLater,
        }
    }
}

fn days_between(start: Date, end: Date) -> i64 {
    end.duration_since(start).as_secs() / 86_400
}

fn method_rank(method: Method) -> u8 {
    match method {
        Method::Measurement => 0,
        Method::Inspection => 1,
        Method::Document => 2,
        Method::PublicRecord => 3,
        Method::Listing => 4,
        Method::PartyReport => 5,
        Method::Inferred => 6,
        Method::Other => 7,
    }
}

const SUMMABLE: [&str; 12] = [
    "living_area",
    "above_grade_finished_area",
    "below_grade_finished_area",
    "rentable_area",
    "bedrooms_total",
    "bedrooms_above_grade",
    "bathrooms_full",
    "bathrooms_full_above_grade",
    "bathrooms_three_quarter",
    "bathrooms_half",
    "bathrooms_half_above_grade",
    "rooms_above_grade",
];

fn sum_units(
    fields: &mut BTreeMap<(Subject, &str), ResolvedField>,
    spaces: BTreeMap<Id, BTreeSet<Id>>,
    observation_dates: &BTreeMap<Id, Interval>,
) {
    for (structure, units) in spaces {
        let subject = Subject::Structure(structure);
        let Ok(summed_units) = u32::try_from(units.len()) else {
            continue;
        };
        if !matches!(
            fields.get(&(subject, "number_of_units_total")).map(|field| &field.value),
            Some(Value::Integer(count)) if *count == i64::from(summed_units)
        ) {
            continue;
        }

        for name in SUMMABLE {
            if fields.contains_key(&(subject, name)) {
                continue;
            }
            let Some(parts) = units
                .iter()
                .map(|unit| fields.get(&(Subject::Space(*unit), name)))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let Some(value) = sum_values(&parts) else {
                continue;
            };
            let newest = parts
                .iter()
                .map(|part| part.observation_id)
                .max_by_key(|id| (observation_dates[id], *id))
                .expect("a sum has at least one part");
            let origin = parts
                .iter()
                .map(|part| part.origin)
                .max()
                .expect("a sum has at least one part");
            let age_days = parts
                .iter()
                .map(|part| part.age_days)
                .max_by_key(|age| age.abs())
                .expect("a sum has at least one part");
            let summed_from = parts.iter().map(|part| part.observation_id).collect();
            fields.insert(
                (subject, name),
                ResolvedField {
                    subject,
                    name: name.into(),
                    value,
                    observation_id: newest,
                    origin,
                    age_days,
                    summed_units,
                    summed_from,
                },
            );
        }
    }
}

fn sum_values(parts: &[&ResolvedField]) -> Option<Value> {
    match &parts.first()?.value {
        Value::Area(first) => {
            let unit = if parts
                .iter()
                .all(|part| matches!(&part.value, Value::Area(area) if area.unit == first.unit))
            {
                first.unit
            } else {
                AreaUnit::SquareMeters
            };
            let value = parts.iter().try_fold(0.0, |sum, part| {
                let Value::Area(area) = &part.value else {
                    return None;
                };
                let amount = if area.unit == unit {
                    area.value
                } else {
                    to_square_meters(area.value, area.unit)
                };
                Some(sum + amount)
            })?;
            value
                .is_finite()
                .then_some(Value::Area(Area { value, unit }))
        }
        Value::Integer(_) => parts
            .iter()
            .try_fold(0i64, |sum, part| {
                let Value::Integer(value) = part.value else {
                    return None;
                };
                sum.checked_add(value)
            })
            .map(Value::Integer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: u64) -> Id {
        Id::parse(&format!("00000000-0000-0000-0000-{number:012}")).unwrap()
    }

    fn partial(text: &str) -> PartialDate {
        PartialDate::parse(text).unwrap()
    }

    fn report(number: u64, date: &str, fields: &[(Subject, &str, Value)]) -> ObservationFacts {
        ObservationFacts {
            id: id(number),
            as_of: partial(date),
            method: Method::Listing,
            fields: fields
                .iter()
                .map(|(subject, name, value)| (*subject, (*name).into(), value.clone()))
                .collect(),
            features: vec![],
        }
    }

    fn area(value: f64, unit: AreaUnit) -> Value {
        Value::Area(Area { value, unit })
    }

    fn living(value: f64) -> (Subject, &'static str, Value) {
        (
            Subject::Structure(id(10)),
            "living_area",
            area(value, AreaUnit::SquareFeet),
        )
    }

    fn input(date: &str, observations: Vec<ObservationFacts>) -> ResolveInput {
        ResolveInput {
            target: Some(partial(date)),
            observations,
            ..ResolveInput::default()
        }
    }

    fn field<'a>(state: &'a ResolvedState, subject: Subject, name: &str) -> &'a ResolvedField {
        state
            .fields
            .iter()
            .find(|field| field.subject == subject && field.name == name)
            .unwrap()
    }

    #[test]
    fn linked_observation_wins_outright() {
        let mut input = input(
            "2025",
            vec![
                report(1, "2019", &[living(100.0)]),
                report(2, "2022", &[living(120.0)]),
            ],
        );
        input.linked_observation = Some(id(1));
        let state = resolve(&input);
        let result = field(&state, living(0.0).0, "living_area");
        assert_eq!(
            (
                result.value.clone(),
                result.origin,
                result.age_days,
                result.observation_id
            ),
            (living(100.0).2, Origin::Exact, 0, id(1))
        );
        assert_eq!(state.status, StateStatus::Exact);
    }

    #[test]
    fn most_recent_earlier_report_wins_regardless_of_method() {
        let mut first = report(1, "2010-05-01", &[living(1800.0)]);
        first.method = Method::Measurement;
        let state = resolve(&input(
            "2025-03-14",
            vec![first, report(2, "2020-03-14", &[living(2200.0)])],
        ));
        let result = field(&state, living(0.0).0, "living_area");
        assert_eq!(
            (
                result.value.clone(),
                result.origin,
                result.age_days,
                result.observation_id
            ),
            (living(2200.0).2, Origin::CarriedForward, 1826, id(2))
        );
        assert_eq!(state.status, StateStatus::Carried);
    }

    #[test]
    fn method_breaks_same_date_ties() {
        let mut measured = report(2, "2020-03-14", &[living(1842.0)]);
        measured.method = Method::Measurement;
        let state = resolve(&input(
            "2025-03-14",
            vec![report(1, "2020-03-14", &[living(1850.0)]), measured],
        ));
        assert_eq!(
            field(&state, living(0.0).0, "living_area").value,
            living(1842.0).2
        );
    }

    #[test]
    fn fields_resolve_independently() {
        let subject = living(0.0).0;
        let state = resolve(&input(
            "2025",
            vec![
                report(
                    1,
                    "2019",
                    &[
                        living(100.0),
                        (subject, "year_built", Value::Integer(1987)),
                        (
                            subject,
                            "architectural_style",
                            Value::List(vec!["colonial".into()]),
                        ),
                    ],
                ),
                report(
                    2,
                    "2022",
                    &[
                        living(120.0),
                        (subject, "architectural_style", Value::List(vec![])),
                    ],
                ),
            ],
        ));
        assert_eq!(field(&state, subject, "living_area").observation_id, id(2));
        assert_eq!(field(&state, subject, "year_built").observation_id, id(1));
        assert_eq!(
            field(&state, subject, "architectural_style").value,
            Value::List(vec![])
        );
    }

    #[test]
    fn same_day_unlinked_observation_counts_as_earlier() {
        let state = resolve(&input(
            "2025-03-14",
            vec![report(1, "2025-03-14", &[living(100.0)])],
        ));
        let result = field(&state, living(0.0).0, "living_area");
        assert_eq!(
            (result.origin, result.age_days),
            (Origin::CarriedForward, 0)
        );
    }

    #[test]
    fn partial_date_does_not_inherit_inside_its_interval() {
        let subject = living(0.0).0;
        let mut input = input(
            "2024-06",
            vec![
                report(1, "2023-01-10", &[living(100.0)]),
                report(
                    2,
                    "2024-06-28",
                    &[living(120.0), (subject, "year_built", Value::Integer(1987))],
                ),
            ],
        );
        let state = resolve(&input);
        assert_eq!(state.fields.len(), 1);
        assert_eq!(
            field(&state, subject, "living_area").origin,
            Origin::CarriedForward
        );
        input.allow_later = true;
        let state = resolve(&input);
        assert_eq!(field(&state, subject, "living_area").value, living(100.0).2);
        let year = field(&state, subject, "year_built");
        assert_eq!(
            (year.value.clone(), year.origin, year.age_days),
            (Value::Integer(1987), Origin::FromLater, 0)
        );
    }

    #[test]
    fn later_reports_only_fill_gaps_and_have_negative_age() {
        let mut input = input(
            "2025-03-14",
            vec![report(1, "2026-03-14", &[living(100.0)])],
        );
        let state = resolve(&input);
        assert!(state.fields.is_empty());
        assert_eq!(state.status, StateStatus::None);
        input.allow_later = true;
        let state = resolve(&input);
        let result = field(&state, living(0.0).0, "living_area");
        assert_eq!(
            (result.origin, result.age_days, state.status),
            (Origin::FromLater, -365, StateStatus::Later)
        );
    }

    #[test]
    fn nothing_carries_past_valid_to() {
        let first = living(0.0).0;
        let second = Subject::Structure(id(11));
        let mut input = input(
            "2025-01-01",
            vec![
                report(1, "2018", &[living(100.0)]),
                report(2, "2021", &[(second, "living_area", living(120.0).2)]),
                report(
                    3,
                    "2021-01-14",
                    &[(second, "year_built", Value::Integer(2021))],
                ),
            ],
        );
        input.lifecycles = vec![
            Lifecycle {
                subject: first,
                valid_from: None,
                valid_to: Some(jiff::civil::date(2020, 5, 1)),
            },
            Lifecycle {
                subject: second,
                valid_from: Some(jiff::civil::date(2021, 1, 15)),
                valid_to: None,
            },
        ];
        let state = resolve(&input);
        assert_eq!(state.fields.len(), 1);
        assert_eq!(field(&state, second, "living_area").observation_id, id(2));
    }

    #[test]
    fn structure_not_yet_built_is_excluded() {
        let mut input = input("2019-06-01", vec![report(1, "2022", &[living(100.0)])]);
        input.allow_later = true;
        input.lifecycles.push(Lifecycle {
            subject: living(0.0).0,
            valid_from: Some(jiff::civil::date(2021, 1, 1)),
            valid_to: None,
        });
        assert!(resolve(&input).fields.is_empty());
        input.target = Some(partial("2023"));
        assert_eq!(
            field(&resolve(&input), living(0.0).0, "living_area").value,
            living(100.0).2
        );
    }

    fn feature(code: &str, count: Option<i32>) -> FeatureFact {
        FeatureFact {
            code: code.into(),
            count,
            quantity: None,
            unit: None,
            year: None,
            detail: None,
        }
    }

    #[test]
    fn features_replace_by_whole_category() {
        let subject = living(0.0).0;
        let mut first = report(1, "2018", &[]);
        first.features = vec![
            (
                subject,
                "vehicle_storage".into(),
                feature("garage", Some(2)),
            ),
            (
                subject,
                "vehicle_storage".into(),
                feature("carport", Some(1)),
            ),
            (subject, "heating".into(), feature("forced_air", None)),
        ];
        let mut later = report(2, "2022", &[]);
        later.features.push((
            subject,
            "vehicle_storage".into(),
            feature("garage", Some(1)),
        ));
        let state = resolve(&input("2025", vec![first, later]));
        let garage = state
            .features
            .iter()
            .find(|category| category.category == "vehicle_storage")
            .unwrap();
        let heating = state
            .features
            .iter()
            .find(|category| category.category == "heating")
            .unwrap();
        assert_eq!(garage.rows, vec![feature("garage", Some(1))]);
        assert_eq!(garage.observation_id, id(2));
        assert_eq!(heating.observation_id, id(1));
        assert_eq!(state.status, StateStatus::None);
    }

    #[test]
    fn feature_none_empties_the_category() {
        let subject = living(0.0).0;
        let mut first = report(1, "2018", &[]);
        first.features.push((
            subject,
            "vehicle_storage".into(),
            feature("garage", Some(2)),
        ));
        let mut later = report(2, "2022", &[]);
        later
            .features
            .push((subject, "vehicle_storage".into(), feature("none", None)));
        let state = resolve(&input("2025", vec![first, later]));
        assert_eq!(state.features.len(), 1);
        assert!(state.features[0].rows.is_empty());
        assert_eq!(state.features[0].observation_id, id(2));
    }

    #[test]
    fn zero_is_a_reported_value() {
        let subject = living(0.0).0;
        let name = "below_grade_finished_area";
        let state = resolve(&input(
            "2025",
            vec![
                report(1, "2018", &[(subject, name, living(60.0).2)]),
                report(2, "2022", &[(subject, name, living(0.0).2)]),
            ],
        ));
        assert_eq!(field(&state, subject, name).value, living(0.0).2);
        assert_eq!(field(&state, subject, name).observation_id, id(2));
    }

    #[test]
    fn undated_target_uses_only_its_linked_observation() {
        let mut linked = report(1, "2018", &[living(120.0)]);
        linked
            .features
            .push((living(0.0).0, "heating".into(), feature("forced_air", None)));
        let mut input = ResolveInput {
            linked_observation: Some(id(1)),
            observations: vec![
                linked,
                report(
                    2,
                    "2022",
                    &[(Subject::Property, "name", Value::Text("Later".into()))],
                ),
            ],
            allow_later: true,
            ..ResolveInput::default()
        };
        let state = resolve(&input);
        assert_eq!(state.status, StateStatus::Undated);
        assert_eq!(state.fields.len(), 1);
        assert_eq!(state.features.len(), 1);
        assert_eq!(state.fields[0].origin, Origin::Exact);
        assert_eq!(state.features[0].origin, Origin::Exact);
        input.linked_observation = None;
        let state = resolve(&input);
        assert!(state.fields.is_empty() && state.features.is_empty());
        assert_eq!(state.status, StateStatus::Undated);
    }

    #[test]
    fn units_are_summed_only_when_all_are_present() {
        let structure = id(10);
        let subject = Subject::Structure(structure);
        let name = "rentable_area";
        let mut input = input(
            "2025-01-01",
            vec![
                report(
                    1,
                    "2018",
                    &[(subject, "number_of_units_total", Value::Integer(3))],
                ),
                report(
                    2,
                    "2022-01-01",
                    &[(Subject::Space(id(11)), name, living(100.0).2)],
                ),
                report(
                    3,
                    "2025-03-01",
                    &[(Subject::Space(id(12)), name, living(150.0).2)],
                ),
                report(
                    4,
                    "2024-01-01",
                    &[(Subject::Space(id(13)), name, living(250.0).2)],
                ),
            ],
        );
        input.allow_later = true;
        input.space_parents = vec![
            (id(13), structure),
            (id(11), structure),
            (id(12), structure),
        ];
        let state = resolve(&input);
        let sum = field(&state, subject, name);
        assert_eq!(sum.value, living(500.0).2);
        assert_eq!(sum.summed_units, 3);
        assert_eq!(sum.summed_from, vec![id(2), id(3), id(4)]);
        assert_eq!(sum.observation_id, id(3));
        assert_eq!(sum.origin, Origin::FromLater);
        assert_eq!(sum.age_days, 1096);

        input.observations.pop();
        let missing = |state: ResolvedState| {
            !state
                .fields
                .iter()
                .any(|field| field.subject == subject && field.name == name)
        };
        assert!(missing(resolve(&input)));
        input.observations[0]
            .fields
            .push((subject, name.into(), living(480.0).2));
        let state = resolve(&input);
        let reported = field(&state, subject, name);
        assert_eq!(reported.value, living(480.0).2);
        assert_eq!(reported.summed_units, 0);
        input.observations[0].fields.pop();
        input.space_parents.remove(0);
        input.observations[0].fields[0].2 = Value::Integer(10);
        assert!(missing(resolve(&input)));
        input.observations[0].fields.clear();
        assert!(missing(resolve(&input)));
    }

    #[test]
    fn unit_sums_convert_mixed_units() {
        let structure = id(10);
        let subject = Subject::Structure(structure);
        let name = "rentable_area";
        let mut input = input(
            "2025",
            vec![report(
                1,
                "2022",
                &[
                    (subject, "number_of_units_total", Value::Integer(2)),
                    (Subject::Space(id(11)), name, living(1000.0).2),
                    (Subject::Space(id(12)), name, living(1500.0).2),
                ],
            )],
        );
        input.space_parents = vec![(id(11), structure), (id(12), structure)];
        assert_eq!(
            field(&resolve(&input), subject, name).value,
            living(2500.0).2
        );
        input.observations[0].fields[2].2 = area(100.0, AreaUnit::SquareMeters);
        let state = resolve(&input);
        let Value::Area(result) = field(&state, subject, name).value else {
            panic!("expected an area")
        };
        assert_eq!(result.unit, AreaUnit::SquareMeters);
        assert!((result.value - 192.90304).abs() < 1e-9);
    }
}
