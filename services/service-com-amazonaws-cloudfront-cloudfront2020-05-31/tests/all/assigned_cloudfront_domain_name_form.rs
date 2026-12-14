// SPDX-License-Identifier: CC0-1.0

//! The FORM of the address a distribution PUBLISHES as its `DomainName`, whichever operation
//! minted it and whichever projection reports it.
//!
//! RULE: a member that publishes where a resource's data plane is reached carries an address a
//! client of THIS emulator can reach, stated as a bare authority — `host:port`, with no scheme,
//! no userinfo and no URI path in it. `Distribution$DomainName` is "the domain name that
//! CloudFront assigns when you create a distribution", "for example:
//! `d111111abcdef8.cloudfront.net`"
//! (`smithy_query(query="doc",shape="Distribution",member="DomainName")`), so a client composes
//! `https://<DomainName>/<object>` from the value and DIALS what it composed: a value carrying a
//! path is one such a client would have to take apart first, and a name in a zone this emulator
//! does not serve resolves to nothing on the machine it runs on, so a client handed one opens no
//! connection at all while the control plane reports a healthy distribution.
//!
//! So what every create of this service publishes is the `host:port` of the listener it opened
//! for the resource — the one address a client here dials as given. WHERE ELSE the same edge is
//! reached (the published value stated as a `Host`, and the reserved data-plane path beneath
//! this emulator's own endpoint) is the data plane's own addressing, published in place of
//! nothing: that is what [`crate::published_edge_domain_on_the_endpoint`] and
//! [`crate::published_domain_name_viewer_traffic`] drive. What THIS suite pins is the value the
//! control plane reports, over the class the rule generalises over.
//!
//! The rows span that class:
//!
//! * WHICH create published the address — `CreateDistribution`, `CreateDistributionWithTags` and
//!   `CopyDistribution` (which mints one from another distribution's stored configuration), the
//!   three operations of this service that mint a distribution;
//! * the address the call was REACHED at — the emulator's own endpoint as a loopback literal and
//!   this service's published host, the caller that resolves AWS's own hostnames — because the
//!   address belongs to the RESOURCE and not to the request that created it;
//! * the PROJECTION the value is read from — the minting call's own answer, `GetDistribution` and
//!   `ListDistributions` — because the member is read off the stored record.
//!
//! Each published address is also held to being the address this emulator OPENED for that
//! distribution, read out of the store the create wrote it to
//! ([`crate::distribution_lifecycle::edge_listener_authority`]), so a value of the right FORM
//! naming anything else fails these rows rather than passing because it looks dialable.
//!
//! The harness is [`crate::distribution_lifecycle`]'s, reused rather than copied.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    call_from_host, edge_listener_authority, emulator_with_engine, is_published_edge_address,
    Answer, API_VERSION, HOST,
};

/// The emulator's own endpoint, as a client configured with one local address reaches it.
const OWN_ENDPOINT: &str = "127.0.0.1:9297";

/// Which create published the address a row reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mint {
    /// `POST /2020-05-31/distribution`.
    Distribution,
    /// `POST /2020-05-31/distribution?WithTags`.
    DistributionWithTags,
    /// `POST /2020-05-31/distribution/{PrimaryDistributionId}/copy`.
    Copy,
}

impl Mint {
    fn case(self) -> &'static str {
        match self {
            Self::Distribution => "CreateDistribution",
            Self::DistributionWithTags => "CreateDistributionWithTags",
            Self::Copy => "CopyDistribution",
        }
    }
}

/// A `DistributionConfig` over one origin this emulator really serves — this service's own
/// control-plane host — which is all a create needs to be accepted.
fn distribution_config(reference: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL>\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    )
}

/// The `Id` and `DomainName` one answer reports.
fn reported(answer: &Answer, case: &str) -> (String, String) {
    let read = |member: &str| {
        answer
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case}: the answer carries no {member}: {}", answer.raw))
            .to_string()
    };
    (read("Id"), read("DomainName"))
}

/// Run `mint` against `host` and answer the `(Id, DomainName)` it reported.
async fn minted(
    router: &MultiServiceRouter,
    mint: Mint,
    host: &str,
    case: &str,
    reference: &str,
) -> (String, String) {
    let answer = match mint {
        Mint::Distribution => {
            call_from_host(
                router,
                host,
                "POST",
                &format!("/{API_VERSION}/distribution"),
                Some(&distribution_config(reference)),
                &[],
            )
            .await
        }
        Mint::DistributionWithTags => {
            let body = format!(
                "<DistributionConfigWithTags \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{}\
                 <Tags><Items><Tag><Key>owner</Key><Value>published-address</Value></Tag></Items>\
                 </Tags></DistributionConfigWithTags>",
                distribution_config(reference)
            );
            call_from_host(
                router,
                host,
                "POST",
                &format!("/{API_VERSION}/distribution?WithTags"),
                Some(&body),
                &[],
            )
            .await
        }
        Mint::Copy => {
            // A copy runs under a PRIMARY's stored configuration, so one is created first under
            // a reference of its own. The primary is a distribution of its own, with an address
            // of its own, and these rows read the COPY's.
            let primary = call_from_host(
                router,
                host,
                "POST",
                &format!("/{API_VERSION}/distribution"),
                Some(&distribution_config(&format!("{reference}-primary"))),
                &[],
            )
            .await;
            let (primary_id, _primary_domain) = reported(&primary, case);
            let body = format!(
                "<CopyDistributionRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <CallerReference>{reference}</CallerReference>\
                 <Enabled>true</Enabled></CopyDistributionRequest>"
            );
            call_from_host(
                router,
                host,
                "POST",
                &format!("/{API_VERSION}/distribution/{primary_id}/copy"),
                Some(&body),
                &[],
            )
            .await
        }
    };
    assert_eq!(
        answer.status, 201,
        "case {case}: expected the create to be accepted with 201, got {} with {}",
        answer.status, answer.raw
    );
    reported(&answer, case)
}

/// The `DomainName` `GetDistribution` reports for `id`, addressed at `host`.
async fn read_domain(
    router: &MultiServiceRouter,
    host: &str,
    case: &str,
    id: &str,
) -> String {
    let answer = call_from_host(
        router,
        host,
        "GET",
        &format!("/{API_VERSION}/distribution/{id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the read of {id} to be answered with 200, got {} with {}",
        answer.status, answer.raw
    );
    let (_id, domain) = reported(&answer, case);
    domain
}

/// The `DomainName` the `ListDistributions` summary of `id` reports.
async fn listed_domain(router: &MultiServiceRouter, host: &str, case: &str, id: &str) -> String {
    let answer = call_from_host(
        router,
        host,
        "GET",
        &format!("/{API_VERSION}/distribution"),
        None,
        &[],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the listing to be answered with 200, got {} with {}",
        answer.status, answer.raw
    );
    answer
        .root()
        .child("Items")
        .map(|items| items.children_named("DistributionSummary"))
        .unwrap_or_default()
        .into_iter()
        .find(|summary| summary.text_at("Id").unwrap_or_default() == id)
        .and_then(|summary| summary.text_at("DomainName"))
        .unwrap_or_else(|| panic!("case {case}: the listing reports no {id}: {}", answer.raw))
        .to_string()
}

/// Assert `published` is a bare authority and nothing else: no scheme, no userinfo, no path, no
/// query — the value a client dials exactly as it was given it.
fn assert_is_a_bare_authority(case: &str, published: &str) {
    for carried in ["://", "/", "?", "#", " ", "@"] {
        assert!(
            !published.contains(carried),
            "case {case}: an address a client dials as given carries no {carried:?}, got \
             {published:?}"
        );
    }
    assert!(
        is_published_edge_address(published),
        "case {case}: expected an address this emulator answers on, got {published:?}"
    );
}

/// Every create of this service publishes, as the distribution's `DomainName`, the bare address
/// this emulator opened for that distribution's edge — whatever address the call was reached at
/// — and every projection of the record reports that one value, no two distributions sharing
/// one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_published_domain_name_is_a_bare_address_this_emulator_answers_on() {
    let (router, engine): (MultiServiceRouter, Arc<engine::InMemoryEngine>) =
        emulator_with_engine();
    let mints = [Mint::Distribution, Mint::DistributionWithTags, Mint::Copy];
    let hosts: [(&str, &str); 2] = [
        ("the emulator's own endpoint", OWN_ENDPOINT),
        ("this service's published host", HOST),
    ];

    let mut published_addresses: Vec<String> = Vec::new();
    for (index, mint) in mints.iter().enumerate() {
        for (host_case, host) in hosts {
            let case = format!("{} at {host_case}", mint.case());
            let reference = format!("published-address-{index}-{host}");
            let (id, published) = minted(&router, *mint, host, &case, &reference).await;

            assert_is_a_bare_authority(&case, &published);
            // And it is the address this emulator OPENED for this distribution, not just an
            // address of the right form.
            let opened = edge_listener_authority(&engine, &case, &id);
            assert_eq!(
                published, opened,
                "case {case}: expected the address this emulator opened for {id} ({opened:?}), \
                 got {published:?}"
            );
            assert!(
                !published_addresses.contains(&published),
                "case {case}: expected an address of this distribution's own, got {published:?} \
                 again"
            );
            published_addresses.push(published.clone());

            // The address belongs to the RECORD: every projection reports the one value, read
            // from the endpoint the create was reached at and from the other one alike.
            for (reader, other_host) in [
                ("addressed as the create was", host),
                ("addressed elsewhere", HOST),
            ] {
                let read = read_domain(&router, other_host, &case, &id).await;
                assert_eq!(
                    read, published,
                    "case {case}: expected the read ({reader}) to report {published:?}, got \
                     {read:?}"
                );
            }
            let listed = listed_domain(&router, host, &case, &id).await;
            assert_eq!(
                listed, published,
                "case {case}: expected the listing to report {published:?}, got {listed:?}"
            );
        }
    }
}
