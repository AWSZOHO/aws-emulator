// SPDX-License-Identifier: CC0-1.0

//! The provisioning arms of the AWS Backup LEGAL HOLD a template declares
//! (`AWS::Backup::LegalHold`): the hold that "prevents the deletion of recovery points" it
//! selects, created in AWS Backup itself by that service's own `CreateLegalHold`, read back by
//! its own `GetLegalHold`, and RELEASED by its own `CancelLegalHold` when the stack that
//! declared it is deleted.
//!
//! So a hold a stack created is the same hold a client's own `CreateLegalHold` would have made,
//! and that service's own read reports it for the handle the stack published.
//!
//! ## What addresses one hold
//!
//! AWS Backup MINTS the hold's identity: `CreateLegalHold` takes no identifier for it and
//! answers the `LegalHoldId` it assigned with the `LegalHoldArn` built around it. The ARN is the
//! type's primary identifier — the value its `Ref` returns — so the ARN that service answered
//! becomes the resource's physical id, and the id every later call about the hold is addressed by
//! (`GET`/`DELETE /legal-holds/{LegalHoldId}`) is the one inside it ([`hold_id`]). No naming rule
//! computes anything for a type that declares no name at all.
//!
//! ## What travels onto the call
//!
//! A declared property IS the member of the same name on `CreateLegalHold`, the nested
//! `RecoveryPointSelection` included, which that model spells exactly as the type spells the
//! property. The tags CloudFormation gives the hold travel beside the declaration's own as the
//! `Tags` MAP that create takes, and later changes to them are that service's own
//! `TagResource`/`UntagResource` by the ARN it minted ([`retag_backup_legal_hold`]). A declared
//! property no arm maps onto the request is REFUSED rather than dropped, so a stack never
//! reports a hold configured with less than its declaration asked for.
//!
//! Everything about a hold but its tags is fixed when it is created — AWS Backup publishes no
//! update for one at all — so a declaration restating any of it replaces the hold
//! ([`super::super::template::replacement_properties`]).
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value. A `DateRange` bound in the future, a resource
//! identifier that is no ARN and a hold past the account's limit are all AWS Backup's own
//! refusals, which fail the resource and roll the stack back rather than publishing a handle for
//! a hold nothing holds. One check in one place, worded as the side that owns it words it.

use super::*;

/// `AWS::Backup::LegalHold`: the one type these arms provision.
pub(in crate::state) const BACKUP_LEGAL_HOLD: &str = "AWS::Backup::LegalHold";

/// The URI AWS Backup binds the hold's own operations to (`POST /legal-holds`,
/// `GET`/`DELETE /legal-holds/{LegalHoldId}`).
const LEGAL_HOLDS_URI: &str = "/legal-holds";

/// The properties the type publishes that a declaration states: the two REQUIRED texts, the
/// recovery points the hold is placed on, the days a released hold's record is kept for, and the
/// tag set.
const TITLE_PROPERTY: &str = "Title";
const DESCRIPTION_PROPERTY: &str = "Description";
const RECOVERY_POINT_SELECTION_PROPERTY: &str = "RecoveryPointSelection";
const RETAIN_RECORD_UNTIL_DAYS_PROPERTY: &str = "RetainRecordUntilDays";
const TAGS_PROPERTY: &str = "Tags";

/// The nested members of the selection's `DateRange`, which bounds the hold to the recovery
/// points created inside a window: "both values are required. Future DateTime values are not
/// permitted" (that structure's own documentation).
const DATE_RANGE_MEMBER: &str = "DateRange";
const DATE_RANGE_FROM_MEMBER: &str = "FromDate";
const DATE_RANGE_TO_MEMBER: &str = "ToDate";

/// The members AWS Backup answers a created hold's identity, its ARN and its state in, which are
/// also the three read-only properties the type publishes as `Fn::GetAtt` attributes.
const LEGAL_HOLD_ID_MEMBER: &str = "LegalHoldId";
const LEGAL_HOLD_ARN_MEMBER: &str = "LegalHoldArn";
const STATUS_MEMBER: &str = "Status";

/// The `Fn::GetAtt` attributes the type publishes, in the sorted order a resource's own
/// attribute map holds them in — the catalogue
/// [`crate::state::template::published_attribute_names`] reports for the type.
pub(in crate::state) const BACKUP_LEGAL_HOLD_ATTRIBUTES: &[&str] =
    &[LEGAL_HOLD_ARN_MEMBER, LEGAL_HOLD_ID_MEMBER, STATUS_MEMBER];

/// Every property of the type but its tag set: AWS Backup publishes no update of a legal hold,
/// so a declaration restating any of them asks for a DIFFERENT hold
/// ([`crate::state::template::replacement_properties`]).
pub(in crate::state) const BACKUP_LEGAL_HOLD_CREATE_ONLY_PROPERTIES: &[&str] = &[
    DESCRIPTION_PROPERTY,
    RECOVERY_POINT_SELECTION_PROPERTY,
    RETAIN_RECORD_UNTIL_DAYS_PROPERTY,
    TITLE_PROPERTY,
];

/// The properties these arms map at all: a property the type publishes that no arm maps is
/// REFUSED rather than dropped ([`refuse_unmapped_properties`]).
const MAPPED_PROPERTIES: &[&str] = &[
    DESCRIPTION_PROPERTY,
    RECOVERY_POINT_SELECTION_PROPERTY,
    RETAIN_RECORD_UNTIL_DAYS_PROPERTY,
    TAGS_PROPERTY,
    TITLE_PROPERTY,
];

/// The properties that travel onto `CreateLegalHold`, as the member each pair names — the same
/// name on both sides, that model spelling each member exactly as the type spells the property.
/// (`RetainRecordUntilDays` is no member of the create: it is the window the CANCELLATION
/// records, which is where it travels, and the tags travel as the map that create takes.)
const CREATE_MEMBERS: &[(&str, &str)] = &[
    (DESCRIPTION_PROPERTY, DESCRIPTION_PROPERTY),
    (
        RECOVERY_POINT_SELECTION_PROPERTY,
        RECOVERY_POINT_SELECTION_PROPERTY,
    ),
    (TITLE_PROPERTY, TITLE_PROPERTY),
];

/// The scalar properties `GetLegalHold` reports that the type declares, as `(property, member)`
/// pairs, for drift detection.
const REPORTED_MEMBERS: &[(&str, &str)] = &[
    (DESCRIPTION_PROPERTY, DESCRIPTION_PROPERTY),
    (TITLE_PROPERTY, TITLE_PROPERTY),
];

/// The member every tag write of AWS Backup takes the set in, and the member its untag takes the
/// keys to drop in.
const TAGS_MEMBER: &str = "Tags";
const TAG_KEY_LIST_MEMBER: &str = "TagKeyList";

/// The `LegalHoldStatus` a hold that is IN FORCE rests in: "`CREATING | ACTIVE | CANCELING |
/// CANCELED`" (that enum's own values). A create answers the hold `CREATING`, in which the hold
/// restrains nothing yet.
const LEGAL_HOLD_ACTIVE: &str = "ACTIVE";

/// The sentence the cancellation a stack deletion makes records on the hold it releases:
/// `CancelLegalHold$CancelDescription` is REQUIRED — "a string the describes why you are
/// removing the legal hold" — and the type publishes no property for it, so it is the provider's
/// own to supply.
const CANCELLED_BY_CLOUDFORMATION: &str = "Cancelled by CloudFormation";

/// The query parameters `CancelLegalHold` binds its two non-label members to
/// (`CancelDescription` as `cancelDescription`, `RetainRecordInDays` as `retainRecordInDays`).
const CANCEL_DESCRIPTION_QUERY: &str = "cancelDescription";
const RETAIN_RECORD_IN_DAYS_QUERY: &str = "retainRecordInDays";

/// The error code AWS Backup answers for a hold whose stored status is not the one a call needs
/// (`InvalidResourceStateException`, the modelled refusal of `CancelLegalHold`).
const BACKUP_INVALID_RESOURCE_STATE: &str = "InvalidResourceStateException";

/// Create the legal hold a declaration asks for, in AWS Backup itself — so a client that
/// deployed the stack reads it back through that service's own `GetLegalHold` for the handle the
/// stack published, rather than a refusal for a hold nothing created.
///
/// The declaration IS the request ([`CREATE_MEMBERS`]), with the tag set CloudFormation gives
/// the hold beside the declaration's own sent as the `Tags` map that create takes. The identity
/// is AWS Backup's to mint, so the `LegalHoldArn` it answered becomes the resource's physical id
/// and the id and the state it answered are what the stack publishes beside it.
pub(super) async fn create_backup_legal_hold(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut body = Map::new();
    copy_members(&properties, CREATE_MEMBERS, &mut body);
    if let Some(selection) = body.get_mut(RECOVERY_POINT_SELECTION_PROPERTY) {
        *selection = selection_with_instants(selection);
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        body.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
    }
    let answered = call_backup_legal_holds(
        ctx,
        region,
        CREATE_LEGAL_HOLD_OPERATION,
        "POST",
        LEGAL_HOLDS_URI,
        Some(&body),
    )
    .await?;
    let Some(arn) = reported_text(&answered, LEGAL_HOLD_ARN_MEMBER) else {
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "AWS Backup answered a created legal hold without an ARN".to_string(),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(LEGAL_HOLD_ARN_MEMBER.to_string(), arn.clone());
    // The hold's ARN is AWS Backup's to MINT, so every name the type's ARN is published
    // under carries the one that service answered rather than the stand-in the naming rules
    // computed before the hold existed ([`super::template::arn_attributes`], the one place
    // that set is built) — the conventional `Arn` among them, which is what an
    // `Fn::GetAtt` over it and the `Ref` of this type have to resolve to the same string.
    attributes.extend(super::template::arn_attributes(
        &resource.resource_type,
        &arn,
    ));
    for member in [LEGAL_HOLD_ID_MEMBER, STATUS_MEMBER] {
        if let Some(value) = reported_text(&answered, member) {
            attributes.insert(member.to_string(), value);
        }
    }
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// The declared `RecoveryPointSelection` as the structure `CreateLegalHold` takes: every member
/// is the one of the same name, and the two instants of its `DateRange` travel as the SECONDS
/// SINCE THE EPOCH a `restJson1` timestamp member is carried as (that protocol's default
/// timestamp format, which neither member declares a `@timestampFormat` over), while a template
/// spells an instant as ISO-8601 text ([`epoch_seconds`]).
///
/// A value that is no such text — a number a declaration states outright, or anything else — is
/// sent exactly as declared: AWS Backup's own validation is what judges it, so a window it
/// refuses fails the resource with that service's own sentence.
fn selection_with_instants(declared: &Value) -> Value {
    let mut selection = declared.clone();
    let Some(range) = selection
        .as_object_mut()
        .and_then(|members| members.get_mut(DATE_RANGE_MEMBER))
        .and_then(Value::as_object_mut)
    else {
        return selection;
    };
    for member in [DATE_RANGE_FROM_MEMBER, DATE_RANGE_TO_MEMBER] {
        let Some(bound) = range.get_mut(member) else {
            continue;
        };
        if let Some(instant) = bound.as_str().and_then(epoch_seconds) {
            *bound = instant;
        }
    }
    selection
}

/// Whether AWS Backup has finished placing the hold a stack created.
///
/// `CreateLegalHold` answers the hold `CREATING`, in which it restrains no recovery point and
/// `CancelLegalHold` refuses to release it, so the resource is held open until that service
/// reports the hold in the state it is in force in.
pub(super) async fn backup_legal_hold_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(hold) = read_legal_hold(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "AWS Backup holds no legal hold {physical_resource_id}"
        )));
    };
    let status = reported_text(&hold, STATUS_MEMBER).unwrap_or_default();
    if status == LEGAL_HOLD_ACTIVE {
        return Ok(Readiness::Ready);
    }
    Ok(Readiness::Pending(status))
}

/// The values the hold publishes once AWS Backup reports it in force: the three read-only
/// properties the type declares, read off the hold itself.
///
/// The create answered the TRANSIENT state, so the `Status` the type publishes is read again here
/// — which is what a stack output reading it publishes — and the identity and the ARN are read
/// beside it, so every value the type publishes is the one that service reports for the hold
/// rather than one the naming rules computed before it existed.
pub(super) async fn backup_legal_hold_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let Some(hold) = read_legal_hold(ctx, region, physical_resource_id).await? else {
        return Ok(BTreeMap::new());
    };
    let mut attributes = BTreeMap::new();
    for member in BACKUP_LEGAL_HOLD_ATTRIBUTES {
        if let Some(value) = reported_text(&hold, member) {
            attributes.insert((*member).to_string(), value);
        }
    }
    // Under every name the type's ARN is published by as well, for the reason the create's
    // own answer carries it under all of them ([`create_backup_legal_hold`]): one hold has
    // one ARN whatever the name reading it is spelled like.
    if let Some(arn) = attributes.get(LEGAL_HOLD_ARN_MEMBER).cloned() {
        attributes.extend(super::template::arn_attributes(BACKUP_LEGAL_HOLD, &arn));
    }
    Ok(attributes)
}

/// Bring the tags of the hold a declaration states to the ones this deployment gives it, through
/// AWS Backup's own `TagResource` and `UntagResource`.
///
/// `CreateLegalHold`'s `Tags` map applies to the hold that call creates and to no hold that
/// already exists, so this is where the set a hold is to end up carrying — the stack's own tags
/// included — is reconciled. Where the two already agree nothing is called, which is what makes
/// this safe to ask on every deployment; a hold that service no longer holds has no tags to
/// reconcile. Those calls address a resource of that service by its ARN rather than by the id its
/// own operations take, which is why the ARN the stack published is resolved first.
pub(super) async fn retag_backup_legal_hold(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let arn = resource.physical_resource_id.clone();
    let answered = match call_backup_legal_holds(
        ctx,
        region,
        LIST_TAGS_OPERATION,
        "GET",
        &backup_tags_uri(BACKUP_TAGS_URI, &arn),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let request: Map<String, Value> =
            [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                .into_iter()
                .collect();
        call_backup_legal_holds(
            ctx,
            region,
            TAG_RESOURCE_OPERATION,
            "POST",
            &backup_tags_uri(BACKUP_TAGS_URI, &arn),
            Some(&request),
        )
        .await?;
    }
    if !removed.is_empty() {
        let request: Map<String, Value> =
            [(TAG_KEY_LIST_MEMBER.to_string(), tag_keys_as_list(&removed))]
                .into_iter()
                .collect();
        call_backup_legal_holds(
            ctx,
            region,
            UNTAG_RESOURCE_OPERATION,
            "POST",
            &backup_tags_uri(BACKUP_UNTAG_URI, &arn),
            Some(&request),
        )
        .await?;
    }
    Ok(())
}

/// RELEASE the hold a stack created, through AWS Backup's own `CancelLegalHold` — the one call
/// that undoes a `CreateLegalHold`: that service publishes no delete for a hold at all, and a
/// cancelled hold's record is KEPT rather than removed, so the hold a deleted stack leaves
/// behind is the released one that service still reports.
///
/// The cancellation carries the window the declaration asks a released hold's record to be kept
/// for (`RetainRecordUntilDays`, the type's one write-only property) and the sentence the
/// provider records for why the hold was removed. A hold that service no longer holds, and one
/// its stored status already puts past a cancellation, are each already in the state the delete
/// asks for — judged on the error CODE and never on a message, which carries the request's own
/// values.
pub(super) async fn cancel_backup_legal_hold(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let mut uri = format!(
        "{}?{CANCEL_DESCRIPTION_QUERY}={}",
        legal_hold_uri(hold_id(&resource.physical_resource_id)),
        percent_encoded(CANCELLED_BY_CLOUDFORMATION)
    );
    if let Some(days) = resource
        .properties
        .get(RETAIN_RECORD_UNTIL_DAYS_PROPERTY)
        .and_then(crate::state::scalar_text)
        .filter(|days| !days.is_empty())
    {
        uri.push_str(&format!(
            "&{RETAIN_RECORD_IN_DAYS_QUERY}={}",
            percent_encoded(&days)
        ));
    }
    match call_backup_legal_holds(
        ctx,
        region,
        CANCEL_LEGAL_HOLD_OPERATION,
        "DELETE",
        &uri,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal)
            if refusal.code == BACKUP_RESOURCE_NOT_FOUND
                || refusal.code == BACKUP_INVALID_RESOURCE_STATE =>
        {
            Ok(())
        }
        Err(refusal) => Err(refusal),
    }
}

/// Apply a CHANGED declaration to the legal hold the stack already has — which is NOTHING but
/// its tags.
///
/// AWS Backup publishes no update of a hold at all, so every property of the type but its tag
/// set is create-only and a declaration restating one REPLACES the hold rather than reaching
/// here ([`crate::state::template::replacement_properties`]). What is left for an in-place
/// change to carry is the tag set, which is reconciled through that service's own tagging
/// calls beside this ([`retag_backup_legal_hold`]) — so nothing is asked of AWS Backup here
/// and the hold keeps every value it publishes, rather than the change being reported as one
/// this emulator cannot make.
///
/// A declared property no arm maps is still REFUSED, exactly as the create refuses one: a
/// change this emulator would drop is not a change applied.
pub(super) fn update_backup_legal_hold(
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if let Value::Object(properties) = declared {
        if let Some(property) = unmapped_property(properties, MAPPED_PROPERTIES) {
            return Err(Refusal {
                code: NOT_IMPLEMENTED.to_string(),
                message: format!(
                    "this emulator does not apply the {property} property of {}",
                    resource.resource_type
                ),
            });
        }
    }
    Ok(Some(Created::default()))
}

/// The hold's configuration as AWS Backup reports it, for drift detection: that service's own
/// read of the handle the stack published, projected onto the property names the type declares
/// ([`REPORTED_MEMBERS`]). A hold it no longer holds is what `None` reports.
pub(super) async fn describe_backup_legal_hold(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_legal_hold(ctx, region, physical_resource_id)
        .await?
        .map(|hold| reported_as_properties(&hold, REPORTED_MEMBERS)))
}

/// The record `GetLegalHold` holds for the hold a stack published `physical_resource_id` for,
/// whose members it answers FLAT, or `None` where that service holds no such hold
/// (`ResourceNotFoundException`, judged on the CODE and never on a message).
async fn read_legal_hold(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let uri = legal_hold_uri(hold_id(physical_resource_id));
    match call_backup_legal_holds(ctx, region, GET_LEGAL_HOLD_OPERATION, "GET", &uri, None).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `LegalHoldId` inside the handle a stack published for a hold: its physical id is the ARN
/// AWS Backup minted, whose last field is the id every call about the hold is addressed by
/// (`arn:<partition>:backup:<region>:<account>:legal-hold:<LegalHoldId>`).
///
/// A handle that is no ARN at all is passed through as the id it reads as, so a read or a
/// cancellation of it answers that service's own not-found rather than addressing nothing.
fn hold_id(physical_resource_id: &str) -> &str {
    match physical_resource_id.starts_with(ARN_PREFIX) {
        true => physical_resource_id
            .rsplit(':')
            .next()
            .unwrap_or(physical_resource_id),
        false => physical_resource_id,
    }
}

/// What every ARN starts with, which is how a handle that is one is told from a bare identifier.
const ARN_PREFIX: &str = "arn:";

/// The URI that addresses ONE legal hold (`/legal-holds/{LegalHoldId}`), its `@httpLabel`
/// percent-encoded as a non-greedy label is sent — so an id carrying a character that would
/// otherwise be read as URI structure addresses the hold the stack published rather than another
/// one.
fn legal_hold_uri(id: &str) -> String {
    format!("{LEGAL_HOLDS_URI}/{}", percent_encoded(id))
}

/// Call one AWS Backup operation in process, on the `restJson1` wire that service publishes:
/// every operation binds to a method and a URI of its own, and the calls are signed under the one
/// signing name that service's model declares.
///
/// `operation` is the called operation as that model names it. A REST URI is a resource rather
/// than an operation, so the binding alone does not say which call was made — and what this
/// provider reports for a refused one does: the diagnostic its SDK client words NAMES the
/// operation and the error code ([`super::super::provisioning::SdkDiagnostic::Operation`]) and
/// carries the refused answer's own body with it.
async fn call_backup_legal_holds(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Map<String, Value>>,
) -> Result<Value, Refusal> {
    let body = body.map(|body| Value::Object(body.clone()));
    call_rest_json_named(
        ctx,
        BACKUP_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body.as_ref(),
    )
    .await
}

/// The operations of AWS Backup these arms call, as that service's own model names them.
const CREATE_LEGAL_HOLD_OPERATION: &str = "CreateLegalHold";
const GET_LEGAL_HOLD_OPERATION: &str = "GetLegalHold";
const CANCEL_LEGAL_HOLD_OPERATION: &str = "CancelLegalHold";
const LIST_TAGS_OPERATION: &str = "ListTags";
const TAG_RESOURCE_OPERATION: &str = "TagResource";
const UNTAG_RESOURCE_OPERATION: &str = "UntagResource";

#[cfg(test)]
mod tests {
    use super::*;

    /// The type these arms register is a type a template may DECLARE, and one something
    /// PROVISIONS: a registered type the catalogue of recognised types does not carry would be
    /// refused at submit with "Unrecognized resource types", so no stack could ever reach these
    /// arms, and a recognised type with no provisioner would deploy as declared-only.
    #[test]
    fn the_registered_type_is_recognized_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(BACKUP_LEGAL_HOLD),
            "case {BACKUP_LEGAL_HOLD:?}: expected the catalogue of recognised types to carry it, \
             it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(BACKUP_LEGAL_HOLD).is_some(),
            "case {BACKUP_LEGAL_HOLD:?}: expected a provisioner, got none"
        );
    }

    /// Every property an arm maps onto the create, reports back or holds create-only is one the
    /// type publishes — so the request a declaration builds, the drift comparison and the
    /// replacement rule cannot drift from the mapped list.
    #[test]
    fn mapped_members_are_published_properties() {
        for property in CREATE_MEMBERS
            .iter()
            .chain(REPORTED_MEMBERS)
            .map(|(property, _)| *property)
            .chain(BACKUP_LEGAL_HOLD_CREATE_ONLY_PROPERTIES.iter().copied())
            .chain([TAGS_PROPERTY])
        {
            assert!(
                MAPPED_PROPERTIES.contains(&property),
                "case {property:?}: expected a property the type publishes, the mapped list is \
                 {MAPPED_PROPERTIES:?}"
            );
        }
    }

    /// One hold is addressed by its OWN label, percent-encoded as a non-greedy label is sent: an
    /// id carrying a character that would otherwise be read as URI structure addresses the hold
    /// the stack published rather than another one.
    #[test]
    fn one_hold_is_addressed_by_its_own_label() {
        for (built, expected) in [
            (legal_hold_uri("abc-123"), "/legal-holds/abc-123"),
            (legal_hold_uri("a/b"), "/legal-holds/a%2Fb"),
        ] {
            assert_eq!(
                built, expected,
                "case {expected:?}: expected the operation's own URI, got {built:?}"
            );
        }
    }

    /// The id every call about a hold is addressed by is the one INSIDE the handle the stack
    /// published for it, which is the ARN AWS Backup minted.
    #[test]
    fn the_addressed_id_is_the_one_inside_the_published_handle() {
        for (handle, expected) in [
            (
                "arn:aws:backup:us-west-2:000000000000:legal-hold:a1b2-c3",
                "a1b2-c3",
            ),
            (
                "arn:aws-us-gov:backup:us-gov-west-1:000000000000:legal-hold:held",
                "held",
            ),
            ("a-bare-identifier", "a-bare-identifier"),
        ] {
            assert_eq!(
                hold_id(handle),
                expected,
                "case {handle:?}: expected the id {expected:?}, got {:?}",
                hold_id(handle)
            );
        }
    }
}
