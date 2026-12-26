use super::layout::{R, Row, internal, p16};
use super::rel::Lower;
use super::{AccountingChartLayoutL, BalanceAreasL, BalanceInputsL, PExpr, RelL};
use crate::QValue;
use crate::ir::{Expr, RegisterVtS, SrcId};
use crate::schema::QFieldId;
use ibschema::storage::{FieldId, TableId};
use query_syntax::ast::CmpOp;

impl Lower<'_> {
    pub(super) fn accounting_consumer(&self, v: &RegisterVtS, balance: bool) -> R<()> {
        if self.membership && self.b.security.accounting_sources.contains_key(&v.src) {
            return Err(crate::bind::security::accounting::refusal(balance));
        }
        Ok(())
    }

    pub(super) fn accounting_policy_fields(
        &mut self,
        v: &RegisterVtS,
        base: usize,
    ) -> R<Vec<FieldId>> {
        let Some(src) = self
            .b
            .security
            .accounting_sources
            .get(&v.src)
            .and_then(|s| s.register)
        else {
            return Ok(Vec::new());
        };
        let cols = self
            .scan_cols
            .get(src.0 as usize)
            .cloned()
            .unwrap_or_default();
        let Some(idx) = self.scan_idx.get_mut(src.0 as usize) else {
            return internal("accounting policy source");
        };
        for (i, field) in cols.iter().enumerate() {
            idx.insert(*field, p16((base + i) as i64)?);
        }
        self.set_level(src);
        Ok(cols.iter().map(|(_, f)| *f).collect())
    }

    pub(super) fn accounting_secure(
        &mut self,
        v: &RegisterVtS,
        rel: RelL,
        base: usize,
        signal: Option<u16>,
    ) -> R<Row> {
        let src = self
            .b
            .security
            .accounting_sources
            .get(&v.src)
            .and_then(|s| s.register);
        let width = base
            + usize::from(signal.is_some())
            + src
                .and_then(|s| self.scan_cols.get(s.0 as usize))
                .map_or(0, Vec::len);
        let row = Row {
            rel,
            signal,
            width,
            rep: src,
            keys: None,
        };
        match src {
            Some(src) => self.secure_row(row, src),
            None => Ok(row),
        }
    }

    fn physical_column(&mut self, src: SrcId, table: TableId, field: FieldId) -> R<u16> {
        let Some(cols) = self.scan_cols.get_mut(src.0 as usize) else {
            return internal("chart columns");
        };
        let pos = if let Some(i) = cols.iter().position(|x| *x == (table, field)) {
            i
        } else {
            let i = cols.len();
            cols.push((table, field));
            i
        };
        let pos = p16(pos as i64)?;
        self.scan_idx
            .get_mut(src.0 as usize)
            .ok_or_else(|| crate::ExecError::Fatal("chart index".into()))?
            .insert((table, field), pos);
        Ok(pos)
    }

    pub(super) fn accounting_chart(
        &mut self,
        v: &RegisterVtS,
        inputs: &BalanceInputsL,
    ) -> R<(Option<Box<RelL>>, Option<AccountingChartLayoutL>)> {
        let Some(src) = self
            .b
            .security
            .accounting_sources
            .get(&v.src)
            .and_then(|s| s.chart)
        else {
            return Ok((None, None));
        };
        let id = self.physical_column(src, inputs.chart, inputs.chart_id)?;
        let kind = self.physical_column(src, inputs.chart, inputs.chart_kind)?;
        let table = if super::is_accounting_balance_and_turnovers(self.schema, v.table) {
            super::accounting_bt_chart(self.schema, v.table)?
        } else {
            super::balance_chart(self.schema, v.table)?
        };
        let mut row = self.scan(src, table)?;
        let signal = row.signal.map(|_| 2);
        let mut exprs = vec![PExpr::Col(id), PExpr::Col(kind)];
        if row.signal.is_some() {
            exprs.push(row.signal_expr());
        }
        Ok((
            Some(Box::new(RelL::Project {
                input: row.take(),
                exprs,
            })),
            Some(AccountingChartLayoutL {
                id: 0,
                kind: 1,
                signal,
            }),
        ))
    }

    pub(super) fn accounts_where(
        &mut self,
        v: &RegisterVtS,
        account: QFieldId,
        inputs: &BalanceInputsL,
        areas: &BalanceAreasL,
        pred: &Expr,
    ) -> R<Option<(Box<RelL>, AccountingChartLayoutL)>> {
        let fields = [inputs.chart_id, inputs.chart_kind];
        let width = fields.len();
        let columns =
            |n: usize| -> R<Vec<PExpr>> { (0..n).map(|i| p16(i as i64).map(PExpr::Col)).collect() };
        let mut scan = fields.to_vec();
        let mut of_area = Vec::new();
        if let BalanceAreasL::Exact(t) = areas {
            for entry in &t.chart {
                let col = if let Some(pos) = scan.iter().position(|f| *f == entry.field) {
                    pos
                } else {
                    scan.push(entry.field);
                    scan.len() - 1
                };
                of_area.push(PExpr::Compare(
                    CmpOp::Eq,
                    Box::new(PExpr::Col(p16(col as i64)?)),
                    Box::new(PExpr::Lit(entry.value.clone())),
                ));
            }
        }
        let mut rel = RelL::Scan {
            table: inputs.chart,
            fields: scan,
        };
        if !of_area.is_empty() {
            rel = RelL::Project {
                input: Box::new(RelL::Filter {
                    input: Box::new(rel),
                    pred: match of_area.as_mut_slice() {
                        [one] => std::mem::replace(one, PExpr::Lit(QValue::Null)),
                        _ => PExpr::And(of_area),
                    },
                }),
                exprs: columns(width)?,
            };
        }
        let row = Row {
            signal: None,
            width,
            rel,
            rep: Some(v.inner),
            keys: None,
        };
        let mut raw_cols = vec![None; width];
        if let Some(id) = raw_cols.first_mut() {
            *id = Some(account);
        }
        let outer_log = self.chain_log.replace(Vec::new());
        self.vt_raw_cols.insert(v.inner, raw_cols);
        self.set_level(v.inner);
        self.inner += 1;
        let filtered = self.filter_row(row, pred);
        self.inner -= 1;
        self.vt_raw_cols.remove(&v.inner);
        let log = std::mem::replace(&mut self.chain_log, outer_log).unwrap_or_default();
        for (node, old) in log.into_iter().rev() {
            match old {
                Some(c) => {
                    self.chains.insert(node, c);
                }
                None => {
                    self.chains.remove(&node);
                }
            }
        }
        let mut row = filtered?;
        if row.signal.is_some() {
            return Ok(None);
        }
        if row.width > width {
            row.rel = RelL::Project {
                input: row.take(),
                exprs: columns(width)?,
            };
        }
        let layout = AccountingChartLayoutL {
            id: 0,
            kind: 1,
            signal: None,
        };
        Ok(Some((row.take(), layout)))
    }
}
