use super::*;
use crate::{
    date::PartialDate,
    money::{Currency, Money},
    vocabulary::{InstrumentType, Method, OfferingType, RateType, StandardStatus, StatementBasis},
};

impl std::str::FromStr for Money {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        Self::parse(text)
    }
}

impl std::str::FromStr for Currency {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        Self::parse(text)
    }
}

impl std::str::FromStr for PartialDate {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        Self::parse(text)
    }
}

impl std::str::FromStr for Id {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        Self::parse(text)
    }
}

impl SourceReference {
    /// Cite a registered document without a passage locator.
    pub fn record(source_record_id: Id) -> Self {
        Self {
            source_record_id,
            locator: None,
        }
    }
}

impl PropertyInput {
    /// Start a property from an address line as the source supplied it.
    pub fn at_address(unparsed_address: &str) -> Self {
        Self {
            address: Some(AddressInput {
                unparsed_address: Some(unparsed_address.into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
}

impl NewDocument {
    /// Identify a document by name and origin. Add its hash when available.
    pub fn new(file_name: &str, source_kind: &str, source_name: &str) -> Self {
        Self {
            file_name: file_name.into(),
            media_type: None,
            sha256: None,
            byte_length: None,
            source_kind: source_kind.into(),
            source_name: source_name.into(),
            document_date: None,
            reuse: false,
            distinct: false,
        }
    }
}

impl NewSale {
    /// Start a closed sale with the actual price basis.
    ///
    /// Set `close_date` before writing. A closed sale without a date is
    /// rejected with `missing_required` at `close_date`.
    pub fn new(property_id: Id, source: SourceReference, currency: Currency) -> Self {
        Self {
            property_id,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency,
            transfer_id: None,
            listing_id: None,
            statement_id: None,
            status: default_sale_status(),
            purchase_contract_date: None,
            close_date: None,
            close_price: None,
            contract_price: None,
            price_basis: default_price_basis(),
            price_disclosure: None,
            special_listing_conditions: Vec::new(),
            rights_conveyed: None,
            interest_percent: None,
            buyer_financing: Vec::new(),
            concessions_amount: None,
            concessions_comments: None,
            capitalization_rate_percent: None,
            net_operating_income: None,
            occupancy_percent: None,
            gross_rent: None,
            components: None,
            portfolio: None,
            observation: None,
            remarks: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl NewLease {
    /// Start a lease without assuming a rent or term.
    pub fn new(property_id: Id, source: SourceReference, currency: Currency) -> Self {
        Self {
            property_id,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency,
            space: None,
            transaction_type: None,
            lease_type: None,
            execution_date: None,
            commencement_date: None,
            expiration_date: None,
            term_months: None,
            leased_area: None,
            area_basis: None,
            rent: None,
            effective_rent: None,
            free_rent_months: None,
            tenant_improvement_allowance: None,
            taxes_paid_by: None,
            insurance_paid_by: None,
            common_area_maintenance_paid_by: None,
            utilities_paid_by: None,
            expense_stop: None,
            base_year: None,
            terms: None,
            observation: None,
            remarks: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl NewListing {
    /// Start a listing with its offering type and current status.
    pub fn new(
        property_id: Id,
        source: SourceReference,
        currency: Currency,
        offering_type: OfferingType,
        standard_status: StandardStatus,
    ) -> Self {
        Self {
            property_id,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency,
            space: None,
            offering_type,
            standard_status,
            mls_status: None,
            on_market_date: None,
            listing_contract_date: None,
            purchase_contract_date: None,
            off_market_date: None,
            available_date: None,
            original_list_price: None,
            list_price: None,
            asking_rent: None,
            lease_type_offered: None,
            available_area: None,
            days_on_market: None,
            cumulative_days_on_market: None,
            events: None,
            identifiers: Vec::new(),
            observation: None,
            remarks: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl NewRentObservation {
    /// Record a dated rent quote for the specified unit type.
    pub fn new(
        property_id: Id,
        source: SourceReference,
        currency: Currency,
        observed_date: PartialDate,
        unit_type: &str,
        rate: RangeRate,
        rate_type: RateType,
    ) -> Self {
        Self {
            property_id,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency,
            space: None,
            observed_date,
            unit_type: unit_type.into(),
            bedrooms_total: None,
            bathrooms_full: None,
            bathrooms_three_quarter: None,
            bathrooms_half: None,
            unit_area: None,
            unit_count: None,
            units_available: None,
            rate,
            rate_type,
            concessions_note: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl NewOperatingStatement {
    /// Identify a statement by reporting period and accounting basis.
    pub fn new(
        property_id: Id,
        source: SourceReference,
        currency: Currency,
        period_end_date: PartialDate,
        period_months: i32,
        basis: StatementBasis,
    ) -> Self {
        Self {
            property_id,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency,
            period_start_date: None,
            period_end_date,
            period_months,
            is_annualized: false,
            basis,
            potential_gross_income: None,
            vacancy_loss: None,
            vacancy_percent: None,
            effective_gross_income: None,
            operating_expenses: None,
            net_operating_income: None,
            reimbursements: None,
            reserves: None,
            capital_expenditures: None,
            reserves_in_operating_expenses: None,
            lines: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl NewTransfer {
    /// Start a transfer from the instrument reported by the source.
    pub fn new(property_id: Id, source: SourceReference, instrument_type: InstrumentType) -> Self {
        Self {
            property_id,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: None,
            parcel_id: None,
            jurisdiction_code: None,
            instrument_type,
            instrument_date: None,
            recorded_date: None,
            document_number: None,
            book: None,
            page: None,
            consideration: None,
            transfer_tax: None,
            price_disclosure: None,
            interest_conveyed: None,
            interest_percent: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl NewAssessment {
    /// Set either the property or parcel identifier before writing.
    pub fn new(source: SourceReference, currency: Currency, tax_year: i32) -> Self {
        Self {
            property_id: None,
            source,
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency,
            parcel_id: None,
            tax_year,
            taxing_authority: None,
            roll_type: None,
            period_start_date: None,
            period_end_date: None,
            assessed_land: None,
            assessed_improvement: None,
            assessed_total: None,
            market_total: None,
            taxable_amount: None,
            tax_amount: None,
            parties: Vec::new(),
            attributes: Attributes::new(),
        }
    }
}

impl ObservationInput {
    /// Start a dated observation with its collection method.
    pub fn new(
        property_id: Id,
        source: SourceReference,
        as_of_date: PartialDate,
        method: Method,
    ) -> Self {
        Self {
            property_id,
            source,
            facts: ObservationFacts {
                as_of_date: Some(as_of_date),
                method,
                use_system: None,
                use_class: None,
                use_type: None,
                use_subtype: None,
                rights: None,
                occupant_type: None,
                occupancy_percent: None,
                number_of_units_total: None,
                unit_basis: None,
                number_of_buildings: None,
                project_name: None,
                subdivision_name: None,
                common_interest: None,
                association_fee: None,
                currency: None,
                site: None,
                structures: Vec::new(),
                spaces: Vec::new(),
                features: Vec::new(),
                attributes: Attributes::new(),
            },
        }
    }
}
