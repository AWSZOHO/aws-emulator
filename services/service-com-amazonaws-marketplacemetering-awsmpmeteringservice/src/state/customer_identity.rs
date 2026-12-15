// SPDX-License-Identifier: CC0-1.0

//! How a usage record names the buyer its usage is billed to.
//!
//! A record identifies ONE buyer with a PAIR of members, either of which names that
//! buyer on its own: `UsageRecord$CustomerIdentifier` "represents an individual buyer in
//! your application" and `UsageRecord$CustomerAWSAccountId` "specifies the AWS account ID
//! of the buyer". A record may carry one, the other, or both — the second member exists
//! because "`CustomerIdentifier` is not supported for new SaaS product integrations" — so
//! the pair is one identity in two forms, not two candidate buyers to choose between.
//!
//! Every decision about whether a stored object belongs to a record's buyer — the
//! product's entitlement set, a granted license — is therefore taken over the WHOLE pair:
//! the buyer is named when ANY form the record carries is a form the stored object holds.
//! Choosing one preferred form first would answer "not this buyer" for an object stored
//! under the other form, which the record names just as plainly.
//!
//! The ledger's de-duplication index is one of those stored objects: a metering record is
//! indexed under EVERY form its buyer is named by, and a lookup is taken over the whole
//! pair, so the same buyer reported once by each form is one record's usage, not two.

/// The pair of members one usage record identifies its buyer by, each borrowed from the
/// record and EMPTY where the record carries no such form (`CustomerIdentifier` has a `""`
/// default, which identifies nobody, and `CustomerAWSAccountId` is optional).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CustomerIdentity<'a> {
    /// The legacy `CustomerIdentifier` form.
    pub customer_identifier: &'a str,
    /// The buyer's AWS account id form.
    pub customer_aws_account_id: &'a str,
}

impl<'a> CustomerIdentity<'a> {
    /// The identity a record's two optional members carry.
    #[must_use]
    pub fn new(
        customer_identifier: Option<&'a str>,
        customer_aws_account_id: Option<&'a str>,
    ) -> Self {
        Self {
            customer_identifier: customer_identifier.unwrap_or_default(),
            customer_aws_account_id: customer_aws_account_id.unwrap_or_default(),
        }
    }

    /// Every form this identity names its buyer by — the members that carry a value, so
    /// an identity naming nobody yields nothing.
    pub fn forms(self) -> impl Iterator<Item = &'a str> {
        [self.customer_identifier, self.customer_aws_account_id]
            .into_iter()
            .filter(|form| !form.is_empty())
    }

    /// Whether the record named no buyer at all: neither form carries a value.
    #[must_use]
    pub fn names_nobody(self) -> bool {
        self.forms().next().is_none()
    }

    /// Whether `named` — a buyer as some stored object holds it — is one of the forms
    /// this record named its buyer by. An empty `named` holds no buyer, so it names none.
    #[must_use]
    pub fn names(self, named: &str) -> bool {
        !named.is_empty() && self.forms().any(|form| form == named)
    }

    /// Whether any form of this identity is in a set of buyers held in either form, such
    /// as a product's entitled customers.
    ///
    /// A set the caller holds, like the stored objects [`Self::names`] judges, is read
    /// over the WHOLE pair: the buyer is named when ANY form the record carries is a form
    /// the set holds.
    #[must_use]
    pub fn in_set(self, buyers: &::std::collections::BTreeSet<String>) -> bool {
        self.forms().any(|form| buyers.contains(form))
    }

    /// One form to NAME this buyer in a sentence addressed to the caller: the legacy
    /// identifier when the record carried one, otherwise the account id. `None` for a
    /// record that named nobody.
    ///
    /// This is WORDING, not a decision about who the buyer is and not a key: decisions
    /// read the whole pair through [`Self::names`] and [`Self::in_set`], and a stored
    /// object is indexed under EVERY form its buyer is named by, so no lookup has to
    /// guess which form to prefer.
    #[must_use]
    pub fn named_form(self) -> Option<&'a str> {
        self.forms().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_form_names_the_buyer_and_neither_names_nobody() {
        let both = CustomerIdentity::new(Some("Lp8TgKBdc2w"), Some("315241236658"));
        assert!(
            both.names("315241236658"),
            "a record carrying both forms names the buyer by its account id, got {both:?}"
        );
        assert!(
            both.names("Lp8TgKBdc2w"),
            "a record carrying both forms names the buyer by its identifier, got {both:?}"
        );
        assert!(
            !both.names("Qb2rXy9"),
            "an unrelated buyer is not named, got {both:?}"
        );
        assert!(
            !both.names(""),
            "an empty stored form holds no buyer, got {both:?}"
        );

        let neither = CustomerIdentity::new(Some(""), None);
        assert!(
            neither.names_nobody(),
            "a record with no identifying member names nobody, got {neither:?}"
        );
        assert_eq!(
            both.named_form(),
            Some("Lp8TgKBdc2w"),
            "the identifier words a sentence about a record that carries one"
        );
        assert_eq!(
            CustomerIdentity::new(None, Some("315241236658")).named_form(),
            Some("315241236658"),
            "the account id words a sentence about a record that carries no identifier"
        );
        assert_eq!(
            neither.named_form(),
            None,
            "a record naming nobody has no form to word a sentence with"
        );
    }
}
