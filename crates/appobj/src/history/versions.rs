use ibschema::DateTime;
use ibschema::Numeric;
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::names::purpose;
use ibschema::storage::{IndexId, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn, RowHandle, StoreResult, WriteTxn};
use ibschema::values::{RefId, Uuid16};
use std::ops::Bound;

use super::{column, index_from};
use crate::Application;

#[derive(Clone, Debug)]
pub(crate) struct Version {
    pub data: [u8; 20],
    pub number: i64,
    pub change: i64,
    pub date: DateTime,
    pub user: Uuid16,
    pub user_name: String,
    pub user_full_name: String,
    pub comment: String,
    pub txn: [u8; 16],
    pub node_empty: bool,
}

type Ids = Vec<([u8; 20], FieldValue)>;

type WithContent = Vec<(Version, Vec<u8>)>;

pub(crate) struct HistTables<'a> {
    settings: TableId,
    s_index: IndexId,
    latest: TableId,
    l_index: IndexId,
    l_data: usize,
    l_hid: usize,
    versions: TableId,
    v_index: IndexId,
    v: &'a TableInfo,
    v_number: usize,
    v_date: usize,
    v_change: usize,
    v_user: usize,
    v_user_name: usize,
    v_user_full_name: usize,
    v_comment: usize,
    v_txn: usize,
    v_content: usize,
    queue: TableId,
    after: TableId,
    w: Transfer<'a>,
}

struct Transfer<'a> {
    q_index: IndexId,
    q_md: usize,
    q_data: usize,
    q_pos: usize,
    q_content: usize,
    l: &'a TableInfo,
    l_md: usize,
    l_number: usize,
    l_content: usize,
    v_hid: usize,
    v_md_number: usize,
    v_node: usize,
    meta: TableId,
    m_index: IndexId,
    m_md: usize,
    m_actual: usize,
    m_number: usize,
}

pub(crate) type Moved = Vec<(FieldValue, i64)>;

impl<'a> HistTables<'a> {
    pub(crate) fn of(app: &'a Application) -> Result<HistTables<'a>, String> {
        let map = app.store().storage();
        let table = |name: &str| {
            map.table_by_name(name)
                .and_then(|t| map.try_table(t).map(|ti| (t, ti)))
                .ok_or_else(|| format!("нет таблицы {name}"))
        };
        let (settings, s) = table(purpose::DATA_HISTORY_SETTINGS)?;
        let (latest, l) = table(purpose::DATA_HISTORY_LATEST_VERSIONS)?;
        let (versions, v) = table(purpose::DATA_HISTORY_VERSIONS)?;
        let (queue, q) = table(purpose::DATA_HISTORY_QUEUE0)?;
        let (after, a) = table(purpose::DATA_HISTORY_AFTER_WRITE_QUEUE)?;
        let (meta, m) = table(purpose::DATA_HISTORY_METADATA)?;
        if [s, l, v, q, a, m].iter().any(|t| !t.separators.is_empty()) {
            return Err("разделённые таблицы истории".into());
        }
        Ok(HistTables {
            settings,
            s_index: index_from(s, column(s, "MetadataId")?)?,
            latest,
            l_index: index_from(l, column(l, "MetadataId")?)?,
            l_data: column(l, "DataId")?,
            l_hid: column(l, "HistoryDataId")?,
            versions,
            v_index: index_from(v, column(v, "HistoryDataId")?)?,
            v,
            v_number: column(v, "VersionNumber")?,
            v_date: column(v, "Date")?,
            v_change: column(v, "ChangeType")?,
            v_user: column(v, "UserId")?,
            v_user_name: column(v, "UserName")?,
            v_user_full_name: column(v, "UserFullName")?,
            v_comment: column(v, "Comment")?,
            v_txn: column(v, "Transaction")?,
            v_content: column(v, "Content")?,
            queue,
            after,
            w: Transfer {
                q_index: index_from(q, column(q, "MetadataId")?)?,
                q_md: column(q, "MetadataId")?,
                q_data: column(q, "DataId")?,
                q_pos: column(q, "Position")?,
                q_content: column(q, "Content")?,
                l,
                l_md: column(l, "MetadataId")?,
                l_number: column(l, "VersionNumber")?,
                l_content: column(l, "Content")?,
                v_hid: column(v, "HistoryDataId")?,
                v_md_number: column(v, "MetadataVersionNumber")?,
                v_node: column(v, "Node")?,
                meta,
                m_index: index_from(m, column(m, "MetadataId")?)?,
                m_md: column(m, "MetadataId")?,
                m_actual: column(m, "IsActual")?,
                m_number: column(m, "MetadataVersionNumber")?,
            },
        })
    }

    pub(crate) fn queued(&self, r: &dyn ReadTxn) -> StoreResult<Vec<(RowHandle, Row)>> {
        r.range(
            self.queue,
            self.w.q_index,
            Bound::Unbounded,
            Bound::Unbounded,
            Direction::Forward,
        )?
        .collect()
    }

    fn described_number(
        &self,
        r: &dyn ReadTxn,
        md: &FieldValue,
    ) -> StoreResult<Result<i64, String>> {
        let t = &self.w;
        let key = [md.clone()];
        let mut found = None;
        for item in r.range(
            t.meta,
            t.m_index,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )? {
            let (_, row) = item?;
            if row.get(t.m_md) != Some(md) || row.get(t.m_actual) != Some(&FieldValue::Bool(true)) {
                continue;
            }
            if found.is_some() {
                return Ok(Err(
                    "несколько актуальных описаний метаданных истории".into()
                ));
            }
            found = Some(whole(row.get(t.m_number)));
        }
        Ok(match found {
            Some(Some(n)) => Ok(n),
            Some(None) => Err("номер описания метаданных истории".into()),
            None => Err("нет актуального описания метаданных истории".into()),
        })
    }

    fn latest_of(
        &self,
        r: &dyn ReadTxn,
        md: &FieldValue,
        data: &[u8; 20],
    ) -> StoreResult<Result<Option<(RowHandle, Row)>, String>> {
        let key = [md.clone(), FieldValue::Binary(data.to_vec())];
        let mut rows = r.range(
            self.latest,
            self.l_index,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )?;
        let first = rows.next().transpose()?;
        if rows.next().transpose()?.is_some() {
            return Ok(Err("две последние версии одних данных".into()));
        }
        Ok(Ok(first))
    }

    pub(crate) fn transfer(&self, w: &mut dyn WriteTxn) -> StoreResult<Result<Moved, String>> {
        let t = &self.w;
        if r_any(&*w, self.after)? {
            return Ok(Err("очередь после записи не пуста".into()));
        }
        let rows = self.queued(&*w)?;
        let mut moved = Vec::with_capacity(rows.len());
        for (h, row) in rows {
            let (Some(md), Some(data)) = (row.get(t.q_md).cloned(), bytes20(row.get(t.q_data)))
            else {
                return Ok(Err("ключ строки очереди".into()));
            };
            if whole(row.get(t.q_pos)) != Some(1) {
                return Ok(Err("несколько строк очереди одних данных".into()));
            }
            let content = match row.get(t.q_content) {
                Some(FieldValue::Binary(b) | FieldValue::Storage(b)) => b.clone(),
                _ => return Ok(Err("содержимое строки очереди".into())),
            };
            let q = match super::content::queued(&content) {
                Ok(q) => q,
                Err(e) => return Ok(Err(e.into())),
            };
            let described = match self.described_number(&*w, &md)? {
                Ok(n) => n,
                Err(e) => return Ok(Err(e)),
            };
            let latest = match self.latest_of(&*w, &md, &data)? {
                Ok(l) => l,
                Err(e) => return Ok(Err(e)),
            };
            use super::content::Change;
            let (hid, number, version) = match (&latest, q.change) {
                (None, Change::New | Change::Changed) => (
                    FieldValue::Uuid(RefId(q.version).to_uuid()),
                    1,
                    q.tail.to_vec(),
                ),
                (None, Change::Deleted) => return Ok(Err("удаление данных без версий".into())),
                (Some(_), Change::New) => {
                    return Ok(Err("добавление данных, у которых есть версии".into()));
                }
                (Some((_, l)), change) => {
                    let (Some(hid), Some(n)) =
                        (l.get(self.l_hid).cloned(), whole(l.get(t.l_number)))
                    else {
                        return Ok(Err("последняя версия".into()));
                    };
                    let before = match l.get(t.l_content) {
                        Some(FieldValue::Binary(b) | FieldValue::Storage(b)) => b.as_slice(),
                        _ => return Ok(Err("содержимое последней версии".into())),
                    };
                    let version = if change == Change::Changed {
                        match super::content::delta(before, q.tail) {
                            Ok(d) => d,
                            Err(e) => return Ok(Err(e.into())),
                        }
                    } else {
                        if super::content::delta(before, before).is_err() {
                            return Ok(Err("удаление после удаления".into()));
                        }
                        q.tail.to_vec()
                    };
                    (hid, n.saturating_add(1), version)
                }
            };
            if q.utc_ticks % ibschema::values::TICKS_PER_SECOND != 0 {
                return Ok(Err("доля секунды во времени строки очереди".into()));
            }
            let Ok(date) = ibschema::values::datetime_from_ticks(q.utc_ticks) else {
                return Ok(Err("время строки очереди".into()));
            };
            let mut v: Row = vec![FieldValue::Null; self.v.fields.len()];
            for (at, x) in [
                (t.v_hid, hid.clone()),
                (self.v_number, FieldValue::Number(Numeric::from_i64(number))),
                (
                    t.v_md_number,
                    FieldValue::Number(Numeric::from_i64(described)),
                ),
                (self.v_date, FieldValue::Date(date)),
                (
                    self.v_change,
                    FieldValue::Number(Numeric::from_i64(q.change as i64)),
                ),
                (self.v_user, FieldValue::Uuid(RefId(q.user).to_uuid())),
                (self.v_user_name, FieldValue::String(String::new())),
                (self.v_user_full_name, FieldValue::String(String::new())),
                (self.v_comment, FieldValue::String(String::new())),
                (self.v_txn, FieldValue::Uuid(RefId(q.txn).to_uuid())),
                (t.v_node, FieldValue::Undefined),
                (self.v_content, FieldValue::Binary(version)),
            ] {
                if let Some(slot) = v.get_mut(at) {
                    *slot = x;
                }
            }
            w.insert(self.versions, &v)?;
            let tail = FieldValue::Binary(q.tail.to_vec());
            match latest {
                Some((lh, mut l)) => {
                    for (at, x) in [
                        (t.l_number, FieldValue::Number(Numeric::from_i64(number))),
                        (t.l_content, tail),
                    ] {
                        if let Some(slot) = l.get_mut(at) {
                            *slot = x;
                        }
                    }
                    w.update(self.latest, lh, &l)?;
                }
                None => {
                    let mut l: Row = vec![FieldValue::Null; t.l.fields.len()];
                    for (at, x) in [
                        (t.l_md, md.clone()),
                        (self.l_data, FieldValue::Binary(data.to_vec())),
                        (self.l_hid, hid.clone()),
                        (t.l_number, FieldValue::Number(Numeric::from_i64(number))),
                        (t.l_content, tail),
                    ] {
                        if let Some(slot) = l.get_mut(at) {
                            *slot = x;
                        }
                    }
                    w.insert(self.latest, &l)?;
                }
            }
            w.delete(self.queue, h)?;
            moved.push((hid, number));
        }
        Ok(Ok(moved))
    }

    pub(crate) fn has_settings(&self, r: &dyn ReadTxn, md: Uuid16) -> StoreResult<bool> {
        let key = [FieldValue::Uuid(md)];
        let mut rows = r.range(
            self.settings,
            self.s_index,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )?;
        Ok(rows.next().transpose()?.is_some())
    }

    pub(crate) fn queues_empty(&self, r: &dyn ReadTxn) -> StoreResult<bool> {
        for t in [self.queue, self.after] {
            if r.scan(t)?.next().transpose()?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn ids(
        &self,
        r: &dyn ReadTxn,
        md: Uuid16,
        data: Option<[u8; 20]>,
        each: &mut dyn FnMut() -> Result<(), String>,
    ) -> StoreResult<Result<Ids, String>> {
        let mut key = vec![FieldValue::Uuid(md)];
        if let Some(d) = data {
            key.push(FieldValue::Binary(d.to_vec()));
        }
        let mut found: Ids = Vec::new();
        for item in r.range(
            self.latest,
            self.l_index,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )? {
            let (_, row) = item?;
            if let Err(e) = each() {
                return Ok(Err(e));
            }
            let Some(data) = bytes20(row.get(self.l_data)) else {
                return Ok(Err("ключ данных последней версии".into()));
            };
            let Some(hid) = row.get(self.l_hid).cloned() else {
                return Ok(Err("идентификатор истории".into()));
            };
            found.push((data, hid));
        }
        Ok(Ok(found))
    }

    fn rows_of(
        &self,
        r: &dyn ReadTxn,
        hid: FieldValue,
        each: &mut dyn FnMut() -> Result<(), String>,
        f: &mut dyn FnMut(&[FieldValue]) -> Result<(), String>,
    ) -> StoreResult<Result<(), String>> {
        let key = [hid];
        for item in r.range(
            self.versions,
            self.v_index,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )? {
            let (_, row) = item?;
            if let Err(e) = each().and_then(|()| f(&row)) {
                return Ok(Err(e));
            }
        }
        Ok(Ok(()))
    }

    pub(crate) fn versions(
        &self,
        r: &dyn ReadTxn,
        md: Uuid16,
        data: Option<[u8; 20]>,
        each: &mut dyn FnMut() -> Result<(), String>,
    ) -> StoreResult<Result<Vec<Version>, String>> {
        let found = match self.ids(r, md, data, each)? {
            Ok(f) => f,
            Err(e) => return Ok(Err(e)),
        };
        let mut out = Vec::new();
        for (data, hid) in found {
            let got = self.rows_of(r, hid, each, &mut |row| {
                out.push(self.version(row, data)?);
                Ok(())
            })?;
            if let Err(e) = got {
                return Ok(Err(e));
            }
        }
        Ok(Ok(out))
    }

    pub(crate) fn contents(
        &self,
        r: &dyn ReadTxn,
        md: Uuid16,
        data: [u8; 20],
        each: &mut dyn FnMut() -> Result<(), String>,
    ) -> StoreResult<Result<WithContent, String>> {
        let found = match self.ids(r, md, Some(data), each)? {
            Ok(f) => f,
            Err(e) => return Ok(Err(e)),
        };
        let mut out = Vec::new();
        for (data, hid) in found {
            let got = self.rows_of(r, hid, each, &mut |row| {
                let content = match row.get(self.v_content) {
                    Some(FieldValue::Binary(b) | FieldValue::Storage(b)) => b.clone(),
                    _ => return Err("содержимое версии".into()),
                };
                out.push((self.version(row, data)?, content));
                Ok(())
            })?;
            if let Err(e) = got {
                return Ok(Err(e));
            }
        }
        Ok(Ok(out))
    }

    fn version(&self, row: &[FieldValue], data: [u8; 20]) -> Result<Version, String> {
        let text = |at: usize, what: &str| match row.get(at) {
            Some(FieldValue::String(s)) => Ok(s.clone()),
            _ => Err(format!("поле {what} версии")),
        };
        let node = self
            .v
            .field_by_name("Node")
            .map(|f| usize::from(f.0))
            .ok_or("нет поля Node")?;
        Ok(Version {
            data,
            number: whole(row.get(self.v_number)).ok_or("номер версии")?,
            change: whole(row.get(self.v_change)).ok_or("вид изменения версии")?,
            date: match row.get(self.v_date) {
                Some(FieldValue::Date(d)) => *d,
                _ => return Err("дата версии".into()),
            },
            user: match row.get(self.v_user) {
                Some(FieldValue::Uuid(u)) => *u,
                Some(FieldValue::Binary(b)) => <[u8; 16]>::try_from(b.as_slice())
                    .map(|b| RefId(b).to_uuid())
                    .map_err(|_| "пользователь версии".to_string())?,
                _ => return Err("пользователь версии".into()),
            },
            user_name: text(self.v_user_name, "UserName")?,
            user_full_name: text(self.v_user_full_name, "UserFullName")?,
            comment: text(self.v_comment, "Comment")?,
            txn: match row.get(self.v_txn) {
                Some(FieldValue::Uuid(u)) => RefId::from_uuid(*u).0,
                Some(FieldValue::Binary(b)) => <[u8; 16]>::try_from(b.as_slice())
                    .map_err(|_| "транзакция версии".to_string())?,
                _ => return Err("транзакция версии".into()),
            },
            node_empty: matches!(row.get(node), Some(FieldValue::Undefined)),
        })
    }
}

fn r_any(r: &dyn ReadTxn, t: TableId) -> StoreResult<bool> {
    Ok(r.scan(t)?.next().transpose()?.is_some())
}

fn whole(v: Option<&FieldValue>) -> Option<i64> {
    match v {
        Some(FieldValue::Number(n)) => number(n),
        _ => None,
    }
}

fn number(n: &Numeric) -> Option<i64> {
    n.to_string().parse::<i64>().ok()
}

fn bytes20(v: Option<&FieldValue>) -> Option<[u8; 20]> {
    match v {
        Some(FieldValue::Binary(b)) => <[u8; 20]>::try_from(b.as_slice()).ok(),
        _ => None,
    }
}
