// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN slot types Amazon Lex V2 publishes, which are the only slot types a slot may
//! elicit values for without the bot defining one.
//!
//! The modelled `BuiltInOrCustomSlotTypeId`
//! (`smithy_query(query="shape",shape="BuiltInOrCustomSlotTypeId")`) admits two forms —
//! `AMAZON.<name>` and a plain id — so a reference carrying the Amazon prefix
//! ([`super::BUILT_IN_SLOT_TYPE_PREFIX`]) names a slot type Amazon Lex supplies rather than
//! one of the locale's own. The FORM alone does not make it one: the signature has to name a
//! slot type Amazon Lex really publishes, and the catalogue below is that list, as the Amazon
//! Lex V2 documentation of its built-in slot types publishes it. A signature outside it
//! resolves to no slot type at all, exactly as an id naming no custom slot type of the locale
//! does.

/// Every signature Amazon Lex V2 publishes a built-in slot type under.
///
/// Source: the Amazon Lex V2 documentation of its built-in slot types — the same catalogue
/// `ListBuiltInSlotTypes` reads back. Sorted by signature, which is the order that listing's
/// own `SlotTypeSignature` sort attribute names.
pub const BUILT_IN_SLOT_TYPE_SIGNATURES: &[&str] = &[
    "AMAZON.AlphaNumeric",
    "AMAZON.City",
    "AMAZON.Confirmation",
    "AMAZON.Country",
    "AMAZON.Date",
    "AMAZON.Duration",
    "AMAZON.EmailAddress",
    "AMAZON.FirstName",
    "AMAZON.FreeFormInput",
    "AMAZON.LastName",
    "AMAZON.Number",
    "AMAZON.Percentage",
    "AMAZON.PhoneNumber",
    "AMAZON.State",
    "AMAZON.StreetName",
    "AMAZON.Time",
    "AMAZON.UKPostalCode",
];

/// Does `slot_type_id` name a built-in slot type this service publishes
/// ([`BUILT_IN_SLOT_TYPE_SIGNATURES`])?
///
/// The comparison is exact: the signatures are published values, so a near miss — another
/// case, another name, a signature Amazon Lex publishes no slot type under — names none.
#[must_use]
pub fn is_published_built_in_slot_type(slot_type_id: &str) -> bool {
    BUILT_IN_SLOT_TYPE_SIGNATURES.contains(&slot_type_id)
}

#[cfg(test)]
mod tests {
    use super::super::{is_built_in_slot_type, SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE};
    use super::*;

    /// RULE: a reference in the Amazon form resolves only when the catalogue publishes a slot
    /// type under that exact signature; the form alone resolves to nothing.
    #[test]
    fn only_a_published_built_in_slot_type_signature_resolves() {
        // (case, the reference, whether Amazon Lex publishes a slot type under it)
        let rows: [(&str, &str, bool); 8] = [
            // Entries of the catalogue the issue's traces do not cite.
            ("a duration", "AMAZON.Duration", true),
            ("a postal code", "AMAZON.UKPostalCode", true),
            ("free-form input", "AMAZON.FreeFormInput", true),
            ("a name no built-in slot type carries", "AMAZON.NotASlotType", false),
            ("the Amazon namespace alone", "AMAZON.", false),
            // A built-in INTENT signature is not a slot type signature.
            ("a built-in intent", "AMAZON.HelpIntent", false),
            ("another case of a published signature", "AMAZON.NUMBER", false),
            ("a custom slot type id", "PizzaSizes", false),
        ];

        for (case, slot_type_id, published) in rows {
            assert_eq!(
                is_published_built_in_slot_type(slot_type_id),
                published,
                "case {case:?}: expected published={published}, got {:?}",
                is_published_built_in_slot_type(slot_type_id)
            );
        }
    }

    /// RULE: every published signature carries the prefix the modelled shape gives a built-in
    /// reference, the catalogue lists each of them once, and the one signature a custom slot
    /// type may extend is one of them.
    #[test]
    fn the_catalogue_holds_each_published_signature_once() {
        let mut seen: Vec<&str> = Vec::new();
        for signature in BUILT_IN_SLOT_TYPE_SIGNATURES {
            assert!(
                is_built_in_slot_type(signature),
                "case {signature:?}: expected the modelled built-in form, got {signature:?}"
            );
            assert!(
                !seen.contains(signature),
                "case {signature:?}: expected one entry per signature, got a second"
            );
            seen.push(signature);
        }
        assert!(
            is_published_built_in_slot_type(SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE),
            "the signature a custom slot type may extend must be a published built-in, got \
             {SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE:?}"
        );
    }
}
