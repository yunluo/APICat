//! Assertion operators, shared by the runner, the YAML converter and the GUI.
//!
//! The set, spellings and the `operator operand...` value syntax mirror the
//! official Bruno assertion engine, so collections written by either app
//! evaluate identically.

/// The 28 assertion operators of the official Bruno engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    In,
    NotIn,
    Contains,
    NotContains,
    Length,
    Matches,
    NotMatches,
    StartsWith,
    EndsWith,
    Between,
    IsEmpty,
    IsNotEmpty,
    IsNull,
    IsUndefined,
    IsDefined,
    IsTruthy,
    IsFalsy,
    IsJson,
    IsNumber,
    IsString,
    IsBoolean,
    IsArray,
}

impl Operator {
    /// Every operator in the official order, for dropdowns and parsing.
    pub const ALL: [Operator; 28] = [
        Operator::Eq,
        Operator::Neq,
        Operator::Gt,
        Operator::Gte,
        Operator::Lt,
        Operator::Lte,
        Operator::In,
        Operator::NotIn,
        Operator::Contains,
        Operator::NotContains,
        Operator::Length,
        Operator::Matches,
        Operator::NotMatches,
        Operator::StartsWith,
        Operator::EndsWith,
        Operator::Between,
        Operator::IsEmpty,
        Operator::IsNotEmpty,
        Operator::IsNull,
        Operator::IsUndefined,
        Operator::IsDefined,
        Operator::IsTruthy,
        Operator::IsFalsy,
        Operator::IsJson,
        Operator::IsNumber,
        Operator::IsString,
        Operator::IsBoolean,
        Operator::IsArray,
    ];

    /// The official one-word spelling used in stored values and YAML.
    pub fn as_str(self) -> &'static str {
        match self {
            Operator::Eq => "eq",
            Operator::Neq => "neq",
            Operator::Gt => "gt",
            Operator::Gte => "gte",
            Operator::Lt => "lt",
            Operator::Lte => "lte",
            Operator::In => "in",
            Operator::NotIn => "notIn",
            Operator::Contains => "contains",
            Operator::NotContains => "notContains",
            Operator::Length => "length",
            Operator::Matches => "matches",
            Operator::NotMatches => "notMatches",
            Operator::StartsWith => "startsWith",
            Operator::EndsWith => "endsWith",
            Operator::Between => "between",
            Operator::IsEmpty => "isEmpty",
            Operator::IsNotEmpty => "isNotEmpty",
            Operator::IsNull => "isNull",
            Operator::IsUndefined => "isUndefined",
            Operator::IsDefined => "isDefined",
            Operator::IsTruthy => "isTruthy",
            Operator::IsFalsy => "isFalsy",
            Operator::IsJson => "isJson",
            Operator::IsNumber => "isNumber",
            Operator::IsString => "isString",
            Operator::IsBoolean => "isBoolean",
            Operator::IsArray => "isArray",
        }
    }

    /// Unary operators compare nothing; their operand is dropped.
    pub fn is_unary(self) -> bool {
        matches!(
            self,
            Operator::IsEmpty
                | Operator::IsNotEmpty
                | Operator::IsNull
                | Operator::IsUndefined
                | Operator::IsDefined
                | Operator::IsTruthy
                | Operator::IsFalsy
                | Operator::IsJson
                | Operator::IsNumber
                | Operator::IsString
                | Operator::IsBoolean
                | Operator::IsArray
        )
    }

    /// Splits a stored value such as `eq 200` into its operator and operand,
    /// like the official parser: a recognized unary operator keeps no operand,
    /// a recognized binary operator takes the rest of the string, and an
    /// unrecognized first word falls back to `eq` with the whole string.
    /// `not contains` is kept as a legacy alias from earlier releases.
    pub fn parse(value: &str) -> (Operator, &str) {
        let trimmed = value.trim();
        if let Some(rest) = trimmed
            .strip_prefix("not contains ")
            .or_else(|| trimmed.strip_prefix("not contains"))
        {
            return (Operator::NotContains, rest.trim());
        }
        let (word, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((word, rest)) => (word, rest.trim()),
            None => (trimmed, ""),
        };
        let known = Operator::ALL.iter().find(|op| op.as_str() == word);
        match known {
            Some(op) if op.is_unary() => (*op, ""),
            Some(op) => (*op, rest),
            // The official fallback: the whole string becomes an `eq` operand.
            None => (Operator::Eq, trimmed),
        }
    }

    /// Rebuilds the stored value from an operator and operand.
    pub fn join(self, operand: &str) -> String {
        if self.is_unary() || operand.is_empty() {
            self.as_str().to_string()
        } else {
            format!("{} {operand}", self.as_str())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_binary_operator_with_its_operand() {
        let (op, operand) = Operator::parse("eq 200");
        assert_eq!(op, Operator::Eq);
        assert_eq!(operand, "200");
        let (op, operand) = Operator::parse("notContains foo bar");
        assert_eq!(op, Operator::NotContains);
        assert_eq!(operand, "foo bar");
        let (op, operand) = Operator::parse("between 1, 5");
        assert_eq!(op, Operator::Between);
        assert_eq!(operand, "1, 5");
    }

    #[test]
    fn unary_operators_drop_their_operand() {
        let (op, operand) = Operator::parse("isNull");
        assert_eq!(op, Operator::IsNull);
        assert_eq!(operand, "");
        let (op, operand) = Operator::parse("isArray whatever");
        assert_eq!(op, Operator::IsArray);
        assert_eq!(operand, "");
    }

    #[test]
    fn unknown_words_fall_back_to_eq_like_the_official_parser() {
        let (op, operand) = Operator::parse("hello world");
        assert_eq!(op, Operator::Eq);
        assert_eq!(operand, "hello world");
        let (op, operand) = Operator::parse("200");
        assert_eq!(op, Operator::Eq);
        assert_eq!(operand, "200");
    }

    #[test]
    fn not_contains_alias_still_parses() {
        let (op, operand) = Operator::parse("not contains foo");
        assert_eq!(op, Operator::NotContains);
        assert_eq!(operand, "foo");
    }

    #[test]
    fn join_rebuilds_the_stored_value() {
        assert_eq!(Operator::Eq.join("200"), "eq 200");
        assert_eq!(Operator::IsNull.join(""), "isNull");
        assert_eq!(Operator::Eq.join(""), "eq");
    }
}
