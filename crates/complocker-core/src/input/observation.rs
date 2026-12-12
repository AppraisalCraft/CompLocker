use super::FeeAmount;
use super::{Attributes, SourceReference, default_ordinal, default_suite};
use crate::{
    date::PartialDate,
    id::Id,
    money::Currency,
    units::{Area, Length},
    vocabulary::{LookupCode, Method},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ObservationFacts {
    /// Date the facts describe, which can be less precise than a day.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-03"), extend("x-source-labels" = ["As of date"]))]
    pub as_of_date: Option<PartialDate>,
    /// How the facts were obtained, such as inspection or document review.
    #[schemars(example = serde_json::json!("document"), extend("x-source-labels" = ["Method"]))]
    pub method: Method,
    /// Classification system that supplied the property use labels.
    #[serde(default)]
    #[schemars(example = serde_json::json!("county_assessor"), extend("x-source-labels" = ["Use system"]))]
    pub use_system: Option<String>,
    /// Broad category of observed property use.
    #[serde(default)]
    #[schemars(example = serde_json::json!("residential"), extend("x-source-labels" = ["Use class", "PropertyType"], "x-lookup" = "PropertyType"))]
    pub use_class: Option<LookupCode>,
    /// Specific category of observed property use.
    #[serde(default)]
    #[schemars(example = serde_json::json!("condominium"), extend("x-source-labels" = ["Use type", "PropertySubType"], "x-lookup" = "PropertySubType"))]
    pub use_type: Option<LookupCode>,
    /// Finer property-use classification supplied by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("stacked_flat"), extend("x-source-labels" = ["Use subtype"]))]
    pub use_subtype: Option<String>,
    /// Property rights described by the source for this observation.
    #[serde(default)]
    #[schemars(example = serde_json::json!("fee_simple"), extend("x-source-labels" = ["Rights"]))]
    pub rights: Option<String>,
    /// Whether an owner, a tenant or no one occupies the property.
    #[serde(default)]
    #[schemars(example = serde_json::json!("tenant"), extend("x-source-labels" = ["Occupant type", "OccupantType"], "x-lookup" = "OccupantType"))]
    pub occupant_type: Option<LookupCode>,
    /// Reported share of occupied property area or units in percentage points.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100), example = serde_json::json!(96.0), extend("x-source-labels" = ["Occupancy percent"]))]
    pub occupancy_percent: Option<f64>,
    /// Total count of units at the property as reported.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(24), extend("x-source-labels" = ["Number of units total", "NumberOfUnitsTotal"]))]
    pub number_of_units_total: Option<i32>,
    /// What the source counted as a unit, such as a unit, bed or pad.
    #[serde(default)]
    #[schemars(example = serde_json::json!("unit"), extend("x-source-labels" = ["Unit basis"]))]
    pub unit_basis: Option<String>,
    /// Number of buildings at the property as reported.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Number of buildings", "NumberOfBuildings"]))]
    pub number_of_buildings: Option<i32>,
    /// Name of the condominium, development or project observed.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Peachtree Court"), extend("x-source-labels" = ["Project name"]))]
    pub project_name: Option<String>,
    /// Subdivision name stated for the property.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Midtown Garden"), extend("x-source-labels" = ["Subdivision name", "SubdivisionName"]))]
    pub subdivision_name: Option<String>,
    /// Form of common ownership reported for the property.
    #[serde(default)]
    #[schemars(example = serde_json::json!("condominium"), extend("x-source-labels" = ["Common interest", "CommonInterest"], "x-lookup" = "CommonInterest"))]
    pub common_interest: Option<LookupCode>,
    /// Reported association charge and its billing frequency.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Association fee"]))]
    pub association_fee: Option<FeeAmount>,
    /// Currency for reported monetary amounts in this observation.
    #[serde(default)]
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Option<Currency>,
    /// Reported facts about the land and its development.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Site"]))]
    pub site: Option<SiteInput>,
    /// Reported facts identified with individual buildings or structures.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Structures"]))]
    pub structures: Vec<StructureInput>,
    /// Reported facts identified with suites, dwelling units or floor plans.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Spaces"]))]
    pub spaces: Vec<SpaceInput>,
    /// Repeating, countable or measured descriptors of the property or site.
    #[serde(default)]
    #[schemars(
        example = serde_json::json!([
            {"category": "lot_features", "code": "cul_de_sac", "count": 1, "quantity": 48.0, "unit": "feet", "year": 2021, "detail": "Parcel fronts a circular turnaround"},
            {"category": "water_source", "code": "public", "count": 1, "quantity": 6.0, "unit": "inches", "year": 2005, "detail": "Connected to municipal water"}
        ]),
        extend("x-source-labels" = ["Features", "Heating", "Cooling", "Basement", "Roof", "Flooring", "ConstructionMaterials", "FoundationDetails", "ParkingFeatures", "PoolFeatures", "FireplaceFeatures", "Appliances", "Utilities", "WaterSource", "Sewer", "WaterfrontFeatures", "LotFeatures", "Levels", "CommonWalls", "AssociationAmenities", "AssociationFeeIncludes", "AccessibilityFeatures", "GreenEnergyEfficient", "PatioAndPorchFeatures", "ExteriorFeatures", "GarageSpaces", "CarportSpaces"])
    )]
    pub features: Vec<FeatureInput>,
    /// Registered observation attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"observation.mls_area_major": "Midtown"}), extend("x-source-labels" = ["Additional details"], "x-attributes-for" = "observation"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(extend("additionalProperties" = false))]
pub struct ObservationInput {
    /// Existing property identifier for the real estate described by the source.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage supporting the property observation.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Dated facts and features supported by the cited source.
    #[serde(flatten)]
    pub facts: ObservationFacts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(extend("additionalProperties" = false))]
pub struct InlineObservationInput {
    /// Dated facts and features supported by the cited source.
    #[serde(flatten)]
    pub facts: ObservationFacts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructureInput {
    /// Type of structure being described, for example dwelling or outbuilding.
    #[schemars(example = serde_json::json!("dwelling"), extend("x-source-labels" = ["Kind"]))]
    pub kind: String,
    /// Source label distinguishing the structure from other buildings.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Building A"), extend("x-source-labels" = ["Label"]))]
    pub label: Option<String>,
    /// Number distinguishing structures of the same kind at the property.
    #[serde(default = "default_ordinal")]
    #[schemars(example = serde_json::json!(2), extend("x-source-labels" = ["Ordinal"]))]
    pub ordinal: i32,
    /// Full date this structure or space first existed, when reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2005-05-01"), extend("x-source-labels" = ["Valid from date"], "x-day-precision" = true))]
    pub valid_from_date: Option<PartialDate>,
    /// Full date this structure or space ceased to exist, when reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2026-11-30"), extend("x-source-labels" = ["Valid to date"], "x-day-precision" = true))]
    pub valid_to_date: Option<PartialDate>,
    /// Measurement standard referenced by the source for area figures.
    #[serde(default)]
    #[schemars(example = serde_json::json!("ANSI Z765-2021"), extend("x-source-labels" = ["Area standard"]))]
    pub area_standard: Option<String>,
    /// Living area as reported, using the source’s own area definition.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1850, "unit": "square_feet"}), extend("x-source-labels" = ["Living area", "LivingArea", "LivingAreaUnits"]))]
    pub living_area: Option<Area>,
    /// Source credited for the reported living area.
    #[serde(default)]
    #[schemars(example = serde_json::json!("appraiser"), extend("x-source-labels" = ["Living area source", "LivingAreaSource"], "x-lookup" = "AreaSource"))]
    pub living_area_source: Option<LookupCode>,
    /// Finished area above grade, identified separately by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1600, "unit": "square_feet"}), extend("x-source-labels" = ["Above grade finished area", "AboveGradeFinishedArea", "AboveGradeFinishedAreaUnits"]))]
    pub above_grade_finished_area: Option<Area>,
    /// Source credited for the finished area above grade.
    #[serde(default)]
    #[schemars(example = serde_json::json!("appraiser"), extend("x-source-labels" = ["Above grade finished area source", "AboveGradeFinishedAreaSource"], "x-lookup" = "AreaSource"))]
    pub above_grade_finished_area_source: Option<LookupCode>,
    /// Reported total finished area across all levels and grades.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1850, "unit": "square_feet"}), extend("x-source-labels" = ["Finished area"]))]
    pub finished_area: Option<Area>,
    /// Total building area under the source’s measurement definition.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 2350, "unit": "square_feet"}), extend("x-source-labels" = ["Building area total", "BuildingAreaTotal", "BuildingAreaUnits"]))]
    pub building_area_total: Option<Area>,
    /// Rentable area as reported, including any source-defined allocation.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1940, "unit": "square_feet"}), extend("x-source-labels" = ["Rentable area"]))]
    pub rentable_area: Option<Area>,
    /// Area of unfinished space below grade as reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 300, "unit": "square_feet"}), extend("x-source-labels" = ["Below grade unfinished area", "BelowGradeUnfinishedArea", "BelowGradeUnfinishedAreaUnits"]))]
    pub below_grade_unfinished_area: Option<Area>,
    /// Area of finished space below grade as reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 250, "unit": "square_feet"}), extend("x-source-labels" = ["Below grade finished area", "BelowGradeFinishedArea", "BelowGradeFinishedAreaUnits"]))]
    pub below_grade_finished_area: Option<Area>,
    /// Calendar year the structure was originally built, as reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!(2005), extend("x-source-labels" = ["Year built", "YearBuilt"]))]
    pub year_built: Option<i32>,
    /// Source credited for the reported year of original construction.
    #[serde(default)]
    #[schemars(example = serde_json::json!("assessor"), extend("x-source-labels" = ["Year built source", "YearBuiltSource"], "x-lookup" = "YearBuiltSource"))]
    pub year_built_source: Option<LookupCode>,
    /// Calendar year of the renovation stated in the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!(2021), extend("x-source-labels" = ["Year renovated", "YearRenovated"]))]
    pub year_renovated: Option<i32>,
    /// Total number of stories stated for the structure.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2.5), extend("x-source-labels" = ["Stories total", "StoriesTotal"]))]
    pub stories_total: Option<f64>,
    /// Number of reported units contained in this structure.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(6), extend("x-source-labels" = ["Number of units total", "NumberOfUnitsTotal"]))]
    pub number_of_units_total: Option<i32>,
    /// Total count of reported bedrooms on all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(3), extend("x-source-labels" = ["Bedrooms total", "BedroomsTotal"]))]
    pub bedrooms_total: Option<i32>,
    /// Number of reported bedrooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bedrooms above grade"]))]
    pub bedrooms_above_grade: Option<i32>,
    /// Number of reported full bathrooms across all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bathrooms full", "BathroomsFull"]))]
    pub bathrooms_full: Option<i32>,
    /// Number of reported full bathrooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms full above grade"]))]
    pub bathrooms_full_above_grade: Option<i32>,
    /// Number of reported three-quarter bathrooms across all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms three quarter", "BathroomsThreeQuarter"]))]
    pub bathrooms_three_quarter: Option<i32>,
    /// Number of reported half bathrooms across all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bathrooms half", "BathroomsHalf"]))]
    pub bathrooms_half: Option<i32>,
    /// Number of reported half bathrooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms half above grade"]))]
    pub bathrooms_half_above_grade: Option<i32>,
    /// Total count of reported rooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(7), extend("x-source-labels" = ["Rooms above grade"]))]
    pub rooms_above_grade: Option<i32>,
    /// Reported architectural styles. An empty array means none were reported as present.
    #[serde(default)]
    #[schemars(example = serde_json::json!(["contemporary"]), extend("x-source-labels" = ["Architectural style", "ArchitecturalStyle"], "x-lookup" = "ArchitecturalStyle"))]
    pub architectural_style: Option<Vec<LookupCode>>,
    /// Physical attachment type of the structure, such as attached or detached.
    #[serde(default)]
    #[schemars(example = serde_json::json!("attached"), extend("x-source-labels" = ["Attachment"]))]
    pub attachment: Option<String>,
    /// Method used to build the structure, such as site-built or modular.
    #[serde(default)]
    #[schemars(example = serde_json::json!("site_built"), extend("x-source-labels" = ["Construction method"]))]
    pub construction_method: Option<String>,
    /// Construction stage as stated by the source, such as new or under construction.
    #[serde(default)]
    #[schemars(example = serde_json::json!("new_construction"), extend("x-source-labels" = ["Construction status", "PropertyCondition"], "x-lookup" = "PropertyCondition"))]
    pub construction_status: Option<LookupCode>,
    /// Structural construction system described in the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("steel_frame"), extend("x-source-labels" = ["Construction type"]))]
    pub construction_type: Option<String>,
    /// Clear interior height stated for the building or its usable area.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 24, "unit": "feet"}), extend("x-source-labels" = ["Clear height"]))]
    pub clear_height: Option<Length>,
    /// Number of reported dock-height loading doors in the structure.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(4), extend("x-source-labels" = ["Number of dock doors", "NumberOfDockDoors"]))]
    pub number_of_dock_doors: Option<i32>,
    /// Number of reported drive-in loading doors in the structure.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Number of drive in doors", "NumberOfDriveInDoors"]))]
    pub number_of_drive_in_doors: Option<i32>,
    /// Total number of parking spaces reported for the structure.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(42), extend("x-source-labels" = ["Parking total", "ParkingTotal"]))]
    pub parking_total: Option<i32>,
    /// Repeating, countable or measured descriptors of this structure.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Features"]))]
    pub features: Vec<FeatureInput>,
    /// Registered structure attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"structure.basement_access": "interior"}), extend("x-source-labels" = ["Additional details"], "x-attributes-for" = "structure"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpaceInput {
    /// Identifier of the suite, unit or floor plan in the cited source.
    #[schemars(example = serde_json::json!("1400"), extend("x-source-labels" = ["Identifier"]))]
    pub identifier: String,
    /// Type of space described, such as suite or dwelling unit.
    #[serde(default = "default_suite")]
    #[schemars(example = serde_json::json!("suite"), extend("x-source-labels" = ["Kind"]))]
    pub kind: String,
    /// Ordinal of the structure that contains this space, when supplied.
    #[serde(default)]
    #[schemars(example = serde_json::json!(2), extend("x-source-labels" = ["Structure ordinal"]))]
    pub structure_ordinal: Option<i32>,
    /// Full date this structure or space first existed, when reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2005-05-01"), extend("x-source-labels" = ["Valid from date"], "x-day-precision" = true))]
    pub valid_from_date: Option<PartialDate>,
    /// Full date this structure or space ceased to exist, when reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2026-11-30"), extend("x-source-labels" = ["Valid to date"], "x-day-precision" = true))]
    pub valid_to_date: Option<PartialDate>,
    /// Measurement standard referenced by the source for area figures.
    #[serde(default)]
    #[schemars(example = serde_json::json!("ANSI Z765-2021"), extend("x-source-labels" = ["Area standard"]))]
    pub area_standard: Option<String>,
    /// Level at which occupants enter this space as reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!(14), extend("x-source-labels" = ["Entry level", "EntryLevel"]))]
    pub entry_level: Option<i32>,
    /// Number of stories occupied by this space as reported.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Stories"]))]
    pub stories: Option<i32>,
    /// Total count of reported bedrooms on all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(3), extend("x-source-labels" = ["Bedrooms total", "BedroomsTotal"]))]
    pub bedrooms_total: Option<i32>,
    /// Number of reported bedrooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bedrooms above grade"]))]
    pub bedrooms_above_grade: Option<i32>,
    /// Number of reported full bathrooms across all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bathrooms full", "BathroomsFull"]))]
    pub bathrooms_full: Option<i32>,
    /// Number of reported full bathrooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms full above grade"]))]
    pub bathrooms_full_above_grade: Option<i32>,
    /// Number of reported three-quarter bathrooms across all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms three quarter", "BathroomsThreeQuarter"]))]
    pub bathrooms_three_quarter: Option<i32>,
    /// Number of reported half bathrooms across all levels.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bathrooms half", "BathroomsHalf"]))]
    pub bathrooms_half: Option<i32>,
    /// Number of reported half bathrooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms half above grade"]))]
    pub bathrooms_half_above_grade: Option<i32>,
    /// Total count of reported rooms located above grade.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(7), extend("x-source-labels" = ["Rooms above grade"]))]
    pub rooms_above_grade: Option<i32>,
    /// Living area as reported, using the source’s own area definition.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1850, "unit": "square_feet"}), extend("x-source-labels" = ["Living area", "LivingArea", "LivingAreaUnits"]))]
    pub living_area: Option<Area>,
    /// Source credited for the reported living area.
    #[serde(default)]
    #[schemars(example = serde_json::json!("appraiser"), extend("x-source-labels" = ["Living area source", "LivingAreaSource"], "x-lookup" = "AreaSource"))]
    pub living_area_source: Option<LookupCode>,
    /// Finished area above grade, identified separately by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1600, "unit": "square_feet"}), extend("x-source-labels" = ["Above grade finished area", "AboveGradeFinishedArea", "AboveGradeFinishedAreaUnits"]))]
    pub above_grade_finished_area: Option<Area>,
    /// Unfinished area above grade stated for this space.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 90, "unit": "square_feet"}), extend("x-source-labels" = ["Above grade unfinished area", "AboveGradeUnfinishedArea", "AboveGradeUnfinishedAreaUnits"]))]
    pub above_grade_unfinished_area: Option<Area>,
    /// Area of finished space below grade as reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 250, "unit": "square_feet"}), extend("x-source-labels" = ["Below grade finished area", "BelowGradeFinishedArea", "BelowGradeFinishedAreaUnits"]))]
    pub below_grade_finished_area: Option<Area>,
    /// Area of unfinished space below grade as reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 300, "unit": "square_feet"}), extend("x-source-labels" = ["Below grade unfinished area", "BelowGradeUnfinishedArea", "BelowGradeUnfinishedAreaUnits"]))]
    pub below_grade_unfinished_area: Option<Area>,
    /// Rentable area as reported, including any source-defined allocation.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1940, "unit": "square_feet"}), extend("x-source-labels" = ["Rentable area"]))]
    pub rentable_area: Option<Area>,
    /// Usable area within the space based on the source’s definition.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 1720, "unit": "square_feet"}), extend("x-source-labels" = ["Usable area"]))]
    pub usable_area: Option<Area>,
    /// Occupancy status as described for the individual space.
    #[serde(default)]
    #[schemars(example = serde_json::json!("tenant_occupied"), extend("x-source-labels" = ["Occupancy"]))]
    pub occupancy: Option<String>,
    /// Repeating, countable or measured descriptors of this space.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Features"]))]
    pub features: Vec<FeatureInput>,
    /// Registered space attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({}), extend("x-source-labels" = ["Additional details"], "x-attributes-for" = "space"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteInput {
    /// Total parcel or site area reported by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 48200, "unit": "square_feet"}), extend("x-source-labels" = ["Lot size area", "LotSizeArea", "LotSizeAcres", "LotSizeSquareFeet", "LotSizeUnits"]))]
    pub lot_size_area: Option<Area>,
    /// Portion of the site reported as usable land.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 41500, "unit": "square_feet"}), extend("x-source-labels" = ["Usable land area"]))]
    pub usable_land_area: Option<Area>,
    /// Length of site frontage on the reported frontage line.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 160, "unit": "feet"}), extend("x-source-labels" = ["Frontage length", "FrontageLengthNumeric", "FrontageLengthNumericUnit"]))]
    pub frontage_length: Option<Length>,
    /// Depth of the site as measured or reported by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 280, "unit": "feet"}), extend("x-source-labels" = ["Depth"]))]
    pub depth: Option<Length>,
    /// Zoning district designation stated by the authority.
    #[serde(default)]
    #[schemars(example = serde_json::json!("C-2"), extend("x-source-labels" = ["Zoning"]))]
    pub zoning: Option<String>,
    /// Flood zone designation shown by the referenced mapping source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("X"), extend("x-source-labels" = ["Flood zone"]))]
    pub flood_zone: Option<String>,
    /// Physical terrain as reported in the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Grade slopes toward the south lot line"), extend("x-source-labels" = ["Topography"]))]
    pub topography: Option<String>,
    /// Whether the source identifies the property as a corner site.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Is corner"]))]
    pub is_corner: Option<bool>,
    /// Documented status of land-use or development approvals.
    #[serde(default)]
    #[schemars(example = serde_json::json!("site_plan_approved"), extend("x-source-labels" = ["Entitlement status"]))]
    pub entitlement_status: Option<String>,
    /// Number of units allowed by the reported approvals or entitlements.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(28), extend("x-source-labels" = ["Buildable units"]))]
    pub buildable_units: Option<i32>,
    /// Building area allowed by the stated site entitlement.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 36500, "unit": "square_feet"}), extend("x-source-labels" = ["Buildable area"]))]
    pub buildable_area: Option<Area>,
    /// Repeating facts reported about the site.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Features"]))]
    pub features: Vec<FeatureInput>,
    /// Registered site attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"site.flood_map_panel": "13121C0128F"}), extend("x-source-labels" = ["Additional details"], "x-attributes-for" = "site"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "feature"))]
pub struct FeatureInput {
    /// Registered category describing what the feature code represents.
    #[schemars(example = serde_json::json!("heating"), extend("x-source-labels" = ["Category"]))]
    pub category: String,
    /// Reported feature within the category, or none when explicitly checked.
    #[schemars(example = serde_json::json!("central"), extend("x-source-labels" = ["Code"]))]
    pub code: String,
    /// Number of instances of the reported feature.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Count"]))]
    pub count: Option<i32>,
    /// Measured quantity associated with the reported feature.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(48.0), extend("x-source-labels" = ["Quantity"]))]
    pub quantity: Option<f64>,
    /// Unit used by the source for the feature quantity.
    #[serde(default)]
    #[schemars(example = serde_json::json!("kilowatt"), extend("x-source-labels" = ["Unit"]))]
    pub unit: Option<String>,
    /// Calendar year of installation or completion as stated.
    #[serde(default)]
    #[schemars(example = serde_json::json!(2021), extend("x-source-labels" = ["Year"]))]
    pub year: Option<i32>,
    /// Factual detail that qualifies the coded and measured feature.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Two central heat pumps serving the main wing"), extend("x-source-labels" = ["Detail"]))]
    pub detail: Option<String>,
}
