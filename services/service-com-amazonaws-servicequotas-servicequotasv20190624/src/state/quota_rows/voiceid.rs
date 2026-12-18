// SPDX-License-Identifier: CC0-1.0

//! Amazon Connect Voice ID's published default-quota catalog.

use super::*;

/// One PER-DOMAIN plane of Amazon Connect Voice ID: how many of a thing one Voice ID
/// domain may hold.
///
/// Voice ID publishes its planes as a count of what the plane holds followed by the domain
/// the count is taken on, and every member of such a row but that counted thing and the
/// limit is the same across the class: the `QuotaName` is `<what is counted> per domain`,
/// the limit is counted in the countable `None` unit, AWS publishes the row as adjustable,
/// and the `Description` is that counted phrase worded as a sentence
/// ([`maximum_number_phrase`], with no closing stop). Those are the quota's PUBLISHED
/// members, so one constructor fills them and two rows of the class cannot drift apart.
///
/// The LIMIT is not a fact of the class: it belongs to the one plane the row is published
/// for, so it is passed per row and a row whose own limit no source available here states
/// is left unpublished rather than filled in from a neighbour's.
///
/// THE SENTENCE IS THE ONE MEMBER NO SOURCE AVAILABLE HERE STATES. The recorded listing
/// states that each row below publishes one, and a row that published none would make a
/// quota AWS describes look undescribed, so each carries its own counted phrase worded as
/// the catalogs that word a plane this way word it — a choice of this catalog rather than a
/// published fact, marked here and replaced the moment the row's own sentence can be
/// sourced, which is why the suites that pin these rows assert nothing about it.
///
/// SOURCE: the recorded default-quota listing of `voiceid`, which states this name form
/// and the limit of each row below.
fn voice_id_domain_plane(counted: &str, limit: f64) -> QuotaRow {
    quota(format!("{counted} per domain"), limit).describe(&format!(
        "{} per domain",
        maximum_number_phrase(&lowercased(counted))
    ))
}

/// `counted` with its first character in LOWER case, the rest as written: the plane's own
/// counted phrase as it reads inside a sentence rather than at the head of a quota name.
fn lowercased(counted: &str) -> String {
    let mut letters = counted.chars();
    match letters.next() {
        Some(first) => first.to_lowercase().collect::<String>() + letters.as_str(),
        None => String::new(),
    }
}

/// Amazon Connect Voice ID's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `voiceid` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code voiceid` reports, which is
/// the "Quotas" page of the Amazon Connect Administrator Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which plane and what its
/// limit is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no plane this catalog can cite — the code is the only thing
/// that says which plane a row is published for — so they are left to the
/// default-quota-set gap rather than bound to a plane guessed at here.
pub(in crate::state) fn voice_id_quotas() -> Vec<QuotaRow> {
    vec![
        // The WATCHLIST plane of a domain, published under the code the recorded listing
        // states the plane and the limit of.
        voice_id_domain_plane("Watchlists", 3.0).code("L-3790424B"),
        // The speaker-enrollment jobs a domain may have RUNNING at once.
        voice_id_domain_plane("Active speaker enrollment jobs", 1.0).code("L-55441DAB"),
        // The SPEAKER plane of a domain.
        voice_id_domain_plane("Speakers", 100_000.0).code("L-65FE7850"),
    ]
}
