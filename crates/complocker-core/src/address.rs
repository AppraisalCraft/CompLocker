use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::input::Attributes;

/// Address and location details reported by a source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddressInput {
    /// Two-letter country code for the reported address.
    #[serde(default = "default_country")]
    #[schemars(example = &"US", extend("x-source-labels" = ["Country", "Country Code"]))]
    pub country: String,
    /// Full address exactly as supplied by the source.
    #[serde(default)]
    #[schemars(example = "1200 Peachtree Street NE, Atlanta, GA 30309", extend("x-source-labels" = ["Address", "Property Address"]))]
    pub unparsed_address: Option<String>,
    /// Number or alphanumeric designation at the start of the street address.
    #[serde(default)]
    #[schemars(example = &"1200", extend("x-source-labels" = ["Street Number"]))]
    pub street_number: Option<String>,
    /// Directional prefix placed before the street name.
    #[serde(default)]
    #[schemars(example = &"N", extend("x-source-labels" = ["Street Direction Prefix"]))]
    pub street_dir_prefix: Option<String>,
    /// Name of the street without its number, directions or suffix.
    #[serde(default)]
    #[schemars(example = &"Peachtree", extend("x-source-labels" = ["Street Name"]))]
    pub street_name: Option<String>,
    /// Street type or suffix as supplied by the source.
    #[serde(default)]
    #[schemars(example = &"Street", extend("x-source-labels" = ["Street Suffix", "Street Type"]))]
    pub street_suffix: Option<String>,
    /// Directional suffix placed after the street name and type.
    #[serde(default)]
    #[schemars(example = &"NE", extend("x-source-labels" = ["Street Direction Suffix"]))]
    pub street_dir_suffix: Option<String>,
    /// Identifier of the apartment, suite or other unit.
    #[serde(default)]
    #[schemars(example = &"1400", extend("x-source-labels" = ["Unit Number", "Suite Number"]))]
    pub unit_number: Option<String>,
    /// Type of the secondary unit, such as a suite or apartment.
    #[serde(default)]
    #[schemars(example = &"Suite", extend("x-source-labels" = ["Unit Type"]))]
    pub unit_type: Option<String>,
    /// City or town as supplied by the source.
    #[serde(default)]
    #[schemars(example = &"Atlanta", extend("x-source-labels" = ["City", "Municipality"]))]
    pub city: Option<String>,
    /// District or locality within a municipality.
    #[serde(default)]
    #[schemars(example = &"Midtown", extend("x-source-labels" = ["Sublocality", "District"]))]
    pub sublocality: Option<String>,
    /// State, province or other region as written on the address.
    #[serde(default)]
    #[schemars(example = &"GA", extend("x-source-labels" = ["State", "Province", "Region"]))]
    pub region: Option<String>,
    /// Name of a local administrative area, such as a county.
    #[serde(default)]
    #[schemars(example = "Fulton County", extend("x-source-labels" = ["County", "Administrative Area"]))]
    pub administrative_area: Option<String>,
    /// Code identifying the administrative area in the source.
    #[serde(default)]
    #[schemars(example = &"13121", extend("x-source-labels" = ["County Code", "Administrative Area Code"]))]
    pub administrative_area_code: Option<String>,
    /// Postal code or ZIP code supplied by the source.
    #[serde(default)]
    #[schemars(example = "30309-1234", extend("x-source-labels" = ["ZIP Code", "Postal Code"]))]
    pub postal_code: Option<String>,
    /// Latitude of the address in decimal degrees.
    #[serde(default)]
    #[schemars(range(min = -90, max = 90), example = 33.7866, extend("x-source-labels" = ["Latitude"]))]
    pub latitude: Option<f64>,
    /// Longitude of the address in decimal degrees.
    #[serde(default)]
    #[schemars(range(min = -180, max = 180), example = -84.3832, extend("x-source-labels" = ["Longitude"]))]
    pub longitude: Option<f64>,
    /// Precision reported by the provider for the address coordinates.
    #[serde(default)]
    #[schemars(example = &"rooftop", extend("x-source-labels" = ["Geocode Accuracy"]))]
    pub geocode_accuracy: Option<String>,
    /// Registered address attributes and their reported values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"address.postal_city": "Atlanta"}), extend("x-source-labels" = ["Postal City", "Township"], "x-attributes-for" = "address"))]
    pub attributes: Attributes,
}

fn default_country() -> String {
    "US".into()
}

impl Default for AddressInput {
    fn default() -> Self {
        Self {
            country: default_country(),
            unparsed_address: None,
            street_number: None,
            street_dir_prefix: None,
            street_name: None,
            street_suffix: None,
            street_dir_suffix: None,
            unit_number: None,
            unit_type: None,
            city: None,
            sublocality: None,
            region: None,
            administrative_area: None,
            administrative_area_code: None,
            postal_code: None,
            latitude: None,
            longitude: None,
            geocode_accuracy: None,
            attributes: Attributes::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressKeys {
    pub street_key: String,
    pub postal_key: Option<String>,
    pub locality_key: Option<String>,
}

pub const MATCH_SCHEME: &str = "simple-v2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaAgreement {
    Agree,
    Unknown,
    Conflict,
}

pub fn address_keys(address: &AddressInput) -> Option<AddressKeys> {
    let (street, parsed_unit, locality_tail) = match (&address.street_number, &address.street_name)
    {
        (None, None) => parse_unparsed_address(address.unparsed_address.as_deref()?),
        (Some(number), Some(name)) => {
            let number = normalized_words(number, false);
            let name = normalized_words(name, false);
            if !starts_with_street_number(&number) || name.is_empty() {
                return None;
            }
            let street = [
                Some(number.as_str()),
                address.street_dir_prefix.as_deref(),
                Some(name.as_str()),
                address.street_suffix.as_deref(),
                address.street_dir_suffix.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            (normalized_words(&street, true), None, String::new())
        }
        _ => return None,
    };
    // Check the number after LOT but retain the designation in the match key.
    let numbered_street = street.strip_prefix("LOT ").unwrap_or(&street);
    if !starts_with_street_number(numbered_street) || !numbered_street.contains(' ') {
        return None;
    }

    let street = street
        .split_whitespace()
        .map(fold_street_word)
        .collect::<Vec<_>>()
        .join(" ");
    let unit = address
        .unit_number
        .as_deref()
        .or(parsed_unit.as_deref())
        .map(|unit| normalized_words(unit, false))
        .unwrap_or_default();

    let is_us = address.country.eq_ignore_ascii_case("US");
    let tail_postal = is_us.then(|| us_postal_code(&locality_tail)).flatten();
    let postal_key = if is_us {
        address
            .postal_code
            .as_deref()
            .and_then(us_postal_code)
            .or_else(|| tail_postal.clone())
            .map(|(postal, _)| postal.to_owned())
    } else {
        address.postal_code.as_deref().and_then(|postal| {
            nonempty(
                postal
                    .chars()
                    .filter(|character| !character.is_whitespace())
                    .flat_map(char::to_uppercase)
                    .collect(),
            )
        })
    };
    let locality = match (&address.city, &address.region) {
        (None, None) if !is_us => {
            let locality = normalized_words(&locality_tail, false);
            match &postal_key {
                Some(postal) => locality_without_international_postal(locality, postal),
                None => locality,
            }
        }
        (None, None) => match tail_postal {
            Some((_, range)) => format!(
                "{} {}",
                &locality_tail[..range.start],
                &locality_tail[range.end..]
            ),
            None => locality_tail,
        },
        (city, region) => format!(
            "{} {}",
            city.as_deref().unwrap_or_default(),
            region.as_deref().unwrap_or_default()
        ),
    };

    Some(AddressKeys {
        street_key: format!("{street}|{unit}"),
        postal_key,
        locality_key: nonempty(normalized_words(&locality, false)),
    })
}

fn starts_with_street_number(street: &str) -> bool {
    street
        .split_whitespace()
        .next()
        .is_some_and(|number| number.chars().any(char::is_numeric))
}

fn locality_without_international_postal(locality: String, postal: &str) -> String {
    let postal: String = postal
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    let starts = locality
        .match_indices(' ')
        .map(|(index, _)| index + 1)
        .rev()
        .chain(std::iter::once(0));
    for start in starts {
        let mut unmatched = postal.as_str();
        let mut end = start;
        for word in locality[start..].split_whitespace() {
            let Some(rest) = unmatched.strip_prefix(word) else {
                break;
            };
            end += word.len();
            if rest.is_empty() {
                return format!(
                    "{} {}",
                    locality[..start].trim_end(),
                    locality[end..].trim_start()
                );
            }
            unmatched = rest;
            end += 1;
        }
    }
    locality
}

fn parse_unparsed_address(text: &str) -> (String, Option<String>, String) {
    let mut segments = text.split(',');
    let street = normalized_words(segments.next().unwrap_or_default(), true);
    let mut tokens = street.split_whitespace();
    let unit_marker = tokens
        .by_ref()
        .enumerate()
        .find_map(|(index, token)| (index > 0 && is_unit_marker(token)).then_some(index));
    let (street, mut unit) = match unit_marker.zip(unit_value(tokens)) {
        Some((index, value)) => (
            street
                .split_whitespace()
                .take(index)
                .collect::<Vec<_>>()
                .join(" "),
            Some(value),
        ),
        None => (street, None),
    };
    let mut locality = Vec::new();
    for segment in segments {
        let normalized = normalized_words(segment, true);
        let mut tokens = normalized.split_whitespace();
        if tokens.next().is_some_and(is_unit_marker) {
            unit = unit.or_else(|| unit_value(tokens));
        } else {
            locality.push(segment);
        }
    }
    (street, unit, locality.join(" "))
}

fn unit_value<'a>(tokens: impl Iterator<Item = &'a str>) -> Option<String> {
    nonempty(
        tokens
            .skip_while(|token| is_unit_marker(token))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn is_unit_marker(word: &str) -> bool {
    matches!(word, "APT" | "UNIT" | "STE" | "SUITE" | "#")
}

fn normalized_words(text: &str, keep_unit_marker: bool) -> String {
    let mut words = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_alphanumeric() {
            words.extend(character.to_uppercase());
        } else if character == '#' && keep_unit_marker {
            words.push_str(" # ");
        } else {
            words.push(' ');
        }
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn us_postal_code(text: &str) -> Option<(&str, std::ops::Range<usize>)> {
    let bytes = text.as_bytes();
    bytes
        .windows(5)
        .enumerate()
        .rfind(|(start, digits)| {
            digits.iter().all(u8::is_ascii_digit)
                && (*start == 0 || !bytes[start - 1].is_ascii_digit())
                && !bytes.get(start + 5).is_some_and(u8::is_ascii_digit)
        })
        .map(|(start, _)| {
            let base_end = start + 5;
            let end = match bytes.get(base_end..base_end + 5) {
                Some([b'-', suffix @ ..])
                    if suffix.iter().all(u8::is_ascii_digit)
                        && !bytes.get(base_end + 5).is_some_and(u8::is_ascii_digit) =>
                {
                    base_end + 5
                }
                _ => base_end,
            };
            (&text[start..base_end], start..end)
        })
}

fn fold_street_word(word: &str) -> &str {
    match word {
        "STREET" => "ST",
        "AVENUE" => "AVE",
        "ROAD" => "RD",
        "DRIVE" => "DR",
        "BOULEVARD" => "BLVD",
        "LANE" => "LN",
        "COURT" => "CT",
        "PLACE" => "PL",
        "HIGHWAY" => "HWY",
        "PARKWAY" => "PKWY",
        "CIRCLE" => "CIR",
        "TERRACE" => "TER",
        "NORTH" => "N",
        "SOUTH" => "S",
        "EAST" => "E",
        "WEST" => "W",
        "NORTHEAST" => "NE",
        "NORTHWEST" => "NW",
        "SOUTHEAST" => "SE",
        "SOUTHWEST" => "SW",
        _ => word,
    }
}

pub fn area_agreement(first: &AddressKeys, second: &AddressKeys) -> AreaAgreement {
    match first
        .postal_key
        .as_ref()
        .zip(second.postal_key.as_ref())
        .or_else(|| {
            first
                .locality_key
                .as_ref()
                .zip(second.locality_key.as_ref())
        }) {
        Some((left, right)) if left == right => AreaAgreement::Agree,
        Some(_) => AreaAgreement::Conflict,
        None => AreaAgreement::Unknown,
    }
}

pub fn name_normalized(name: &str) -> Option<String> {
    let normalized: String = name
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect();
    (normalized.chars().count() >= 4).then_some(normalized)
}

fn nonempty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_of(text: &str) -> AddressKeys {
        address_keys(&AddressInput {
            unparsed_address: Some(text.into()),
            ..Default::default()
        })
        .unwrap()
    }

    #[test]
    fn numbered_lot_is_distinct_from_a_civic_address() {
        let lot = keys_of("Lot 17 Fennimore Road");
        assert_eq!(lot.street_key, "LOT 17 FENNIMORE RD|");
        assert_ne!(lot, keys_of("17 Fennimore Rd"));
        for text in ["Lot 17", "Lot Fennimore Rd"] {
            assert!(
                address_keys(&AddressInput {
                    unparsed_address: Some(text.into()),
                    ..Default::default()
                })
                .is_none()
            );
        }
    }

    #[test]
    fn address_variants_share_keys() {
        let first = keys_of("1200 Peachtree Street NE, Suite 1400, Atlanta, GA 30309");
        let second = keys_of("1200 PEACHTREE ST NE #1400, Atlanta GA 30309-1234");
        assert_eq!(first.street_key, "1200 PEACHTREE ST NE|1400");
        assert_eq!(first, second);
        assert_eq!(first.postal_key.as_deref(), Some("30309"));
        assert_eq!(first.locality_key.as_deref(), Some("ATLANTA GA"));
        assert_eq!(
            keys_of("1200 Peachtree St Northeast, Atlanta, GA 30309").street_key,
            "1200 PEACHTREE ST NE|"
        );
    }

    #[test]
    fn five_digit_street_number_is_not_a_postal_code() {
        let short_number = keys_of("12345 Main St, Atlanta, GA");
        assert_eq!(short_number.street_key, "12345 MAIN ST|");
        assert_eq!(short_number.postal_key, None);
    }

    #[test]
    fn street_matches_when_one_side_lacks_postal() {
        assert_eq!(
            area_agreement(
                &keys_of("75 14th St NW, Atlanta, GA 30309"),
                &keys_of("75 14th Street NW, Atlanta, GA")
            ),
            AreaAgreement::Agree
        );
    }

    #[test]
    fn area_parts_can_be_unknown_or_conflict() {
        let full = keys_of("75 14th St NW, Atlanta, GA 30309");
        assert_eq!(
            area_agreement(&keys_of("75 14th St NW"), &full),
            AreaAgreement::Unknown
        );
        assert_eq!(
            area_agreement(&full, &keys_of("75 14th St NW, Atlanta, GA 30318")),
            AreaAgreement::Conflict
        );
        assert_eq!(
            area_agreement(&full, &keys_of("75 14th St NW, Macon, GA")),
            AreaAgreement::Conflict
        );
    }

    #[test]
    fn unit_markers_share_keys_and_require_a_value() {
        let expected = "123 MAIN ST|4";
        for text in [
            "123 Main St Apt #4",
            "123 Main St #4",
            "123 Main St, Apt #4",
        ] {
            assert_eq!(keys_of(text).street_key, expected);
        }
        let explicit = AddressInput {
            street_number: Some("123".into()),
            street_name: Some("Main".into()),
            street_suffix: Some("St".into()),
            unit_number: Some("4".into()),
            ..Default::default()
        };
        assert_eq!(address_keys(&explicit).unwrap().street_key, expected);
        assert_eq!(keys_of("123 Main Apt").street_key, "123 MAIN APT|");
    }

    #[test]
    fn structured_address_requires_a_street_number() {
        let address = AddressInput {
            street_number: Some(" ".into()),
            street_name: Some("14th".into()),
            street_suffix: Some("St".into()),
            ..Default::default()
        };
        assert_eq!(address_keys(&address), None);
    }

    #[test]
    fn removes_supplied_international_postal_code_from_locality() {
        let mut address = AddressInput {
            country: "CA".into(),
            unparsed_address: Some("123 Main St, Toronto ON M5V 3A8".into()),
            postal_code: Some("M5V 3A8".into()),
            ..Default::default()
        };
        let keys = address_keys(&address).unwrap();
        assert_eq!(keys.postal_key.as_deref(), Some("M5V3A8"));
        assert_eq!(keys.locality_key.as_deref(), Some("TORONTO ON"));

        address.postal_code = None;
        assert_eq!(address_keys(&address).unwrap().postal_key, None);
    }

    #[test]
    fn insufficient_address_has_no_keys() {
        for text in ["Peachtree St, Atlanta, GA", "Midtown Tower"] {
            assert!(
                address_keys(&AddressInput {
                    unparsed_address: Some(text.into()),
                    ..Default::default()
                })
                .is_none()
            );
        }
    }
}
