use super::{
    AreaRange, Attributes, BasisAmount, GrossRent, IdentifierInput, InlineObservationInput,
    OnDuplicate, PartyInput, RangeRate, Rate, SourceReference, SpaceReference, StopRate,
    default_false, default_period_months, default_price_basis, default_sale_status,
};
use crate::{
    date::PartialDate,
    id::Id,
    money::{Currency, Money},
    units::Area,
    vocabulary::*,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewSale {
    /// Existing property identifier for the real estate described by this record.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Currency,
    /// Identifier of the registered transfer supporting this sale.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000002"), extend("x-source-labels" = ["Transfer id"]))]
    pub transfer_id: Option<Id>,
    /// Identifier of the listing associated with the sale.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000003"), extend("x-source-labels" = ["Listing id"]))]
    pub listing_id: Option<Id>,
    /// Identifier of the operating statement associated with the sale.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000004"), extend("x-source-labels" = ["Statement id"]))]
    pub statement_id: Option<Id>,
    /// Transaction state stated by the source, such as closed or in contract.
    #[serde(default = "default_sale_status")]
    #[schemars(example = serde_json::json!("closed"), extend("x-source-labels" = ["Status"]))]
    pub status: SaleStatus,
    /// Date when the parties signed the sale agreement.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-01-22"), extend("x-source-labels" = ["Purchase contract date", "PurchaseContractDate"]))]
    pub purchase_contract_date: Option<PartialDate>,
    /// Date when the sale closed, at the precision stated by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-03-14"), extend("x-source-labels" = ["Close date", "CloseDate"]))]
    pub close_date: Option<PartialDate>,
    /// Total consideration reported at closing in the record currency.
    #[serde(default)]
    #[schemars(example = serde_json::json!("12500000.00"), extend("x-source-labels" = ["Sale Price", "Sold Price", "Closed Price", "Consideration", "ClosePrice"]))]
    pub close_price: Option<Money>,
    /// Price stated in the signed sale agreement.
    #[serde(default)]
    #[schemars(example = serde_json::json!("12800000.00"), extend("x-source-labels" = ["Contract price"]))]
    pub contract_price: Option<Money>,
    /// Whether the price is actual, allocated, or unallocated across a portfolio.
    #[serde(default = "default_price_basis")]
    #[schemars(example = serde_json::json!("allocated"), extend("x-source-labels" = ["Price basis"]))]
    pub price_basis: PriceBasis,
    /// Reported disclosure status of the sale price.
    #[serde(default)]
    #[schemars(example = serde_json::json!("disclosed"), extend("x-source-labels" = ["Price disclosure"]))]
    pub price_disclosure: Option<String>,
    /// Reported transaction circumstances such as real estate owned or related party.
    #[serde(default)]
    #[schemars(example = serde_json::json!(["real_estate_owned"]), extend("x-source-labels" = ["Special listing conditions", "SpecialListingConditions"], "x-lookup" = "SpecialListingConditions"))]
    pub special_listing_conditions: Vec<LookupCode>,
    /// Property rights conveyed to the buyer as stated by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("leased_fee"), extend("x-source-labels" = ["Rights conveyed"]))]
    pub rights_conveyed: Option<String>,
    /// Share of the named rights conveyed, in percentage points.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100), example = serde_json::json!(100.0), extend("x-source-labels" = ["Interest percent"]))]
    pub interest_percent: Option<f64>,
    /// Kind of financing the buyer used to acquire the property.
    #[serde(default)]
    #[schemars(example = serde_json::json!(["conventional"]), extend("x-source-labels" = ["Buyer financing", "BuyerFinancing"], "x-lookup" = "BuyerFinancing"))]
    pub buyer_financing: Vec<LookupCode>,
    /// Monetary amount of seller concessions reported for the sale.
    #[serde(default)]
    #[schemars(example = serde_json::json!("75000.00"), extend("x-source-labels" = ["Concessions amount", "ConcessionsAmount"]))]
    pub concessions_amount: Option<Money>,
    /// Reported terms identifying what the seller concession covered.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Seller credit paid at closing"), extend("x-source-labels" = ["Concessions comments", "ConcessionsComments"]))]
    pub concessions_comments: Option<String>,
    /// In-place capitalization rate stated by the source in percentage points.
    #[serde(default)]
    #[schemars(example = serde_json::json!(6.5), extend("x-source-labels" = ["Capitalization rate percent", "CapRate"]))]
    pub capitalization_rate_percent: Option<f64>,
    /// In-place net operating income stated for the sale.
    #[serde(default)]
    #[schemars(example = serde_json::json!("812500.00"), extend("x-source-labels" = ["Net operating income"]))]
    pub net_operating_income: Option<Money>,
    /// Occupied share at the time of sale in percentage points.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100), example = serde_json::json!(96.0), extend("x-source-labels" = ["Occupancy percent"]))]
    pub occupancy_percent: Option<f64>,
    /// Gross rent reported at sale, with its period and actual or asking basis.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Gross rent"]))]
    pub gross_rent: Option<GrossRent>,
    /// Reported breakdown of the sale consideration or concessions by component.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Components"]))]
    pub components: Option<Vec<SaleComponentInput>>,
    /// Shared portfolio transaction when the sale covers multiple properties.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Portfolio"]))]
    pub portfolio: Option<PortfolioInput>,
    /// Property facts supported by this record, dated to the event if no separate date is given.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Observation"]))]
    pub observation: Option<InlineObservationInput>,
    /// Your own note about this record, such as how it was confirmed. Do not copy listing or marketing remarks from the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Closing date confirmed against recorded deed."), extend("x-source-labels" = ["Confirmation Note", "Intake Note"]))]
    pub remarks: Option<String>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(
        example = serde_json::json!([
            {"name": "Peachtree Holdings LLC", "kind": "organization", "role": "buyer", "interest_percent": 100.0},
            {"name": "Midtown Property Trust", "kind": "organization", "role": "seller", "interest_percent": 100.0}
        ]),
        extend("x-source-labels" = ["Parties", "Buyer", "Seller"])
    )]
    pub parties: Vec<PartyInput>,
    /// Registered sale attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"sale.weighted_average_lease_term_months": 57}), extend("x-source-labels" = ["Additional details"], "x-attributes-for" = "sale"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewLease {
    /// Existing property identifier for the real estate described by this record.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Currency,
    /// Principal suite, unit or other premises associated with this evidence.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Space"]))]
    pub space: Option<SpaceReference>,
    /// Whether the transaction was a new lease, renewal, expansion or sublease.
    #[serde(default)]
    #[schemars(example = serde_json::json!("new"), extend("x-source-labels" = ["Transaction type"]))]
    pub transaction_type: Option<TransactionType>,
    /// Expense structure stated in the lease or reported by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("triple_net"), extend("x-source-labels" = ["Lease type"]))]
    pub lease_type: Option<LeaseType>,
    /// Full date on which the lease was signed.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2024-12-05"), extend("x-source-labels" = ["Execution date", "CloseDate"], "x-day-precision" = true))]
    pub execution_date: Option<PartialDate>,
    /// Date the lease term began, at the reported precision.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-01"), extend("x-source-labels" = ["Commencement date"]))]
    pub commencement_date: Option<PartialDate>,
    /// Full date on which the lease term ends.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2031-12-31"), extend("x-source-labels" = ["Expiration date"], "x-day-precision" = true))]
    pub expiration_date: Option<PartialDate>,
    /// Number of months in the stated lease term.
    #[serde(default)]
    #[schemars(range(min = 1), example = serde_json::json!(84), extend("x-source-labels" = ["Term months", "LeaseTerm"]))]
    pub term_months: Option<i32>,
    /// Reported area covered by the lease, in the original unit.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"value": 12500, "unit": "square_feet"}), extend("x-source-labels" = ["Leased area"]))]
    pub leased_area: Option<Area>,
    /// Meaning of the stated area, such as rentable, usable or gross.
    #[serde(default)]
    #[schemars(example = serde_json::json!("rentable"), extend("x-source-labels" = ["Area basis"]))]
    pub area_basis: Option<String>,
    /// Starting rent quoted in the executed lease, with its basis and period.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Rent", "LeaseRate", "LeaseAmount", "ClosePrice"]))]
    pub rent: Option<Rate>,
    /// Effective rent stated by the source, using the starting rent basis and period.
    #[serde(default)]
    #[schemars(example = serde_json::json!("36.80"), extend("x-source-labels" = ["Effective rent"]))]
    pub effective_rent: Option<Money>,
    /// Number of free-rent months granted under the lease.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(4.0), extend("x-source-labels" = ["Free rent months"]))]
    pub free_rent_months: Option<f64>,
    /// Allowance for tenant improvements, quoted as a total or per area.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Tenant improvement allowance"]))]
    pub tenant_improvement_allowance: Option<BasisAmount>,
    /// Party responsible for paying the property taxes under the lease.
    #[serde(default)]
    #[schemars(example = serde_json::json!("tenant"), extend("x-source-labels" = ["Taxes paid by"]))]
    pub taxes_paid_by: Option<String>,
    /// Party responsible for paying the property insurance under the lease.
    #[serde(default)]
    #[schemars(example = serde_json::json!("tenant"), extend("x-source-labels" = ["Insurance paid by"]))]
    pub insurance_paid_by: Option<String>,
    /// Party responsible for the cost of maintaining common areas.
    #[serde(default)]
    #[schemars(example = serde_json::json!("tenant"), extend("x-source-labels" = ["Common area maintenance paid by"]))]
    pub common_area_maintenance_paid_by: Option<String>,
    /// Party responsible for paying utility costs under the lease.
    #[serde(default)]
    #[schemars(example = serde_json::json!("tenant"), extend("x-source-labels" = ["Utilities paid by"]))]
    pub utilities_paid_by: Option<String>,
    /// Expense threshold above which the tenant pays, with its basis and period.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Expense stop"]))]
    pub expense_stop: Option<StopRate>,
    /// Calendar year used as the baseline for operating expense pass-throughs.
    #[serde(default)]
    #[schemars(example = serde_json::json!(2025), extend("x-source-labels" = ["Base year"]))]
    pub base_year: Option<i32>,
    /// Base rent steps, escalations and abatements stated in the lease.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Terms"]))]
    pub terms: Option<Vec<LeaseTermInput>>,
    /// Property facts supported by this record, dated to the event if no separate date is given.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Observation"]))]
    pub observation: Option<InlineObservationInput>,
    /// Your own note about this record, such as how it was confirmed. Do not copy listing or marketing remarks from the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Commencement month confirmed against the signed lease."), extend("x-source-labels" = ["Confirmation Note", "Intake Note"]))]
    pub remarks: Option<String>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parties"]))]
    pub parties: Vec<PartyInput>,
    /// Registered lease attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({"lease.furnished": true}), extend("x-source-labels" = ["Additional details"], "x-attributes-for" = "lease"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewListing {
    /// Existing property identifier for the real estate described by this record.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Currency,
    /// Principal suite, unit or other premises associated with this evidence.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Space"]))]
    pub space: Option<SpaceReference>,
    /// Indicates whether the property is offered for sale or for lease.
    #[schemars(example = serde_json::json!("for_lease"), extend("x-source-labels" = ["Offering type"]))]
    pub offering_type: OfferingType,
    /// Standardized listing status corresponding to the source’s status.
    #[schemars(example = serde_json::json!("active"), extend("x-source-labels" = ["Standard status", "StandardStatus"], "x-lookup" = "StandardStatus"))]
    pub standard_status: StandardStatus,
    /// Raw listing status label exactly as supplied by the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("ACT"), extend("x-source-labels" = ["Mls status", "MlsStatus"]))]
    pub mls_status: Option<String>,
    /// Date the listing first went on market, at the source’s precision.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-01"), extend("x-source-labels" = ["On market date", "OnMarketDate"]))]
    pub on_market_date: Option<PartialDate>,
    /// Full date the seller or landlord signed the listing agreement.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2024-12-15"), extend("x-source-labels" = ["Listing contract date", "ListingContractDate"], "x-day-precision" = true))]
    pub listing_contract_date: Option<PartialDate>,
    /// Full date the parties signed a sale agreement for the listed property.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-03-01"), extend("x-source-labels" = ["Purchase contract date", "PurchaseContractDate"], "x-day-precision" = true))]
    pub purchase_contract_date: Option<PartialDate>,
    /// Full date the listing was removed from the market.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-04-01"), extend("x-source-labels" = ["Off market date", "OffMarketDate"], "x-day-precision" = true))]
    pub off_market_date: Option<PartialDate>,
    /// Full date on which the listed property or premises becomes available.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-05-01"), extend("x-source-labels" = ["Available date"], "x-day-precision" = true))]
    pub available_date: Option<PartialDate>,
    /// Original asking sale price when the property was first listed.
    #[serde(default)]
    #[schemars(example = serde_json::json!("13500000.00"), extend("x-source-labels" = ["Original list price", "OriginalListPrice"]))]
    pub original_list_price: Option<Money>,
    /// Asking sale price at the time represented by this listing.
    #[serde(default)]
    #[schemars(example = serde_json::json!("13000000.00"), extend("x-source-labels" = ["List price", "ListPrice"]))]
    pub list_price: Option<Money>,
    /// Quoted asking rent or rent range with the reported basis and period.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Asking rent", "ListPrice"]))]
    pub asking_rent: Option<RangeRate>,
    /// Expense structure offered to prospective tenants in the listing.
    #[serde(default)]
    #[schemars(example = serde_json::json!("triple_net"), extend("x-source-labels" = ["Lease type offered"]))]
    pub lease_type_offered: Option<LeaseType>,
    /// Available premises area or area range in the source’s original unit.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Available area"]))]
    pub available_area: Option<AreaRange>,
    /// Days on market for this listing as reported by the source.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(42), extend("x-source-labels" = ["Days on market", "DaysOnMarket"]))]
    pub days_on_market: Option<i32>,
    /// Cumulative days on market across listings as reported by the source.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(72), extend("x-source-labels" = ["Cumulative days on market", "CumulativeDaysOnMarket"]))]
    pub cumulative_days_on_market: Option<i32>,
    /// Recorded changes to the listing’s status, sale price or asking rent.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Events"]))]
    pub events: Option<Vec<ListingEventInput>>,
    /// Identifiers issued specifically for this listing by its source system.
    #[serde(default)]
    #[schemars(
        example = serde_json::json!([
            {"scheme": "reso_listing_key", "namespace": "metro-listing-service", "value": "204717"},
            {"scheme": "reso_listing_id", "namespace": "metro-listing-service", "value": "CL-250321"}
        ]),
        extend("x-source-labels" = ["Listing Identifiers", "ListingId", "ListingKey"]))]
    pub identifiers: Vec<IdentifierInput>,
    /// Property facts supported by this record, dated to the event if no separate date is given.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Observation"]))]
    pub observation: Option<InlineObservationInput>,
    /// Your own note about this record, such as how it was confirmed. Do not copy listing or marketing remarks from the source.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Asking rent range confirmed with the listing broker."), extend("x-source-labels" = ["Confirmation Note", "Intake Note"]))]
    pub remarks: Option<String>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parties"]))]
    pub parties: Vec<PartyInput>,
    /// Registered listing attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({}), extend("x-source-labels" = ["Additional Details"], "x-attributes-for" = "listing"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewRentObservation {
    /// Existing property identifier for the real estate described by this record.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Currency,
    /// Principal suite, unit or other premises associated with this evidence.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Space"]))]
    pub space: Option<SpaceReference>,
    /// Full date on which the source observed the quoted rent.
    #[schemars(example = serde_json::json!("2025-02-11"), extend("x-source-labels" = ["Observed date"], "x-day-precision" = true))]
    pub observed_date: PartialDate,
    /// Source label for the rental unit or premises type surveyed.
    #[schemars(example = serde_json::json!("2BR/2BA"), extend("x-source-labels" = ["Unit type"]))]
    pub unit_type: String,
    /// Reported number of bedrooms in the surveyed unit type.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bedrooms total", "UnitTypeBedsTotal"]))]
    pub bedrooms_total: Option<i32>,
    /// Reported number of full bathrooms in the surveyed unit type.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(2), extend("x-source-labels" = ["Bathrooms full"]))]
    pub bathrooms_full: Option<i32>,
    /// Reported number of three-quarter bathrooms in the surveyed unit type.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms three quarter"]))]
    pub bathrooms_three_quarter: Option<i32>,
    /// Reported number of half bathrooms in the surveyed unit type.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(1), extend("x-source-labels" = ["Bathrooms half"]))]
    pub bathrooms_half: Option<i32>,
    /// Area or area range for the surveyed unit type, in the original unit.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Unit area"]))]
    pub unit_area: Option<AreaRange>,
    /// Total number of units of this type reported by the survey source.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(24), extend("x-source-labels" = ["Unit count", "UnitTypeUnitsTotal"]))]
    pub unit_count: Option<i32>,
    /// Number of units of this type available on the observation date.
    #[serde(default)]
    #[schemars(range(min = 0), example = serde_json::json!(3), extend("x-source-labels" = ["Units available"]))]
    pub units_available: Option<i32>,
    /// Quoted rent or rent range with the reported basis and time period.
    #[schemars(
        example = serde_json::json!({"amount": "2150.00", "maximum": "2375.00", "basis": "per_unit", "period": "month"}),
        extend("x-source-labels" = ["Quoted Rent", "Rate", "UnitTypeActualRent"])
    )]
    pub rate: RangeRate,
    /// Whether the source reported an asking, effective or contract rent.
    #[schemars(example = serde_json::json!("asking"), extend("x-source-labels" = ["Rate type"]))]
    pub rate_type: RateType,
    /// Factual note describing concessions included in the rent quote.
    #[serde(default)]
    #[schemars(example = serde_json::json!("One month free on twelve-month terms"), extend("x-source-labels" = ["Concessions note"]))]
    pub concessions_note: Option<String>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parties"]))]
    pub parties: Vec<PartyInput>,
    /// Registered rent observation attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({}), extend("x-source-labels" = ["Additional Details"], "x-attributes-for" = "rent_observation"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewOperatingStatement {
    /// Existing property identifier for the real estate described by this record.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Currency,
    /// Full date on which the statement reporting period began.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2024-07-01"), extend("x-source-labels" = ["Period start date"], "x-day-precision" = true))]
    pub period_start_date: Option<PartialDate>,
    /// Full date on which the statement reporting period ended.
    #[schemars(example = serde_json::json!("2024-12-31"), extend("x-source-labels" = ["Period end date"], "x-day-precision" = true))]
    pub period_end_date: PartialDate,
    /// Number of months actually covered by the statement.
    #[serde(default = "default_period_months")]
    #[schemars(range(min = 1), example = serde_json::json!(6), extend("x-source-labels" = ["Period months"]))]
    pub period_months: i32,
    /// Whether the reported amounts were scaled to an annual basis.
    #[serde(default = "default_false")]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Is annualized"]))]
    pub is_annualized: bool,
    /// Basis shown on the statement, such as actual, budget or projected.
    #[schemars(example = serde_json::json!("actual"), extend("x-source-labels" = ["Basis"]))]
    pub basis: StatementBasis,
    /// Potential property income before vacancy and collection losses.
    #[serde(default)]
    #[schemars(example = serde_json::json!("1240000.00"), extend("x-source-labels" = ["Potential gross income"]))]
    pub potential_gross_income: Option<Money>,
    /// Reported income lost to vacancy and collection losses.
    #[serde(default)]
    #[schemars(example = serde_json::json!("60000.00"), extend("x-source-labels" = ["Vacancy loss"]))]
    pub vacancy_loss: Option<Money>,
    /// Reported rate of vacancy and collection loss in percentage points.
    #[serde(default)]
    #[schemars(example = serde_json::json!(4.8), extend("x-source-labels" = ["Vacancy percent"]))]
    pub vacancy_percent: Option<f64>,
    /// Reported gross income after vacancy and other reported adjustments.
    #[serde(default)]
    #[schemars(example = serde_json::json!("1180000.00"), extend("x-source-labels" = ["Effective gross income"]))]
    pub effective_gross_income: Option<Money>,
    /// Total operating expenses shown in the source statement.
    #[serde(default)]
    #[schemars(example = serde_json::json!("367500.00"), extend("x-source-labels" = ["Operating expenses"]))]
    pub operating_expenses: Option<Money>,
    /// Net operating income shown in the statement for this period.
    #[serde(default)]
    #[schemars(example = serde_json::json!("812500.00"), extend("x-source-labels" = ["Net operating income"]))]
    pub net_operating_income: Option<Money>,
    /// Expense reimbursements collected or reported from tenants.
    #[serde(default)]
    #[schemars(example = serde_json::json!("85000.00"), extend("x-source-labels" = ["Reimbursements"]))]
    pub reimbursements: Option<Money>,
    /// Reserve amount reported for replacements or other future costs.
    #[serde(default)]
    #[schemars(example = serde_json::json!("25000.00"), extend("x-source-labels" = ["Reserves"]))]
    pub reserves: Option<Money>,
    /// Capital expenditures reported separately for the statement period.
    #[serde(default)]
    #[schemars(example = serde_json::json!("85000.00"), extend("x-source-labels" = ["Capital expenditures"]))]
    pub capital_expenditures: Option<Money>,
    /// Whether the source included reserves in reported operating expenses.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reserves in operating expenses"]))]
    pub reserves_in_operating_expenses: Option<bool>,
    /// Detailed income, expense and capital lines from the statement.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Lines"]))]
    pub lines: Option<Vec<StatementLineInput>>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parties"]))]
    pub parties: Vec<PartyInput>,
    /// Registered operating statement attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({}), extend("x-source-labels" = ["Additional Details"], "x-attributes-for" = "operating_statement"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewTransfer {
    /// Existing property identifier for the real estate described by this record.
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Id,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[serde(default)]
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Option<Currency>,
    /// Identifier of the existing parcel named in the recorded instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000005"), extend("x-source-labels" = ["Parcel id"]))]
    pub parcel_id: Option<Id>,
    /// Code of the jurisdiction that recorded the instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("US-GA/13121"), extend("x-source-labels" = ["Jurisdiction code"]))]
    pub jurisdiction_code: Option<String>,
    /// Type of recorded instrument stated in the public record.
    #[schemars(example = serde_json::json!("warranty_deed"), extend("x-source-labels" = ["Instrument type"]))]
    pub instrument_type: InstrumentType,
    /// Full date written on the instrument itself.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-03-14"), extend("x-source-labels" = ["Instrument date"], "x-day-precision" = true))]
    pub instrument_date: Option<PartialDate>,
    /// Full date on which the authority recorded the instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-03-18"), extend("x-source-labels" = ["Recorded date"], "x-day-precision" = true))]
    pub recorded_date: Option<PartialDate>,
    /// Recording number assigned to the instrument by the authority.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-0045123"), extend("x-source-labels" = ["Document number"]))]
    pub document_number: Option<String>,
    /// Book identifier used to locate the recorded instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("80422"), extend("x-source-labels" = ["Book"]))]
    pub book: Option<String>,
    /// Page identifier used to locate the recorded instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("155"), extend("x-source-labels" = ["Page"]))]
    pub page: Option<String>,
    /// Consideration disclosed on the instrument or transfer record.
    #[serde(default)]
    #[schemars(example = serde_json::json!("12500000.00"), extend("x-source-labels" = ["Consideration"]))]
    pub consideration: Option<Money>,
    /// Transfer tax stated for this recorded instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("12500.00"), extend("x-source-labels" = ["Transfer tax"]))]
    pub transfer_tax: Option<Money>,
    /// Indicates whether the recorder published a consideration amount.
    #[serde(default)]
    #[schemars(example = serde_json::json!("disclosed"), extend("x-source-labels" = ["Price disclosure"]))]
    pub price_disclosure: Option<String>,
    /// Nature of the property interest stated in the instrument.
    #[serde(default)]
    #[schemars(example = serde_json::json!("fee_simple"), extend("x-source-labels" = ["Interest conveyed"]))]
    pub interest_conveyed: Option<String>,
    /// Portion of the interest conveyed in percentage points.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100), example = serde_json::json!(100.0), extend("x-source-labels" = ["Interest percent"]))]
    pub interest_percent: Option<f64>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parties"]))]
    pub parties: Vec<PartyInput>,
    /// Registered transfer attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({}), extend("x-source-labels" = ["Additional Details"], "x-attributes-for" = "transfer"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewAssessment {
    /// Existing property identifier for the real estate described by this record.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000000"), extend("x-source-labels" = ["Property id"]))]
    pub property_id: Option<Id>,
    /// Source document and passage that support the recorded facts.
    #[schemars(extend("x-source-labels" = ["Source"]))]
    pub source: SourceReference,
    /// Caller-provided reference returned with the corresponding intake result.
    #[serde(default)]
    #[schemars(example = serde_json::json!("extract-row-14"), extend("x-source-labels" = ["Client reference"]))]
    pub client_reference: Option<String>,
    /// Action to take when this record matches existing evidence.
    #[serde(default)]
    #[schemars(example = serde_json::json!("create"), extend("x-source-labels" = ["On duplicate"]))]
    pub on_duplicate: Option<OnDuplicate>,
    /// Last known revision of the existing record when updating it.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Revision"]))]
    pub revision: Option<i32>,
    /// Whether to return the record to unverified during an update.
    #[serde(default)]
    #[schemars(example = serde_json::json!(true), extend("x-source-labels" = ["Reset review"]))]
    pub reset_review: Option<bool>,
    /// Three-letter currency code for monetary amounts in this record.
    #[schemars(example = serde_json::json!("USD"), extend("x-source-labels" = ["Currency"]))]
    pub currency: Currency,
    /// Identifier of the existing parcel named in the assessment.
    #[serde(default)]
    #[schemars(example = serde_json::json!("018f7462-33cf-7c00-8000-000000000005"), extend("x-source-labels" = ["Parcel id"]))]
    pub parcel_id: Option<Id>,
    /// Tax year printed on the assessment or tax bill.
    #[schemars(range(min = 0, max = 9999), example = serde_json::json!(2025), extend("x-source-labels" = ["Tax year", "TaxYear"]))]
    pub tax_year: i32,
    /// Authority responsible for the assessment or tax bill.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Fulton County"), extend("x-source-labels" = ["Taxing authority"]))]
    pub taxing_authority: Option<String>,
    /// Type of assessment roll on which the property appears.
    #[serde(default)]
    #[schemars(example = serde_json::json!("annual"), extend("x-source-labels" = ["Roll type"]))]
    pub roll_type: Option<String>,
    /// Full date on which the assessment coverage period began.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-01-01"), extend("x-source-labels" = ["Period start date"], "x-day-precision" = true))]
    pub period_start_date: Option<PartialDate>,
    /// Full date on which the assessment coverage period ended.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-12-31"), extend("x-source-labels" = ["Period end date"], "x-day-precision" = true))]
    pub period_end_date: Option<PartialDate>,
    /// Assessed value assigned to land by the taxing authority.
    #[serde(default)]
    #[schemars(example = serde_json::json!("800000.00"), extend("x-source-labels" = ["Assessed land"]))]
    pub assessed_land: Option<Money>,
    /// Assessed value assigned to improvements by the taxing authority.
    #[serde(default)]
    #[schemars(example = serde_json::json!("3200000.00"), extend("x-source-labels" = ["Assessed improvement"]))]
    pub assessed_improvement: Option<Money>,
    /// Total assessed value as printed by the taxing authority.
    #[serde(default)]
    #[schemars(example = serde_json::json!("4000000.00"), extend("x-source-labels" = ["Assessed total", "TaxAssessedValue"]))]
    pub assessed_total: Option<Money>,
    /// Market value figure published by the taxing authority on the assessment.
    #[serde(default)]
    #[schemars(example = serde_json::json!("10000000.00"), extend("x-source-labels" = ["Market total"]))]
    pub market_total: Option<Money>,
    /// Value subject to tax after applicable exemptions or adjustments.
    #[serde(default)]
    #[schemars(example = serde_json::json!("3980000.00"), extend("x-source-labels" = ["Taxable amount"]))]
    pub taxable_amount: Option<Money>,
    /// Tax amount stated on the assessment or bill for the period.
    #[serde(default)]
    #[schemars(example = serde_json::json!("43800.00"), extend("x-source-labels" = ["Tax amount", "TaxAnnualAmount"]))]
    pub tax_amount: Option<Money>,
    /// Named parties and the role each has in this record.
    #[serde(default)]
    #[schemars(extend("x-source-labels" = ["Parties"]))]
    pub parties: Vec<PartyInput>,
    /// Registered assessment attributes and their source values.
    #[serde(default)]
    #[schemars(example = serde_json::json!({}), extend("x-source-labels" = ["Additional Details"], "x-attributes-for" = "assessment"))]
    pub attributes: Attributes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeaseTermInput {
    /// Specifies a base rent step, an escalation rule or an abatement.
    #[schemars(example = serde_json::json!("base_rent"), extend("x-source-labels" = ["Kind"]))]
    pub kind: LeaseTermKind,
    /// Full date the term starts when described by calendar date.
    #[serde(default)]
    #[schemars(example = serde_json::json!("2025-01-01"), extend("x-source-labels" = ["From date"], "x-day-precision" = true))]
    pub from_date: Option<PartialDate>,
    /// Lease month when the term starts, counted from commencement.
    #[serde(default)]
    #[schemars(example = serde_json::json!(13), extend("x-source-labels" = ["From month"]))]
    pub from_month: Option<i32>,
    /// Last lease month covered by this term when reported.
    #[serde(default)]
    #[schemars(example = serde_json::json!(24), extend("x-source-labels" = ["To month"]))]
    pub to_month: Option<i32>,
    /// Rent for this step, using the lease’s starting rent basis and period.
    #[serde(default)]
    #[schemars(example = serde_json::json!("38.50"), extend("x-source-labels" = ["Rent"]))]
    pub rent: Option<Money>,
    /// Mechanism specified for calculating periodic rent increases.
    #[serde(default)]
    #[schemars(example = serde_json::json!("fixed_percent"), extend("x-source-labels" = ["Escalation type"]))]
    pub escalation_type: Option<EscalationType>,
    /// Fixed escalation rate in percentage points when specified.
    #[serde(default)]
    #[schemars(example = serde_json::json!(3.0), extend("x-source-labels" = ["Escalation percent"]))]
    pub escalation_percent: Option<f64>,
    /// Fixed currency increase stated for an escalation.
    #[serde(default)]
    #[schemars(example = serde_json::json!("1.25"), extend("x-source-labels" = ["Escalation amount"]))]
    pub escalation_amount: Option<Money>,
    /// Number of months between successive escalation adjustments.
    #[serde(default)]
    #[schemars(range(min = 1), example = serde_json::json!(12), extend("x-source-labels" = ["Interval months"]))]
    pub interval_months: Option<i32>,
    /// Name of the index referenced in the escalation clause.
    #[serde(default)]
    #[schemars(example = serde_json::json!("CPI-U"), extend("x-source-labels" = ["Index name"]))]
    pub index_name: Option<String>,
    /// Minimum permitted escalation in percentage points.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1.0), extend("x-source-labels" = ["Floor percent"]))]
    pub floor_percent: Option<f64>,
    /// Maximum permitted escalation in percentage points.
    #[serde(default)]
    #[schemars(example = serde_json::json!(5.0), extend("x-source-labels" = ["Ceiling percent"]))]
    pub ceiling_percent: Option<f64>,
    /// Share of rent abated under this term in percentage points.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100), example = serde_json::json!(50.0), extend("x-source-labels" = ["Abatement percent"]))]
    pub abatement_percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PortfolioInput {
    /// Shared source reference that identifies the whole portfolio transaction.
    #[schemars(example = serde_json::json!("portfolio-midtown-2025-03"), extend("x-source-labels" = ["Reference"]))]
    pub reference: String,
    /// Portfolio name used by the source for the combined transaction.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Midtown Medical Portfolio"), extend("x-source-labels" = ["Name"]))]
    pub name: Option<String>,
    /// Reported consideration for the whole portfolio in the sale currency.
    #[serde(default)]
    #[schemars(example = serde_json::json!("37500000.00"), extend("x-source-labels" = ["Total price"]))]
    pub total_price: Option<Money>,
    /// Number of properties included in the portfolio transaction.
    #[serde(default)]
    #[schemars(range(min = 1), example = serde_json::json!(3), extend("x-source-labels" = ["Property count"]))]
    pub property_count: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaleComponentInput {
    /// Identifies the reported component of the total consideration.
    #[schemars(example = serde_json::json!("real_property"), extend("x-source-labels" = ["Kind"]))]
    pub kind: ComponentKind,
    /// Reported amount of this component in the sale currency.
    #[schemars(example = serde_json::json!("12350000.00"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Source description identifying what this sale component covers.
    #[serde(default)]
    #[schemars(example = serde_json::json!("Allocated land and building value"), extend("x-source-labels" = ["Description"]))]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListingEventInput {
    /// Full date the listing history shows this event took place.
    #[schemars(example = serde_json::json!("2025-02-01"), extend("x-source-labels" = ["Event date", "PriceChangeTimestamp", "WithdrawnDate", "CancellationDate", "BackOnMarketDate", "ContractStatusChangeDate"], "x-day-precision" = true))]
    pub event_date: PartialDate,
    /// Standardized listing status recorded for this event, when present.
    #[serde(default)]
    #[schemars(example = serde_json::json!("pending"), extend("x-source-labels" = ["Standard status"], "x-lookup" = "StandardStatus"))]
    pub standard_status: Option<StandardStatus>,
    /// Asking sale price reported at the time of this event.
    #[serde(default)]
    #[schemars(example = serde_json::json!("13000000.00"), extend("x-source-labels" = ["List price", "PreviousListPrice"]))]
    pub list_price: Option<Money>,
    /// Asking rent reported for the event, using the listing’s basis and period.
    #[serde(default)]
    #[schemars(example = serde_json::json!("39.50"), extend("x-source-labels" = ["Rent", "OriginalListPrice", "PreviousListPrice"]))]
    pub rent: Option<Money>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatementLineInput {
    /// Grouping for this line as income, expense, capital or other.
    #[schemars(example = serde_json::json!("expense"), extend("x-source-labels" = ["Category"]))]
    pub category: LineCategory,
    /// Chart-of-accounts code when the reported line has been mapped.
    #[serde(default)]
    #[schemars(example = serde_json::json!("property_insurance"), extend("x-source-labels" = ["Code"]))]
    pub code: Option<String>,
    /// Line title or item description as it appears in the statement.
    #[schemars(example = serde_json::json!("Property insurance"), extend("x-source-labels" = ["Label"]))]
    pub label: String,
    /// Reported amount of the individual line in the statement currency.
    #[schemars(example = serde_json::json!("18000.00"), extend("x-source-labels" = ["Amount"]))]
    pub amount: Money,
    /// Order of this line within the source statement.
    #[serde(default)]
    #[schemars(example = serde_json::json!(1), extend("x-source-labels" = ["Sort order"]))]
    pub sort_order: i32,
}
