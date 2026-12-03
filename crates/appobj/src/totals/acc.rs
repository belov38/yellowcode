use super::{Edit, TotalsPlan};
use crate::Application;
use crate::model::{FieldRole, ObjDef};
use crate::read::store_error;
use bsl_vm::HostError;
use ibschema::fields::FieldValue;
use ibschema::logical::TypeCode;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, StorageMap, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn};
use ibschema::totals::{CURRENT_TOTALS_PERIOD, MIN_PERIOD_INITIAL, USE_TOTALS_ON};
use ibschema::{DateTime, Numeric, Row};
use query_ir::convert::{number_from_q, number_to_q};
use std::ops::Bound;

#[derive(Clone, Debug, PartialEq)]
pub struct AccSide {
    pub account: FieldValue,
    pub dims: Vec<FieldValue>,
    pub values: Vec<FieldValue>,
    pub res: Vec<Option<Numeric>>,
}

pub(crate) fn refusal(reg: &str, what: &str) -> HostError {
    HostError::not_implemented(
        "РегистрБухгалтерииНаборЗаписей",
        &format!("Записать: итоги {reg}: {what}"),
    )
}

fn std_value<'r>(info: &TableInfo, row: &'r Row, std: StdField) -> Option<&'r FieldValue> {
    row.get(usize::from(info.field_by_std(std)?.0))
}

fn service(app: &Application, def: &ObjDef, name: &str) -> Option<TableId> {
    super::service(app, def, name)
}

fn settings(app: &Application, view: &dyn ReadTxn, def: &ObjDef) -> Result<(), HostError> {
    let name = &def.name;
    let map = app.store().storage();
    let t = service(app, def, role::ACCOUNT_REGISTER_TOTALS_OPTIONS)
        .ok_or_else(|| refusal(name, "нет таблицы настроек итогов"))?;
    let info = map.table(t);
    let mine = |row: &Row| matches!(std_value(info, row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == def.md);
    let mut found = None;
    for r in view.scan(t).map_err(|e| store_error(&e))? {
        let (_, row) = r.map_err(|e| store_error(&e))?;
        if mine(&row) {
            if found.is_some() {
                return Err(refusal(name, "несколько строк настроек итогов"));
            }
            found = Some(row);
        }
    }
    let row = found.ok_or_else(|| refusal(name, "нет строки настроек итогов"))?;
    let on = Numeric::from_i64(i64::from(USE_TOTALS_ON));
    if !matches!(std_value(info, &row, StdField::UseTotals), Some(FieldValue::Number(n)) if n.eq_value(&on))
    {
        return Err(refusal(name, "использование итогов выключено"));
    }
    if !matches!(
        std_value(info, &row, StdField::ActualPeriod),
        Some(FieldValue::Bool(true))
    ) {
        return Err(refusal(name, "нет текущих итогов"));
    }
    if !matches!(std_value(info, &row, StdField::MinPeriod), Some(FieldValue::Date(d)) if *d == MIN_PERIOD_INITIAL)
    {
        return Err(refusal(name, "минимальный период итогов не начальный"));
    }
    match std_value(info, &row, StdField::Period) {
        Some(FieldValue::Date(d)) if *d != DateTime::EMPTY => {
            return Err(refusal(name, "рассчитанные итоги (срез A3)"));
        }
        Some(FieldValue::Date(_) | FieldValue::Null) | None => {}
        Some(_) => return Err(refusal(name, "период рассчитанных итогов не дата")),
    }
    if !matches!(
        std_value(info, &row, StdField::UseSplitter),
        Some(FieldValue::Bool(false)) | None
    ) {
        return Err(refusal(name, "разделение итогов"));
    }
    Ok(())
}

struct Layout {
    table: TableId,
    account: FieldId,
    period: FieldId,
    dims: Vec<FieldId>,
    values: Vec<FieldId>,
    res: Vec<(FieldId, u32, u32, [FieldId; 3])>,
    index: IndexId,
    key: Vec<FieldId>,
}

impl Layout {
    fn new(map: &StorageMap, def: &ObjDef, table: TableId, k: usize) -> Result<Layout, HostError> {
        let name = &def.name;
        let info = map.table(table);
        if !info.separators.is_empty() {
            return Err(refusal(name, "разделённая таблица итогов"));
        }
        let by_std = |s: StdField| {
            info.field_by_std(s)
                .ok_or_else(|| refusal(name, &format!("таблица итогов без поля {}", s.logical())))
        };
        let account = by_std(StdField::Account)?;
        let period = by_std(StdField::Period)?;
        if info.field_by_std(StdField::Splitter).is_some() {
            return Err(refusal(name, "разделитель в таблице итогов"));
        }
        let of_std = |s: StdField| -> Vec<FieldId> {
            info.fields
                .iter()
                .enumerate()
                .filter(|(_, f)| f.std == Some(s))
                .filter_map(|(i, _)| u16::try_from(i).ok().map(FieldId))
                .collect()
        };
        let values = of_std(StdField::Value);
        if values.len() != k {
            return Err(refusal(name, "значения субконто в таблице итогов"));
        }
        let field_of = |md, std: Option<StdField>| {
            info.fields
                .iter()
                .position(|f| f.md == Some(md) && f.std == std)
                .and_then(|i| u16::try_from(i).ok().map(FieldId))
        };
        let mut dims = Vec::new();
        let mut res = Vec::new();
        for f in &def.fields {
            let (Some(md), None) = (f.md, f.std) else {
                continue;
            };
            match f.role {
                FieldRole::Dimension => {
                    dims.push(field_of(md, None).ok_or_else(|| {
                        refusal(name, &format!("измерение {} не в итогах", f.name))
                    })?)
                }
                FieldRole::Resource => {
                    let f_name = &f.name;
                    let id = field_of(md, None)
                        .ok_or_else(|| refusal(name, &format!("ресурс {} не в итогах", f.name)))?;
                    let Some([t]) = info.field(id).map(|f| f.types.as_slice()) else {
                        return Err(refusal(name, &format!("ресурс {} не число", f.name)));
                    };
                    if t.code != TypeCode::N {
                        return Err(refusal(name, &format!("ресурс {} не число", f.name)));
                    }
                    let turn = |k: u16, s: StdField| {
                        let f = FieldId(id.0.saturating_add(k));
                        match info.field(f) {
                            Some(x) if x.std == Some(s) => Ok(f),
                            _ => Err(refusal(
                                name,
                                &format!("обороты ресурса {} не в итогах", f_name),
                            )),
                        }
                    };
                    let turnovers = [
                        turn(1, StdField::TurnoverDt)?,
                        turn(2, StdField::TurnoverCt)?,
                        turn(3, StdField::Turnover)?,
                    ];
                    res.push((id, t.length, t.precision, turnovers));
                }
                _ => {}
            }
        }
        let known = 2 + dims.len() + values.len() + res.len() * 4;
        if info.fields.len() != known {
            return Err(refusal(name, "в таблице итогов другие поля"));
        }
        let keyed =
            |f: &FieldId| *f == account || *f == period || dims.contains(f) || values.contains(f);
        let index = info.indexes.iter().enumerate().find(|(_, ix)| {
            ix.unique
                && !ix.absent
                && ix.prefix == 0
                && ix.fields.len() == 2 + dims.len() + values.len()
                && ix.fields.iter().all(keyed)
        });
        let Some((i, ix)) = index else {
            return Err(refusal(
                name,
                "нет уникального индекса итогов (укороченный ключ, срез A5)",
            ));
        };
        Ok(Layout {
            table,
            account,
            period,
            dims,
            values,
            res,
            index: u16::try_from(i)
                .map(IndexId::Named)
                .map_err(|_| refusal(name, "номер индекса итогов"))?,
            key: ix.fields.clone(),
        })
    }

    fn put(row: &mut Row, f: FieldId, v: FieldValue) {
        if let Some(slot) = row.get_mut(usize::from(f.0)) {
            *slot = v;
        }
    }

    fn row_key(&self, side: &AccSide) -> Row {
        let mut row = vec![FieldValue::Null; self.width()];
        Self::put(&mut row, self.account, side.account.clone());
        Self::put(
            &mut row,
            self.period,
            FieldValue::Date(CURRENT_TOTALS_PERIOD),
        );
        for (f, v) in self.dims.iter().zip(&side.dims) {
            Self::put(&mut row, *f, v.clone());
        }
        for (f, v) in self.values.iter().zip(&side.values) {
            Self::put(&mut row, *f, v.clone());
        }
        row
    }

    fn width(&self) -> usize {
        let mut fields = vec![self.account, self.period];
        fields.extend(&self.dims);
        fields.extend(&self.values);
        for (f, _, _, t) in &self.res {
            fields.push(*f);
            fields.extend(t);
        }
        fields
            .iter()
            .map(|f| usize::from(f.0) + 1)
            .max()
            .unwrap_or(0)
    }

    fn find(
        &self,
        view: &dyn ReadTxn,
        name: &str,
        probe: &Row,
    ) -> Result<Option<(ibschema::store::RowHandle, Row)>, HostError> {
        let key: Vec<FieldValue> = self
            .key
            .iter()
            .map(|f| {
                probe
                    .get(usize::from(f.0))
                    .cloned()
                    .unwrap_or(FieldValue::Null)
            })
            .collect();
        let rows = view
            .range(
                self.table,
                self.index,
                Bound::Included(&key),
                Bound::Included(&key),
                Direction::Forward,
            )
            .map_err(|e| store_error(&e))?;
        let mut found = None;
        for r in rows {
            let (h, row) = r.map_err(|e| store_error(&e))?;
            let same = self
                .key
                .iter()
                .all(|f| row.get(usize::from(f.0)) == probe.get(usize::from(f.0)));
            if !same {
                return Err(refusal(name, "строка итогов с ключом, равным по индексу"));
            }
            if found.is_some() {
                return Err(refusal(name, "две строки итогов одного ключа"));
            }
            found = Some((h, row));
        }
        Ok(found)
    }

    fn sum(&self, name: &str, k: usize, a: &Numeric, b: &Numeric) -> Result<Numeric, HostError> {
        let overflow = || refusal(name, "переполнение ресурса итогов");
        let (_, length, precision, _) = self.res.get(k).copied().ok_or_else(overflow)?;
        let s = number_to_q(a).add(&number_to_q(b));
        let n = number_from_q(&s).ok_or_else(overflow)?;
        let digits = n.digits();
        let (int, frac) = digits.split_at(digits.len().saturating_sub(n.scale() as usize));
        let int = int.iter().skip_while(|d| **d == 0).count();
        let frac = frac.iter().rposition(|d| *d != 0).map_or(0, |i| i + 1);
        if int > length.saturating_sub(precision) as usize || frac > precision as usize {
            return Err(overflow());
        }
        Ok(n)
    }
}

struct Pending {
    table: TableId,
    stored: Option<ibschema::store::RowHandle>,
    row: Row,
}

pub fn plan(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    sides: &[(usize, AccSide)],
) -> Result<TotalsPlan, HostError> {
    let name = &def.name;
    if sides.is_empty() {
        return Ok(TotalsPlan::default());
    }
    settings(app, view, def)?;
    let map = app.store().storage();
    let mut layouts: Vec<(usize, Layout)> = Vec::new();
    let mut pending: Vec<Pending> = Vec::new();
    for (k, side) in sides {
        let tables: &[usize] = if *k == 0 { &[0] } else { &[0, *k] };
        for &k in tables {
            if !layouts.iter().any(|(n, _)| *n == k) {
                let n = u32::try_from(k).map_err(|_| refusal(name, "число субконто"))?;
                let table = service(app, def, &role::totals_by_accounts(n))
                    .ok_or_else(|| refusal(name, &format!("нет таблицы итогов AT{k}")))?;
                layouts.push((k, Layout::new(map, def, table, k)?));
            }
            let lay = layouts
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, l)| l)
                .ok_or_else(|| refusal(name, "таблица итогов"))?;
            let mut probe = side.clone();
            if k == 0 {
                probe.values.clear();
            }
            let key = lay.row_key(&probe);
            let same_key = |p: &Pending| {
                p.table == lay.table
                    && lay
                        .key
                        .iter()
                        .all(|f| p.row.get(usize::from(f.0)) == key.get(usize::from(f.0)))
            };
            let at = match pending.iter().position(same_key) {
                Some(i) => i,
                None => {
                    let (stored, row) = match lay.find(view, name, &key)? {
                        Some((h, row)) => (Some(h), row),
                        None => {
                            let mut row = key.clone();
                            let width = map.table(lay.table).fields.len();
                            row.resize(width, FieldValue::Null);
                            for (i, (f, _, _, turnovers)) in lay.res.iter().enumerate() {
                                let zero = side
                                    .res
                                    .get(i)
                                    .and_then(|v| v.as_ref())
                                    .map(|_| Numeric::from_i64(0));
                                let v = zero.map_or(FieldValue::Null, FieldValue::Number);
                                Layout::put(&mut row, *f, v.clone());
                                for t in turnovers {
                                    Layout::put(&mut row, *t, v.clone());
                                }
                            }
                            (None, row)
                        }
                    };
                    pending.push(Pending {
                        table: lay.table,
                        stored,
                        row,
                    });
                    pending.len() - 1
                }
            };
            let p = pending
                .get_mut(at)
                .ok_or_else(|| refusal(name, "строка итогов"))?;
            for (i, (f, _, _, _)) in lay.res.iter().enumerate() {
                let Some(delta) = side.res.get(i).and_then(|v| v.as_ref()) else {
                    continue;
                };
                let now = match p.row.get(usize::from(f.0)) {
                    Some(FieldValue::Number(n)) => n.clone(),
                    _ => return Err(refusal(name, "ресурс итогов NULL при значении записи")),
                };
                let sum = lay.sum(name, i, &now, delta)?;
                Layout::put(&mut p.row, *f, FieldValue::Number(sum));
            }
        }
    }
    let edits = pending
        .into_iter()
        .map(|p| match p.stored {
            Some(row) => Edit::Update {
                table: p.table,
                row,
                values: p.row,
            },
            None => Edit::Insert {
                table: p.table,
                values: p.row,
            },
        })
        .collect();
    Ok(TotalsPlan {
        edits,
        commit_refusal: None,
    })
}
