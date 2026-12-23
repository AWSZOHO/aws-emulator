// SPDX-License-Identifier: CC0-1.0

//! The producer datashare a NAMESPACE REGISTRATION creates, end to end over the
//! awsQuery wire.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`]), so each assertion covers the whole walk:
//! form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The RULE the tables assert, rather than one recorded request: registering a
//! namespace to a consumer account CREATES one internal datashare on that
//! namespace — `DataShare$DataShareType` is documented as "the type of the
//! datashare created by RegisterNamespace" — carrying an association with that
//! account's Glue Data Catalog, which is authorized once the registration falls
//! due; the datashare reads of this service report it for the producer
//! namespace's own ARN, narrowed by the `Status` filter and paged by the
//! `MaxRecords` / `Marker` window the model declares; and releasing the
//! registration takes the association with it, and the datashare with its last
//! association. The rows differ along what the rule generalises over: the
//! namespace that is registered, the consumer account it is registered to, how
//! many consumers one namespace is registered to, how many namespaces produce,
//! the status asked for and the page size asked for.
//!
//! The clock is STOPPED between the advances, so a case that reads a datashare
//! in its transient status reads it in that status however long the host takes
//! over the calls, and nothing here waits for a span to pass.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, element_blocks, Answer, Emulator};
use crate::namespace_registration::{deregister, provisioned, register, settle};

/// The consumer accounts the rows register their namespaces to: example account
/// ids, and the emulator's own account, so the rule is driven over more than one
/// consumer.
const CONSUMERS: [&str; 3] = ["111122223333", "444455556666", "000000000000"];

/// Create a cluster, leave it long enough to be available — which is what a
/// registration change needs it to be — and answer its own namespace ARN, the ARN
/// a datashare of that namespace is produced under.
///
/// Advancing the clock also STOPS it, so every case that follows reads a
/// transient status in the span its own call opened. `pub(crate)` so the suite
/// about the members a datashare publishes seeds its producers the same way.
pub(crate) async fn available_namespace(emulator: &Emulator, cluster_identifier: &str) -> String {
    let created = emulator.create_minimal(cluster_identifier).await;
    assert_eq!(
        created.status, 200,
        "case seed {cluster_identifier}: expected the create to answer 200, got {} with body {}",
        created.status, created.body
    );
    settle(emulator);
    let namespace = created.text("ClusterNamespaceArn").unwrap_or_default();
    assert!(
        !namespace.is_empty(),
        "case seed {cluster_identifier}: expected the cluster's namespace ARN, got body {}",
        created.body
    );
    namespace
}

/// The `<member>` entries of ONE awsQuery list, by DEPTH.
///
/// Needed beside the shared `element_blocks` scanner because this envelope nests
/// a list inside a list: a datashare is a `<member>` of `<DataShares>` and each
/// of its associations is a `<member>` of `<DataShareAssociations>`, so matching
/// the first `</member>` would cut a datashare short. The entries are matched by
/// counting the open and close tags instead.
///
/// `pub(crate)` so a sibling suite reading the same nested list uses this scanner
/// rather than keeping a second copy.
pub(crate) fn members(list: &str) -> Vec<String> {
    const OPEN: &str = "<member";
    const CLOSE: &str = "</member>";
    let mut blocks = Vec::new();
    let mut depth = 0usize;
    let mut entry_start = 0usize;
    let mut index = 0usize;
    while index < list.len() {
        let next_open = list[index..].find(OPEN).map(|at| index + at);
        let next_close = list[index..].find(CLOSE).map(|at| index + at);
        match (next_open, next_close) {
            (Some(open), close) if close.is_none_or(|close| open < close) => {
                let after = &list[open + OPEN.len()..];
                let Some(open_end) = after.find('>') else { break };
                depth += 1;
                index = open + OPEN.len() + open_end + 1;
                if depth == 1 {
                    entry_start = index;
                }
            }
            (_, Some(close)) => {
                if depth == 1 {
                    blocks.push(list[entry_start..close].to_string());
                }
                depth = depth.saturating_sub(1);
                index = close + CLOSE.len();
            }
            _ => break,
        }
    }
    blocks
}

/// The per-datashare blocks one datashare read answered, in the order it reported
/// them. `pub(crate)` for the same reason as [`members`].
pub(crate) fn shares(answer: &Answer) -> Vec<String> {
    element_blocks(&answer.body, "DataShares")
        .first()
        .map(|list| members(list))
        .unwrap_or_default()
}

/// The association blocks of one datashare.
fn associations(share: &str) -> Vec<String> {
    element_blocks(share, "DataShareAssociations")
        .first()
        .map(|list| members(list))
        .unwrap_or_default()
}

/// Read the datashares of one producer namespace, with the members `extra`
/// carries beside the `ProducerArn`.
async fn for_producer(emulator: &Emulator, producer_arn: &str, extra: &[(&str, &str)]) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![("ProducerArn", producer_arn)];
    params.extend_from_slice(extra);
    emulator
        .call("DescribeDataSharesForProducer", &params)
        .await
}

/// The one value of `tag` inside `block`, or `None` when the member is absent.
/// `pub(crate)` for the same reason as [`members`].
pub(crate) fn value(block: &str, tag: &str) -> Option<String> {
    all_text(block, tag).into_iter().next()
}

/// The ONE datashare `answer` reported, held to what an internal producer
/// datashare of `producer_arn` is, and answered for the per-association
/// assertions.
///
/// `pub(crate)` so the suite that mounts the SERVERLESS control plane
/// ([`crate::namespace_registration_serverless`]) asserts the same rule for that
/// arm through this one reader rather than a second copy of it.
pub(crate) fn only_share(case: &str, answer: &Answer, producer_arn: &str) -> String {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    let reported = shares(answer);
    assert_eq!(
        reported.len(),
        1,
        "case {case}: expected exactly one datashare for this producer, got {reported:?} in body {}",
        answer.body
    );
    let share = reported[0].clone();
    assert_eq!(
        value(&share, "ProducerArn").as_deref(),
        Some(producer_arn),
        "case {case}: expected the datashare to be produced by the registered namespace, got {:?}",
        value(&share, "ProducerArn")
    );
    assert_eq!(
        value(&share, "DataShareType").as_deref(),
        Some(state::DATA_SHARE_TYPE_INTERNAL),
        "case {case}: expected DataShareType {:?}, got {:?}",
        state::DATA_SHARE_TYPE_INTERNAL,
        value(&share, "DataShareType")
    );
    assert_eq!(
        value(&share, "AllowPubliclyAccessibleConsumers").as_deref(),
        Some("false"),
        "case {case}: expected the datashare not to be shared to publicly accessible consumers, got {:?}",
        value(&share, "AllowPubliclyAccessibleConsumers")
    );
    assert!(
        value(&share, "DataShareArn").is_some_and(|arn| !arn.is_empty()),
        "case {case}: expected the datashare to carry its own ARN, got {share}"
    );
    share
}

/// Assert the association of `share` with the Data Catalog of
/// `consumer_account`: it is there, it is in `status`, the producer allowed
/// writes on it, and it is dated. `pub(crate)` for the same reason as
/// [`only_share`].
pub(crate) fn assert_association(case: &str, share: &str, consumer_account: &str, status: &str) {
    let consumer = state::data_catalog_consumer(consumer_account);
    let reported = associations(share);
    let Some(association) = reported
        .iter()
        .find(|association| value(association, "ConsumerIdentifier").as_deref() == Some(&consumer))
    else {
        panic!("case {case}: expected an association with {consumer}, got {reported:?}");
    };
    assert_eq!(
        value(association, "Status").as_deref(),
        Some(status),
        "case {case}: expected the association with {consumer} in Status {status:?}, got {:?}",
        value(association, "Status")
    );
    assert_eq!(
        value(association, "ProducerAllowedWrites").as_deref(),
        Some("true"),
        "case {case}: expected the producer to have allowed writes, got {:?}",
        value(association, "ProducerAllowedWrites")
    );
    for dated in ["CreatedDate", "StatusChangeDate"] {
        assert!(
            value(association, dated).is_some_and(|value| !value.is_empty()),
            "case {case}: expected the association to carry a {dated}, got {:?}",
            value(association, dated)
        );
    }
}

#[tokio::test]
async fn registering_a_namespace_creates_an_internal_producer_datashare() {
    let emulator = Emulator::new();

    // The rows differ along the namespace that is registered and the consumer
    // account it is registered to.
    let cases: Vec<(&str, &str, &str)> = vec![
        ("a cluster's namespace", "nsds-one", CONSUMERS[0]),
        (
            "another cluster's namespace, another consumer account",
            "nsds-two",
            CONSUMERS[1],
        ),
        (
            "a third cluster's namespace, this account as the consumer",
            "nsds-three",
            CONSUMERS[2],
        ),
    ];

    for (case, cluster_identifier, consumer) in cases {
        let producer_arn = available_namespace(&emulator, cluster_identifier).await;

        // Before the registration the namespace produces nothing: the datashare
        // the assertions below read is the one THIS call creates.
        let before = for_producer(&emulator, &producer_arn, &[]).await;
        assert!(
            shares(&before).is_empty(),
            "case {case}: expected a namespace nobody registered to produce no datashare, got body {}",
            before.body
        );

        let registered = register(&emulator, &provisioned(cluster_identifier), consumer).await;
        assert_eq!(
            registered.status, 200,
            "case {case}: expected the registration to answer 200, got {} with body {}",
            registered.status, registered.body
        );

        // The registration is made asynchronously, so the association it created
        // is authorized only once the registration's own span has passed — and
        // the datashare is readable in that transient status meanwhile.
        let pending = for_producer(&emulator, &producer_arn, &[]).await;
        let pending_share = only_share(case, &pending, &producer_arn);
        assert_association(
            case,
            &pending_share,
            consumer,
            state::DATA_SHARE_PENDING_AUTHORIZATION,
        );

        settle(&emulator);
        let authorized = for_producer(&emulator, &producer_arn, &[]).await;
        let authorized_share = only_share(case, &authorized, &producer_arn);
        assert_association(
            case,
            &authorized_share,
            consumer,
            state::DATA_SHARE_AUTHORIZED,
        );
        assert_eq!(
            value(&authorized_share, "DataShareArn"),
            value(&pending_share, "DataShareArn"),
            "case {case}: expected the authorization to move the SAME datashare"
        );

        // The datashare is one of the account's own, so it resolves through the
        // read that names a datashare by its ARN too.
        let data_share_arn = value(&authorized_share, "DataShareArn").unwrap_or_default();
        let by_arn = emulator
            .call("DescribeDataShares", &[("DataShareArn", &data_share_arn)])
            .await;
        assert_eq!(
            (by_arn.status, shares(&by_arn).len()),
            (200, 1),
            "case {case}: expected the datashare to resolve by its own ARN, got {} with body {}",
            by_arn.status,
            by_arn.body
        );
    }
}

#[tokio::test]
async fn a_namespace_registered_to_a_second_consumer_shares_with_both() {
    let emulator = Emulator::new();
    let cluster_identifier = "nsds-two-consumers";
    let producer_arn = available_namespace(&emulator, cluster_identifier).await;

    // A datashare is an object of the NAMESPACE and each consumer it reaches is
    // an association on it, so registering the same namespace to a second
    // consumer account shares the same datashare with both.
    for consumer in [CONSUMERS[0], CONSUMERS[1]] {
        let registered = register(&emulator, &provisioned(cluster_identifier), consumer).await;
        assert_eq!(
            registered.status, 200,
            "case seed the registration for {consumer}: expected 200, got {} with body {}",
            registered.status, registered.body
        );
        // The cluster takes one registration change at a time, so each change is
        // let fall due before the next consumer is registered.
        settle(&emulator);
    }

    let both = for_producer(&emulator, &producer_arn, &[]).await;
    let share = only_share("two consumers of one namespace", &both, &producer_arn);
    assert_eq!(
        associations(&share).len(),
        2,
        "case two consumers of one namespace: expected one association per consumer, got body {}",
        both.body
    );
    for consumer in [CONSUMERS[0], CONSUMERS[1]] {
        assert_association(
            "two consumers of one namespace",
            &share,
            consumer,
            state::DATA_SHARE_AUTHORIZED,
        );
    }

    // Releasing ONE registration releases that consumer's association alone.
    let released = deregister(&emulator, &provisioned(cluster_identifier), CONSUMERS[0]).await;
    assert_eq!(
        released.status, 200,
        "case the release of the first consumer: expected 200, got {} with body {}",
        released.status, released.body
    );
    // The release is not instantaneous either: until it falls due the namespace
    // still shares with that catalog consumer.
    let under_way = for_producer(&emulator, &producer_arn, &[]).await;
    assert_association(
        "the release under way",
        &only_share("the release under way", &under_way, &producer_arn),
        CONSUMERS[0],
        state::DATA_SHARE_AUTHORIZED,
    );

    settle(&emulator);
    let after = for_producer(&emulator, &producer_arn, &[]).await;
    let left = only_share("the release once it fell due", &after, &producer_arn);
    let consumers: Vec<String> = all_text(&left, "ConsumerIdentifier");
    assert_eq!(
        consumers,
        vec![state::data_catalog_consumer(CONSUMERS[1])],
        "case the release once it fell due: expected only the other consumer's association to be left, got {consumers:?}"
    );

    // And the datashare itself goes with its LAST association: a namespace
    // registered to nobody shares nothing.
    let last = deregister(&emulator, &provisioned(cluster_identifier), CONSUMERS[1]).await;
    assert_eq!(
        last.status, 200,
        "case the release of the last consumer: expected 200, got {} with body {}",
        last.status, last.body
    );
    settle(&emulator);
    let empty = for_producer(&emulator, &producer_arn, &[]).await;
    assert!(
        shares(&empty).is_empty(),
        "case the last release: expected the namespace to produce no datashare, got body {}",
        empty.body
    );
    let account_wide = emulator.call("DescribeDataShares", &[]).await;
    assert!(
        shares(&account_wide).is_empty(),
        "case the last release: expected the account to hold no datashare, got body {}",
        account_wide.body
    );
}

#[tokio::test]
async fn the_datashares_of_a_producer_are_filtered_by_status_and_paged() {
    let emulator = Emulator::new();

    // One datashare per registered namespace, so the account produces one more
    // than the smallest page the published `MaxRecords` window admits
    // (`state::MAX_RECORDS_MIN`) — which is what gives the paging below a second
    // page to walk to.
    let page = usize::try_from(state::MAX_RECORDS_MIN).expect("the published page floor");
    let mut producers: Vec<String> = Vec::new();
    for index in 0..=page {
        let cluster_identifier = format!("nsds-paged-{index:02}");
        let producer_arn = available_namespace(&emulator, &cluster_identifier).await;
        let registered = register(
            &emulator,
            &provisioned(&cluster_identifier),
            CONSUMERS[index % CONSUMERS.len()],
        )
        .await;
        assert_eq!(
            registered.status, 200,
            "case seed the registration of {cluster_identifier}: expected 200, got {} with body {}",
            registered.status, registered.body
        );
        settle(&emulator);
        producers.push(producer_arn);
    }

    // Each namespace produces its own datashare, and the read that names no
    // producer reports every one of them.
    for (index, producer_arn) in producers.iter().enumerate() {
        let one = for_producer(&emulator, producer_arn, &[]).await;
        let share = only_share(&format!("the datashares of producer {index}"), &one, producer_arn);
        assert_association(
            &format!("the datashares of producer {index}"),
            &share,
            CONSUMERS[index % CONSUMERS.len()],
            state::DATA_SHARE_AUTHORIZED,
        );
    }

    let every = emulator.call("DescribeDataSharesForProducer", &[]).await;
    assert_eq!(
        shares(&every).len(),
        producers.len(),
        "case every producer of the account: expected one datashare per namespace, got body {}",
        every.body
    );

    // "If this field is specified, Amazon Redshift returns the list of datashares
    // that have the specified status": the rows span the statuses the producer
    // filter admits (`smithy_query(query="shape",
    // shape="DataShareStatusForProducer")`), of which only the one the
    // registrations reached reports anything.
    let filters: Vec<(&str, usize)> = vec![
        (state::DATA_SHARE_AUTHORIZED, producers.len()),
        (state::DATA_SHARE_PENDING_AUTHORIZATION, 0),
        ("ACTIVE", 0),
        ("DEAUTHORIZED", 0),
        ("REJECTED", 0),
    ];
    for (status, expected) in filters {
        let filtered = emulator
            .call("DescribeDataSharesForProducer", &[("Status", status)])
            .await;
        assert_eq!(
            shares(&filtered).len(),
            expected,
            "case the datashares in status {status}: expected {expected}, got body {}",
            filtered.body
        );
    }

    // The window the model declares pages the same sequence: a page of the
    // smallest size it admits, then the rest through the `Marker` that page
    // handed out.
    let page_size = state::MAX_RECORDS_MIN.to_string();
    let first = emulator
        .call(
            "DescribeDataSharesForProducer",
            &[("MaxRecords", &page_size)],
        )
        .await;
    assert_eq!(
        shares(&first).len(),
        page,
        "case a page of {page}: expected {page} datashares, got body {}",
        first.body
    );
    let marker = first.text("Marker").unwrap_or_default();
    assert!(
        !marker.is_empty(),
        "case a page of {page}: expected a Marker for the next page, got body {}",
        first.body
    );
    let second = emulator
        .call(
            "DescribeDataSharesForProducer",
            &[("MaxRecords", &page_size), ("Marker", &marker)],
        )
        .await;
    assert_eq!(
        shares(&second).len(),
        producers.len() - page,
        "case the page after the marker: expected the rest of the datashares, got body {}",
        second.body
    );
    assert!(
        second.text("Marker").is_none(),
        "case the last page: expected no Marker beyond it, got {:?}",
        second.text("Marker")
    );
    let paged: Vec<String> = all_text(&first.body, "ProducerArn")
        .into_iter()
        .chain(all_text(&second.body, "ProducerArn"))
        .collect();
    assert_eq!(
        paged,
        all_text(&every.body, "ProducerArn"),
        "case the two pages together: expected the same sequence the unpaged read reported, got {paged:?}"
    );
}
