use std::{io::IsTerminal, net::SocketAddr, path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};
use complocker::{
    ActorKind, AttributeDefinition, Caller, Dispatcher, Error, Id, Kind, Locker, PartialDate,
    RecordList, SearchQuery, UnverifiedQuery,
};

/// Search and review a local comparable records database.
#[derive(Parser)]
#[command(name = "complocker", version)]
struct Arguments {
    #[arg(long, global = true, default_value = "./complocker.sqlite3")]
    database: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve MCP and REST together on one loopback address.
    Serve {
        #[arg(long, value_parser = loopback)]
        address: SocketAddr,
        /// Bearer token. Defaults to COMPLOCKER_TOKEN.
        #[arg(long)]
        token: Option<String>,
    },
    /// Call one tool locally, reading JSON arguments from stdin by default.
    Call {
        tool: String,
        #[arg(long)]
        arguments: Option<String>,
    },
    /// Serve MCP on stdio or a loopback HTTP address.
    Mcp {
        #[arg(long, requires = "token", value_parser = loopback)]
        http: Option<SocketAddr>,
        #[arg(long, requires = "http", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        token: Option<String>,
    },
    /// Inspect or change remote access.
    #[command(subcommand)]
    Settings(Settings),
    /// Create the database if necessary.
    Init,
    /// Print one JSON object per matching record.
    Search {
        #[arg(long, value_parser = Kind::parse)]
        kind: Option<Kind>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long, value_parser = PartialDate::parse)]
        from: Option<PartialDate>,
        #[arg(long, value_parser = PartialDate::parse)]
        to: Option<PartialDate>,
        #[arg(long)]
        limit: Option<i64>,
    },
    /// List records awaiting owner review.
    Unverified {
        #[arg(long, value_parser = Id::parse)]
        source: Option<Id>,
        #[arg(long)]
        limit: Option<i64>,
    },
    /// Verify a record's current revision.
    Verify {
        #[arg(value_parser = Kind::parse)]
        kind: Kind,
        #[arg(value_parser = Id::parse)]
        id: Id,
        #[arg(long)]
        method: Option<String>,
        #[arg(long)]
        note: Option<String>,
    },
    /// Manage custom fields.
    #[command(subcommand)]
    Field(Field),
    /// Report integrity findings.
    Check,
    /// Rebuild local projections.
    Rebuild,
}

#[derive(Subcommand)]
enum Field {
    /// Register a factual attribute.
    Add {
        #[arg(value_name = "TABLE.KEY", value_parser = field_key)]
        key: String,
        #[arg(long = "type")]
        value_type: String,
        #[arg(long)]
        label: String,
        #[arg(long)]
        description: String,
    },
}

#[derive(Subcommand)]
enum Settings {
    /// Print the current settings as JSON.
    Show,
    /// Set mcp.enabled, rest.enabled, writes or tool.<name>.
    Set {
        key: String,
        #[arg(value_parser = ["on","off"])]
        value: String,
    },
}

fn loopback(text: &str) -> Result<SocketAddr, &'static str> {
    text.parse::<SocketAddr>()
        .ok()
        .filter(|address| address.ip().is_loopback())
        .ok_or("Expected a loopback address and port")
}

fn field_key(text: &str) -> Result<String, &'static str> {
    match text.split_once('.') {
        Some((table, key)) if !table.is_empty() && !key.is_empty() && !key.contains('.') => {
            Ok(text.into())
        }
        _ => Err("Expected a field name of the form table.key"),
    }
}

fn print_records(list: RecordList) {
    for record in list.records {
        println!("{record}");
    }
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

fn run(Arguments { database, command }: Arguments) -> anyhow::Result<ExitCode> {
    let open = || Locker::open(&database);
    match command {
        Command::Serve { address, token } => {
            let Some(token) = token
                .or_else(|| std::env::var("COMPLOCKER_TOKEN").ok())
                .filter(|token| !token.trim().is_empty())
            else {
                eprintln!("Supply a bearer token with --token or COMPLOCKER_TOKEN.");
                return Ok(ExitCode::from(2));
            };
            let dispatcher = Dispatcher::new(open()?);
            let options = complocker::server::ServerOptions { address, token };
            runtime()?.block_on(complocker::server::serve_http(dispatcher, options))?;
        }
        Command::Call { tool, arguments } => {
            let input = match arguments {
                Some(text) => text,
                None if std::io::stdin().is_terminal() => String::new(),
                None => std::io::read_to_string(std::io::stdin())?,
            };
            let arguments = if input.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str(&input)?
            };
            let locker = open()?;
            let caller = Caller {
                kind: ActorKind::Import,
                name: "cli".into(),
                started_at: locker.caller().started_at,
            };
            let reply = Dispatcher::new(locker).call(&caller, &tool, &arguments);
            println!("{}", reply.body);
            if reply.is_error {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Mcp { http, token } => {
            let dispatcher = Dispatcher::new(open()?);
            let runtime = runtime()?;
            if let Some(address) = http {
                let options = complocker::server::ServerOptions {
                    address,
                    token: token.expect("required with --http"),
                };
                runtime.block_on(complocker::server::serve_mcp_http(dispatcher, options))?;
            } else {
                runtime.block_on(complocker::mcp::serve_stdio(dispatcher))?;
            }
        }
        Command::Settings(Settings::Show) => {
            println!("{}", serde_json::to_string(&open()?.get_settings()?)?)
        }
        Command::Settings(Settings::Set { key, value }) => {
            let setting = if key == "writes" || key.starts_with("tool.") {
                format!("remote.{key}")
            } else {
                key
            };
            open()?.set_setting(&setting, value == "on")?;
        }
        Command::Init => {
            let message = if open()?.was_created() {
                "Created"
            } else {
                "Already initialised"
            };
            println!("{message} {}", database.display());
        }
        Command::Search {
            kind,
            text,
            from,
            to,
            limit,
        } => print_records(open()?.search_records(&SearchQuery {
            kind,
            text,
            date_from: from,
            date_to: to,
            limit,
            ..Default::default()
        })?),
        Command::Unverified { source, limit } => {
            print_records(open()?.list_unverified(&UnverifiedQuery {
                source_record_id: source,
                limit,
                ..Default::default()
            })?)
        }
        Command::Verify {
            kind,
            id,
            method,
            note,
        } => {
            open()?.verify_record(kind, &id, method.as_deref(), note.as_deref())?;
            println!("Verified {kind} {id}");
        }
        Command::Field(Field::Add {
            key,
            value_type,
            label,
            description,
        }) => {
            let (table, _) = key.split_once('.').expect("validated field key");
            let definition = AttributeDefinition {
                applies_to: table.into(),
                key,
                value_type,
                description,
                allowed: vec![],
                example: Default::default(),
            };
            open()?.define_attribute_with_label(&definition, &label)?;
            println!("Registered {}", definition.key);
        }
        Command::Check => {
            let findings = open()?.check_integrity()?;
            if !findings.is_empty() {
                for finding in findings {
                    println!("{finding}");
                }
                return Ok(ExitCode::FAILURE);
            }
            println!("OK");
        }
        Command::Rebuild => println!("Rebuilt {} rows", open()?.rebuild_projections()?),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Arguments::parse()) {
        Ok(status) => status,
        Err(error) => {
            let problems = error
                .downcast_ref::<Error>()
                .map(Error::problems)
                .unwrap_or_default();
            if problems.is_empty() {
                eprintln!("{error}");
            }
            for problem in problems {
                eprintln!("{problem}");
                if let Some(hint) = &problem.hint {
                    eprintln!("{hint}");
                }
            }
            ExitCode::FAILURE
        }
    }
}
