//! RDF model types the service exposes, so callers and tests never depend on a backend crate.
//!
//! `NamedNode`, `BlankNode`, `Literal` and `GraphName` are still `oxrdf`'s; `Quad`, `Term` and
//! `NamedOrBlankNode` are service-owned wraps because the service compares IRIs as plain strings
//! (service spec §2.1): their `Display` is the bare IRI, not Turtle's `<…>` spelling.

pub use oxrdf::{BlankNode, GraphName, Literal, NamedNode};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NamedOrBlankNode {
    NamedNode(NamedNode),
    BlankNode(BlankNode),
}

impl From<NamedNode> for NamedOrBlankNode {
    fn from(node: NamedNode) -> Self {
        Self::NamedNode(node)
    }
}

impl From<BlankNode> for NamedOrBlankNode {
    fn from(node: BlankNode) -> Self {
        Self::BlankNode(node)
    }
}

impl From<oxrdf::NamedOrBlankNode> for NamedOrBlankNode {
    fn from(node: oxrdf::NamedOrBlankNode) -> Self {
        match node {
            oxrdf::NamedOrBlankNode::NamedNode(node) => Self::NamedNode(node),
            oxrdf::NamedOrBlankNode::BlankNode(node) => Self::BlankNode(node),
        }
    }
}

impl From<NamedOrBlankNode> for oxrdf::NamedOrBlankNode {
    fn from(node: NamedOrBlankNode) -> Self {
        match node {
            NamedOrBlankNode::NamedNode(node) => Self::NamedNode(node),
            NamedOrBlankNode::BlankNode(node) => Self::BlankNode(node),
        }
    }
}

impl std::fmt::Display for NamedOrBlankNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NamedNode(node) => f.write_str(node.as_str()),
            Self::BlankNode(node) => write!(f, "_:{}", node.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Term {
    NamedNode(NamedNode),
    BlankNode(BlankNode),
    Literal(Literal),
}

impl From<NamedNode> for Term {
    fn from(node: NamedNode) -> Self {
        Self::NamedNode(node)
    }
}

impl From<BlankNode> for Term {
    fn from(node: BlankNode) -> Self {
        Self::BlankNode(node)
    }
}

impl From<Literal> for Term {
    fn from(literal: Literal) -> Self {
        Self::Literal(literal)
    }
}

impl From<oxrdf::Term> for Term {
    fn from(term: oxrdf::Term) -> Self {
        match term {
            oxrdf::Term::NamedNode(node) => Self::NamedNode(node),
            oxrdf::Term::BlankNode(node) => Self::BlankNode(node),
            oxrdf::Term::Literal(literal) => Self::Literal(literal),
        }
    }
}

impl From<Term> for oxrdf::Term {
    fn from(term: Term) -> Self {
        match term {
            Term::NamedNode(node) => Self::NamedNode(node),
            Term::BlankNode(node) => Self::BlankNode(node),
            Term::Literal(literal) => Self::Literal(literal),
        }
    }
}

impl std::fmt::Display for Term {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NamedNode(node) => f.write_str(node.as_str()),
            Self::BlankNode(node) => write!(f, "_:{}", node.as_str()),
            Self::Literal(literal) => literal.fmt(f),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Quad {
    pub subject: NamedOrBlankNode,
    pub predicate: NamedNode,
    pub object: Term,
    pub graph_name: GraphName,
}

impl Quad {
    pub fn new(
        subject: impl Into<NamedOrBlankNode>,
        predicate: impl Into<NamedNode>,
        object: impl Into<Term>,
        graph_name: impl Into<GraphName>,
    ) -> Self {
        Self {
            subject: subject.into(),
            predicate: predicate.into(),
            object: object.into(),
            graph_name: graph_name.into(),
        }
    }
}

impl From<oxrdf::Quad> for Quad {
    fn from(quad: oxrdf::Quad) -> Self {
        Self {
            subject: quad.subject.into(),
            predicate: quad.predicate,
            object: quad.object.into(),
            graph_name: quad.graph_name,
        }
    }
}

impl From<Quad> for oxrdf::Quad {
    fn from(quad: Quad) -> Self {
        Self {
            subject: quad.subject.into(),
            predicate: quad.predicate,
            object: quad.object.into(),
            graph_name: quad.graph_name,
        }
    }
}

impl std::fmt::Display for Quad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {} {} {}",
            self.subject, self.predicate, self.object, self.graph_name
        )
    }
}
