use super::expr::Clause;
use super::scope::{FieldScope, Level, SourceCols};
use super::{Analyzer, R};
use crate::access::PredicateForm;
use crate::schema::{QTableId, TableKind};
use crate::tir;
use bsl_prim::fold_name;
use mdschema::MdKind;
use query_syntax::ast::{self, AccessForm};
use query_syntax::{Kw, MsgId, QueryError};

impl Analyzer<'_> {
    pub(crate) fn access_form(&mut self, form: &AccessForm, table: QTableId) -> R<PredicateForm> {
        self.rls = true;
        match form {
            AccessForm::Short { alias, cond, .. } => {
                self.restricted_kind(table, None)?;
                let alias = alias.as_ref().map_or("", |a| a.text.as_ref());
                self.levels.push(
                    self.memory,
                    Level::of_table_scope(self.memory, table, alias, self.table_scope(table))?,
                )?;
                let r = self.condition(cond, Clause::Where, Kw::Where);
                self.levels.pop();
                Ok(PredicateForm::Short(r?))
            }
            AccessForm::Full {
                alias,
                from,
                where_,
            } => {
                let named = self.own_name_resolved(alias, from, table);
                let from = named.as_ref().unwrap_or(from);
                if let Some(own) = self.alone(alias, from, table)? {
                    return self.over_the_row(own, where_.as_ref(), table);
                }
                let mut level = self.declare_sources(Some(from))?;
                let (idx, at) = self.restricted_source(&level, alias, from, table)?;
                self.restricted_kind(table, at)?;
                let reference = crate::schema::FieldRole::Std(crate::schema::StdRole::Ref);
                if !(self.schema.table(table).fields.iter()).any(|f| f.role == reference) {
                    let what = "a condition with a join over a table without a reference";
                    return Err(self.unsupported(what, at.unwrap_or(alias.span.start)));
                }
                let scope = self.table_scope(table);
                if let Some(SourceCols::Table { scope: s, .. }) =
                    level.sources.get_mut(idx).map(|x| &mut x.cols)
                {
                    *s = scope;
                }
                self.levels.push(self.memory, level)?;
                let r = self.full_clauses(from, where_.as_ref());
                let mut level = self.levels.pop().unwrap_or_default();
                let where_ = r?;
                let sources = self.assemble_sources(&mut level, from)?.into_native();
                Ok(PredicateForm::Full {
                    alias: alias.text.to_string(),
                    query: Box::new(tir::Select {
                        allowed: false,
                        distinct: false,
                        top: None,
                        items: Vec::new(),
                        sources,
                        where_,
                        group: None,
                        having: None,
                        for_update: None,
                        index_by: Vec::new(),
                        index_unique: Vec::new(),
                    }),
                })
            }
        }
    }

    fn own_name_resolved(
        &self,
        alias: &ast::Ident,
        from: &ast::FromClause,
        table: QTableId,
    ) -> Option<ast::FromClause> {
        let key = fold_name(&alias.text);
        let own = |s: &ast::Source| match &s.table {
            ast::TableRef::Named { path, args: None } => {
                matches!(path.parts.as_slice(), [one] if fold_name(&one.text) == key)
                    && (s.alias.as_ref()).is_none_or(|a| fold_name(&a.name.text) == key)
            }
            _ => false,
        };
        fn any(s: &ast::Source, own: &dyn Fn(&ast::Source) -> bool) -> bool {
            own(s) || s.joins.iter().any(|j| any(&j.right, own))
        }
        if !from.sources.iter().any(|s| any(s, &own)) {
            return None;
        }
        let mut out = from.clone();
        let mut stack: Vec<&mut ast::Source> = out.sources.iter_mut().collect();
        while let Some(s) = stack.pop() {
            if own(s)
                && let ast::TableRef::Named { path, .. } = &mut s.table
                && let [name] = path.parts.as_slice()
            {
                let name = name.clone();
                path.parts = (self.schema.table(table).name_ru.split('.'))
                    .map(|part| ast::Ident {
                        text: part.into(),
                        ..name.clone()
                    })
                    .collect();
                s.alias.get_or_insert(ast::Alias { as_kw: None, name });
            }
            stack.extend(s.joins.iter_mut().map(|j| &mut j.right));
        }
        Some(out)
    }

    fn alone<'f>(
        &mut self,
        alias: &'f ast::Ident,
        from: &ast::FromClause,
        table: QTableId,
    ) -> R<Option<&'f ast::Ident>> {
        let [source] = from.sources.as_slice() else {
            return Ok(None);
        };
        let plain = matches!(&source.table, ast::TableRef::Named { args: None, .. });
        if !source.joins.is_empty() || !plain {
            return Ok(None);
        }
        let level = self.declare_sources(Some(from))?;
        let (_, at) = self.restricted_source(&level, alias, from, table)?;
        self.restricted_kind(table, at)?;
        Ok(Some(alias))
    }

    fn over_the_row(
        &mut self,
        alias: &ast::Ident,
        where_: Option<&ast::Clause>,
        table: QTableId,
    ) -> R<PredicateForm> {
        let Some(clause) = where_ else {
            return Ok(PredicateForm::Short(tir::TExpr {
                kind: tir::TKind::Const(crate::QValue::Bool(true)),
                ty: crate::QType::boolean(),
                span: alias.span,
            }));
        };
        let scope = match self.schema.table(table).kind {
            TableKind::Object(MdKind::AccumulationRegister) => FieldScope::Condition,
            _ => self.table_scope(table),
        };
        let level = Level::of_table_scope(self.memory, table, &alias.text, scope)?;
        self.levels.push(self.memory, level)?;
        let r = self.condition(&clause.expr, Clause::Where, Kw::Where);
        self.levels.pop();
        Ok(PredicateForm::Short(r?))
    }

    fn full_clauses(
        &mut self,
        from: &ast::FromClause,
        where_: Option<&ast::Clause>,
    ) -> R<Option<tir::TExpr>> {
        self.join_conditions(from)?;
        match where_ {
            Some(c) => Ok(Some(self.condition(&c.expr, Clause::Where, Kw::Where)?)),
            None => Ok(None),
        }
    }

    fn table_scope(&self, table: QTableId) -> FieldScope {
        match self.schema.table(table).kind {
            TableKind::Object(MdKind::AccountingRegister) => FieldScope::Rls,
            _ => FieldScope::All,
        }
    }

    fn restricted_source(
        &self,
        level: &Level,
        alias: &ast::Ident,
        from: &ast::FromClause,
        table: QTableId,
    ) -> R<(usize, Option<u32>)> {
        let bad = || self.err(MsgId::SELECT_ERROR_INVALIDALIAS, alias.span.start);
        let key = fold_name(&alias.text);
        let idx = level
            .sources
            .iter()
            .position(|s| fold_name(&s.alias) == key)
            .ok_or_else(bad)?;
        let src = level.sources.get(idx).ok_or_else(bad)?;
        match &src.cols {
            SourceCols::Table { id, .. } if *id == table => {}
            _ => return Err(bad()),
        }
        let mut stack: Vec<&ast::Source> = from.sources.iter().rev().collect();
        let mut n = 0usize;
        while let Some(s) = stack.pop() {
            if n == idx {
                let at = match &s.table {
                    ast::TableRef::Named { path, .. } => Some(path.span().start),
                    _ => None,
                };
                return Ok((idx, at));
            }
            n += 1;
            stack.extend(s.joins.iter().rev().map(|j| &j.right));
        }
        Err(bad())
    }

    fn restricted_kind(&self, table: QTableId, at: Option<u32>) -> R<()> {
        let msg = match self.schema.table(table).kind {
            TableKind::Virtual(_) => MsgId::SELECT_ERROR_CANTUSEVIRTUALTABLEINSECURITYINSTRUCTION,
            TableKind::Tabular => MsgId::SELECT_ERROR_CANTUSENESTEDTABLEINSECURITYINSTRUCTION,
            _ => return Ok(()),
        };
        Err(match at {
            Some(offset) => self.err(msg, offset),
            None => QueryError::new(msg, None),
        })
    }
}
