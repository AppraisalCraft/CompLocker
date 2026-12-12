use crate::{
    money::Money,
    units::AreaUnit,
    vocabulary::{AreaRateBasis, GrossRentKind, LookupCode, MonthYear, RentBasis, RentPeriod},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "rate"))]
pub struct Rate {
    /// Reported amount in the record currency as a decimal string.
    #[schemars(example = serde_json::json!("38.50"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Denominator used to quote the rent.
    #[schemars(example = serde_json::json!("per_square_foot"), extend("x-source-labels" = ["Rent Basis", "Rent Units", "LeaseRateUnit"]))]
    pub basis: RentBasis,
    /// Time interval covered by the quoted rent.
    #[schemars(example = serde_json::json!("year"), extend("x-source-labels" = ["Rent Period", "Rent Frequency", "LeaseRateFrequency", "LeaseAmountFrequency"]))]
    pub period: RentPeriod,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "stop_rate"))]
pub struct StopRate {
    /// Reported amount in the record currency as a decimal string.
    #[schemars(example = serde_json::json!("38.50"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Indicates whether the amount is a total or per area unit.
    #[schemars(example = serde_json::json!("per_square_foot"), extend("x-source-labels" = ["Amount Basis", "Area Basis"]))]
    pub basis: AreaRateBasis,
    /// Indicates whether the amount covers a month or year.
    #[schemars(example = serde_json::json!("year"), extend("x-source-labels" = ["Period", "Frequency"]))]
    pub period: MonthYear,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "range_rate"))]
pub struct RangeRate {
    /// Reported amount in the record currency as a decimal string.
    #[schemars(example = serde_json::json!("38.50"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Upper quoted rate when the source reports a rent range.
    #[serde(default)]
    #[schemars(example = serde_json::json!("42.00"), extend("x-source-labels" = ["Maximum Rent", "High Rent"]))]
    pub maximum: Option<Money>,
    /// Denominator used to quote the rent.
    #[schemars(example = serde_json::json!("per_square_foot"), extend("x-source-labels" = ["Rent Basis", "Rent Units", "LeaseRateUnit"]))]
    pub basis: RentBasis,
    /// Time interval covered by the quoted rent.
    #[schemars(example = serde_json::json!("year"), extend("x-source-labels" = ["Rent Period", "Rent Frequency", "LeaseRateFrequency", "LeaseAmountFrequency"]))]
    pub period: RentPeriod,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "area_range"))]
pub struct AreaRange {
    /// Lower end of the reported area range or the single area figure.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(12500.0), extend("x-source-labels" = ["Minimum"]))]
    pub minimum: Option<f64>,
    /// Upper end of the area range when the source quotes one.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(15500.0), extend("x-source-labels" = ["Maximum"]))]
    pub maximum: Option<f64>,
    /// Reported area unit shared by both endpoints of the range.
    #[schemars(example = serde_json::json!("square_feet"), extend("x-source-labels" = ["Unit"], "x-unit" = "AreaUnit"))]
    pub unit: AreaUnit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "basis_amount"))]
pub struct BasisAmount {
    /// Reported amount in the record currency as a decimal string.
    #[schemars(example = serde_json::json!("38.50"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Indicates whether the amount is a total or per area unit.
    #[schemars(example = serde_json::json!("per_square_foot"), extend("x-source-labels" = ["Amount Basis", "Area Basis"]))]
    pub basis: AreaRateBasis,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "fee_amount"))]
pub struct FeeAmount {
    /// Charge per billing period in the observation currency.
    #[schemars(example = serde_json::json!("450.00"), extend("x-source-labels" = ["Association Fee", "HOA Dues", "AssociationFee"]))]
    pub amount: Money,
    /// Billing frequency stated for the association charge.
    #[schemars(example = serde_json::json!("monthly"), extend("x-source-labels" = ["Association Fee Frequency", "Billing Frequency", "AssociationFeeFrequency"], "x-lookup" = "FeeFrequency"))]
    pub frequency: LookupCode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-kind" = "gross_rent"))]
pub struct GrossRent {
    /// Gross rent reported at sale for the stated period.
    #[schemars(example = serde_json::json!("1250000.00"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Indicates whether the amount covers a month or year.
    #[schemars(example = serde_json::json!("year"), extend("x-source-labels" = ["Period", "Frequency"]))]
    pub period: MonthYear,
    /// Whether the source reports actual or asking gross rent.
    #[schemars(example = serde_json::json!("actual"), extend("x-source-labels" = ["Kind"]))]
    pub kind: GrossRentKind,
}
