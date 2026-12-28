//! Typed values: what goes into a tool field or a dimension. Numbers with
//! optional units (`12`, `12.5mm`, `1/2in`, `30deg`), plain arithmetic
//! (`=40/2`, `10+2.5`, `(3+1)*2in`) and the part's variables (`=width/2`):
//! the language is `cad_core::expr`, shared by every numeric field. A
//! bare number is in the document's unit for a length (`Units::read`) and
//! degrees for an angle. A unit
//! at the end of a product applies to the whole product (`1/2in` is half an
//! inch), inside one to its factor.

use crate::tools::FieldKind;
use cad_core::expr::{self, ExprError, Kind};
use cad_core::units::{NoScope, Scope, Units};
use cad_words::sketch::entry as words;

/// The expression kind of a field.
pub fn kind_of(kind: FieldKind) -> Kind {
    match kind {
        FieldKind::Length => Kind::Length,
        FieldKind::Angle => Kind::Angle,
        FieldKind::Count | FieldKind::Factor | FieldKind::Percent => Kind::Number,
    }
}

/// Parses `text` as a length (mm) or an angle (degrees), a bare number in
/// the document's `units`. A variable's name is an error here:
/// [`parse_with`] knows the part's variables.
pub fn parse(text: &str, kind: FieldKind, units: Units) -> Result<f64, ExprError> {
    parse_with(text, kind, units, &NoScope)
}

/// Parses `text` with the part's variables: `=width/2` as well as
/// `12.5mm`, through the document's `units` (`Units::read`, the one way a
/// typed value reads).
pub fn parse_with(
    text: &str,
    kind: FieldKind,
    units: Units,
    scope: &dyn Scope,
) -> Result<f64, ExprError> {
    units.read(text, kind_of(kind).into(), scope)
}

/// Whether `text` names a variable: the field is then bound to it and
/// follows it (a plain value, `=40/2` included, is not).
pub fn is_bound(text: &str) -> bool {
    expr::parse(text).is_ok_and(|e| e.is_bound())
}

/// Whether `c` can start or continue a typed value (the UI opens a field
/// on the first such key while a tool is active).
pub fn starts_value(c: char) -> bool {
    c.is_ascii_digit()
        || matches!(c, '.' | '-' | '=' | '(')
        || (c == ',' && cad_words::decimal_comma())
}

/// What a field says under it of a length of none or less.
pub const NOT_A_LENGTH: cad_words::Msg = words::A_LENGTH_MUST_BE_MORE_THAN;

/// Why `value` cannot go into a field of `kind`, in the words the field
/// shows under it; `None` when it can. A length (a line's, a radius, a
/// width, an offset's distance, a dimension's) is more than zero: a tool
/// took none or less as nothing typed, and Enter then ended its chain
/// with nothing said. Angles and counts take any value
/// (a tool clamps a count itself).
pub fn refused(kind: Kind, value: f64) -> Option<cad_words::Msg> {
    (kind == Kind::Length && value <= 0.0).then_some(NOT_A_LENGTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len(s: &str) -> f64 {
        parse(s, FieldKind::Length, Units::MM).unwrap()
    }

    #[test]
    fn numbers_units_and_arithmetic() {
        assert_eq!(len("12"), 12.0);
        assert_eq!(len(" 12.5mm "), 12.5);
        assert_eq!(len("1/2in"), 12.7);
        assert!((len("2in*3") - 152.4).abs() < 1e-9);
        assert_eq!(len("10mm+1in"), 35.4);
        assert_eq!(len("(1/2)in"), 12.7);
        assert_eq!(len("=40/2"), 20.0);
        assert_eq!(len("10+2.5*2"), 15.0);
        assert_eq!(len("2cm"), 20.0);
        assert_eq!(parse("30", FieldKind::Angle, Units::MM).unwrap(), 30.0);
        assert_eq!(parse("30°", FieldKind::Angle, Units::MM).unwrap(), 30.0);
        assert!(parse("12kg", FieldKind::Length, Units::MM).is_err());
        assert!(parse("12 +", FieldKind::Length, Units::MM).is_err());
        assert!(parse("", FieldKind::Length, Units::MM).is_err());
        assert!(parse("1/0", FieldKind::Length, Units::MM).is_err());
        assert!(parse("=width/2", FieldKind::Length, Units::MM).is_err());
        let vars = vec![cad_core::document::Variable {
            name: "width".into(),
            expression: "40".into(),
            value: 40.0,
            ..Default::default()
        }];
        assert_eq!(
            parse_with(
                "=width/2",
                FieldKind::Length,
                Units::MM,
                &cad_core::units::Vars(&vars)
            ),
            Ok(20.0)
        );
        assert!(is_bound("=width/2") && !is_bound("=40/2"));
    }

    /// A length of none or less is refused, saying so; an
    /// angle or a count of any value is taken.
    #[test]
    fn a_length_of_zero_or_less_is_refused_saying_why() {
        let length = kind_of(FieldKind::Length);
        assert_eq!(refused(length, 0.0), Some(NOT_A_LENGTH));
        assert_eq!(refused(length, -5.0), Some(NOT_A_LENGTH));
        assert_eq!(refused(length, len("10-12")), Some(NOT_A_LENGTH));
        assert_eq!(refused(length, 0.001), None);
        assert_eq!(refused(kind_of(FieldKind::Angle), 0.0), None);
        assert_eq!(refused(kind_of(FieldKind::Angle), -30.0), None);
        assert_eq!(refused(kind_of(FieldKind::Count), 0.0), None);
    }
}
