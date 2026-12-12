use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

macro_rules! vocabulary {
    ($name:ident { $($variant:ident = $wire:literal),+ $(,)? }) => {
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            serde::Serialize, serde::Deserialize, schemars::JsonSchema,
        )]
        pub enum $name {
            $(#[serde(rename = $wire)] $variant),+
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire),+
                }
            }

            pub fn parse(text: &str) -> Result<Self, crate::problem::Problem> {
                match text {
                    $($wire => Ok(Self::$variant),)+
                    _ => Err(crate::problem::Problem::invalid_value(
                        text,
                        [$( $wire ),+].join(", ").as_str(),
                        concat!("Invalid ", stringify!($name)),
                    )),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }
    };
}

pub(crate) use vocabulary;

/// An open data-dictionary lookup key.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct LookupCode(pub String);

vocabulary!(Method {
    Measurement = "measurement",
    Inspection = "inspection",
    Document = "document",
    PublicRecord = "public_record",
    Listing = "listing",
    PartyReport = "party_report",
    Inferred = "inferred",
    Other = "other",
});

vocabulary!(ReviewStatus {
    Unverified = "unverified",
    Verified = "verified",
    Disputed = "disputed",
});

vocabulary!(SubjectKind {
    Property = "property",
    Parcel = "parcel",
    Address = "address",
    Structure = "structure",
    Space = "space",
    Observation = "observation",
    Sale = "sale",
    Transfer = "transfer",
    Listing = "listing",
    Lease = "lease",
    RentObservation = "rent_observation",
    OperatingStatement = "operating_statement",
    Assessment = "assessment",
    Party = "party",
});

vocabulary!(ActorKind {
    User = "user",
    Import = "import",
    Mcp = "mcp",
    Rest = "rest",
    Sync = "sync",
    System = "system",
});

vocabulary!(OfferingType {
    ForSale = "for_sale",
    ForLease = "for_lease",
});

vocabulary!(SaleStatus {
    Closed = "closed",
    InContract = "in_contract",
    FellThrough = "fell_through",
});

vocabulary!(PriceBasis {
    Actual = "actual",
    Allocated = "allocated",
    PortfolioUnallocated = "portfolio_unallocated",
});

vocabulary!(StandardStatus {
    Active = "active",
    ActiveUnderContract = "active_under_contract",
    Pending = "pending",
    Closed = "closed",
    Canceled = "canceled",
    Expired = "expired",
    Withdrawn = "withdrawn",
    Hold = "hold",
    ComingSoon = "coming_soon",
});

vocabulary!(LeaseType {
    Gross = "gross",
    ModifiedGross = "modified_gross",
    TripleNet = "triple_net",
    Ground = "ground",
    Residential = "residential",
    Other = "other",
});

vocabulary!(TransactionType {
    New = "new",
    Renewal = "renewal",
    Expansion = "expansion",
    Sublease = "sublease",
    MonthToMonth = "month_to_month",
});

vocabulary!(RentBasis {
    Total = "total",
    PerSquareFoot = "per_square_foot",
    PerSquareMeter = "per_square_meter",
    PerAcre = "per_acre",
    PerHectare = "per_hectare",
    PerUnit = "per_unit",
    PerBedroom = "per_bedroom",
    PerKey = "per_key",
});

vocabulary!(RentPeriod {
    Month = "month",
    Year = "year",
    Week = "week",
    Day = "day",
});

vocabulary!(AreaRateBasis {
    Total = "total",
    PerSquareFoot = "per_square_foot",
    PerSquareMeter = "per_square_meter",
});

vocabulary!(MonthYear {
    Month = "month",
    Year = "year",
});

vocabulary!(GrossRentKind {
    Actual = "actual",
    Asking = "asking",
});

vocabulary!(StatementBasis {
    Actual = "actual",
    Budget = "budget",
    ProForma = "pro_forma",
    Stabilized = "stabilized",
    Projected = "projected",
    Other = "other",
});

vocabulary!(RateType {
    Asking = "asking",
    Effective = "effective",
    Contract = "contract",
});

vocabulary!(LeaseTermKind {
    BaseRent = "base_rent",
    Escalation = "escalation",
    Abatement = "abatement",
});

vocabulary!(EscalationType {
    FixedPercent = "fixed_percent",
    FixedAmount = "fixed_amount",
    ConsumerPriceIndex = "consumer_price_index",
    FairMarketValue = "fair_market_value",
});

vocabulary!(LineCategory {
    Income = "income",
    Expense = "expense",
    Capital = "capital",
    Other = "other",
});

vocabulary!(ComponentKind {
    RealProperty = "real_property",
    PersonalProperty = "personal_property",
    BusinessValue = "business_value",
    Concession = "concession",
    AssumedDebt = "assumed_debt",
    DeferredMaintenance = "deferred_maintenance",
    Other = "other",
});

vocabulary!(PartyKind {
    Person = "person",
    Organization = "organization",
});

vocabulary!(InstrumentType {
    WarrantyDeed = "warranty_deed",
    Quitclaim = "quitclaim",
    TrusteeDeed = "trustee_deed",
    TaxDeed = "tax_deed",
    Other = "other",
});

vocabulary!(ChangeOperation {
    Insert = "insert",
    Update = "update",
    Delete = "delete",
    Merge = "merge",
});

vocabulary!(LockerKind {
    Personal = "personal",
    Shared = "shared",
    Reference = "reference",
});

vocabulary!(DefaultAreaUnit {
    SquareFeet = "square_feet",
    SquareMeters = "square_meters",
});

vocabulary!(CaptureMethod {
    Feed = "feed",
    Scrape = "scrape",
    LanguageModelExtraction = "language_model_extraction",
    Manual = "manual",
    Bulk = "bulk",
    Import = "import",
});

vocabulary!(FeatureSubjectKind {
    Property = "property",
    Site = "site",
    Structure = "structure",
    Space = "space",
});

vocabulary!(CitationRole {
    Supporting = "supporting",
    Conflicting = "conflicting",
});

vocabulary!(VerificationStatus {
    Verified = "verified",
    Disputed = "disputed",
    UnableToVerify = "unable_to_verify",
});

vocabulary!(FieldValueType {
    Text = "text",
    Integer = "integer",
    Number = "number",
    Boolean = "boolean",
    Date = "date",
    Enum = "enum",
    Money = "money",
    Area = "area",
    Length = "length",
    Percent = "percent",
});
