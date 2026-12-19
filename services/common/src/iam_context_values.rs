// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of whether a value SUPPLIED for a condition context key is a value of the
//! data type its supplier declared for it, for every service that takes a request context
//! from its caller.
//!
//! A `Condition` clause does not compare its key's value as text: each family of operators
//! reads both sides as a value of ONE type — an instant, a figure, an address, a truth value,
//! a base-64 body — so a value that is not of the declared type is a value no comparison over
//! that key could be decided from, whatever the clause states. The readings here are therefore
//! the SAME ones [`super::iam_authorization`] reads a value of that type by, rather than a
//! second opinion about what a date or a figure is.
//!
//! What they answer is what the TYPE's values are, which is not always narrower than what one
//! operator of its family compares: the IP type's values are "an IPv4 or IPv6 address or range
//! of IP addresses", and a clause compares the value the request carries as a single address,
//! so a range is a value of the type that no clause over the key then holds for. That is the
//! answer IAM's own two statements give — the member takes a value of the declared type, and
//! the operator decides what it can — and the one case where the two differ is noted on the
//! reading itself ([`names_an_address`]).
//!
//! A LIST type is its element type repeated — each value of the list is one value of that
//! type — so the two spellings of a type are read identically here, and a caller that needs
//! to NAME the declared type keeps that vocabulary with the message it words.

/// Whether `value` is a value of the data type `declared` names.
///
/// `declared` is spelled the way IAM's `ContextKeyTypeEnum` publishes a data type
/// (`string`, `stringList`, `numeric`, `numericList`, `boolean`, `booleanList`, `ip`,
/// `ipList`, `binary`, `binaryList`, `date`, `dateList`). Every value is a value of the
/// STRING type, which is why that type admits everything; a type this does not know is
/// resolved the same way, because a type no reading here covers states nothing about the
/// value that could refuse it.
#[must_use]
pub fn is_of_declared_type(declared: &str, value: &str) -> bool {
    match element_type(declared) {
        "numeric" => super::iam_authorization::number(value).is_some(),
        "boolean" => names_a_truth_value(value),
        "ip" => names_an_address(value),
        "binary" => names_base64(value),
        "date" => super::iam_authorization::instant(value).is_some(),
        _ => true,
    }
}

/// The type one VALUE of the `declared` type is, which is the type itself for a scalar
/// spelling and the element type for a list one: `ContextKeyValues` carries the values of
/// either, so a list type's values are each read as one value of its element type.
fn element_type(declared: &str) -> &str {
    declared.strip_suffix("List").unwrap_or(declared)
}

/// Whether `value` is one of the two truth values: "`Bool` — lets you construct `Condition`
/// elements that restrict access based on comparing a key to `true` or `false`", compared
/// case-insensitively the way the operator compares them.
fn names_a_truth_value(value: &str) -> bool {
    value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false")
}

/// Whether `value` names an IP address or a range of them, which is what a value of the IP type
/// is: "IP address condition operators let you construct `Condition` elements that restrict
/// access based on comparing a key to an IPv4 or IPv6 address or range of IP addresses", and
/// "you can use a /32 prefix size to specify a single IP address" — so both spellings name an
/// address, read by the same two parsers the comparison reads its own two sides with
/// (`super::iam_authorization`'s `in_network`, which reads an address on the side the request
/// carries and a network on the side the clause states).
///
/// A RANGE is therefore a value of this type that a clause over the key does not hold for: the
/// comparison reads the request's side as one address, and a range is not one. Admitting it is
/// what the member states — it takes a value of the declared type — and refusing the request
/// over it would refuse a value IAM's own vocabulary for the type covers.
fn names_an_address(value: &str) -> bool {
    let value = value.trim();
    value.parse::<::std::net::IpAddr>().is_ok() || value.parse::<::ipnet::IpNet>().is_ok()
}

/// Whether `value` is base-64 encoded data, which is the form a BINARY value is stated in:
/// "it compares the value of the specified key byte for byte against a base-64 encoded
/// representation of the binary value in the policy", so a body that is not that encoding is
/// no binary value — read by the same decoder the comparison itself reads both sides with
/// ([`super::iam_authorization::binary`]).
fn names_base64(value: &str) -> bool {
    super::iam_authorization::binary(value).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value is of its declared type exactly where the operator family of that type could
    /// decide a clause from it, for every type `ContextKeyTypeEnum` publishes and for its
    /// list spelling alike.
    ///
    /// The rows span the types and, within each, the forms a value of it takes and the ones
    /// that are of another type — no single value is the specification.
    #[test]
    fn a_value_is_of_its_declared_type_where_a_clause_of_that_type_could_compare_it() {
        // (declared type, value, whether the value is one of that type)
        let cases: &[(&str, &str, bool)] = &[
            ("string", "anything at all", true),
            ("string", "", true),
            ("stringList", "6", true),
            ("numeric", "30", true),
            ("numeric", "-1.5", true),
            ("numeric", "thirty", false),
            ("numeric", "", false),
            ("numericList", "0", true),
            ("numericList", "1 2", false),
            ("boolean", "true", true),
            ("boolean", "FALSE", true),
            ("boolean", "yes", false),
            ("booleanList", "false", true),
            ("ip", "198.51.100.7", true),
            ("ip", "198.51.100.0/24", true),
            ("ip", "2001:db8::1", true),
            ("ip", "198.51.100.256", false),
            ("ipList", "::/0", true),
            ("binary", "QUJD", true),
            ("binary", "QQ==", true),
            ("binary", "not base 64!", false),
            ("binaryList", "", true),
            ("date", "2024-01-02T03:04:05Z", true),
            ("date", "1700000000", true),
            // "One of the W3C implementations of the ISO 8601 date formats": a date with no
            // time of day is one of them, and names that date's own midnight UTC.
            ("date", "2024-01-02", true),
            ("date", "2024-13-02", false),
            ("date", "the day after", false),
            ("dateList", "2024-01-02T03:04:05+01:00", true),
            // A type no reading covers states nothing that could refuse a value.
            ("conjecture", "anything at all", true),
        ];
        for (declared, value, expected) in cases {
            let actual = is_of_declared_type(declared, value);
            assert_eq!(
                actual, *expected,
                "case {declared} {value:?}: expected is_of_declared_type {expected}, got \
                 {actual}"
            );
        }
    }
}
