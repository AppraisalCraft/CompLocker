use crate::{
    Store, StoreError, Transaction,
    identity::{live, uppercase_alphanumeric},
    normalize_parcel_number,
    rows::AddressRow,
    schema::*,
};
use complocker_core::{
    address::{
        AddressKeys, AreaAgreement, MATCH_SCHEME, address_keys, area_agreement, name_normalized,
    },
    id::Id,
    input::{AddressInput, IdentifierInput, ParcelInput},
    matching::{Confidence, Hit, MatchReason, NEARBY_RADIUS_METERS, haversine_meters, rank},
};
use diesel::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PropertyQuery {
    pub address: Option<AddressInput>,
    pub parcel: Option<ParcelInput>,
    pub identifier: Option<IdentifierInput>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Candidate {
    pub property_id: Id,
    pub reason: MatchReason,
    pub confidence: Confidence,
    pub distance_meters: Option<f64>,
    pub name: Option<String>,
    pub address: Option<String>,
    pub parcel_ids: Vec<Id>,
    pub summary: String,
}

impl Store {
    pub fn find_property(&mut self, query: &PropertyQuery) -> Result<Vec<Candidate>, StoreError> {
        self.connection.transaction(|connection| {
            Finder {
                connection,
                locker_id: self.locker_id,
            }
            .find(query, &[])
        })
    }
}

impl Transaction<'_> {
    /// Check all proposed identifiers in the same snapshot as a property write.
    pub fn find_property(
        &mut self,
        query: &PropertyQuery,
        identifiers: &[IdentifierInput],
    ) -> Result<Vec<Candidate>, StoreError> {
        Finder {
            connection: self.connection,
            locker_id: self.locker_id,
        }
        .find(query, identifiers)
    }
}

pub(crate) fn primary_address(
    connection: &mut SqliteConnection,
    locker_id: Id,
    property: &str,
) -> Result<Option<String>, StoreError> {
    Finder {
        connection,
        locker_id,
    }
    .address(property)
}

struct Finder<'connection> {
    connection: &'connection mut SqliteConnection,
    locker_id: Id,
}

impl Finder<'_> {
    fn find(
        &mut self,
        query: &PropertyQuery,
        identifiers: &[IdentifierInput],
    ) -> Result<Vec<Candidate>, StoreError> {
        let mut hits = Vec::new();
        for input in query
            .identifier
            .iter()
            .chain(identifiers)
            .chain(query.parcel.iter().flat_map(|parcel| &parcel.identifiers))
        {
            let subjects = live!(self, identifier)
                .filter(identifier::scheme.eq(&input.scheme))
                .filter(identifier::namespace.eq(input.namespace.as_deref().unwrap_or_default()))
                .filter(identifier::value_normalized.eq(uppercase_alphanumeric(&input.value)))
                .select((identifier::subject_kind, identifier::subject_id))
                .load::<(String, String)>(self.connection)?;
            for (kind, id) in subjects {
                match kind.as_str() {
                    "property" => self.hit(&mut hits, id, MatchReason::Identifier, None)?,
                    "parcel" if input.scheme == "universal_parcel_id" => {
                        self.parcel_hits(&mut hits, &id)?
                    }
                    _ => {}
                }
            }
        }
        if let Some(input) = &query.parcel {
            let parcels = live!(self, parcel)
                .filter(parcel::jurisdiction_code.eq(&input.jurisdiction_code))
                .filter(
                    parcel::parcel_number_normalized
                        .eq(normalize_parcel_number(&input.parcel_number)),
                )
                .select(parcel::id)
                .load::<String>(self.connection)?;
            for id in parcels {
                self.parcel_hits(&mut hits, &id)?;
            }
        }
        if let Some(input) = &query.address
            && let Some(keys) = address_keys(input)
        {
            let rows = live!(self, address)
                .inner_join(property_address::table)
                .filter(property_address::locker_id.eq(self.locker_id.to_string()))
                .filter(property_address::deleted_at.is_null())
                .filter(address::match_scheme.eq(MATCH_SCHEME))
                .filter(address::country.eq(&input.country))
                .filter(address::street_key.eq(&keys.street_key))
                .select((
                    property_address::property_id,
                    address::postal_key,
                    address::locality_key,
                ))
                .load::<(String, Option<String>, Option<String>)>(self.connection)?;
            for (id, postal_key, locality_key) in rows {
                let stored = AddressKeys {
                    street_key: keys.street_key.clone(),
                    postal_key,
                    locality_key,
                };
                let reason = match area_agreement(&keys, &stored) {
                    AreaAgreement::Agree => MatchReason::Address,
                    AreaAgreement::Unknown => MatchReason::AddressStreetOnly,
                    AreaAgreement::Conflict => continue,
                };
                self.hit(&mut hits, id, reason, None)?;
            }
        }
        if let Some(name) = query.name.as_deref().and_then(name_normalized) {
            let properties = live!(self, property)
                .filter(property::name_normalized.eq(name))
                .select(property::id)
                .load::<String>(self.connection)?;
            for id in properties {
                self.hit(&mut hits, id, MatchReason::Name, None)?;
            }
        }
        for (latitude, longitude) in query.latitude.zip(query.longitude).into_iter().chain(
            query
                .address
                .iter()
                .filter_map(|address| address.latitude.zip(address.longitude)),
        ) {
            if (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude) {
                self.nearby_hits(&mut hits, latitude, longitude)?;
            }
        }
        rank(hits)
            .into_iter()
            .map(|(property_id, reason, confidence, distance_meters)| {
                let id = property_id.to_string();
                let name = live!(self, property)
                    .filter(property::id.eq(&id))
                    .select(property::name)
                    .first(self.connection)?;
                let parcel_ids = live!(self, property_parcel)
                    .inner_join(parcel::table)
                    .filter(parcel::locker_id.eq(self.locker_id.to_string()))
                    .filter(parcel::deleted_at.is_null())
                    .filter(property_parcel::property_id.eq(&id))
                    .select(parcel::id)
                    .distinct()
                    .order(parcel::id)
                    .load::<String>(self.connection)?
                    .iter()
                    .map(|value| Id::parse(value))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Candidate {
                    property_id,
                    reason,
                    confidence,
                    distance_meters,
                    name,
                    address: self.address(&id)?,
                    parcel_ids,
                    summary: self.summary(&id)?,
                })
            })
            .collect()
    }

    fn parcel_hits(&mut self, hits: &mut Vec<Hit>, parcel_id: &str) -> Result<(), StoreError> {
        let properties = live!(self, property_parcel)
            .inner_join(parcel::table)
            .filter(parcel::locker_id.eq(self.locker_id.to_string()))
            .filter(parcel::deleted_at.is_null())
            .filter(property_parcel::parcel_id.eq(parcel_id))
            .select(property_parcel::property_id)
            .load::<String>(self.connection)?;
        for id in properties {
            self.hit(hits, id, MatchReason::Parcel, None)?;
        }
        Ok(())
    }

    fn nearby_hits(
        &mut self,
        hits: &mut Vec<Hit>,
        latitude: f64,
        longitude: f64,
    ) -> Result<(), StoreError> {
        const LATITUDE_MARGIN: f64 = 0.0006;
        // A search crossing a pole can reach every longitude.
        let margin = if latitude.abs() + LATITUDE_MARGIN >= 90.0 {
            180.0
        } else {
            LATITUDE_MARGIN / latitude.to_radians().cos()
        };
        let west = longitude - margin;
        let east = longitude + margin;
        // Include wrapped longitude intervals when the search crosses the date line.
        let properties = live!(self, property)
            .filter(
                property::latitude.between(latitude - LATITUDE_MARGIN, latitude + LATITUDE_MARGIN),
            )
            .filter(
                property::longitude
                    .between(west, east)
                    .or(property::longitude.ge(west + 360.0))
                    .or(property::longitude.le(east - 360.0)),
            )
            .select((
                property::id,
                property::latitude.assume_not_null(),
                property::longitude.assume_not_null(),
            ))
            .load::<(String, f64, f64)>(self.connection)?;
        for (id, other_latitude, other_longitude) in properties {
            let distance = haversine_meters(latitude, longitude, other_latitude, other_longitude);
            if distance <= NEARBY_RADIUS_METERS {
                self.hit(hits, id, MatchReason::Nearby, Some(distance))?;
            }
        }
        Ok(())
    }

    fn hit(
        &mut self,
        hits: &mut Vec<Hit>,
        mut id: String,
        reason: MatchReason,
        distance_meters: Option<f64>,
    ) -> Result<(), StoreError> {
        // Only emit a live, terminal property. Ignore broken links, cycles and longer chains.
        for _ in 0..=8 {
            match live!(self, property)
                .filter(property::id.eq(&id))
                .select(property::merged_into_id)
                .first::<Option<String>>(self.connection)
                .optional()?
            {
                None => break,
                Some(Some(next)) => id = next,
                Some(None) => {
                    hits.push(Hit {
                        property_id: Id::parse(&id)?,
                        reason,
                        distance_meters,
                    });
                    break;
                }
            }
        }
        Ok(())
    }

    fn address(&mut self, id: &str) -> Result<Option<String>, StoreError> {
        let row = live!(self, property_address)
            .inner_join(address::table)
            .filter(address::locker_id.eq(self.locker_id.to_string()))
            .filter(address::deleted_at.is_null())
            .filter(property_address::property_id.eq(id))
            .order((property_address::is_primary.desc(), property_address::id))
            .select(AddressRow::as_select())
            .first(self.connection)
            .optional()?;
        Ok(row.and_then(|row| {
            row.unparsed_address.or_else(|| {
                let line = [
                    row.street_number,
                    row.street_direction_prefix,
                    row.street_name,
                    row.street_suffix,
                    row.street_direction_suffix,
                    row.unit_type,
                    row.unit_number,
                    row.city,
                    row.region,
                    row.postal_code,
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
                (!line.is_empty()).then_some(line)
            })
        }))
    }

    fn summary(&mut self, id: &str) -> Result<String, StoreError> {
        let mut parts = Vec::new();
        macro_rules! count {
            ($table:ident,$label:literal) => {{
                let total = live!(self, $table)
                    .filter($table::property_id.eq(id))
                    .count()
                    .get_result::<i64>(self.connection)?;
                if total > 0 {
                    parts.push(format!(
                        "{} {}{}",
                        total,
                        $label,
                        if total == 1 { "" } else { "s" }
                    ));
                }
            }};
        }
        count!(sale, "sale");
        count!(lease, "lease");
        count!(observation, "observation");
        count!(listing, "listing");
        count!(transfer, "transfer");
        count!(assessment, "assessment");
        count!(operating_statement, "operating statement");
        count!(rent_observation, "rent observation");
        Ok(parts.join(", "))
    }
}
