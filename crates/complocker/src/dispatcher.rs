use complocker_core::input::ALL_KINDS;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    Caller, DescribeFields, Error, FindProperty, Kind, Locker, NoArguments, Problem, ProblemCode,
    RecordKey, TOOLS, WriteArguments, tools::record::record_tool,
};

/// Dispatch JSON calls through a locker, applying the current remote switches.
pub struct Dispatcher {
    locker: Locker,
}

// Restore the embedding caller even if a tool returns early or unwinds.
struct CallScope<'a> {
    dispatcher: &'a mut Dispatcher,
    caller: Caller,
    actor: crate::Id,
}

impl Drop for CallScope<'_> {
    fn drop(&mut self) {
        let locker = &mut self.dispatcher.locker;
        std::mem::swap(&mut locker.caller, &mut self.caller);
        locker.actor = self.actor;
        locker.unregistered = false;
    }
}

/// Outcome of a single tool call.
#[derive(Debug)]
pub struct ToolReply {
    /// True for a failed call. A completed batch can still contain rejected items.
    pub is_error: bool,
    /// True when a storage failure prevented the call.
    pub internal: bool,
    /// Serialized result or a top-level problems object.
    pub body: Value,
}

impl ToolReply {
    pub(crate) fn success(reply: impl Serialize) -> Self {
        match serde_json::to_value(reply) {
            Ok(body) => Self {
                is_error: false,
                internal: false,
                body,
            },
            Err(_) => Self::problem(ProblemCode::Internal, "", "Unable to encode reply."),
        }
    }

    pub(crate) fn problem(code: ProblemCode, path: &str, message: &str) -> Self {
        Self::from(Error::Problems(vec![Problem {
            code,
            path: path.into(),
            message: message.into(),
            expected: None,
            received: None,
            hint: None,
        }]))
    }
}

impl From<Error> for ToolReply {
    fn from(error: Error) -> Self {
        match error {
            Error::Problems(problems) => Self {
                is_error: true,
                internal: false,
                body: json!({"problems": problems}),
            },
            Error::Database(_) | Error::Migration(_) => Self {
                internal: true,
                ..Self::problem(ProblemCode::Internal, "", "Unable to access the locker.")
            },
        }
    }
}

fn decode<T: serde::de::DeserializeOwned>(arguments: &Value) -> Result<T, Error> {
    serde_json::from_value(arguments.clone()).map_err(|error| {
        Error::Problems(vec![Problem {
            code: ProblemCode::InvalidValue,
            path: String::new(),
            message: error.to_string(),
            expected: None,
            received: None,
            hint: None,
        }])
    })
}

impl Dispatcher {
    /// Take ownership of the locker used for calls.
    pub fn new(locker: Locker) -> Self {
        Self { locker }
    }

    /// Access the underlying locker for direct operations.
    pub fn locker(&mut self) -> &mut Locker {
        &mut self.locker
    }

    /// Run a named tool with the given caller identity and JSON arguments.
    pub fn call(&mut self, caller: &Caller, tool: &str, arguments: &Value) -> ToolReply {
        let scope = CallScope {
            caller: std::mem::replace(&mut self.locker.caller, caller.clone()),
            actor: self.locker.actor,
            dispatcher: self,
        };
        scope
            .dispatcher
            .dispatch(caller, tool, arguments)
            .unwrap_or_else(ToolReply::from)
    }

    fn decode_property(&self, arguments: &Value) -> Result<crate::UpsertProperty, Error> {
        decode(arguments).map_err(|error| {
            // The flattened property also accepts tool options and a plain address.
            // Recover field-specific opinion refusals when deserialization fails.
            let refusals: Vec<_> = complocker_core::validate::validate(
                Kind::Property,
                arguments,
                "",
                self.locker.catalog(),
            )
            .into_iter()
            .filter(|problem| problem.code == ProblemCode::NotAFact)
            .collect();
            if refusals.is_empty() {
                error
            } else {
                Error::Problems(refusals)
            }
        })
    }

    fn decode_record<T: crate::Input>(
        &self,
        arguments: &Value,
    ) -> Result<WriteArguments<T>, Error> {
        let input: WriteArguments<Value> = decode(arguments)?;
        let parsed = complocker_core::validate::parse(&input.record, "", self.locker.catalog())
            .map_err(Error::Problems)?;
        Ok(WriteArguments {
            record: parsed.value,
            dry_run: input.dry_run,
        })
    }

    fn dispatch(
        &mut self,
        caller: &Caller,
        name: &str,
        arguments: &Value,
    ) -> Result<ToolReply, Error> {
        let settings = self.locker.get_settings()?;
        let unavailable = || ToolReply::problem(ProblemCode::NotFound, "tool", "Tool not found.");
        let Some(tool) = TOOLS.iter().find(|tool| tool.name == name) else {
            return Ok(unavailable());
        };
        if !settings.allows(caller.kind, tool) {
            return Err(Error::Problems(vec![Problem {
                code: ProblemCode::ToolDisabled,
                path: String::new(),
                message: format!("The tool {name} is disabled."),
                expected: None,
                received: None,
                hint: Some("The owner can turn this on in settings.".into()),
            }]));
        }
        if !arguments.is_object() {
            return Ok(ToolReply::problem(
                ProblemCode::InvalidValue,
                "",
                "Expected an object.",
            ));
        }
        if let Some(option) = arguments.get("dry_run") {
            let supported = matches!(
                name,
                "register_source_document" | "upsert_property" | "save_area"
            ) || name.starts_with("record_");
            if !supported || !option.is_boolean() {
                return Ok(ToolReply::problem(
                    ProblemCode::InvalidValue,
                    "dry_run",
                    if supported {
                        "Expected a boolean."
                    } else {
                        "This tool does not accept dry_run."
                    },
                ));
            }
        }
        self.locker.store.refresh_catalog()?;
        self.locker.unregistered = !tool.writes || arguments["dry_run"] == true;
        if !self.locker.unregistered {
            self.locker.actor = self.locker.store.actor(caller.kind, &caller.name)?;
        }
        Ok(match name {
            "describe_schema" => {
                let mut description = self.locker.describe_schema();
                description.available_tools = TOOLS
                    .iter()
                    .filter(|tool| settings.allows(caller.kind, tool))
                    .map(|tool| tool.name.into())
                    .collect();
                ToolReply::success(description)
            }
            "describe_fields" => {
                let request =
                    serde_json::from_value::<DescribeFields>(arguments.clone()).map_err(|_| {
                        Error::Problems(vec![Problem {
                            code: ProblemCode::InvalidValue,
                            path: "kind".into(),
                            message: "Expected a record kind.".into(),
                            expected: Some(ALL_KINDS.map(|kind| kind.as_str()).join(", ")),
                            received: arguments.get("kind").cloned(),
                            hint: None,
                        }])
                    })?;
                ToolReply::success(self.locker.describe_fields(request.kind))
            }
            "map_source_fields" => {
                ToolReply::success(self.locker.map_source_fields(&decode(arguments)?)?)
            }
            "get_settings" => ToolReply::success(settings),
            "register_source_document" => {
                let input = self.decode_record(arguments)?;
                ToolReply::success(
                    self.locker
                        .register_source_document(&input.record, input.dry_run)?,
                )
            }
            "find_property" => ToolReply::success(
                self.locker
                    .find_property(&decode::<FindProperty>(arguments)?.into())?,
            ),
            "upsert_property" => {
                let input = self.decode_property(arguments)?;
                ToolReply::success(self.locker.upsert_property(&input)?)
            }
            "record_observation" => {
                // Let intake validate the original spelling before normalizing lookups.
                let input: WriteArguments<Value> = decode(arguments)?;
                ToolReply::success(
                    self.locker
                        .record_observation_json(input.record, input.dry_run)?,
                )
            }
            "record_sales" => record_tool(&mut self.locker, Kind::Sale, arguments),
            "record_leases" => record_tool(&mut self.locker, Kind::Lease, arguments),
            "record_listings" => record_tool(&mut self.locker, Kind::Listing, arguments),
            "record_rent_observations" => {
                record_tool(&mut self.locker, Kind::RentObservation, arguments)
            }
            "record_operating_statements" => {
                record_tool(&mut self.locker, Kind::OperatingStatement, arguments)
            }
            "record_transfers" => record_tool(&mut self.locker, Kind::Transfer, arguments),
            "record_assessments" => record_tool(&mut self.locker, Kind::Assessment, arguments),
            "get_record" => {
                let key: RecordKey = decode(arguments)?;
                ToolReply::success(self.locker.get_record(key.kind, &key.id)?)
            }
            "search_records" => {
                ToolReply::success(self.locker.search_records(&decode(arguments)?)?)
            }
            "update_record" => ToolReply::success(self.locker.update_record(&decode(arguments)?)?),
            "retract_record" => {
                let key: RecordKey = decode(arguments)?;
                ToolReply::success(self.locker.retract_record(key.kind, &key.id)?)
            }
            "list_unverified" => {
                ToolReply::success(self.locker.list_unverified(&decode(arguments)?)?)
            }
            "save_area" => {
                // Areas use neither the Input trait nor the catalog, so decode the record directly.
                let input: WriteArguments<Value> = decode(arguments)?;
                ToolReply::success(
                    self.locker
                        .save_area(&decode(&input.record)?, input.dry_run)?,
                )
            }
            "list_areas" => {
                let NoArguments {} = decode(arguments)?;
                ToolReply::success(self.locker.list_areas()?)
            }
            "get_area" => ToolReply::success(self.locker.get_area(&decode(arguments)?)?),
            "delete_area" => ToolReply::success(self.locker.delete_area(&decode(arguments)?)?),
            "search_properties" => {
                ToolReply::success(self.locker.search_properties(&decode(arguments)?)?)
            }
            _ => unavailable(),
        })
    }
}
