// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `CacheNodeTypeSpecificValues` list a node-type-scoped
//! parameter publishes.
//!
//! The rule under test: a parameter whose value the cache node type fixes
//! publishes one `CacheNodeType`/`Value` pair per cache node type a new cluster
//! of the family's own engine line can be CREATED on, ordered by the cache node
//! type's name, each value computed from that node type's published byte
//! capacity. Two consequences the rows below pin:
//!
//! * the catalogue's previous generation — the families it groups under
//!   "Previous generation: (not recommended. Existing clusters are still
//!   supported but creation of new clusters is not supported for these types.)"
//!   (`smithy_query(query="doc", shape="CreateCacheClusterMessage",
//!   member="CacheNodeType")`) — reports no per-node-type default, on any line,
//!   while the current generation of the same size does;
//! * the pairs are ordered by NAME, so the entry a caller looks a node type up
//!   at does not depend on the order this crate happens to hold its capacities
//!   in.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the response
//! scanners in [`crate::describe_cache_parameters`] and the engine-default driver
//! in [`crate::custom_group_parameter_catalog`]; only the HTTP status and the XML
//! body are inspected, so a list that was not projected from the persisted
//! catalog cannot pass. The tables range over the axes the rule generalises over
//! — the engine catalog, the family's version line, the read the list is carried
//! by (a family default group, a group of one's own and a family's engine
//! defaults), the node-type-scoped parameter, and the node type's family and
//! size — so the one family and the one node type a recorded call happens to
//! name are each one row of many.

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, one, reported};
use crate::harness::{Emulator, Reply};
use crate::node_type_scoped_parameter_inventory::scoped_parameters;

/// The families whose list this suite reads: both engine catalogs, an oldest
/// line, a middle one and the newest of each, so the rule is asserted on lines
/// that differ in which node type families they run and in which parameters are
/// node-type-scoped at all.
const FAMILIES: [&str; 6] = [
    "memcached1.4",
    "memcached1.6",
    "redis2.6",
    "redis5.0",
    "redis7",
    "valkey9",
];

/// A previous-generation cache node type and a current-generation one of the
/// same node size, as `(previous, current)`.
///
/// Source: `CreateCacheClusterMessage$CacheNodeType`'s own grouping — T1, M1,
/// M2, M3, C1 and R3 are the families it lists as the previous generation, and
/// each row pairs one of them with a current-generation type of the same size,
/// so a row that fails says the generation decided the answer and not the size.
const GENERATIONS: [(&str, &str); 6] = [
    ("cache.t1.micro", "cache.t2.micro"),
    ("cache.m1.large", "cache.m4.large"),
    ("cache.m2.4xlarge", "cache.r4.4xlarge"),
    ("cache.m3.medium", "cache.t3.medium"),
    ("cache.c1.xlarge", "cache.m4.xlarge"),
    ("cache.r3.8xlarge", "cache.r4.8xlarge"),
];

/// One value row: a family, a node-type-scoped parameter of it, a cache node
/// type and the value that node type fixes.
///
/// Source: the node type's published byte capacity
/// (`state::NODE_TYPE_CAPACITIES`, the per-node-type memory the ElastiCache
/// node-type-specific parameter tables publish) and the share each parameter is
/// of it — the whole capacity in bytes for the memory bound, a tenth of it for a
/// replica's output buffer, a twentieth for the client output buffers, the same
/// capacity in mebibytes for the Memcached cache size and one thread per vCPU.
/// The first four rows are one node type whose published capacity is NOT a whole
/// number of mebibytes, read through every share of it: a capacity rounded to a
/// whole mebibyte would answer the Memcached row alone correctly and every byte
/// row 361,759 bytes short.
const PUBLISHED_VALUES: [(&str, &str, &str, &str); 8] = [
    ("redis7", "maxmemory", "cache.m4.10xlarge", "166047614239"),
    (
        "redis7",
        "client-output-buffer-limit-replica-hard-limit",
        "cache.m4.10xlarge",
        "16604761424",
    ),
    (
        "redis7",
        "maxmemory-clients",
        "cache.m4.10xlarge",
        "8302380712",
    ),
    (
        "memcached1.4",
        "max_cache_memory",
        "cache.m4.10xlarge",
        "158355",
    ),
    ("memcached1.4", "num_threads", "cache.m4.10xlarge", "40"),
    ("redis5.0", "maxmemory", "cache.t4g.medium", "3317862236"),
    (
        "redis2.6",
        "client-output-buffer-limit-slave-soft-limit",
        "cache.m5.large",
        "685454275",
    ),
    ("memcached1.6", "max_cache_memory", "cache.m5.large", "6537"),
];

/// The three reads of one family that carry a `CacheNodeTypeSpecificParameters`
/// list: its default group, a group created from the same family, and the
/// family's engine defaults.
async fn reads(emulator: &Emulator, family: &str, own: &str) -> Vec<(&'static str, Reply)> {
    vec![
        (
            "default group",
            describe_ok(
                emulator,
                &format!("default.{family}"),
                &[("MaxRecords", "100")],
            )
            .await,
        ),
        (
            "own group",
            describe_ok(emulator, own, &[("MaxRecords", "100")]).await,
        ),
        ("engine defaults", engine_defaults(emulator, family).await),
    ]
}

/// The group this suite creates from `family`.
fn own_group(family: &str) -> String {
    format!("scoped-values-{}", family.replace('.', ""))
}

#[tokio::test]
async fn the_pairs_are_ordered_by_cache_node_type() {
    let emulator = Emulator::new();

    for family in FAMILIES {
        let own = own_group(family);
        create_group(&emulator, &own, family).await;
        for (read, reply) in reads(&emulator, family, &own).await {
            let scoped: Vec<_> = reported(&reply)
                .into_iter()
                .filter(|row| row.node_type_specific)
                .collect();
            assert!(
                !scoped.is_empty(),
                "case {family}/{read}: a published family reports the parameters its node type \
                 fixes, got {}",
                reply.body
            );
            for row in &scoped {
                let case = format!("{family}/{read}/{}", row.name);
                let pairs = row.node_type_values();
                assert!(
                    pairs.len() > 1,
                    "case {case}: a node-type-scoped parameter reports every node type its line \
                     creates clusters on, got {pairs:?}"
                );
                let names: Vec<String> = pairs
                    .iter()
                    .map(|(node_type, _)| node_type.clone())
                    .collect();
                let mut ordered = names.clone();
                ordered.sort();
                assert_eq!(
                    names, ordered,
                    "case {case}: the pairs are ordered by cache node type, got {names:?}"
                );
                ordered.dedup();
                assert_eq!(
                    ordered.len(),
                    names.len(),
                    "case {case}: a node type is reported once, got {names:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_previous_generation_node_type_reports_no_value_while_its_size_does() {
    let emulator = Emulator::new();

    for family in FAMILIES {
        let own = own_group(family);
        create_group(&emulator, &own, family).await;
        for (read, reply) in reads(&emulator, family, &own).await {
            for parameter in scoped_parameters(family) {
                let case = format!("{family}/{read}/{parameter}");
                let pairs = one(&reply, &case, &parameter).node_type_values();
                for (previous, current) in GENERATIONS {
                    let reported_value = |wanted: &str| -> Option<String> {
                        pairs
                            .iter()
                            .find(|(node_type, _)| node_type == wanted)
                            .map(|(_, value)| value.clone())
                    };
                    assert_eq!(
                        reported_value(previous),
                        None,
                        "case {case}/{previous}: no new cluster is created on a \
                         previous-generation node type, so it fixes no value, got {pairs:?}"
                    );
                    let value = reported_value(current);
                    assert!(
                        value.is_some_and(|value| value.parse::<i64>().unwrap_or_default() > 0),
                        "case {case}/{current}: a current-generation node type of the same size \
                         fixes a positive value, got {pairs:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_node_type_reports_the_share_of_its_published_byte_capacity() {
    let emulator = Emulator::new();

    // One group of its own per family, created once: the rows of one family are
    // answered through the same group.
    let mut created: Vec<&str> = Vec::new();
    for (family, parameter, node_type, expected) in PUBLISHED_VALUES {
        let own = own_group(family);
        if !created.contains(&family) {
            create_group(&emulator, &own, family).await;
            created.push(family);
        }
        // The value a node type fixes is the node type's own, so every read of
        // that family answers the same number for it.
        for (read, reply) in reads(&emulator, family, &own).await {
            let case = format!("{family}/{read}/{parameter}/{node_type}");
            let row = one(&reply, &case, parameter);
            let value = row
                .node_type_values()
                .into_iter()
                .find(|(reported_type, _)| reported_type == node_type)
                .map(|(_, value)| value);
            assert_eq!(
                value.as_deref(),
                Some(expected),
                "case {case}: expected the published value {expected}, got {value:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_memcached_cache_size_is_the_same_capacity_the_memory_bound_reports() {
    let emulator = Emulator::new();

    // The invariant behind the rows above, over the WHOLE published list rather
    // than a sample of it: the two engine catalogs report one capacity per node
    // type in two units, so the Memcached cache size in mebibytes is the Redis
    // OSS memory bound in bytes rounded to the nearest mebibyte for every node
    // type both lines create clusters on.
    const BYTES_PER_MIB: i64 = 1024 * 1024;
    let memory = one(
        &describe_ok(&emulator, "default.redis7", &[("MaxRecords", "100")]).await,
        "redis7",
        "maxmemory",
    )
    .node_type_values();
    let cache_size = one(
        &describe_ok(&emulator, "default.memcached1.6", &[("MaxRecords", "100")]).await,
        "memcached1.6",
        "max_cache_memory",
    )
    .node_type_values();
    assert!(
        !memory.is_empty() && memory.len() == cache_size.len(),
        "both engine catalogs report the same node types, got {} and {}",
        memory.len(),
        cache_size.len()
    );
    for (node_type, bytes) in &memory {
        let case = node_type;
        let bytes: i64 = bytes
            .parse()
            .unwrap_or_else(|_| panic!("case {case}: expected a number of bytes, got {bytes:?}"));
        let (_, mebibytes) = cache_size
            .iter()
            .find(|(other, _)| other == node_type)
            .unwrap_or_else(|| panic!("case {case}: the Memcached catalog reports this node type"));
        let mebibytes: i64 = mebibytes.parse().unwrap_or_else(|_| {
            panic!("case {case}: expected a number of mebibytes, got {mebibytes:?}")
        });
        assert_eq!(
            mebibytes,
            (bytes + BYTES_PER_MIB / 2) / BYTES_PER_MIB,
            "case {case}: the cache size is the published byte capacity {bytes} in mebibytes"
        );
    }
}
