// SPDX-License-Identifier: CC0-1.0

//! How a profile write resolves the imported certificates its `CertificateIds`
//! REFERENCE.
//!
//! RULE under test: a `CertificateIds` entry names a certificate `ImportCertificate`
//! minted, so a profile write resolves every entry it carries against this service's
//! imported-certificate store before it stores anything — an entry the store holds no
//! certificate for is refused with the modelled `ResourceNotFoundException` naming that
//! id, and the write lands nothing (an update leaves the profile's attachments exactly
//! as they were; a create mints no profile). A write whose every entry resolves is
//! accepted, and the profile's read then reports that whole set.
//!
//! The rows differ along what the rule generalises over: the operation that carries the
//! reference (`CreateProfile` and `UpdateProfile`), WHERE the unresolvable entry sits in
//! the list (alone, after a resolvable one, before one, among several), HOW MANY entries
//! the list carries, the id VALUES across the modelled `CertificateId` space, and WHY
//! the reference does not resolve (never imported, or imported and then deleted) — which
//! is what makes this resolution against STATE rather than against the id's form.
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`], so what
//! is asserted is what an SDK sees.

use serde_json::{json, Value};

use crate::harness::{
    is_modelled_certificate_id, member_of, Answer, Emulator, PROFILE_TYPES,
};

/// The HTTP status this service answers a reference it cannot resolve with — the same
/// one every other not-found refusal of this service carries (see `not_found_errors.rs`).
const NOT_FOUND_STATUS: u16 = 400;

/// `ResourceType` as a certificate not-found reports it.
const CERTIFICATE_RESOURCE_TYPE: &str = "Certificate";

/// Identifiers satisfying `CertificateId` (`len 22..22`, pattern `^cert-([0-9a-f]{17})$`,
/// from `smithy_query(query="shape",shape="CertificateIds")`) that no import ever
/// minted: the low end of the id space, a mid value and the high end.
const NEVER_IMPORTED: [&str; 3] = [
    "cert-00000000000000000",
    "cert-0000000000000dead",
    "cert-fffffffffffffffff",
];

/// Import one real certificate for `usage` and hand back the `CertificateId` the service
/// minted for it, so the ids under test are ones this service resolves to a record of
/// material it actually read.
async fn imported_certificate(emulator: &Emulator, usage: &str) -> String {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        rcgen::CertificateParams::new(vec!["as2.example.com".to_string()]).expect("parameters");
    params.not_before = rcgen::date_time_ymd(2020, 1, 1);
    params.not_after = rcgen::date_time_ymd(2100, 1, 1);
    let certificate = params
        .self_signed(&key)
        .expect("a self-signed certificate")
        .pem();
    let answer = emulator
        .call(
            "ImportCertificate",
            json!({"Usage": usage, "Certificate": certificate}),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "ImportCertificate for {usage}: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    let certificate_id = answer
        .get("CertificateId")
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "ImportCertificate for {usage} returned no CertificateId: {}",
                answer.body
            )
        })
        .to_string();
    assert!(
        is_modelled_certificate_id(&certificate_id),
        "ImportCertificate for {usage}: expected a modelled CertificateId, got {certificate_id:?}"
    );
    certificate_id
}

/// `DescribeProfile`'s `Profile.CertificateIds` for `profile_id`, as the list of ids it
/// reports.
async fn attachments_of(emulator: &Emulator, case: &str, profile_id: &str) -> Vec<String> {
    let answer = emulator
        .call("DescribeProfile", json!({"ProfileId": profile_id}))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected DescribeProfile 200, got {} with body {}",
        answer.status, answer.body
    );
    member_of(answer.get("Profile"), "CertificateIds")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected CertificateIds to be a list, got {}",
                answer.body
            )
        })
        .iter()
        .map(|id| {
            id.as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a string CertificateId, got {id:?}")
                })
                .to_string()
        })
        .collect()
}

/// Assert `answer` is the refusal for the certificate reference `certificate_id` that
/// the store cannot resolve: the modelled not-found, naming that id in the message and
/// carrying it under the certificate resource kind.
fn assert_unresolved_certificate(case: &str, answer: &Answer, certificate_id: &str) {
    assert_eq!(
        answer.status, NOT_FOUND_STATUS,
        "case {case:?}: expected HTTP {NOT_FOUND_STATUS}, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {}",
        answer.body
    );
    let message = member_of(&answer.body, "Message")
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        message,
        format!("Unknown certificate {certificate_id}"),
        "case {case:?}: unexpected Message {message:?}"
    );
    let resource = member_of(&answer.body, "Resource")
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        resource, certificate_id,
        "case {case:?}: expected the unresolvable id in Resource, got {resource:?}"
    );
    let resource_type = member_of(&answer.body, "ResourceType")
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        resource_type, CERTIFICATE_RESOURCE_TYPE,
        "case {case:?}: expected ResourceType {CERTIFICATE_RESOURCE_TYPE:?}, got \
         {resource_type:?}"
    );
}

/// One row: what it varies, the `CertificateIds` list the write carries (with `{0}` and
/// `{1}` standing for the two imported ids, so a row names real references without
/// knowing which ids the service minted), and the entry the refusal must report.
struct Row {
    case: &'static str,
    /// Each entry is either `Imported(index)` or `Ghost(index)`.
    carried: Vec<Ref>,
    /// Which carried entry the refusal names — an index into [`NEVER_IMPORTED`].
    reported_ghost: usize,
}

/// One `CertificateIds` entry a row carries.
#[derive(Debug, Clone, Copy)]
enum Ref {
    /// The imported certificate at this index of the suite's imported pair.
    Imported(usize),
    /// The never-imported id at this index of [`NEVER_IMPORTED`].
    Ghost(usize),
}

impl Ref {
    /// The id this entry is sent as.
    fn id(self, imported: &[String]) -> String {
        match self {
            Ref::Imported(index) => imported[index].clone(),
            Ref::Ghost(index) => NEVER_IMPORTED[index].to_string(),
        }
    }
}

/// The table: the rows differ in where the unresolvable entry sits, how many entries the
/// list carries, and which id in the modelled space it is.
fn rows() -> Vec<Row> {
    use Ref::{Ghost, Imported};
    vec![
        Row {
            case: "an unimported id alone",
            carried: vec![Ghost(0)],
            reported_ghost: 0,
        },
        Row {
            case: "an unimported id after an imported one",
            carried: vec![Imported(0), Ghost(1)],
            reported_ghost: 1,
        },
        Row {
            case: "an unimported id before an imported one",
            carried: vec![Ghost(2), Imported(0)],
            reported_ghost: 2,
        },
        Row {
            case: "an unimported id between two imported ones",
            carried: vec![Imported(0), Ghost(1), Imported(1)],
            reported_ghost: 1,
        },
        Row {
            case: "two unimported ids: the first is reported",
            carried: vec![Imported(1), Ghost(2), Ghost(0)],
            reported_ghost: 2,
        },
    ]
}

/// RULE (update): an `UpdateProfile` naming a certificate id the store cannot resolve is
/// refused, and the profile keeps exactly the attachments it already had; the same write
/// naming only imported ids is accepted and the read then reports that set.
#[tokio::test]
async fn an_update_naming_an_unimported_certificate_is_refused_and_attaches_nothing() {
    let emulator = Emulator::new();
    let imported = vec![
        imported_certificate(&emulator, "SIGNING").await,
        imported_certificate(&emulator, "ENCRYPTION").await,
    ];

    for (index, row) in rows().into_iter().enumerate() {
        // Alternate the profile type across the rows: the resolution rule is the same
        // for a local and a partner profile.
        let profile_type = PROFILE_TYPES[index % PROFILE_TYPES.len()];
        let profile_id = emulator
            .create_profile(json!({
                "As2Id": format!("reference-party-{index}"),
                "ProfileType": profile_type,
                "CertificateIds": [imported[0].clone()],
            }))
            .await;

        let carried: Vec<String> = row.carried.iter().map(|r| r.id(&imported)).collect();
        let answer = emulator
            .call(
                "UpdateProfile",
                json!({"ProfileId": &profile_id, "CertificateIds": &carried}),
            )
            .await;
        assert_unresolved_certificate(
            row.case,
            &answer,
            NEVER_IMPORTED[row.reported_ghost],
        );

        // The refused write changed nothing: the profile still reports the attachment
        // its create established.
        let reported = attachments_of(&emulator, row.case, &profile_id).await;
        assert_eq!(
            reported,
            vec![imported[0].clone()],
            "case {:?}: expected the stored attachments untouched, got {reported:?}",
            row.case
        );

        // The same write with every reference resolvable is accepted, and the read then
        // reports the whole set it named.
        let resolvable: Vec<String> = row
            .carried
            .iter()
            .map(|entry| match entry {
                Ref::Imported(index) => imported[*index].clone(),
                Ref::Ghost(_) => imported[1].clone(),
            })
            .collect();
        let answer = emulator
            .call(
                "UpdateProfile",
                json!({"ProfileId": &profile_id, "CertificateIds": &resolvable}),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected the resolvable write to be accepted, got {} with body {}",
            row.case, answer.status, answer.body
        );
        let reported = attachments_of(&emulator, row.case, &profile_id).await;
        assert_eq!(
            reported, resolvable,
            "case {:?}: expected CertificateIds {resolvable:?}, got {reported:?}",
            row.case
        );
    }
}

/// RULE (create): a `CreateProfile` naming a certificate id the store cannot resolve is
/// refused the same way, and no profile is minted for it.
#[tokio::test]
async fn a_create_naming_an_unimported_certificate_mints_no_profile() {
    let emulator = Emulator::new();
    let imported = vec![
        imported_certificate(&emulator, "SIGNING").await,
        imported_certificate(&emulator, "TLS").await,
    ];

    // One profile exists throughout, so the refusals below are about the references the
    // request names and not about an empty store.
    let existing = emulator
        .create_profile(json!({
            "As2Id": "reference-party-existing",
            "ProfileType": PROFILE_TYPES[0],
            "CertificateIds": [imported[1].clone()],
        }))
        .await;

    for row in rows() {
        let carried: Vec<String> = row.carried.iter().map(|r| r.id(&imported)).collect();
        let answer = emulator
            .call(
                "CreateProfile",
                json!({
                    "As2Id": "reference-party-refused",
                    "ProfileType": PROFILE_TYPES[1],
                    "CertificateIds": &carried,
                }),
            )
            .await;
        assert_unresolved_certificate(
            row.case,
            &answer,
            NEVER_IMPORTED[row.reported_ghost],
        );

        // Nothing was minted: the store still holds the one profile that existed.
        let listed = emulator.call("ListProfiles", json!({})).await;
        let ids: Vec<String> = listed
            .get("Profiles")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|profile| {
                member_of(profile, "ProfileId")
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            ids,
            vec![existing.clone()],
            "case {:?}: expected the refused create to mint no profile, got {ids:?}",
            row.case
        );
    }

    // The same create with every reference resolvable is accepted, and the profile's
    // read reports the set it named.
    let carried = vec![imported[0].clone(), imported[1].clone()];
    let created = emulator
        .create_profile(json!({
            "As2Id": "reference-party-accepted",
            "ProfileType": PROFILE_TYPES[1],
            "CertificateIds": &carried,
        }))
        .await;
    let reported = attachments_of(&emulator, "a resolvable create", &created).await;
    assert_eq!(
        reported, carried,
        "case \"a resolvable create\": expected CertificateIds {carried:?}, got {reported:?}"
    );
}

/// RULE (resolution is against STATE): a certificate that WAS imported resolves, and
/// stops resolving once `DeleteCertificate` has removed it — on both profile writes.
#[tokio::test]
async fn a_deleted_certificate_stops_resolving_for_profile_writes() {
    let emulator = Emulator::new();
    let kept = imported_certificate(&emulator, "SIGNING").await;
    let doomed = imported_certificate(&emulator, "ENCRYPTION").await;

    // While both are imported, both resolve: the create and the update are accepted.
    let profile_id = emulator
        .create_profile(json!({
            "As2Id": "reference-party-lifecycle",
            "ProfileType": PROFILE_TYPES[1],
            "CertificateIds": [kept.clone(), doomed.clone()],
        }))
        .await;
    let reported = attachments_of(&emulator, "both imported", &profile_id).await;
    assert_eq!(
        reported,
        vec![kept.clone(), doomed.clone()],
        "case \"both imported\": expected both ids attached, got {reported:?}"
    );

    let deleted = emulator
        .call("DeleteCertificate", json!({"CertificateId": &doomed}))
        .await;
    assert_eq!(
        deleted.status, 200,
        "expected DeleteCertificate 200, got {} with body {}",
        deleted.status, deleted.body
    );

    // The id is still well formed and the profile still holds it, but it no longer
    // names a certificate the store holds — so a write that names it is refused.
    let answer = emulator
        .call(
            "UpdateProfile",
            json!({"ProfileId": &profile_id, "CertificateIds": [kept.clone(), doomed.clone()]}),
        )
        .await;
    assert_unresolved_certificate("an update naming a deleted certificate", &answer, &doomed);

    let answer = emulator
        .call(
            "CreateProfile",
            json!({
                "As2Id": "reference-party-after-delete",
                "ProfileType": PROFILE_TYPES[0],
                "CertificateIds": [doomed.clone()],
            }),
        )
        .await;
    assert_unresolved_certificate("a create naming a deleted certificate", &answer, &doomed);

    // The surviving certificate still resolves, so a write naming it alone lands.
    let answer = emulator
        .call(
            "UpdateProfile",
            json!({"ProfileId": &profile_id, "CertificateIds": [kept.clone()]}),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "expected the write naming the surviving certificate to be accepted, got {} with body {}",
        answer.status, answer.body
    );
    let reported = attachments_of(&emulator, "after the delete", &profile_id).await;
    let expected = vec![kept.clone()];
    assert_eq!(
        reported, expected,
        "case \"after the delete\": expected {expected:?}, got {reported:?}"
    );
}

/// RULE (a write that names no reference): `CertificateIds` is optional, so a write that
/// leaves the member out or sends an EMPTY list references nothing and resolves nothing —
/// it is accepted whatever the store holds.
#[tokio::test]
async fn a_write_naming_no_certificate_resolves_nothing() {
    let emulator = Emulator::new();

    // (what the row varies, the `CertificateIds` member the write carries)
    let rows: [(&str, Option<Value>); 2] = [
        ("no CertificateIds member at all", None),
        ("an empty CertificateIds list", Some(json!([]))),
    ];

    for (case, carried) in rows {
        let mut create = json!({"As2Id": "no-reference-party", "ProfileType": PROFILE_TYPES[0]});
        if let Some(carried) = &carried {
            create
                .as_object_mut()
                .expect("the request body is an object")
                .insert("CertificateIds".to_string(), carried.clone());
        }
        let answer = emulator.call("CreateProfile", create).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected CreateProfile 200, got {} with body {}",
            answer.status, answer.body
        );
        let profile_id = answer.get("ProfileId").as_str().unwrap_or_default().to_string();

        let mut update = json!({"ProfileId": &profile_id});
        if let Some(carried) = &carried {
            update
                .as_object_mut()
                .expect("the request body is an object")
                .insert("CertificateIds".to_string(), carried.clone());
        }
        let answer = emulator.call("UpdateProfile", update).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected UpdateProfile 200, got {} with body {}",
            answer.status, answer.body
        );
        let reported = attachments_of(&emulator, case, &profile_id).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected no attachments, got {reported:?}"
        );
    }
}

/// RULE (the addressed resource first): an `UpdateProfile` whose `ProfileId` the store
/// does not hold is refused for that profile, whatever its `CertificateIds` carry — the
/// write resolves the resource it addresses before the references it would attach.
#[tokio::test]
async fn an_absent_profile_is_reported_before_its_certificate_references() {
    let emulator = Emulator::new();

    // A well-formed `ProfileId` (`^p-([0-9a-f]{17})$`) no create minted.
    const ABSENT_PROFILE: &str = "p-0000000000000dead";

    let answer = emulator
        .call(
            "UpdateProfile",
            json!({"ProfileId": ABSENT_PROFILE, "CertificateIds": [NEVER_IMPORTED[0]]}),
        )
        .await;
    let case = "an absent profile named beside an unimported certificate";
    assert_eq!(
        answer.error_code(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {}",
        answer.body
    );
    let resource = member_of(&answer.body, "Resource")
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        resource, ABSENT_PROFILE,
        "case {case:?}: expected the addressed profile in Resource, got {resource:?}"
    );
    let resource_type = member_of(&answer.body, "ResourceType")
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        resource_type, "Profile",
        "case {case:?}: expected ResourceType \"Profile\", got {resource_type:?}"
    );
}
