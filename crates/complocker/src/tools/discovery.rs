use std::{collections::BTreeMap, sync::LazyLock};

use crate::{
    ActorKind, CONTRACT_VERSION, Catalog, Error, FieldCatalog, Kind, KindDescription, Locker,
    Problem, ProblemCode, SchemaDescription, Settings, SourceFieldMap, SourceFieldMapping,
    SourceFieldMatch, SourceFieldsRequest, SourceRecordType, TOOLS, ToolSpec, ValueFormats,
    contract::MAXIMUM_HEADERS,
};
use complocker_core::{
    data_dictionary::{self, RecordContext, Route},
    input::ALL_KINDS,
};

impl Locker {
    /// Read transport, write and individual tool switches.
    pub fn get_settings(&mut self) -> Result<Settings, Error> {
        let mut enabled = |key: &str| {
            self.store
                .get_metadata(key)
                .map(|value| value.as_deref() != Some("false"))
        };
        let mut settings = Settings {
            mcp_enabled: enabled("mcp.enabled")?,
            rest_enabled: enabled("rest.enabled")?,
            writes: enabled("remote.writes")?,
            tools: Default::default(),
        };
        for tool in TOOLS {
            settings.tools.insert(
                tool.name.into(),
                enabled(&format!("remote.tool.{}", tool.name))?,
            );
        }
        Ok(settings)
    }

    /// Describe the full contract before caller-specific filtering.
    pub fn describe_schema(&self) -> SchemaDescription {
        SchemaDescription {
            contract_version: CONTRACT_VERSION.into(),
            available_tools: TOOLS.iter().map(|tool| tool.name.into()).collect(),
            facts_only: "This database stores sourced facts. Ratings, opinions and adjustments are refused with not_a_fact. Attributes must be registered.".into(),
            workflow: ["describe_fields","register_source_document","find_property","upsert_property","record*","list_unverified"].map(String::from).into(),
            kinds: ALL_KINDS.into_iter().map(kind_description).collect(),
            value_formats: ValueFormats {
                money: "Use a decimal string with at most four decimal places and give the currency on the record.".into(),
                area: "Give the numeric value and its unit as reported, such as {\"value\":1850,\"unit\":\"square_feet\"}.".into(),
                date: "Use YYYY-MM-DD, YYYY-MM, YYYY-Q1 through YYYY-Q4, or YYYY.".into(),
                rate: "Give the decimal amount, basis and period, such as {\"amount\":\"38.50\",\"basis\":\"per_square_foot\",\"period\":\"year\"}.".into(),
            },
            naming: data_dictionary::NOTICE.into(),
            locators: "Give every record its own stable locator, such as 'p. 3 #2' or 'row 17'. The same locator sent again is treated as the same record.".into(),
        }
    }

    /// List fields and provide an input schema and example for a record kind.
    pub fn describe_fields(&self, kind: Kind) -> FieldCatalog {
        let catalog = self.catalog();
        FieldCatalog {
            kind,
            fields: catalog.fields(kind),
            attributes: catalog.attributes().to_vec(),
            features: catalog.features().to_vec(),
            example: catalog.example(kind),
            schema: catalog.schema(kind).clone(),
        }
    }
}

impl Settings {
    pub(crate) fn allows(&self, caller: ActorKind, tool: &ToolSpec) -> bool {
        let enabled = match caller {
            ActorKind::Mcp => self.mcp_enabled,
            ActorKind::Rest => self.rest_enabled,
            _ => true,
        };
        enabled && (!tool.writes || self.writes) && self.tools[tool.name]
    }
}

fn kind_description(kind: Kind) -> KindDescription {
    use Kind::*;
    let (description, write_tool, relates_to) = match kind {
        Document => (
            "A source document cited by records.",
            "register_source_document",
            vec![],
        ),
        Property => (
            "Real estate identified by address, parcel or external identifier.",
            "upsert_property",
            vec![Document],
        ),
        Observation => (
            "Dated physical facts about a property.",
            "record_observation",
            vec![Document, Property],
        ),
        Sale => (
            "A sale of real estate.",
            "record_sales",
            vec![Document, Property, Observation],
        ),
        Lease => (
            "An agreement to rent a property or space.",
            "record_leases",
            vec![Document, Property, Observation],
        ),
        Listing => (
            "An offer to sell or lease real estate.",
            "record_listings",
            vec![Document, Property, Observation],
        ),
        RentObservation => (
            "Rent reported for a property or space.",
            "record_rent_observations",
            vec![Document, Property],
        ),
        OperatingStatement => (
            "Reported income and expenses over a period.",
            "record_operating_statements",
            vec![Document, Property],
        ),
        Transfer => (
            "A recorded transfer of ownership.",
            "record_transfers",
            vec![Document, Property],
        ),
        Assessment => (
            "A tax assessment of a parcel or property.",
            "record_assessments",
            vec![Document, Property],
        ),
    };
    KindDescription {
        kind,
        description: description.into(),
        write_tool: write_tool.into(),
        relates_to,
    }
}

// The catalog and the tool table define valid write destinations. Multiple
// routes can share a destination while supplying different fits and notes.
static DESTINATIONS: LazyLock<BTreeMap<String, (Kind, String, String)>> = LazyLock::new(|| {
    let mut destinations = BTreeMap::new();
    for kind in ALL_KINDS {
        let tool = kind_description(kind).write_tool;
        for field in Catalog::builtin().fields(kind) {
            if field.data_dictionary_field.is_some() {
                destinations.insert(
                    format!("{kind}.{}", field.path),
                    (kind, tool.clone(), field.path),
                );
            }
        }
    }
    destinations
});

fn source_field_match(route: &Route) -> Result<SourceFieldMatch, Error> {
    let (kind, tool, path) = DESTINATIONS.get(route.target).ok_or_else(|| {
        Error::Problems(vec![Problem {
            code: ProblemCode::Internal,
            path: String::new(),
            message: format!("Unknown catalog target {}.", route.target),
            expected: None,
            received: None,
            hint: None,
        }])
    })?;
    let field = if *kind == Kind::Observation && !route.relative_path {
        route.target.to_owned()
    } else {
        path.clone()
    };
    Ok(SourceFieldMatch {
        tool: tool.clone(),
        kind: *kind,
        field,
        transform: route.transform.into(),
        fit: route.fit,
        when: route.when,
        data_dictionary_field: route.data_dictionary_field.into(),
        note: route.note.map(String::from),
    })
}

impl Locker {
    /// Suggest input destinations for columns from a source export.
    pub fn map_source_fields(
        &self,
        request: &SourceFieldsRequest,
    ) -> Result<SourceFieldMap, Error> {
        if request.headers.len() > MAXIMUM_HEADERS {
            return Err(Error::Problems(vec![Problem {
                path: "headers".into(),
                code: ProblemCode::InvalidValue,
                message: format!("Provide at most {MAXIMUM_HEADERS} headers."),
                expected: Some(MAXIMUM_HEADERS.to_string()),
                received: Some(request.headers.len().into()),
                hint: None,
            }]));
        }
        let context = match request.record_type {
            Some(SourceRecordType::Sale) => RecordContext::Sale,
            Some(SourceRecordType::Lease) => RecordContext::Lease,
            None => request
                .property_type
                .as_deref()
                .map(data_dictionary::record_context)
                .unwrap_or(RecordContext::Unknown),
        };
        let mut mappings = Vec::new();
        let mut unmatched = Vec::new();
        for header in &request.headers {
            let resolved = data_dictionary::resolve_label(header, context);
            let note = resolved.not_a_fact.or(resolved.not_stored);
            if resolved.routes.is_empty() && note.is_none() {
                unmatched.push(header.clone());
                continue;
            }
            mappings.push(SourceFieldMapping {
                header: header.clone(),
                matches: resolved
                    .routes
                    .into_iter()
                    .map(source_field_match)
                    .collect::<Result<_, _>>()?,
                not_a_fact: resolved.not_a_fact.is_some(),
                not_stored: resolved.not_stored.is_some(),
                note: note.map(String::from),
            });
        }
        Ok(SourceFieldMap {
            mappings,
            unmatched,
            standard: "reso_data_dictionary".into(),
            notice: data_dictionary::NOTICE.into(),
        })
    }
}
