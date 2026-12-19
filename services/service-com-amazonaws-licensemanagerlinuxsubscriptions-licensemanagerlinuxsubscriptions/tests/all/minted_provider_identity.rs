// SPDX-License-Identifier: CC0-1.0

//! The identity of a subscription-provider registration, as the crate states it once and as
//! every operation that addresses the resource resolves it, driven over the real wire path.
//!
//! The rule: the resource id of a registration is the rendering of the store's own
//! registration sequence (`crate::state::provider_id`) and its `SubscriptionProviderArn` is
//! that id inside this service's one ARN grammar (`crate::state::provider_arn`, reached by
//! the suites through [`provider_arn_for`]) — so an identity built from those two functions
//! is exactly the identity `RegisterSubscriptionProvider` mints, and exactly the identity
//! the reads, the listing, the tag plane and the deregistration serve.
//!
//! This is the suite that drives the shared statement of that form through an operation from
//! every surface that used to spell it for itself: the create (`RegisterSubscriptionProvider`
//! mints the identity), the single-resource read (`GetRegisteredSubscriptionProvider`), the
//! listing (`ListRegisteredSubscriptionProviders`), all three tag operations
//! (`TagResource`, `ListTagsForResource`, `UntagResource`) and the delete
//! (`DeregisterSubscriptionProvider`). The rows span the sequence the identity is rendered
//! from: the first one an account mints, small ones, the offsets the seeding suites use, and
//! one large enough to fill the whole node field.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::harness::{
    deregister, get_provider, harness, list_providers, list_tags, listed, provider_arn,
    provider_arn_for, register, reported_tags, seed_provider, tag, untag, Harness, PENDING,
    RED_HAT,
};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::provider_id;

/// A Secrets Manager ARN satisfying the modelled `SecretArn` pattern.
const SECRET_ARN: &str = "arn:aws:secretsmanager:us-west-2:000000000000:secret:rhel-token";

/// The registration sequence an account's FIRST registration carries: the store counts its
/// registrations from one.
const FIRST_SEQUENCE: u64 = 1;

/// The refusal both single-resource provider operations answer for a registration the store
/// does not hold (`crate::state::refusal`).
const LOOKUP_REFUSAL: (u16, &str, &str) = (
    400,
    "ResourceNotFoundException",
    "Registered Subscription Provider not found",
);

/// Sequences spanning what the id rendering generalises over: the first registration, the
/// next one, the offsets the suites seed blocks at, a three-digit one, and a sequence
/// filling the whole 12-hex-digit node field.
const SEQUENCES: &[u64] = &[1, 2, 0x1000, 0x3000 + 2, 0x5000, 100, 0xffff_ffff, 0xffff_ffff_ffff];

/// The identity the crate states for `sequence`: its resource id and the ARN around it.
fn identity(sequence: u64) -> (String, String) {
    let id = provider_id(sequence);
    let arn = provider_arn_for(&id);
    (id, arn)
}

/// The tag set a row's resource carries, as the sorted map the reported projection answers.
fn one_tag() -> BTreeMap<String, String> {
    [("owner".to_string(), "platform".to_string())]
        .into_iter()
        .collect()
}

/// A registration request naming `secret_arn`.
fn request(secret_arn: &str) -> Value {
    json!({
        "SubscriptionProviderSource": RED_HAT,
        "SecretArn": secret_arn,
    })
}

/// The ARNs the listing reports, in the order it reports them.
async fn listed_arns(h: &Harness, case: &str) -> Vec<String> {
    listed(&list_providers(h, &json!({})).await, case)
        .into_iter()
        .map(|(arn, _, _, _)| arn)
        .collect()
}

/// `RegisterSubscriptionProvider` mints exactly the identity the crate states for the
/// account's first registration, and the operations that address the created resource all
/// serve an ARN built from that statement rather than from the reply.
#[tokio::test]
async fn the_minted_identity_is_the_one_the_crate_states() {
    let h = harness();
    let case = "the first registration an account makes";
    let (id, expected_arn) = identity(FIRST_SEQUENCE);

    let registered = register(&h, &request(SECRET_ARN)).await;
    let minted = provider_arn(&registered, case);
    assert_eq!(
        minted, expected_arn,
        "case {case:?}: expected the ARN the crate states for sequence {FIRST_SEQUENCE} \
         (id {id:?}), got {minted:?}"
    );

    // Every later call addresses the resource by the INDEPENDENTLY built identity, so each
    // operation is served the ARN the shared statement renders.
    let read = get_provider(&h, &expected_arn).await;
    for (member, want) in [
        ("SubscriptionProviderArn", expected_arn.as_str()),
        ("SubscriptionProviderSource", RED_HAT),
        ("SecretArn", SECRET_ARN),
        ("SubscriptionProviderStatus", PENDING),
    ] {
        assert_eq!(
            read.ok(case).get(member).and_then(Value::as_str),
            Some(want),
            "case {case:?}: expected {member} {want:?} from the read, got {:?}",
            read.body
        );
    }

    assert_eq!(
        listed_arns(&h, case).await,
        vec![expected_arn.clone()],
        "case {case:?}: the listing must report the registration under the stated ARN"
    );

    // The tag plane addresses the same identity: write a pair, read it back, remove it.
    tag(&h, &expected_arn, &json!({ "owner": "platform" }))
        .await
        .ok(case);
    assert_eq!(
        reported_tags(&list_tags(&h, &expected_arn).await, case),
        one_tag(),
        "case {case:?}: the tag written under the stated ARN must be readable under it"
    );
    untag(&h, &expected_arn, &["owner"]).await.ok(case);
    assert!(
        reported_tags(&list_tags(&h, &expected_arn).await, case).is_empty(),
        "case {case:?}: the removal must leave the resource with no tags"
    );

    // And the delete closes over the same identity: afterwards nothing resolves it.
    deregister(&h, &expected_arn).await.ok(case);
    get_provider(&h, &expected_arn)
        .await
        .refused(case, LOOKUP_REFUSAL);
    assert!(
        listed_arns(&h, case).await.is_empty(),
        "case {case:?}: the deregistered registration must be gone from the listing"
    );
}

/// Every sequence renders an identity the store holds a registration under and every
/// operation that addresses one resolves — the form a suite seeds with is the form the
/// service serves.
#[tokio::test]
async fn every_stated_identity_is_addressable_on_every_surface() {
    let h = harness();
    let mut seeded: Vec<String> = Vec::new();
    for sequence in SEQUENCES {
        let (id, expected_arn) = identity(*sequence);
        let case = format!("a registration seeded at sequence {sequence}");
        seed_provider(
            &h,
            &id,
            &format!("arn:aws:secretsmanager:us-west-2:000000000000:secret:rhel-{sequence}"),
            &[("owner", "platform")],
        );

        let read = get_provider(&h, &expected_arn).await;
        assert_eq!(
            read.ok(&case)
                .get("SubscriptionProviderArn")
                .and_then(Value::as_str),
            Some(expected_arn.as_str()),
            "case {case:?}: the read must report the stated ARN, got {:?}",
            read.body
        );
        assert_eq!(
            reported_tags(&list_tags(&h, &expected_arn).await, &case),
            one_tag(),
            "case {case:?}: the tag plane must serve the stated ARN"
        );
        seeded.push(expected_arn);
    }

    // The listing reports every one of them, and no identity collides with another: the
    // rendering is injective over the sequences above.
    let case = "every seeded identity";
    let mut reported = listed_arns(&h, case).await;
    reported.sort();
    let mut expected = seeded.clone();
    expected.sort();
    assert_eq!(
        reported, expected,
        "case {case:?}: the listing must report exactly the stated ARNs"
    );

    // And each one deregisters on its own identity.
    for arn in &seeded {
        let case = format!("deregister {arn}");
        deregister(&h, arn).await.ok(&case);
        get_provider(&h, arn).await.refused(&case, LOOKUP_REFUSAL);
    }
}
