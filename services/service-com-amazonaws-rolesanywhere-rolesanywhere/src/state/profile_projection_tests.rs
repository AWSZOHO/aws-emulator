// SPDX-License-Identifier: CC0-1.0

//! Unit tests for the ONE projection every profile response is built from.
//!
//! `ListProfiles` answers with `profiles`, a list whose element shape IS `ProfileDetail` —
//! the shape `GetProfile`, `CreateProfile`, `UpdateProfile`, the enablement pair and the
//! attribute-mapping pair answer with
//! (`smithy_query(query="operation", operation="ListProfiles,GetProfile")`,
//! `model_path="services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json"`).
//! A listed element is therefore not a reduced summary, and the listing builds each one by
//! mapping [`ProfileRecord::to_detail`] over the page it serves. These tests pin the rule at
//! that shared projection: whatever a write submitted, a projected profile reports the
//! trusted identity propagation settings the record holds, on every page of a paged walk.
//!
//! The suite `tests/all/list_profiles_element_projection.rs` pins the same rule end to end
//! over HTTP; this one pins it at the single function both the listing and the scalar reads
//! go through.

use super::*;

/// Every value `TipStatus` accepts
/// (`smithy_query(query="shape", shape="TipStatus")`).
const TIP_STATUSES: &[&str] = &["ENABLED", "DISABLED"];

/// The `status` a profile holds when nothing submitted any settings: the value whose
/// sessions "don't include these keys"
/// (`smithy_query(query="shape", shape="TipStatus")`), written out here rather than read off
/// the crate's own constant, so a changed default fails these cases instead of travelling
/// into them.
const STATUS_WHEN_NONE_SUBMITTED: &str = "DISABLED";

/// The `subjectSource` a profile holds when the write that last touched its settings named
/// none: "`x509Subject/CN` (default)"
/// (`smithy_query(query="shape", shape="TipConfiguration")`, member `subjectSource`), written
/// out for the same reason as [`STATUS_WHEN_NONE_SUBMITTED`].
const SUBJECT_SOURCE_WHEN_NONE_SUBMITTED: &str = "x509Subject/CN";

/// Every value `TipSubjectSource` accepts, plus the case a write names none
/// (`smithy_query(query="shape", shape="TipSubjectSource")`).
const TIP_SUBJECT_SOURCES: &[Option<&str>] = &[None, Some("x509Subject/CN"), Some("x509SAN/URI")];

/// Every value `TipSubjectType` accepts, plus the case a write names none
/// (`smithy_query(query="shape", shape="TipSubjectType")`).
const TIP_SUBJECT_TYPES: &[Option<&str>] = &[None, Some("user"), Some("workload")];

/// One row per set of trusted identity propagation settings a write can carry: the write
/// that names no settings at all, then every combination the model admits — each
/// `TipStatus` value, with and without each `TipSubjectSource` value, with and without
/// each `TipSubjectType` value.
fn tip_rows() -> Vec<(String, Option<TipConfiguration>)> {
    let mut rows: Vec<(String, Option<TipConfiguration>)> =
        vec![("no settings submitted".to_string(), None)];
    for status in TIP_STATUSES {
        for subject_source in TIP_SUBJECT_SOURCES {
            for subject_type in TIP_SUBJECT_TYPES {
                rows.push((
                    format!(
                        "status={status} subjectSource={subject_source:?} \
                         subjectType={subject_type:?}"
                    ),
                    Some(TipConfiguration {
                        status: (*status).to_string(),
                        subject_source: subject_source.map(str::to_string),
                        subject_type: subject_type.map(str::to_string),
                    }),
                ));
            }
        }
    }
    rows
}

/// The settings a projected profile must report once `submitted` was written to it: the
/// submitted fields as submitted, `status` off when nothing submitted any, `subjectSource`
/// at its documented default when the write named none, and `subjectType` set only when the
/// write named one.
fn expected(submitted: Option<&TipConfiguration>) -> (String, Option<String>, Option<String>) {
    match submitted {
        None => (
            STATUS_WHEN_NONE_SUBMITTED.to_string(),
            Some(SUBJECT_SOURCE_WHEN_NONE_SUBMITTED.to_string()),
            None,
        ),
        Some(submitted) => (
            submitted.status.clone(),
            Some(
                submitted
                    .subject_source
                    .clone()
                    .unwrap_or_else(|| SUBJECT_SOURCE_WHEN_NONE_SUBMITTED.to_string()),
            ),
            submitted.subject_type.clone(),
        ),
    }
}

/// One stored profile holding `submitted`'s settings, built the way a create builds one.
fn stored_profile(id: &str, name: &str, submitted: Option<TipConfiguration>) -> ProfileRecord {
    let now = SystemTime::UNIX_EPOCH;
    ProfileRecord {
        profile_arn: profile_arn(DEFAULT_REGION, id),
        profile_id: id.to_string(),
        name: name.to_string(),
        role_arns: vec![format!(
            "arn:aws:iam::{}:role/Example",
            ::engine::emulator_account_id()
        )],
        managed_policy_arns: None,
        session_policy: None,
        duration_seconds: DEFAULT_PROFILE_DURATION_SECONDS,
        enabled: false,
        require_instance_properties: None,
        accept_role_session_name: false,
        created_by: String::new(),
        created_at: now,
        updated_at: now,
        attribute_mappings: default_attribute_mappings(),
        alias_name: None,
        tip_configuration: tip_configuration_write(submitted),
        tags: Vec::new(),
    }
}

/// RULE: a profile ALWAYS holds trusted identity propagation settings, and the projection
/// every profile response is built from reports them whole — the submitted fields as
/// submitted, each omitted field at its own documented default.
#[test]
fn the_projection_reports_the_settings_of_every_modelled_write() {
    for (index, (case, submitted)) in tip_rows().into_iter().enumerate() {
        let record = stored_profile(
            &format!("row-{index}"),
            &format!("tip row {index}"),
            submitted.clone(),
        );
        let detail = record.to_detail();
        let reported = detail.tip_configuration.as_ref().unwrap_or_else(|| {
            panic!("case {case:?}: the projection must carry tipConfiguration, got {detail:?}")
        });
        let (status, subject_source, subject_type) = expected(submitted.as_ref());
        assert_eq!(
            reported.status, status,
            "case {case:?}: expected status {status:?}, got {:?}",
            reported.status
        );
        assert_eq!(
            reported.subject_source, subject_source,
            "case {case:?}: expected subjectSource {subject_source:?}, got {:?}",
            reported.subject_source
        );
        assert_eq!(
            reported.subject_type, subject_type,
            "case {case:?}: expected subjectType {subject_type:?}, got {:?}",
            reported.subject_type
        );
    }
}

/// RULE: the listing projects each element through that same projection, so every element
/// of every page reports the settings its own write left on the record — whichever page
/// size the walk uses, and however many profiles the store holds.
#[test]
fn every_paged_element_reports_the_settings_its_own_write_left() {
    let rows = tip_rows();
    let mut store: BTreeMap<String, ProfileRecord> = BTreeMap::new();
    for (index, (_, submitted)) in rows.iter().enumerate() {
        // The key is the stored id, zero-padded so the map's key order does not depend on
        // how many rows there are.
        let id = format!("row-{index:04}");
        store.insert(
            id.clone(),
            stored_profile(&id, &format!("tip row {index}"), submitted.clone()),
        );
    }

    // The page sizes span one element per page, a size that leaves a partial last page,
    // exactly the store's size, and more than the store holds.
    for page_size in [1usize, 7, rows.len(), rows.len() + 3] {
        let case = format!("pageSize={page_size}");
        let mut cursor: Option<String> = None;
        let mut projected: Vec<ProfileDetail> = Vec::new();
        // A generous bound on the walk: it only has to outlast the rows above, and it turns
        // a paging bug into a failure instead of a hang.
        let mut pages = 0usize;
        loop {
            pages += 1;
            assert!(
                pages <= rows.len() + 2,
                "case {case:?}: the walk never ran out of pages, got {} element(s)",
                projected.len()
            );
            let (entries, next_token) = page(&store, cursor.as_deref(), page_size);
            projected.extend(entries.into_iter().map(ProfileRecord::to_detail));
            match next_token {
                Some(token) => {
                    cursor = Some(decode_next_token(&token).unwrap_or_else(|| {
                        panic!("case {case:?}: the walk's own token must decode, got {token:?}")
                    }));
                }
                None => break,
            }
        }

        assert_eq!(
            projected.len(),
            rows.len(),
            "case {case:?}: expected every stored profile to be reported, got {} element(s)",
            projected.len()
        );
        for (index, ((row, submitted), detail)) in rows.iter().zip(projected.iter()).enumerate() {
            // The element this row's settings are judged against is the element FOR this row:
            // a page that reordered or repeated an entry fails here rather than having one
            // row's settings asserted against another's record.
            assert_eq!(
                detail.profile_id.as_deref(),
                Some(format!("row-{index:04}").as_str()),
                "case {case:?}/{row:?}: expected the element of the profile stored at this \
                 position, got {:?}",
                detail.profile_id
            );
            let reported = detail.tip_configuration.as_ref().unwrap_or_else(|| {
                panic!(
                    "case {case:?}/{row:?}: every listed element must carry tipConfiguration, \
                     got {detail:?}"
                )
            });
            let (status, subject_source, subject_type) = expected(submitted.as_ref());
            assert_eq!(
                reported.status, status,
                "case {case:?}/{row:?}: expected status {status:?}, got {:?}",
                reported.status
            );
            assert_eq!(
                reported.subject_source, subject_source,
                "case {case:?}/{row:?}: expected subjectSource {subject_source:?}, got {:?}",
                reported.subject_source
            );
            assert_eq!(
                reported.subject_type, subject_type,
                "case {case:?}/{row:?}: expected subjectType {subject_type:?}, got {:?}",
                reported.subject_type
            );
        }
    }
}
