use ibschema::DateTime;
use ibschema::Numeric;
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::names::purpose;
use ibschema::storage::{IndexId, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn, RowHandle, StoreResult, WriteTxn};
use ibschema::values::{RefId, Uuid16};
use std::ops::Bound;

use super::sep::{self, SepCtx};
use super::{column, index_after_seps, index_from};
use crate::Application;
use crate::model::ObjId;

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

struct LatestTable<'a> {
    id: TableId,
    ti: &'a TableInfo,
    index: IndexId,
    prefix: Vec<usize>,
    md: usize,
    data: usize,
    hid: usize,
    number: usize,
    content: usize,
}

pub(crate) struct HistTables<'a> {
    settings: TableId,
    s: &'a TableInfo,
    s_index: IndexId,
    s_prefix: Vec<usize>,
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
    q: &'a TableInfo,
    q_seps: Vec<usize>,
    after: Option<(TableId, &'a TableInfo, Vec<usize>)>,
    w: Transfer<'a>,
}

struct Transfer<'a> {
    q_index: IndexId,
    q_md: usize,
    q_data: usize,
    q_pos: usize,
    q_content: usize,
    v_hid: usize,
    v_md_number: usize,
    v_node: usize,
    meta: TableId,
    m: &'a TableInfo,
    m_index: IndexId,
    m_md: usize,
    m_actual: usize,
    m_number: usize,
    m_settings: Option<usize>,
    m_ext: Option<usize>,
    m_seps: Vec<usize>,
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
        let (versions, v) = table(purpose::DATA_HISTORY_VERSIONS)?;
        let (queue, q) = table(purpose::DATA_HISTORY_QUEUE0)?;
        let after = if after_write_queue(app.modules().compat()) {
            let (id, a) = table(purpose::DATA_HISTORY_AFTER_WRITE_QUEUE)?;
            Some((id, a, sep::sep_fields(a)))
        } else {
            None
        };
        let (meta, m) = table(purpose::DATA_HISTORY_METADATA)?;
        let (s_index, s_prefix) = index_after_seps(s, column(s, "MetadataId")?)?;
        Ok(HistTables {
            settings,
            s,
            s_index,
            s_prefix,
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
            q,
            q_seps: sep::sep_fields(q),
            after,
            w: Transfer {
                q_index: index_from(q, column(q, "MetadataId")?)?,
                q_md: column(q, "MetadataId")?,
                q_data: column(q, "DataId")?,
                q_pos: column(q, "Position")?,
                q_content: column(q, "Content")?,
                v_hid: column(v, "HistoryDataId")?,
                v_md_number: column(v, "MetadataVersionNumber")?,
                v_node: column(v, "Node")?,
                meta,
                m,
                m_index: index_from(m, column(m, "MetadataId")?)?,
                m_md: column(m, "MetadataId")?,
                m_actual: column(m, "IsActual")?,
                m_number: column(m, "MetadataVersionNumber")?,
                m_settings: m.field_by_name("IsSettings").map(|f| usize::from(f.0)),
                m_ext: m.field_by_name("IsExtensions").map(|f| usize::from(f.0)),
                m_seps: sep::sep_fields(m),
            },
        })
    }

    fn latest_for(&self, app: &'a Application, obj: ObjId) -> Result<LatestTable<'a>, String> {
        let (id, ti) = sep::latest_versions_table(app, obj)?;
        let md = column(ti, "MetadataId")?;
        let (index, prefix) = index_after_seps(ti, md)?;
        Ok(LatestTable {
            id,
            ti,
            index,
            prefix,
            md,
            data: column(ti, "DataId")?,
            hid: column(ti, "HistoryDataId")?,
            number: column(ti, "VersionNumber")?,
            content: column(ti, "Content")?,
        })
    }

    fn queue_filter(
        app: &Application,
        ti: &TableInfo,
        cols: &[usize],
        sep: &SepCtx,
    ) -> Result<Vec<(usize, FieldValue)>, String> {
        if !after_write_queue(app.modules().compat())
            || cols.is_empty()
            || sep.all_unused_in_session()
        {
            return Ok(Vec::new());
        }
        cols.iter()
            .map(|&col| {
                let fi = ti
                    .fields
                    .get(col)
                    .ok_or_else(|| "поле разделителя очереди истории".to_string())?;
                Ok((col, sep.queue_value(app, fi)?))
            })
            .collect()
    }

    pub(crate) fn queued(
        &self,
        app: &Application,
        r: &dyn ReadTxn,
        sep: &SepCtx,
    ) -> StoreResult<Result<Vec<(RowHandle, Row)>, String>> {
        let filter = match Self::queue_filter(app, self.q, &self.q_seps, sep) {
            Ok(f) => f,
            Err(e) => return Ok(Err(e)),
        };
        let mut out = Vec::new();
        for item in r.range(
            self.queue,
            self.w.q_index,
            Bound::Unbounded,
            Bound::Unbounded,
            Direction::Forward,
        )? {
            let (h, row) = item?;
            if row_matches(&row, &filter) {
                out.push((h, row));
            }
        }
        Ok(Ok(out))
    }

    fn described_number(
        &self,
        app: &Application,
        r: &dyn ReadTxn,
        obj: ObjId,
        md: &FieldValue,
        sep: &SepCtx,
    ) -> StoreResult<Result<i64, String>> {
        let t = &self.w;
        let key = [md.clone()];
        let mut rows = Vec::new();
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
            rows.push(row);
        }
        let picked = match sep::pick_actual_metadata(
            app,
            obj,
            sep,
            t.m,
            &t.m_seps,
            t.m_settings,
            t.m_ext,
            &rows,
            "несколько актуальных описаний метаданных истории",
        ) {
            Ok((_, idx)) => idx,
            Err(e) => return Ok(Err(e)),
        };
        Ok(
            match rows.get(picked).and_then(|r| whole(r.get(t.m_number))) {
                Some(n) => Ok(n),
                None => Err("номер описания метаданных истории".into()),
            },
        )
    }

    fn latest_of(
        lt: &LatestTable<'_>,
        r: &dyn ReadTxn,
        md: &FieldValue,
        data: &[u8; 20],
    ) -> StoreResult<Result<Option<(RowHandle, Row)>, String>> {
        let key = [md.clone(), FieldValue::Binary(data.to_vec())];
        let mut rows = r.range(
            lt.id,
            lt.index,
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

    pub(crate) fn transfer(
        &self,
        app: &'a Application,
        w: &mut dyn WriteTxn,
        sep: &SepCtx,
    ) -> StoreResult<Result<Moved, String>> {
        let t = &self.w;
        if let Some((after_id, after_ti, after_seps)) = &self.after {
            let filter = match Self::queue_filter(app, after_ti, after_seps, sep) {
                Ok(f) => f,
                Err(e) => return Ok(Err(e)),
            };
            if r_any_matching(&*w, *after_id, &filter)? {
                return Ok(Err("очередь после записи не пуста".into()));
            }
        }
        let rows = match self.queued(app, &*w, sep)? {
            Ok(r) => r,
            Err(e) => return Ok(Err(e)),
        };
        let mut moved = Vec::with_capacity(rows.len());
        for (h, row) in rows {
            let (Some(md), Some(data)) = (row.get(t.q_md).cloned(), bytes20(row.get(t.q_data)))
            else {
                return Ok(Err("ключ строки очереди".into()));
            };
            let FieldValue::Uuid(md_uuid) = md else {
                return Ok(Err("ключ строки очереди".into()));
            };
            let Some(obj) = app
                .model()
                .objects
                .iter()
                .position(|o| o.md == md_uuid)
                .and_then(|i| u32::try_from(i).ok())
                .map(ObjId)
            else {
                return Ok(Err("объект метаданных строки очереди".into()));
            };
            let lt = match self.latest_for(app, obj) {
                Ok(lt) => lt,
                Err(e) => return Ok(Err(e)),
            };
            if !lt.ti.separators.is_empty() {
                return Ok(Err("перенос очереди разделённого объекта".into()));
            }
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
            let described = match self.described_number(app, &*w, obj, &md, sep)? {
                Ok(n) => n,
                Err(e) => return Ok(Err(e)),
            };
            let latest = match Self::latest_of(&lt, &*w, &md, &data)? {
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
                    let (Some(hid), Some(n)) = (l.get(lt.hid).cloned(), whole(l.get(lt.number)))
                    else {
                        return Ok(Err("последняя версия".into()));
                    };
                    let before = match l.get(lt.content) {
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
                        (lt.number, FieldValue::Number(Numeric::from_i64(number))),
                        (lt.content, tail),
                    ] {
                        if let Some(slot) = l.get_mut(at) {
                            *slot = x;
                        }
                    }
                    w.update(lt.id, lh, &l)?;
                }
                None => {
                    let mut l: Row = vec![FieldValue::Null; lt.ti.fields.len()];
                    for (at, x) in [
                        (lt.md, md.clone()),
                        (lt.data, FieldValue::Binary(data.to_vec())),
                        (lt.hid, hid.clone()),
                        (lt.number, FieldValue::Number(Numeric::from_i64(number))),
                        (lt.content, tail),
                    ] {
                        if let Some(slot) = l.get_mut(at) {
                            *slot = x;
                        }
                    }
                    w.insert(lt.id, &l)?;
                }
            }
            w.delete(self.queue, h)?;
            moved.push((hid, number));
        }
        Ok(Ok(moved))
    }

    pub(crate) fn has_settings(
        &self,
        app: &Application,
        r: &dyn ReadTxn,
        obj: ObjId,
        sep: &SepCtx,
    ) -> StoreResult<Result<bool, String>> {
        let md = app.model().obj(obj).md;
        let mut key = Vec::with_capacity(self.s_prefix.len() + 1);
        for &col in &self.s_prefix {
            let Some(fi) = self.s.fields.get(col) else {
                return Ok(Err("поле разделителя настроек истории".into()));
            };
            match sep.settings_value(app, obj, fi) {
                Ok(v) => key.push(v),
                Err(e) => return Ok(Err(e)),
            }
        }
        key.push(FieldValue::Uuid(md));
        let mut rows = r.range(
            self.settings,
            self.s_index,
            Bound::Included(key.as_slice()),
            Bound::Included(key.as_slice()),
            Direction::Forward,
        )?;
        Ok(Ok(rows.next().transpose()?.is_some()))
    }

    pub(crate) fn queues_empty(
        &self,
        app: &Application,
        r: &dyn ReadTxn,
        sep: &SepCtx,
    ) -> StoreResult<Result<bool, String>> {
        let q_filter = match Self::queue_filter(app, self.q, &self.q_seps, sep) {
            Ok(f) => f,
            Err(e) => return Ok(Err(e)),
        };
        if r_any_matching(r, self.queue, &q_filter)? {
            return Ok(Ok(false));
        }
        if let Some((after_id, after_ti, after_seps)) = &self.after {
            let a_filter = match Self::queue_filter(app, after_ti, after_seps, sep) {
                Ok(f) => f,
                Err(e) => return Ok(Err(e)),
            };
            if r_any_matching(r, *after_id, &a_filter)? {
                return Ok(Ok(false));
            }
        }
        Ok(Ok(true))
    }

    fn ids(
        &self,
        app: &'a Application,
        r: &dyn ReadTxn,
        obj: ObjId,
        data: Option<[u8; 20]>,
        sep: &SepCtx,
        each: &mut dyn FnMut() -> Result<(), String>,
    ) -> StoreResult<Result<Ids, String>> {
        let lt = match self.latest_for(app, obj) {
            Ok(lt) => lt,
            Err(e) => return Ok(Err(e)),
        };
        let md = app.model().obj(obj).md;
        let md_val = FieldValue::Uuid(md);

        let mut prefix_filters = Vec::with_capacity(lt.prefix.len());
        let mut all_bound = true;
        for &col in &lt.prefix {
            let Some(fi) = lt.ti.fields.get(col) else {
                return Ok(Err("поле разделителя последних версий истории".into()));
            };
            match sep.latest_filter_value(app, obj, fi) {
                Ok(Some(v)) => prefix_filters.push((col, Some(v))),
                Ok(None) => {
                    all_bound = false;
                    prefix_filters.push((col, None));
                }
                Err(e) => return Ok(Err(e)),
            }
        }

        let mut found: Ids = Vec::new();
        if all_bound {
            let mut key = Vec::with_capacity(lt.prefix.len() + 2);
            for (_, v) in &prefix_filters {
                if let Some(v) = v {
                    key.push(v.clone());
                }
            }
            key.push(md_val);
            if let Some(d) = data {
                key.push(FieldValue::Binary(d.to_vec()));
            }
            for item in r.range(
                lt.id,
                lt.index,
                Bound::Included(key.as_slice()),
                Bound::Included(key.as_slice()),
                Direction::Forward,
            )? {
                let (_, row) = item?;
                if let Err(e) = each() {
                    return Ok(Err(e));
                }
                let Some(d) = bytes20(row.get(lt.data)) else {
                    return Ok(Err("ключ данных последней версии".into()));
                };
                let Some(hid) = row.get(lt.hid).cloned() else {
                    return Ok(Err("идентификатор истории".into()));
                };
                found.push((d, hid));
            }
        } else {
            let active: Vec<(usize, FieldValue)> = prefix_filters
                .into_iter()
                .filter_map(|(col, v)| v.map(|val| (col, val)))
                .collect();
            for item in r.scan(lt.id)? {
                let (_, row) = item?;
                if let Err(e) = each() {
                    return Ok(Err(e));
                }
                if !row_matches(&row, &active) || row.get(lt.md) != Some(&md_val) {
                    continue;
                }
                let Some(d) = bytes20(row.get(lt.data)) else {
                    return Ok(Err("ключ данных последней версии".into()));
                };
                if let Some(want_d) = data
                    && d != want_d
                {
                    continue;
                }
                let Some(hid) = row.get(lt.hid).cloned() else {
                    return Ok(Err("идентификатор истории".into()));
                };
                found.push((d, hid));
            }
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
        app: &'a Application,
        r: &dyn ReadTxn,
        obj: ObjId,
        data: Option<[u8; 20]>,
        sep: &SepCtx,
        each: &mut dyn FnMut() -> Result<(), String>,
    ) -> StoreResult<Result<Vec<Version>, String>> {
        let found = match self.ids(app, r, obj, data, sep, each)? {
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
        app: &'a Application,
        r: &dyn ReadTxn,
        obj: ObjId,
        data: [u8; 20],
        sep: &SepCtx,
        each: &mut dyn FnMut() -> Result<(), String>,
    ) -> StoreResult<Result<WithContent, String>> {
        let found = match self.ids(app, r, obj, Some(data), sep, each)? {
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

fn after_write_queue(c: bsl_prim::CompatMode) -> bool {
    c >= bsl_prim::CompatMode::Version(8, 3, 15)
}

fn row_matches(row: &[FieldValue], filter: &[(usize, FieldValue)]) -> bool {
    filter
        .iter()
        .all(|(col, want)| row.get(*col).is_some_and(|cell| sep::same_cell(cell, want)))
}

fn r_any_matching(
    r: &dyn ReadTxn,
    t: TableId,
    filter: &[(usize, FieldValue)],
) -> StoreResult<bool> {
    for item in r.scan(t)? {
        let (_, row) = item?;
        if row_matches(&row, filter) {
            return Ok(true);
        }
    }
    Ok(false)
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
