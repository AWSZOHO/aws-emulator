// SPDX-License-Identifier: CC0-1.0

//! Which dataset a `DatasetIdentifier` names, and how the operations that take one refuse an
//! identifier naming a dataset they cannot reach.
//!
//! "you can specify either `default` or the full dataset Amazon Resource Name (ARN) in the
//! format `arn:aws:cloudwatch:Region:account-id:dataset/default`"
//! (`GetDatasetInput$DatasetIdentifier`) — so an identifier either names the dataset of the
//! Region the request was signed for, or carries the ARN of one. An ARN names a resource in a
//! SCOPE: its partition, its Region and its account. A request reaches ONE endpoint, which
//! serves one partition and one Region, so an ARN naming another is not a dataset this call can
//! act on at all.
//!
//! Such a refusal is about the SCOPE FIELD that differs rather than about any policy: the
//! sentence names the field, the token the request carried and the one this endpoint serves
//! ([`partition_mismatch_message`], [`region_mismatch_message`]), and it is answered in the
//! authorization class named in full
//! (`crate::scaffolded::Scaffolded::access_denied_exception`), which is the class a client
//! resolves to a modelled exception. An identifier that names no dataset for any other reason
//! keeps the authorization refusal every operation of this service states for a resource the
//! caller has no grant on (`super::unauthorized_message`), and a resource in another ACCOUNT
//! keeps the sentence that names the two accounts (`super::cross_account_message`), which that
//! one already states.
//!
//! The judgement lives here, in one place, because the three operations that take a
//! `DatasetIdentifier` — the association, the disassociation and the read — must not resolve
//! one identifier three ways.

/// The refusal `identifier` earns from `operation`, or `None` when it names the default dataset
/// of `region` — the one dataset this endpoint serves.
///
/// Generic over the operation's error channel, so each operation answers it as its own error
/// without restating which class the refusal belongs to.
pub fn unreachable_dataset<E>(
    identifier: &str,
    region: &str,
    operation: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    if let Some(message) = out_of_scope_message(identifier, region) {
        return Some(crate::scaffolded::Scaffolded::access_denied_exception(
            message,
        ));
    }
    if super::names_default_dataset(identifier, region) {
        return None;
    }
    Some(crate::scaffolded::Scaffolded::access_denied(
        super::unauthorized_message(operation, identifier),
    ))
}

/// Why the ARN `identifier` addresses a scope this endpoint does not serve, or `None` when it
/// is in scope — which includes an identifier that is no ARN at all, since the bare identifier
/// names the dataset of the Region the request was signed for.
///
/// The scope this endpoint serves is read off the ARN of the dataset it WOULD answer for
/// (`super::dataset_arn`), so the fields compared are the ones this emulator really issues
/// rather than tokens written here. The fields are taken in the order an ARN states them, which
/// is the order the refusal reports them in: the partition the request named, then the Region.
/// The ACCOUNT is not one of them: a resource of another account is refused by the sentence
/// naming the two accounts (`super::cross_account_message`), which every operation of this
/// service that resolves a resource by ARN already shares.
pub fn out_of_scope_message(identifier: &str, region: &str) -> Option<String> {
    let named = ::service_common::arn::parse(identifier)?;
    let served_arn = super::dataset_arn(region, super::DEFAULT_DATASET_ID);
    let served = ::service_common::arn::parse(&served_arn)?;
    if named.partition != served.partition {
        return Some(partition_mismatch_message(
            named.partition,
            served.partition,
        ));
    }
    if named.region != served.region {
        return Some(region_mismatch_message(named.region, served.region));
    }
    None
}

/// How CloudWatch states a resource ARN whose PARTITION is not the one the endpoint being
/// called serves: fixed text naming the field, with the token the request carried and the one
/// this endpoint serves as its only variable parts.
pub fn partition_mismatch_message(named: &str, served: &str) -> String {
    format!("Resource ARN partition {named} does not match the current partition {served}")
}

/// The same for a resource ARN whose REGION is not the endpoint's — the same frame with the
/// field it is about, so a caller reads the two refusals alike.
pub fn region_mismatch_message(named: &str, served: &str) -> String {
    format!("Resource ARN region {named} does not match the current region {served}")
}
