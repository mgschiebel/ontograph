//! Storage backend using the pure-Rust [`redb`] key-value store.
//!
//! It mirrors the RocksDB adapter's 9 quad indexes (3 for the default graph, 6 for named
//! graphs) written with the same binary encoding, plus the `id2str` string table and the
//! `graphs` table. Instead of column families it uses redb tables of `&[u8] -> &[u8]`.
//!
//! Writes are buffered as encoded operations and applied in a single redb write transaction,
//! so a whole SPARQL update / `Store::extend` costs one commit (and, with `Durability::Immediate`,
//! one fsync). The transaction also bumps a monotonic commit version (`head_version` in the
//! `meta` table) in the same commit, which is the substrate for R6 snapshot pinning and for the
//! transform write model (version allocation, CAS on head, unique transform id, all in one
//! commit).

use crate::model::{GraphNameRef, NamedOrBlankNodeRef, Quad, QuadRef, TermRef};
use crate::storage::binary_encoder::{
    QuadEncoding, decode_term, encode_term, encode_term_pair, encode_term_quad, encode_term_triple,
    write_gosp_quad, write_gpos_quad, write_gspo_quad, write_osp_quad, write_ospg_quad,
    write_pos_quad, write_posg_quad, write_spo_quad, write_spog_quad, write_term,
};
use crate::storage::error::StorageError;
use crate::storage::numeric_encoder::{
    Decoder, EncodedQuad, EncodedTerm, StrHash, StrLookup, insert_term,
};
use redb::{
    Database, Durability, OwnedRange, ReadTransaction, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, Table, TableDefinition, WriteTransaction,
};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const STORAGE_FILE: &str = "store.redb";
const BATCH_SIZE: usize = 100_000;
const HEAD_VERSION_KEY: &[u8] = b"head_version";
const EMPTY: &[u8] = &[];

type Bytes = Vec<u8>;
type Def = TableDefinition<'static, &'static [u8], &'static [u8]>;

// Table ids double as indexes into TABLE_DEFS.
const ID2STR: usize = 0;
const SPOG: usize = 1;
const POSG: usize = 2;
const OSPG: usize = 3;
const GSPO: usize = 4;
const GPOS: usize = 5;
const GOSP: usize = 6;
const DSPO: usize = 7;
const DPOS: usize = 8;
const DOSP: usize = 9;
const GRAPHS: usize = 10;
const META: usize = 11;

const TABLE_DEFS: [Def; 12] = [
    TableDefinition::new("id2str"),
    TableDefinition::new("spog"),
    TableDefinition::new("posg"),
    TableDefinition::new("ospg"),
    TableDefinition::new("gspo"),
    TableDefinition::new("gpos"),
    TableDefinition::new("gosp"),
    TableDefinition::new("dspo"),
    TableDefinition::new("dpos"),
    TableDefinition::new("dosp"),
    TableDefinition::new("graphs"),
    TableDefinition::new("meta"),
];

fn other(e: impl std::fmt::Display) -> StorageError {
    StorageError::Other(Box::new(std::io::Error::other(format!("redb: {e}"))))
}

fn table_def(id: usize) -> Def {
    TABLE_DEFS[id]
}

/// One buffered mutation. `None` as a value means delete.
enum Op {
    Put(usize, Bytes, Bytes),
    Del(usize, Bytes),
    Clear(usize),
}

impl Op {
    fn table(&self) -> usize {
        match self {
            Op::Put(id, ..) | Op::Del(id, ..) | Op::Clear(id) => *id,
        }
    }
}

fn put(ops: &mut Vec<Op>, id: usize, key: impl Into<Bytes>) {
    ops.push(Op::Put(id, key.into(), Bytes::new()));
}

fn del(ops: &mut Vec<Op>, id: usize, key: impl Into<Bytes>) {
    ops.push(Op::Del(id, key.into()));
}

fn put_str(ops: &mut Vec<Op>, key: &StrHash, value: &str) {
    ops.push(Op::Put(
        ID2STR,
        key.to_be_bytes().to_vec(),
        value.as_bytes().to_vec(),
    ));
}

fn encode_terms(quad: QuadRef<'_>, encoded: &EncodedQuad, ops: &mut Vec<Op>) {
    fn term(ops: &mut Vec<Op>, term: TermRef<'_>, encoded: &EncodedTerm) {
        insert_term(term, encoded, &mut |key, value| put_str(ops, key, value));
    }
    term(ops, quad.subject.into(), &encoded.subject);
    term(ops, quad.predicate.into(), &encoded.predicate);
    term(ops, quad.object, &encoded.object);
    match encoded.graph_name {
        EncodedTerm::DefaultGraph => (),
        _ => term(ops, quad_graph_term(quad.graph_name), &encoded.graph_name),
    }
}

fn quad_graph_term<'a>(graph_name: GraphNameRef<'a>) -> TermRef<'a> {
    match graph_name {
        GraphNameRef::NamedNode(node) => node.into(),
        GraphNameRef::BlankNode(node) => node.into(),
        GraphNameRef::DefaultGraph => unreachable!("default graph has no term"),
    }
}

fn encode_put(quad_ref: QuadRef<'_>, ops: &mut Vec<Op>) {
    let encoded: EncodedQuad = quad_ref.into();
    let quad = &encoded;
    let mut buffer = Vec::new();
    if quad.graph_name.is_default_graph() {
        write_spo_quad(&mut buffer, quad);
        put(ops, DSPO, buffer.clone());
        buffer.clear();
        write_pos_quad(&mut buffer, quad);
        put(ops, DPOS, buffer.clone());
        buffer.clear();
        write_osp_quad(&mut buffer, quad);
        put(ops, DOSP, buffer.clone());
    } else {
        write_spog_quad(&mut buffer, quad);
        put(ops, SPOG, buffer.clone());
        buffer.clear();
        write_posg_quad(&mut buffer, quad);
        put(ops, POSG, buffer.clone());
        buffer.clear();
        write_ospg_quad(&mut buffer, quad);
        put(ops, OSPG, buffer.clone());
        buffer.clear();
        write_gspo_quad(&mut buffer, quad);
        put(ops, GSPO, buffer.clone());
        buffer.clear();
        write_gpos_quad(&mut buffer, quad);
        put(ops, GPOS, buffer.clone());
        buffer.clear();
        write_gosp_quad(&mut buffer, quad);
        put(ops, GOSP, buffer.clone());
        buffer.clear();
        write_term(&mut buffer, &quad.graph_name);
        put(ops, GRAPHS, buffer.clone());
    }
    encode_terms(quad_ref, &encoded, ops);
}

fn encode_delete(quad: &EncodedQuad, ops: &mut Vec<Op>) {
    let mut buffer = Vec::new();
    if quad.graph_name.is_default_graph() {
        write_spo_quad(&mut buffer, quad);
        del(ops, DSPO, buffer.clone());
        buffer.clear();
        write_pos_quad(&mut buffer, quad);
        del(ops, DPOS, buffer.clone());
        buffer.clear();
        write_osp_quad(&mut buffer, quad);
        del(ops, DOSP, buffer.clone());
    } else {
        write_spog_quad(&mut buffer, quad);
        del(ops, SPOG, buffer.clone());
        buffer.clear();
        write_posg_quad(&mut buffer, quad);
        del(ops, POSG, buffer.clone());
        buffer.clear();
        write_ospg_quad(&mut buffer, quad);
        del(ops, OSPG, buffer.clone());
        buffer.clear();
        write_gspo_quad(&mut buffer, quad);
        del(ops, GSPO, buffer.clone());
        buffer.clear();
        write_gpos_quad(&mut buffer, quad);
        del(ops, GPOS, buffer.clone());
        buffer.clear();
        write_gosp_quad(&mut buffer, quad);
        del(ops, GOSP, buffer.clone());
    }
}

fn encode_named_graph(graph_name: NamedOrBlankNodeRef<'_>, ops: &mut Vec<Op>) {
    let encoded: EncodedTerm = graph_name.into();
    let mut buffer = Vec::new();
    write_term(&mut buffer, &encoded);
    put(ops, GRAPHS, buffer);
    insert_term(graph_name.into(), &encoded, &mut |key, value| {
        put_str(ops, key, value)
    });
}

/// Applies the operations, opening each touched table once. Order within a table is preserved;
/// order across tables is irrelevant because every operation targets exactly one table.
fn apply_ops(txn: &WriteTransaction, ops: &[Op]) -> Result<(), StorageError> {
    // A bulk load rewrites the same term strings many times; only the last write per key matters.
    let mut skip = vec![false; ops.len()];
    let mut seen = std::collections::HashSet::new();
    for (i, op) in ops.iter().enumerate().rev() {
        if let Op::Put(ID2STR, key, _) = op
            && !seen.insert(key.as_slice())
        {
            skip[i] = true;
        }
    }
    let mut by_table: Vec<Vec<usize>> = vec![Vec::new(); TABLE_DEFS.len()];
    for (i, op) in ops.iter().enumerate() {
        if !skip[i] {
            by_table[op.table()].push(i);
        }
    }
    for (id, indexes) in by_table.iter().enumerate() {
        if indexes.is_empty() {
            continue;
        }
        let mut table = txn.open_table(table_def(id)).map_err(other)?;
        for &i in indexes {
            match &ops[i] {
                Op::Put(_, key, value) => {
                    table
                        .insert(key.as_slice(), value.as_slice())
                        .map_err(other)?;
                }
                Op::Del(_, key) => {
                    table.remove(key.as_slice()).map_err(other)?;
                }
                Op::Clear(_) => {
                    table.retain(|_, _| false).map_err(other)?;
                }
            }
        }
    }
    Ok(())
}

fn read_head(meta: &mut Table<'_, &'static [u8], &'static [u8]>) -> u64 {
    match meta.get(HEAD_VERSION_KEY) {
        Ok(Some(v)) if v.value().len() == 8 => {
            u64::from_be_bytes(v.value().try_into().expect("checked length"))
        }
        _ => 0,
    }
}

/// Low level storage primitives.
#[derive(Clone)]
pub struct RedbStorage {
    db: Arc<Database>,
    durability: Durability,
}

impl RedbStorage {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        Self::open_with_durability(path, Durability::Immediate)
    }

    pub fn open_with_durability(
        path: &Path,
        durability: Durability,
    ) -> Result<Self, StorageError> {
        std::fs::create_dir_all(path)?;
        let file: PathBuf = path.join(STORAGE_FILE);
        let db = Database::create(&file).map_err(other)?;
        let storage = Self {
            db: Arc::new(db),
            durability,
        };
        // Ensure every table and the head version exist: redb does not create tables on open.
        let mut txn = storage.db.begin_write().map_err(other)?;
        {
            for def in TABLE_DEFS {
                txn.open_table(def).map_err(other)?;
            }
            let mut meta = txn.open_table(table_def(META)).map_err(other)?;
            if meta.get(HEAD_VERSION_KEY).map_err(other)?.is_none() {
                meta.insert(HEAD_VERSION_KEY, 0u64.to_be_bytes().as_slice())
                    .map_err(other)?;
            }
        }
        txn.commit().map_err(other)?;
        Ok(storage)
    }

    pub fn snapshot(&self) -> RedbStorageReader<'static> {
        RedbStorageReader {
            source: match self.db.begin_read() {
                Ok(txn) => ReaderSource::Snapshot(txn),
                Err(e) => ReaderSource::Failed(e.to_string()),
            },
        }
    }

    pub fn start_transaction(&self) -> Result<RedbStorageTransaction, StorageError> {
        self.db.begin_write().map_err(other)?;
        Ok(RedbStorageTransaction {
            storage: self.clone(),
            ops: Vec::new(),
        })
    }

    pub fn start_readable_transaction(
        &self,
    ) -> Result<RedbStorageReadableTransaction, StorageError> {
        Ok(RedbStorageReadableTransaction {
            storage: self.clone(),
            txn: self.db.begin_write().map_err(other)?,
        })
    }

    pub fn flush(&self) -> Result<(), StorageError> {
        Ok(())
    }

    pub fn compact(&self) -> Result<(), StorageError> {
        Ok(())
    }

    pub fn backup(&self, _target_directory: &Path) -> Result<(), StorageError> {
        // shortcut: no online backup; a service copies the file while closed or dumps N-Quads.
        Err(StorageError::Other(
            "It is not possible to backup a redb store online, dump it instead".into(),
        ))
    }

    /// Current commit version.
    pub fn commit_version(&self) -> Result<u64, StorageError> {
        let txn = self.db.begin_read().map_err(other)?;
        read_committed_head(&txn)
    }

    /// Transform primitive: commits `add` and `retract` plus a transform record in one redb
    /// transaction.
    ///
    /// Allocates the next commit version, optionally enforces compare-and-swap on the expected
    /// head, rejects a duplicate transform id, and commits the quad changes + metadata atomically.
    /// Retractions are applied before additions, so a quad in both lists ends up present.
    /// Returns the allocated commit version.
    pub fn commit_transform(
        &self,
        add: &[Quad],
        retract: &[Quad],
        expected_head: Option<u64>,
        transform_id: &str,
    ) -> Result<u64, StorageError> {
        let mut txn = self.db.begin_write().map_err(other)?;
        let mut ops = Vec::new();
        for quad in retract {
            encode_delete(&quad.as_ref().into(), &mut ops);
        }
        for quad in add {
            encode_put(quad.as_ref(), &mut ops);
        }
        apply_ops(&txn, &ops)?;
        let id_key = format!("transform:{transform_id}");
        let head = {
            let mut meta = txn.open_table(table_def(META)).map_err(other)?;
            let head = read_head(&mut meta);
            if let Some(expected) = expected_head
                && expected != head
            {
                return Err(other(format!(
                    "commit version mismatch: expected {expected}, head is {head}"
                )));
            }
            if meta.get(id_key.as_bytes()).map_err(other)?.is_some() {
                return Err(other(format!("transform {transform_id} already applied")));
            }
            head + 1
        };
        {
            let mut meta = txn.open_table(table_def(META)).map_err(other)?;
            meta.insert(HEAD_VERSION_KEY, head.to_be_bytes().as_slice())
                .map_err(other)?;
            meta.insert(id_key.as_bytes(), EMPTY).map_err(other)?;
        }
        txn.set_durability(self.durability).map_err(other)?;
        txn.commit().map_err(other)?;
        Ok(head)
    }

    pub fn bulk_loader(&self) -> RedbStorageBulkLoader {
        RedbStorageBulkLoader {
            storage: self.clone(),
            ops: Vec::new(),
            hooks: Vec::new(),
            atomic: true,
        }
    }
}

fn read_committed_head(txn: &ReadTransaction) -> Result<u64, StorageError> {
    let meta = txn.open_table(table_def(META));
    match meta {
        Ok(table) => Ok(match table.get(HEAD_VERSION_KEY) {
            Ok(Some(v)) if v.value().len() == 8 => {
                u64::from_be_bytes(v.value().try_into().expect("checked length"))
            }
            Ok(_) | Err(_) => 0,
        }),
        Err(_) => Ok(0),
    }
}

enum ReaderSource<'a> {
    Snapshot(ReadTransaction),
    Uncommitted(&'a WriteTransaction),
    Failed(String),
}

#[must_use]
pub struct RedbStorageReader<'a> {
    source: ReaderSource<'a>,
}

impl<'a> RedbStorageReader<'a> {
    fn open(&self, id: usize) -> Result<TableRef<'a>, StorageError> {
        Ok(match &self.source {
            ReaderSource::Snapshot(txn) => {
                TableRef::Committed(txn.open_table(table_def(id)).map_err(other)?)
            }
            ReaderSource::Uncommitted(txn) => {
                let txn: &'a WriteTransaction = *txn;
                TableRef::Uncommitted(txn.open_table(table_def(id)).map_err(other)?)
            }
            ReaderSource::Failed(message) => return Err(other(message)),
        })
    }

    pub fn len(&self) -> Result<usize, StorageError> {
        Ok(self.table_len(GSPO)? + self.table_len(DSPO)?)
    }

    pub fn is_empty(&self) -> Result<bool, StorageError> {
        Ok(self.table_len(GSPO)? == 0 && self.table_len(DSPO)? == 0)
    }

    fn table_len(&self, id: usize) -> Result<usize, StorageError> {
        usize::try_from(self.open(id)?.len()?).map_err(other)
    }

    pub fn contains(&self, quad: &EncodedQuad) -> Result<bool, StorageError> {
        let mut buffer = Vec::new();
        if quad.graph_name.is_default_graph() {
            write_spo_quad(&mut buffer, quad);
            self.contains_key(DSPO, &buffer)
        } else {
            write_gspo_quad(&mut buffer, quad);
            self.contains_key(GSPO, &buffer)
        }
    }

    fn contains_key(&self, id: usize, key: &[u8]) -> Result<bool, StorageError> {
        self.open(id)?.contains(key)
    }

    fn get_value(&self, id: usize, key: &[u8]) -> Result<Option<Bytes>, StorageError> {
        self.open(id)?.get(key)
    }

    pub fn quads_for_pattern(
        &self,
        subject: Option<&EncodedTerm>,
        predicate: Option<&EncodedTerm>,
        object: Option<&EncodedTerm>,
        graph_name: Option<&EncodedTerm>,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        match subject {
            Some(subject) => match predicate {
                Some(predicate) => match object {
                    Some(object) => match graph_name {
                        Some(graph_name) => self.quads_for_subject_predicate_object_graph(
                            subject, predicate, object, graph_name,
                        ),
                        None => self.quads_for_subject_predicate_object(subject, predicate, object),
                    },
                    None => match graph_name {
                        Some(graph_name) => {
                            self.quads_for_subject_predicate_graph(subject, predicate, graph_name)
                        }
                        None => self.quads_for_subject_predicate(subject, predicate),
                    },
                },
                None => match object {
                    Some(object) => match graph_name {
                        Some(graph_name) => {
                            self.quads_for_subject_object_graph(subject, object, graph_name)
                        }
                        None => self.quads_for_subject_object(subject, object),
                    },
                    None => match graph_name {
                        Some(graph_name) => self.quads_for_subject_graph(subject, graph_name),
                        None => self.quads_for_subject(subject),
                    },
                },
            },
            None => match predicate {
                Some(predicate) => match object {
                    Some(object) => match graph_name {
                        Some(graph_name) => {
                            self.quads_for_predicate_object_graph(predicate, object, graph_name)
                        }
                        None => self.quads_for_predicate_object(predicate, object),
                    },
                    None => match graph_name {
                        Some(graph_name) => self.quads_for_predicate_graph(predicate, graph_name),
                        None => self.quads_for_predicate(predicate),
                    },
                },
                None => match object {
                    Some(object) => match graph_name {
                        Some(graph_name) => self.quads_for_object_graph(object, graph_name),
                        None => self.quads_for_object(object),
                    },
                    None => match graph_name {
                        Some(graph_name) => self.quads_for_graph(graph_name),
                        None => self.quads(),
                    },
                },
            },
        }
    }

    pub fn quads(&self) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(self.dspo_quads(&[]), self.gspo_quads(&[]))
    }

    fn quads_for_subject(&self, subject: &EncodedTerm) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dspo_quads(&encode_term(subject)),
            self.spog_quads(&encode_term(subject)),
        )
    }

    fn quads_for_subject_predicate(
        &self,
        subject: &EncodedTerm,
        predicate: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dspo_quads(&encode_term_pair(subject, predicate)),
            self.spog_quads(&encode_term_pair(subject, predicate)),
        )
    }

    fn quads_for_subject_predicate_object(
        &self,
        subject: &EncodedTerm,
        predicate: &EncodedTerm,
        object: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dspo_quads(&encode_term_triple(subject, predicate, object)),
            self.spog_quads(&encode_term_triple(subject, predicate, object)),
        )
    }

    fn quads_for_subject_object(
        &self,
        subject: &EncodedTerm,
        object: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dosp_quads(&encode_term_pair(object, subject)),
            self.ospg_quads(&encode_term_pair(object, subject)),
        )
    }

    fn quads_for_predicate(
        &self,
        predicate: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dpos_quads(&encode_term(predicate)),
            self.posg_quads(&encode_term(predicate)),
        )
    }

    fn quads_for_predicate_object(
        &self,
        predicate: &EncodedTerm,
        object: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dpos_quads(&encode_term_pair(predicate, object)),
            self.posg_quads(&encode_term_pair(predicate, object)),
        )
    }

    fn quads_for_object(&self, object: &EncodedTerm) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::pair(
            self.dosp_quads(&encode_term(object)),
            self.ospg_quads(&encode_term(object)),
        )
    }

    fn quads_for_graph(&self, graph_name: &EncodedTerm) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dspo_quads(&[])
        } else {
            self.gspo_quads(&encode_term(graph_name))
        })
    }

    fn quads_for_subject_graph(
        &self,
        subject: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dspo_quads(&encode_term(subject))
        } else {
            self.gspo_quads(&encode_term_pair(graph_name, subject))
        })
    }

    fn quads_for_subject_predicate_graph(
        &self,
        subject: &EncodedTerm,
        predicate: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dspo_quads(&encode_term_pair(subject, predicate))
        } else {
            self.gspo_quads(&encode_term_triple(graph_name, subject, predicate))
        })
    }

    fn quads_for_subject_predicate_object_graph(
        &self,
        subject: &EncodedTerm,
        predicate: &EncodedTerm,
        object: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dspo_quads(&encode_term_triple(subject, predicate, object))
        } else {
            self.gspo_quads(&encode_term_quad(graph_name, subject, predicate, object))
        })
    }

    fn quads_for_subject_object_graph(
        &self,
        subject: &EncodedTerm,
        object: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dosp_quads(&encode_term_pair(object, subject))
        } else {
            self.gosp_quads(&encode_term_triple(graph_name, object, subject))
        })
    }

    fn quads_for_predicate_graph(
        &self,
        predicate: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dpos_quads(&encode_term(predicate))
        } else {
            self.gpos_quads(&encode_term_pair(graph_name, predicate))
        })
    }

    fn quads_for_predicate_object_graph(
        &self,
        predicate: &EncodedTerm,
        object: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dpos_quads(&encode_term_pair(predicate, object))
        } else {
            self.gpos_quads(&encode_term_triple(graph_name, predicate, object))
        })
    }

    fn quads_for_object_graph(
        &self,
        object: &EncodedTerm,
        graph_name: &EncodedTerm,
    ) -> RedbChainedDecodingQuadIterator<'a> {
        RedbChainedDecodingQuadIterator::new(if graph_name.is_default_graph() {
            self.dosp_quads(&encode_term(object))
        } else {
            self.gosp_quads(&encode_term_pair(graph_name, object))
        })
    }

    pub fn named_graphs(&self) -> RedbDecodingGraphIterator<'a> {
        RedbDecodingGraphIterator {
            iter: self.scan(GRAPHS, &[]),
        }
    }

    pub fn contains_named_graph(&self, graph_name: &EncodedTerm) -> Result<bool, StorageError> {
        self.contains_key(GRAPHS, &encode_term(graph_name))
    }

    fn spog_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(SPOG, prefix, QuadEncoding::Spog)
    }

    fn posg_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(POSG, prefix, QuadEncoding::Posg)
    }

    fn ospg_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(OSPG, prefix, QuadEncoding::Ospg)
    }

    fn gspo_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(GSPO, prefix, QuadEncoding::Gspo)
    }

    fn gpos_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(GPOS, prefix, QuadEncoding::Gpos)
    }

    fn gosp_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(GOSP, prefix, QuadEncoding::Gosp)
    }

    fn dspo_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(DSPO, prefix, QuadEncoding::Dspo)
    }

    fn dpos_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(DPOS, prefix, QuadEncoding::Dpos)
    }

    fn dosp_quads(&self, prefix: &[u8]) -> RedbDecodingQuadIterator<'a> {
        self.inner_quads(DOSP, prefix, QuadEncoding::Dosp)
    }

    fn inner_quads(
        &self,
        id: usize,
        prefix: &[u8],
        encoding: QuadEncoding,
    ) -> RedbDecodingQuadIterator<'a> {
        RedbDecodingQuadIterator {
            iter: self.scan(id, prefix),
            encoding,
        }
    }

    /// Lazy prefix scan. `None` means the table could not be opened: the error surfaces on the
    /// first `next()` so the caller still gets an iterator, as the storage facade requires.
    fn scan(&self, id: usize, prefix: &[u8]) -> KeyIter<'a> {
        match self.open(id) {
            Ok(table) => match table.scan(prefix) {
                Ok(iter) => iter,
                Err(e) => KeyIter::Failed(e.to_string()),
            },
            Err(e) => KeyIter::Failed(e.to_string()),
        }
    }

    pub fn contains_str(&self, key: &StrHash) -> Result<bool, StorageError> {
        self.contains_key(ID2STR, &key.to_be_bytes())
    }

    /// Validate that all the storage invariants held in the data.
    pub fn validate(&self) -> Result<(), StorageError> {
        let dspo_size = self.dspo_quads(&[]).count();
        if dspo_size != self.dpos_quads(&[]).count() || dspo_size != self.dosp_quads(&[]).count() {
            return Err(crate::storage::CorruptionError::new(
                "Not the same number of triples in dspo, dpos and dosp",
            )
            .into());
        }
        for spo in self.dspo_quads(&[]) {
            let spo = spo?;
            self.decode_quad(&spo)?;
            if !self.contains_key(DPOS, &encode_term_triple(&spo.predicate, &spo.object, &spo.subject))?
            {
                return Err(crate::storage::CorruptionError::new("Quad in dspo and not in dpos").into());
            }
            if !self.contains_key(DOSP, &encode_term_triple(&spo.object, &spo.subject, &spo.predicate))?
            {
                return Err(crate::storage::CorruptionError::new("Quad in dspo and not in dosp").into());
            }
        }
        let gspo_size = self.gspo_quads(&[]).count();
        if gspo_size != self.gpos_quads(&[]).count()
            || gspo_size != self.gosp_quads(&[]).count()
            || gspo_size != self.spog_quads(&[]).count()
            || gspo_size != self.posg_quads(&[]).count()
            || gspo_size != self.ospg_quads(&[]).count()
        {
            return Err(crate::storage::CorruptionError::new(
                "Not the same number of quads in the named graph indexes",
            )
            .into());
        }
        for gspo in self.gspo_quads(&[]) {
            let gspo = gspo?;
            self.decode_quad(&gspo)?;
            let keys: [(usize, Vec<u8>); 5] = [
                (GPOS, encode_term_quad(&gspo.graph_name, &gspo.predicate, &gspo.object, &gspo.subject)),
                (GOSP, encode_term_quad(&gspo.graph_name, &gspo.object, &gspo.subject, &gspo.predicate)),
                (SPOG, encode_term_quad(&gspo.subject, &gspo.predicate, &gspo.object, &gspo.graph_name)),
                (POSG, encode_term_quad(&gspo.predicate, &gspo.object, &gspo.subject, &gspo.graph_name)),
                (OSPG, encode_term_quad(&gspo.object, &gspo.subject, &gspo.predicate, &gspo.graph_name)),
            ];
            for (id, key) in keys {
                if !self.contains_key(id, &key)? {
                    return Err(crate::storage::CorruptionError::new(
                        "Quad missing from one of the named graph indexes",
                    )
                    .into());
                }
            }
            if !self.contains_key(GRAPHS, &encode_term(&gspo.graph_name))? {
                return Err(
                    crate::storage::CorruptionError::new("Quad graph missing from graphs table")
                        .into(),
                );
            }
        }
        Ok(())
    }

    /// Commit version this reader is pinned to (`head_version` at snapshot creation).
    pub fn commit_version(&self) -> Result<u64, StorageError> {
        match &self.source {
            ReaderSource::Snapshot(txn) => read_committed_head(txn),
            ReaderSource::Uncommitted(_) => Ok(0), // not exposed inside a write transaction
            ReaderSource::Failed(message) => Err(other(message)),
        }
    }
}

enum TableRef<'a> {
    Committed(redb::ReadOnlyTable<&'static [u8], &'static [u8]>),
    Uncommitted(Table<'a, &'static [u8], &'static [u8]>),
}

impl<'a> TableRef<'a> {
    fn len(&self) -> Result<u64, StorageError> {
        match self {
            Self::Committed(t) => t.len().map_err(other),
            Self::Uncommitted(t) => t.len().map_err(other),
        }
    }

    fn contains(&self, key: &[u8]) -> Result<bool, StorageError> {
        Ok(self.get(key)?.is_some())
    }

    fn get(&self, key: &[u8]) -> Result<Option<Bytes>, StorageError> {
        let value = match self {
            Self::Committed(t) => t.get(key).map_err(other)?.map(|v| v.value().to_vec()),
            Self::Uncommitted(t) => t.get(key).map_err(other)?.map(|v| v.value().to_vec()),
        };
        Ok(value)
    }

    fn scan(self, prefix: &[u8]) -> Result<KeyIter<'a>, StorageError> {
        Ok(match self {
            Self::Committed(table) => {
                let end = prefix_end(prefix);
                let range = match &end {
                    Some(end) => {
                        table.range_owned((Bound::Included(prefix), Bound::Excluded(end.as_slice())))
                    }
                    None => {
                        table.range_owned((Bound::Included(prefix), Bound::Unbounded))
                    }
                }
                .map_err(other)?;
                KeyIter::Committed {
                    range,
                    prefix: prefix.to_vec(),
                    done: false,
                }
            }
            Self::Uncommitted(table) => KeyIter::Uncommitted {
                table,
                prefix: prefix.to_vec(),
                last: None,
                done: false,
            },
        })
    }
}

/// Exclusive upper bound of the keys starting with `prefix`, if one exists.
fn prefix_end(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    let found = end.iter_mut().rev().any(|c| {
        if *c < u8::MAX {
            *c += 1;
            true
        } else {
            false
        }
    });
    found.then_some(end)
}

/// Owned range for snapshots; for a write transaction the table handle is kept and each step
/// re-seeks from the last key (redb offers no owned range over a mutable table).
enum KeyIter<'a> {
    Committed {
        range: OwnedRange<&'static [u8], &'static [u8]>,
        prefix: Bytes,
        done: bool,
    },
    Uncommitted {
        table: Table<'a, &'static [u8], &'static [u8]>,
        prefix: Bytes,
        last: Option<Bytes>,
        done: bool,
    },
    Failed(String),
}

impl Iterator for KeyIter<'_> {
    type Item = Result<Bytes, StorageError>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Committed {
                range,
                prefix,
                done,
            } => {
                if *done {
                    return None;
                }
                match range.next() {
                    None => {
                        *done = true;
                        None
                    }
                    Some(Err(e)) => {
                        *done = true;
                        Some(Err(other(e)))
                    }
                    Some(Ok((key, _))) => {
                        let key = key.value().to_vec();
                        if !key.starts_with(prefix.as_slice()) {
                            *done = true;
                            return None;
                        }
                        Some(Ok(key))
                    }
                }
            }
            Self::Uncommitted {
                table,
                prefix,
                last,
                done,
            } => {
                if *done {
                    return None;
                }
                let lower = match last {
                    Some(last) => Bound::Excluded(last.as_slice()),
                    None => Bound::Included(prefix.as_slice()),
                };
                let key = {
                    let mut range = match table.range((lower, Bound::Unbounded)) {
                        Ok(range) => range,
                        Err(e) => {
                            *done = true;
                            return Some(Err(other(e)));
                        }
                    };
                    match range.next() {
                        None => {
                            *done = true;
                            return None;
                        }
                        Some(Err(e)) => {
                            *done = true;
                            return Some(Err(other(e)));
                        }
                        Some(Ok((key, _))) => key.value().to_vec(),
                    }
                };
                if !key.starts_with(prefix.as_slice()) {
                    *done = true;
                    return None;
                }
                *last = Some(key.clone());
                Some(Ok(key))
            }
            Self::Failed(message) => {
                let message = std::mem::take(message);
                Some(Err(other(message)))
            }
        }
    }
}

#[must_use]
pub struct RedbChainedDecodingQuadIterator<'a> {
    first: RedbDecodingQuadIterator<'a>,
    second: Option<RedbDecodingQuadIterator<'a>>,
}

impl<'a> RedbChainedDecodingQuadIterator<'a> {
    fn new(first: RedbDecodingQuadIterator<'a>) -> Self {
        Self {
            first,
            second: None,
        }
    }

    fn pair(
        first: RedbDecodingQuadIterator<'a>,
        second: RedbDecodingQuadIterator<'a>,
    ) -> Self {
        Self {
            first,
            second: Some(second),
        }
    }
}

impl Iterator for RedbChainedDecodingQuadIterator<'_> {
    type Item = Result<EncodedQuad, StorageError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(result) = self.first.next() {
            Some(result)
        } else if let Some(second) = &mut self.second {
            second.next()
        } else {
            None
        }
    }
}

struct RedbDecodingQuadIterator<'a> {
    iter: KeyIter<'a>,
    encoding: QuadEncoding,
}

impl Iterator for RedbDecodingQuadIterator<'_> {
    type Item = Result<EncodedQuad, StorageError>;

    fn next(&mut self) -> Option<Self::Item> {
        Some(
            self.iter
                .next()?
                .and_then(|buffer| self.encoding.decode(&buffer)),
        )
    }
}

#[must_use]
pub struct RedbDecodingGraphIterator<'a> {
    iter: KeyIter<'a>,
}

impl Iterator for RedbDecodingGraphIterator<'_> {
    type Item = Result<EncodedTerm, StorageError>;

    fn next(&mut self) -> Option<Self::Item> {
        Some(self.iter.next()?.and_then(|buffer| decode_term(&buffer)))
    }
}

impl StrLookup for RedbStorageReader<'_> {
    fn get_str(&self, key: &StrHash) -> Result<Option<String>, StorageError> {
        self.get_value(ID2STR, &key.to_be_bytes())?
            .map(|v| String::from_utf8(v).map_err(crate::storage::CorruptionError::new))
            .transpose()
            .map_err(Into::into)
    }
}

/// Buffered write transaction: one redb write transaction per Oxigraph transaction/commit.
pub struct RedbStorageTransaction {
    storage: RedbStorage,
    ops: Vec<Op>,
}

impl RedbStorageTransaction {
    pub fn insert(&mut self, quad: QuadRef<'_>) {
        encode_put(quad, &mut self.ops);
    }

    pub fn insert_named_graph(&mut self, graph_name: NamedOrBlankNodeRef<'_>) {
        encode_named_graph(graph_name, &mut self.ops);
    }

    pub fn remove(&mut self, quad: QuadRef<'_>) {
        encode_delete(&quad.into(), &mut self.ops);
    }

    pub fn clear_default_graph(&mut self) {
        for id in [DSPO, DPOS, DOSP] {
            self.ops.push(Op::Clear(id));
        }
    }

    pub fn clear_all_named_graphs(&mut self) {
        for id in [GSPO, GPOS, GOSP, SPOG, POSG, OSPG] {
            self.ops.push(Op::Clear(id));
        }
    }

    pub fn clear_all_graphs(&mut self) {
        self.clear_default_graph();
        self.remove_all_named_graphs();
    }

    pub fn remove_all_named_graphs(&mut self) {
        self.clear_all_named_graphs();
        self.ops.push(Op::Clear(GRAPHS));
    }

    pub fn clear(&mut self) {
        self.clear_default_graph();
        self.remove_all_named_graphs();
        // id2str is intentionally kept, like the RocksDB adapter.
    }

    pub fn commit(self) -> Result<(), StorageError> {
        let mut txn = self.storage.db.begin_write().map_err(other)?;
        apply_ops(&txn, &self.ops)?;
        let head = {
            let mut meta = txn.open_table(table_def(META)).map_err(other)?;
            read_head(&mut meta) + 1
        };
        {
            let mut meta = txn.open_table(table_def(META)).map_err(other)?;
            meta.insert(HEAD_VERSION_KEY, head.to_be_bytes().as_slice())
                .map_err(other)?;
        }
        txn.set_durability(self.storage.durability).map_err(other)?;
        txn.commit().map_err(other)?;
        Ok(())
    }
}

/// Transaction with read-your-writes, used by `Store::start_transaction`.
pub struct RedbStorageReadableTransaction {
    storage: RedbStorage,
    txn: WriteTransaction,
}

impl RedbStorageReadableTransaction {
    pub fn reader(&self) -> RedbStorageReader<'_> {
        RedbStorageReader {
            source: ReaderSource::Uncommitted(&self.txn),
        }
    }

    pub fn insert(&mut self, quad: QuadRef<'_>) {
        let mut ops = Vec::new();
        encode_put(quad, &mut ops);
        self.apply(ops);
    }

    pub fn insert_named_graph(&mut self, graph_name: NamedOrBlankNodeRef<'_>) {
        let mut ops = Vec::new();
        encode_named_graph(graph_name, &mut ops);
        self.apply(ops);
    }

    pub fn remove(&mut self, quad: QuadRef<'_>) {
        let mut ops = Vec::new();
        encode_delete(&quad.into(), &mut ops);
        self.apply(ops);
    }

    fn apply(&mut self, ops: Vec<Op>) {
        // Errors are surfaced at commit: the facade's insert/remove API is infallible.
        let _ = apply_ops(&self.txn, &ops);
    }

    pub fn clear_graph(&mut self, graph_name: GraphNameRef<'_>) -> Result<(), StorageError> {
        self.clear_encoded_graph(&graph_name.into())
    }

    fn clear_encoded_graph(&mut self, graph_name: &EncodedTerm) -> Result<(), StorageError> {
        loop {
            let quads = self
                .reader()
                .quads_for_graph(graph_name)
                .take(BATCH_SIZE)
                .collect::<Result<Vec<_>, _>>()?;
            for quad in &quads {
                let mut ops = Vec::new();
                encode_delete(quad, &mut ops);
                apply_ops(&self.txn, &ops)?;
            }
            if quads.len() < BATCH_SIZE {
                return Ok(());
            }
        }
    }

    pub fn clear_all_named_graphs(&mut self) -> Result<(), StorageError> {
        let mut offset = 0;
        loop {
            let graph_names = self
                .reader()
                .named_graphs()
                .skip(offset)
                .take(BATCH_SIZE)
                .collect::<Result<Vec<_>, _>>()?;
            for graph_name in &graph_names {
                self.clear_encoded_graph(graph_name)?;
            }
            if graph_names.len() < BATCH_SIZE {
                return Ok(());
            }
            offset += BATCH_SIZE;
        }
    }

    pub fn clear_all_graphs(&mut self) -> Result<(), StorageError> {
        self.clear_all_named_graphs()?;
        self.clear_graph(GraphNameRef::DefaultGraph)
    }

    pub fn remove_named_graph(
        &mut self,
        graph_name: NamedOrBlankNodeRef<'_>,
    ) -> Result<(), StorageError> {
        let encoded: EncodedTerm = graph_name.into();
        self.remove_encoded_named_graph(&encoded)
    }

    fn remove_encoded_named_graph(&mut self, encoded: &EncodedTerm) -> Result<(), StorageError> {
        self.clear_encoded_graph(encoded)?;
        let mut buffer = Vec::new();
        write_term(&mut buffer, encoded);
        apply_ops(&self.txn, &[Op::Del(GRAPHS, buffer)])?;
        Ok(())
    }

    pub fn remove_all_named_graphs(&mut self) -> Result<(), StorageError> {
        loop {
            let graph_names = self
                .reader()
                .named_graphs()
                .take(BATCH_SIZE)
                .collect::<Result<Vec<_>, _>>()?;
            for graph_name in &graph_names {
                self.remove_encoded_named_graph(graph_name)?;
            }
            if graph_names.len() < BATCH_SIZE {
                return Ok(());
            }
        }
    }

    pub fn clear(&mut self) -> Result<(), StorageError> {
        self.remove_all_named_graphs()?;
        self.clear_graph(GraphNameRef::DefaultGraph)
    }

    pub fn commit(mut self) -> Result<(), StorageError> {
        // The head bump is applied in the same redb commit.
        let head = {
            let mut meta = self.txn.open_table(table_def(META)).map_err(other)?;
            read_head(&mut meta) + 1
        };
        {
            let mut meta = self.txn.open_table(table_def(META)).map_err(other)?;
            meta.insert(HEAD_VERSION_KEY, head.to_be_bytes().as_slice())
                .map_err(other)?;
        }
        self.txn.set_durability(self.storage.durability).map_err(other)?;
        self.txn.commit().map_err(other)?;
        Ok(())
    }
}

#[must_use]
pub struct RedbStorageBulkLoader {
    storage: RedbStorage,
    ops: Vec<Op>,
    hooks: Vec<Box<dyn Fn(u64) + Send + Sync>>,
    atomic: bool,
}

impl RedbStorageBulkLoader {
    pub fn on_progress(mut self, callback: impl Fn(u64) + Send + Sync + 'static) -> Self {
        self.hooks.push(Box::new(callback));
        self
    }

    pub fn without_atomicity(mut self) -> Self {
        self.atomic = false;
        self
    }

    pub fn load_batch(
        &mut self,
        batch: Vec<Quad>,
        _max_num_threads: usize,
    ) -> Result<(), StorageError> {
        for quad in &batch {
            encode_put(quad.as_ref(), &mut self.ops);
        }
        for hook in &self.hooks {
            hook(batch.len() as u64);
        }
        if !self.atomic {
            let ops = std::mem::take(&mut self.ops);
            let mut txn = self.storage.db.begin_write().map_err(other)?;
            apply_ops(&txn, &ops)?;
            txn.set_durability(self.storage.durability).map_err(other)?;
            txn.commit().map_err(other)?;
        }
        Ok(())
    }

    pub fn commit(self) -> Result<(), StorageError> {
        let mut txn = self.storage.db.begin_write().map_err(other)?;
        apply_ops(&txn, &self.ops)?;
        txn.set_durability(self.storage.durability).map_err(other)?;
        txn.commit().map_err(other)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GraphName, Literal, NamedNode};

    fn quad(i: usize) -> Quad {
        Quad::new(
            NamedNode::new(format!("http://ex/t{i}")).unwrap(),
            NamedNode::new("http://ex/p").unwrap(),
            Literal::new_simple_literal("v"),
            GraphName::NamedNode(NamedNode::new("http://ex/g").unwrap()),
        )
    }

    /// G7: one redb transaction allocates a commit version, enforces CAS on the head, rejects a
    /// duplicate transform id, and commits quads + metadata atomically.
    #[test]
    fn commit_transform_axes() {
        let dir = std::env::temp_dir().join(format!("redb-transform-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = RedbStorage::open(&dir).unwrap();
        let q0 = quad(0);
        let q1 = quad(1);
        assert_eq!(storage.commit_version().unwrap(), 0);

        assert_eq!(
            storage
                .commit_transform(&[q0.clone()], &[], Some(0), "t1")
                .unwrap(),
            1
        );

        // R6: a read pins the commit version it opened at.
        let pinned = storage.snapshot();
        assert_eq!(pinned.commit_version().unwrap(), 1);

        // Stale CAS: rejected, nothing written, version unchanged.
        assert!(
            storage
                .commit_transform(&[q1.clone()], &[], Some(0), "t2")
                .is_err()
        );
        assert_eq!(storage.commit_version().unwrap(), 1);

        // Duplicate transform id: rejected, version unchanged.
        assert!(
            storage
                .commit_transform(&[q1.clone()], &[], Some(1), "t1")
                .is_err()
        );
        assert_eq!(storage.commit_version().unwrap(), 1);

        // Quads, head version and transform id land in one commit.
        assert_eq!(
            storage
                .commit_transform(&[q1.clone()], &[], Some(1), "t2")
                .unwrap(),
            2
        );
        assert_eq!(pinned.commit_version().unwrap(), 1);
        assert_eq!(pinned.len().unwrap(), 1);
        let reader = storage.snapshot();
        assert_eq!(reader.commit_version().unwrap(), 2);
        assert_eq!(reader.len().unwrap(), 2);
        assert!(reader.contains(&q0.as_ref().into()).unwrap());
        assert!(reader.contains(&q1.as_ref().into()).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
