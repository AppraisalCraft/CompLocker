pub mod address;
pub mod catalog;
pub mod clock;
pub mod data_dictionary;
mod dictionary_names;
pub mod input;
pub mod validate;

pub mod date;
pub mod derived;
pub mod geography;
pub mod id;
pub mod matching;
pub mod money;
pub mod naming;
pub mod problem;
pub mod resolver;
pub mod units;
pub mod vocabulary;

#[cfg(test)]
mod tests {
    use crate::{
        date::PartialDate,
        id::Id,
        money::{Currency, Money},
        problem::ProblemCode,
        units::{
            Area, AreaUnit, Length, LengthUnit, from_square_meters, to_meters, to_square_meters,
        },
    };
    use jiff::civil::date;
    use serde_json::json;

    #[test]
    fn derived_ids_are_stable_and_distinct() {
        let locker = Id::parse("018f7462-33cf-7c00-8000-000000000000").unwrap();
        let document = Id::for_document(&locker, "AB12");
        assert_eq!(document.to_string(), "796d1f17-2b0d-5c16-8264-9873e25e3caa");
        assert_eq!(document, Id::for_document(&locker, "ab12"));
        assert_eq!(
            Id::derived(&document, "sale", "p. 3 #1", ""),
            Id::derived(&document, "sale", "P.  3 #1 ", "")
        );
        assert_ne!(
            Id::derived(&document, "sale", "p. 3 #1", ""),
            Id::derived(&document, "sale", "p. 3 #2", "")
        );
        assert_ne!(
            Id::derived(&document, "sale", "p. 3 #1", ""),
            Id::derived(&document, "sale", "p. 3 #1", "observation")
        );
    }

    #[test]
    fn money_parses_and_prints_exactly() {
        assert_eq!(Money::parse("425000.00").unwrap().0, 4_250_000_000);
        assert_eq!(Money::parse("24.375").unwrap().0, 243_750);
        assert_eq!(Money::parse("-0.50").unwrap().0, -5_000);
        assert_eq!(Money(243_750).to_decimal_string(), "24.375");
        assert_eq!(Money(-5_000).to_decimal_string(), "-0.50");
        assert_eq!(Money(4_250_000_000).to_decimal_string(), "425000.00");
    }

    #[test]
    fn money_rejects_excess_precision_and_overflow() {
        for bad in ["1.23456", "1e3", "$5", "", "8,250,000", "922337203685478"] {
            assert_eq!(
                Money::parse(bad).unwrap_err().code,
                ProblemCode::InvalidValue
            );
        }
    }

    #[test]
    fn money_extremes_print_exactly() {
        assert_eq!(Money(i64::MIN).to_decimal_string(), "-922337203685477.5808");
        assert_eq!(Money::parse("922337203685477.5807").unwrap().0, i64::MAX);
        assert_eq!(Money::parse("-922337203685477.5808").unwrap().0, i64::MIN);
    }

    #[test]
    fn area_conversion_is_exact_and_reversible() {
        assert!((to_square_meters(1850.0, AreaUnit::SquareFeet) - 171.870624).abs() < 1e-9);
        assert!(
            (from_square_meters(
                to_square_meters(48200.0, AreaUnit::SquareFeet),
                AreaUnit::SquareFeet
            ) - 48200.0)
                .abs()
                < 1e-6
        );
        assert_eq!(
            from_square_meters(192.90304, AreaUnit::SquareMeters),
            192.90304
        );
        assert!((to_meters(10.0, LengthUnit::Yards) - 9.144).abs() < 1e-12);
        assert!((to_square_meters(0.85, AreaUnit::Acres) - 3439.82795904).abs() < 1e-8);
        assert_eq!(to_meters(10.0, LengthUnit::Feet), 3.048);
    }

    #[test]
    fn partial_dates_parse_with_precision() {
        let parse = |text| PartialDate::parse(text).unwrap();
        assert_eq!(
            parse("2021-06").interval(),
            (date(2021, 6, 1), date(2021, 6, 30))
        );
        assert_eq!(
            parse("2021-Q2").interval(),
            (date(2021, 4, 1), date(2021, 6, 30))
        );
        assert_eq!(
            parse("2021").interval(),
            (date(2021, 1, 1), date(2021, 12, 31))
        );
        assert_ne!(parse("2021"), parse("2021-01-01"));
        for s in ["2021-06-15", "2021-06", "2021-Q2", "2021"] {
            assert_eq!(parse(s).to_wire(), s);
        }
        for bad in ["2024-02-31", "2021-Q5", "06/2021", "21", "March 2025"] {
            assert!(PartialDate::parse(bad).is_err());
        }
    }

    #[test]
    fn wire_types_round_trip_through_serde() {
        fn round_trip<
            T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
        >(
            value: T,
            wire: serde_json::Value,
        ) {
            assert_eq!(serde_json::to_value(&value).unwrap(), wire);
            assert_eq!(serde_json::from_value::<T>(wire).unwrap(), value);
        }
        round_trip(Money(243_750), json!("24.375"));
        round_trip(
            Area {
                value: 1850.0,
                unit: AreaUnit::SquareFeet,
            },
            json!({"value": 1850.0, "unit": "square_feet"}),
        );
        round_trip(PartialDate::parse("2021-Q2").unwrap(), json!("2021-Q2"));
    }
    #[test]
    fn schemas_expose_value_kinds_to_the_validator() {
        for (schema, kind) in [
            (schemars::schema_for!(Money), "money"),
            (schemars::schema_for!(Currency), "currency"),
            (schemars::schema_for!(Area), "area"),
            (schemars::schema_for!(Length), "length"),
            (schemars::schema_for!(PartialDate), "partial_date"),
        ] {
            assert_eq!(schema.get("x-kind"), Some(&json!(kind)));
        }
        assert!(serde_json::from_value::<Currency>(json!("usd")).is_err());
        assert!(
            serde_json::from_value::<Area>(json!({"value": -1, "unit": "square_feet"})).is_err()
        );
        assert!(serde_json::from_value::<Length>(json!({"value": 1, "unit": "acres"})).is_err());
    }
}
