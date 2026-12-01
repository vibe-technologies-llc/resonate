use std::ops::{Deref, DerefMut};

use rusqlite::{CachedStatement, Connection, Statement};

use crate::{Error, Result, StoreOp};

pub(crate) enum Prepared<'connection> {
    Cached(CachedStatement<'connection>),
    Fresh(Statement<'connection>),
}

impl<'connection> Deref for Prepared<'connection> {
    type Target = Statement<'connection>;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Cached(statement) => statement,
            Self::Fresh(statement) => statement,
        }
    }
}

impl DerefMut for Prepared<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Cached(statement) => statement,
            Self::Fresh(statement) => statement,
        }
    }
}

pub(crate) fn placeholders(held: usize) -> String {
    vec!["?"; held].join(", ")
}

pub(crate) fn prepare_batch<'connection>(
    connection: &'connection Connection,
    at_once: usize,
    held: usize,
    sql: impl FnOnce(&str) -> String,
) -> Result<Prepared<'connection>> {
    let sql = sql(&placeholders(held));

    if held == at_once {
        connection.prepare_cached(&sql).map(Prepared::Cached)
    } else {
        connection.prepare(&sql).map(Prepared::Fresh)
    }
    .map_err(|source| Error::store(StoreOp::Prepare, source))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT_ONCE: usize = 4;

    fn the_sql(held: &str) -> String {
        format!("SELECT {held}")
    }

    #[test]
    fn a_full_batch_is_prepared_through_the_cache_and_a_shorter_one_afresh() {
        let connection = Connection::open_in_memory().unwrap();

        let full = prepare_batch(&connection, AT_ONCE, AT_ONCE, the_sql).unwrap();
        let tail = prepare_batch(&connection, AT_ONCE, AT_ONCE - 1, the_sql).unwrap();

        assert!(matches!(full, Prepared::Cached(_)));
        assert!(matches!(tail, Prepared::Fresh(_)));
    }

    #[test]
    fn placeholders_are_one_a_row_item_joined() {
        assert_eq!(placeholders(0), "");
        assert_eq!(placeholders(3), "?, ?, ?");
    }
}
