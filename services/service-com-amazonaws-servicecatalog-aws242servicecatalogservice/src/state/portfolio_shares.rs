// SPDX-License-Identifier: CC0-1.0

//! What a portfolio is SHARED WITH, and what its recipient has ACCEPTED.
//!
//! A portfolio share is one offer of one portfolio to one recipient: `CreatePortfolioShare`
//! makes the offer, the recipient takes it up with `AcceptPortfolioShare`, and
//! `ListAcceptedPortfolioShares` reports "all imported portfolios for which
//! account-to-account shares were accepted by this account". An offer that nobody accepted
//! is therefore stored but reported by neither of the two reads of accepted shares: the
//! acceptance is what makes the portfolio an IMPORTED one.
//!
//! An offer is addressed to an ACCOUNT, which is what keys a portfolio's shares here: an
//! offer to a recipient the portfolio is already shared with "will have no effect", so one
//! portfolio holds at most one share per account, and the acceptance belongs to the offer
//! rather than to the portfolio — a portfolio shared with two accounts is accepted by each
//! of them on its own.

use super::Portfolio;
use crate::ops::types::PortfolioShareDetail;

/// The `PortfolioShareType` an account-to-account share reads as from the RECIPIENT's
/// side, and the value every operation that takes the member applies when a request names
/// none: "IMPORTED - List imported portfolios that have been accepted and shared through
/// account-to-account sharing" and "The default is to list imported portfolios"
/// (`smithy_query query="doc" shape="ListAcceptedPortfolioSharesInput"
/// member="PortfolioShareType"`).
pub const PORTFOLIO_SHARE_TYPE_IMPORTED: &str = "IMPORTED";

/// The `PortfolioShareType` of a share made through ORGANIZATIONAL sharing:
/// "AWS_ORGANIZATIONS - List portfolios accepted and shared via organizational sharing by
/// the management account or delegated administrator of your organization".
pub const PORTFOLIO_SHARE_TYPE_AWS_ORGANIZATIONS: &str = "AWS_ORGANIZATIONS";

/// The DEPRECATED `PortfolioShareType`: "AWS_SERVICECATALOG - Deprecated type" for the
/// list of accepted shares, and "AWS_SERVICECATALOG - Not supported. (Throws
/// ResourceNotFoundException.)" for the accept, so no stored share ever carries it.
pub const PORTFOLIO_SHARE_TYPE_AWS_SERVICECATALOG: &str = "AWS_SERVICECATALOG";

/// The `DescribePortfolioShareType` an ACCOUNT-TO-ACCOUNT share is summarized under:
/// "ACCOUNT - Represents an external account to account share"
/// (`smithy_query query="doc" shape="DescribePortfolioSharesInput" member="Type"`).
pub const DESCRIBE_PORTFOLIO_SHARE_TYPE_ACCOUNT: &str = "ACCOUNT";

/// The `DescribePortfolioShareType` a share made through ORGANIZATIONAL sharing is
/// summarized under: "ORGANIZATION_MEMBER_ACCOUNT - Represents a share to an account in
/// the organization", which is the recipient of such a share — the two remaining values,
/// "ORGANIZATION - Represents a share to an organization" and "ORGANIZATIONAL_UNIT -
/// Represents a share to an organizational unit", name a share addressed to a NODE rather
/// than to one account.
pub const DESCRIBE_PORTFOLIO_SHARE_TYPE_ORGANIZATION_MEMBER_ACCOUNT: &str =
    "ORGANIZATION_MEMBER_ACCOUNT";

/// What a share to an ORGANIZATION NODE requires, in the words `CreatePortfolioShare`
/// documents it with: "AWSOrganizationsAccess must be enabled in order to create a
/// portfolio share to an organization node."
pub const ORGANIZATION_SHARE_REQUIRES_ORGANIZATIONS_ACCESS: &str =
    "AWSOrganizationsAccess must be enabled in order to create a portfolio share to an \
     organization node.";

/// What STOPPING a share to an organization node requires, in the words
/// `CreatePortfolioShare` states the same precondition with: the access that makes an
/// organization-node share possible at all is what a request addressing one is refused
/// for, whichever half of the share's life it asks for.
pub const ORGANIZATION_UNSHARE_REQUIRES_ORGANIZATIONS_ACCESS: &str =
    "AWSOrganizationsAccess must be enabled in order to delete a portfolio share to an \
     organization node.";

/// The most accounts one portfolio can be shared with, which bounds every portfolio
/// record.
///
/// `CreatePortfolioShare` models `LimitExceededException` ("The current limits of the
/// service would have been exceeded by this operation") for a share past the quota. As
/// with the other `MAX_*` constants of this service this is the EMULATOR's bound, not a
/// quoted AWS figure — set at the scale of the one quota this service's state does cite
/// (100 portfolios per account) — and it is what keeps one portfolio's record from growing
/// without bound as fresh recipients are shared with.
pub const MAX_PORTFOLIO_SHARES_PER_PORTFOLIO: usize = 100;

/// One offer of one portfolio to one recipient — the record every portfolio-share
/// operation reads and writes.
#[derive(Debug, Clone)]
pub struct PortfolioShare {
    /// The `PortfolioShareType` the RECIPIENT reads this share under, which is decided by
    /// the sharing that made it: an account-to-account share is an
    /// [`PORTFOLIO_SHARE_TYPE_IMPORTED`] one, and a share made through an organization
    /// node an [`PORTFOLIO_SHARE_TYPE_AWS_ORGANIZATIONS`] one. Stored on the share, so a
    /// read that narrows by type answers from what the share IS rather than from which
    /// operation is asking.
    pub share_type: String,
    /// `ShareTagOptions`, as the request that made the offer declared it: whether the
    /// share carries the portfolio's TagOptions.
    pub share_tag_options: bool,
    /// `SharePrincipals`, as the request that made the offer declared it: whether the
    /// share carries the portfolio's principal-name associations.
    pub share_principals: bool,
    /// Whether the recipient has ACCEPTED the offer, which only `AcceptPortfolioShare`
    /// sets: an outstanding offer is not an imported portfolio, so it is reported by no
    /// read of accepted shares.
    pub accepted: bool,
}

impl PortfolioShare {
    /// The `DescribePortfolioShareType` this share is SUMMARIZED under, which follows
    /// from the sharing that made it rather than from which request is asking: an
    /// account-to-account share ([`PORTFOLIO_SHARE_TYPE_IMPORTED`] from the recipient's
    /// side) is a share to an external account, and a share made through organizational
    /// sharing ([`PORTFOLIO_SHARE_TYPE_AWS_ORGANIZATIONS`]) reaches one account of the
    /// organization. Every stored share is addressed to one recipient ACCOUNT, so none is
    /// summarized under the two node-addressed types.
    pub fn describe_share_type(&self) -> &'static str {
        if self.share_type == PORTFOLIO_SHARE_TYPE_AWS_ORGANIZATIONS {
            DESCRIBE_PORTFOLIO_SHARE_TYPE_ORGANIZATION_MEMBER_ACCOUNT
        } else {
            DESCRIBE_PORTFOLIO_SHARE_TYPE_ACCOUNT
        }
    }

    /// This share as the modelled `PortfolioShareDetail`, where `principal_id` is the
    /// recipient this offer is keyed by: "the identifier of the recipient entity that
    /// received the portfolio share". Every member comes from stored state, so the summary
    /// reports the sharing flags the offer was made with and the acceptance the recipient
    /// gave it.
    pub fn detail(&self, principal_id: &str) -> PortfolioShareDetail {
        PortfolioShareDetail {
            principal_id: Some(principal_id.to_string()),
            r#type: Some(self.describe_share_type().to_string()),
            accepted: self.accepted,
            share_tag_options: self.share_tag_options,
            share_principals: self.share_principals,
        }
    }
}

impl Portfolio {
    /// The share of this portfolio addressed to `account_id`, accepted or still
    /// outstanding, or `None` for an account this portfolio was never shared with.
    pub fn share_with(&self, account_id: &str) -> Option<&PortfolioShare> {
        self.shares.get(account_id)
    }

    /// Whether `account_id` has ACCEPTED a share of this portfolio that reads under
    /// `share_type` — the question a list of accepted shares asks of every stored
    /// portfolio.
    pub fn is_accepted_share(&self, account_id: &str, share_type: &str) -> bool {
        self.share_with(account_id)
            .is_some_and(|share| share.accepted && share.share_type == share_type)
    }
}

/// The `PortfolioShareType` a request names, or the one that applies when it names none:
/// "The default is to list imported portfolios" (`ListAcceptedPortfolioShares`) and "The
/// default is to accept imported portfolios" (`AcceptPortfolioShare`) are the same
/// default, so both reach it through this one function.
pub fn requested_share_type(requested: Option<&str>) -> &str {
    requested
        .filter(|value| !value.is_empty())
        .unwrap_or(PORTFOLIO_SHARE_TYPE_IMPORTED)
}
