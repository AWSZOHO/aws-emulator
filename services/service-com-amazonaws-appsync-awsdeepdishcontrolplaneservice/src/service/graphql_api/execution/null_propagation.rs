// SPDX-License-Identifier: CC0-1.0

//! What a `null` a field resolved to does to the result AROUND it: the coercion of a resolved
//! value against the type the API's schema declares for that field.
//!
//! "Note that fields can still be set to nullable or non-nullable. If a non-nullable field
//! produces an error, the error will be thrown upwards to the first nullable field available"
//! (`UpdateGraphqlApiRequest$queryDepthLimit`). So a field that did not resolve is never left
//! holding `null` in a position the schema forbids one in: the null travels up to the nearest
//! ancestor whose own type admits one, the error of the field that failed is reported exactly
//! where it failed, and a request no position of which admits the null is answered with `data`
//! itself null.
//!
//! A null in such a position is also reported in its own right ([`non_null_error`]): a position
//! the schema declares non-null that is left holding a null is a GraphQL error of that
//! position, naming the type it declares, the type that declares it and the path it sits at —
//! so a client is never handed a null in a position its schema forbids with nothing said about
//! it. The error is the position's OWN: where something was already reported about that
//! position (the field refused, its resolver raised, a member below it was the null that
//! travelled up), that report is what explains the null and no second entry is added.
//!
//! The rule is read against the DECLARED type of each field, whatever it is wrapped in, so it
//! holds for a member of an object and for an element of a list alike.

use super::*;

/// What coercing one resolved value against its declared type came to.
pub(super) struct Coerced {
    /// The value as the declaration admits it, or `None` where the null must be PROPAGATED to
    /// the field's own parent — a `null` in a position the type declares non-null.
    pub value: Option<Json>,
    /// The position a non-null declaration was found holding a null, where the coercion found
    /// one: the INNERMOST such position, which is the one the null started at.
    pub violated: Option<Violation>,
}

/// One position the schema declares non-null that was left holding a null.
pub(super) struct Violation {
    /// Where that position sits BELOW the field being coerced: the index of each list element
    /// walked into on the way to it, so a null element of a list is reported at the element's
    /// own path. Empty for the field's own position.
    pub within: Vec<Json>,
    /// The type that position declares, as GraphQL writes it, with the non-null marker the
    /// position was declared with taken off — what the error names as the type that may not be
    /// null.
    pub declared: String,
}

impl Violation {
    /// The same violation, read from the parent of the list element at `index`.
    fn within_element(mut self, index: usize) -> Self {
        self.within.insert(0, json!(index));
        self
    }
}

impl Coerced {
    /// A value the declaration admits as it stands.
    fn admitted(value: Json) -> Self {
        Self {
            value: Some(value),
            violated: None,
        }
    }
}

/// `value` as the type `declared` admits it, beside the non-null position it was found holding
/// a null in.
///
/// Read for the value of EVERY field that was resolved, at every level, so one reading serves
/// the operation's root fields, the members of an object and the elements of a list:
///
/// * a non-null position holding `null` admits nothing, so the parent takes the null instead;
/// * a LIST whose element type is non-null and that holds such a null IS the nearest position
///   above that element, so the list itself becomes the null — and, where the list is non-null
///   too, that null travels on to the list's own parent;
/// * every other value stands as it is.
pub(super) fn coerced(declared: &crate::state::TypeRef, value: Json) -> Coerced {
    use crate::state::TypeRef;
    match declared {
        TypeRef::NonNull(inner) => {
            let admitted = coerced(inner, value);
            match admitted.value {
                // The null stops here and the parent takes it. The position the null STARTED
                // at is the innermost one, so a violation the walk below already found stands
                // and only a null that was admitted all the way down is this position's own.
                Some(Json::Null) | None => Coerced {
                    value: None,
                    violated: admitted.violated.or_else(|| {
                        Some(Violation {
                            within: Vec::new(),
                            declared: crate::state::type_text(inner),
                        })
                    }),
                },
                held => Coerced {
                    value: held,
                    violated: admitted.violated,
                },
            }
        }
        TypeRef::List(inner) => match value {
            Json::Array(elements) => {
                let mut admitted = Vec::with_capacity(elements.len());
                let mut violated: Option<Violation> = None;
                for (index, element) in elements.into_iter().enumerate() {
                    let coercion = coerced(inner, element);
                    if violated.is_none() {
                        violated = coercion
                            .violated
                            .map(|found| found.within_element(index));
                    }
                    let Some(element) = coercion.value else {
                        // The list is the nearest position above the element, so the list
                        // itself becomes the null.
                        return Coerced {
                            value: Some(Json::Null),
                            violated,
                        };
                    };
                    admitted.push(element);
                }
                Coerced {
                    value: Some(Json::Array(admitted)),
                    violated,
                }
            }
            other => Coerced::admitted(other),
        },
        TypeRef::Named(_) => Coerced::admitted(value),
    }
}

/// The error a non-null position left holding a null is reported as: the path that position
/// sits at, and the sentence naming the type it declares, the type that declares it and that
/// same path.
///
/// The entry carries no `errorType`: it is the execution's own report about the result rather
/// than a class a resolver or the plane named.
pub(super) fn non_null_error(path: &[Json], parent_type: &str, violation: &Violation) -> Json {
    json!({
        "path": path.to_vec(),
        "message": format!(
            "{CANNOT_RETURN_NULL}'{}' within parent '{parent_type}' ({})",
            violation.declared,
            written_path(path)
        ),
    })
}

/// The fixed opening of that sentence, which the type the position declares follows.
const CANNOT_RETURN_NULL: &str = "Cannot return null for non-nullable type: ";

/// `path` as that sentence writes it: each field under a `/` of its own and each list element
/// as the index it sits at, which is how a GraphQL execution writes the path of a value.
fn written_path(path: &[Json]) -> String {
    let mut written = String::new();
    for segment in path {
        match segment {
            Json::Number(index) => written.push_str(&format!("[{index}]")),
            Json::String(name) => {
                written.push('/');
                written.push_str(name);
            }
            other => {
                written.push('/');
                written.push_str(&other.to_string());
            }
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TypeRef;

    /// The named type `name`, as a field's declared type names one.
    fn named(name: &str) -> TypeRef {
        TypeRef::Named(name.to_string())
    }

    /// A `null` is admitted exactly where the declared type admits one, and propagated to the
    /// parent where it does not.
    #[test]
    fn a_null_is_admitted_only_where_the_declared_type_admits_one() {
        /// One row: the type the schema declares, the value the field resolved to, what the
        /// result holds — `None` for a null the parent must take — and the position the walk
        /// found holding a null it may not hold, as `(within, declared)`.
        struct Row {
            case: &'static str,
            declared: TypeRef,
            value: Json,
            expected: Option<Json>,
            violated: Option<(Vec<Json>, &'static str)>,
        }
        // The rows differ along what the rule generalises over: whether the position is
        // nullable, the value's own form (a null, a scalar, a list, an object), and how the
        // declared type is wrapped (a name, a non-null name, a list of either, a non-null
        // list).
        let rows: &[Row] = &[
            Row {
                case: "a null in a nullable position",
                declared: named("String"),
                value: Json::Null,
                expected: Some(Json::Null),
                violated: None,
            },
            Row {
                case: "a null in a non-null position",
                declared: TypeRef::NonNull(Box::new(named("String"))),
                value: Json::Null,
                expected: None,
                violated: Some((Vec::new(), "String")),
            },
            Row {
                case: "a value in a non-null position",
                declared: TypeRef::NonNull(Box::new(named("String"))),
                value: json!("kept"),
                expected: Some(json!("kept")),
                violated: None,
            },
            Row {
                case: "an object in a nullable position",
                declared: named("Widget"),
                value: json!({"id": "w-1"}),
                expected: Some(json!({"id": "w-1"})),
                violated: None,
            },
            Row {
                case: "a null element of a list of nullable elements",
                declared: TypeRef::List(Box::new(named("String"))),
                value: json!(["one", Json::Null]),
                expected: Some(json!(["one", Json::Null])),
                violated: None,
            },
            Row {
                case: "a null element of a list of non-null elements",
                declared: TypeRef::List(Box::new(TypeRef::NonNull(Box::new(named("String"))))),
                value: json!(["one", Json::Null]),
                expected: Some(Json::Null),
                violated: Some((vec![json!(1)], "String")),
            },
            Row {
                case: "a null element of a non-null list of non-null elements",
                declared: TypeRef::NonNull(Box::new(TypeRef::List(Box::new(TypeRef::NonNull(
                    Box::new(named("String")),
                ))))),
                value: json!([Json::Null]),
                expected: None,
                violated: Some((vec![json!(0)], "String")),
            },
            Row {
                case: "a null element of a nested list of non-null elements",
                declared: TypeRef::List(Box::new(TypeRef::List(Box::new(TypeRef::NonNull(
                    Box::new(named("String")),
                ))))),
                value: json!([["one"], [Json::Null]]),
                expected: Some(json!([["one"], Json::Null])),
                violated: Some((vec![json!(1), json!(0)], "String")),
            },
            Row {
                case: "a null list in a nullable position",
                declared: TypeRef::List(Box::new(TypeRef::NonNull(Box::new(named("String"))))),
                value: Json::Null,
                expected: Some(Json::Null),
                violated: None,
            },
            Row {
                case: "a null list in a non-null position, which names the list type",
                declared: TypeRef::NonNull(Box::new(TypeRef::List(Box::new(TypeRef::NonNull(
                    Box::new(named("Grade")),
                ))))),
                value: Json::Null,
                expected: None,
                violated: Some((Vec::new(), "[Grade!]")),
            },
        ];
        for row in rows {
            let actual = coerced(&row.declared, row.value.clone());
            assert_eq!(
                actual.value, row.expected,
                "case {:?}: expected {:?}, got {:?}",
                row.case, row.expected, actual.value
            );
            let violated = actual
                .violated
                .as_ref()
                .map(|found| (found.within.clone(), found.declared.clone()));
            let expected = row
                .violated
                .as_ref()
                .map(|(within, declared)| (within.clone(), (*declared).to_string()));
            assert_eq!(
                violated, expected,
                "case {:?}: expected the violated position {expected:?}, got {violated:?}",
                row.case
            );
        }
    }

    /// The sentence names the type the position declares, the type that declares it and the
    /// path the position sits at.
    #[test]
    fn the_error_states_the_declared_type_the_parent_type_and_the_path() {
        /// One row: the path of the position, the type that declares it, the violation found
        /// there, and the sentence it is reported with.
        struct Row {
            case: &'static str,
            path: Vec<Json>,
            parent: &'static str,
            declared: &'static str,
            message: &'static str,
        }
        // The rows differ along the DEPTH the position sits at (a root field, a member of an
        // object, an element of a list) and the FORM of the type it declares (a scalar, an
        // object, a list of non-nulls).
        let rows: &[Row] = &[
            Row {
                case: "a root field of a scalar type",
                path: vec![json!("strict")],
                parent: "Query",
                declared: "String",
                message: "Cannot return null for non-nullable type: 'String' within parent \
                          'Query' (/strict)",
            },
            Row {
                case: "a member of an object reached through a field",
                path: vec![json!("nested"), json!("inner")],
                parent: "Holder",
                declared: "Secret",
                message: "Cannot return null for non-nullable type: 'Secret' within parent \
                          'Holder' (/nested/inner)",
            },
            Row {
                case: "an element of a list",
                path: vec![json!("grades"), json!(2)],
                parent: "Query",
                declared: "Grade",
                message: "Cannot return null for non-nullable type: 'Grade' within parent \
                          'Query' (/grades[2])",
            },
            Row {
                case: "a field declaring a list of non-null elements",
                path: vec![json!("grades")],
                parent: "Query",
                declared: "[Grade!]",
                message: "Cannot return null for non-nullable type: '[Grade!]' within parent \
                          'Query' (/grades)",
            },
        ];
        for row in rows {
            let violation = Violation {
                within: Vec::new(),
                declared: row.declared.to_string(),
            };
            let reported = non_null_error(&row.path, row.parent, &violation);
            assert_eq!(
                reported,
                json!({"path": row.path.clone(), "message": row.message}),
                "case {:?}: expected the error of {:?} worded {:?}, got {reported}",
                row.case,
                row.path,
                row.message
            );
        }
    }
}
