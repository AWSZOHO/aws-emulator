// SPDX-License-Identifier: CC0-1.0

//! What a `ChangeCidrCollection` request may carry in a `CidrList`, end to end over the
//! router.
//!
//! The rule under test: every entry of a change's `CidrList` must spell a CIDR block — an
//! IPv4 or IPv6 network address, a `/`, and a mask length within that family's width, with
//! every bit below the mask zero — and a request carrying an entry that does not is refused
//! as a WHOLE with the modelled `InvalidInput` (HTTP 400), whose message names the offending
//! entry (`Invalid CIDR Prefix: <entry>`), before any of the collection's state is touched.
//! The modelled `Cidr` string says only that it is 1 to 50 non-blank characters
//! (smithy_query(query="shape",shape="Cidr")), so a collection that "contains authoritative
//! IP information mapping blocks to one or multiple locations" is what the entry has to name
//! a block of.
//!
//! The rule is about the ENTRY, so it is asserted over a table spanning what it generalises
//! over rather than over the one request that exposed it: the rows differ along the address
//! family, which of the three things an entry can get wrong it gets wrong (an address field
//! past its width, a mask past the family's width or not a count at all, host bits set below
//! the mask), the `Action` carrying the entry, where in a multi-change request it sits, and
//! the characters it is written with — and the positive control is a table of well-formed
//! blocks spanning both families and the published mask bounds, each read back through
//! `ListCidrBlocks`.
//!
//! The consequences of the rule are asserted beside it, because they are what a client sees:
//! a refused change leaves the collection holding nothing, so a collection whose every change
//! was refused is one `DeleteCidrCollection` takes away (HTTP 200); and a request carrying a
//! malformed entry is refused as INPUT rather than as a conflict, so
//! `CidrBlockInUseException` stays reserved for a block the collection really does hold
//! elsewhere. The delete's own in-use refusal is checked for the body shape the service
//! answers that class with.
//!
//! The harness (`router`, `call`, `Reply`), the request builders and the shared body check
//! come from the suites that own them, so these tests drive the service through the same
//! router a socket-served request goes through.

use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{
    change, change_collection, create_collection, listed_version, DELETE_IF_EXISTS, PUT,
};
use crate::hosted_zone_records::{call, router, Reply};
use crate::refusal_message_rules::{assert_identity_only_at, message_of};

/// The wire code of a request the service cannot read as a change.
const INVALID_INPUT: &str = "InvalidInput";

/// The wire code of a `PUT` of a block the collection already holds elsewhere.
const BLOCK_IN_USE: &str = "CidrBlockInUseException";

/// The wire code of a delete of a collection that still holds a block, and the status the
/// model declares for it (smithy_query(query="operation",operation="DeleteCidrCollection")).
const COLLECTION_IN_USE: &str = "CidrCollectionInUseException";
const COLLECTION_IN_USE_STATUS: u16 = 400;

/// The message a request carrying `entry` must be refused with: the fixed text the service
/// words this fault with, and the entry exactly as the request sent it.
fn invalid_prefix_message(entry: &str) -> String {
    format!("Invalid CIDR Prefix: {entry}")
}

/// One entry a `CidrList` cannot carry: what is wrong with it, and the entry itself.
struct FaultyEntry {
    case: &'static str,
    entry: &'static str,
}

/// The entries no change may carry. The rows span both address families and each of the
/// three things an entry has to get right: the address fields, the mask length, and the bits
/// below the mask.
const FAULTY_ENTRIES: &[FaultyEntry] = &[
    FaultyEntry {
        case: "an IPv4 mask one past the family's width",
        entry: "198.51.100.0/33",
    },
    FaultyEntry {
        case: "an IPv4 mask far past the family's width",
        entry: "198.51.100.0/128",
    },
    FaultyEntry {
        case: "an IPv4 octet past the width of its field",
        entry: "198.51.100.300/24",
    },
    FaultyEntry {
        case: "an IPv4 address of three octets",
        entry: "198.51.100/24",
    },
    FaultyEntry {
        case: "IPv4 host bits set below the mask",
        entry: "198.51.100.17/24",
    },
    FaultyEntry {
        case: "IPv4 host bits set below a mask that ends inside an octet",
        entry: "198.51.100.129/25",
    },
    FaultyEntry {
        case: "an IPv4 address under the widest mask there is",
        entry: "198.51.100.1/0",
    },
    FaultyEntry {
        case: "an IPv6 mask one past the family's width",
        entry: "2001:db8::/129",
    },
    FaultyEntry {
        case: "IPv6 host bits set below the mask",
        entry: "2001:db8::1/32",
    },
    FaultyEntry {
        case: "an IPv6 address with one group too many separators",
        entry: "2001:db8:::/32",
    },
    FaultyEntry {
        case: "a block carrying no mask at all",
        entry: "198.51.100.0",
    },
    FaultyEntry {
        case: "a mask that is not a decimal count",
        entry: "198.51.100.0/twentyfour",
    },
    FaultyEntry {
        case: "an entry that names no address at all",
        entry: "not-a-block",
    },
    FaultyEntry {
        case: "an entry carrying XML metacharacters",
        entry: "<198.51.100.0/24>",
    },
];

/// Assert that `reply` is the refusal a change carrying `entry` earns.
fn assert_invalid_prefix(reply: &Reply, case: &str, entry: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        INVALID_INPUT,
        "case {case:?}: expected the code {INVALID_INPUT:?}, got {:?}; body {}",
        reply.error_code(),
        reply.body
    );
    let got = message_of(reply, case);
    let expected = invalid_prefix_message(entry);
    assert_eq!(
        got, expected,
        "case {case:?}: expected message {expected:?}, got {got:?}"
    );
}

/// The `(location, block)` pairs the collection `id` holds, as `ListCidrBlocks` reports them.
async fn held_blocks(router: &MultiServiceRouter, id: &str, case: &str) -> Vec<(String, String)> {
    let reply = call(
        router,
        "GET",
        &format!("/2013-04-01/cidrcollection/{id}/cidrblocks"),
        "",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200 from ListCidrBlocks, got {} with body {}",
        reply.status, reply.body
    );
    let locations = reply.all("LocationName");
    reply
        .all("CidrBlock")
        .iter()
        .zip(&locations)
        .map(|(block, location)| ((*location).to_string(), (*block).to_string()))
        .collect()
}

#[tokio::test]
async fn an_entry_that_spells_no_block_is_refused_naming_that_entry() {
    let router = router();
    let id = create_collection(&router, "prefix-rule").await;
    // A second collection of the account holds a block of its own, so a refusal keyed to an
    // account that holds nothing could not be read as the rule holding.
    let beside = create_collection(&router, "prefix-rule-beside").await;
    let seeded = change_collection(&router, &beside, None, &change("beside", PUT, &["10.0.0.0/24"]))
        .await;
    assert_eq!(
        seeded.status, 200,
        "the seeding change must apply, got {} with body {}",
        seeded.status, seeded.body
    );

    let before = listed_version(&router, &id).await;
    for row in FAULTY_ENTRIES {
        let FaultyEntry { case, entry } = *row;
        // Whichever `Action` carries the entry: a block a `PUT` could not store is not one a
        // `DELETE_IF_EXISTS` could have stored either.
        for action in [PUT, DELETE_IF_EXISTS] {
            let case = format!("{case} under {action}");
            let refused =
                change_collection(&router, &id, None, &change("edge_a", action, &[entry])).await;
            assert_invalid_prefix(&refused, &case, entry);
            // A caller-influenced value is encoded into the envelope rather than written
            // into it raw, so the body stays well-formed XML whatever the entry carried.
            assert!(
                !refused.body.contains("<198."),
                "case {case:?}: the refusal must encode the entry into its envelope, got body {}",
                refused.body
            );
        }

        // The refused change wrote nothing: the collection holds no block and its version
        // has not moved.
        let held = held_blocks(&router, &id, case).await;
        assert!(
            held.is_empty(),
            "case {case:?}: the refused change must store nothing, got {held:?}"
        );
        assert_eq!(
            listed_version(&router, &id).await,
            before,
            "case {case:?}: the refused change must leave the collection at version {before}"
        );
    }

    // The collection beside it still holds exactly what it was seeded with.
    let beside_held = held_blocks(&router, &beside, "the collection beside").await;
    assert_eq!(
        beside_held,
        vec![("beside".to_string(), "10.0.0.0/24".to_string())],
        "the refusals must leave the other collection holding its own block"
    );
}

/// One well-formed block: what makes it a block worth a row, and the block itself.
struct Block {
    case: &'static str,
    block: &'static str,
    location: &'static str,
}

/// The blocks a change MAY carry: both address families at each published mask bound (a mask
/// of zero, a mask inside an octet, and the family's full width, which names one address).
const WELL_FORMED: &[Block] = &[
    Block {
        case: "the widest IPv4 block there is",
        block: "0.0.0.0/0",
        location: "widest_v4",
    },
    Block {
        case: "an IPv4 /8",
        block: "10.0.0.0/8",
        location: "edge_a",
    },
    Block {
        case: "an IPv4 mask ending inside an octet",
        block: "198.51.100.128/25",
        location: "edge_b",
    },
    Block {
        case: "an IPv4 /32, which names one address",
        block: "203.0.113.7/32",
        location: "edge_c",
    },
    Block {
        case: "the widest IPv6 block there is",
        block: "::/0",
        location: "widest_v6",
    },
    Block {
        case: "an IPv6 /32",
        block: "2001:db8::/32",
        location: "edge_d",
    },
    Block {
        case: "an IPv6 /128, which names one address",
        block: "2001:db8::1/128",
        location: "edge_e",
    },
    Block {
        case: "an IPv4-mapped IPv6 block",
        block: "::ffff:10.0.0.0/120",
        location: "edge_f",
    },
];

#[tokio::test]
async fn a_change_whose_entries_all_spell_blocks_is_applied_and_read_back() {
    // The positive control of the same rule: each row is stored and reported back, so the
    // check refuses malformed entries rather than refusing blocks.
    let router = router();
    let id = create_collection(&router, "prefix-control").await;
    for row in WELL_FORMED {
        let Block {
            case,
            block,
            location,
        } = *row;
        let applied =
            change_collection(&router, &id, None, &change(location, PUT, &[block])).await;
        assert_eq!(
            applied.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            applied.status, applied.body
        );
        let held = held_blocks(&router, &id, case).await;
        assert!(
            held.contains(&(location.to_string(), block.to_string())),
            "case {case:?}: the applied change must leave {block} in {location}, got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_malformed_entry_is_refused_as_input_rather_than_as_a_conflict() {
    // A request that would ALSO collide with a block the collection holds elsewhere: the
    // entry the service cannot read is a fault of the input, so the refusal is `InvalidInput`
    // naming that entry rather than `CidrBlockInUseException` about the block that collides.
    // The rows differ along where in the request the malformed change sits, so the refusal is
    // not positional.
    let router = router();
    let id = create_collection(&router, "prefix-vs-conflict").await;
    let held = "192.0.2.0/24";
    let seeded = change_collection(&router, &id, None, &change("east", PUT, &[held])).await;
    assert_eq!(
        seeded.status, 200,
        "the seeding change must apply, got {} with body {}",
        seeded.status, seeded.body
    );

    let malformed = "198.51.100.0/33";
    let conflict = change("west", PUT, &[held]);
    let faulty = change("edge_a", PUT, &[malformed]);
    let rows = [
        (
            "the malformed change before the colliding one",
            format!("{faulty}{conflict}"),
        ),
        (
            "the malformed change after the colliding one",
            format!("{conflict}{faulty}"),
        ),
        (
            "both faults inside one change's own list",
            change("west", PUT, &[held, malformed]),
        ),
    ];
    for (case, changes) in &rows {
        let refused = change_collection(&router, &id, None, changes).await;
        assert_invalid_prefix(&refused, case, malformed);
        assert_ne!(
            refused.error_code(),
            BLOCK_IN_USE,
            "case {case:?}: an unreadable entry is not a conflict; body {}",
            refused.body
        );
        // Nothing of the refused request was applied: the held block is where it was, and the
        // location the refused `PUT` named holds nothing.
        let after = held_blocks(&router, &id, case).await;
        assert_eq!(
            after,
            vec![("east".to_string(), held.to_string())],
            "case {case:?}: the refused change must leave the collection as it was, got {after:?}"
        );
    }

    // The control: the SAME colliding change without a malformed entry beside it is still the
    // conflict refusal, so that class is reserved for a block the collection really holds.
    let collided = change_collection(&router, &id, None, &conflict).await;
    assert_eq!(
        collided.error_code(),
        BLOCK_IN_USE,
        "a block the collection holds elsewhere is still the conflict refusal; body {}",
        collided.body
    );
}

#[tokio::test]
async fn a_collection_whose_changes_were_all_refused_is_deleted() {
    // What the rule leaves a client with: a change the service refuses stores nothing, so the
    // collection is empty and the delete takes it away. The rows differ along how the change
    // was refused and how many refused changes the collection saw.
    let router = router();
    let rows = [
        ("one refused change", vec!["198.51.100.0/33"]),
        (
            "three refused changes",
            vec!["198.51.100.0/33", "198.51.100.17/24", "198.51.100.300/24"],
        ),
    ];
    for (index, (case, entries)) in rows.iter().enumerate() {
        let id = create_collection(&router, &format!("deletable-{index}")).await;
        for entry in entries {
            let refused =
                change_collection(&router, &id, None, &change("edge_a", PUT, &[entry])).await;
            assert_invalid_prefix(&refused, case, entry);
        }
        let removed = call(
            &router,
            "DELETE",
            &format!("/2013-04-01/cidrcollection/{id}"),
            "",
        )
        .await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected HTTP 200 from DeleteCidrCollection, got {} with body {}",
            removed.status, removed.body
        );
        let listed = call(&router, "GET", "/2013-04-01/cidrcollection", "").await;
        assert!(
            !listed.all("Id").contains(&id.as_str()),
            "case {case:?}: the deleted collection must be gone from the listing; body {}",
            listed.body
        );
    }
}

#[tokio::test]
async fn a_delete_of_a_collection_that_holds_a_block_is_refused_by_its_code_alone() {
    // The body shape of the delete's own refusal: the service reports this class by its
    // identity alone. The rows differ along what the collection holds when the delete
    // arrives — the family and mask of the block, how many blocks and how many locations —
    // so a body keyed to one collection's contents could not pass.
    let router = router();
    let rows: &[(&str, &[(&str, &str)])] = &[
        ("one IPv4 block in one location", &[("east", "10.0.0.0/24")]),
        ("one IPv6 block in one location", &[("global", "2001:db8::/32")]),
        (
            "several blocks across several locations",
            &[
                ("east", "198.51.100.0/25"),
                ("east", "198.51.100.128/25"),
                ("west", "203.0.113.0/24"),
            ],
        ),
    ];
    for (index, (case, holdings)) in rows.iter().enumerate() {
        let id = create_collection(&router, &format!("in-use-{index}")).await;
        for (location, block) in *holdings {
            let applied =
                change_collection(&router, &id, None, &change(location, PUT, &[block])).await;
            assert_eq!(
                applied.status, 200,
                "case {case:?}: the seeding change must apply, got {} with body {}",
                applied.status, applied.body
            );
        }

        let refused = call(
            &router,
            "DELETE",
            &format!("/2013-04-01/cidrcollection/{id}"),
            "",
        )
        .await;
        assert_identity_only_at(&refused, case, COLLECTION_IN_USE_STATUS, COLLECTION_IN_USE);

        // The refusal left the collection alone: it still holds every block, and emptying it
        // is what makes the delete serve.
        let still = held_blocks(&router, &id, case).await;
        assert_eq!(
            still.len(),
            holdings.len(),
            "case {case:?}: the refused delete must leave every block, got {still:?}"
        );
        for (location, block) in *holdings {
            let emptied =
                change_collection(&router, &id, None, &change(location, DELETE_IF_EXISTS, &[block]))
                    .await;
            assert_eq!(
                emptied.status, 200,
                "case {case:?}: emptying the collection must apply, got {} with body {}",
                emptied.status, emptied.body
            );
        }
        let removed = call(
            &router,
            "DELETE",
            &format!("/2013-04-01/cidrcollection/{id}"),
            "",
        )
        .await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: the emptied collection must delete, got {} with body {}",
            removed.status, removed.body
        );
    }
}
