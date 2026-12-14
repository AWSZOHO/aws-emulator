// SPDX-License-Identifier: CC0-1.0

//! What a name server of a public hosted zone answers for a name at or below a DELEGATION the
//! zone holds — the zone cut where its own authority ends.
//!
//! RULE: **an `NS` record set at a name other than the zone's apex is a zone cut, so the zone's
//! name servers hold no authority at or below that name: a query for such a name is answered
//! `NOERROR` with the AA bit CLEAR, an EMPTY answer section, exactly the delegation's own `NS`
//! records (owned by the delegated name) in the authority section and the addresses the zone
//! holds for those name servers as glue in the additional section — even when the parent zone
//! still holds record sets below the cut. Take the `NS` record set away and the same name is
//! answered AUTHORITATIVELY from the parent's own record again.** (RFC 1034 §4.3.2: the parent's
//! authority ends at the cut, and a referral is how a resolver is sent to the child's servers.)
//!
//! The rows span what the rule generalises over: the depth of the queried name under the cut (the
//! delegated name itself, a child of it, a grandchild), the record TYPE asked about (`A`, `TXT`,
//! the `NS` of the cut itself, a type the parent holds nothing of, and `ANY`), whether the parent
//! holds a record set at the queried name at all, and the two name-server forms a delegation
//! names — a host INSIDE the delegated subdomain, which needs glue, and one outside it, which
//! does not. The sibling name outside the cut is the control: the zone is still served
//! authoritatively everywhere else.
//!
//! The wire harness is the one the sibling `authoritative_name_servers` suite owns (its
//! mounting, its zone create, its record publication and its one DNS exchange), so this suite
//! adds no second reading of a reply.

use simple_dns::{QTYPE, RCODE, TYPE};

use crate::authoritative_name_servers::{asked, create_zone, name_servers, publish, served};
use crate::hosted_zone_records::{call, change_batch_body, change_element, RecordRow};

/// The zone the rows ask inside, the delegated subdomain inside it, and the names under that
/// delegation the parent still holds records at.
const APEX: &str = "cutzone.example.com";
/// See [`APEX`].
const DELEGATED: &str = "branch.cutzone.example.com";

/// The record sets the parent zone holds: the delegation at [`DELEGATED`], an address the parent
/// still holds BELOW the cut (which it must not serve), the glue of the delegated name server
/// that lies inside the subdomain, a text record under the cut, and a sibling outside the cut
/// that is the control.
const PUBLISHED: &[RecordRow] = &[
    RecordRow {
        name: DELEGATED,
        rr_type: "NS",
        ttl: 172_800,
        values: &["ns1.branch.cutzone.example.com", "ns-child.example.net"],
    },
    RecordRow {
        name: "ns1.branch.cutzone.example.com",
        rr_type: "A",
        ttl: 172_800,
        values: &["192.0.2.53"],
    },
    RecordRow {
        name: "www.branch.cutzone.example.com",
        rr_type: "A",
        ttl: 60,
        values: &["192.0.2.80"],
    },
    RecordRow {
        name: "deep.www.branch.cutzone.example.com",
        rr_type: "TXT",
        ttl: 60,
        values: &["\"staged below the cut\""],
    },
    RecordRow {
        name: "www.cutzone.example.com",
        rr_type: "A",
        ttl: 60,
        values: &["192.0.2.90"],
    },
];

/// The type code of the record forms this suite reads back, as RFC 1035 §3.2.2 numbers them.
const NS_TYPE_CODE: u16 = 2;
/// See [`NS_TYPE_CODE`].
const A_TYPE_CODE: u16 = 1;
/// See [`NS_TYPE_CODE`].
const SOA_TYPE_CODE: u16 = 6;

/// One row: the name a resolver asks about and the type it asks for.
struct Row {
    case: &'static str,
    name: &'static str,
    kind: QTYPE,
}

/// The rows at or below the cut, which every one of them must be referred for.
const REFERRED: &[Row] = &[
    Row {
        case: "the delegated name itself, asked for an address",
        name: DELEGATED,
        kind: QTYPE::TYPE(TYPE::A),
    },
    Row {
        case: "the delegation's own NS record set, which the parent does not answer with",
        name: DELEGATED,
        kind: QTYPE::TYPE(TYPE::NS),
    },
    Row {
        case: "a name below the cut the parent still holds an address at",
        name: "www.branch.cutzone.example.com",
        kind: QTYPE::TYPE(TYPE::A),
    },
    Row {
        case: "a name below the cut asked for a type the parent holds nothing of",
        name: "www.branch.cutzone.example.com",
        kind: QTYPE::TYPE(TYPE::MX),
    },
    Row {
        case: "a grandchild of the cut the parent holds a text record at",
        name: "deep.www.branch.cutzone.example.com",
        kind: QTYPE::TYPE(TYPE::TXT),
    },
    Row {
        case: "a name below the cut the parent holds nothing at",
        name: "absent.branch.cutzone.example.com",
        kind: QTYPE::TYPE(TYPE::A),
    },
    Row {
        case: "a question about every type at a name below the cut",
        name: "www.branch.cutzone.example.com",
        kind: QTYPE::ANY,
    },
    Row {
        case: "the key set of a name below the cut, which the child zone publishes",
        name: "www.branch.cutzone.example.com",
        kind: QTYPE::TYPE(TYPE::DNSKEY),
    },
];

#[tokio::test]
async fn a_name_below_a_delegation_is_referred_to_the_delegated_name_servers() {
    let (router, engine) = served();
    let (zone_id, hosts) = create_zone(&router, APEX, "zone-cut-referral", "").await;
    publish(&router, &zone_id, PUBLISHED).await;
    let plane = name_servers(&engine);
    let host = hosts.first().expect("the zone publishes name servers");

    for row in REFERRED {
        let answered = asked(&plane, row.case, host, row.name, row.kind);
        assert_eq!(
            answered.code,
            RCODE::NoError,
            "case {:?}: a referral is NOERROR, got {answered:?}",
            row.case
        );
        assert!(
            !answered.authoritative,
            "case {:?}: a referral carries no authority of this zone's, got {answered:?}",
            row.case
        );
        assert!(
            answered.records.is_empty(),
            "case {:?}: a referral carries an empty answer section, got {answered:?}",
            row.case
        );
        let mut referred: Vec<(String, u16, String)> = answered.authority_data.clone();
        referred.sort();
        assert_eq!(
            referred,
            vec![
                (
                    DELEGATED.to_string(),
                    NS_TYPE_CODE,
                    "ns-child.example.net".to_string()
                ),
                (
                    DELEGATED.to_string(),
                    NS_TYPE_CODE,
                    "ns1.branch.cutzone.example.com".to_string()
                ),
            ],
            "case {:?}: the authority section is exactly the delegation's own NS records, got \
             {answered:?}",
            row.case
        );
        // The glue: the address the zone holds for the name server INSIDE the delegated
        // subdomain, and nothing for the one outside it, which a resolver resolves itself.
        assert_eq!(
            answered.additional,
            vec![(
                "ns1.branch.cutzone.example.com".to_string(),
                A_TYPE_CODE,
                "192.0.2.53".to_string()
            )],
            "case {:?}: the additional section carries the delegation's glue, got {answered:?}",
            row.case
        );
    }

    // The control: a sibling name OUTSIDE the cut is still answered authoritatively out of the
    // zone's own record, so it is the cut that is honoured and not the zone that stopped being
    // served.
    let sibling = asked(
        &plane,
        "a sibling outside the cut",
        host,
        "www.cutzone.example.com",
        QTYPE::TYPE(TYPE::A),
    );
    assert!(
        sibling.authoritative
            && sibling.code == RCODE::NoError
            && sibling.records
                == vec![(
                    "www.cutzone.example.com".to_string(),
                    60,
                    "192.0.2.90".to_string()
                )],
        "case \"a sibling outside the cut\": expected the zone's own authoritative answer, got \
         {sibling:?}"
    );

    // And the apex's own NS record set is the zone's own delegation rather than a cut, so it is
    // answered as this zone's data.
    let apex = asked(
        &plane,
        "the zone's own apex NS record set",
        host,
        APEX,
        QTYPE::TYPE(TYPE::NS),
    );
    assert!(
        apex.authoritative && apex.records.len() == hosts.len(),
        "case \"the zone's own apex NS record set\": expected the zone's own delegation, got \
         {apex:?}"
    );
}

#[tokio::test]
async fn deleting_the_delegation_returns_the_name_below_it_to_the_parents_own_authority() {
    // The other half of the rule: the cut is the `NS` record set, so taking it away makes the
    // parent authoritative for the name again — with its own record, and its own apex authority
    // on a negative answer.
    let (router, engine) = served();
    let (zone_id, hosts) = create_zone(&router, APEX, "zone-cut-removed", "").await;
    publish(&router, &zone_id, PUBLISHED).await;
    let plane = name_servers(&engine);
    let host = hosts.first().expect("the zone publishes name servers");
    let below = "www.branch.cutzone.example.com";

    let referred = asked(
        &plane,
        "before the delegation is removed",
        host,
        below,
        QTYPE::TYPE(TYPE::A),
    );
    assert!(
        !referred.authoritative && referred.records.is_empty(),
        "case \"before the delegation is removed\": expected a referral, got {referred:?}"
    );

    let deletion = change_element(
        "DELETE",
        &RecordRow {
            name: DELEGATED,
            rr_type: "NS",
            ttl: 172_800,
            values: &["ns1.branch.cutzone.example.com", "ns-child.example.net"],
        },
    );
    let reply = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&deletion, Some("the delegation is withdrawn")),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "deleting the delegation: expected 200, got {} with body {}",
        reply.status, reply.body
    );

    let served_now = asked(
        &plane,
        "after the delegation is removed",
        host,
        below,
        QTYPE::TYPE(TYPE::A),
    );
    assert!(
        served_now.authoritative
            && served_now.records
                == vec![(below.to_string(), 60, "192.0.2.80".to_string())]
            && served_now.additional.is_empty(),
        "case \"after the delegation is removed\": expected the parent's own authoritative \
         answer, got {served_now:?}"
    );
    // And the authority it states is the zone's OWN delegation — the apex name servers the
    // account's delegation set publishes — rather than the delegation that was withdrawn
    // ("copy the NS RRs for the zone into the authority section", RFC 1034 §4.3.2).
    let mut stated: Vec<String> = served_now
        .authority_data
        .iter()
        .filter(|(name, kind, _value)| name == APEX && *kind == NS_TYPE_CODE)
        .map(|(_name, _kind, value)| value.clone())
        .collect();
    stated.sort();
    let mut published: Vec<String> = hosts
        .iter()
        .map(|host| host.trim_end_matches('.').to_lowercase())
        .collect();
    published.sort();
    assert_eq!(
        stated, published,
        "case \"after the delegation is removed\": the authority section must name the zone's \
         own apex name servers, got {served_now:?}"
    );

    // A name the parent holds nothing of the asked-for type at is now its own negative answer,
    // carrying the zone's apex SOA rather than a delegation.
    let negative = asked(
        &plane,
        "a type the parent holds nothing of, after the delegation is removed",
        host,
        below,
        QTYPE::TYPE(TYPE::MX),
    );
    assert!(
        negative.authoritative
            && negative.records.is_empty()
            && negative.authority == vec![(APEX.to_string(), SOA_TYPE_CODE)],
        "case \"a type the parent holds nothing of, after the delegation is removed\": expected \
         the zone's own negative answer, got {negative:?}"
    );
}
