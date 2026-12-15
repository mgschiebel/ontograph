//! #44 red tests: the SHACL 1.1 Core subset (service spec §4.4).
//!
//! Pure validation, no store: `validate(shapes, data)` returns `Unvalidated` when no shapes were
//! supplied, `Validated` on zero violations, or the violations themselves. Unsupported SHACL
//! constructs are errors, never silently inert.

use graph_rag::model::{GraphName, Quad};
use graph_rag::validation::{Report, validate};
use oxttl::TurtleParser;

const SH: &str = "http://www.w3.org/ns/shacl#";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

fn turtle(text: &str) -> Vec<Quad> {
    let mut quads = Vec::new();
    for triple in TurtleParser::new().for_slice(text.as_bytes()) {
        let triple = triple.unwrap_or_else(|error| panic!("test turtle must parse: {error}"));
        quads.push(Quad::new(
            triple.subject,
            triple.predicate,
            triple.object,
            GraphName::DefaultGraph,
        ));
    }
    quads
}

fn violations(report: Report) -> Vec<graph_rag::validation::Violation> {
    match report {
        Report::Violations(violations) => violations,
        other => panic!("expected violations, got {other:?}"),
    }
}

#[test]
fn no_shapes_is_unvalidated_not_a_pass() {
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person .
        "#,
    );
    assert_eq!(
        validate(&[], &data).expect("no shapes cannot fail"),
        Report::Unvalidated,
        "a graph with no shapes is unvalidated; it must never read as passing"
    );
}

#[test]
fn a_conforming_batch_is_validated() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:PersonShape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [
                sh:path ex:name ;
                sh:minCount 1 ;
                sh:datatype <http://www.w3.org/2001/XMLSchema#string>
            ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person ; ex:name "Alice" .
        "#,
    );
    assert_eq!(
        validate(&shapes, &data).expect("supported shapes validate"),
        Report::Validated
    );
}

#[test]
fn min_count_names_shape_path_focus_and_component() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:PersonShape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [ sh:path ex:name ; sh:minCount 1 ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    assert_eq!(
        found.len(),
        1,
        "one focus node, one missing value: {found:?}"
    );
    let violation = &found[0];
    assert_eq!(violation.path.as_deref(), Some("https://example.org/name"));
    assert_eq!(violation.focus, "https://example.org/alice");
    assert_eq!(violation.component, format!("{SH}minCount"));
    assert_eq!(violation.severity, format!("{SH}Violation"));
    assert!(
        violation.message.contains("expected at least 1"),
        "{violation:?}"
    );
}

#[test]
fn datatype_node_kind_pattern_and_in_are_checked_per_value() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Thing ;
            sh:property [ sh:path ex:age ; sh:datatype <http://www.w3.org/2001/XMLSchema#integer> ] ;
            sh:property [ sh:path ex:code ; sh:nodeKind sh:IRI ] ;
            sh:property [ sh:path ex:name ; sh:pattern "^[a-z]+$" ] ;
            sh:property [ sh:path ex:colour ; sh:in ( ex:red ex:green ) ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:thing a ex:Thing ;
            ex:age "not a number" ;
            ex:code "not an IRI" ;
            ex:name "UPPER" ;
            ex:colour ex:blue .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    let components: Vec<&str> = found
        .iter()
        .map(|violation| violation.component.as_str())
        .collect();
    for component in ["datatype", "nodeKind", "pattern", "in"] {
        assert!(
            components.contains(&format!("{SH}{component}").as_str()),
            "the {component} constraint must be reported: {found:?}"
        );
    }
    assert!(
        found.iter().all(|violation| violation.value.is_some()),
        "value constraints name the offending value: {found:?}"
    );
}

#[test]
fn max_count_is_checked() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Thing ;
            sh:property [ sh:path ex:tag ; sh:maxCount 1 ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:thing a ex:Thing ; ex:tag "a", "b" .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].component, format!("{SH}maxCount"));
    assert!(found[0].value.is_none(), "{found:?}");
}

#[test]
fn class_follows_subclass_and_rejects_literals() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [ sh:path ex:friend ; sh:class ex:Person ] .
        "#,
    );
    let passing = turtle(
        r#"
        @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
        @prefix ex: <https://example.org/> .
        ex:Employee rdfs:subClassOf ex:Person .
        ex:alice a ex:Person ; ex:friend ex:bob .
        ex:bob a ex:Employee .
        "#,
    );
    assert_eq!(
        validate(&shapes, &passing).expect("supported shapes validate"),
        Report::Validated,
        "sh:class follows rdfs:subClassOf"
    );
    let failing = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person ; ex:friend "Bob" .
        "#,
    );
    let found = violations(validate(&shapes, &failing).expect("supported shapes validate"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].component, format!("{SH}class"));
}

#[test]
fn closed_rejects_unlisted_predicates_and_honours_ignored_properties() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:closed true ;
            sh:ignoredProperties ( rdf:type ) ;
            sh:property [ sh:path ex:name ] .
        "#,
    );
    let passing = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person ; ex:name "Alice" .
        "#,
    );
    assert_eq!(
        validate(&shapes, &passing).expect("supported shapes validate"),
        Report::Validated
    );
    let failing = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person ; ex:name "Alice" ; ex:extra "surprise" .
        "#,
    );
    let found = violations(validate(&shapes, &failing).expect("supported shapes validate"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].component, format!("{SH}closed"));
    assert_eq!(found[0].value.as_deref(), Some("https://example.org/extra"));
}

#[test]
fn target_node_targets_a_node_a_class_target_would_miss() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetNode ex:ghost ;
            sh:property [ sh:path ex:name ; sh:minCount 1 ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].focus, "https://example.org/ghost");
}

#[test]
fn severity_travels_with_the_violation() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [ sh:path ex:name ; sh:minCount 1 ; sh:severity sh:Warning ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    assert_eq!(found[0].severity, format!("{SH}Warning"));
}

#[test]
fn nested_property_shapes_validate_the_value_node() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:PersonShape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [
                sh:path ex:address ;
                sh:property [ sh:path ex:city ; sh:minCount 1 ]
            ] .
        "#,
    );
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:alice a ex:Person ; ex:address ex:home .
        ex:home ex:street "Main Street" .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path.as_deref(), Some("https://example.org/city"));
    assert_eq!(found[0].focus, "https://example.org/home");
}

#[test]
fn an_unsupported_constraint_refuses_the_shapes_graph() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:or ( [ sh:class ex:Person ] ) .
        "#,
    );
    let error = validate(&shapes, &[]).expect_err("sh:or is outside the subset");
    assert!(
        error.to_string().contains("unsupported constraint"),
        "{error}"
    );
    assert!(
        error.to_string().contains(&format!("{SH}or")),
        "the refusal names the construct: {error}"
    );
}

#[test]
fn a_non_predicate_path_refuses_the_shapes_graph() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [ sh:path [ sh:inversePath ex:knows ] ; sh:minCount 1 ] .
        "#,
    );
    let error = validate(&shapes, &[]).expect_err("only predicate paths are supported");
    assert!(
        error.to_string().contains("inversePath"),
        "the refusal names the unsupported construct: {error}"
    );
}

#[test]
fn a_malformed_constraint_value_refuses_the_shapes_graph() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [ sh:path ex:name ; sh:minCount "one" ] .
        "#,
    );
    let error = validate(&shapes, &[]).expect_err("minCount must be an integer");
    assert!(error.to_string().contains("sh:minCount"), "{error}");

    let untyped = turtle(&format!(
        r#"
        @prefix sh: <{SH}> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Person ;
            sh:property [ sh:path ex:name ; sh:datatype "xsd:string" ] .
        "#
    ));
    assert!(validate(&untyped, &[]).is_err(), "datatype must be an IRI");
}

#[test]
fn a_shape_typed_with_an_unsupported_construct_is_refused() {
    let shapes = turtle(&format!(
        r#"
        @prefix sh: <{SH}> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:SPARQLConstraint .
        "#
    ));
    let error = validate(&shapes, &[]).expect_err("SHACL-SPARQL is deferred");
    assert!(
        error.to_string().contains("unsupported shape type"),
        "{error}"
    );
}

#[test]
fn a_property_cycle_is_refused_at_validation_time() {
    let shapes = turtle(
        r#"
        @prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix ex: <https://example.org/> .
        ex:A a sh:NodeShape ;
            sh:targetClass ex:Thing ;
            sh:property ex:B .
        ex:B sh:path ex:link ;
            sh:property ex:A .
        "#,
    );
    let error = validate(&shapes, &[]).expect_err("a sh:property cycle is malformed");
    assert!(error.to_string().contains("cycle"), "{error}");
}

#[test]
fn a_blank_node_gets_it_own_shape_from_a_shared_property_shape() {
    // Shared property shapes are referenced by IRI, so a re-used definition is not a cycle.
    let shapes = format!(
        r#"
        @prefix sh: <{SH}> .
        @prefix ex: <https://example.org/> .
        ex:NameShape sh:path ex:name ; sh:minCount 1 .
        ex:A a sh:NodeShape ; sh:targetClass ex:A ; sh:property ex:NameShape .
        ex:B a sh:NodeShape ; sh:targetClass ex:B ; sh:property ex:NameShape .
        "#
    );
    let shapes = turtle(&shapes);
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:a a ex:A . ex:b a ex:B ; ex:name "B" .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("shared shapes are allowed"));
    assert_eq!(found.len(), 1, "only ex:a is missing the name: {found:?}");
    assert_eq!(found[0].focus, "https://example.org/a");
}

#[test]
fn string_datatypes_and_language_tags_are_compared_exactly() {
    let shapes = format!(
        r#"
        @prefix sh: <{SH}> .
        @prefix ex: <https://example.org/> .
        ex:Shape a sh:NodeShape ;
            sh:targetClass ex:Thing ;
            sh:property [ sh:path ex:label ; sh:datatype <{XSD_STRING}> ] .
        "#
    );
    let shapes = turtle(&shapes);
    let data = turtle(
        r#"
        @prefix ex: <https://example.org/> .
        ex:thing a ex:Thing ; ex:label "hello"@en .
        "#,
    );
    let found = violations(validate(&shapes, &data).expect("supported shapes validate"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].component, format!("{SH}datatype"));

    let typed = turtle(&format!(
        r#"
        @prefix ex: <https://example.org/> .
        ex:thing a ex:Thing ; ex:label "hello"^^<{XSD_STRING}> .
        "#
    ));
    assert_eq!(
        validate(&shapes, &typed).expect("supported shapes validate"),
        Report::Validated
    );
}
