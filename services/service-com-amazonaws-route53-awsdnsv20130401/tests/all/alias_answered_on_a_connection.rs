// SPDX-License-Identifier: CC0-1.0

//! An ALIAS to a resource this emulator serves, asked of the zone's own name servers over a
//! CONNECTION rather than in a datagram.
//!
//! RULE: **a name server answers a query carried on a connection with the same answer it answers
//! the same query in a datagram with — the transport decides the FRAMING and nothing else — so an
//! `A`/`AAAA` alias record set whose `AliasTarget` names a resource of this emulator is answered,
//! over either transport, with records of the type asked about owned by the ALIASED name and
//! never with an empty answer or a `CNAME`.** `AliasTarget` is "information about the Amazon Web
//! Services resource, such as a CloudFront distribution … that you want to route traffic to" and
//! `AliasTarget$DNSName` is the name that resource publishes — in this emulator the `host:port`
//! the service that opened its listener published — while `RecordDataEntry` documents the answer
//! for an alias to such a resource as "an IP address … for the … resource". The framing is RFC
//! 1035 §4.2.2's: "messages sent over TCP connections use server port 53 (decimal). The message is
//! prefixed with a two byte length field which gives the message length", one message after
//! another on the one connection.
//!
//! Why it matters: a stub resolver asks over a connection whenever it was told to, and every
//! resolver falls back to one. A zone that answers a datagram with the resource's address and a
//! connection with an empty answer section leaves the aliased name unresolvable for exactly those
//! clients — the alternate domain name of a distribution resolves to no address at all, which
//! looks like a DNS outage rather than a configuration error, while the control plane reports the
//! alias created and in sync.
//!
//! The sibling suite [`crate::alias_served_plane_address_family`] spans the ADDRESS FAMILIES an
//! alias target is published in, and the framing itself is read in `service_common`'s own unit
//! test of the carrier; what this one adds is a zone's ANSWER over that transport, and the answer
//! it states where it has no record of the asked-for type to answer with at all. Its rows span
//! what the rule generalises over: the type the alias carries and the query asks about (`A` and
//! `AAAA`), the family the target is published in (an IPv4 loopback edge and a dual-stack bind
//! whose address is an IPv4 address written in the IPv6 form), how the client SPELLS the name it
//! asks about, WHICH of the zone's published name servers the client follows, and how many
//! messages one connection carries — every row is asked over a connection and in a datagram, and
//! the two answers are required to agree.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier, DNS_PORT};
use simple_dns::rdata::RData;
use simple_dns::{Name, Packet, PacketFlag, Question, QCLASS, QTYPE, RCODE};
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, create_zone_body, Reply};
use crate::record_set_validation::{change, submit, Rrset};
use crate::served_record_ttl::asked_type;

/// The zone every row below is queried inside.
const ZONE: &str = "cdn-connection.example.com";

/// The hosted zone id an `AliasTarget` naming a CloudFront distribution carries: "CloudFront
/// distribution: Specify `Z2FDTNDATAQYW2`" (`AliasTarget$HostedZoneId`).
const CLOUDFRONT_ALIAS_ZONE: &str = "Z2FDTNDATAQYW2";

/// The TTL an answer for an alias to an Amazon Web Services resource carries: "if you're creating
/// an alias resource record set, omit TTL. Amazon Route 53 uses the value of the TTL for the alias
/// target" (`ResourceRecordSet$TTL`), and such a target is no record set of this zone and holds
/// none to read.
const ALIAS_ANSWER_TTL: u32 = 60;

/// The id the queries below are framed with, so a reply can be matched to the message it answers.
const QUERY_ID: u16 = 0x3b7c;

/// How much of a connection one exchange may buffer: a DNS message cannot be longer than the two
/// octets that frame it can count, so this is the whole of one, read in one piece.
const MESSAGE_CEILING: usize = u16::MAX as usize;

/// The addresses the planes this suite aliases are published at, each beside the signing name of
/// the service that answers there — what the service that opened a listener for one of its
/// resources records engine-wide (`service_common::published_data_planes`), under the `host:port`
/// it published as that resource's own endpoint.
const SERVED_PLANES: &[(&str, &str)] = &[
    // The address CloudFront publishes as a distribution's `DomainName`.
    ("127.0.0.1:34731", "cloudfront"),
    // A listener on a dual-stack bind, whose address is an IPv4 address written in the IPv6 form.
    ("[::ffff:198.51.100.4]:34733", "cloudfront"),
];

/// One row: the alias record set to seed and the record data every name server must answer the
/// query for it with, over a connection as in a datagram.
struct Row {
    case: &'static str,
    /// The name the alias record set stands at, inside [`ZONE`].
    name: &'static str,
    /// The record set's own type, which is also the type queried.
    rr_type: &'static str,
    /// The `AliasTarget.DNSName` the record set routes to: one of [`SERVED_PLANES`].
    target: &'static str,
    /// The address the answer must carry, in the form the queried type carries it.
    answer: &'static str,
}

/// How a client may SPELL the name it asks about: a DNS name is compared without regard to case
/// ("comparisons on name should be done in a case-insensitive manner", RFC 1035 §2.3.3) and the
/// root label may be written or left off, so each spelling asks about the SAME aliased name and
/// must be answered under it.
const SPELLINGS: &[&str] = &["as written", "in upper case", "with the root label"];

/// `name` as `spelling` writes it.
fn spelled(name: &str, spelling: &str) -> String {
    match spelling {
        "as written" => name.to_string(),
        "in upper case" => name.to_ascii_uppercase(),
        "with the root label" => format!("{name}."),
        other => panic!("the suite spells no name {other:?}"),
    }
}

/// The rows, crossing the type asked about with the family the target is published in.
const ROWS: &[Row] = &[
    Row {
        case: "an A query for an alternate domain name aliased to a loopback edge",
        name: "www.cdn-connection.example.com",
        rr_type: "A",
        target: "127.0.0.1:34731",
        answer: "127.0.0.1",
    },
    Row {
        case: "an AAAA query for that same alternate domain name",
        name: "www.cdn-connection.example.com",
        rr_type: "AAAA",
        target: "127.0.0.1:34731",
        answer: "::ffff:127.0.0.1",
    },
    Row {
        case: "an A query for a name aliased to a dual-stack edge",
        name: "dual.cdn-connection.example.com",
        rr_type: "A",
        target: "[::ffff:198.51.100.4]:34733",
        answer: "198.51.100.4",
    },
    Row {
        case: "an AAAA query for that dual-stack edge",
        name: "dual.cdn-connection.example.com",
        rr_type: "AAAA",
        target: "[::ffff:198.51.100.4]:34733",
        answer: "::ffff:198.51.100.4",
    },
];

/// A router with just this service mounted, beside the engine it was mounted on — which is where
/// the register of the planes this emulator serves lives, and the register of the name servers it
/// answers DNS for.
fn served() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Create [`ZONE`] and answer its bare id beside the hosts it was delegated to.
async fn create_zone(router: &MultiServiceRouter) -> (String, Vec<String>) {
    let reply: Reply = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "alias-answered-on-a-connection", ""),
    )
    .await;
    assert_eq!(
        reply.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        reply.status, reply.body
    );
    let id = reply
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", reply.body))
        .trim_start_matches("/hostedzone/")
        .to_string();
    let hosts: Vec<String> = reply
        .all("DelegationSet/NameServers/NameServer")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !hosts.is_empty(),
        "the create must publish the zone's name servers; body {}",
        reply.body
    );
    (id, hosts)
}

/// One question, as a client frames it in a message.
fn query(name: &str, kind: QTYPE) -> Vec<u8> {
    let mut packet = Packet::new_query(QUERY_ID);
    packet.questions.push(Question::new(
        Name::new(name).expect("a test name"),
        kind,
        QCLASS::CLASS(simple_dns::CLASS::IN),
        false,
    ));
    packet.build_bytes_vec().expect("the query encodes")
}

/// The TYPE code the answers to a question of `keyword` carry (RFC 1035 §3.2.2 numbers `A`, RFC
/// 3596 §2.1 `AAAA`).
///
/// How a QUESTION spells that type is the crate's shared reading
/// ([`crate::served_record_ttl::asked_type`]), reused rather than spelled again here.
fn type_code(keyword: &str) -> u16 {
    match keyword {
        "A" => 1,
        "AAAA" => 28,
        other => panic!("the suite asks no questions of type {other:?}"),
    }
}

/// What one exchange came to: the response code, whether the server claimed authority, each
/// answer record as `(owner name, type code, TTL, value)`, and the owner and type of each record
/// of the AUTHORITY section.
#[derive(Debug)]
struct Answered {
    code: RCODE,
    authoritative: bool,
    records: Vec<(String, u16, u32, String)>,
    authority: Vec<(String, u16)>,
}

/// One answer record's data in the presentation form a record set holds it in, read back off the
/// message: the inverse of what the server wrote, so what is asserted is the bytes it answered
/// with rather than the value it was given.
fn rendered(rdata: &RData<'_>) -> String {
    match rdata {
        RData::A(address) => Ipv4Addr::from(address.address).to_string(),
        RData::AAAA(address) => Ipv6Addr::from(address.address).to_string(),
        RData::CNAME(name) => name.0.to_string(),
        other => format!("{other:?}"),
    }
}

/// Read one message's answers, whichever transport carried it.
fn read_message(case: &str, reply: &[u8]) -> Answered {
    let parsed = Packet::parse(reply)
        .unwrap_or_else(|error| panic!("case {case:?}: the reply must parse: {error}"));
    Answered {
        code: parsed.rcode(),
        authoritative: parsed.has_flags(PacketFlag::AUTHORITATIVE_ANSWER),
        records: parsed
            .answers
            .iter()
            .map(|record| {
                (
                    record.name.to_string().trim_end_matches('.').to_string(),
                    u16::from(record.rdata.type_code()),
                    record.ttl,
                    rendered(&record.rdata),
                )
            })
            .collect(),
        authority: parsed
            .name_servers
            .iter()
            .map(|record| {
                (
                    record.name.to_string().trim_end_matches('.').to_string(),
                    u16::from(record.rdata.type_code()),
                )
            })
            .collect(),
    }
}

/// The address the name server published under `host` answers DNS at, as a client following the
/// zone's delegation resolves it.
fn server_address(plane: &AuthoritativeDnsPlane, host: &str) -> IpAddr {
    let addresses = plane.name_server_addresses(host);
    assert!(
        !addresses.is_empty(),
        "the published name server {host:?} must resolve to an address, got {addresses:?}"
    );
    let address = addresses[0];
    assert!(
        plane.answers_at(address, DNS_PORT),
        "{host:?} must answer DNS at {address} on port {DNS_PORT}"
    );
    address
}

/// Ask `questions`, one after another, on ONE connection to the name server at `address`, framed
/// as RFC 1035 §4.2.2 frames them, and answer what came back for each.
///
/// The server end is carried by the register the owning service recorded its authoritative DNS in,
/// which is what a component carrying a client's connection hands the stream to; the client end is
/// this test, writing and reading the two-byte prefixed messages itself.
async fn asked_on_one_connection(
    plane: &AuthoritativeDnsPlane,
    case: &str,
    address: IpAddr,
    questions: &[Vec<u8>],
) -> Vec<Answered> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let (mut client, mut server) = tokio::io::duplex(MESSAGE_CEILING);
    let carried = {
        let plane = plane.clone();
        tokio::spawn(async move {
            plane
                .carry_connection(address, DNS_PORT, &Querier::nowhere(), &mut server)
                .await;
        })
    };

    let mut answered = Vec::new();
    for (index, question) in questions.iter().enumerate() {
        let case = format!("{case}, message {index} of the connection");
        let length = u16::try_from(question.len()).expect("a query shorter than its own framing");
        client
            .write_all(&length.to_be_bytes())
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the prefix must be sent: {error}"));
        client
            .write_all(question)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query must be sent: {error}"));
        client
            .flush()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query must be flushed: {error}"));

        let mut prefix = [0_u8; 2];
        client
            .read_exact(&mut prefix)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: the server must answer on the connection it was asked on: \
                     {error}"
                )
            });
        let stated = usize::from(u16::from_be_bytes(prefix));
        let mut message = vec![0_u8; stated];
        client
            .read_exact(&mut message)
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the answer must be as long as its prefix states: {error}")
            });
        assert_eq!(
            message.len(),
            stated,
            "case {case:?}: the two-byte prefix must give the message length, got {message:?}"
        );
        answered.push(read_message(&case, &message));
    }

    // The client closes the connection, which is the end of file the carrier reports.
    drop(client);
    carried
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the carrier must finish: {error}"));
    answered
}

/// Assert one row's answer, however it was carried.
fn assert_row(case: &str, row: &Row, answered_type: u16, answered: &Answered) {
    assert_eq!(
        answered.code,
        RCODE::NoError,
        "case {case:?}: expected NOERROR, got {answered:?}"
    );
    assert!(
        answered.authoritative,
        "case {case:?}: the zone's own name server answers with authority, got {answered:?}"
    );
    assert!(
        !answered.records.is_empty(),
        "case {case:?}: an alias to a resource of this emulator is answered with records of the \
         type asked about, never with an empty answer section, got {answered:?}"
    );
    for (name, record_type, ttl, value) in &answered.records {
        assert!(
            name.eq_ignore_ascii_case(row.name),
            "case {case:?}: expected the record under the aliased name {}, got {answered:?}",
            row.name
        );
        assert_eq!(
            *record_type, answered_type,
            "case {case:?}: expected the type asked about ({answered_type}), never a CNAME to the \
             target, got {answered:?}"
        );
        assert_eq!(
            *ttl, ALIAS_ANSWER_TTL,
            "case {case:?}: expected the alias answer's TTL ({ALIAS_ANSWER_TTL}), got {answered:?}"
        );
        assert_eq!(
            value, row.answer,
            "case {case:?}: expected the address the target answers at ({}), got {answered:?}",
            row.answer
        );
    }
}

/// The whole rule: every published name server answers each row over a connection with the
/// resource's own address under the aliased name, and answers the same question in a datagram the
/// same way.
#[tokio::test]
async fn an_alias_to_a_served_resource_is_answered_on_a_connection_as_in_a_datagram() {
    let (router, engine) = served();
    let published = service_common::published_data_planes::PublishedPlanes::of(&*engine)
        .expect("the engine vends the records");
    // The planes the rows alias: each recorded by the service that opened the listener, under the
    // `host:port` it published for that resource.
    for (authority, signing_name) in SERVED_PLANES {
        published.publish(authority, signing_name);
    }
    let (zone_id, hosts) = create_zone(&router).await;
    let plane = AuthoritativeDnsPlane::of(&*engine).expect("the engine vends the register");

    for row in ROWS {
        let reply = submit(
            &router,
            &zone_id,
            &change(
                "CREATE",
                &Rrset::new(row.name, row.rr_type).alias(CLOUDFRONT_ALIAS_ZONE, row.target),
            ),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "seeding {}: expected 200, got {} with body {}",
            row.case, reply.status, reply.body
        );
    }

    // Every row in every spelling, which is what one client asks on the ONE connection it opened.
    let asked: Vec<(&Row, &str)> = ROWS
        .iter()
        .flat_map(|row| SPELLINGS.iter().map(move |spelling| (row, *spelling)))
        .collect();

    // A client may follow any of the servers the zone was delegated to.
    for host in &hosts {
        let questions: Vec<Vec<u8>> = asked
            .iter()
            .map(|(row, spelling)| {
                query(&spelled(row.name, spelling), asked_type(row.rr_type))
            })
            .collect();
        let address = server_address(&plane, host);
        let carried = asked_on_one_connection(
            &plane,
            &format!("the alias rows asked of {host}"),
            address,
            &questions,
        )
        .await;
        assert_eq!(
            carried.len(),
            asked.len(),
            "asked of {host}: one connection answers one message per query, got {carried:?}"
        );
        for ((row, spelling), answered) in asked.iter().zip(&carried) {
            let kind = asked_type(row.rr_type);
            let answered_type = type_code(row.rr_type);
            let asked_name = spelled(row.name, spelling);
            let case = format!("{} {spelling}, over a connection to {host}", row.case);
            assert_row(&case, row, answered_type, answered);

            // The same question in a datagram: the transport decides the framing and nothing else.
            let datagram = plane
                .reply(
                    address,
                    DNS_PORT,
                    &query(&asked_name, kind),
                    &Querier::nowhere(),
                )
                .unwrap_or_else(|| panic!("case {case:?}: the server must answer the datagram"));
            let in_a_datagram = read_message(&case, &datagram);
            assert_row(
                &format!("{} {spelling}, in a datagram to {host}", row.case),
                row,
                answered_type,
                &in_a_datagram,
            );
            assert_eq!(
                in_a_datagram.records, answered.records,
                "case {case:?}: a connection and a datagram must be answered alike, got \
                 {answered:?} against {in_a_datagram:?}"
            );
        }
    }
}

/// The TYPE code of an `SOA` record, as RFC 1035 §3.2.2 numbers it — the record a negative answer
/// carries in its authority section (RFC 2308 §2.2).
const TYPE_SOA: u16 = 6;

/// A plane served on this machine's IPv6 loopback, which is no IPv4 address written in the IPv6
/// form and so has no IPv4 address to answer an `A` query with.
const IPV6_ONLY_PLANE: &str = "[::1]:34732";

/// One row of the negative half: a record set to seed and the query the zone must answer with
/// nothing of the asked-for type.
struct NoDataRow {
    case: &'static str,
    /// The name the record set stands at, inside [`ZONE`].
    name: &'static str,
    /// The type queried.
    rr_type: &'static str,
    /// The `AliasTarget.DNSName` the record set routes to, and `None` for a row seeded as a record
    /// set of its own instead.
    target: Option<&'static str>,
    /// The record set's own values, for a row that holds some: it is the type asked about that the
    /// zone holds nothing of at the name.
    values: &'static [&'static str],
    /// The type the row's record set is seeded as, where it differs from the type queried.
    seeded_type: &'static str,
}

/// The rows: the three ways this builder ends up with no record of the asked-for type to put in
/// the answer section — a value that is no record data of that type, a value in the other address
/// family, and a name the zone holds only another type at. The rule is that all of them are the
/// SAME answer.
const NO_DATA_ROWS: &[NoDataRow] = &[
    NoDataRow {
        case: "an A query for an alias whose target names a host rather than an address",
        name: "to-a-host.cdn-connection.example.com",
        rr_type: "A",
        target: Some("d111abcdef8.cloudfront.net"),
        values: &[],
        seeded_type: "A",
    },
    NoDataRow {
        case: "an AAAA query for such an alias",
        name: "six-to-a-host.cdn-connection.example.com",
        rr_type: "AAAA",
        target: Some("d111abcdef8.cloudfront.net"),
        values: &[],
        seeded_type: "AAAA",
    },
    NoDataRow {
        case: "an A query for an alias to a plane served only at an IPv6 address",
        name: "six.cdn-connection.example.com",
        rr_type: "A",
        target: Some(IPV6_ONLY_PLANE),
        values: &[],
        seeded_type: "A",
    },
    NoDataRow {
        case: "an A query for a name the zone holds another type at",
        name: "text.cdn-connection.example.com",
        rr_type: "A",
        target: None,
        values: &["\"a record set of another type\""],
        seeded_type: "TXT",
    },
];

/// RULE, the other half: an answer that carries NO record of the asked-for type is the zone's own
/// NEGATIVE answer however it came to be — `NOERROR`, authoritative, an empty answer section and
/// the zone's own `SOA` in the authority section, which is what a resolver reads the
/// negative-caching TTL off (RFC 2308 §2.2). An empty answer section with no authority behind it
/// states nothing a resolver can act on.
#[tokio::test]
async fn an_answer_with_no_record_of_the_type_asked_about_states_the_zones_own_authority() {
    let (router, engine) = served();
    let published = service_common::published_data_planes::PublishedPlanes::of(&*engine)
        .expect("the engine vends the records");
    published.publish(IPV6_ONLY_PLANE, "cloudfront");
    let (zone_id, hosts) = create_zone(&router).await;
    let plane = AuthoritativeDnsPlane::of(&*engine).expect("the engine vends the register");

    for row in NO_DATA_ROWS {
        let record = Rrset::new(row.name, row.seeded_type);
        let record = match row.target {
            Some(target) => record.alias(CLOUDFRONT_ALIAS_ZONE, target),
            None => record.ttl(i64::from(ALIAS_ANSWER_TTL)).values(row.values),
        };
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        assert_eq!(
            reply.status, 200,
            "seeding {}: expected 200, got {} with body {}",
            row.case, reply.status, reply.body
        );
    }

    for host in &hosts {
        let questions: Vec<Vec<u8>> = NO_DATA_ROWS
            .iter()
            .map(|row| query(row.name, asked_type(row.rr_type)))
            .collect();
        let address = server_address(&plane, host);
        let carried = asked_on_one_connection(
            &plane,
            &format!("the rows carrying no record of the type asked about, of {host}"),
            address,
            &questions,
        )
        .await;
        for (row, answered) in NO_DATA_ROWS.iter().zip(&carried) {
            let case = format!("{}, asked of {host}", row.case);
            assert_eq!(
                answered.code,
                RCODE::NoError,
                "case {case:?}: the name exists and the type does not, so the answer is NOERROR, \
                 got {answered:?}"
            );
            assert!(
                answered.authoritative,
                "case {case:?}: the zone's own name server answers with authority, got \
                 {answered:?}"
            );
            assert!(
                answered.records.is_empty(),
                "case {case:?}: nothing of the type asked about travels, got {answered:?}"
            );
            assert_eq!(
                answered.authority,
                vec![(ZONE.to_string(), TYPE_SOA)],
                "case {case:?}: expected the zone's own SOA in the authority section, got \
                 {answered:?}"
            );
        }
    }
}
