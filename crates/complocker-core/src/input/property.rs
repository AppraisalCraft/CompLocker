use super::{Attributes, default_false};
use crate::{
    address::AddressInput, date::PartialDate, id::Id, units::Area, vocabulary::LookupCode,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewDocument {
    /// File name of the source document, including its extension.
    #[schemars(example = serde_json::json!("peachtree-sale-2025.pdf"), extend("x-source-labels" = ["File name"]))]
    pub file_name: String,
    /// Media type of the document, such as application/pdf.
    #[serde(default)]
    #[schemars(example = serde_json::json!("application/pdf"), extend("x-source-labels" = ["Media type"]))]
    pub media_type: Option<String>,
    /// Hexadecimal SHA-256 digest of the original document bytes, when available.
    #[serde(default)]
    #[schemars(example = serde_json::json!("7190a393a5e53b7fa72239bb7d1dab5d388b3fa56f9e22d6bb56134e7cd6fcc5"), extend("x-source-labels" = ["Sha256"]))]
    pub sha256: Option<String>,
    /// Size of the original document in bytes, when available.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(263417), extend("x-source-labels" = ["Byte length"]))]
    pub byte_length: Option<i64>,
    /// Type of source that supplied the document, such as broker or public_record.
    #[schemars(example = serde_json::json!("broker"), extend("x-source-labels" = ["Source kind"]))]
    pub source_kind: String,
    /// Name of the publisher, office or party that supplied the document.
    #[schemars(example = serde_json::json!("Midtown Brokerage"), extend("x-source-labels" = ["Source name"]))]
    pub source_name: String,
    /// Date printed on the source document, at its reported precision.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-03"), extend("x-source-labels" = ["Document date"]))]
    pub document_date: Option<PartialDate>,
    /// Reuse a matching registration when a hash was unavailable.
    #[serde(default = "default_false")]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reuse"]))]
    pub reuse: bool,
    /// Create a separate registration when a hash was unavailable.
    #[serde(default = "default_false")]
    #[schemars(example = serde_json::json!(false), extend("x-source-labels" = ["Distinct"]))]
    pub distinct: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PropertyInput")]
pub struct PropertyInput<A = AddressInput> {
    /// Building, project or property name used to identify the real estate.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Peachtree Medical Plaza"), extend("x-source-labels" = ["Name"]))]
    pub name: Option<String>,
    /// Broad property use supplied as a finding label.
    #[serde(default)]
    #[schemars(example = serde_json::json!("commercial_sale"), extend("x-source-labels" = ["Use class"], "x-lookup" = "PropertyType"))]
    pub use_class: Option<LookupCode>,
    /// More specific property use supplied as a finding label.
    #[serde(default)]
    #[schemars(example = serde_json::json!("office"), extend("x-source-labels" = ["Use type"], "x-lookup" = "PropertySubType"))]
    pub use_type: Option<LookupCode>,
    /// Existing identifier of the project or larger property containing this property.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000001"), extend("x-source-labels" = ["Parent property id"]))]
    pub parent_property_id: Option<Id>,
    /// Latitude reported for the property in decimal degrees.
    #[serde(default)]
    #[schemars(range(min = -90, max = 90), example = serde_json::json!(33.7866), extend("x-source-labels" = ["Latitude"]))]
    pub latitude: Option<f64>,
    /// Longitude reported for the property in decimal degrees.
    #[serde(default)]
    #[schemars(range(min = -180, max = 180), example = serde_json::json!(-84.3832), extend("x-source-labels" = ["Longitude"]))]
    pub longitude: Option<f64>,
    /// Precision category stated by the provider of the coordinates.
    #[serde(default)]
    #[schemars(example = serde_json::json!("rooftop"), extend("x-source-labels" = ["Geocode accuracy"]))]
    pub geocode_accuracy: Option<String>,
    /// Street and locality details identifying the property.
    #[schemars(extend("x-source-labels" = ["Address"]))]
    pub address: Option<A>,
    /// Cadastral identity and reported characteristics of the associated parcel.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parcel"]))]
    pub parcel: Option<ParcelInput>,
    /// Identifiers issued for this property or its attached parcel.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Identifiers", "UniversalPropertyId"]))]
    pub identifiers: Vec<IdentifierInput>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParcelInput {
    /// Code of the authority that issued the parcel number.
    #[schemars(example = serde_json::json!("US-GA/13121"), extend("x-source-labels" = ["Jurisdiction code"]))]
    pub jurisdiction_code: String,
    /// Parcel number exactly as written by the issuing authority.
    #[schemars(example = serde_json::json!("17-0106-0001-042-7"), extend("x-source-labels" = ["Parcel number", "ParcelNumber"]))]
    pub parcel_number: String,
    /// Unit or condominium designation within the recorded parcel identifier.
    #[serde(default)]
    #[schemars(example = serde_json::json!("1400"), extend("x-source-labels" = ["Unit designator"]))]
    pub unit_designator: Option<String>,
    /// Legal description transcribed from the deed or assessor record.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Unit 1400, Peachtree Medical Plaza, Plat Book 44, Page 18"), extend("x-source-labels" = ["Legal description", "TaxLegalDescription"]))]
    pub legal_description: Option<String>,
    /// Land area stated for the parcel, in the original unit.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 48200, "unit": "square_feet"}), extend("x-source-labels" = ["Land area"]))]
    pub land_area: Option<Area>,
    /// Parcel boundary geometry as a GeoJSON object supplied by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"type": "Polygon", "coordinates": [[[-84.3836, 33.7863], [-84.3829, 33.7863], [-84.3829, 33.7869], [-84.3836, 33.7863]]]}), extend("x-source-labels" = ["Boundary geojson"]))]
    pub boundary_geojson: Option<serde_json::Value>,
    /// Date this parcel identifier stopped being used by the issuing authority.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-12-31"), extend("x-source-labels" = ["Retired date"], "x-day-precision" = true))]
    pub retired_date: Option<PartialDate>,
    /// Registered parcel attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"parcel.tax_lot": "42"}), extend("x-source-labels" = ["Additional details", "TaxLot", "TaxBlock"], "x-attributes-for" = "parcel"))]
    pub attributes: Attributes,
    /// Additional identifiers issued specifically for the parcel.
    #[serde(default)]
    #[schemars(
        example = serde_json::json!([{"scheme": "universal_parcel_id", "namespace": "fulton-county", "value": "US-GA-13121-17010600010427"}]),
        extend("x-source-labels" = ["Parcel Identifiers", "UniversalParcelId"])
    )]
    pub identifiers: Vec<IdentifierInput>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdentifierInput {
    /// Identifier scheme that specifies what the value identifies.
    #[schemars(example = serde_json::json!("vendor_id"), extend("x-source-labels" = ["Scheme"]))]
    pub scheme: String,
    /// Issuing authority, service or vendor that assigned the value.
    #[serde(default)]
    #[schemars(example = serde_json::json!("fulton-county"), extend("x-source-labels" = ["Namespace"]))]
    pub namespace: Option<String>,
    /// Identifier value exactly as it appears in the source system.
    #[schemars(example = serde_json::json!("PMP-1400"), extend("x-source-labels" = ["Value"]))]
    pub value: String,
}
