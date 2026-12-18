// SPDX-License-Identifier: CC0-1.0

//! The ORDER the two tag rules this service shares are judged in, over every operation
//! that takes tags from a request.
//!
//! RULE: which refusal a malformed tag map earns is a function of the REQUEST alone, so
//! when one request breaks more than one of the service's request-level tag rules — the
//! bounds on the quantities a tag map carries, and AWS's reserved `aws:` key namespace —
//! every operation the same map can arrive at answers the same error class, with the same
//! `ValidationExceptionType` and the same sentence about the same rule. The operation a
//! map was sent to is not part of the map, so it cannot select the class a client branches
//! on.
//!
//! The rows span the class rather than one recorded request:
//!
//! * the BOUND ([`Bound::ALL`]) varies which quantity the request breaks beside the
//!   reserved key — a map past the per-resource ceiling, an over-long key and an over-long
//!   value — each built from the constant the handlers judge against
//!   (`state::MAX_TAGS_PER_RESOURCE`, `state::MAX_TAG_KEY_CHARS`,
//!   `state::MAX_TAG_VALUE_CHARS`, `state::RESERVED_TAG_KEY_PREFIX`), so a row cannot pass
//!   because the table disagrees with the rule;
//! * the SITE ([`Site::ALL`]) varies the operation the map arrives at: tag-on-create for a
//!   channel group, a channel, an origin endpoint and a harvest job, plus `TagResource`
//!   and `UntagResource`, which take the same keys through an ARN.
//!
//! Each row carries three controls, so no verdict can be a constant: the SAME request with
//! only the bound broken, the same request with only the reserved key, and a clean map at
//! the same site, which is accepted. The two single-fault controls answer observably
//! different refusals (the namespace rule carries `MEMBER_INVALID` and states the
//! namespace; a bound leaves the discriminator unset and states the bound's value), which
//! is what makes "both at once" a question with an answer worth pinning: the double-fault
//! request is answered exactly as the bound-only one is, at every site.
//!
//! `request_refusal_precedence` covers where these refusals sit relative to the store,
//! with one fault per row; this suite is the row where two of them arrive together.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_mediapackagev2_mediapackagev2::state::{
    MAX_TAGS_PER_RESOURCE, MAX_TAG_KEY_CHARS, MAX_TAG_VALUE_CHARS, RESERVED_TAG_KEY_PREFIX,
};

// The crate's shared test harness: the control-plane client with its error-envelope reader
// and the smallest acceptable `CreateOriginEndpoint` body (`channel_lifecycle`), the
// `CreateHarvestJob` body with its schedule clock (`rejection_rule_and_negative_paths`),
// and the tag-map builder with the three tagging calls (`resource_tags`). This suite adds
// only what is specific to two tag rules broken at once.
use crate::channel_lifecycle::{error_type, minimal_endpoint, Emulator};
use crate::rejection_rule_and_negative_paths::{epoch_seconds_from_now, harvest_body};
use crate::resource_tags::map_of;

/// The hierarchy the create rows are addressed under.
const LIVE_GROUP: &str = "sto-group";
const LIVE_CHANNEL: &str = "sto-channel";
const LIVE_ENDPOINT: &str = "sto-endpoint";

/// The manifest the live endpoint publishes, and so the one a harvest job may harvest:
/// [`minimal_endpoint`] publishes exactly `index`.
const PUBLISHED_MANIFEST: &str = "index";

/// An ordinary caller tag, sent beside the fault so a refusal is shown to store neither
/// half, and sent alone by the clean control.
const ORDINARY: (&str, &str) = ("ordinary", "1");

/// The tag the resource a tagging row addresses is created with, so a refused row can be
/// shown to have left the map it found alone.
const KEPT: (&str, &str) = ("keep", "me");

/// A tag key in the namespace AWS reserves, as the rows spell it.
fn reserved_key() -> String {
    format!("{RESERVED_TAG_KEY_PREFIX}owner")
}

/// The `Message` member of an error envelope.
fn message(body: &Value) -> &str {
    body.get("Message").and_then(Value::as_str).unwrap_or("")
}

/// The `ValidationExceptionType` discriminator of an error envelope, `""` when the member
/// is absent — which is itself one of the two answers under test.
fn validation_type(body: &Value) -> &str {
    body.get("ValidationExceptionType")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Which quantity bound the request breaks beside the reserved key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    /// More entries than a resource may carry.
    PastCeiling,
    /// A key longer than a key may be.
    OverLongKey,
    /// A value longer than a value may be.
    OverLongValue,
}

impl Bound {
    const ALL: [Bound; 3] = [
        Bound::PastCeiling,
        Bound::OverLongKey,
        Bound::OverLongValue,
    ];

    /// A short label keeping the resource names of the rows apart.
    fn slug(self) -> &'static str {
        match self {
            Self::PastCeiling => "cl",
            Self::OverLongKey => "ok",
            Self::OverLongValue => "ov",
        }
    }

    /// The text a refusal of this bound must state: the bound's own value.
    fn must_state(self) -> String {
        match self {
            Self::PastCeiling => MAX_TAGS_PER_RESOURCE.to_string(),
            Self::OverLongKey => MAX_TAG_KEY_CHARS.to_string(),
            Self::OverLongValue => MAX_TAG_VALUE_CHARS.to_string(),
        }
    }

    /// Whether a path that names tag KEYS and no values can break this bound: a key's
    /// length can be judged on the keys alone, while the per-resource ceiling is about the
    /// map a resource is left HOLDING (which a removal only shrinks) and the value bound is
    /// about values such a request never sends.
    fn reaches_a_remover(self) -> bool {
        matches!(self, Self::OverLongKey)
    }

    /// The tag map this bound is broken by — one step past the bound the handlers judge
    /// against — with a key in the reserved namespace among its keys when `reserved`, and
    /// ordinary keys only otherwise. Every other property of the two maps is the same, so
    /// the only difference between the double-fault request and its bound-only control is
    /// the namespace one key reaches into.
    fn tags(self, reserved: bool) -> BTreeMap<String, String> {
        let mut tags = map_of(&[ORDINARY]);
        match self {
            Self::PastCeiling => {
                // One entry past the ceiling, counting the ordinary tag already there.
                for index in 0..MAX_TAGS_PER_RESOURCE {
                    tags.insert(format!("filler-{index}"), "x".to_string());
                }
                if reserved {
                    // Still one past the ceiling: a filler is swapped for the reserved key
                    // rather than added, so both maps carry the same number of entries and
                    // a count in the message cannot differ between them.
                    tags.remove("filler-0");
                    tags.insert(reserved_key(), "x".to_string());
                }
            }
            Self::OverLongKey => {
                // One character past the key bound either way: the reserved spelling
                // carries the prefix and that many fewer letters, so both keys are the
                // same length and the character count the message states is the same.
                let key = match reserved {
                    true => format!(
                        "{RESERVED_TAG_KEY_PREFIX}{}",
                        "k".repeat(MAX_TAG_KEY_CHARS + 1 - RESERVED_TAG_KEY_PREFIX.len())
                    ),
                    false => "k".repeat(MAX_TAG_KEY_CHARS + 1),
                };
                tags.insert(key, "x".to_string());
            }
            Self::OverLongValue => {
                let key = match reserved {
                    true => reserved_key(),
                    false => "owner".to_string(),
                };
                tags.insert(key, "v".repeat(MAX_TAG_VALUE_CHARS + 1));
            }
        }
        tags
    }
}

/// Where the tag map arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Site {
    ChannelGroup,
    Channel,
    OriginEndpoint,
    HarvestJob,
    TagResource,
    UntagResource,
}

impl Site {
    const ALL: [Site; 6] = [
        Site::ChannelGroup,
        Site::Channel,
        Site::OriginEndpoint,
        Site::HarvestJob,
        Site::TagResource,
        Site::UntagResource,
    ];

    /// A short label keeping the resource names of the rows apart.
    fn slug(self) -> &'static str {
        match self {
            Self::ChannelGroup => "grp",
            Self::Channel => "chn",
            Self::OriginEndpoint => "oep",
            Self::HarvestJob => "hjb",
            Self::TagResource => "tag",
            Self::UntagResource => "untag",
        }
    }

    /// The wire name of the member the tags arrive in, which the refusal's sentence names:
    /// `@jsonName("tags")` on `CreateChannelGroupRequest$Tags`, `CreateChannelRequest$Tags`
    /// and `TagResourceRequest$Tags`, the member's own name on
    /// `CreateOriginEndpointRequest$Tags` and `CreateHarvestJobRequest$Tags`, and
    /// `@httpQuery("tagKeys")` on `UntagResourceRequest$TagKeys` (source:
    /// `smithy_query(query="operation", operation="CreateChannelGroup,CreateChannel,
    /// CreateOriginEndpoint,CreateHarvestJob,TagResource,UntagResource")`).
    fn member(self) -> &'static str {
        match self {
            Self::ChannelGroup | Self::Channel | Self::TagResource => "tags",
            Self::OriginEndpoint | Self::HarvestJob => "Tags",
            Self::UntagResource => "tagKeys",
        }
    }

    /// Whether this site takes tag VALUES as well as keys — everything but the remover.
    fn takes_values(self) -> bool {
        self != Site::UntagResource
    }

    /// What an accepted request answers here: the creates report the resource (200), the
    /// two tagging writers carry no payload (204).
    fn accepted_status(self) -> u16 {
        match self {
            Self::TagResource | Self::UntagResource => 204,
            _ => 200,
        }
    }

    /// Whether this site mints a resource, and so whether a refused row has a read-back
    /// proving it stored nothing.
    fn mints_a_resource(self) -> bool {
        !matches!(self, Self::TagResource | Self::UntagResource)
    }
}

/// A channel group created with [`KEPT`] and nothing else, and its minted ARN — what a
/// tagging row addresses.
async fn group_with_kept_tag(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .create_group(name, json!({ "tags": map_of(&[KEPT]) }))
        .await;
    assert_eq!(
        status, 200,
        "CreateChannelGroup {name} expected 200, got {status} {body}"
    );
    body["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateChannelGroup {name} must report an Arn, got {body}"))
        .to_string()
}

/// Send one request carrying `tags` at `site`. `name` is the resource a create would mint,
/// and `arn` the resource a tagging call addresses; the remover takes the map's KEYS, since
/// that is all its member carries.
async fn send(
    emulator: &Emulator,
    site: Site,
    name: &str,
    arn: &str,
    tags: &BTreeMap<String, String>,
) -> (u16, Value) {
    match site {
        Site::ChannelGroup => emulator.create_group(name, json!({ "tags": tags })).await,
        Site::Channel => {
            emulator
                .create_channel(LIVE_GROUP, name, json!({ "tags": tags }))
                .await
        }
        Site::OriginEndpoint => {
            let mut body = minimal_endpoint("TS");
            body[site.member()] = json!(tags);
            emulator
                .create_endpoint(LIVE_GROUP, LIVE_CHANNEL, name, body)
                .await
        }
        Site::HarvestJob => {
            // A window that opens in a minute and runs for an hour, so nothing the clock
            // owes the job can end it while the row runs.
            let start = epoch_seconds_from_now(60.0);
            let mut body = harvest_body(start, start + 3600.0, &[PUBLISHED_MANIFEST]);
            body["HarvestJobName"] = json!(name);
            body[site.member()] = json!(tags);
            let collection = format!("{}/harvestJob", live_endpoint_path());
            emulator.call("POST", &collection, Some(body)).await
        }
        Site::TagResource => emulator.tag(arn, tags).await,
        Site::UntagResource => {
            let keys: Vec<&str> = tags.keys().map(String::as_str).collect();
            emulator.untag(arn, &keys).await
        }
    }
}

/// The resource path of the live origin endpoint, which the harvest-job rows post under.
fn live_endpoint_path() -> String {
    format!("/channelGroup/{LIVE_GROUP}/channel/{LIVE_CHANNEL}/originEndpoint/{LIVE_ENDPOINT}")
}

/// Read back what a refused row must not have changed: the resource a create would have
/// minted must not be there, and the resource a tagging call addressed must still carry
/// exactly the map it was created with.
async fn assert_stored_nothing(emulator: &Emulator, site: Site, case: &str, name: &str, arn: &str) {
    if site.mints_a_resource() {
        let (status, body) = match site {
            Site::ChannelGroup => emulator.get_group(name).await,
            Site::Channel => emulator.get_channel(LIVE_GROUP, name).await,
            Site::OriginEndpoint => emulator.get_endpoint(LIVE_GROUP, LIVE_CHANNEL, name).await,
            _ => {
                let job = format!("{}/harvestJob/{name}", live_endpoint_path());
                emulator.call("GET", &job, None).await
            }
        };
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create must leave no resource to read, got \
             {status} {body}"
        );
        return;
    }
    let (status, body) = emulator.list_tags(arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource expected 200, got {status} {body}"
    );
    assert_eq!(
        body.get("tags"),
        Some(&json!(map_of(&[KEPT]))),
        "case {case:?}: a refused tag write must leave the stored map alone, got {body}"
    );
}

/// Assert one answer is this service's bound refusal: the modelled client error, stating
/// the bound's value at the member the request sent, with NO `ValidationExceptionType` —
/// the enum names no tag-quota member, so a bound leaves the discriminator unset.
fn assert_bound_refusal(case: &str, site: Site, bound: Bound, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: a tag bound must be refused with HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body),
        "ValidationException",
        "case {case:?}: expected the modelled ValidationException, got {body}"
    );
    assert_eq!(
        validation_type(body),
        "",
        "case {case:?}: a tag bound names no ValidationExceptionType, got {body}"
    );
    let must_state = bound.must_state();
    assert!(
        message(body).contains(&must_state),
        "case {case:?}: the refusal must state the bound {must_state:?}, got {:?}",
        message(body)
    );
    let member = format!("request.{}:", site.member());
    assert!(
        message(body).contains(&member),
        "case {case:?}: the refusal must name the member {member:?} the request sent, got {:?}",
        message(body)
    );
}

/// Assert one answer is this service's reserved-namespace refusal: the modelled client
/// error with the `MEMBER_INVALID` discriminator, stating the namespace.
fn assert_reserved_refusal(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: a reserved tag key must be refused with HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body),
        "ValidationException",
        "case {case:?}: expected the modelled ValidationException, got {body}"
    );
    assert_eq!(
        validation_type(body),
        "MEMBER_INVALID",
        "case {case:?}: the reserved namespace is reported as MEMBER_INVALID, got {body}"
    );
    assert!(
        message(body).contains(RESERVED_TAG_KEY_PREFIX),
        "case {case:?}: the refusal must state the reserved prefix \
         {RESERVED_TAG_KEY_PREFIX:?}, got {:?}",
        message(body)
    );
}

/// An emulator holding the live group -> channel -> origin endpoint chain the create rows
/// are addressed under.
async fn live_hierarchy() -> Emulator {
    let emulator = Emulator::new();
    let (status, body) = emulator.create_group(LIVE_GROUP, json!({})).await;
    assert_eq!(
        status, 200,
        "CreateChannelGroup {LIVE_GROUP} expected 200, got {status} {body}"
    );
    let (status, body) = emulator
        .create_channel(LIVE_GROUP, LIVE_CHANNEL, json!({}))
        .await;
    assert_eq!(
        status, 200,
        "CreateChannel {LIVE_CHANNEL} expected 200, got {status} {body}"
    );
    let (status, body) = emulator
        .create_endpoint(
            LIVE_GROUP,
            LIVE_CHANNEL,
            LIVE_ENDPOINT,
            minimal_endpoint("TS"),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateOriginEndpoint {LIVE_ENDPOINT} expected 200, got {status} {body}"
    );
    emulator
}

/// RULE: a tag map that breaks a bound AND names a key in the reserved namespace is
/// answered with the SAME class at every operation it can arrive at — the class the bound
/// alone earns, byte for byte — while the reserved key alone still earns its own,
/// observably different class, and a clean map is accepted.
#[tokio::test]
async fn one_tag_map_breaking_both_rules_earns_one_refusal_class_at_every_site() {
    let emulator = live_hierarchy().await;

    for bound in Bound::ALL {
        // What the double-fault request is answered with, collected across the sites: the
        // class a client branches on may not depend on which one the map was sent to.
        let mut answers: Vec<(Site, u16, String, String)> = Vec::new();

        for site in Site::ALL {
            if !site.takes_values() && !bound.reaches_a_remover() {
                continue;
            }
            let label = format!("{bound:?} with a reserved key at {site:?}");
            let stem = format!("{}-{}", bound.slug(), site.slug());

            // The bound broken on its own, at this site: the control that says what the
            // request earns when only one rule is broken.
            let name = format!("{stem}-b");
            let arn = match site.mints_a_resource() {
                true => String::new(),
                false => group_with_kept_tag(&emulator, &name).await,
            };
            let alone = format!("{label} (bound alone)");
            let (status, bound_only) =
                send(&emulator, site, &name, &arn, &bound.tags(false)).await;
            assert_bound_refusal(&alone, site, bound, status, &bound_only);
            assert_stored_nothing(&emulator, site, &alone, &name, &arn).await;

            // The reserved key on its own, within every bound: the other control, and the
            // answer the double-fault request must NOT be given here when the bound-only
            // control is given another.
            let name = format!("{stem}-r");
            let arn = match site.mints_a_resource() {
                true => String::new(),
                false => group_with_kept_tag(&emulator, &name).await,
            };
            let mut reserved_only = map_of(&[ORDINARY]);
            reserved_only.insert(reserved_key(), "x".to_string());
            let alone = format!("{label} (reserved alone)");
            let (status, reserved_body) =
                send(&emulator, site, &name, &arn, &reserved_only).await;
            assert_reserved_refusal(&alone, status, &reserved_body);
            assert_stored_nothing(&emulator, site, &alone, &name, &arn).await;

            // Both at once: answered exactly as the bound alone is.
            let name = format!("{stem}-both");
            let arn = match site.mints_a_resource() {
                true => String::new(),
                false => group_with_kept_tag(&emulator, &name).await,
            };
            let (status, both) = send(&emulator, site, &name, &arn, &bound.tags(true)).await;
            assert_bound_refusal(&label, site, bound, status, &both);
            assert_eq!(
                both, bound_only,
                "case {label:?}: a request breaking both rules must be answered exactly as \
                 the same request breaking only the bound is ({bound_only}), got {both}"
            );
            assert!(
                !message(&both).contains(RESERVED_TAG_KEY_PREFIX),
                "case {label:?}: the bound is what was reported, so the sentence states the \
                 bound and not the namespace, got {:?}",
                message(&both)
            );
            assert_stored_nothing(&emulator, site, &label, &name, &arn).await;

            answers.push((
                site,
                status,
                error_type(&both).to_string(),
                validation_type(&both).to_string(),
            ));

            // The clean control at the same site, so none of the verdicts above can be a
            // constant this site answers whatever it is sent.
            let name = format!("{stem}-ok");
            let arn = match site.mints_a_resource() {
                true => String::new(),
                false => group_with_kept_tag(&emulator, &name).await,
            };
            let (status, body) = send(&emulator, site, &name, &arn, &map_of(&[ORDINARY])).await;
            assert_eq!(
                status,
                site.accepted_status(),
                "case {label:?}: a tag map breaking neither rule must be accepted, got \
                 {status} {body}"
            );
        }

        // Every site that can be sent this map answered the same class, so a client reading
        // the discriminator cannot be told two different things about one request.
        let (first_site, first_status, first_type, first_discriminator) = answers
            .first()
            .cloned()
            .expect("every bound reaches at least one of the sites");
        for (site, status, error, discriminator) in &answers {
            assert_eq!(
                (*status, error.as_str(), discriminator.as_str()),
                (first_status, first_type.as_str(), first_discriminator.as_str()),
                "case {bound:?}: {site:?} answered ({status}, {error}, {discriminator:?}) \
                 where {first_site:?} answered ({first_status}, {first_type}, \
                 {first_discriminator:?}); one malformed tag map is one error class"
            );
        }
    }
}
