// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! SHACL 1.1 Core subset (service spec §4.4, ticket #44).
//!
//! A pure, store-free validator: given the pack's shapes graph and a batch of data, it returns
//! `Unvalidated`, `Validated` or the violations. Nothing here commits; the pack loader uses it
//! before the single commit, and a Transform batch can use it the same way (#54).
//!
//! Supported, and nothing else: `sh:targetClass`, `sh:targetNode`, `sh:property`, `sh:path`
//! (predicate paths only), `sh:datatype`, `sh:class`, `sh:nodeKind`, `sh:minCount`, `sh:maxCount`,
//! `sh:pattern`, `sh:in`, `sh:closed`, `sh:ignoredProperties`, `sh:severity`. Any other SHACL
//! construct is a [`ShapeError`], which the loader turns into a refusal: unsupported shapes never
//! load as inert triples. SHACL-SPARQL and SHACL 1.2 are out of scope.
//!
//! `sh:pattern` uses Rust's `regex` crate, not XSD regular expressions (no backreferences, no XSD
//! character classes). That is a documented subset deviation, not silent acceptance.

use crate::model::{NamedNode, Quad, Term};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

pub const SHACL_NS: &str = "http://www.w3.org/ns/shacl#";

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const RDF_REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const RDF_NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";
const RDFS_SUBCLASS_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";

const SEVERITIES: [&str; 3] = ["Violation", "Warning", "Info"];

/// The supported constraint predicates; anything else in the SHACL namespace is refused.
const SUPPORTED: [&str; 14] = [
    "targetClass",
    "targetNode",
    "property",
    "path",
    "datatype",
    "class",
    "nodeKind",
    "minCount",
    "maxCount",
    "pattern",
    "in",
    "closed",
    "ignoredProperties",
    "severity",
];

/// The result of one validation pass. No shapes is *unvalidated*, never a pass (#44).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// No shapes were supplied.
    Unvalidated,
    /// Shapes were supplied and the batch produced zero violations.
    Validated,
    /// Shapes were supplied and the batch violates them.
    Violations(Vec<Violation>),
}

/// One validation result, naming what the spec requires: shape, path, focus node, value and
/// constraint component (§4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub shape: String,
    pub path: Option<String>,
    pub focus: String,
    pub value: Option<String>,
    pub component: String,
    pub severity: String,
    pub message: String,
}

/// A malformed or unsupported shapes graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeError {
    pub shape: String,
    pub detail: String,
}

impl fmt::Display for ShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "shape <{}>: {}", self.shape, self.detail)
    }
}

impl std::error::Error for ShapeError {}

#[derive(Debug, Clone)]
struct Shape {
    term: Term,
    path: Option<String>,
    targets: Vec<Target>,
    constraints: Vec<Constraint>,
    properties: Vec<String>,
    closed: Option<HashSet<String>>,
    severity: String,
}

#[derive(Debug, Clone)]
enum Target {
    Class(String),
    Node(Term),
}

#[derive(Debug, Clone)]
enum Constraint {
    Datatype(String),
    Class(String),
    NodeKind(NodeKind),
    MinCount(u64),
    MaxCount(u64),
    Pattern(Regex),
    In(Vec<Term>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeKind {
    Iri,
    Literal,
    BlankNode,
    BlankNodeOrIri,
    IriOrLiteral,
    BlankNodeOrLiteral,
}

/// Validate `data` against `shapes`.
///
/// The caller scopes the batch to one graph: graph names on `data` are ignored (v1 has one
/// default data graph; attach sets add boundaries in #86).
///
/// # Errors
/// The shapes graph uses a malformed or unsupported construct; the caller must refuse the batch.
pub fn validate(shapes: &[Quad], data: &[Quad]) -> Result<Report, ShapeError> {
    if shapes.is_empty() {
        return Ok(Report::Unvalidated);
    }
    let owned: Vec<(Term, Term, Term)> = shapes
        .iter()
        .map(|quad| {
            (
                quad.subject.clone().into(),
                quad.predicate.clone().into(),
                quad.object.clone(),
            )
        })
        .collect();
    let triples: Vec<(&Term, &Term, &Term)> = owned
        .iter()
        .map(|(subject, predicate, object)| (subject, predicate, object))
        .collect();
    let registry = compile(&triples)?;
    if !registry.values().any(|shape| !shape.targets.is_empty()) {
        // Shapes without any target are not a validation pass; a bare shape triple is no result.
        return Ok(Report::Unvalidated);
    }
    let data = Data::new(data);
    let mut violations = Vec::new();
    for shape in registry.values() {
        // A shape without its own targets is reached only through `sh:property`.
        if shape.targets.is_empty() {
            continue;
        }
        for focus in data.targets(&shape.targets) {
            if shape.path.is_some() {
                validate_property(&registry, shape, &focus, &data, &mut violations);
            } else {
                validate_node(&registry, shape, &focus, &data, &mut violations);
            }
        }
    }
    violations.sort_by(|a, b| {
        (&a.shape, &a.path, &a.focus, &a.component, &a.value).cmp(&(
            &b.shape,
            &b.path,
            &b.focus,
            &b.component,
            &b.value,
        ))
    });
    if violations.is_empty() {
        Ok(Report::Validated)
    } else {
        Ok(Report::Violations(violations))
    }
}

/// Compile the shapes graph: whitelist, shapes, constraints, references and cycles.
fn compile(triples: &[(&Term, &Term, &Term)]) -> Result<BTreeMap<String, Shape>, ShapeError> {
    let mut subjects: BTreeMap<String, Term> = BTreeMap::new();
    for (subject, predicate, object) in triples {
        if matches!(predicate, Term::NamedNode(iri) if iri.as_str() == RDF_TYPE)
            && let Term::NamedNode(kind) = object
        {
            let local = kind.as_str().strip_prefix(SHACL_NS);
            if let Some(local) = local {
                if !matches!(local, "NodeShape" | "PropertyShape") {
                    return Err(ShapeError {
                        shape: display(subject),
                        detail: format!("unsupported shape type <{}>", kind.as_str()),
                    });
                }
                subjects.insert(term_key(subject), (*subject).clone());
            }
        }
        let Some(name) = shacl_name(predicate) else {
            continue;
        };
        if !SUPPORTED.contains(&name) {
            return Err(ShapeError {
                shape: display(subject),
                detail: format!("unsupported constraint <{}>", display(predicate)),
            });
        }
        subjects.insert(term_key(subject), (*subject).clone());
    }
    for (subject, predicate, object) in triples {
        if shacl_name(predicate) == Some("property") && !subjects.contains_key(&term_key(object)) {
            return Err(ShapeError {
                shape: display(subject),
                detail: format!(
                    "sh:property references <{}>, which has no shape triples",
                    display(object)
                ),
            });
        }
    }
    let mut registry = BTreeMap::new();
    for (id, term) in subjects {
        registry.insert(id.clone(), compile_shape(&term, triples)?);
    }
    // A property shape must be reachable: `sh:property` names a shape with one predicate path.
    for shape in registry.values() {
        for property in &shape.properties {
            if let Some(target) = registry.get(property)
                && target.path.is_none()
            {
                return Err(ShapeError {
                    shape: display(&shape.term),
                    detail: format!(
                        "sh:property references <{}>, which has no sh:path",
                        display(&target.term)
                    ),
                });
            }
        }
    }
    reject_cycles(&registry)?;
    Ok(registry)
}

fn compile_shape(term: &Term, triples: &[(&Term, &Term, &Term)]) -> Result<Shape, ShapeError> {
    let shape_name = display(term);
    let values = |name: &str| -> Vec<&Term> {
        triples
            .iter()
            .filter(|(subject, predicate, _)| {
                *subject == term && shacl_name(predicate) == Some(name)
            })
            .map(|(_, _, object)| *object)
            .collect()
    };
    let single = |name: &str| -> Result<Option<&Term>, ShapeError> {
        match values(name).as_slice() {
            [] => Ok(None),
            [value] => Ok(Some(*value)),
            _ => Err(ShapeError {
                shape: shape_name.clone(),
                detail: format!("sh:{name} may appear at most once on one shape"),
            }),
        }
    };

    let path = match single("path")? {
        None => None,
        Some(Term::NamedNode(path)) => Some(path.as_str().to_owned()),
        Some(other) => {
            return Err(ShapeError {
                shape: shape_name,
                detail: format!(
                    "only predicate paths are supported; sh:path is <{}>",
                    display(other)
                ),
            });
        }
    };

    let mut targets = Vec::new();
    for target in values("targetClass") {
        let Term::NamedNode(class) = target else {
            return Err(ShapeError {
                shape: shape_name,
                detail: format!("sh:targetClass must be an IRI, not <{}>", display(target)),
            });
        };
        targets.push(Target::Class(class.as_str().to_owned()));
    }
    for target in values("targetNode") {
        targets.push(Target::Node((*target).clone()));
    }

    let severity = match single("severity")? {
        None => format!("{SHACL_NS}Violation"),
        Some(Term::NamedNode(severity)) => {
            let local = severity.as_str().strip_prefix(SHACL_NS);
            if !local.is_some_and(|local| SEVERITIES.contains(&local)) {
                return Err(ShapeError {
                    shape: shape_name,
                    detail: format!("unsupported sh:severity <{}>", severity.as_str()),
                });
            }
            severity.as_str().to_owned()
        }
        Some(other) => {
            return Err(ShapeError {
                shape: shape_name,
                detail: format!("sh:severity must be an IRI, not <{}>", display(other)),
            });
        }
    };

    let mut constraints = Vec::new();
    if let Some(value) = single("datatype")? {
        constraints.push(Constraint::Datatype(iri_value(
            value,
            &shape_name,
            "sh:datatype",
        )?));
    }
    if let Some(value) = single("nodeKind")? {
        constraints.push(Constraint::NodeKind(node_kind(value, &shape_name)?));
    }
    // SHACL Core allows more than one sh:class on a shape; every one must hold.
    for value in values("class") {
        constraints.push(Constraint::Class(iri_value(
            value,
            &shape_name,
            "sh:class",
        )?));
    }
    if let Some(value) = single("minCount")? {
        if path.is_none() {
            return Err(ShapeError {
                shape: shape_name,
                detail: "sh:minCount needs a sh:path (property shape)".to_owned(),
            });
        }
        constraints.push(Constraint::MinCount(count(
            value,
            &shape_name,
            "sh:minCount",
        )?));
    }
    if let Some(value) = single("maxCount")? {
        if path.is_none() {
            return Err(ShapeError {
                shape: shape_name,
                detail: "sh:maxCount needs a sh:path (property shape)".to_owned(),
            });
        }
        constraints.push(Constraint::MaxCount(count(
            value,
            &shape_name,
            "sh:maxCount",
        )?));
    }
    if let Some(value) = single("pattern")? {
        let Term::Literal(literal) = value else {
            return Err(ShapeError {
                shape: shape_name,
                detail: format!(
                    "sh:pattern must be a string literal, not <{}>",
                    display(value)
                ),
            });
        };
        let pattern = Regex::new(literal.value()).map_err(|error| ShapeError {
            shape: shape_name.clone(),
            detail: format!("invalid sh:pattern {:?}: {error}", literal.value()),
        })?;
        constraints.push(Constraint::Pattern(pattern));
    }
    if let Some(value) = single("in")? {
        constraints.push(Constraint::In(list(triples, value, &shape_name, "sh:in")?));
    }

    let mut properties = Vec::new();
    for property in values("property") {
        properties.push(term_key(property));
    }

    let closed = match single("closed")? {
        None => None,
        Some(value) => {
            if path.is_some() {
                return Err(ShapeError {
                    shape: shape_name,
                    detail: "sh:closed applies to a node shape, not a property shape".to_owned(),
                });
            }
            if boolean(value, &shape_name)? {
                let ignored = match single("ignoredProperties")? {
                    None => HashSet::new(),
                    Some(value) => list(triples, value, &shape_name, "sh:ignoredProperties")?
                        .into_iter()
                        .map(|term| match term {
                            Term::NamedNode(iri) => Ok(iri.as_str().to_owned()),
                            other => Err(ShapeError {
                                shape: shape_name.clone(),
                                detail: format!(
                                    "sh:ignoredProperties must list IRIs, not <{}>",
                                    display(&other)
                                ),
                            }),
                        })
                        .collect::<Result<HashSet<_>, _>>()?,
                };
                Some(ignored)
            } else {
                None
            }
        }
    };
    // sh:ignoredProperties is valid without sh:closed true; Core only reads it with a closed shape.

    Ok(Shape {
        term: term.clone(),
        path,
        targets,
        constraints,
        properties,
        closed,
        severity,
    })
}

fn reject_cycles(registry: &BTreeMap<String, Shape>) -> Result<(), ShapeError> {
    fn visit(
        registry: &BTreeMap<String, Shape>,
        key: &str,
        state: &mut HashMap<String, u8>,
        path: &mut Vec<String>,
    ) -> Result<(), ShapeError> {
        match state.get(key).copied().unwrap_or(0) {
            2 => return Ok(()),
            1 => {
                let shape = registry
                    .get(key)
                    .map_or_else(|| key.to_owned(), |shape| display(&shape.term));
                return Err(ShapeError {
                    shape,
                    detail: format!("sh:property cycle: {}", path.join(" -> ")),
                });
            }
            _ => {}
        }
        state.insert(key.to_owned(), 1);
        if let Some(shape) = registry.get(key) {
            path.push(display(&shape.term));
            for property in &shape.properties {
                if registry.contains_key(property) {
                    visit(registry, property, state, path)?;
                }
            }
            path.pop();
        }
        state.insert(key.to_owned(), 2);
        Ok(())
    }
    let mut state = HashMap::new();
    for key in registry.keys() {
        visit(registry, key, &mut state, &mut Vec::new())?;
    }
    Ok(())
}

fn validate_node(
    registry: &BTreeMap<String, Shape>,
    shape: &Shape,
    focus: &Term,
    data: &Data,
    out: &mut Vec<Violation>,
) {
    let values = [focus.clone()];
    check_value_constraints(shape, &values, focus, None, data, out);
    if let Some(ignored) = &shape.closed {
        let mut allowed: HashSet<String> = ignored.clone();
        for property in &shape.properties {
            if let Some(path) = registry.get(property).and_then(|shape| shape.path.clone()) {
                allowed.insert(path);
            }
        }
        for (predicate, object) in data.outgoing(focus) {
            if !allowed.contains(predicate) {
                out.push(Violation {
                    shape: display(&shape.term),
                    path: Some(predicate.clone()),
                    focus: display(focus),
                    value: Some(display(object)),
                    component: format!("{SHACL_NS}closed"),
                    severity: shape.severity.clone(),
                    message: format!(
                        "predicate <{predicate}> is not allowed by sh:closed and is not in \
                         sh:ignoredProperties"
                    ),
                });
            }
        }
    }
    for property in &shape.properties {
        if let Some(property_shape) = registry.get(property) {
            validate_property(registry, property_shape, focus, data, out);
        }
    }
}

fn validate_property(
    registry: &BTreeMap<String, Shape>,
    shape: &Shape,
    focus: &Term,
    data: &Data,
    out: &mut Vec<Violation>,
) {
    let Some(path) = &shape.path else {
        return;
    };
    let values: Vec<Term> = data
        .outgoing(focus)
        .iter()
        .filter(|(predicate, _)| predicate == path)
        .map(|(_, object)| object.clone())
        .collect();
    for constraint in &shape.constraints {
        match constraint {
            Constraint::MinCount(min) if values.len() < *min as usize => {
                out.push(Violation {
                    shape: display(&shape.term),
                    path: Some(path.clone()),
                    focus: display(focus),
                    value: None,
                    component: format!("{SHACL_NS}minCount"),
                    severity: shape.severity.clone(),
                    message: format!(
                        "expected at least {min} value(s) for <{path}>, found {}",
                        values.len()
                    ),
                });
            }
            Constraint::MaxCount(max) if values.len() > *max as usize => {
                out.push(Violation {
                    shape: display(&shape.term),
                    path: Some(path.clone()),
                    focus: display(focus),
                    value: None,
                    component: format!("{SHACL_NS}maxCount"),
                    severity: shape.severity.clone(),
                    message: format!(
                        "expected at most {max} value(s) for <{path}>, found {}",
                        values.len()
                    ),
                });
            }
            _ => {}
        }
    }
    check_value_constraints(shape, &values, focus, Some(path), data, out);
    for property in &shape.properties {
        if let Some(property_shape) = registry.get(property) {
            for value in &values {
                validate_property(registry, property_shape, value, data, out);
            }
        }
    }
}

fn check_value_constraints(
    shape: &Shape,
    values: &[Term],
    focus: &Term,
    path: Option<&str>,
    data: &Data,
    out: &mut Vec<Violation>,
) {
    let mut push = |value: Option<&Term>, component: &str, message: String| {
        out.push(Violation {
            shape: display(&shape.term),
            path: path.map(str::to_owned),
            focus: display(focus),
            value: value.map(display),
            component: format!("{SHACL_NS}{component}"),
            severity: shape.severity.clone(),
            message,
        });
    };
    for constraint in &shape.constraints {
        match constraint {
            Constraint::MinCount(_) | Constraint::MaxCount(_) => {}
            Constraint::Datatype(datatype) => {
                for value in values {
                    if !matches_literal(value, datatype) {
                        push(
                            Some(value),
                            "datatype",
                            format!("value must be a literal with datatype <{datatype}>"),
                        );
                    }
                }
            }
            Constraint::Class(class) => {
                for value in values {
                    if !data.is_instance(value, class) {
                        push(
                            Some(value),
                            "class",
                            format!("value must be an instance of <{class}>"),
                        );
                    }
                }
            }
            Constraint::NodeKind(kind) => {
                for value in values {
                    if !kind.matches(value) {
                        push(
                            Some(value),
                            "nodeKind",
                            format!("value has the wrong node kind for {}", kind.iri()),
                        );
                    }
                }
            }
            Constraint::Pattern(pattern) => {
                for value in values {
                    let text = match value {
                        Term::NamedNode(iri) => iri.as_str(),
                        Term::Literal(literal) => literal.value(),
                        // SHACL applies sh:pattern to literals and IRIs via their string form;
                        // a blank node has none and violates.
                        Term::BlankNode(_) => {
                            push(
                                Some(value),
                                "pattern",
                                "sh:pattern applies to literals and IRIs; value is a blank node"
                                    .to_owned(),
                            );
                            continue;
                        }
                    };
                    if !pattern.is_match(text) {
                        push(
                            Some(value),
                            "pattern",
                            format!("value does not match pattern {:?}", pattern.as_str()),
                        );
                    }
                }
            }
            Constraint::In(allowed) => {
                for value in values {
                    if !allowed.contains(value) {
                        push(
                            Some(value),
                            "in",
                            "value is not in the sh:in list".to_owned(),
                        );
                    }
                }
            }
        }
    }
}

/// The batch under validation, indexed for focus-node and value lookups.
struct Data {
    outgoing: HashMap<String, Vec<(String, Term)>>,
    subject_terms: HashMap<String, Term>,
    types: HashMap<String, HashSet<String>>,
    superclasses: HashMap<String, HashSet<String>>,
}

impl Data {
    fn new(quads: &[Quad]) -> Self {
        let mut outgoing: HashMap<String, Vec<(String, Term)>> = HashMap::new();
        let mut subject_terms = HashMap::new();
        let mut types: HashMap<String, HashSet<String>> = HashMap::new();
        let mut superclasses: HashMap<String, HashSet<String>> = HashMap::new();
        let mut seen = HashSet::new();
        for quad in quads {
            let subject_term: Term = quad.subject.clone().into();
            let subject = term_key(&subject_term);
            // RDF value nodes are a set: duplicate triples must not inflate counts.
            if !seen.insert((
                subject.clone(),
                quad.predicate.as_str().to_owned(),
                term_key(&quad.object),
            )) {
                continue;
            }
            subject_terms.insert(subject.clone(), subject_term.clone());
            outgoing
                .entry(subject.clone())
                .or_default()
                .push((quad.predicate.as_str().to_owned(), quad.object.clone()));
            if quad.predicate.as_str() == RDF_TYPE
                && let Term::NamedNode(class) = &quad.object
            {
                types
                    .entry(subject)
                    .or_default()
                    .insert(class.as_str().to_owned());
            }
            if quad.predicate.as_str() == RDFS_SUBCLASS_OF
                && let Term::NamedNode(subject) = &subject_term
                && let Term::NamedNode(superclass) = &quad.object
            {
                superclasses
                    .entry(subject.as_str().to_owned())
                    .or_default()
                    .insert(superclass.as_str().to_owned());
            }
        }
        Self {
            outgoing,
            subject_terms,
            types,
            superclasses,
        }
    }

    fn outgoing(&self, focus: &Term) -> &[(String, Term)] {
        self.outgoing
            .get(&term_key(focus))
            .map_or(&[], Vec::as_slice)
    }

    fn targets(&self, targets: &[Target]) -> Vec<Term> {
        let mut focuses: Vec<Term> = Vec::new();
        let mut seen = HashSet::new();
        for target in targets {
            match target {
                Target::Node(node) => {
                    if seen.insert(term_key(node)) {
                        focuses.push(node.clone());
                    }
                }
                Target::Class(class) => {
                    let mut typed: Vec<(&String, &Term)> = self
                        .types
                        .keys()
                        .filter_map(|key| self.subject_terms.get(key).map(|subject| (key, subject)))
                        .collect();
                    typed.sort_by(|a, b| a.0.cmp(b.0));
                    for (_, subject) in typed {
                        if self.is_instance(subject, class) && seen.insert(term_key(subject)) {
                            focuses.push(subject.clone());
                        }
                    }
                }
            }
        }
        focuses
    }

    fn is_instance(&self, node: &Term, class: &str) -> bool {
        if matches!(node, Term::Literal(_)) {
            return false;
        }
        let Some(types) = self.types.get(&term_key(node)) else {
            return false;
        };
        let mut queue: Vec<&str> = types.iter().map(String::as_str).collect();
        let mut seen = HashSet::new();
        while let Some(current) = queue.pop() {
            if current == class {
                return true;
            }
            if !seen.insert(current.to_owned()) {
                continue;
            }
            if let Some(supers) = self.superclasses.get(current) {
                queue.extend(supers.iter().map(String::as_str));
            }
        }
        false
    }
}

fn matches_literal(value: &Term, datatype: &str) -> bool {
    matches!(value, Term::Literal(literal) if literal.datatype().as_str() == datatype)
}

impl NodeKind {
    fn matches(self, value: &Term) -> bool {
        match self {
            NodeKind::Iri => matches!(value, Term::NamedNode(_)),
            NodeKind::Literal => matches!(value, Term::Literal(_)),
            NodeKind::BlankNode => matches!(value, Term::BlankNode(_)),
            NodeKind::BlankNodeOrIri => {
                matches!(value, Term::NamedNode(_) | Term::BlankNode(_))
            }
            NodeKind::IriOrLiteral => matches!(value, Term::NamedNode(_) | Term::Literal(_)),
            NodeKind::BlankNodeOrLiteral => {
                matches!(value, Term::BlankNode(_) | Term::Literal(_))
            }
        }
    }

    fn iri(self) -> String {
        let local = match self {
            NodeKind::Iri => "IRI",
            NodeKind::Literal => "Literal",
            NodeKind::BlankNode => "BlankNode",
            NodeKind::BlankNodeOrIri => "BlankNodeOrIRI",
            NodeKind::IriOrLiteral => "IRIOrLiteral",
            NodeKind::BlankNodeOrLiteral => "BlankNodeOrLiteral",
        };
        format!("{SHACL_NS}{local}")
    }
}

fn node_kind(value: &Term, shape: &str) -> Result<NodeKind, ShapeError> {
    let Term::NamedNode(kind) = value else {
        return Err(ShapeError {
            shape: shape.to_owned(),
            detail: format!("sh:nodeKind must be an IRI, not <{}>", display(value)),
        });
    };
    let Some(local) = kind.as_str().strip_prefix(SHACL_NS) else {
        return Err(ShapeError {
            shape: shape.to_owned(),
            detail: format!("unsupported sh:nodeKind <{}>", kind.as_str()),
        });
    };
    match local {
        "IRI" => Ok(NodeKind::Iri),
        "Literal" => Ok(NodeKind::Literal),
        "BlankNode" => Ok(NodeKind::BlankNode),
        "BlankNodeOrIRI" => Ok(NodeKind::BlankNodeOrIri),
        "IRIOrLiteral" => Ok(NodeKind::IriOrLiteral),
        "BlankNodeOrLiteral" => Ok(NodeKind::BlankNodeOrLiteral),
        other => Err(ShapeError {
            shape: shape.to_owned(),
            detail: format!("unsupported sh:nodeKind sh:{other}"),
        }),
    }
}

fn iri_value(value: &Term, shape: &str, name: &str) -> Result<String, ShapeError> {
    match value {
        Term::NamedNode(iri) => Ok(iri.as_str().to_owned()),
        other => Err(ShapeError {
            shape: shape.to_owned(),
            detail: format!("{name} must be an IRI, not <{}>", display(other)),
        }),
    }
}

fn count(value: &Term, shape: &str, name: &str) -> Result<u64, ShapeError> {
    match value {
        Term::Literal(literal) if literal.datatype().as_str() == XSD_INTEGER => {
            literal.value().parse().map_err(|_| ShapeError {
                shape: shape.to_owned(),
                detail: format!(
                    "{name} must be a non-negative integer, got {:?}",
                    literal.value()
                ),
            })
        }
        other => Err(ShapeError {
            shape: shape.to_owned(),
            detail: format!(
                "{name} must be an integer literal, not <{}>",
                display(other)
            ),
        }),
    }
}

fn boolean(value: &Term, shape: &str) -> Result<bool, ShapeError> {
    match value {
        Term::Literal(literal)
            if literal.datatype().as_str() == XSD_BOOLEAN
                && matches!(literal.value(), "true" | "false" | "1" | "0") =>
        {
            Ok(matches!(literal.value(), "true" | "1"))
        }
        other => Err(ShapeError {
            shape: shape.to_owned(),
            detail: format!(
                "sh:closed must be a boolean literal, not <{}>",
                display(other)
            ),
        }),
    }
}

/// Follow one RDF collection (`rdf:first`/`rdf:rest`) to its `rdf:nil` terminator.
fn list(
    triples: &[(&Term, &Term, &Term)],
    value: &Term,
    shape: &str,
    name: &str,
) -> Result<Vec<Term>, ShapeError> {
    let find = |subject: &Term, predicate: &str| -> Option<&Term> {
        triples
            .iter()
            .find(|(node, predicate_term, _)| {
                *node == subject
                    && matches!(predicate_term, Term::NamedNode(iri) if iri.as_str() == predicate)
            })
            .map(|(_, _, object)| *object)
    };
    let mut items = Vec::new();
    let mut current = value.clone();
    let mut seen = HashSet::new();
    loop {
        if current == Term::NamedNode(named(RDF_NIL)) {
            return Ok(items);
        }
        if !seen.insert(term_key(&current)) {
            return Err(ShapeError {
                shape: shape.to_owned(),
                detail: format!("{name} is a cyclic RDF list"),
            });
        }
        let (Some(first), Some(rest)) = (find(&current, RDF_FIRST), find(&current, RDF_REST))
        else {
            return Err(ShapeError {
                shape: shape.to_owned(),
                detail: format!("{name} is a malformed RDF list"),
            });
        };
        items.push(first.clone());
        current = rest.clone();
    }
}

fn shacl_name(predicate: &Term) -> Option<&str> {
    match predicate {
        Term::NamedNode(iri) => iri.as_str().strip_prefix(SHACL_NS),
        _ => None,
    }
}

fn named(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("static IRI is absolute")
}

fn term_key(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => format!("I{}", node.as_str()),
        Term::BlankNode(node) => format!("B{}", node.as_str()),
        Term::Literal(literal) => format!(
            "L{}|{}|{}",
            literal.value(),
            literal.datatype().as_str(),
            literal.language().unwrap_or("")
        ),
    }
}

fn display(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => node.as_str().to_owned(),
        Term::BlankNode(node) => format!("_:{}", node.as_str()),
        Term::Literal(literal) => format!("{literal}"),
    }
}
