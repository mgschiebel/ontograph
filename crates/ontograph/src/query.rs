// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Bounded, read-only SPARQL (#46, service spec §3.2–3.3).
//!
//! `parse` accepts only the named subset and refuses `SERVICE`, SPARQL Update and federation
//! before any store is read. `execute` evaluates the plan against the store, resolves every
//! row's citation from `urn:graph:provenance` and never invents a graph, assertor, validity or
//! digest. There is no network path in this module: a refused construct never reaches a store,
//! and a supported one only reads the local snapshot.

use crate::discover::PolicyMode;
use crate::model::{GraphName, NamedNode, Quad, Term};
use crate::ranking;
use crate::response::{Citation, ExtractionTrust, Validity};
use crate::scope::Scope;
use crate::store::{Store, StoreError};
use crate::transform;
use spargebra::algebra as al;
use spargebra::term as st;
use spargebra::{Query as SparqlQuery, SparqlParser};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Baseline result cap (service spec §3.2): a query may ask for fewer, never more.
pub const MAX_LIMIT: usize = 100;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_STATEMENT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement";
const RDF_SUBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject";
const RDF_PREDICATE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate";
const RDF_OBJECT: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#object";
const RDF_PROPERTY: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property";

const RDFS_CLASS: &str = "http://www.w3.org/2000/01/rdf-schema#Class";
const RDFS_RANGE: &str = "http://www.w3.org/2000/01/rdf-schema#range";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

const OWL_CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
const OWL_OBJECT_PROPERTY: &str = "http://www.w3.org/2002/07/owl#ObjectProperty";
const OWL_DATATYPE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#DatatypeProperty";
const OWL_ANNOTATION_PROPERTY: &str = "http://www.w3.org/2002/07/owl#AnnotationProperty";
const OWL_FUNCTIONAL_PROPERTY: &str = "http://www.w3.org/2002/07/owl#FunctionalProperty";
const OWL_INVERSE_FUNCTIONAL_PROPERTY: &str =
    "http://www.w3.org/2002/07/owl#InverseFunctionalProperty";
const OWL_TRANSITIVE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#TransitiveProperty";
const OWL_SYMMETRIC_PROPERTY: &str = "http://www.w3.org/2002/07/owl#SymmetricProperty";

const DCTERMS_IS_PART_OF: &str = "http://purl.org/dc/terms/isPartOf";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_STARTED: &str = "http://www.w3.org/ns/prov#startedAtTime";

pub(crate) const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
pub(crate) const DEFAULT_GRAPH: &str = "urn:graph:default";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";
/// #44/#54: service graphs are bookkeeping, never data a default read sees.
pub(crate) const SHAPES_GRAPH: &str = "urn:graph:shapes";
pub(crate) const QUARANTINE_GRAPH: &str = "urn:graph:quarantine";

// #32 owns the validity vocabulary; the `urn:tg:` spike terms are the interim stand-ins.
const TG_VALID_FROM: &str = "urn:tg:validFrom";
const TG_VALID_TO: &str = "urn:tg:validTo";
const TG_EXTRACTION_TRUST: &str = "urn:tg:extractionTrust";

/// ADR-0005 service vocabulary plus the transform record fields (#30). The service mints these
/// itself, so they are sanctioned whatever the installed pack declares, in every policy mode.
const SERVICE_PROPERTIES: &[&str] = &[
    "urn:tg:approves",
    "urn:tg:extractionTrust",
    TG_VALID_FROM,
    TG_VALID_TO,
    "urn:tg:clientId",
    "urn:tg:baseVersion",
    "urn:tg:headVersion",
    "urn:tg:policy",
    "urn:tg:assertCount",
    "urn:tg:retractCount",
    "urn:tg:violation",
    "urn:tg:shape",
    "urn:tg:detail",
];
const SERVICE_CLASSES: &[&str] = &["urn:tg:Violation"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryErrorKind {
    Service,
    Update,
    Federation,
    Unsupported,
    UndeclaredTerm,
    Uncited,
    OverLimit,
    Store,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    kind: QueryErrorKind,
    message: String,
    hint: Option<String>,
}

impl QueryError {
    pub(crate) fn new(
        kind: QueryErrorKind,
        message: impl Into<String>,
        hint: Option<String>,
    ) -> Self {
        Self {
            kind,
            message: message.into(),
            hint,
        }
    }

    pub fn kind(&self) -> QueryErrorKind {
        self.kind
    }

    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for QueryError {}

/// A parsed query. The fields are private so `execute` is reachable only through `parse`.
#[derive(Debug, Clone)]
pub struct Query {
    pattern: al::GraphPattern,
    used_terms: Vec<(NamedNode, TermUse)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TermUse {
    Predicate,
    Class,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryConfig {
    pub mode: PolicyMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub bindings: Vec<(String, Term)>,
    /// The row's selected citation: its rank key and the citation a caller pins.
    pub citation: Citation,
    /// One citation per `(graph, extractionTrust)` the row's support was read from
    /// (ADR-0005 item 5). `citation` is the first of these.
    pub citations: Vec<Citation>,
    /// Any supporting citation's validity has lapsed at the read time.
    pub stale: bool,
    /// #55: a supporting citation is not yet inside its validity window at the read time.
    pub not_yet_valid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub rows: Vec<Row>,
    pub undeclared_terms: Vec<String>,
}

#[derive(Default, Clone)]
struct Solution {
    bindings: BTreeMap<String, Term>,
    support: Vec<Quad>,
}

/// Parse and validate one query against the bounded subset. No store is touched.
pub fn parse(sparql: &str) -> Result<Query, QueryError> {
    match SparqlParser::new().parse_query(sparql) {
        Ok(SparqlQuery::Select {
            dataset, pattern, ..
        }) => {
            if let Some(dataset) = dataset {
                return Err(federation_error(&dataset));
            }
            validate(&pattern, true)?;
            let mut used_terms = Vec::new();
            collect_terms(&pattern, &mut used_terms);
            Ok(Query {
                pattern,
                used_terms,
            })
        }
        Ok(SparqlQuery::Construct { .. }) => Err(unsupported(
            "construct",
            "select",
            "use SELECT and render the rows yourself",
        )),
        Ok(SparqlQuery::Describe { .. }) => Err(unsupported(
            "describe",
            "describe",
            "use SELECT ?s ?p ?o WHERE { <iri> ?p ?o } to describe a node",
        )),
        Ok(SparqlQuery::Ask { .. }) => Err(unsupported(
            "ask",
            "select",
            "use SELECT ... and check whether any row is returned",
        )),
        Err(query_error) => {
            if SparqlParser::new().parse_update(sparql).is_ok() {
                let construct = update_construct(sparql);
                return Err(QueryError::new(
                    QueryErrorKind::Update,
                    format!("{construct} is a SPARQL Update construct; the service is read-only"),
                    Some("use SELECT for reads; writes go only through the transform tool".into()),
                ));
            }
            Err(QueryError::new(
                QueryErrorKind::Unsupported,
                format!("malformed or unsupported SPARQL: {query_error}"),
                Some("use a SELECT query over the supported subset".into()),
            ))
        }
    }
}

fn federation_error(dataset: &al::QueryDataset) -> QueryError {
    let construct = if dataset.named.is_some() {
        "federation via FROM NAMED is refused"
    } else {
        "federation via FROM is refused"
    };
    QueryError::new(
        QueryErrorKind::Federation,
        format!("{construct}; the service queries only its loaded local graphs"),
        Some("remove the dataset clause and query the installed graphs".into()),
    )
}

fn update_construct(sparql: &str) -> &'static str {
    let lower = sparql.to_lowercase();
    let mut found: Option<(usize, &'static str)> = None;
    for keyword in [
        "insert", "delete", "load", "clear", "drop", "create", "copy", "move", "add", "with",
    ] {
        if let Some(index) = lower.find(keyword)
            && found.is_none_or(|(best, _)| index < best)
        {
            found = Some((index, keyword));
        }
    }
    found.map_or("update", |(_, keyword)| keyword)
}

fn unsupported(construct: &str, hint: &str, detail: &str) -> QueryError {
    QueryError::new(
        QueryErrorKind::Unsupported,
        format!("{construct} is outside the supported, bounded SPARQL subset: {detail}"),
        Some(hint.to_owned()),
    )
}

fn validate(pattern: &al::GraphPattern, top: bool) -> Result<(), QueryError> {
    match pattern {
        al::GraphPattern::Bgp { .. } => Ok(()),
        al::GraphPattern::Path { path, .. } => validate_path(path),
        al::GraphPattern::Join { left, right } => {
            validate(left, false)?;
            validate(right, false)
        }
        al::GraphPattern::LeftJoin {
            left,
            right,
            expression,
        } => {
            validate(left, false)?;
            validate(right, false)?;
            if let Some(expression) = expression {
                validate_expression(expression)?;
            }
            Ok(())
        }
        al::GraphPattern::Filter { expr, inner } => {
            validate_expression(expr)?;
            validate(inner, false)
        }
        al::GraphPattern::Union { .. } => Err(unsupported(
            "union",
            "use a property path alternative (|) instead of UNION",
            "UNION is not part of the bounded subset",
        )),
        al::GraphPattern::Graph { .. } => Err(unsupported(
            "graph",
            "query the default graph instead of a GRAPH block",
            "GRAPH is not part of the bounded subset",
        )),
        al::GraphPattern::Extend { inner, .. } => {
            validate(inner, false)?;
            Err(unsupported(
                "bind",
                "put the condition in FILTER instead of BIND",
                "BIND and projection expressions are not part of the bounded subset",
            ))
        }
        al::GraphPattern::Minus { left, right } => {
            validate(left, false)?;
            validate(right, false)
        }
        al::GraphPattern::Values { .. } => Err(unsupported(
            "values",
            "write the IRI directly in the triple pattern instead of VALUES",
            "VALUES is not part of the bounded subset",
        )),
        al::GraphPattern::OrderBy { inner, expression } => {
            validate(inner, top)?;
            for order in expression {
                let expression = match order {
                    al::OrderExpression::Asc(expression)
                    | al::OrderExpression::Desc(expression) => expression,
                };
                validate_expression(expression)?;
            }
            Ok(())
        }
        al::GraphPattern::Project { inner, .. } => {
            if !top {
                return Err(unsupported(
                    "subquery",
                    "use a single SELECT without a subquery",
                    "nested SELECT is not part of the bounded subset",
                ));
            }
            validate(inner, false)
        }
        al::GraphPattern::Distinct { .. } | al::GraphPattern::Reduced { .. } => Err(unsupported(
            "distinct",
            "use SELECT without DISTINCT/REDUCED",
            "DISTINCT and REDUCED are not part of the bounded subset",
        )),
        al::GraphPattern::Slice {
            inner,
            start: _,
            length,
        } => {
            if let Some(length) = length
                && *length > MAX_LIMIT
            {
                return Err(QueryError::new(
                    QueryErrorKind::Unsupported,
                    format!("LIMIT {length} exceeds the cap of {MAX_LIMIT}"),
                    Some(format!("reduce LIMIT to {MAX_LIMIT} or fewer")),
                ));
            }
            validate(inner, top)
        }
        al::GraphPattern::Group { .. } => Err(unsupported(
            "count",
            "use SELECT with LIMIT and count rows client-side",
            "COUNT and other aggregates are not part of the bounded subset",
        )),
        al::GraphPattern::Service { .. } => Err(QueryError::new(
            QueryErrorKind::Service,
            "SERVICE federation is refused at parse time; the service reads only local graphs",
            Some("remove SERVICE and query the installed graphs".into()),
        )),
        _ => Err(unsupported(
            "construct",
            "select",
            "this graph pattern is not part of the bounded subset",
        )),
    }
}

fn validate_path(path: &al::PropertyPathExpression) -> Result<(), QueryError> {
    match path {
        al::PropertyPathExpression::NamedNode(_)
        | al::PropertyPathExpression::Reverse(_)
        | al::PropertyPathExpression::Sequence(_, _)
        | al::PropertyPathExpression::Alternative(_, _)
        | al::PropertyPathExpression::ZeroOrMore(_)
        | al::PropertyPathExpression::OneOrMore(_) => {
            if let al::PropertyPathExpression::Reverse(inner)
            | al::PropertyPathExpression::ZeroOrMore(inner)
            | al::PropertyPathExpression::OneOrMore(inner) = path
            {
                return validate_path(inner);
            }
            if let al::PropertyPathExpression::Sequence(left, right)
            | al::PropertyPathExpression::Alternative(left, right) = path
            {
                validate_path(left)?;
                return validate_path(right);
            }
            Ok(())
        }
        al::PropertyPathExpression::ZeroOrOne(_) => Err(unsupported(
            "zero-or-one (?) path",
            "use the supported property paths /, ^, |, *, +",
            "the zero-or-one path modifier is not part of the bounded subset",
        )),
        al::PropertyPathExpression::NegatedPropertySet(_) => Err(unsupported(
            "negated property set (!)",
            "express the positive property path with alternatives (|) instead",
            "negated property sets are not part of the bounded subset",
        )),
    }
}

fn validate_expression(expression: &al::Expression) -> Result<(), QueryError> {
    match expression {
        al::Expression::Variable(_)
        | al::Expression::NamedNode(_)
        | al::Expression::Literal(_)
        | al::Expression::Bound(_) => Ok(()),
        al::Expression::Or(left, right)
        | al::Expression::And(left, right)
        | al::Expression::Equal(left, right)
        | al::Expression::SameTerm(left, right) => {
            validate_expression(left)?;
            validate_expression(right)
        }
        al::Expression::Not(inner) => validate_expression(inner),
        // NOT EXISTS is an anti-join spelled as an expression; MINUS is the supported spelling.
        al::Expression::Exists(_) => Err(unsupported(
            "exists",
            "write the anti-join as MINUS instead of FILTER NOT EXISTS",
            "EXISTS is not part of the bounded subset",
        )),
        al::Expression::FunctionCall(
            al::Function::StrStarts | al::Function::StrEnds | al::Function::Contains,
            args,
        ) if args.len() == 2 => {
            validate_expression(&args[0])?;
            validate_expression(&args[1])
        }
        _ => Err(unsupported(
            "expression",
            "use =, !=, &&, || or BOUND in FILTER",
            "this FILTER expression is outside the bounded subset",
        )),
    }
}

fn collect_terms(pattern: &al::GraphPattern, out: &mut Vec<(NamedNode, TermUse)>) {
    match pattern {
        al::GraphPattern::Bgp { patterns } => {
            for triple in patterns {
                if let st::NamedNodePattern::NamedNode(predicate) = &triple.predicate {
                    push_term(out, predicate, TermUse::Predicate);
                    if predicate.as_str() == RDF_TYPE
                        && let st::TermPattern::NamedNode(class) = &triple.object
                    {
                        push_term(out, class, TermUse::Class);
                    }
                }
            }
        }
        al::GraphPattern::Path { path, .. } => collect_path_terms(path, out),
        al::GraphPattern::Join { left, right }
        | al::GraphPattern::Union { left, right }
        | al::GraphPattern::Minus { left, right } => {
            collect_terms(left, out);
            collect_terms(right, out);
        }
        al::GraphPattern::LeftJoin { left, right, .. } => {
            collect_terms(left, out);
            collect_terms(right, out);
        }
        al::GraphPattern::Filter { inner, .. }
        | al::GraphPattern::Graph { inner, .. }
        | al::GraphPattern::Extend { inner, .. }
        | al::GraphPattern::Distinct { inner }
        | al::GraphPattern::Reduced { inner }
        | al::GraphPattern::Slice { inner, .. }
        | al::GraphPattern::Group { inner, .. }
        | al::GraphPattern::Service { inner, .. }
        | al::GraphPattern::Project { inner, .. }
        | al::GraphPattern::OrderBy { inner, .. } => collect_terms(inner, out),
        al::GraphPattern::Values { .. } => {}
        _ => {}
    }
}

fn collect_path_terms(path: &al::PropertyPathExpression, out: &mut Vec<(NamedNode, TermUse)>) {
    match path {
        al::PropertyPathExpression::NamedNode(predicate) => {
            push_term(out, predicate, TermUse::Predicate)
        }
        al::PropertyPathExpression::Reverse(inner)
        | al::PropertyPathExpression::ZeroOrMore(inner)
        | al::PropertyPathExpression::OneOrMore(inner)
        | al::PropertyPathExpression::ZeroOrOne(inner) => collect_path_terms(inner, out),
        al::PropertyPathExpression::Sequence(left, right)
        | al::PropertyPathExpression::Alternative(left, right) => {
            collect_path_terms(left, out);
            collect_path_terms(right, out);
        }
        al::PropertyPathExpression::NegatedPropertySet(predicates) => {
            for predicate in predicates {
                push_term(out, predicate, TermUse::Predicate);
            }
        }
    }
}

fn push_term(out: &mut Vec<(NamedNode, TermUse)>, term: &NamedNode, usage: TermUse) {
    if !out
        .iter()
        .any(|(existing, existing_usage)| existing == term && *existing_usage == usage)
    {
        out.push((term.clone(), usage));
    }
}

/// Evaluate a parsed query. Strict mode refuses before evaluation; lenient mode evaluates and
/// flags the terms it used that the store does not declare.
pub fn execute<S: Store>(
    store: &S,
    query: &Query,
    config: &QueryConfig,
) -> Result<QueryResult, QueryError> {
    execute_dyn(store, query, config, &Scope::default())
}

/// `execute` over an explicit attach set (#86).
pub fn execute_in<S: Store>(
    store: &S,
    query: &Query,
    config: &QueryConfig,
    scope: &Scope,
) -> Result<QueryResult, QueryError> {
    execute_dyn(store, query, config, scope)
}

/// `execute` over a trait object, for a dispatch table that holds `&dyn Store`.
pub(crate) fn execute_dyn(
    store: &dyn Store,
    query: &Query,
    config: &QueryConfig,
    scope: &Scope,
) -> Result<QueryResult, QueryError> {
    // The read's own `T`: future-dated entries are not yet applicable. `#55`/`#56` add the
    // explicit as-of seam through `execute_pinned`.
    let read_time = now_rfc3339();
    let view = read_view(store, &read_time)?;
    evaluate(
        query,
        config,
        scope,
        view.all,
        &view.assertions,
        view.folded,
        &read_time,
    )
}

/// #55: a pinned read. The dataset is the install-era unmanaged data plus every assertion current
/// at `version`, reconstructed from its provenance record; validity is read at that commit's time,
/// so nothing folds at `now` and commit N+1 is invisible.
pub(crate) fn execute_pinned(
    store: &dyn Store,
    query: &Query,
    config: &QueryConfig,
    scope: &Scope,
    pin: &crate::asof::Pin,
) -> Result<QueryResult, QueryError> {
    let view = pinned_view(store, pin)?;
    // Validity is read at the pin's own instant: the commit's time for a version pin, the
    // requested instant for a time pin (spec §4.3).
    evaluate(
        query,
        config,
        scope,
        view.all,
        &view.assertions,
        view.folded,
        &pin.validity_at,
    )
}

/// The dataset one read evaluates against: the quads it may cite and the assertion fold at the
/// read's instant. `describe`, `trace` and `explain` read the same view as `query`, so a pin means
/// the same thing to every read.
pub(crate) struct ReadView {
    pub all: Vec<Quad>,
    /// Every recorded assertion's state at the read. At a pin, a record of a later commit is here
    /// as not-current, because `citation_for` treats an assertion it has never heard of as a
    /// hand-written record that is always current (#92 review).
    pub assertions: AssertionStatus,
    /// The rows and edges this read sees: at a pin, only assertions that exist at the pin.
    pub folded: Vec<transform::FoldedAssertion>,
    /// The instant validity is read at: the read's own `T`, or the pin's (spec §4.3).
    pub read_time: String,
}

/// The current view: the physical quads and the fold at the read's own instant.
pub(crate) fn read_view(store: &dyn Store, read_time: &str) -> Result<ReadView, QueryError> {
    let snapshot = store.snapshot().map_err(store_error)?;
    let all = snapshot.quads().map_err(store_error)?;
    let folded = transform::folded_assertions(store, read_time)
        .map_err(|error| QueryError::new(QueryErrorKind::Store, error.to_string(), None))?;
    let assertions = assertion_status(&folded);
    Ok(ReadView {
        all,
        assertions,
        folded,
        read_time: read_time.to_owned(),
    })
}

/// The view a read evaluates against: the current one when the call carries no pin, the pinned
/// one when it does.
pub(crate) fn view_for(
    store: &dyn Store,
    pin: Option<&crate::asof::Pin>,
) -> Result<ReadView, QueryError> {
    match pin {
        Some(pin) => pinned_view(store, pin),
        None => read_view(store, &now_rfc3339()),
    }
}

/// The pinned view at `pin`'s commit: install-era unmanaged data plus every assertion current at
/// that version, reconstructed from its provenance record. An assertion whose first entry is a
/// later commit is not part of the fold at all: the fold reports it non-current with no order, and
/// a read at N must see it neither as data nor as a retracted row (#55).
pub(crate) fn pinned_view(
    store: &dyn Store,
    pin: &crate::asof::Pin,
) -> Result<ReadView, QueryError> {
    let snapshot = store.snapshot().map_err(store_error)?;
    let physical = snapshot.quads().map_err(store_error)?;
    let mut folded = transform::fold_at_version(store, pin.version)
        .map_err(|error| QueryError::new(QueryErrorKind::Store, error.to_string(), None))?;
    // Commit versions start at 1, so an order of 0 is "no entry applies yet", not a commit: the
    // record's own state says not-current, while the rows and edges drop it entirely.
    let assertions = assertion_status(&folded);
    folded.retain(|assertion| assertion.order > 0);
    let provenance_graph = graph_name(PROVENANCE_GRAPH);
    let provenance: Vec<Quad> = physical
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();
    let managed = managed_quads(&provenance);
    // RDF set semantics within a graph (§10.3): two current assertions of one quad are one row,
    // and an install-era copy is not a second row beside its assertion. First-seen order is kept.
    let mut seen: HashSet<Quad> = HashSet::new();
    let mut all: Vec<Quad> = Vec::new();
    // Reconstructed quads in a stable order (commit order, then IRI): an `ORDER BY` tie must not
    // depend on hash iteration order.
    let mut current: Vec<&transform::FoldedAssertion> = folded
        .iter()
        .filter(|assertion| assertion.current)
        .collect();
    current.sort_by_key(|assertion| (assertion.order, assertion.iri.clone()));
    for quad in physical
        .iter()
        .filter(|quad| !is_service_graph(quad) && !managed.contains(quad))
        .cloned()
        .chain(
            current
                .into_iter()
                .filter_map(|assertion| assertion.quad.clone()),
        )
    {
        if seen.insert(quad.clone()) {
            all.push(quad);
        }
    }
    all.extend(provenance);
    Ok(ReadView {
        all,
        assertions,
        folded,
        read_time: pin.validity_at.clone(),
    })
}

fn evaluate(
    query: &Query,
    config: &QueryConfig,
    scope: &Scope,
    all: Vec<Quad>,
    assertions: &AssertionStatus,
    folded: Vec<transform::FoldedAssertion>,
    read_time: &str,
) -> Result<QueryResult, QueryError> {
    let declared = declarations(&all);
    let mut undeclared = Vec::new();
    for (term, usage) in &query.used_terms {
        if is_builtin(term.as_str()) {
            continue;
        }
        let declared = match usage {
            TermUse::Predicate => declared.properties.contains(term.as_str()),
            TermUse::Class => declared.classes.contains(term.as_str()),
        };
        if !declared {
            undeclared.push(term.as_str().to_owned());
        }
    }
    if config.mode == PolicyMode::Strict
        && let Some(term) = undeclared.first()
    {
        return Err(QueryError::new(
            QueryErrorKind::UndeclaredTerm,
            format!(
                "query uses undeclared term <{term}>: the store declares it neither as a class nor as a property"
            ),
            Some("declare the term in the installed pack or use lenient mode".into()),
        ));
    }

    let provenance_graph = graph_name(PROVENANCE_GRAPH);
    let provenance: Vec<Quad> = all
        .iter()
        .filter(|quad| quad.graph_name == provenance_graph)
        .cloned()
        .collect();
    let current: HashSet<Quad> = folded
        .iter()
        .filter(|assertion| assertion.current)
        .filter_map(|assertion| assertion.quad.clone())
        .collect();
    let managed = managed_quads(&provenance);

    // #86: an attached graph with data must be citable before any row is evaluated, so a
    // configuration mistake refuses the request instead of silently dropping a graph. The check
    // is decided over the snapshot, not the current-only row view, so every read agrees.
    ensure_scope_citable(scope, &all, &provenance, assertions)?;
    let data: Vec<Quad> = all
        .into_iter()
        .filter(|quad| !is_service_graph(quad))
        .filter(|quad| !managed.contains(quad) || current.contains(quad))
        .collect();
    let data = scope.filter(data);

    // An explicit ORDER BY is the agent's instruction: evaluate and bound as written, then never
    // re-rank. A bare LIMIT/OFFSET instead bounds the ranked solution, so evaluate without the
    // slice, rank, and only then apply start/length (owner decision on #31).
    let ordered = has_order_by(&query.pattern);
    let (pattern, bound) = match &query.pattern {
        al::GraphPattern::Slice {
            inner,
            start,
            length,
        } if !ordered => (inner.as_ref(), Some((*start, *length))),
        pattern => (pattern, None),
    };
    let solutions = eval_pattern(pattern, &data);
    // Never take(MAX_LIMIT): a query with no LIMIT that matches more than the cap is refused
    // with a narrowing hint, not silently cut (§3.3). A bare bound is a chosen bound, so the cap
    // applies to the rows it leaves, not to the unbounded ranking input.
    let matched = match bound {
        Some((start, length)) => {
            let available = solutions.len().saturating_sub(start);
            length.map_or(available, |length| length.min(available))
        }
        None => solutions.len(),
    };
    if matched > MAX_LIMIT {
        return Err(QueryError::new(
            QueryErrorKind::OverLimit,
            format!(
                "query matches more than the row cap of {MAX_LIMIT}; refusing to drop the rows past it"
            ),
            Some(format!(
                "add LIMIT {MAX_LIMIT} or fewer to choose a bound, or narrow the pattern with a FILTER"
            )),
        ));
    }

    let hierarchy = ranking::Hierarchy::from_quads(&data);
    let mut ranked = Vec::new();
    for solution in solutions {
        let specificity = ranking::specificity(&solution.support, &hierarchy);
        let (citation, citations, asserted_at, stale, not_yet_valid) =
            cite(&solution.support, &data, &provenance, assertions, read_time)?;
        let key = ranking::RankKey {
            current: ranking::is_current(&citation.validity, read_time),
            asserted_at,
            specificity,
        };
        ranked.push((
            Row {
                stale,
                not_yet_valid,
                bindings: solution.bindings.into_iter().collect(),
                citation,
                citations,
            },
            key,
        ));
    }
    if !ordered {
        ranked.sort_by(|(row, key), (other, other_key)| {
            ranking::compare(key, other_key).then_with(|| row_key(row).cmp(&row_key(other)))
        });
    }
    let (start, length) = bound.unwrap_or((0, None));
    let rows = ranked
        .into_iter()
        .skip(start)
        .take(length.unwrap_or(usize::MAX))
        .map(|(row, _)| row)
        .collect();
    Ok(QueryResult {
        rows,
        undeclared_terms: undeclared,
    })
}

/// The final total tiebreak: the rendered bindings, never a score.
fn row_key(row: &Row) -> Vec<(String, (u8, String))> {
    row.bindings
        .iter()
        .map(|(name, term)| (name.clone(), term_key(term)))
        .collect()
}

pub(crate) fn store_error(error: StoreError) -> QueryError {
    QueryError::new(QueryErrorKind::Store, error.to_string(), None)
}

pub(crate) struct Declarations {
    pub(crate) classes: HashSet<String>,
    pub(crate) properties: HashSet<String>,
    /// `rdfs:range` per declared predicate, so a write can refuse a literal where the pack says
    /// a class belongs. Only named-node ranges are kept.
    pub(crate) ranges: HashMap<String, HashSet<String>>,
}

pub(crate) fn declarations(quads: &[Quad]) -> Declarations {
    let mut classes = HashSet::new();
    let mut properties = HashSet::new();
    let mut ranges: HashMap<String, HashSet<String>> = HashMap::new();
    for quad in quads {
        if is_service_graph(quad) {
            continue;
        }
        if quad.predicate.as_str() == RDFS_RANGE
            && let (Some(predicate), Term::NamedNode(range)) =
                (named_subject(&quad.subject), &quad.object)
        {
            ranges
                .entry(predicate.to_owned())
                .or_default()
                .insert(range.as_str().to_owned());
            continue;
        }
        if quad.predicate.as_str() != RDF_TYPE {
            continue;
        }
        let Term::NamedNode(kind) = &quad.object else {
            continue;
        };
        let Some(subject) = named_subject(&quad.subject) else {
            continue;
        };
        match kind.as_str() {
            RDFS_CLASS | OWL_CLASS => {
                classes.insert(subject.to_owned());
            }
            RDF_PROPERTY
            | OWL_OBJECT_PROPERTY
            | OWL_DATATYPE_PROPERTY
            | OWL_ANNOTATION_PROPERTY
            | OWL_FUNCTIONAL_PROPERTY
            | OWL_INVERSE_FUNCTIONAL_PROPERTY
            | OWL_TRANSITIVE_PROPERTY
            | OWL_SYMMETRIC_PROPERTY => {
                properties.insert(subject.to_owned());
            }
            _ => {}
        }
    }
    // Service vocabulary is declared by the service, not by the installed pack (ADR-0005).
    classes.extend(SERVICE_CLASSES.iter().map(|term| (*term).to_owned()));
    properties.extend(SERVICE_PROPERTIES.iter().map(|term| (*term).to_owned()));
    Declarations {
        classes,
        properties,
        ranges,
    }
}

pub(crate) fn is_builtin(iri: &str) -> bool {
    [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
        "http://www.w3.org/2002/07/owl#",
        "http://www.w3.org/2001/XMLSchema#",
    ]
    .iter()
    .any(|prefix| iri.starts_with(prefix))
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

/// True when the query carries an explicit `ORDER BY` at its solution-modifier level.
fn has_order_by(pattern: &al::GraphPattern) -> bool {
    match pattern {
        al::GraphPattern::OrderBy { .. } => true,
        al::GraphPattern::Slice { inner, .. }
        | al::GraphPattern::Project { inner, .. }
        | al::GraphPattern::Distinct { inner }
        | al::GraphPattern::Reduced { inner } => has_order_by(inner),
        _ => false,
    }
}

fn eval_pattern(pattern: &al::GraphPattern, data: &[Quad]) -> Vec<Solution> {
    match pattern {
        al::GraphPattern::Bgp { patterns } => eval_bgp(patterns, data),
        al::GraphPattern::Path {
            subject,
            path,
            object,
        } => eval_path(subject, path, object, data),
        al::GraphPattern::Join { left, right } => {
            let left = eval_pattern(left, data);
            let right = eval_pattern(right, data);
            join(left, right)
        }
        al::GraphPattern::LeftJoin {
            left,
            right,
            expression,
        } => {
            let left = eval_pattern(left, data);
            let right = eval_pattern(right, data);
            let mut out = Vec::new();
            for solution in left {
                let mut matched = false;
                for candidate in &right {
                    let Some(merged) = merge(&solution, candidate) else {
                        continue;
                    };
                    if expression
                        .as_ref()
                        .is_none_or(|expression| eval_bool(expression, &merged.bindings))
                    {
                        out.push(merged);
                        matched = true;
                    }
                }
                if !matched {
                    out.push(solution);
                }
            }
            out
        }
        al::GraphPattern::Minus { left, right } => {
            let left = eval_pattern(left, data);
            let right = eval_pattern(right, data);
            // SPARQL MINUS: drop a left solution when a right solution is compatible with it and
            // the two share at least one variable (a disjoint pattern removes nothing).
            left.into_iter()
                .filter(|solution| {
                    !right
                        .iter()
                        .any(|candidate| minus_removes(solution, candidate))
                })
                .collect()
        }
        al::GraphPattern::Filter { expr, inner } => eval_pattern(inner, data)
            .into_iter()
            .filter(|solution| eval_bool(expr, &solution.bindings))
            .collect(),
        al::GraphPattern::Union { left, right } => {
            let mut out = eval_pattern(left, data);
            out.extend(eval_pattern(right, data));
            out
        }
        al::GraphPattern::Project { inner, variables } => {
            let keep: HashSet<&str> = variables.iter().map(st::Variable::as_str).collect();
            eval_pattern(inner, data)
                .into_iter()
                .map(|mut solution| {
                    solution
                        .bindings
                        .retain(|name, _| keep.contains(name.as_str()));
                    solution
                })
                .collect()
        }
        al::GraphPattern::OrderBy { inner, expression } => {
            let mut solutions = eval_pattern(inner, data);
            solutions.sort_by(|left, right| compare_solutions(left, right, expression));
            solutions
        }
        al::GraphPattern::Slice {
            inner,
            start,
            length,
        } => eval_pattern(inner, data)
            .into_iter()
            .skip(*start)
            .take(length.unwrap_or(usize::MAX))
            .collect(),
        _ => Vec::new(),
    }
}

fn eval_bgp(patterns: &[st::TriplePattern], data: &[Quad]) -> Vec<Solution> {
    let mut solutions = vec![Solution::default()];
    for pattern in patterns {
        let mut next = Vec::new();
        for solution in &solutions {
            for quad in data {
                if let Some(matched) = match_triple(pattern, solution, quad) {
                    next.push(matched);
                }
            }
        }
        solutions = next;
    }
    solutions
}

fn match_triple(pattern: &st::TriplePattern, solution: &Solution, quad: &Quad) -> Option<Solution> {
    let mut out = solution.clone();
    out = match_term_pattern(&pattern.subject, &Term::from(quad.subject.clone()), out)?;
    out = match_predicate(
        &pattern.predicate,
        &Term::NamedNode(quad.predicate.clone()),
        out,
    )?;
    out = match_term_pattern(&pattern.object, &quad.object, out)?;
    if !out.support.contains(quad) {
        out.support.push(quad.clone());
    }
    Some(out)
}

fn match_term_pattern(
    pattern: &st::TermPattern,
    value: &Term,
    solution: Solution,
) -> Option<Solution> {
    match pattern {
        st::TermPattern::Variable(variable) => bind(solution, variable, value),
        st::TermPattern::NamedNode(node) => {
            (value == &Term::NamedNode(node.clone())).then_some(solution)
        }
        st::TermPattern::BlankNode(node) => {
            // A blank node in a query pattern is an existential variable (SPARQL §4.1.4).
            bind_name(solution, &format!("_:bn:{}", node.as_str()), value)
        }
        st::TermPattern::Literal(literal) => {
            (value == &Term::Literal(literal.clone())).then_some(solution)
        }
    }
}

fn match_predicate(
    pattern: &st::NamedNodePattern,
    value: &Term,
    solution: Solution,
) -> Option<Solution> {
    match pattern {
        st::NamedNodePattern::Variable(variable) => bind(solution, variable, value),
        st::NamedNodePattern::NamedNode(node) => {
            (value == &Term::NamedNode(node.clone())).then_some(solution)
        }
    }
}

fn bind(solution: Solution, variable: &st::Variable, value: &Term) -> Option<Solution> {
    bind_name(solution, variable.as_str(), value)
}

fn bind_name(solution: Solution, name: &str, value: &Term) -> Option<Solution> {
    if let Some(existing) = solution.bindings.get(name) {
        return (existing == value).then_some(solution);
    }
    let mut out = solution;
    out.bindings.insert(name.to_owned(), value.clone());
    Some(out)
}

fn merge(left: &Solution, right: &Solution) -> Option<Solution> {
    let mut out = left.clone();
    for (name, value) in &right.bindings {
        if let Some(existing) = out.bindings.get(name) {
            if existing != value {
                return None;
            }
        } else {
            out.bindings.insert(name.clone(), value.clone());
        }
    }
    for quad in &right.support {
        if !out.support.contains(quad) {
            out.support.push(quad.clone());
        }
    }
    Some(out)
}

fn join(left: Vec<Solution>, right: Vec<Solution>) -> Vec<Solution> {
    let mut out = Vec::new();
    for left in &left {
        for right in &right {
            if let Some(merged) = merge(left, right) {
                out.push(merged);
            }
        }
    }
    out
}

fn eval_path(
    subject: &st::TermPattern,
    path: &al::PropertyPathExpression,
    object: &st::TermPattern,
    data: &[Quad],
) -> Vec<Solution> {
    let mut pairs = path_pairs(path, data);
    pairs.dedup_by(|left, right| left.0 == right.0 && left.1 == right.1);

    let mut out = Vec::new();
    for (from, to, mut support) in pairs {
        let mut solution = Solution::default();
        let Some(next) = match_term_pattern(subject, &from, solution) else {
            continue;
        };
        solution = next;
        let Some(mut solution) = match_term_pattern(object, &to, solution) else {
            continue;
        };
        if support.is_empty() {
            support = incident(data, &from);
        }
        for quad in support {
            if !solution.support.contains(&quad) {
                solution.support.push(quad);
            }
        }
        out.push(solution);
    }
    out
}

fn path_pairs(path: &al::PropertyPathExpression, data: &[Quad]) -> Vec<(Term, Term, Vec<Quad>)> {
    match path {
        al::PropertyPathExpression::NamedNode(predicate) => data
            .iter()
            .filter(|quad| &quad.predicate == predicate)
            .map(|quad| {
                (
                    Term::from(quad.subject.clone()),
                    quad.object.clone(),
                    vec![quad.clone()],
                )
            })
            .collect(),
        al::PropertyPathExpression::Reverse(inner) => path_pairs(inner, data)
            .into_iter()
            .map(|(from, to, support)| (to, from, support))
            .collect(),
        al::PropertyPathExpression::Sequence(left, right) => {
            let left = path_pairs(left, data);
            let right = path_pairs(right, data);
            let mut out = Vec::new();
            for (from, middle, left_support) in &left {
                for (middle2, to, right_support) in &right {
                    if middle != middle2 {
                        continue;
                    }
                    let mut support = left_support.clone();
                    for quad in right_support {
                        if !support.contains(quad) {
                            support.push(quad.clone());
                        }
                    }
                    out.push((from.clone(), to.clone(), support));
                }
            }
            out
        }
        al::PropertyPathExpression::Alternative(left, right) => {
            let mut out = path_pairs(left, data);
            out.extend(path_pairs(right, data));
            out
        }
        al::PropertyPathExpression::ZeroOrMore(inner) => closure(inner, data, true),
        al::PropertyPathExpression::OneOrMore(inner) => closure(inner, data, false),
        al::PropertyPathExpression::ZeroOrOne(_)
        | al::PropertyPathExpression::NegatedPropertySet(_) => Vec::new(),
    }
}

fn closure(
    inner: &al::PropertyPathExpression,
    data: &[Quad],
    include_zero: bool,
) -> Vec<(Term, Term, Vec<Quad>)> {
    let edges = path_pairs(inner, data);
    let mut nodes = Vec::new();
    for (from, to, _) in &edges {
        for node in [from, to] {
            if !nodes.contains(node) {
                nodes.push(node.clone());
            }
        }
    }
    if include_zero {
        for quad in data {
            for node in [Term::from(quad.subject.clone()), quad.object.clone()] {
                if !nodes.contains(&node) {
                    nodes.push(node);
                }
            }
        }
    }

    let mut out = Vec::new();
    for node in nodes {
        if include_zero {
            out.push((node.clone(), node.clone(), Vec::new()));
        }
        let mut queue: Vec<(Term, Vec<Quad>)> = Vec::new();
        for (from, to, support) in &edges {
            if from == &node {
                queue.push((to.clone(), support.clone()));
            }
        }
        let mut visited: Vec<Term> = Vec::new();
        let mut index = 0;
        while index < queue.len() {
            let (current, support) = queue[index].clone();
            index += 1;
            if visited.contains(&current) {
                continue;
            }
            visited.push(current.clone());
            out.push((node.clone(), current.clone(), support.clone()));
            for (from, to, edge_support) in &edges {
                if from != &current || visited.contains(to) {
                    continue;
                }
                let mut next_support = support.clone();
                for quad in edge_support {
                    if !next_support.contains(quad) {
                        next_support.push(quad.clone());
                    }
                }
                queue.push((to.clone(), next_support));
            }
        }
    }
    out
}

fn incident(data: &[Quad], node: &Term) -> Vec<Quad> {
    data.iter()
        .filter(|quad| &Term::from(quad.subject.clone()) == node || &quad.object == node)
        .cloned()
        .collect()
}

fn compare_solutions(
    left: &Solution,
    right: &Solution,
    order: &[al::OrderExpression],
) -> std::cmp::Ordering {
    for expression in order {
        let (expression, descending) = match expression {
            al::OrderExpression::Asc(expression) => (expression, false),
            al::OrderExpression::Desc(expression) => (expression, true),
        };
        let left = eval_value(expression, &left.bindings);
        let right = eval_value(expression, &right.bindings);
        let ordering = match (&left, &right) {
            (Some(left), Some(right)) => compare_terms(left, right),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        let ordering = if descending {
            ordering.reverse()
        } else {
            ordering
        };
        if ordering != std::cmp::Ordering::Equal {
            return ordering;
        }
    }
    std::cmp::Ordering::Equal
}

fn compare_terms(left: &Term, right: &Term) -> std::cmp::Ordering {
    term_key(left).cmp(&term_key(right))
}

fn term_key(term: &Term) -> (u8, String) {
    match term {
        Term::NamedNode(node) => (0, node.as_str().to_owned()),
        Term::BlankNode(node) => (1, node.as_str().to_owned()),
        Term::Literal(literal) => (2, literal.value().to_owned()),
    }
}

/// Whether a MINUS right-hand solution removes the left-hand one: compatible on every shared
/// variable, and sharing at least one (SPARQL 1.1 §8.3.4: disjoint domains remove nothing).
fn minus_removes(left: &Solution, right: &Solution) -> bool {
    let mut shared = false;
    for (variable, term) in &right.bindings {
        if let Some(left_term) = left.bindings.get(variable) {
            if left_term != term {
                return false;
            }
            shared = true;
        }
    }
    shared
}

fn eval_bool(expression: &al::Expression, bindings: &BTreeMap<String, Term>) -> bool {
    match expression {
        al::Expression::And(left, right) => eval_bool(left, bindings) && eval_bool(right, bindings),
        al::Expression::Or(left, right) => eval_bool(left, bindings) || eval_bool(right, bindings),
        al::Expression::Not(inner) => !eval_bool(inner, bindings),
        al::Expression::Equal(left, right) | al::Expression::SameTerm(left, right) => {
            matches!(
                (eval_value(left, bindings), eval_value(right, bindings)),
                (Some(left), Some(right)) if left == right
            )
        }
        al::Expression::FunctionCall(function, args) if args.len() == 2 => match function {
            al::Function::StrStarts => {
                string_match(&args[0], &args[1], bindings, |value, prefix| {
                    value.starts_with(prefix)
                })
            }
            al::Function::StrEnds => string_match(&args[0], &args[1], bindings, |value, suffix| {
                value.ends_with(suffix)
            }),
            al::Function::Contains => {
                string_match(&args[0], &args[1], bindings, |value, needle| {
                    value.contains(needle)
                })
            }
            _ => false,
        },
        al::Expression::Bound(variable) => bindings.contains_key(variable.as_str()),
        al::Expression::Variable(_) | al::Expression::NamedNode(_) | al::Expression::Literal(_) => {
            eval_value(expression, bindings)
                .as_ref()
                .is_some_and(effective_boolean_value)
        }
        _ => false,
    }
}

/// `STRSTARTS`/`STRENDS`/`CONTAINS` over string literals (simple or `xsd:string`). A non-string
/// argument is a type error, which makes the FILTER false, as SPARQL specifies.
fn string_match(
    left: &al::Expression,
    right: &al::Expression,
    bindings: &BTreeMap<String, Term>,
    test: impl Fn(&str, &str) -> bool,
) -> bool {
    match (string_value(left, bindings), string_value(right, bindings)) {
        (Some(left), Some(right)) => test(&left, &right),
        _ => false,
    }
}

fn string_value(expression: &al::Expression, bindings: &BTreeMap<String, Term>) -> Option<String> {
    match eval_value(expression, bindings) {
        Some(Term::Literal(literal)) if literal.datatype().as_str() == XSD_STRING => {
            Some(literal.value().to_owned())
        }
        _ => None,
    }
}

fn eval_value(expression: &al::Expression, bindings: &BTreeMap<String, Term>) -> Option<Term> {
    match expression {
        al::Expression::Variable(variable) => bindings.get(variable.as_str()).cloned(),
        al::Expression::NamedNode(node) => Some(Term::NamedNode(node.clone())),
        al::Expression::Literal(literal) => Some(Term::Literal(literal.clone())),
        _ => None,
    }
}

fn effective_boolean_value(term: &Term) -> bool {
    match term {
        Term::Literal(literal) => {
            let value = literal.value();
            !(value.is_empty()
                || value.eq_ignore_ascii_case("false")
                || value == "0"
                || value == "0.0")
        }
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// Citations
// ---------------------------------------------------------------------------

/// Per-assertion fold state at the read time: `(current, latest entry commit order)`. An
/// assertion absent from the map has no dated entry (a hand-written record) and is treated as
/// current.
pub(crate) type AssertionStatus = HashMap<String, (bool, u64)>;

/// Every recorded assertion's state, by IRI. An IRI absent from this map is a hand-written record
/// with no dated entry, which `citation_for` treats as current: that is why a pinned view lists a
/// later commit's record as not-current instead of leaving it out (#92 review).
fn assertion_status(folded: &[transform::FoldedAssertion]) -> AssertionStatus {
    folded
        .iter()
        .map(|assertion| (assertion.iri.clone(), (assertion.current, assertion.order)))
        .collect()
}

/// The row's selected citation, every distinct `(graph, extractionTrust)` its support needs, the
/// selected assertion's creation time, and whether any citable support citation has lapsed.
/// Selection is the first support quad the store can cite; the split is the same one `describe`
/// makes (ADR-0005 item 5). The lapsed flag is folded over every citable support citation before
/// that split, so a current citation sorting first cannot hide a lapsed one behind it.
/// One row's citation: the primary citation, one per `(graph, extractionTrust)`, the assert
/// time, whether any support is out of its validity window, and whether every out-of-window
/// support is still future.
type Cited = (Citation, Vec<Citation>, Option<String>, bool, bool);

fn cite(
    support: &[Quad],
    data: &[Quad],
    provenance: &[Quad],
    assertions: &AssertionStatus,
    read_time: &str,
) -> Result<Cited, QueryError> {
    let mut support = support.to_vec();
    if support.is_empty() {
        support = data.to_vec();
    }
    support.sort_by_key(quad_key);
    let mut first_error = None;
    let mut found: Vec<Citation> = Vec::new();
    let mut asserted_at = None;
    let mut stale = false;
    let mut any_future = false;
    let mut any_lapsed = false;
    let canonical_read = crate::model::canonical_instant(read_time);
    for quad in &support {
        match citation_with_time(quad, provenance, assertions) {
            Ok((citation, time)) => {
                stale |= !ranking::is_current(&citation.validity, read_time);
                any_future |= citation
                    .validity
                    .from
                    .as_deref()
                    .is_some_and(|from| crate::model::canonical_instant(from) > canonical_read);
                any_lapsed |= citation
                    .validity
                    .to
                    .as_deref()
                    .is_some_and(|to| crate::model::canonical_instant(to) <= canonical_read);
                if found.is_empty() {
                    asserted_at = time;
                }
                if !found.iter().any(|existing| {
                    existing.graph == citation.graph
                        && existing.extraction_trust == citation.extraction_trust
                }) {
                    found.push(citation);
                }
            }
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }
    let Some(primary) = found.first().cloned() else {
        return Err(first_error.unwrap_or_else(|| {
            QueryError::new(
                QueryErrorKind::Uncited,
                "row has no store quad to cite",
                None,
            )
        }));
    };
    // "Not yet valid" is a label for a row whose every out-of-window support is still future;
    // a lapsed support wins the wording, exactly as it decides `stale`.
    let not_yet_valid = any_future && !any_lapsed;
    Ok((primary, found, asserted_at, stale, not_yet_valid))
}

/// #86: every attached graph that carries data must be citable — a pack binding or a current
/// per-quad assertion — before evaluation, so an attach-scoped read refuses a graph it could not
/// cite instead of quietly answering from the rest. The default graph keeps its established
/// row-level uncited refusal, so a single-graph store behaves exactly as before.
pub(crate) fn ensure_scope_citable(
    scope: &Scope,
    data: &[Quad],
    provenance: &[Quad],
    assertions: &AssertionStatus,
) -> Result<(), QueryError> {
    for graph in scope.graphs() {
        if graph == DEFAULT_GRAPH {
            continue;
        }
        let citable = data
            .iter()
            .filter(|quad| graph_text(&quad.graph_name) == *graph)
            .any(|quad| citation_for(quad, provenance, assertions).is_ok());
        let has_data = data
            .iter()
            .any(|quad| graph_text(&quad.graph_name) == *graph);
        if has_data && !citable {
            return Err(QueryError::new(
                QueryErrorKind::Uncited,
                format!(
                    "attached graph <{graph}> has data that cannot be cited: no pack binding in \
                     <{PROVENANCE_GRAPH}> and no current per-quad assertion"
                ),
                Some(
                    "attach only a graph with a pack binding or a current per-quad assertion, \
                     or write it through transform"
                        .into(),
                ),
            ));
        }
    }
    Ok(())
}

pub(crate) fn citation_for(
    quad: &Quad,
    provenance: &[Quad],
    assertions: &AssertionStatus,
) -> Result<Citation, QueryError> {
    citation_with_time(quad, provenance, assertions).map(|(citation, _)| citation)
}

fn citation_with_time(
    quad: &Quad,
    provenance: &[Quad],
    assertions: &AssertionStatus,
) -> Result<(Citation, Option<String>), QueryError> {
    let graph = graph_text(&quad.graph_name);
    let graph_term = graph_as_term(&quad.graph_name);

    let subject_term = Term::from(quad.subject.clone());
    let predicate_term = Term::NamedNode(quad.predicate.clone());
    // Only assertions current at the read time may cite. Among those, the latest validity wins,
    // ties by the entry's commit order; the IRI is only a last-resort determinism tiebreak.
    let mut selected: Option<(&str, u64, String, Validity)> = None;
    for statement in provenance
        .iter()
        .filter(|candidate| {
            candidate.predicate.as_str() == RDF_TYPE
                && matches!(&candidate.object, Term::NamedNode(kind) if kind.as_str() == RDF_STATEMENT)
        })
        .filter_map(|candidate| named_subject(&candidate.subject))
    {
        if let Some((current, _)) = assertions.get(statement)
            && !current
        {
            continue;
        }
        let statement_node = oxrdf_named(&named(statement));
        let same = provenance.iter().any(|candidate| {
            candidate.subject == statement_node.clone()
                && candidate.predicate.as_str() == RDF_SUBJECT
                && candidate.object == subject_term
        }) && provenance.iter().any(|candidate| {
            candidate.subject == statement_node.clone()
                && candidate.predicate.as_str() == RDF_PREDICATE
                && candidate.object == predicate_term
        }) && provenance.iter().any(|candidate| {
            candidate.subject == statement_node.clone()
                && candidate.predicate.as_str() == RDF_OBJECT
                && candidate.object == quad.object
        }) && provenance.iter().any(|candidate| {
            candidate.subject == statement_node.clone()
                && candidate.predicate.as_str() == DCTERMS_IS_PART_OF
                && candidate.object == graph_term
        });
        if !same {
            continue;
        }
        let assertor = provenance
            .iter()
            .find(|candidate| {
                candidate.subject == statement_node.clone()
                    && candidate.predicate.as_str() == PROV_ATTRIBUTED_TO
            })
            .and_then(|candidate| match &candidate.object {
                Term::NamedNode(node) => Some(node.as_str().to_owned()),
                _ => None,
            });
        let Some(assertor) = assertor else {
            continue;
        };
        let validity = Validity {
            from: literal_at(provenance, statement, TG_VALID_FROM),
            to: literal_at(provenance, statement, TG_VALID_TO),
        };
        let order = assertions.get(statement).map_or(0, |(_, order)| *order);
        let key = (
            validity
                .from
                .as_deref()
                .map(crate::model::canonical_instant),
            validity.to.as_deref().map(crate::model::canonical_instant),
            order,
            statement,
        );
        if selected.as_ref().is_none_or(|(existing, existing_order, _, existing_validity)| {
            (
                existing_validity
                    .from
                    .as_deref()
                    .map(crate::model::canonical_instant),
                existing_validity
                    .to
                    .as_deref()
                    .map(crate::model::canonical_instant),
                *existing_order,
                *existing,
            ) < key
        }) {
            selected = Some((statement, order, assertor, validity));
        }
    }

    let Some((statement, _, assertor, validity)) = selected else {
        // ADR-0004: with no current per-quad assertion, a graph bound to a pack cites its
        // binding at graph level. The pack entity is the only stable assertor a bulk import can
        // defend; validity is open because a pack payload carries no business truth interval
        // (the load activity records lifetime).
        let Some((pack, digest)) = pack_binding(quad, provenance)? else {
            return Err(QueryError::new(
                QueryErrorKind::Uncited,
                format!(
                    "no pack binding for graph <{graph}> in <{PROVENANCE_GRAPH}> and no current \
                     per-quad assertion"
                ),
                Some("load the graph through the pack loader before querying it".into()),
            ));
        };
        return Ok((
            Citation {
                graph: graph.clone(),
                assertor: pack,
                validity: Validity {
                    from: None,
                    to: None,
                },
                pack_digest: Some(digest),
                extraction_trust: literal_at(provenance, &graph, TG_EXTRACTION_TRUST)
                    .map_or(ExtractionTrust::Curated, |value| trust_from_literal(&value)),
            },
            None,
        ));
    };
    // A current per-quad assertion wins; the graph binding, when present, still names the
    // digest the row was loaded under. No binding means the row has no pack digest (None).
    let digest = pack_binding(quad, provenance)?.map(|(_, digest)| digest);
    let asserted_at = assertion_started_at(provenance, statement);
    Ok((
        Citation {
            graph,
            assertor,
            validity,
            pack_digest: digest,
            extraction_trust: literal_at(provenance, statement, TG_EXTRACTION_TRUST)
                .map_or(ExtractionTrust::Curated, |value| trust_from_literal(&value)),
        },
        asserted_at,
    ))
}

/// The pack binding attached to the quad's graph: `(pack IRI, digest)`, or `None` when the graph
/// has no binding. A binding that is present but malformed is still the typed `Uncited` refusal
/// (a corrupt store path).
fn pack_binding(quad: &Quad, provenance: &[Quad]) -> Result<Option<(String, String)>, QueryError> {
    let graph = graph_text(&quad.graph_name);
    let derived = provenance.iter().find(|candidate| {
        candidate.subject == graph_subject(&quad.graph_name)
            && candidate.predicate.as_str() == PROV_DERIVED_FROM
    });
    let Some(derived) = derived else {
        return Ok(None);
    };
    let Term::NamedNode(pack) = &derived.object else {
        return Err(QueryError::new(
            QueryErrorKind::Uncited,
            format!("pack binding for graph <{graph}> is not a pack IRI"),
            None,
        ));
    };
    let Some(hex) = pack.as_str().strip_prefix(PACK_IRI_PREFIX) else {
        return Err(QueryError::new(
            QueryErrorKind::Uncited,
            format!("pack binding for graph <{graph}> does not name <{PACK_IRI_PREFIX}…>"),
            None,
        ));
    };
    let missing = || {
        QueryError::new(
            QueryErrorKind::Uncited,
            format!("pack <{PACK_IRI_PREFIX}{hex}> has no prov:value digest"),
            None,
        )
    };
    match provenance.iter().find(|candidate| {
        candidate.subject == oxrdf_named(pack) && candidate.predicate.as_str() == PROV_VALUE
    }) {
        Some(candidate) => match &candidate.object {
            Term::Literal(literal) => {
                Ok(Some((pack.as_str().to_owned(), literal.value().to_owned())))
            }
            _ => Err(missing()),
        },
        None => Err(missing()),
    }
}

fn trust_from_literal(value: &str) -> ExtractionTrust {
    if value == ExtractionTrust::MachineExtracted.as_str() {
        ExtractionTrust::MachineExtracted
    } else {
        ExtractionTrust::Curated
    }
}

/// The selected assertion's creation time: `prov:wasGeneratedBy` to its activity's
/// `prov:startedAtTime`. Ranking reads this; it never invents a timestamp.
fn assertion_started_at(provenance: &[Quad], statement: &str) -> Option<String> {
    let statement = oxrdf_named(&named(statement));
    let activity = provenance
        .iter()
        .find(|candidate| {
            candidate.subject == statement && candidate.predicate.as_str() == PROV_GENERATED_BY
        })
        .and_then(|candidate| match &candidate.object {
            Term::NamedNode(activity) => Some(activity.as_str().to_owned()),
            _ => None,
        })?;
    literal_at(provenance, &activity, PROV_STARTED)
}

/// The read's `T` in the RFC 3339 UTC shape the store compares (whole seconds, `Z`).
pub(crate) fn now_rfc3339() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    utc_from_unix(seconds)
}

fn utc_from_unix(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        (of_day % 3600) / 60,
        of_day % 60
    )
}

/// Howard Hinnant's days-to-civil algorithm (proleptic Gregorian, UTC).
fn civil_from_days(days: i64) -> (i64, u64, u64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 { year + 1 } else { year },
        month as u64,
        day as u64,
    )
}

fn literal_at(provenance: &[Quad], statement: &str, predicate: &str) -> Option<String> {
    provenance
        .iter()
        .find(|candidate| {
            candidate.subject == oxrdf_named(&named(statement))
                && candidate.predicate.as_str() == predicate
        })
        .and_then(|candidate| match &candidate.object {
            Term::Literal(literal) => Some(literal.value().to_owned()),
            _ => None,
        })
}

pub(crate) fn managed_quads(provenance: &[Quad]) -> HashSet<Quad> {
    #[derive(Default)]
    struct Fields {
        generated: bool,
        subject: Option<Term>,
        predicate: Option<NamedNode>,
        object: Option<Term>,
        graph: Option<GraphName>,
    }
    let mut statements: HashSet<&str> = HashSet::new();
    let mut fields: HashMap<&str, Fields> = HashMap::new();
    for quad in provenance {
        if quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(kind) if kind.as_str() == RDF_STATEMENT)
            && let Some(subject) = named_subject(&quad.subject)
        {
            statements.insert(subject);
        }
        let Some(subject) = named_subject(&quad.subject) else {
            continue;
        };
        let record = fields.entry(subject).or_default();
        match quad.predicate.as_str() {
            PROV_GENERATED_BY => record.generated = true,
            RDF_SUBJECT => record.subject = Some(quad.object.clone()),
            RDF_PREDICATE => {
                if let Term::NamedNode(predicate) = &quad.object {
                    record.predicate = Some(predicate.clone());
                }
            }
            RDF_OBJECT => record.object = Some(quad.object.clone()),
            DCTERMS_IS_PART_OF => record.graph = graph_from_term(&quad.object),
            _ => {}
        }
    }
    let mut managed = HashSet::new();
    for statement in statements {
        let Some(record) = fields.get(statement) else {
            continue;
        };
        if !record.generated {
            continue;
        }
        let (Some(subject), Some(predicate), Some(object), Some(graph)) = (
            record.subject.as_ref(),
            record.predicate.as_ref(),
            record.object.as_ref(),
            record.graph.as_ref(),
        ) else {
            continue;
        };
        let Some(subject) = node_from_term(subject) else {
            continue;
        };
        managed.insert(Quad::new(
            subject,
            predicate.clone(),
            object.clone(),
            graph.clone(),
        ));
    }
    managed
}

fn quad_key(quad: &Quad) -> (String, String, String, String) {
    (
        graph_text(&quad.graph_name),
        subject_text(&Term::from(quad.subject.clone())),
        quad.predicate.as_str().to_owned(),
        subject_text(&quad.object),
    )
}

fn subject_text(term: &Term) -> String {
    match term {
        Term::NamedNode(node) => format!("<{}>", node.as_str()),
        Term::BlankNode(node) => format!("_:{}", node.as_str()),
        Term::Literal(literal) => literal.value().to_owned(),
    }
}

pub(crate) fn graph_text(graph: &GraphName) -> String {
    match graph {
        GraphName::DefaultGraph => DEFAULT_GRAPH.to_owned(),
        GraphName::NamedNode(node) => node.as_str().to_owned(),
        GraphName::BlankNode(node) => format!("_:{}", node.as_str()),
    }
}

fn graph_subject(graph: &GraphName) -> oxrdf::NamedOrBlankNode {
    match graph {
        GraphName::DefaultGraph => oxrdf_named(&named(DEFAULT_GRAPH)),
        GraphName::NamedNode(node) => oxrdf_named(node),
        GraphName::BlankNode(node) => oxrdf::NamedOrBlankNode::BlankNode(node.clone()),
    }
}

fn graph_as_term(graph: &GraphName) -> Term {
    match graph {
        GraphName::DefaultGraph => Term::NamedNode(named(DEFAULT_GRAPH)),
        GraphName::NamedNode(node) => Term::NamedNode(node.clone()),
        GraphName::BlankNode(node) => Term::BlankNode(node.clone()),
    }
}

fn graph_from_term(term: &Term) -> Option<GraphName> {
    match term {
        Term::NamedNode(node) if node.as_str() == DEFAULT_GRAPH => Some(GraphName::DefaultGraph),
        Term::NamedNode(node) => Some(GraphName::NamedNode(node.clone())),
        Term::BlankNode(node) => Some(GraphName::BlankNode(node.clone())),
        Term::Literal(_) => None,
    }
}

fn node_from_term(term: &Term) -> Option<oxrdf::NamedOrBlankNode> {
    match term {
        Term::NamedNode(node) => Some(oxrdf_named(node)),
        Term::BlankNode(node) => Some(oxrdf::NamedOrBlankNode::BlankNode(node.clone())),
        Term::Literal(_) => None,
    }
}

fn graph_name(iri: &str) -> GraphName {
    GraphName::NamedNode(named(iri))
}

pub(crate) fn is_service_graph(quad: &Quad) -> bool {
    matches!(
        &quad.graph_name,
        GraphName::NamedNode(graph)
            if matches!(
                graph.as_str(),
                PROVENANCE_GRAPH | SHAPES_GRAPH | QUARANTINE_GRAPH
            )
    )
}

fn named(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("query vocabulary IRIs are absolute")
}

fn oxrdf_named(node: &NamedNode) -> oxrdf::NamedOrBlankNode {
    oxrdf::NamedOrBlankNode::NamedNode(node.clone())
}

fn named_subject(subject: &oxrdf::NamedOrBlankNode) -> Option<&str> {
    match subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Some(node.as_str()),
        oxrdf::NamedOrBlankNode::BlankNode(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::utc_from_unix;

    #[test]
    fn utc_read_time_matches_the_store_shape() {
        assert_eq!(utc_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_from_unix(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(utc_from_unix(1_766_000_000), "2025-12-17T19:33:20Z");
    }
}
