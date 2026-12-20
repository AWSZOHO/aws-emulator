// SPDX-License-Identifier: CC0-1.0

//! What the catalog's review sources hold for a listing: which sources report about it, the
//! rating each of them reports over the reviews IT holds, and how many it holds.
//!
//! `ReviewSummary$reviewSourceSummaries` is "Review summaries from different sources, such as
//! AWS Marketplace, G2, and PeerSpot", `@required` and `@length(max 10)`, and
//! `ReviewSourceSummary` carries `sourceId`, `sourceName`, `averageRating` and `totalReviews`
//! as required members beside the OPTIONAL `sourceUrl`
//! (`smithy_query(query="shape",shape="ReviewSummary,ReviewSourceSummary")`). So a listing's
//! summary holds one entry per source that reports about it ([`REVIEW_SOURCES`]), each stating
//! its own rating and count.
//!
//! `sourceUrl` is "The URL where you can read the reviews at their source" — the page the
//! SOURCE ITSELF keeps for that listing, on the site that holds the reviews (`sourceId` names
//! which site that is). It is optional because a summary states it only where such a page
//! exists to be read, and this catalog holds no page of a listing's reviews at any of those
//! sites: the records here are this emulator's own, no review source publishes a reviews page
//! for one of them, and this process is not the site any of those sources answers on. An
//! address composed here would therefore name no reviews page at all — a client that rendered
//! it as the "read the reviews" link beside the rating would dereference it to nothing, and a
//! client that persisted it would hold an address it can relate to no page of reviews. The
//! optional member is absent on every entry instead, which is what tells such a client to
//! render no link, while what the catalog DOES hold about the reviews — each source's
//! `averageRating` and `totalReviews`, and the listing-level rating the
//! `AVERAGE_CUSTOMER_RATING` sort and the `MIN`/`MAX_AVERAGE_CUSTOMER_RATING` filters read off
//! them ([`super::average_customer_rating`]) — is reported as the record states it.

/// The review source that stands for the marketplace itself, as `(sourceId, sourceName)`.
///
/// `sourceName` is "The name of the review source", one of `AWS Marketplace`, `G2` and
/// `PeerSpot` (`smithy_query(query="shape",shape="ReviewSourceSummary")`).
pub const REVIEW_SOURCE: (&str, &str) = ("AWS_MARKETPLACE", "AWS Marketplace");

/// Every review source `ReviewSourceId` declares, as `(sourceId, sourceName)`: the marketplace
/// itself ([`REVIEW_SOURCE`]) first, then the third-party sources that also report about a
/// listing.
///
/// Both halves are the model's own — `sourceId` is "The machine-readable identifier of the
/// review source", one of `AWS_MARKETPLACE`, `G2` and `PEERSPOT`, and `sourceName` "The name
/// of the review source", one of `AWS Marketplace`, `G2` and `PeerSpot`
/// (`smithy_query(query="shape",shape="ReviewSourceSummary")`) — so a summary that names a
/// source names it by both and the two cannot disagree.
pub const REVIEW_SOURCES: [(&str, &str); 3] =
    [REVIEW_SOURCE, ("G2", "G2"), ("PEERSPOT", "PeerSpot")];

/// The name `sourceName` states for the source `source_id`, and `None` for an identifier
/// `ReviewSourceId` does not declare ([`REVIEW_SOURCES`]).
#[must_use]
pub fn review_source_name(source_id: &str) -> Option<&'static str> {
    REVIEW_SOURCES
        .iter()
        .find(|(id, _name)| *id == source_id)
        .map(|(_id, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every source `ReviewSourceId` declares
    /// (`smithy_query(query="shape",shape="ReviewSourceId")`), with the name the model states
    /// for it (`smithy_query(query="shape",shape="ReviewSourceSummary")`).
    const SOURCES: &[(&str, &str)] = &[
        ("AWS_MARKETPLACE", "AWS Marketplace"),
        ("G2", "G2"),
        ("PEERSPOT", "PeerSpot"),
    ];

    /// RULE: a source is named by both halves the model declares for it, and an identifier the
    /// model does not declare names no source at all.
    #[test]
    fn every_declared_source_states_the_name_the_model_gives_it() {
        for (source_id, source_name) in SOURCES {
            let got = review_source_name(source_id);
            assert_eq!(
                got,
                Some(*source_name),
                "case {source_id:?}: expected the modelled source name {source_name:?}, got \
                 {got:?}"
            );
        }
        for undeclared in ["", "aws_marketplace", "G-2", "TRUSTRADIUS"] {
            let got = review_source_name(undeclared);
            assert_eq!(
                got, None,
                "case {undeclared:?}: an identifier ReviewSourceId does not declare names no \
                 source, got {got:?}"
            );
        }
    }
}
