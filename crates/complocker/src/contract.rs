use std::collections::BTreeMap;

use schemars::{
    JsonSchema, Schema, SchemaGenerator,
    generate::{Contract, SchemaSettings},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    AddressInput, AreaDeletion, AreaInput, AreaListing, AreaReference, AreaSummary, AreaView,
    AttributeDefinition, Candidate, FeatureDefinition, FieldDocumentation, Id, IdentifierInput,
    ItemResult, Kind, NewAssessment, NewDocument, NewLease, NewListing, NewOperatingStatement,
    NewRentObservation, NewSale, NewTransfer, ObservationInput, OnDuplicate, ParcelInput, Problem,
    PropertyInput, PropertyPlace, PropertySearchQuery, RecordList, SearchQuery, UnverifiedQuery,
};

/// Version shared by the tool table and the REST document.
pub const CONTRACT_VERSION: &str = "1.0";

/// HTTP method for a tool's REST route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
#[non_exhaustive]
pub enum Route {
    /// Read query parameters from the URL.
    Get,
    /// Read a JSON object from the request body.
    Post,
}

/// One operation exposed by the dispatcher and its adapters.
pub struct ToolSpec {
    /// Method used at the tool's REST path.
    pub route: Route,
    /// Identifier used for dispatch and the final path segment.
    pub name: &'static str,
    /// Summary shown to clients during discovery.
    pub description: &'static str,
    /// Whether the remote write switch applies.
    pub writes: bool,
    /// Generate the JSON Schema for accepted arguments.
    pub input_schema: fn() -> Value,
    /// Generate the JSON Schema for successful replies.
    pub reply_schema: fn() -> Value,
    #[cfg(feature = "rest")]
    pub(crate) describe: fn(&mut SchemaGenerator) -> (Schema, Schema),
}

fn describe<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
    // Keep the standalone title and dialect even for shared OpenAPI references.
    let mut schema = generator.subschema_for::<T>();
    let object = schema.ensure_object();
    object
        .entry("title")
        .or_insert_with(|| T::schema_name().into());
    if let Some(uri) = &generator.settings().meta_schema {
        object.insert("$schema".into(), uri.as_ref().into());
    }
    schema
}

fn schema<T: JsonSchema>(contract: Contract) -> Schema {
    let mut generator = SchemaSettings::draft2020_12()
        .with(|settings| {
            settings.contract = contract;
            settings.inline_subschemas = true;
        })
        .into_generator();
    describe::<T>(&mut generator)
}

const fn tool<Arguments: JsonSchema, Reply: JsonSchema>(
    name: &'static str,
    description: &'static str,
    writes: bool,
    route: Route,
) -> ToolSpec {
    ToolSpec {
        name,
        description,
        writes,
        route,
        #[cfg(feature = "rest")]
        // The shared generator has a fixed Serialize contract. Keep the exact
        // inline Deserialize schema for arguments, including nullable enums.
        describe: |generator| (schema::<Arguments>(Contract::Deserialize), describe::<Reply>(generator)),
        input_schema: || schema::<Arguments>(Contract::Deserialize).to_value(),
        reply_schema: || schema::<Reply>(Contract::Serialize).to_value(),
    }
}

/// Canonical list of available operations before settings are applied.
pub const TOOLS: &[ToolSpec] = &[
    tool::<NoArguments, SchemaDescription>(
        "describe_schema",
        "Discover the available tools, record kinds and workflow.",
        false,
        Route::Get,
    ),
    tool::<DescribeFields, FieldCatalog>(
        "describe_fields",
        "Show fields, examples and the input schema for a record kind.",
        false,
        Route::Get,
    ),
    tool::<SourceFieldsRequest, SourceFieldMap>(
        "map_source_fields",
        "Map export headings to write tools and fields, and flag opinions and unstored values.",
        false,
        Route::Post,
    ),
    tool::<NoArguments, Settings>(
        "get_settings",
        "Show transport, write and tool switches.",
        false,
        Route::Get,
    ),
    tool::<WriteArguments<NewDocument>, DocumentRegistered>(
        "register_source_document",
        "Register a document to cite in subsequent records.",
        true,
        Route::Post,
    ),
    tool::<FindProperty, PropertyCandidates>(
        "find_property",
        "Find matching properties from identifiers, addresses or other hints.",
        false,
        Route::Post,
    ),
    tool::<UpsertProperty, PropertyUpserted>(
        "upsert_property",
        "Create a property or update it by identifier.",
        true,
        Route::Post,
    ),
    tool::<WriteArguments<ObservationInput>, ObservationRecorded>(
        "record_observation",
        "Record dated physical facts about a property.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewSale>, BatchReply>(
        "record_sales",
        "Record property sales.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewLease>, BatchReply>(
        "record_leases",
        "Record lease agreements.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewListing>, BatchReply>(
        "record_listings",
        "Record property listings.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewRentObservation>, BatchReply>(
        "record_rent_observations",
        "Record observed rents.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewOperatingStatement>, BatchReply>(
        "record_operating_statements",
        "Record operating statements.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewTransfer>, BatchReply>(
        "record_transfers",
        "Record title transfers.",
        true,
        Route::Post,
    ),
    tool::<BatchArguments<NewAssessment>, BatchReply>(
        "record_assessments",
        "Record tax assessments.",
        true,
        Route::Post,
    ),
    tool::<RecordKey, RecordView>(
        "get_record",
        "Read a record by kind and identifier.",
        false,
        Route::Get,
    ),
    tool::<SearchQuery, RecordList>(
        "search_records",
        "Search records by kind, date, amount, size, text or place.",
        false,
        Route::Post,
    ),
    tool::<UpdateRecord, RecordUpdated>(
        "update_record",
        "Update evidence or an observation at its current revision. Documents and properties are excluded.",
        true,
        Route::Post,
    ),
    tool::<RecordKey, RecordRetracted>(
        "retract_record",
        "Retract eligible unverified evidence or an observation. Documents and properties are excluded.",
        true,
        Route::Post,
    ),
    tool::<UnverifiedQuery, RecordList>(
        "list_unverified",
        "List records awaiting review.",
        false,
        Route::Get,
    ),
    tool::<WriteArguments<AreaInput>, AreaSaved>(
        "save_area",
        "Save a named boundary, or replace one by id at its current revision.",
        true,
        Route::Post,
    ),
    tool::<NoArguments, AreaList>(
        "list_areas",
        "List saved areas without their boundaries.",
        false,
        Route::Get,
    ),
    tool::<AreaReference, AreaView>(
        "get_area",
        "Read one saved area by id or name, with its boundary.",
        false,
        Route::Get,
    ),
    tool::<AreaDeletion, AreaDeleted>(
        "delete_area",
        "Delete a saved area at its current revision.",
        true,
        Route::Post,
    ),
    tool::<PropertySearchQuery, PropertyList>(
        "search_properties",
        "Search properties by place, use class or use type.",
        false,
        Route::Post,
    ),
];

/// Empty argument object for tools without parameters.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct NoArguments {}

/// Request the field catalog for one record kind.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct DescribeFields {
    /// Record kind to describe.
    pub kind: Kind,
}

/// Current transport and tool switches, before combining their effects.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct Settings {
    /// Whether MCP requests are allowed.
    pub mcp_enabled: bool,
    /// Whether REST requests are allowed.
    pub rest_enabled: bool,
    /// Whether dispatched calls may write records.
    pub writes: bool,
    /// Individual switches keyed by tool name.
    pub tools: BTreeMap<String, bool>,
}

/// Contract and intake guidance returned by schema discovery.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct SchemaDescription {
    /// Version of the wire contract.
    pub contract_version: String,
    /// Tool names exposed to the caller.
    pub available_tools: Vec<String>,
    /// Limits on the types of information accepted.
    pub facts_only: String,
    /// Suggested sequence for importing records.
    pub workflow: Vec<String>,
    /// Supported records and their relationships.
    pub kinds: Vec<KindDescription>,
    /// Representation of common scalar and compound values.
    pub value_formats: ValueFormats,
    /// Field naming conventions and attribution.
    pub naming: String,
    /// Guidance for citing a particular passage or row.
    pub locators: String,
}

/// Discovery information for one type of record.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct KindDescription {
    /// Stable record category.
    pub kind: Kind,
    /// Purpose of records in this category.
    pub description: String,
    /// Tool used to submit records of this kind.
    pub write_tool: String,
    /// Other kinds this record can reference.
    pub relates_to: Vec<Kind>,
}

/// Input format guidance for clients preparing JSON.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct ValueFormats {
    /// Decimal precision and currency requirements.
    pub money: String,
    /// Measurement and unit representation.
    pub area: String,
    /// Supported calendar precisions.
    pub date: String,
    /// Amount, denominator and time interval.
    pub rate: String,
}

/// Field metadata and validation schema for one record kind.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct FieldCatalog {
    /// Record category described by this catalog.
    pub kind: Kind,
    /// Paths, descriptions and examples for input fields.
    pub fields: Vec<FieldDocumentation>,
    /// Registered extensions available in this locker.
    pub attributes: Vec<AttributeDefinition>,
    /// Registered categories of observable features.
    pub features: Vec<FeatureDefinition>,
    /// Example record in the accepted input format.
    pub example: Value,
    /// JSON Schema for one record.
    pub schema: Value,
}

/// Records and write options accepted by a batch tool.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BatchArguments<T> {
    /// Input records in submission order.
    #[schemars(length(max = complocker_store::MAXIMUM_BATCH))]
    pub records: Vec<T>,
    /// Validate without committing changes.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_dry_run"
    )]
    #[schemars(with = "bool")]
    pub dry_run: Option<bool>,
    /// Roll back the batch if any record fails.
    pub atomic: Option<bool>,
    /// Default policy when a duplicate is found.
    pub on_duplicate: Option<OnDuplicate>,
}

fn deserialize_dry_run<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    bool::deserialize(deserializer).map(Some)
}

/// Per-record outcomes, including any rejections.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct BatchReply {
    /// One result per submitted record in input order.
    pub results: Vec<ItemResult>,
    /// Totals grouped by outcome.
    pub summary: BatchSummary,
    /// Suggested follow-up for this batch.
    pub next: String,
}

/// Counts for the outcomes in a batch reply.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct BatchSummary {
    /// New records written.
    pub created: usize,
    /// Existing records changed.
    pub updated: usize,
    /// Duplicates left unchanged.
    pub skipped_duplicate: usize,
    /// Successful validations without a write.
    pub valid: usize,
    /// Records that could not be accepted.
    pub rejected: usize,
}

/// Options and fields for a single-record write.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct WriteArguments<T> {
    /// Validate without committing changes.
    #[serde(default)]
    pub dry_run: bool,
    /// Input fields at the top level of the argument object.
    #[serde(flatten)]
    pub record: T,
}

/// Address forms accepted by property tools.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AddressArgument {
    /// Address as supplied in a single string.
    Line(String),
    /// Address with separate named fields.
    Parts(Box<AddressInput>),
}

impl From<AddressArgument> for AddressInput {
    fn from(address: AddressArgument) -> Self {
        match address {
            AddressArgument::Line(line) => Self {
                unparsed_address: Some(line),
                ..Self::default()
            },
            AddressArgument::Parts(parts) => *parts,
        }
    }
}

/// Hints used to look for an existing property.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct FindProperty {
    /// Address to compare against stored addresses.
    pub address: Option<AddressArgument>,
    /// Parcel number and jurisdiction to match.
    pub parcel: Option<ParcelInput>,
    /// External identifier to look up.
    pub identifier: Option<IdentifierInput>,
    /// Latitude in degrees for a nearby search.
    pub latitude: Option<f64>,
    /// Longitude in degrees for a nearby search.
    pub longitude: Option<f64>,
    /// Property or development name to match.
    pub name: Option<String>,
}

impl From<FindProperty> for crate::PropertyQuery {
    fn from(request: FindProperty) -> Self {
        Self {
            address: request.address.map(Into::into),
            parcel: request.parcel,
            identifier: request.identifier,
            latitude: request.latitude,
            longitude: request.longitude,
            name: request.name,
        }
    }
}

/// Create a property or update a known revision.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct UpsertProperty {
    /// Existing identifier for an update. Omit when creating.
    pub property_id: Option<Id>,
    /// Current revision of the property being updated.
    pub revision: Option<i32>,
    /// Allow creation despite possible matches.
    #[serde(default)]
    pub confirm_new: bool,
    /// Validate without committing changes.
    #[serde(default)]
    pub dry_run: bool,
    /// Property fields to write.
    #[serde(flatten, deserialize_with = "deserialize_property")]
    #[schemars(with = "PropertyInput<AddressArgument>")]
    pub property: PropertyInput,
}

impl UpsertProperty {
    /// Request creation without overriding possible matches.
    pub fn create(property: PropertyInput) -> Self {
        Self {
            property,
            ..Self::default()
        }
    }
}

fn deserialize_property<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<PropertyInput, D::Error> {
    let input = PropertyInput::<AddressArgument>::deserialize(deserializer)?;
    Ok(PropertyInput {
        address: input.address.map(Into::into),
        name: input.name,
        use_class: input.use_class,
        use_type: input.use_type,
        parent_property_id: input.parent_property_id,
        latitude: input.latitude,
        longitude: input.longitude,
        geocode_accuracy: input.geocode_accuracy,
        parcel: input.parcel,
        identifiers: input.identifiers,
    })
}

/// Possible matches for the supplied property hints.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct PropertyCandidates {
    /// Ranked matches for the caller to review.
    pub candidates: Vec<Candidate>,
}

/// Outcome of registering a source document.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentStatus {
    /// A new source was registered.
    Created,
    /// An existing registration was reused.
    AlreadyRegistered,
    /// Validation succeeded without a write.
    Valid,
}

/// Result of registering a document for later citation.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct DocumentRegistered {
    /// Identifier to cite in subsequent records, absent for a dry run.
    pub source_record_id: Option<Id>,
    /// Registration outcome.
    pub status: DocumentStatus,
}

/// Outcome of a property write.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PropertyStatus {
    /// A new property was inserted.
    Created,
    /// An existing property was changed.
    Updated,
    /// Validation succeeded without a write.
    Valid,
}

/// Identifiers returned after writing a property.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct PropertyUpserted {
    /// Property identifier, absent for a dry run.
    pub property_id: Option<Id>,
    /// Creation, update or validation outcome.
    pub status: PropertyStatus,
    /// Revision to supply on the next update.
    pub revision: Option<i32>,
    /// Identifier of the associated address, if any.
    pub address_id: Option<Id>,
    /// Identifiers of associated parcels.
    pub parcel_ids: Vec<Id>,
    /// Non-fatal validation notes for accepted values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

/// Outcome of recording an observation.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObservationStatus {
    /// A new observation was inserted.
    Created,
    /// A matching observation was left unchanged.
    SkippedDuplicate,
    /// Validation succeeded without a write.
    Valid,
}

/// Result of submitting a standalone observation.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct ObservationRecorded {
    /// Stored observation identifier, absent for a dry run.
    pub observation_id: Option<Id>,
    /// Observation write outcome.
    pub status: ObservationStatus,
    /// Non-fatal validation notes for accepted values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

/// Identify one record for retrieval or retraction.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RecordKey {
    /// Record category to look up.
    pub kind: Kind,
    /// Identifier within that category.
    pub id: Id,
}

/// Stored record with revision and review metadata.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct RecordView {
    /// Category determining the record's fields.
    pub kind: Kind,
    /// Identifier of the returned record.
    pub id: Id,
    /// Current revision to use when updating.
    pub revision: i32,
    /// Review state, when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_status: Option<String>,
    /// Linked physical observation, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observation_id: Option<Id>,
    /// Calculated values kept separate from source facts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived: Option<Value>,
    /// Source fields at the top level of the reply.
    #[serde(flatten)]
    pub record: Value,
}

/// Changes to one existing record.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct UpdateRecord {
    /// Category of the record to change.
    pub kind: Kind,
    /// Identifier of the record to change.
    pub id: Id,
    /// Expected revision for optimistic concurrency control.
    pub revision: i32,
    /// Merge patch. Arrays replace existing arrays and null clears a field.
    pub patch: Value,
    /// Permit a verified record to return to unverified status.
    #[serde(default)]
    pub reset_review: bool,
}

impl UpdateRecord {
    /// Build an update without authorizing a review reset.
    pub fn new(kind: Kind, id: Id, revision: i32, patch: Value) -> Self {
        Self {
            kind,
            id,
            revision,
            patch,
            reset_review: false,
        }
    }
}

/// Result of applying a record patch.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct RecordUpdated {
    /// Identifier of the changed record.
    pub id: Id,
    /// New revision after the update.
    pub revision: i32,
    /// Whether the record returned to unverified status.
    pub review_reset: bool,
    /// Non-fatal validation notes for accepted values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

/// Outcome of a successful retraction request.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetractionStatus {
    /// The record was withdrawn.
    Retracted,
}

/// Result of withdrawing a record.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct RecordRetracted {
    /// Identifier of the withdrawn record.
    pub id: Id,
    /// Retraction outcome.
    pub status: RetractionStatus,
}

/// Outcome of saving an area.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AreaStatus {
    /// A new area was saved.
    Created,
    /// An existing area was replaced.
    Updated,
    /// Validation succeeded without a write.
    Valid,
}

/// Result of saving a named boundary.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct AreaSaved {
    /// Area identifier, absent for a dry run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    /// Revision to supply when replacing or deleting, absent for a dry run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<i32>,
    /// Creation, update or validation outcome.
    pub status: AreaStatus,
    /// The size and extent of the saved boundary.
    pub summary: AreaSummary,
}

/// Outcome of a successful area deletion.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AreaDeletionStatus {
    /// The area was deleted.
    Deleted,
}

/// Result of deleting an area.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct AreaDeleted {
    /// Identifier of the deleted area.
    pub id: Id,
    /// Deletion outcome.
    pub status: AreaDeletionStatus,
}

/// Saved areas in name order, without their boundaries.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct AreaList {
    /// Every saved area.
    pub areas: Vec<AreaListing>,
    /// Number of areas returned.
    pub count: usize,
}

/// A page of matching properties.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct PropertyList {
    /// Matching properties in property id order.
    pub properties: Vec<PropertyPlace>,
    /// Number of properties returned after applying the limit.
    pub count: usize,
    /// For a geographic search, how many matches were left out for lacking coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded_without_location: Option<usize>,
}

pub(crate) const MAXIMUM_HEADERS: usize = 500;

/// Transaction context for interpreting source headers.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceRecordType {
    /// Interpret headings as sale data.
    Sale,
    /// Interpret headings as lease data.
    Lease,
}

/// Source columns and context to map to input fields.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SourceFieldsRequest {
    /// Column headings in source order.
    #[schemars(length(max = MAXIMUM_HEADERS))]
    pub headers: Vec<String>,
    /// Overrides the transaction inferred from property_type.
    pub record_type: Option<SourceRecordType>,
    /// PropertyType value supplied by the feed.
    pub property_type: Option<String>,
}

/// Suggested destinations for source columns.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct SourceFieldMap {
    /// Mapping decisions in source order.
    pub mappings: Vec<SourceFieldMapping>,
    /// Headings without a recognized destination.
    pub unmatched: Vec<String>,
    /// Identifier of the source field standard.
    pub standard: String,
    /// Attribution for the field names.
    pub notice: String,
}

/// Mapping decision for one column.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct SourceFieldMapping {
    /// Original column heading.
    pub header: String,
    /// Possible destinations for this value.
    pub matches: Vec<SourceFieldMatch>,
    /// Whether the heading represents an opinion.
    pub not_a_fact: bool,
    /// Whether the value is excluded from storage.
    pub not_stored: bool,
    /// Additional guidance about this heading.
    pub note: Option<String>,
}

/// One candidate destination for a source column.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[non_exhaustive]
pub struct SourceFieldMatch {
    /// Tool accepting the mapped field.
    pub tool: String,
    /// Destination record category.
    pub kind: Kind,
    /// Observation paths starting with observation. are inline paths.
    /// Remove that prefix for a standalone record_observation call.
    pub field: String,
    /// Conversion needed before writing.
    pub transform: String,
    /// How closely the source corresponds to the destination.
    pub fit: complocker_core::data_dictionary::Fit,
    /// Transaction context where this match applies.
    pub when: complocker_core::data_dictionary::RecordContext,
    /// Original field name in the source dictionary.
    pub data_dictionary_field: String,
    /// Additional mapping guidance.
    pub note: Option<String>,
}
