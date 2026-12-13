//! CompLocker stores sourced real estate facts in a local database. Open a
//! [Locker] for typed operations or use [Dispatcher] to call the same tools
//! with JSON. Newly submitted evidence awaits owner review.
//!
//! | Feature | Availability | Adds |
//! |---|---|---|
//! | Default | Native and WebAssembly | Typed library, JSON dispatcher and tool schemas |
//! | `mcp` | Native, opt-in | MCP over standard I/O or loopback HTTP |
//! | `rest` | Native, opt-in | Loopback REST routes and OpenAPI 3.1 |
//!
//! # Record and find a sale
//!
//! ```
//! use complocker::{Locker, NewDocument, NewSale, PropertyInput, UpsertProperty, SourceReference,
//!                  BatchOptions, SearchQuery, Kind, ItemStatus};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut locker = Locker::open_in_memory()?;
//! let document = locker.register_source_document(
//!     &NewDocument::new("comps.pdf", "broker", "Example Brokerage"), false)?;
//! let property = locker.upsert_property(
//!     &UpsertProperty::create(PropertyInput::at_address("500 Main St, Springfield, IL 62701")))?;
//!
//! // Dry runs omit identifiers.
//! let source = SourceReference::record(document.source_record_id.ok_or("missing source")?);
//! let mut sale = NewSale::new(property.property_id.ok_or("missing property")?, source, "USD".parse()?);
//! sale.close_price = Some("12500000.00".parse()?);
//! sale.close_date = Some("2025-03-14".parse()?);
//! let reply = locker.record_sales(&[sale], &BatchOptions::default())?;
//! assert_eq!(reply.results[0].status, ItemStatus::Created);
//!
//! let mut query = SearchQuery::default();
//! query.kind = Some(Kind::Sale); // The default limit is 25.
//! assert_eq!(locker.search_records(&query)?.count, 1);
//! # Ok(()) }
//! ```
//!
//! # Read a rejected item's problems
//!
//! An allocated price requires a portfolio. A successful call can still
//! return a rejected item, with a path identifying the missing field.
//!
//! ```
//! # use complocker::*;
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! # let mut locker = Locker::open_in_memory()?;
//! # let document = locker.register_source_document(&NewDocument::new("comps.pdf", "broker", "Example Brokerage"), false)?;
//! # let property = locker.upsert_property(&UpsertProperty::create(PropertyInput::at_address("500 Main St")))?;
//! # let source = SourceReference::record(document.source_record_id.unwrap());
//! # let mut sale = NewSale::new(property.property_id.unwrap(), source, "USD".parse()?);
//! # sale.close_date = Some("2025-03-14".parse()?);
//! # sale.close_price = Some("9000000.00".parse()?);
//! sale.price_basis = PriceBasis::Allocated;
//! let reply = locker.record_sales(&[sale], &BatchOptions::default())?;
//! assert_eq!(reply.results[0].status, ItemStatus::Rejected);
//! assert_eq!(reply.results[0].problems[0].path, "records[0].portfolio");
//! # Ok(()) }
//! ```
//!
//! # Verify a sale as the owner
//!
//! ```
//! # use complocker::*;
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! # let mut locker = Locker::open_in_memory()?;
//! # let document = locker.register_source_document(&NewDocument::new("comps.pdf", "broker", "Example Brokerage"), false)?;
//! # let property = locker.upsert_property(&UpsertProperty::create(PropertyInput::at_address("500 Main St")))?;
//! # let source = SourceReference::record(document.source_record_id.unwrap());
//! # let mut sale = NewSale::new(property.property_id.unwrap(), source, "USD".parse()?);
//! # sale.close_date = Some("2025-03-14".parse()?);
//! # sale.close_price = Some("12500000.00".parse()?);
//! let reply = locker.record_sales(&[sale], &BatchOptions::default())?;
//! let id = reply.results[0].id.ok_or("sale was not created")?;
//! let pending = UnverifiedQuery::default();
//! assert_eq!(locker.list_unverified(&pending)?.count, 1);
//! locker.verify_record(Kind::Sale, &id, Some("document"), None)?;
//! assert_eq!(locker.list_unverified(&pending)?.count, 0);
//! # Ok(()) }
//! ```
//!
//! # Versioning
//!
//! The minimum Rust version is 1.97. Before 1.0, raising that minimum or
//! breaking the public API, a tool or a REST route requires a minor release
//! and a changelog entry. Patch releases are additive. Opening an existing
//! database migrates it forward in place.
//!
//! The [tool contract](CONTRACT_VERSION) has its own version. Adding tools,
//! optional fields, lookup values or problem codes increments its minor
//! version. Removing or changing them requires a new major version and REST
//! prefix. Clients should ignore unknown reply fields.

mod contract;
mod dispatcher;
mod tools {
    mod area;
    mod discovery;
    mod maintain;
    mod property;
    pub(crate) mod record;
}
mod error;
mod locker;

pub use contract::*;
pub use dispatcher::{Dispatcher, ToolReply};
pub use error::Error;
pub use locker::{Caller, Locker, RecordList, SessionScope, UnverifiedQuery};

pub use complocker_core::{
    catalog::{AttributeDefinition, Catalog, FeatureDefinition, FieldDocumentation, LookupValue},
    date::PartialDate,
    geography::{
        AreaDeletion, AreaInput, AreaListing, AreaReference, AreaSummary, AreaView, BoundingBox,
        Viewport,
    },
    id::Id,
    input::{
        AddressInput, AreaRange, Attributes, BasisAmount, FeatureInput, FeeAmount, GrossRent,
        IdentifierInput, InlineObservationInput, Input, Kind, LeaseTermInput, ListingEventInput,
        NewAssessment, NewDocument, NewLease, NewListing, NewOperatingStatement,
        NewRentObservation, NewSale, NewTransfer, ObservationFacts, ObservationInput, OnDuplicate,
        ParcelInput, PartyInput, PortfolioInput, PropertyInput, RangeRate, Rate,
        SaleComponentInput, SiteInput, SourceReference, SpaceInput, SpaceReference,
        StatementLineInput, StopRate, StructureInput,
    },
    money::{Currency, Money},
    problem::{Problem, ProblemCode},
    units::{Area, AreaUnit, Length, LengthUnit},
    vocabulary::{
        ActorKind, AreaRateBasis, ComponentKind, EscalationType, GrossRentKind, InstrumentType,
        LeaseTermKind, LeaseType, LineCategory, LookupCode, Method, MonthYear, OfferingType,
        PartyKind, PriceBasis, RateType, RentBasis, RentPeriod, SaleStatus, StandardStatus,
        StatementBasis, TransactionType,
    },
};
pub use complocker_store::{
    BatchOptions, Candidate, ItemResult, ItemStatus, Near, PropertyPlace, PropertyQuery,
    PropertySearchQuery, SearchQuery, WriteStatus, Written,
};

#[cfg(all(feature = "mcp", target_arch = "wasm32"))]
compile_error!("The mcp feature requires a native target.");
#[cfg(all(feature = "mcp", not(target_arch = "wasm32")))]
pub mod mcp;
#[cfg(all(feature = "rest", target_arch = "wasm32"))]
compile_error!("The rest feature requires a native target.");
#[cfg(all(feature = "rest", not(target_arch = "wasm32")))]
pub mod rest;
#[cfg(all(any(feature = "mcp", feature = "rest"), not(target_arch = "wasm32")))]
pub mod server;
