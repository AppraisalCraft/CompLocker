use std::{cmp::Ordering, collections::HashSet};

use crate::id::Id;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    Identifier,
    Parcel,
    Address,
    AddressStreetOnly,
    Name,
    Nearby,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub property_id: Id,
    pub reason: MatchReason,
    pub distance_meters: Option<f64>,
}

pub const NEARBY_RADIUS_METERS: f64 = 50.0;

pub const EARTH_RADIUS_METERS: f64 = 6_371_008.8;

pub fn haversine_meters(
    from_latitude: f64,
    from_longitude: f64,
    to_latitude: f64,
    to_longitude: f64,
) -> f64 {
    let latitude_delta = (to_latitude - from_latitude).to_radians();
    let longitude_delta = (to_longitude - from_longitude).to_radians();
    let haversine = (latitude_delta / 2.0).sin().powi(2)
        + from_latitude.to_radians().cos()
            * to_latitude.to_radians().cos()
            * (longitude_delta / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_METERS * haversine.clamp(0.0, 1.0).sqrt().asin()
}

pub fn rank(mut hits: Vec<Hit>) -> Vec<(Id, MatchReason, Confidence, Option<f64>)> {
    // Reason order follows confidence, from strongest to weakest.
    hits.sort_unstable_by(|left, right| {
        left.reason
            .cmp(&right.reason)
            .then_with(|| match (left.distance_meters, right.distance_meters) {
                (Some(left), Some(right)) => left.total_cmp(&right),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then_with(|| left.property_id.cmp(&right.property_id))
    });

    let mut properties = HashSet::new();
    hits.into_iter()
        .filter(|hit| properties.insert(hit.property_id))
        .map(|hit| {
            let confidence = match hit.reason {
                MatchReason::Identifier | MatchReason::Parcel => Confidence::High,
                MatchReason::Address => Confidence::Medium,
                MatchReason::AddressStreetOnly | MatchReason::Name | MatchReason::Nearby => {
                    Confidence::Low
                }
            };
            (hit.property_id, hit.reason, confidence, hit.distance_meters)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_keeps_strongest_reason_per_property_and_orders() {
        use Confidence::*;
        use MatchReason::*;

        let property =
            |number| Id::parse(&format!("018f7462-33cf-7c00-8000-{number:012}")).unwrap();
        let hit = |number, reason, distance_meters| Hit {
            property_id: property(number),
            reason,
            distance_meters,
        };
        assert_eq!(
            rank(vec![
                hit(1, Nearby, Some(12.0)),
                hit(1, Address, None),
                hit(2, Parcel, None),
                hit(3, Nearby, Some(40.0)),
                hit(4, Name, None),
                hit(5, AddressStreetOnly, None),
                hit(6, Nearby, Some(8.0)),
            ]),
            vec![
                (property(2), Parcel, High, None),
                (property(1), Address, Medium, None),
                (property(5), AddressStreetOnly, Low, None),
                (property(4), Name, Low, None),
                (property(6), Nearby, Low, Some(8.0)),
                (property(3), Nearby, Low, Some(40.0)),
            ]
        );
    }

    #[test]
    fn haversine_matches_known_distance() {
        let distance = haversine_meters(33.7866, -84.3832, 33.7870, -84.3832);
        assert!((distance - 44.5).abs() < 0.5, "{distance}");
    }
}
