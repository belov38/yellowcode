use super::{Analyzer, R};
use crate::managed as mem;
use crate::schema::TableKind;
use query_syntax::MsgId;
use query_syntax::ast::{self, Expr, ExprKind, FuncArgs, Ident, InRhs, ItemKind};

pub(super) type Implied = mem::ScratchVec<(usize, ast::FromClause)>;

pub(super) fn of_part(implied: &Implied, index: usize) -> Option<&ast::FromClause> {
    implied.iter().find(|(i, _)| *i == index).map(|(_, f)| f)
}

impl Analyzer<'_> {
    pub(super) fn implied_sources(&mut self, q: &ast::Query) -> R<Implied> {
        let mut out = mem::ScratchVec::new(self.memory, 0)?;
        if self.rls {
            return Ok(out);
        }
        for (index, s) in q.parts.iter().enumerate() {
            if s.from.is_some() {
                continue;
            }
            let mut sources = Vec::new();
            let mut known = true;
            for item in &s.items {
                match &item.kind {
                    ItemKind::Expr(e) => fields(e, &mut |parts, longest| {
                        known =
                            known && self.implied_source(&mut sources, parts, longest, index)?;
                        Ok(())
                    })?,
                    ItemKind::PathStar(p) => {
                        known = known
                            && self.implied_source(&mut sources, &p.parts, p.parts.len(), index)?;
                    }
                    ItemKind::Star | ItemKind::Nested { .. } | ItemKind::EmptyTable { .. } => {}
                }
            }
            if known && !sources.is_empty() {
                let from = ast::FromClause { kw: s.kw, sources };
                out.push(self.memory, (index, from))?;
            }
        }
        Ok(out)
    }

    fn implied_source(
        &mut self,
        sources: &mut Vec<ast::Source>,
        parts: &[Ident],
        longest: usize,
        part: usize,
    ) -> R<bool> {
        let Some(written) = parts.get(..longest).filter(|p| !p.is_empty()) else {
            return Ok(true);
        };
        let Some(table) = self.table_prefix(parts, longest)? else {
            if part > 0 {
                return Ok(false);
            }
            let written = self.path_of(written)?;
            return Err(self.table_not_found(&written));
        };
        if self.named_already(sources, table)? {
            return Ok(true);
        }
        let path = self.path_of(table)?;
        let span = path.span();
        let source = ast::Source {
            table: ast::TableRef::Named { path, args: None },
            alias: None,
            joins: Vec::new(),
            span,
        };
        mem::push(self.memory, sources, source)?;
        Ok(true)
    }

    fn path_of(&self, parts: &[Ident]) -> R<ast::Path> {
        let mut copy = mem::vector(self.memory, parts.len())?;
        for part in parts {
            let text = mem::string(self.memory, &part.text)?.into_boxed_str();
            let span = part.span;
            mem::push(self.memory, &mut copy, Ident { text, span })?;
        }
        Ok(ast::Path { parts: copy })
    }

    fn table_prefix<'p>(&mut self, parts: &'p [Ident], longest: usize) -> R<Option<&'p [Ident]>> {
        if let Some(first) = parts.first()
            && let Some(t) = self.temps.get(&first.text)?
            && !(t.open && t.columns.is_empty())
        {
            return Ok(parts.get(..1));
        }
        if longest >= 3
            && let Some(path) = parts.get(..3)
            && let Some(id) = self.schema.find_table_managed(self.memory, path)?
            && matches!(self.schema.table(id).kind, TableKind::Virtual(_))
        {
            return Ok(Some(path));
        }
        for path in (1..=longest.min(2)).filter_map(|n| parts.get(..n)) {
            if self.schema.find_table_managed(self.memory, path)?.is_some() {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    fn named_already(&mut self, sources: &[ast::Source], table: &[Ident]) -> R<bool> {
        for s in sources {
            let ast::TableRef::Named { path, .. } = &s.table else {
                continue;
            };
            let same = match (&path.parts[..], table) {
                ([a], [b]) => {
                    mem::NameKey::folded(self.memory, &a.text)?.as_str()
                        == mem::NameKey::folded(self.memory, &b.text)?.as_str()
                }
                (a, b) => {
                    let a = self.schema.find_table_managed(self.memory, a)?;
                    a.is_some() && a == self.schema.find_table_managed(self.memory, b)?
                }
            };
            if same {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn implied_in_predicate(&self, from: &ast::FromClause) -> crate::CompileError {
        let path = from.sources.first().and_then(|s| match &s.table {
            ast::TableRef::Named { path, .. } => Some(path),
            _ => None,
        });
        match path.and_then(|p| p.parts.last().map(|name| (name, p.span()))) {
            Some((name, span)) => self.duplicated_alias(&name.text, span.start),
            None => self.err(MsgId::SELECT_ERROR_DUPLICATEDALIAS, from.kw.start),
        }
    }
}

fn fields(e: &Expr, out: &mut dyn FnMut(&[Ident], usize) -> R<()>) -> R<()> {
    match &e.kind {
        ExprKind::Path(p) => {
            if p.parts.len() > 1 {
                out(&p.parts, p.parts.len() - 1)?;
            }
        }
        ExprKind::Deref { expr, .. }
        | ExprKind::Unary { expr, .. }
        | ExprKind::Cast { expr, .. }
        | ExprKind::Paren(expr)
        | ExprKind::IsNull { l: expr, .. }
        | ExprKind::Refs { l: expr, .. } => fields(expr, out)?,
        ExprKind::Chain { first, rest } => {
            fields(first, out)?;
            for op in rest {
                fields(&op.expr, out)?;
            }
        }
        ExprKind::Compare { l, r, .. } => {
            fields(l, out)?;
            fields(r, out)?;
        }
        ExprKind::In { l, rhs, .. } => {
            fields(l, out)?;
            if let InRhs::List(list) = rhs {
                list.iter().try_for_each(|e| fields(e, out))?;
            }
        }
        ExprKind::Between { l, lo, hi, .. } => {
            for e in [l, lo, hi] {
                fields(e, out)?;
            }
        }
        ExprKind::Like { l, pattern, .. } => {
            fields(l, out)?;
            fields(pattern, out)?;
        }
        ExprKind::Tuple(list) | ExprKind::DateTime { args: list, .. } => {
            list.iter().try_for_each(|e| fields(e, out))?;
        }
        ExprKind::Case {
            operand,
            whens,
            else_,
            ..
        } => {
            if let Some(e) = operand {
                fields(e, out)?;
            }
            for w in whens {
                fields(&w.cond, out)?;
                fields(&w.then, out)?;
            }
            if let Some(e) = else_ {
                fields(e, out)?;
            }
        }
        ExprKind::Func {
            args: FuncArgs::List(list),
            ..
        } => list.iter().try_for_each(|e| fields(e, out))?,
        ExprKind::Lit(_)
        | ExprKind::Param(_)
        | ExprKind::Func { .. }
        | ExprKind::TypeOf { .. }
        | ExprKind::Value { .. }
        | ExprKind::Dcs(_) => {}
    }
    Ok(())
}
