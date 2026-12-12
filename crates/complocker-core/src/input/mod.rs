pub mod amounts;
mod constructors;
pub mod evidence;
pub mod observation;
pub mod property;

pub use crate::address::AddressInput;
pub use amounts::*;
pub use evidence::*;
pub use observation::*;
pub use property::*;

use crate::{
    id::Id,
    problem::{Problem, ProblemCode},
    vocabulary::{PartyKind, PriceBasis, SaleStatus, vocabulary},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub type Attributes = std::collections::BTreeMap<String, Value>;

vocabulary!(Kind {
    Document = "document",
    Property = "property",
    Observation = "observation",
    Sale = "sale",
    Lease = "lease",
    Listing = "listing",
    RentObservation = "rent_observation",
    OperatingStatement = "operating_statement",
    Transfer = "transfer",
    Assessment = "assessment",
});

pub const ALL_KINDS: [Kind; 10] = [
    Kind::Document,
    Kind::Property,
    Kind::Observation,
    Kind::Sale,
    Kind::Lease,
    Kind::Listing,
    Kind::RentObservation,
    Kind::OperatingStatement,
    Kind::Transfer,
    Kind::Assessment,
];

vocabulary!(OnDuplicate { Skip = "skip", Update = "update", Create = "create" });

/// A record accepted by the CompLocker intake interface.
pub trait Input: Serialize + DeserializeOwned + JsonSchema {
    const KIND: Kind;

    /// Complete example using values from the input schema.
    fn example() -> Self;

    /// Check typed values and cross-field rules. Problem paths are relative to the record.
    fn check(&self) -> Vec<Problem>;
}

fn default_space_kind() -> Option<String> {
    Some(default_suite())
}
fn default_suite() -> String {
    "suite".into()
}
fn default_ordinal() -> i32 {
    1
}
fn default_period_months() -> i32 {
    12
}
fn default_false() -> bool {
    false
}
fn default_price_basis() -> PriceBasis {
    PriceBasis::Actual
}
fn default_sale_status() -> SaleStatus {
    SaleStatus::Closed
}

pub(crate) fn field_path(parent: &str, field: &str) -> String {
    if parent.is_empty() {
        field.into()
    } else {
        format!("{parent}.{field}")
    }
}

pub(crate) fn problem(code: ProblemCode, path: &str, message: &str) -> Problem {
    Problem {
        code,
        path: path.into(),
        message: message.into(),
        expected: None,
        received: None,
        hint: None,
    }
}

mod checks;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceReference {
    /// Identifier returned when the cited source document was registered.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Source Record ID", "Document ID"]))]
    pub source_record_id: Id,
    /// Location of the supporting fact within the cited document.
    #[serde(default)]
    #[schemars(example = serde_json::json!("p. 3, table 1"), extend("x-source-labels" = ["Page", "Spreadsheet Row", "Source Locator"]))]
    pub locator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartyInput {
    /// Reported name of the person or organization involved in this record.
    #[schemars(example = serde_json::json!("Peachtree Holdings LLC"), extend("x-source-labels" = ["Name"]))]
    pub name: String,
    /// Identifies whether the named party is a person or organization.
    #[schemars(example = serde_json::json!("organization"), extend("x-source-labels" = ["Kind"]))]
    pub kind: PartyKind,
    /// Role stated for the party, such as buyer, tenant or grantor.
    #[schemars(example = serde_json::json!("buyer"), extend("x-source-labels" = ["Role"]))]
    pub role: String,
    /// Ownership interest stated for this party in percentage points.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100), example = serde_json::json!(75.0), extend("x-source-labels" = ["Interest percent"]))]
    pub interest_percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpaceReference {
    /// Suite, unit or other premises identifier used by the source.
    #[schemars(example = serde_json::json!("1400"), extend("x-source-labels" = ["Identifier"]))]
    pub identifier: String,
    /// Type of premises associated with this record, such as suite or pad.
    #[serde(default = "default_space_kind")]
    #[schemars(example = serde_json::json!("suite"), extend("x-source-labels" = ["Kind"]))]
    pub kind: Option<String>,
}

#[cfg(test)]
mod constructor_tests {
    use super::*;
    use crate::{catalog::Catalog, validate::validate, vocabulary::*};

    fn check_schema<T: Input>(input: &T) {
        let value = serde_json::to_value(input).unwrap();
        let problems = validate(T::KIND, &value, "", Catalog::builtin());
        assert!(problems.is_empty(), "{:?}: {problems:?}", T::KIND);
    }

    #[test]
    fn constructors_supply_required_fields() -> Result<(), Box<dyn std::error::Error>> {
        let property: Id = "018f7462-33cf-7c00-8000-000000000001".parse()?;
        let source = SourceReference::record("018f7462-33cf-7c00-8000-000000000000".parse()?);
        let currency: crate::money::Currency = "USD".parse()?;
        let date: crate::date::PartialDate = "2025-03-14".parse()?;
        check_schema(&NewDocument::new(
            "sales.pdf",
            "broker",
            "Example Brokerage",
        ));
        check_schema(&PropertyInput::at_address("500 Main St"));
        let mut sale = NewSale::new(property, source.clone(), currency.clone());
        // A date is optional in the schema, but required for the default closed status.
        check_schema(&sale);
        let problems = sale.check();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].code, ProblemCode::MissingRequired);
        assert_eq!(problems[0].path, "close_date");
        sale.close_date = Some(date);
        assert!(sale.check().is_empty());
        check_schema(&NewLease::new(property, source.clone(), currency.clone()));
        check_schema(&NewListing::new(
            property,
            source.clone(),
            currency.clone(),
            OfferingType::ForSale,
            StandardStatus::Active,
        ));
        let rate = RangeRate {
            amount: "1200".parse()?,
            maximum: None,
            basis: RentBasis::Total,
            period: RentPeriod::Month,
        };
        check_schema(&NewRentObservation::new(
            property,
            source.clone(),
            currency.clone(),
            date,
            "2BR",
            rate,
            RateType::Asking,
        ));
        check_schema(&NewOperatingStatement::new(
            property,
            source.clone(),
            currency.clone(),
            date,
            12,
            StatementBasis::Actual,
        ));
        check_schema(&NewTransfer::new(
            property,
            source.clone(),
            InstrumentType::WarrantyDeed,
        ));
        let mut assessment = NewAssessment::new(source.clone(), currency, 2025);
        assessment.property_id = Some(property);
        check_schema(&assessment);
        check_schema(&ObservationInput::new(
            property,
            source,
            date,
            Method::Inspection,
        ));
        Ok(())
    }
}
