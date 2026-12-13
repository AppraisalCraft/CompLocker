use complocker_core::{
    date::{PartialDate, Precision},
    id::Id,
    input::*,
    money::{Currency, Money},
    problem::ProblemCode,
    units::AreaUnit,
    validate,
    vocabulary::*,
};
use diesel::{dsl::sql, prelude::*, sql_types::BigInt};
use serde_json::{json, to_value};
use std::collections::BTreeMap;

use crate::{
    StoreError, Transaction, WriteStatus, Written,
    identity::{
        insert, live, new_row, portfolio_id, problem, update, uppercase_alphanumeric, written,
    },
    observation::area,
    rows::*,
    schema::*,
};

fn precision(date: Option<PartialDate>) -> String {
    date.map_or(Precision::Day, |date| date.precision)
        .to_string()
}

pub(crate) fn date(
    start: Option<String>,
    precision: &str,
) -> Result<Option<PartialDate>, StoreError> {
    start
        .map(|start| {
            Ok(PartialDate {
                start: PartialDate::parse(&start)?.start,
                precision: Precision::parse(precision)?,
            })
        })
        .transpose()
}

fn required(value: Option<&str>) -> Result<&str, StoreError> {
    value.ok_or_else(|| StoreError::Database("Missing stored amount unit or basis".into()))
}

fn area_range(
    minimum: Option<f64>,
    maximum: Option<f64>,
    unit: Option<String>,
) -> Result<Option<AreaRange>, StoreError> {
    unit.map(|unit| {
        Ok(AreaRange {
            minimum,
            maximum,
            unit: AreaUnit::parse(&unit)?,
        })
    })
    .transpose()
}

fn child_id(id: &Id, table: &str, source: &SourceReference, role: &str) -> Id {
    source
        .locator
        .as_ref()
        .map_or_else(Id::new_v7, |locator| Id::derived(id, table, locator, role))
}

macro_rules! inherit_metadata {
    ($row:ident,$stored:ident) => {
        $row.id = $stored.id.clone();
        $row.created_at = $stored.created_at;
        $row.created_by = $stored.created_by.clone();
        $row.origin_id = $stored.origin_id.clone();
        $row.revision = $stored.revision;
    };
}

// Reconcile only children of this parent, including tombstones so an update
// can restore a previously removed child without inserting a second copy.
macro_rules! replace_children {
    ($transaction:expr,$table:ident,$model:ident,$scope:expr,$children:expr) => {{
        let existing = $table::table
            .filter($table::locker_id.eq($transaction.locker_id.to_string()))
            .filter($scope)
            .select($model::as_select())
            .load($transaction.connection)?;
        let mut previous: BTreeMap<_, _> = existing
            .into_iter()
            .map(|row| (row.id.clone(), row))
            .collect();
        for mut child in $children {
            if let Some(stored) = previous.remove(&child.id) {
                let before = to_value(&stored)?;
                inherit_metadata!(child, stored);
                child.updated_at = stored.updated_at;
                if before != to_value(&child)? {
                    update!($transaction, $table, before, child);
                }
            } else {
                insert!($transaction, $table, child);
            }
        }
        for stored in previous
            .into_values()
            .filter(|row| row.deleted_at.is_none())
        {
            let revision = stored
                .revision
                .checked_add(1)
                .ok_or_else(|| StoreError::Database("Child revision overflow".into()))?;
            diesel::update(live!($transaction, $table).filter($table::id.eq(&stored.id)))
                .set((
                    $table::deleted_at.eq($transaction.now_milliseconds),
                    $table::updated_at.eq($transaction.now_milliseconds),
                    $table::revision.eq(revision),
                ))
                .execute($transaction.connection)?;
            $transaction.log_delete(
                stringify!($table),
                &Id::parse(&stored.id)?,
                stored.revision,
            )?;
        }
    }};
}

pub(crate) use {inherit_metadata, replace_children};

impl Transaction<'_> {
    fn write_parties(
        &mut self,
        kind: &str,
        id: &Id,
        source: &SourceReference,
        parties: &[PartyInput],
    ) -> Result<(), StoreError> {
        if parties.is_empty() {
            return Ok(());
        }
        let mut children = vec![];
        for (index, input) in parties.iter().enumerate() {
            let party_id = self.ensure_party(input.kind, &input.name)?;
            let role_id = child_id(
                id,
                "party_role",
                source,
                &format!("party:{}:{index}", input.role),
            );
            children.push(new_row!(
                self,
                role_id,
                PartyRoleRow {
                    subject_kind: kind.into(),
                    subject_id: id.to_string(),
                    party_id: party_id.to_string(),
                    role: input.role.clone(),
                    interest_percent: input.interest_percent,
                    sequence: i32::try_from(index)
                        .map_err(|_| StoreError::Database("Too many parties".into()))?
                }
            ));
        }
        replace_children!(
            self,
            party_role,
            PartyRoleRow,
            party_role::subject_kind
                .eq(kind)
                .and(party_role::subject_id.eq(id.to_string())),
            children
        );
        Ok(())
    }
    fn load_parties(&mut self, kind: &str, id: &str) -> Result<Vec<PartyInput>, StoreError> {
        let roles = live!(self, party_role)
            .filter(party_role::subject_kind.eq(kind))
            .filter(party_role::subject_id.eq(id))
            .order(party_role::sequence)
            .select(PartyRoleRow::as_select())
            .load(self.connection)?;
        roles
            .into_iter()
            .map(|role| {
                let row = live!(self, party)
                    .filter(party::id.eq(role.party_id))
                    .select(PartyRow::as_select())
                    .first(self.connection)?;
                Ok(PartyInput {
                    kind: PartyKind::parse(&row.kind)?,
                    name: row.name,
                    role: role.role,
                    interest_percent: role.interest_percent,
                })
            })
            .collect()
    }
    fn write_listing_identifiers(
        &mut self,
        id: &Id,
        identifiers: &[IdentifierInput],
    ) -> Result<(), StoreError> {
        let mut identifiers_by_scheme = BTreeMap::new();
        let mut children = vec![];
        for input in identifiers {
            let index = identifiers_by_scheme.entry(&input.scheme).or_insert(0);
            let role = if *index == 0 {
                String::new()
            } else {
                index.to_string()
            };
            *index += 1;
            let identifier_id = Id::derived(id, "identifier", &input.scheme, &role);
            children.push(new_row!(
                self,
                identifier_id,
                IdentifierRow {
                    subject_kind: "listing".into(),
                    subject_id: id.to_string(),
                    scheme: input.scheme.clone(),
                    namespace: input.namespace.clone().unwrap_or_default(),
                    value: input.value.clone(),
                    value_normalized: uppercase_alphanumeric(&input.value)
                }
            ));
        }
        replace_children!(
            self,
            identifier,
            IdentifierRow,
            identifier::subject_kind
                .eq("listing")
                .and(identifier::subject_id.eq(id.to_string())),
            children
        );
        Ok(())
    }
    pub(crate) fn load_identifiers(
        &mut self,
        kind: &str,
        id: &str,
    ) -> Result<Vec<IdentifierInput>, StoreError> {
        let identifiers = live!(self, identifier)
            .filter(identifier::subject_kind.eq(kind))
            .filter(identifier::subject_id.eq(id))
            .order(sql::<BigInt>("rowid"))
            .select(IdentifierRow::as_select())
            .load(self.connection)?;
        Ok(identifiers
            .into_iter()
            .map(|row| IdentifierInput {
                scheme: row.scheme,
                namespace: (!row.namespace.is_empty()).then_some(row.namespace),
                value: row.value,
            })
            .collect())
    }
    fn load_space_reference(
        &mut self,
        id: Option<String>,
        property: &str,
    ) -> Result<Option<SpaceReference>, StoreError> {
        id.map(|id| {
            let row = live!(self, space)
                .filter(space::id.eq(id))
                .filter(space::property_id.eq(property))
                .select(SpaceRow::as_select())
                .first(self.connection)?;
            Ok(SpaceReference {
                identifier: row.identifier,
                kind: Some(row.kind),
            })
        })
        .transpose()
    }
    fn load_portfolio(&mut self, id: Option<String>) -> Result<Option<PortfolioInput>, StoreError> {
        id.map(|id| {
            let row = self.find_portfolio(&Id::parse(&id)?)?.ok_or_else(|| {
                problem(
                    ProblemCode::NotFound,
                    "portfolio.reference",
                    "Portfolio is not in this locker.",
                    json!(id),
                )
            })?;
            Ok(PortfolioInput {
                reference: row
                    .source_locator
                    .ok_or_else(|| StoreError::Database("Missing portfolio reference".into()))?,
                name: row.name,
                total_price: row.total_price.map(Money),
                property_count: row.property_count,
            })
        })
        .transpose()
    }
}

macro_rules! load_children {
    ($transaction:expr,$id:expr,$table:ident,$model:ident,$parent:ident) => {{
        let children = live!($transaction, $table)
            .filter($table::$parent.eq(&$id))
            .order(sql::<BigInt>("rowid"))
            .select($model::as_select())
            .load($transaction.connection)?
            .into_iter()
            .map($model::into_input)
            .collect::<Result<Vec<_>, _>>()?;
        (!children.is_empty()).then_some(children)
    }};
}
impl SaleRow {
    fn to_rows(transaction: &Transaction<'_>, id: Id, input: &NewSale) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            SaleRow {
                merged_into_id: None,
                property_id: input.property_id.to_string(),
                observation_id: None,
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                transfer_id: input.transfer_id.as_ref().map(|value| value.to_string()),
                listing_id: input.listing_id.as_ref().map(|value| value.to_string()),
                portfolio_id: None,
                statement_id: input.statement_id.as_ref().map(|value| value.to_string()),
                status: input.status.to_string(),
                purchase_contract_date: input
                    .purchase_contract_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                purchase_contract_date_precision: precision(input.purchase_contract_date),
                close_date: input
                    .close_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                close_date_precision: precision(input.close_date),
                currency: input.currency.to_string(),
                close_price: input.close_price.as_ref().map(|value| value.0),
                contract_price: input.contract_price.as_ref().map(|value| value.0),
                price_basis: input.price_basis.to_string(),
                price_disclosure: input.price_disclosure.clone(),
                special_listing_conditions: serde_json::to_string(
                    &input.special_listing_conditions
                )?,
                rights_conveyed: input.rights_conveyed.clone(),
                interest_percent: input.interest_percent,
                buyer_financing: serde_json::to_string(&input.buyer_financing)?,
                concessions_amount: input.concessions_amount.as_ref().map(|value| value.0),
                concessions_comments: input.concessions_comments.clone(),
                capitalization_rate_percent: input.capitalization_rate_percent,
                net_operating_income: input.net_operating_income.as_ref().map(|value| value.0),
                occupancy_percent: input.occupancy_percent,
                gross_rent: input.gross_rent.as_ref().map(|value| value.amount.0),
                gross_rent_period: input
                    .gross_rent
                    .as_ref()
                    .map(|value| value.period.to_string()),
                gross_rent_kind: input
                    .gross_rent
                    .as_ref()
                    .map(|value| value.kind.to_string()),
                review_status: "unverified".into(),
                remarks: input.remarks.clone(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewSale, StoreError> {
        Ok(NewSale {
            property_id: Id::parse(&self.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: Currency::parse(&self.currency)?,
            transfer_id: self.transfer_id.as_deref().map(Id::parse).transpose()?,
            listing_id: self.listing_id.as_deref().map(Id::parse).transpose()?,
            statement_id: self.statement_id.as_deref().map(Id::parse).transpose()?,
            status: SaleStatus::parse(&self.status)?,
            purchase_contract_date: date(
                self.purchase_contract_date,
                &self.purchase_contract_date_precision,
            )?,
            close_date: date(self.close_date, &self.close_date_precision)?,
            close_price: self.close_price.map(Money),
            contract_price: self.contract_price.map(Money),
            price_basis: PriceBasis::parse(&self.price_basis)?,
            price_disclosure: self.price_disclosure,
            special_listing_conditions: serde_json::from_str(&self.special_listing_conditions)?,
            rights_conveyed: self.rights_conveyed,
            interest_percent: self.interest_percent,
            buyer_financing: serde_json::from_str(&self.buyer_financing)?,
            concessions_amount: self.concessions_amount.map(Money),
            concessions_comments: self.concessions_comments,
            capitalization_rate_percent: self.capitalization_rate_percent,
            net_operating_income: self.net_operating_income.map(Money),
            occupancy_percent: self.occupancy_percent,
            gross_rent: self
                .gross_rent
                .map(|amount| {
                    Ok::<_, StoreError>(GrossRent {
                        amount: Money(amount),
                        period: MonthYear::parse(required(self.gross_rent_period.as_deref())?)?,
                        kind: GrossRentKind::parse(required(self.gross_rent_kind.as_deref())?)?,
                    })
                })
                .transpose()?,
            components: load_children!(
                transaction,
                self.id,
                sale_component,
                SaleComponentRow,
                sale_id
            ),
            portfolio: transaction.load_portfolio(self.portfolio_id)?,
            observation: None,
            remarks: self.remarks,
            parties: transaction.load_parties("sale", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl LeaseRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        input: &NewLease,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            LeaseRow {
                merged_into_id: None,
                property_id: input.property_id.to_string(),
                space_id: None,
                observation_id: None,
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                transaction_type: input
                    .transaction_type
                    .as_ref()
                    .map(|value| value.to_string()),
                lease_type: input.lease_type.as_ref().map(|value| value.to_string()),
                execution_date: input
                    .execution_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                commencement_date: input
                    .commencement_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                commencement_date_precision: precision(input.commencement_date),
                expiration_date: input
                    .expiration_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                term_months: input.term_months,
                leased_area: input.leased_area.map(|area| area.value),
                leased_area_unit: input.leased_area.map(|area| area.unit.to_string()),
                area_basis: input.area_basis.clone(),
                currency: input.currency.to_string(),
                rent: input.rent.as_ref().map(|value| value.amount.0),
                rent_basis: input.rent.as_ref().map(|value| value.basis.to_string()),
                rent_period: input.rent.as_ref().map(|value| value.period.to_string()),
                effective_rent: input.effective_rent.as_ref().map(|value| value.0),
                free_rent_months: input.free_rent_months,
                tenant_improvement_allowance: input
                    .tenant_improvement_allowance
                    .as_ref()
                    .map(|value| value.amount.0),
                tenant_improvement_allowance_basis: input
                    .tenant_improvement_allowance
                    .as_ref()
                    .map(|value| value.basis.to_string()),
                taxes_paid_by: input.taxes_paid_by.clone(),
                insurance_paid_by: input.insurance_paid_by.clone(),
                common_area_maintenance_paid_by: input.common_area_maintenance_paid_by.clone(),
                utilities_paid_by: input.utilities_paid_by.clone(),
                expense_stop: input.expense_stop.as_ref().map(|value| value.amount.0),
                expense_stop_basis: input
                    .expense_stop
                    .as_ref()
                    .map(|value| value.basis.to_string()),
                expense_stop_period: input
                    .expense_stop
                    .as_ref()
                    .map(|value| value.period.to_string()),
                base_year: input.base_year,
                review_status: "unverified".into(),
                remarks: input.remarks.clone(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewLease, StoreError> {
        Ok(NewLease {
            property_id: Id::parse(&self.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: Currency::parse(&self.currency)?,
            space: transaction.load_space_reference(self.space_id, &self.property_id)?,
            transaction_type: self
                .transaction_type
                .as_deref()
                .map(TransactionType::parse)
                .transpose()?,
            lease_type: self
                .lease_type
                .as_deref()
                .map(LeaseType::parse)
                .transpose()?,
            execution_date: self
                .execution_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            commencement_date: date(self.commencement_date, &self.commencement_date_precision)?,
            expiration_date: self
                .expiration_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            term_months: self.term_months,
            leased_area: area(self.leased_area, self.leased_area_unit)?,
            area_basis: self.area_basis,
            rent: self
                .rent
                .map(|amount| {
                    Ok::<_, StoreError>(Rate {
                        amount: Money(amount),
                        basis: RentBasis::parse(required(self.rent_basis.as_deref())?)?,
                        period: RentPeriod::parse(required(self.rent_period.as_deref())?)?,
                    })
                })
                .transpose()?,
            effective_rent: self.effective_rent.map(Money),
            free_rent_months: self.free_rent_months,
            tenant_improvement_allowance: self
                .tenant_improvement_allowance
                .map(|amount| {
                    Ok::<_, StoreError>(BasisAmount {
                        amount: Money(amount),
                        basis: AreaRateBasis::parse(required(
                            self.tenant_improvement_allowance_basis.as_deref(),
                        )?)?,
                    })
                })
                .transpose()?,
            taxes_paid_by: self.taxes_paid_by,
            insurance_paid_by: self.insurance_paid_by,
            common_area_maintenance_paid_by: self.common_area_maintenance_paid_by,
            utilities_paid_by: self.utilities_paid_by,
            expense_stop: self
                .expense_stop
                .map(|amount| {
                    Ok::<_, StoreError>(StopRate {
                        amount: Money(amount),
                        basis: AreaRateBasis::parse(required(self.expense_stop_basis.as_deref())?)?,
                        period: MonthYear::parse(required(self.expense_stop_period.as_deref())?)?,
                    })
                })
                .transpose()?,
            base_year: self.base_year,
            terms: load_children!(transaction, self.id, lease_term, LeaseTermRow, lease_id),
            observation: None,
            remarks: self.remarks,
            parties: transaction.load_parties("lease", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl ListingRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        input: &NewListing,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            ListingRow {
                merged_into_id: None,
                property_id: input.property_id.to_string(),
                space_id: None,
                observation_id: None,
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                offering_type: input.offering_type.to_string(),
                standard_status: input.standard_status.to_string(),
                mls_status: input.mls_status.clone(),
                on_market_date: input
                    .on_market_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                on_market_date_precision: precision(input.on_market_date),
                listing_contract_date: input
                    .listing_contract_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                purchase_contract_date: input
                    .purchase_contract_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                off_market_date: input
                    .off_market_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                available_date: input
                    .available_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                currency: input.currency.to_string(),
                original_list_price: input.original_list_price.as_ref().map(|value| value.0),
                list_price: input.list_price.as_ref().map(|value| value.0),
                asking_rent: input.asking_rent.as_ref().map(|value| value.amount.0),
                asking_rent_maximum: input
                    .asking_rent
                    .as_ref()
                    .and_then(|value| value.maximum.map(|amount| amount.0)),
                rent_basis: input
                    .asking_rent
                    .as_ref()
                    .map(|value| value.basis.to_string()),
                rent_period: input
                    .asking_rent
                    .as_ref()
                    .map(|value| value.period.to_string()),
                lease_type_offered: input
                    .lease_type_offered
                    .as_ref()
                    .map(|value| value.to_string()),
                available_area_minimum: input.available_area.as_ref().and_then(|area| area.minimum),
                available_area_maximum: input.available_area.as_ref().and_then(|area| area.maximum),
                available_area_unit: input
                    .available_area
                    .as_ref()
                    .map(|area| area.unit.to_string()),
                days_on_market: input.days_on_market,
                cumulative_days_on_market: input.cumulative_days_on_market,
                review_status: "unverified".into(),
                remarks: input.remarks.clone(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewListing, StoreError> {
        Ok(NewListing {
            property_id: Id::parse(&self.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: Currency::parse(&self.currency)?,
            space: transaction.load_space_reference(self.space_id, &self.property_id)?,
            offering_type: OfferingType::parse(&self.offering_type)?,
            standard_status: StandardStatus::parse(&self.standard_status)?,
            mls_status: self.mls_status,
            on_market_date: date(self.on_market_date, &self.on_market_date_precision)?,
            listing_contract_date: self
                .listing_contract_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            purchase_contract_date: self
                .purchase_contract_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            off_market_date: self
                .off_market_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            available_date: self
                .available_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            original_list_price: self.original_list_price.map(Money),
            list_price: self.list_price.map(Money),
            asking_rent: self
                .asking_rent
                .map(|amount| {
                    Ok::<_, StoreError>(RangeRate {
                        amount: Money(amount),
                        maximum: self.asking_rent_maximum.map(Money),
                        basis: RentBasis::parse(required(self.rent_basis.as_deref())?)?,
                        period: RentPeriod::parse(required(self.rent_period.as_deref())?)?,
                    })
                })
                .transpose()?,
            lease_type_offered: self
                .lease_type_offered
                .as_deref()
                .map(LeaseType::parse)
                .transpose()?,
            available_area: area_range(
                self.available_area_minimum,
                self.available_area_maximum,
                self.available_area_unit,
            )?,
            days_on_market: self.days_on_market,
            cumulative_days_on_market: self.cumulative_days_on_market,
            events: load_children!(
                transaction,
                self.id,
                listing_event,
                ListingEventRow,
                listing_id
            ),
            identifiers: transaction.load_identifiers("listing", &self.id)?,
            observation: None,
            remarks: self.remarks,
            parties: transaction.load_parties("listing", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl RentObservationRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        input: &NewRentObservation,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            RentObservationRow {
                property_id: input.property_id.to_string(),
                space_id: None,
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                observed_date: input.observed_date.start.to_string(),
                unit_type: input.unit_type.clone(),
                bedrooms_total: input.bedrooms_total,
                bathrooms_full: input.bathrooms_full,
                bathrooms_three_quarter: input.bathrooms_three_quarter,
                bathrooms_half: input.bathrooms_half,
                unit_area: input.unit_area.as_ref().and_then(|area| area.minimum),
                unit_area_maximum: input.unit_area.as_ref().and_then(|area| area.maximum),
                unit_area_unit: input.unit_area.as_ref().map(|area| area.unit.to_string()),
                unit_count: input.unit_count,
                units_available: input.units_available,
                currency: input.currency.to_string(),
                rate: input.rate.amount.0,
                rate_maximum: input.rate.maximum.map(|amount| amount.0),
                rate_basis: input.rate.basis.to_string(),
                rate_period: input.rate.period.to_string(),
                rate_type: input.rate_type.to_string(),
                concessions_note: input.concessions_note.clone(),
                review_status: "unverified".into(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewRentObservation, StoreError> {
        Ok(NewRentObservation {
            property_id: Id::parse(&self.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: Currency::parse(&self.currency)?,
            space: transaction.load_space_reference(self.space_id, &self.property_id)?,
            observed_date: PartialDate::parse(&self.observed_date)?,
            unit_type: self.unit_type,
            bedrooms_total: self.bedrooms_total,
            bathrooms_full: self.bathrooms_full,
            bathrooms_three_quarter: self.bathrooms_three_quarter,
            bathrooms_half: self.bathrooms_half,
            unit_area: area_range(self.unit_area, self.unit_area_maximum, self.unit_area_unit)?,
            unit_count: self.unit_count,
            units_available: self.units_available,
            rate: RangeRate {
                amount: Money(self.rate),
                maximum: self.rate_maximum.map(Money),
                basis: RentBasis::parse(&self.rate_basis)?,
                period: RentPeriod::parse(&self.rate_period)?,
            },
            rate_type: RateType::parse(&self.rate_type)?,
            concessions_note: self.concessions_note,
            parties: transaction.load_parties("rent_observation", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl OperatingStatementRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        input: &NewOperatingStatement,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            OperatingStatementRow {
                property_id: input.property_id.to_string(),
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                period_start_date: input
                    .period_start_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                period_end_date: input.period_end_date.start.to_string(),
                period_months: input.period_months,
                is_annualized: input.is_annualized,
                basis: input.basis.to_string(),
                currency: input.currency.to_string(),
                potential_gross_income: input.potential_gross_income.as_ref().map(|value| value.0),
                vacancy_loss: input.vacancy_loss.as_ref().map(|value| value.0),
                vacancy_percent: input.vacancy_percent,
                effective_gross_income: input.effective_gross_income.as_ref().map(|value| value.0),
                operating_expenses: input.operating_expenses.as_ref().map(|value| value.0),
                net_operating_income: input.net_operating_income.as_ref().map(|value| value.0),
                reimbursements: input.reimbursements.as_ref().map(|value| value.0),
                reserves: input.reserves.as_ref().map(|value| value.0),
                capital_expenditures: input.capital_expenditures.as_ref().map(|value| value.0),
                reserves_in_operating_expenses: input.reserves_in_operating_expenses,
                review_status: "unverified".into(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewOperatingStatement, StoreError> {
        Ok(NewOperatingStatement {
            property_id: Id::parse(&self.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: Currency::parse(&self.currency)?,
            period_start_date: self
                .period_start_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            period_end_date: PartialDate::parse(&self.period_end_date)?,
            period_months: self.period_months,
            is_annualized: self.is_annualized,
            basis: StatementBasis::parse(&self.basis)?,
            potential_gross_income: self.potential_gross_income.map(Money),
            vacancy_loss: self.vacancy_loss.map(Money),
            vacancy_percent: self.vacancy_percent,
            effective_gross_income: self.effective_gross_income.map(Money),
            operating_expenses: self.operating_expenses.map(Money),
            net_operating_income: self.net_operating_income.map(Money),
            reimbursements: self.reimbursements.map(Money),
            reserves: self.reserves.map(Money),
            capital_expenditures: self.capital_expenditures.map(Money),
            reserves_in_operating_expenses: self.reserves_in_operating_expenses,
            lines: load_children!(
                transaction,
                self.id,
                statement_line,
                StatementLineRow,
                statement_id
            ),
            parties: transaction.load_parties("operating_statement", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl TransferRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        input: &NewTransfer,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            TransferRow {
                merged_into_id: None,
                property_id: input.property_id.to_string(),
                parcel_id: input.parcel_id.as_ref().map(|value| value.to_string()),
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                jurisdiction_code: input.jurisdiction_code.clone(),
                instrument_type: input.instrument_type.to_string(),
                instrument_date: input
                    .instrument_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                recorded_date: input
                    .recorded_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                document_number: input.document_number.clone(),
                book: input.book.clone(),
                page: input.page.clone(),
                currency: input.currency.as_ref().map(|value| value.to_string()),
                consideration: input.consideration.as_ref().map(|value| value.0),
                transfer_tax: input.transfer_tax.as_ref().map(|value| value.0),
                price_disclosure: input.price_disclosure.clone(),
                interest_conveyed: input.interest_conveyed.clone(),
                interest_percent: input.interest_percent,
                review_status: "unverified".into(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewTransfer, StoreError> {
        Ok(NewTransfer {
            property_id: Id::parse(&self.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: self.currency.as_deref().map(Currency::parse).transpose()?,
            parcel_id: self.parcel_id.as_deref().map(Id::parse).transpose()?,
            jurisdiction_code: self.jurisdiction_code,
            instrument_type: InstrumentType::parse(&self.instrument_type)?,
            instrument_date: self
                .instrument_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            recorded_date: self
                .recorded_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            document_number: self.document_number,
            book: self.book,
            page: self.page,
            consideration: self.consideration.map(Money),
            transfer_tax: self.transfer_tax.map(Money),
            price_disclosure: self.price_disclosure,
            interest_conveyed: self.interest_conveyed,
            interest_percent: self.interest_percent,
            parties: transaction.load_parties("transfer", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl AssessmentRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        input: &NewAssessment,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            AssessmentRow {
                property_id: input.property_id.as_ref().map(|value| value.to_string()),
                parcel_id: input.parcel_id.as_ref().map(|value| value.to_string()),
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                tax_year: input.tax_year,
                taxing_authority: input.taxing_authority.clone(),
                roll_type: input.roll_type.clone(),
                period_start_date: input
                    .period_start_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                period_end_date: input
                    .period_end_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                currency: input.currency.to_string(),
                assessed_land: input.assessed_land.as_ref().map(|value| value.0),
                assessed_improvement: input.assessed_improvement.as_ref().map(|value| value.0),
                assessed_total: input.assessed_total.as_ref().map(|value| value.0),
                market_total: input.market_total.as_ref().map(|value| value.0),
                taxable_amount: input.taxable_amount.as_ref().map(|value| value.0),
                tax_amount: input.tax_amount.as_ref().map(|value| value.0),
                review_status: "unverified".into(),
                attributes: serde_json::to_string(&input.attributes)?,
            }
        ))
    }
    pub(crate) fn into_input(
        self,
        transaction: &mut Transaction<'_>,
    ) -> Result<NewAssessment, StoreError> {
        Ok(NewAssessment {
            property_id: self.property_id.as_deref().map(Id::parse).transpose()?,
            source: SourceReference {
                source_record_id: Id::parse(&self.source_record_id)?,
                locator: self.source_locator,
            },
            client_reference: None,
            on_duplicate: None,
            revision: None,
            reset_review: None,
            currency: Currency::parse(&self.currency)?,
            parcel_id: self.parcel_id.as_deref().map(Id::parse).transpose()?,
            tax_year: self.tax_year,
            taxing_authority: self.taxing_authority,
            roll_type: self.roll_type,
            period_start_date: self
                .period_start_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            period_end_date: self
                .period_end_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            assessed_land: self.assessed_land.map(Money),
            assessed_improvement: self.assessed_improvement.map(Money),
            assessed_total: self.assessed_total.map(Money),
            market_total: self.market_total.map(Money),
            taxable_amount: self.taxable_amount.map(Money),
            tax_amount: self.tax_amount.map(Money),
            parties: transaction.load_parties("assessment", &self.id)?,
            attributes: serde_json::from_str(&self.attributes)?,
        })
    }
}
impl SaleComponentRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        parent: &Id,
        input: &SaleComponentInput,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            SaleComponentRow {
                sale_id: parent.to_string(),
                kind: input.kind.to_string(),
                amount: input.amount.0,
                description: input.description.clone(),
            }
        ))
    }
    fn into_input(self) -> Result<SaleComponentInput, StoreError> {
        Ok(SaleComponentInput {
            kind: ComponentKind::parse(&self.kind)?,
            amount: Money(self.amount),
            description: self.description,
        })
    }
}
impl LeaseTermRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        parent: &Id,
        input: &LeaseTermInput,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            LeaseTermRow {
                lease_id: parent.to_string(),
                kind: input.kind.to_string(),
                from_date: input
                    .from_date
                    .as_ref()
                    .map(|value| value.start.to_string()),
                from_month: input.from_month,
                to_month: input.to_month,
                rent: input.rent.as_ref().map(|value| value.0),
                escalation_type: input
                    .escalation_type
                    .as_ref()
                    .map(|value| value.to_string()),
                escalation_percent: input.escalation_percent,
                escalation_amount: input.escalation_amount.as_ref().map(|value| value.0),
                interval_months: input.interval_months,
                index_name: input.index_name.clone(),
                floor_percent: input.floor_percent,
                ceiling_percent: input.ceiling_percent,
                abatement_percent: input.abatement_percent,
            }
        ))
    }
    fn into_input(self) -> Result<LeaseTermInput, StoreError> {
        Ok(LeaseTermInput {
            kind: LeaseTermKind::parse(&self.kind)?,
            from_date: self
                .from_date
                .as_deref()
                .map(PartialDate::parse)
                .transpose()?,
            from_month: self.from_month,
            to_month: self.to_month,
            rent: self.rent.map(Money),
            escalation_type: self
                .escalation_type
                .as_deref()
                .map(EscalationType::parse)
                .transpose()?,
            escalation_percent: self.escalation_percent,
            escalation_amount: self.escalation_amount.map(Money),
            interval_months: self.interval_months,
            index_name: self.index_name,
            floor_percent: self.floor_percent,
            ceiling_percent: self.ceiling_percent,
            abatement_percent: self.abatement_percent,
        })
    }
}
impl ListingEventRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        parent: &Id,
        input: &ListingEventInput,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            ListingEventRow {
                listing_id: parent.to_string(),
                event_date: input.event_date.start.to_string(),
                standard_status: input
                    .standard_status
                    .as_ref()
                    .map(|value| value.to_string()),
                list_price: input.list_price.as_ref().map(|value| value.0),
                rent: input.rent.as_ref().map(|value| value.0),
            }
        ))
    }
    fn into_input(self) -> Result<ListingEventInput, StoreError> {
        Ok(ListingEventInput {
            event_date: PartialDate::parse(&self.event_date)?,
            standard_status: self
                .standard_status
                .as_deref()
                .map(StandardStatus::parse)
                .transpose()?,
            list_price: self.list_price.map(Money),
            rent: self.rent.map(Money),
        })
    }
}
impl StatementLineRow {
    fn to_rows(
        transaction: &Transaction<'_>,
        id: Id,
        parent: &Id,
        input: &StatementLineInput,
    ) -> Result<Self, StoreError> {
        Ok(new_row!(
            transaction,
            id,
            StatementLineRow {
                statement_id: parent.to_string(),
                category: input.category.to_string(),
                code: input.code.clone(),
                label: input.label.clone(),
                amount: input.amount.0,
                sort_order: input.sort_order,
            }
        ))
    }
    fn into_input(self) -> Result<StatementLineInput, StoreError> {
        Ok(StatementLineInput {
            category: LineCategory::parse(&self.category)?,
            code: self.code,
            label: self.label,
            amount: Money(self.amount),
            sort_order: self.sort_order,
        })
    }
}

fn inline_date(
    input: &mut Option<InlineObservationInput>,
    event: Option<PartialDate>,
) -> Result<(), StoreError> {
    if let Some(observation) = input {
        observation.facts.as_of_date = observation.facts.as_of_date.or(event);
        if observation.facts.as_of_date.is_none() {
            return Err(problem(
                ProblemCode::MissingRequired,
                "observation.as_of_date",
                "An undated event needs an explicit observation date.",
                json!(null),
            )
            .into());
        }
    }
    Ok(())
}

// Reconstruct the same shape from the stored rows. Intake controls have no
// columns. Shared identities may retain a spelling from an earlier source.
macro_rules! same_evidence {
    ($transaction:expr, $stored:expr, $input:expr, $load:ident, $ignore_locator:expr,
        $($space:ident)?, $($observation:ident)?, $($children:ident)?, $($identifiers:ident)?, $($portfolio:ident)?) => {{
        let mut candidate = $input.clone();
        let mut previous = $transaction.$load(&Id::parse(&$stored.id)?)?;
        candidate.client_reference = None;
        candidate.on_duplicate = None;
        candidate.revision = None;
        candidate.reset_review = None;
        if $ignore_locator {
            candidate.source.locator = previous.source.locator.clone();
        }
        $(
            if candidate.$children.as_ref().is_some_and(Vec::is_empty) {
                candidate.$children = None;
            }
        )?
        $(
            if let Some(reference) = &mut candidate.$space {
                reference.kind = previous.$space.as_ref().and_then(|value| value.kind.clone());
            }
        )?
        $(
            // Only the portfolio link is a sale fact. The loader hydrates
            // optional details which a sparse sale need not repeat.
            let portfolio = candidate.$portfolio.take();
            previous.$portfolio = None;
        )?
        for record in [&mut previous, &mut candidate] {
            for party in &mut record.parties {
                party.name = uppercase_alphanumeric(&party.name);
            }
            $(
                for identifier in &mut record.$identifiers {
                    if identifier.namespace.as_deref() == Some("") {
                        identifier.namespace = None;
                    }
                }
                record.$identifiers.sort_by(|left, right| left.scheme.cmp(&right.scheme));
            )?
        }
        $(
            let inline = candidate.$observation.take();
        )?
        candidate == previous
        $(
            && match (&$stored.portfolio_id, portfolio) {
                (Some(stored_id), Some($portfolio)) => {
                    let id = portfolio_id(&candidate.source, &$portfolio);
                    *stored_id == id.to_string() && $transaction.find_portfolio(&id)?
                        .is_some_and(|shared| shared.check_facts(&candidate.currency, &$portfolio).is_ok())
                }
                (None, None) => true,
                _ => false,
            }
        )?
        $(
            && match (&$stored.observation_id, inline) {
                (Some(id), Some($observation)) => $transaction.matches_observation(
                    &Id::parse(id)?,
                    &ObservationInput {
                        property_id: candidate.property_id,
                        source: candidate.source,
                        facts: $observation.facts,
                    },
                )?,
                (None, None) => true,
                _ => false,
            }
        )?
    }};
}

impl Transaction<'_> {
    // Rows in a single document may be exact copies despite missing dates.
    // An identifier by itself never qualifies an undated listing as a match.
    fn undated_copy(&mut self, input: &NewListing) -> Result<Option<Written>, StoreError> {
        if input.on_market_date.is_some()
            || !input
                .identifiers
                .iter()
                .any(|item| !item.value.trim().is_empty())
        {
            return Ok(None);
        }
        let candidates = live!(self, listing)
            .filter(listing::source_record_id.eq(input.source.source_record_id.to_string()))
            .filter(listing::property_id.eq(input.property_id.to_string()))
            .filter(listing::on_market_date.is_null())
            .order(listing::id)
            .select(ListingRow::as_select())
            .load(self.connection)?;
        for stored in candidates {
            if same_evidence!(
                self,
                stored,
                input,
                load_listing,
                true,
                space,
                observation,
                events,
                identifiers,
            ) {
                return Ok(Some(written(
                    Id::parse(&stored.id)?,
                    WriteStatus::SkippedDuplicate,
                    stored.revision,
                )));
            }
        }
        Ok(None)
    }
}

// Each invocation declares the references, date precedence and child tables
// for one kind. The order of validation, duplicate checks and writes is shared.
macro_rules! evidence {
    ($write:ident, $save:ident, $load:ident, $table:ident, $model:ident, $record:ident,
        references: [$($link:ident => $target:ident),*],
        $(space: $space:ident,)?
        $(portfolio: $portfolio:ident,)?
        $(inline: $observation:ident [$($date:ident),+],)?
        $(children: $children:ident => $child:ident, $child_model:ident, $parent:ident, $role:literal,)?
        $(identifiers: $identifiers:ident,)?
    ) => {
        impl Transaction<'_> {
            pub(crate) fn $load(&mut self, id: &Id) -> Result<$record, StoreError> {
                self.require_in_locker(stringify!($table), id, "id")?;
                let row = live!(self, $table)
                    .filter($table::id.eq(id.to_string()))
                    .select($model::as_select())
                    .first(self.connection)?;
                row.into_input(self)
            }

            pub fn $write(
                &mut self,
                record: &$record,
                default_duplicate: OnDuplicate,
            ) -> Result<Written, StoreError> {
                self.$save(record, default_duplicate, None)
            }

            // A patch targets a specific live row even if its key has changed.
            pub(crate) fn $save(
                &mut self,
                record: &$record,
                default_duplicate: OnDuplicate,
                target: Option<&Id>,
            ) -> Result<Written, StoreError> {
                // Serde turns nonfinite numbers into null. Check typed values first.
                let issues = record.check();
                if !issues.is_empty() {
                    return Err(StoreError::Problems(issues));
                }
                let parsed = validate::parse::<$record>(&to_value(record)?, "", self.catalog)
                    .map_err(StoreError::Problems)?;
                let input = parsed.value;
                let kind = stringify!($table);
                let property: Option<Id> = input.property_id.into();
                if let Some(id) = property {
                    self.require_in_locker("property", &id, "property_id")?;
                }
                self.require_in_locker(
                    "source_record", &input.source.source_record_id, "source.source_record_id",
                )?;
                $(
                    if let Some(id) = input.$link {
                        self.require_in_locker(stringify!($target), &id, stringify!($link))?;
                    }
                )*
                $(
                    let mut input = input;
                    inline_date(&mut input.$observation, None$(.or(input.$date))+)?;
                )?
                let source = &input.source;
                let (mut id, policy) = if let Some(id) = target {
                    self.require_in_locker(kind, id, "id")?;
                    (*id, OnDuplicate::Update)
                } else {
                    let id = source.locator.as_ref().map_or_else(Id::new_v7, |locator| {
                        Id::derived(&source.source_record_id, kind, locator, "")
                    });
                    (id, input.on_duplicate.unwrap_or(default_duplicate))
                };
                let mut row = $model::to_rows(self, id, &input)?;
                let mut existing = crate::duplicate::locator_record!(self, $table, $model, id, source);
                // A similarity update can change the document without changing
                // the record ID. Check those revised rows before matching facts.
                if existing.is_none() && policy != OnDuplicate::Create
                    && let Some(locator) = source.locator.as_deref()
                {
                    let key = complocker_core::id::normalize_locator(locator);
                    let revised = live!(self, $table)
                        .filter($table::source_record_id.eq(source.source_record_id.to_string()))
                        .filter($table::revision.gt(1))
                        .filter($table::source_locator.is_not_null())
                        .select(($table::id, $table::source_locator))
                        .load::<(String, Option<String>)>(self.connection)?;
                    if let Some((matched, _)) = revised.into_iter().find(|(_, value)| {
                        value.as_deref().is_some_and(|value| complocker_core::id::normalize_locator(value) == key)
                    }) {
                        id = Id::parse(&matched)?;
                        existing = crate::duplicate::locator_record!(self, $table, $model, id, source);
                    }
                }

                if let Some(stored) = &existing {
                    match policy {
                        OnDuplicate::Skip => {
                            if same_evidence!(
                                self, stored, input, $load, false,
                                $($space)?, $($observation)?, $($children)?, $($identifiers)?, $($portfolio)?
                            ) {
                                return Ok(written(id, WriteStatus::SkippedDuplicate, stored.revision));
                            }
                            let mut issue = problem(
                                ProblemCode::LocatorConflict, "source.locator",
                                "This locator already holds a different record.", json!(source.locator),
                            );
                            issue.hint = Some("Give each record its own locator, such as 'p. 3 #2'.".into());
                            return Err(issue.into());
                        }
                        OnDuplicate::Create => {
                            id = Id::new_v7();
                            row.id = id.to_string();
                            existing = None;
                        }
                        OnDuplicate::Update => {}
                    }
                } else if policy != OnDuplicate::Create {
                    $(
                        if policy == OnDuplicate::Skip && !input.$identifiers.is_empty()
                            && let Some(copy) = self.undated_copy(&input)?
                        {
                            return Ok(copy);
                        }
                    )?
                    // An unknown suite cannot match a record with no suite.
                    $(
                        if let Some(space) = &input.$space {
                            row.space_id = self.find_space(&input.property_id, &space.identifier)?
                                .map(|row| row.id);
                        }
                    )?
                    if $( (input.$space.is_none() || row.space_id.is_some()) && )?
                        let Some((matched, fields)) = row.similar(self)?
                    {
                        let stored = live!(self, $table)
                            .filter($table::id.eq(&matched))
                            .select($model::as_select())
                            .first(self.connection)?;
                        id = Id::parse(&stored.id)?;
                        if policy == OnDuplicate::Skip {
                            return self.skipped_match(
                                kind, id, stored.revision, fields, &stored.source_record_id, source,
                            );
                        }
                        existing = Some(stored);
                    }
                }

                let mut result = written(id, WriteStatus::Created, 1);
                result.notes = parsed.notes;
                if let Some(stored) = &existing {
                    result.review_reset = self.check_update(
                        input.revision, stored.revision, &stored.review_status, input.reset_review,
                    )?;
                    if stored.source_record_id != row.source_record_id {
                        self.cite_document(kind, id, &stored.source_record_id, stored.source_locator.clone())?;
                        result.cited = true;
                    }
                    result.status = WriteStatus::Updated;
                    inherit_metadata!(row, stored);
                    if !result.review_reset {
                        row.review_status = stored.review_status.clone();
                    }
                    let previous: Option<String> = stored.property_id.clone().into();
                    if let Some(previous) = previous {
                        self.touch(&Id::parse(&previous)?);
                    }
                }

                $(
                    if let Some(portfolio) = &input.$portfolio {
                        row.portfolio_id = Some(
                            self.ensure_portfolio(source, &input.currency, portfolio)?.to_string(),
                        );
                    }
                )?
                $(
                    if existing.as_ref().is_some_and(|stored| {
                        stored.observation_id.is_some() && stored.property_id != row.property_id
                    }) {
                        return Err(problem(
                            ProblemCode::InvalidValue,
                            "property_id",
                            "Evidence linked to an observation cannot move to a different property.",
                            json!(input.property_id),
                        ).into());
                    }
                    row.observation_id = if let Some(inline) = &input.$observation {
                        let observation = ObservationInput {
                            property_id: input.property_id,
                            source: source.clone(),
                            facts: inline.facts.clone(),
                        };
                        Some(self.write_observation(&observation, kind)?.id.to_string())
                    } else {
                        existing.as_ref().and_then(|stored| stored.observation_id.clone())
                    };
                )?
                $(
                    if let Some(space) = &input.$space {
                        row.space_id = Some(self.ensure_space(
                            &input.property_id, None, &space.identifier,
                            space.kind.as_deref().unwrap_or("suite"), None, None,
                        )?.to_string());
                    }
                )?
                if let Some(stored) = existing {
                    let before = to_value(stored)?;
                    update!(self, $table, before, row);
                    result.revision = row.revision;
                } else {
                    insert!(self, $table, row);
                }
                $(
                    if let Some(items) = &input.$children {
                        let children = items.iter().enumerate().map(|(index, item)| {
                            let role = format!("{}:{index}", $role);
                            let child = child_id(&id, stringify!($child), source, &role);
                            $child_model::to_rows(self, child, &id, item)
                        }).collect::<Result<Vec<_>, _>>()?;
                        replace_children!(
                            self, $child, $child_model, $child::$parent.eq(id.to_string()), children
                        );
                    }
                )?
                $(self.write_listing_identifiers(&id, &input.$identifiers)?;)?
                self.write_parties(kind, &id, source, &input.parties)?;
                if let Some(property) = property {
                    self.touch(&property);
                }
                Ok(result)
            }
        }
    };
}

evidence!(
    write_sale, save_sale, load_sale, sale, SaleRow, NewSale,
    references: [transfer_id => transfer, listing_id => listing, statement_id => operating_statement],
    portfolio: portfolio,
    inline: observation [close_date, purchase_contract_date],
    children: components => sale_component, SaleComponentRow, sale_id, "component",
);
evidence!(
    write_lease, save_lease, load_lease, lease, LeaseRow, NewLease,
    references: [], space: space,
    inline: observation [commencement_date, execution_date],
    children: terms => lease_term, LeaseTermRow, lease_id, "term",
);
evidence!(
    write_listing, save_listing, load_listing, listing, ListingRow, NewListing,
    references: [], space: space,
    inline: observation [on_market_date, listing_contract_date, purchase_contract_date],
    children: events => listing_event, ListingEventRow, listing_id, "event",
    identifiers: identifiers,
);
evidence!(
    write_rent_observation, save_rent_observation, load_rent_observation,
    rent_observation, RentObservationRow, NewRentObservation,
    references: [], space: space,
);
evidence!(
    write_operating_statement, save_operating_statement, load_operating_statement,
    operating_statement, OperatingStatementRow, NewOperatingStatement,
    references: [],
    children: lines => statement_line, StatementLineRow, statement_id, "line",
);
evidence!(
    write_transfer, save_transfer, load_transfer, transfer, TransferRow, NewTransfer,
    references: [parcel_id => parcel],
);
evidence!(
    write_assessment, save_assessment, load_assessment, assessment, AssessmentRow, NewAssessment,
    references: [parcel_id => parcel],
);
