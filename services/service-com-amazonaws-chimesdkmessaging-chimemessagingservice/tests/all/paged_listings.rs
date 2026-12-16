// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE paging rule every paginated listing of this slice cuts its
//! pages by.
//!
//! RULE under test: a listing builds the ordered view its own rules define, and from there
//! the paging is one rule for every listing — a page carries at most `MaxResults` rows taken
//! from the resume position, a `NextToken` comes back exactly while the view holds rows
//! beyond the page and names the page's LAST row, and the next call resumes at the row AFTER
//! the one the token names, so walking a listing under its own tokens reports the whole view
//! exactly once, in the view's own order, at any page size. A token whose cursor the view no
//! longer holds resumes nothing and is refused HTTP 400 `BadRequestException`, with the noun
//! the listing reports its rows as.
//!
//! Every case drives real HTTP through the production router, and the table spans the whole
//! paginated surface this crate serves — all eleven listings, the app-instance-scoped ones,
//! the channel-scoped ones, the flow-scoped one and the search — against the page sizes that
//! divide a view differently. The expected rows are never written down: each walk is
//! compared with the listing's OWN unpaged answer, so a listing that pages its view
//! differently from the way it reports it cannot pass.

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder and ONE elastic-channel creator per test
// binary: this suite drives `channel_membership.rs`'s `Emulator`, `channel_messaging.rs`'s
// `@httpLabel` encoder and query assembler, and `sub_channels.rs`'s channel helpers rather
// than copying any of them.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR};
use crate::channel_messaging::{encode, query};
use crate::sub_channels::{add_member, channel, configuration, member};

/// The Lambda a seeded channel flow's processor names.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact-profanity";

/// How many rows of each seeded collection the walks below page: enough that a page size of
/// one, two and three each divide the view differently and leave a partial page.
const SEEDED_ROWS: usize = 4;

/// One paginated listing, as a request this suite can ask for any page of.
struct Listing {
    /// The operation, as a failing case names it.
    label: &'static str,
    method: &'static str,
    /// The route's path, with the ARNs it carries already encoded.
    path: String,
    /// The query parameters the route and the VIEW are selected by — everything but the
    /// page size and the token.
    fixed: Vec<(&'static str, String)>,
    /// The request body, for the one listing the model binds to `POST`.
    body: Option<Value>,
    /// The output member the rows arrive in.
    rows: &'static str,
    /// Where inside a row the value that identifies it sits.
    identity: &'static [&'static str],
}

/// Ask `listing` for the page `extra` names (a page size, a token, or neither).
async fn ask(emulator: &Emulator, listing: &Listing, extra: &[(&'static str, String)]) -> Reply {
    let mut params = listing.fixed.clone();
    params.extend(extra.iter().cloned());
    emulator
        .call(
            CREATOR,
            listing.method,
            &format!("{}{}", listing.path, query(&params)),
            listing.body.as_ref(),
        )
        .await
}

/// The rows one answer reports, each reduced to the value that identifies it.
fn rows_of(listing: &Listing, reply: &Reply, case: &str) -> Vec<String> {
    assert_eq!(
        reply.status,
        200,
        "case {case}: {} must answer 200, got {} {:?}",
        listing.label,
        reply.status,
        reply.body
    );
    reply.body[listing.rows]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the answer must carry {:?}, got {:?}",
                listing.rows, reply.body
            )
        })
        .iter()
        .map(|row| {
            let mut value = row;
            for key in listing.identity {
                value = &value[*key];
            }
            value
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: a row must carry {:?}, got {row:?}",
                        listing.identity
                    )
                })
                .to_string()
        })
        .collect()
}

/// Create a channel flow of one processor under [`APP_INSTANCE`] and answer its ARN.
async fn channel_flow(emulator: &Emulator, name: &str, token: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": name,
                "ClientRequestToken": token,
                "Processors": [{
                    "Name": name,
                    "ExecutionOrder": 1,
                    "FallbackAction": "ABORT",
                    "Configuration": { "Lambda": {
                        "ResourceArn": PROCESSOR_LAMBDA,
                        "InvocationType": "ASYNC",
                    } },
                }],
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "seeding the channel flow {name:?}: CreateChannelFlow must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "seeding {name:?}: expected a ChannelFlowArn, got {:?}",
                reply.body
            )
        })
        .to_string()
}

/// Seed one app instance with enough of every resource for each listing to have more rows
/// than the largest page below, and answer the eleven listings that page them.
async fn seed(emulator: &Emulator) -> Vec<Listing> {
    // The hub channel, whose own sub-resources the channel-scoped listings page.
    let hub = channel(
        emulator,
        "paged-hub",
        "paged-hub-token",
        "RESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    // The channels the app-instance-scoped listings page, and that the first channel flow
    // is associated with.
    let mut associated: Vec<String> = Vec::new();
    for index in 0..SEEDED_ROWS {
        associated.push(
            channel(
                emulator,
                &format!("paged-{index}"),
                &format!("paged-token-{index}"),
                "RESTRICTED",
                "PUBLIC",
                None,
            )
            .await,
        );
    }

    // The hub's members, moderators and bans, on DISTINCT identities so a ban never names a
    // member. The creator is already the channel's first member and first moderator, so
    // three of each beside it make four rows.
    for index in 0..SEEDED_ROWS - 1 {
        let added = add_member(emulator, CREATOR, &hub, &member(index)).await;
        assert_eq!(
            added.status, 201,
            "seeding member {index}: CreateChannelMembership must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    for index in SEEDED_ROWS..2 * SEEDED_ROWS - 1 {
        let promoted = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/moderators", encode(&hub)),
                Some(&json!({ "ChannelModeratorArn": member(index) })),
            )
            .await;
        assert_eq!(
            promoted.status, 201,
            "seeding moderator {index}: CreateChannelModerator must answer 201, got {} {:?}",
            promoted.status, promoted.body
        );
    }
    for index in 2 * SEEDED_ROWS..3 * SEEDED_ROWS {
        let banned = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/bans", encode(&hub)),
                Some(&json!({ "MemberArn": member(index) })),
            )
            .await;
        assert_eq!(
            banned.status, 201,
            "seeding ban {index}: CreateChannelBan must answer 201, got {} {:?}",
            banned.status, banned.body
        );
    }
    // The hub carries no channel flow, so its messages are SENT rather than held in
    // processing, and the message listing pages all of them.
    for index in 0..SEEDED_ROWS {
        let sent = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/messages", encode(&hub)),
                Some(&json!({
                    "Content": format!("message {index}"),
                    "Type": "STANDARD",
                    "Persistence": "PERSISTENT",
                    "ClientRequestToken": format!("paged-message-{index}"),
                })),
            )
            .await;
        assert_eq!(
            sent.status, 201,
            "seeding message {index}: SendChannelMessage must answer 201, got {} {:?}",
            sent.status, sent.body
        );
    }

    // The app instance's channel flows, the first of which every channel beside the hub is
    // associated with.
    let mut flows: Vec<String> = Vec::new();
    for index in 0..SEEDED_ROWS {
        let name = format!("flow-{index}");
        flows.push(channel_flow(emulator, &name, &format!("flow-token-{index}")).await);
    }
    for channel_arn in &associated {
        let associated = emulator
            .call(
                CREATOR,
                "PUT",
                &format!("/channels/{}/channel-flow", encode(channel_arn)),
                Some(&json!({ "ChannelFlowArn": flows[0] })),
            )
            .await;
        assert_eq!(
            associated.status, 200,
            "seeding the association of {channel_arn}: AssociateChannelFlow must answer 200, got \
             {} {:?}",
            associated.status, associated.body
        );
    }

    // An ELASTIC channel whose members fill four sub-channels: two members per sub-channel
    // is the target its configuration sets.
    let elastic = channel(
        emulator,
        "paged-elastic",
        "paged-elastic-token",
        "RESTRICTED",
        "PUBLIC",
        Some(configuration(SEEDED_ROWS, 2)),
    )
    .await;
    for index in 3 * SEEDED_ROWS..5 * SEEDED_ROWS {
        let added = add_member(emulator, CREATOR, &elastic, &member(index)).await;
        assert_eq!(
            added.status, 201,
            "seeding elastic member {index}: CreateChannelMembership must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    vec![
        Listing {
            label: "ListChannels",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("app-instance-arn", APP_INSTANCE.to_string()),
                ("privacy", "PUBLIC".to_string()),
            ],
            body: None,
            rows: "Channels",
            identity: &["ChannelArn"],
        },
        Listing {
            label: "SearchChannels",
            method: "POST",
            path: "/channels".to_string(),
            fixed: vec![("operation", "search".to_string())],
            body: Some(json!({ "Fields": [
                { "Key": "MEMBERS", "Values": [CREATOR], "Operator": "INCLUDES" },
            ] })),
            rows: "Channels",
            identity: &["ChannelArn"],
        },
        Listing {
            label: "ListChannelsModeratedByAppInstanceUser",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("scope", "app-instance-user-moderated-channels".to_string()),
                ("app-instance-user-arn", CREATOR.to_string()),
            ],
            body: None,
            rows: "Channels",
            identity: &["ChannelSummary", "ChannelArn"],
        },
        Listing {
            label: "ListChannelMembershipsForAppInstanceUser",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("scope", "app-instance-user-memberships".to_string()),
                ("app-instance-user-arn", CREATOR.to_string()),
            ],
            body: None,
            rows: "ChannelMemberships",
            identity: &["ChannelSummary", "ChannelArn"],
        },
        Listing {
            label: "ListChannelsAssociatedWithChannelFlow",
            method: "GET",
            path: "/channels".to_string(),
            fixed: vec![
                ("scope", "channel-flow-associations".to_string()),
                ("channel-flow-arn", flows[0].clone()),
            ],
            body: None,
            rows: "Channels",
            identity: &["ChannelArn"],
        },
        Listing {
            label: "ListChannelFlows",
            method: "GET",
            path: "/channel-flows".to_string(),
            fixed: vec![("app-instance-arn", APP_INSTANCE.to_string())],
            body: None,
            rows: "ChannelFlows",
            identity: &["ChannelFlowArn"],
        },
        Listing {
            label: "ListChannelMemberships",
            method: "GET",
            path: format!("/channels/{}/memberships", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelMemberships",
            identity: &["Member", "Arn"],
        },
        Listing {
            label: "ListChannelModerators",
            method: "GET",
            path: format!("/channels/{}/moderators", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelModerators",
            identity: &["Moderator", "Arn"],
        },
        Listing {
            label: "ListChannelBans",
            method: "GET",
            path: format!("/channels/{}/bans", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelBans",
            identity: &["Member", "Arn"],
        },
        Listing {
            label: "ListChannelMessages",
            method: "GET",
            path: format!("/channels/{}/messages", encode(&hub)),
            fixed: Vec::new(),
            body: None,
            rows: "ChannelMessages",
            identity: &["MessageId"],
        },
        Listing {
            label: "ListSubChannels",
            method: "GET",
            path: format!("/channels/{}/subchannels", encode(&elastic)),
            fixed: Vec::new(),
            body: None,
            rows: "SubChannels",
            identity: &["SubChannelId"],
        },
    ]
}

#[tokio::test]
async fn every_paginated_listing_walks_its_whole_view_once_under_its_own_tokens() {
    let emulator = Emulator::new();
    let listings = seed(&emulator).await;

    for listing in &listings {
        // The view as the listing itself reports it unpaged: what every paged walk below is
        // compared with, so no expected row is written down here.
        let whole = rows_of(
            listing,
            &ask(&emulator, listing, &[]).await,
            &format!("{}, unpaged", listing.label),
        );
        assert!(
            whole.len() >= SEEDED_ROWS,
            "case {}: the seed must leave at least {SEEDED_ROWS} rows to page, got {whole:?}",
            listing.label
        );

        for page_size in [1_usize, 2, 3] {
            let case = format!("{} at max-results={page_size}", listing.label);
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut reached_the_end = false;
            // A page carries at least one row, so a walk of this view can never need more
            // pages than the view has rows: one more request than that would mean a token
            // resumed where it should not have.
            for _ in 0..=whole.len() {
                let mut extra: Vec<(&'static str, String)> =
                    vec![("max-results", page_size.to_string())];
                if let Some(token) = &token {
                    extra.push(("next-token", token.clone()));
                }
                let reply = ask(&emulator, listing, &extra).await;
                let page = rows_of(listing, &reply, &case);
                assert!(
                    page.len() <= page_size,
                    "case {case}: a page must hold at most {page_size} rows, got {page:?}"
                );
                walked.extend(page);
                match reply.body["NextToken"].as_str() {
                    Some(next) => {
                        assert!(
                            walked.len() < whole.len(),
                            "case {case}: a NextToken must come back only while rows remain, got \
                             {walked:?} of {whole:?}"
                        );
                        token = Some(next.to_string());
                    }
                    None => {
                        reached_the_end = true;
                        break;
                    }
                }
            }
            assert!(
                reached_the_end,
                "case {case}: the walk must reach a page carrying no NextToken, got {walked:?}"
            );
            assert_eq!(
                walked, whole,
                "case {case}: walking the pages must report the whole view exactly once, in the \
                 view's own order"
            );
        }
    }
}

#[tokio::test]
async fn a_next_token_whose_row_left_the_view_is_refused_on_the_view() {
    let emulator = Emulator::new();
    let listings = seed(&emulator).await;

    // (the listing, how the row the token names leaves the view, the noun the refusal calls
    // a row) — one listing per KIND of row that can leave a view: a membership, a moderator
    // and a ban deleted from the channel, and a channel that no longer carries the flow its
    // association listing pages.
    let cases: [(&str, &str, &str); 4] = [
        ("ListChannelMemberships", "memberships", "membership"),
        ("ListChannelModerators", "moderators", "moderator"),
        ("ListChannelBans", "bans", "ban"),
        (
            "ListChannelsAssociatedWithChannelFlow",
            "channel-flow",
            "channel",
        ),
    ];
    for (label, collection, noun) in cases {
        let listing = listings
            .iter()
            .find(|listing| listing.label == label)
            .unwrap_or_else(|| panic!("case {label}: the seed must carry this listing"));

        // The first page of two rows, whose token names the SECOND of them.
        let extra = vec![("max-results", "2".to_string())];
        let first = ask(&emulator, listing, &extra).await;
        let page = rows_of(listing, &first, label);
        let cursor = page
            .last()
            .unwrap_or_else(|| panic!("case {label}: the first page must carry rows"))
            .clone();
        let token = first.body["NextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {label}: a partial listing must hand out a NextToken, got {:?}",
                    first.body
                )
            })
            .to_string();

        // The row the token names leaves the view: a sub-resource is deleted from its
        // channel, and the channel of an association listing is disassociated from the flow.
        let removed = if collection == "channel-flow" {
            emulator
                .call(
                    CREATOR,
                    "DELETE",
                    &format!(
                        "/channels/{}/channel-flow/{}",
                        encode(&cursor),
                        encode(&listing.fixed[1].1)
                    ),
                    None,
                )
                .await
        } else {
            emulator
                .call(
                    CREATOR,
                    "DELETE",
                    &format!("{}/{}", listing.path, encode(&cursor)),
                    None,
                )
                .await
        };
        assert!(
            (200..300).contains(&removed.status),
            "case {label}: removing {cursor} from the view must succeed, got {} {:?}",
            removed.status,
            removed.body
        );
        assert!(
            !rows_of(
                listing,
                &ask(&emulator, listing, &[]).await,
                &format!("{label}, after the removal"),
            )
            .contains(&cursor),
            "case {label}: {cursor} must have left the view"
        );

        // The token still decodes — this store sealed it — but it names a position this view
        // no longer has, so it resumes nothing.
        let resumed = ask(
            &emulator,
            listing,
            &[("max-results", "2".to_string()), ("next-token", token)],
        )
        .await;
        let expected =
            format!("NextToken does not resume this view: the {noun} it names is no longer in it");
        assert_eq!(
            (
                resumed.status,
                resumed.error_code(),
                resumed.error_message()
            ),
            (400, "BadRequestException", expected.as_str()),
            "case {label}: expected HTTP 400 BadRequestException {expected:?}, got {} {:?}",
            resumed.status,
            resumed.body
        );
    }
}
