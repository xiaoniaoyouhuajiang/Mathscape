//! Host-only gym persistence. The host supplies authenticated scope, time and
//! release/grant decisions. Never expose the byte adapter or SQL errors to IPC.
//! All filesystem I/O precedes BEGIN IMMEDIATE. A failed CAS may leave pool
//! bytes, but rolls back the object index, references and events together.

mod catalog;
mod gate;
pub use catalog::*;
pub use gate::*;
mod objects;
pub use objects::*;

use crate::{SqliteArtifactStore, SqliteStoreError};
use mathscape_gym::{ContentHash, canonical_json_sha256};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GymError {
    #[error("stale_view")]
    StaleView,
    #[error("request_conflict")]
    Conflict,
    #[error("unauthorized")]
    Denied,
    #[error("cas_miss")]
    Lost,
    #[error("budget_exhausted")]
    Budget,
    #[error("missing_or_invalid_object")]
    Object,
    #[error("invalid_gym_record")]
    Invalid,
    #[error("gym_contract")]
    Contract(#[from] mathscape_gym::GymContractError),
    #[error("gym_sql")]
    Sql(#[from] rusqlite::Error),
    #[error("gym_json")]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, GymError>;

pub struct Repository<'a> {
    db: &'a mut Connection,
    pool: &'a dyn ObjectPool,
}

impl SqliteArtifactStore {
    pub fn gym<'a>(&'a mut self, pool: &'a dyn ObjectPool) -> Repository<'a> {
        Repository {
            db: &mut self.connection,
            pool,
        }
    }
}

pub(crate) fn validate_schema(db: &Connection) -> std::result::Result<(), SqliteStoreError> {
    let ok: bool = db.query_row(
        "SELECT (SELECT foreign_keys FROM pragma_foreign_keys)
        AND EXISTS(SELECT 1 FROM schema_migrations WHERE version=41 AND name='gym_v1')",
        [],
        |r| r.get(0),
    )?;
    if !ok {
        return Err(SqliteStoreError::InvalidSchema("gym_v1"));
    }
    // Check guards too. A restored catalog missing the partial unique index
    // or an append-only trigger must not silently accept writers.
    let mut q = db.prepare("SELECT name FROM sqlite_schema WHERE name GLOB 'gym_*'")?;
    let names = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
    for line in crate::GYM_MIGRATION
        .lines()
        .filter(|l| l.starts_with("CREATE "))
    {
        if let Some(name) = line.split([' ', '(']).find(|x| x.starts_with("gym_"))
            && !names.contains(name)
        {
            return Err(SqliteStoreError::MissingSchemaObject {
                object_kind: "gym",
                name,
            });
        }
    }
    Ok(())
}

fn immediate(db: &mut Connection) -> Result<Transaction<'_>> {
    Ok(db.transaction_with_behavior(TransactionBehavior::Immediate)?)
}
fn one(n: usize) -> Result<()> {
    if n == 1 { Ok(()) } else { Err(GymError::Lost) }
}
fn check(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(GymError::Invalid) }
}
fn id(db: &Connection) -> Result<String> {
    Ok(db.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?)
}

struct Request<'a> {
    scope: &'a str,
    op: &'static str,
    key: &'a str,
    input: ContentHash,
}
impl<'a> Request<'a> {
    fn new(
        scope: &'a str,
        op: &'static str,
        key: &'a str,
        payload: impl Serialize,
    ) -> Result<Self> {
        check(!scope.is_empty() && !key.is_empty())?;
        Ok(Self {
            scope,
            op,
            key,
            input: canonical_json_sha256(&serde_json::to_value(payload)?)?,
        })
    }
    fn replay<T: DeserializeOwned>(&self, db: &Connection) -> Result<Option<T>> {
        let row=db.query_row("SELECT input_hash,result_ref FROM gym_requests WHERE scope_id=? AND operation=? AND request_id=?",params![self.scope,self.op,self.key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
        match row {
            None => Ok(None),
            Some((input, result)) if input == self.input.as_str() => {
                Ok(Some(serde_json::from_str(&result)?))
            }
            _ => Err(GymError::Conflict),
        }
    }
    fn commit<T: Serialize>(&self, tx: Transaction<'_>, result: T, now: i64) -> Result<T> {
        one(tx.execute("INSERT INTO gym_requests(scope_id,operation,request_id,input_hash,result_ref,created_ms) VALUES(?,?,?,?,?,?)",params![self.scope,self.op,self.key,self.input.as_str(),serde_json::to_string(&result)?,now])?)?;
        tx.commit()?;
        Ok(result)
    }
}

mod play;
pub use play::*;

mod runs;
pub use runs::*;

#[cfg(test)]
mod tests;
