use crate::{
    input::{GrossRent, Rate},
    money::Money,
    units::{Area, AreaUnit, from_square_meters, to_square_meters},
    vocabulary::MonthYear,
};
use rust_decimal::{Decimal, RoundingStrategy, prelude::FromPrimitive};
use serde_json::{Map, Value, json};

#[derive(Debug, Default)]
pub struct SaleFacts {
    pub price: Option<Money>,
    pub gross_rent: Option<GrossRent>,
    pub building_area: Option<Area>,
    pub land_area: Option<Area>,
    pub per_area_unit: Option<AreaUnit>,
    pub unit_count: Option<i64>,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LeaseFacts {
    pub rent: Option<Rate>,
    pub term_months: Option<i32>,
    pub free_rent_months: Option<f64>,
    pub steps: Vec<RentStep>,
    pub has_escalation_rules: bool,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RentStep {
    pub from_month: i32,
    pub rent: Money,
}

pub fn sale_metrics(facts: &SaleFacts) -> Map<String, Value> {
    let mut metrics = Map::new();
    let Some(price) = facts.price.map(decimal_money) else {
        return metrics;
    };
    if let Some(area) = facts.building_area {
        let unit = facts.per_area_unit.unwrap_or(area.unit);
        let value = if unit == area.unit {
            area.value
        } else {
            from_square_meters(to_square_meters(area.value, area.unit), unit)
        };
        if let Some(amount) = Decimal::from_f64(value).and_then(|area| ratio(price, area)) {
            metrics.insert(
                "price_per_building_area".into(),
                json!({"amount": amount, "per": unit}),
            );
        }
    }
    if let Some(area) = facts.land_area
        && let Some(amount) = Decimal::from_f64(area.value).and_then(|area| ratio(price, area))
    {
        metrics.insert(
            "price_per_land_area".into(),
            json!({"amount": amount, "per": area.unit}),
        );
    }
    if let Some(amount) = facts
        .unit_count
        .and_then(|count| ratio(price, Decimal::from(count)))
    {
        metrics.insert("price_per_unit".into(), json!(amount));
    }
    if let Some(rent) = &facts.gross_rent {
        let annual_rent = decimal_money(rent.amount)
            * if rent.period == MonthYear::Month {
                Decimal::from(12)
            } else {
                Decimal::ONE
            };
        if let Some(amount) = ratio(price, annual_rent) {
            metrics.insert("gross_rent_multiplier".into(), json!(amount));
        }
    }
    metrics
}

pub fn lease_metrics(facts: &LeaseFacts) -> Map<String, Value> {
    let mut metrics = Map::new();
    if let Some(rent) = &facts.rent
        && let Some(amount) = net_effective_rent(facts, rent.amount)
    {
        metrics.insert(
            "net_effective_rent".into(),
            json!({
                "amount": amount, "basis": rent.basis, "period": rent.period,
            }),
        );
        metrics.insert("net_effective_rent_basis".into(), json!("free_rent_only"));
    }
    metrics
}

fn net_effective_rent(facts: &LeaseFacts, base_rent: Money) -> Option<String> {
    let term = facts.term_months?;
    if facts.has_escalation_rules || term <= 0 {
        return None;
    }
    let mut steps: Vec<_> = facts
        .steps
        .iter()
        .filter(|step| step.from_month <= term)
        .collect();
    steps.sort_by_key(|step| step.from_month);
    let mut next_month = 1;
    let mut current_rent = decimal_money(base_rent);
    let mut first_month_rent = current_rent;
    let mut total = Decimal::ZERO;
    // Multiply each constant-rent interval by its length.
    for step in steps {
        let month = step.from_month.max(1);
        total += current_rent * Decimal::from(month - next_month);
        current_rent = decimal_money(step.rent);
        next_month = month;
        if month == 1 {
            first_month_rent = current_rent;
        }
    }
    total += current_rent * Decimal::from(term - next_month + 1);
    let free_months = Decimal::from_f64(facts.free_rent_months.unwrap_or(0.0))?;
    let free_rent = free_months.checked_mul(first_month_rent)?;
    ratio(total.checked_sub(free_rent)?, Decimal::from(term))
}

fn decimal_money(money: Money) -> Decimal {
    Decimal::new(money.0, 4)
}

fn ratio(numerator: Decimal, denominator: Decimal) -> Option<String> {
    let amount = numerator.checked_div(denominator)?;
    let rounded = amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    Some(format!("{rounded:.2}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocabulary::{GrossRentKind, RentBasis, RentPeriod};

    fn money(amount: &str) -> Money {
        Money::parse(amount).unwrap()
    }

    #[test]
    fn sale_metrics_use_reported_units() {
        let mut facts = SaleFacts {
            price: Some(money("12500000.00")),
            building_area: Some(Area {
                value: 48200.0,
                unit: AreaUnit::SquareFeet,
            }),
            gross_rent: Some(GrossRent {
                amount: money("1250000"),
                period: MonthYear::Year,
                kind: GrossRentKind::Actual,
            }),
            ..SaleFacts::default()
        };
        let metrics = sale_metrics(&facts);
        assert_eq!(
            metrics["price_per_building_area"],
            json!({"amount": "259.34", "per": "square_feet"})
        );
        assert_eq!(metrics["gross_rent_multiplier"], json!("10.00"));
        facts.price = Some(money("12000000"));
        let rent = facts.gross_rent.as_mut().unwrap();
        rent.amount = money("100000");
        rent.period = MonthYear::Month;
        assert_eq!(
            sale_metrics(&facts)["gross_rent_multiplier"],
            json!("10.00")
        );

        let mut facts = SaleFacts {
            price: Some(money("5100000")),
            land_area: Some(Area {
                value: 0.85,
                unit: AreaUnit::Acres,
            }),
            per_area_unit: Some(AreaUnit::SquareFeet),
            ..SaleFacts::default()
        };
        assert_eq!(
            sale_metrics(&facts)["price_per_land_area"],
            json!({"amount": "6000000.00", "per": "acres"})
        );
        facts.price = Some(money("4800000"));
        facts.unit_count = Some(24);
        assert_eq!(sale_metrics(&facts)["price_per_unit"], json!("200000.00"));
        facts.price = Some(money("0.12"));
        facts.unit_count = Some(8);
        assert_eq!(sale_metrics(&facts)["price_per_unit"], json!("0.02"));
    }

    #[test]
    fn price_per_area_converts_units_on_request() {
        let mut facts = SaleFacts {
            price: Some(money("12500000")),
            building_area: Some(Area {
                value: 4477.926528,
                unit: AreaUnit::SquareMeters,
            }),
            per_area_unit: Some(AreaUnit::SquareFeet),
            ..SaleFacts::default()
        };
        assert_eq!(
            sale_metrics(&facts)["price_per_building_area"],
            json!({"amount": "259.34", "per": "square_feet"})
        );
        facts.per_area_unit = None;
        assert_eq!(
            sale_metrics(&facts)["price_per_building_area"],
            json!({"amount": "2791.47", "per": "square_meters"})
        );
    }

    #[test]
    fn metrics_are_absent_without_a_denominator() {
        let mut facts = SaleFacts {
            price: Some(money("100")),
            ..SaleFacts::default()
        };
        assert!(sale_metrics(&facts).is_empty());
        facts.building_area = Some(Area {
            value: 0.0,
            unit: AreaUnit::SquareFeet,
        });
        facts.land_area = Some(Area {
            value: 0.0,
            unit: AreaUnit::Acres,
        });
        facts.unit_count = Some(0);
        facts.gross_rent = Some(GrossRent {
            amount: money("0"),
            period: MonthYear::Month,
            kind: GrossRentKind::Actual,
        });
        assert!(sale_metrics(&facts).is_empty());
        facts.price = None;
        facts.unit_count = Some(1);
        assert!(sale_metrics(&facts).is_empty());
        facts.price = Some(money("0"));
        assert_eq!(sale_metrics(&facts)["price_per_unit"], json!("0.00"));
    }

    #[test]
    fn net_effective_rent_spreads_free_months() {
        let mut facts = LeaseFacts {
            rent: Some(Rate {
                amount: money("38.50"),
                basis: RentBasis::PerSquareFoot,
                period: RentPeriod::Year,
            }),
            term_months: Some(84),
            free_rent_months: Some(4.0),
            ..LeaseFacts::default()
        };
        let metrics = lease_metrics(&facts);
        assert_eq!(
            metrics["net_effective_rent"],
            json!({"amount": "36.67", "basis": "per_square_foot", "period": "year"})
        );
        assert_eq!(metrics["net_effective_rent_basis"], json!("free_rent_only"));
        facts.term_months = Some(60);
        facts.free_rent_months = Some(0.0);
        facts.steps = vec![
            RentStep {
                from_month: 37,
                rent: money("33"),
            },
            RentStep {
                from_month: 1,
                rent: money("30"),
            },
        ];
        assert_eq!(
            lease_metrics(&facts)["net_effective_rent"]["amount"],
            json!("31.20")
        );
        facts.free_rent_months = Some(1.0);
        assert_eq!(
            lease_metrics(&facts)["net_effective_rent"]["amount"],
            json!("30.70")
        );
        facts.has_escalation_rules = true;
        assert!(lease_metrics(&facts).is_empty());
        facts.has_escalation_rules = false;
        facts.term_months = None;
        assert!(lease_metrics(&facts).is_empty());
        facts.term_months = Some(0);
        assert!(lease_metrics(&facts).is_empty());
    }
}
