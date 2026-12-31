use super::{BuildCtx, BuildProblem, BuildResult, hash};
use crate::managed::{Index, NameKey, NativeOwned, ScratchVec};
use crate::{QuerySchema, ir, tir};
use query_syntax::ast::JoinKind;
mod autoorder;
mod autoorder_union;
mod hierarchy_union;
mod nested;
mod presentation;

pub(crate) fn build<'a, 'r, 'w>(
    ctx: &BuildCtx<'a, 'r, 'w>,
    statement: &crate::managed::statement::Statement,
    schema: &QuerySchema,
) -> BuildResult<NativeOwned<'a, ir::StmtS>> {
    ctx.checkpoint()?;
    Builder::new(ctx, statement, schema)?.statement(statement)
}

struct Builder<'c, 'a, 'r, 'w, 't> {
    ctx: &'c BuildCtx<'a, 'r, 'w>,
    schema: &'t QuerySchema,
    sources: ScratchVec<NativeOwned<'a, ir::SourceS>>,
    levels: ScratchVec<ScratchVec<ir::SrcId>>,
    params: ScratchVec<NativeOwned<'a, String>>,
    param_slot: Index<NameKey, u16>,
    values: ScratchVec<NativeOwned<'a, crate::ValuePath>>,
    group_values: Option<usize>,
    tables: ScratchVec<NativeOwned<'a, crate::QTableId>>,
    seen_tables: Index<crate::QTableId, ()>,
    nested: ScratchVec<NativeOwned<'a, ir::NestedS>>,
    nested_from: Option<&'t tir::Select>,
    nested_outputs: &'t [tir::Item],
    nested_source: Option<(ir::SrcId, ScratchVec<NativeOwned<'a, ir::NestedS>>)>,
    nested_owner: Option<nested::NestedOwner>,
    present: ScratchVec<NativeOwned<'a, u16>>,
    in_select_item: bool,
    item_beside: bool,
    union_of: Option<&'t tir::Query>,
    aggs: ScratchVec<NativeOwned<'a, ir::AggCall>>,
    agg_index: Index<u64, ScratchVec<u16>>,
    allowed: bool,
    query_depth: u32,
    condition_query: bool,
    temp_out: bool,
    single_part: bool,
    union_present: Option<ir::UnionPresent>,
}
struct Declared<'a, 't> {
    rel: NativeOwned<'a, ir::Rel>,
    joins: ScratchVec<(JoinKind, Declared<'a, 't>, &'t tir::TExpr)>,
}
impl<'c, 'a, 'r, 'w, 't> Builder<'c, 'a, 'r, 'w, 't> {
    fn new(
        ctx: &'c BuildCtx<'a, 'r, 'w>,
        statement: &'t crate::managed::statement::Statement,
        schema: &'t QuerySchema,
    ) -> BuildResult<Self> {
        ctx.checkpoint()?;
        let nested_from = match &statement.typed.kind {
            tir::StmtKind::Query(query) if statement.temp_out.is_none() => {
                tir::nested_from_select(query).filter(|select| {
                    select.sources.iter().all(|source| {
                        matches!(&source.from, tir::From::Table { id, .. }
                            if !matches!(schema.table(*id).kind, crate::TableKind::Virtual(_)))
                    })
                })
            }
            _ => None,
        };
        let nested_outputs: &[tir::Item] = match &statement.typed.kind {
            tir::StmtKind::Query(query) if nested_from.is_some() => query
                .parts
                .first()
                .map_or(&[][..], |select| select.items.as_slice()),
            _ => &[],
        };
        let mut value = Self {
            ctx,
            schema,
            sources: ctx.scratch(0)?,
            levels: ctx.scratch(0)?,
            params: ctx.scratch(0)?,
            param_slot: Index::new(),
            values: ctx.scratch(0)?,
            group_values: None,
            tables: ctx.scratch(0)?,
            seen_tables: Index::new(),
            nested: ctx.scratch(0)?,
            nested_from,
            nested_outputs,
            nested_source: None,
            nested_owner: None,
            present: ctx.scratch(0)?,
            in_select_item: false,
            item_beside: false,
            union_of: None,
            aggs: ctx.scratch(0)?,
            agg_index: Index::new(),
            allowed: false,
            query_depth: 0,
            condition_query: false,
            temp_out: statement.temp_out.is_some(),
            single_part: matches!(&statement.typed.kind, tir::StmtKind::Query(query) if query.parts.len() == 1),
            union_present: None,
        };
        for param in &statement.params {
            value.param(&param.name)?;
        }
        Ok(value)
    }
    fn statement(
        mut self,
        statement: &'t crate::managed::statement::Statement,
    ) -> BuildResult<NativeOwned<'a, ir::StmtS>> {
        let ctx = self.ctx;
        let (root, columns, allowed) = match &statement.typed.kind {
            tir::StmtKind::Drop(_) => (
                ctx.empty_rel()?,
                ctx.vector::<crate::ColumnInfo>(0)?.finish(),
                false,
            ),
            tir::StmtKind::Query(query) => {
                let (root, types) = self.query(query)?;
                let Some(first) = query.parts.first() else {
                    return Err(BuildProblem::Internal("a query without parts"));
                };
                let columns = if statement.temp_out.is_some() {
                    let mut columns = ctx.vector(first.items.len())?;
                    for (item, ty) in first.items.iter().zip(types.trusted_borrow()) {
                        let name = ctx.copy(&item.name)?;
                        let ty = ctx.copy(ty)?;
                        let column =
                            ctx.allocated(name.zip(ty))?
                                .map(|(name, ty)| crate::ColumnInfo {
                                    name,
                                    width: ty.width(),
                                    ty,
                                    nested: None,
                                });
                        ctx.push(&mut columns, column)?;
                    }
                    columns.finish()
                } else {
                    ctx.copy(&statement.columns)?
                };
                (root, columns, self.allowed)
            }
        };
        let auto_number = match &statement.typed.kind {
            tir::StmtKind::Query(query) if statement.temp_out.is_some() => {
                match query.parts.first() {
                    Some(first) => {
                        let is_auto = |item: &&tir::Item| {
                            matches!(
                                item.expr.kind,
                                tir::TKind::Func {
                                    f: query_syntax::Func::RecordAutoNumber,
                                    ..
                                }
                            )
                        };
                        if first.items.iter().filter(is_auto).count() > 1 {
                            return Err(BuildProblem::Later {
                                what: "несколько АВТОНОМЕРЗАПИСИ() в одном запросе",
                                stage: "Q3",
                            });
                        }
                        first
                            .items
                            .iter()
                            .position(|item| is_auto(&item))
                            .and_then(|i| u16::try_from(i).ok())
                    }
                    None => None,
                }
            }
            _ => None,
        };
        let static_analysis = statement.typed.static_analysis;
        let sources = ctx.finish(&mut self.sources)?;
        let values = ctx.finish(&mut self.values)?;
        let tables = ctx.finish(&mut self.tables)?;
        let nested = ctx.finish(&mut self.nested)?;
        let present = ctx.finish(&mut self.present)?;
        let params = ctx.finish(&mut self.params)?;
        let parts = ctx.allocated(root.zip(columns))?;
        let parts = ctx.allocated(parts.zip(sources))?;
        let parts = ctx.allocated(parts.zip(params))?;
        let parts = ctx.allocated(parts.zip(values))?;
        let parts = ctx.allocated(parts.zip(tables))?;
        let parts = ctx.allocated(parts.zip(nested))?;
        Ok(ctx.allocated(parts.zip(present))?.map(
            |(((((((root, columns), sources), params), values), tables), nested), present)| {
                ir::StmtS {
                    qr8: Vec::new(),
                    static_analysis,
                    to_temp: statement.temp_out.is_some(),
                    root,
                    columns,
                    sources,
                    params,
                    values,
                    tables,
                    criterion_members: Vec::new(),
                    allowed,
                    auto_number,
                    nested,
                    present,
                    present_inline: Vec::new(),
                    totals: None,
                    max_depth: 0,
                }
            },
        ))
    }
    fn param(&mut self, name: &str) -> BuildResult<u16> {
        let ctx = self.ctx;
        let key = ctx.managed(NameKey::folded(Some(ctx.arena), name))?;
        if let Some(slot) = self.param_slot.get(key.as_str()) {
            return Ok(*slot);
        }
        let slot = u16::try_from(self.params.len())
            .map_err(|_| BuildProblem::Internal("too many parameters"))?;
        ctx.scratch_push(&mut self.params, ctx.string(name)?)?;
        ctx.managed(self.param_slot.insert(Some(ctx.arena), key, slot))?;
        Ok(slot)
    }
    fn touch(&mut self, table: crate::QTableId) -> BuildResult<()> {
        let ctx = self.ctx;
        if ctx
            .managed(self.seen_tables.insert(Some(ctx.arena), table, ()))?
            .is_none()
        {
            ctx.scratch_push(&mut self.tables, ctx.scalar(table))?;
        }
        Ok(())
    }
    fn query(
        &mut self,
        query: &'t tir::Query,
    ) -> BuildResult<(NativeOwned<'a, ir::Rel>, NativeOwned<'a, Vec<crate::QType>>)> {
        self.query_depth = self
            .query_depth
            .checked_add(1)
            .ok_or_else(|| self.ctx.refuse(memory_budget::BudgetError::Overflow))?;
        let part_of = (query.parts.len() > 1).then_some(query);
        let outer = std::mem::replace(&mut self.union_of, part_of);
        let result = self.query_inner(query);
        self.union_of = outer;
        self.query_depth -= 1;
        result
    }
    fn query_inner(
        &mut self,
        query: &'t tir::Query,
    ) -> BuildResult<(NativeOwned<'a, ir::Rel>, NativeOwned<'a, Vec<crate::QType>>)> {
        let condition = std::mem::take(&mut self.condition_query);
        let ctx = self.ctx;
        let union_auto = if query.autoorder
            && query.parts.len() > 1
            && self.query_depth == 1
            && !self.temp_out
        {
            ir::uniform_union_autoorder(query, self.schema)
        } else {
            None
        };
        if query.totals.is_some() {
            return Err(BuildProblem::Later {
                what: "ИТОГИ",
                stage: "Q4",
            });
        }
        if self.query_depth == 1 {
            self.union_present = if self.temp_out {
                None
            } else {
                ir::union_presentation(query, self.schema)
            };
        }
        let Some(first) = query.parts.first() else {
            return Err(BuildProblem::Internal("a query without parts"));
        };
        let mut types = ctx.vector(first.items.len())?;
        for item in &first.items {
            ctx.push(&mut types, ctx.copy(&item.expr.ty)?)?;
        }
        if query.parts.len() == 1 {
            return Ok((
                self.select(first, Some(&query.order), query.autoorder, None)?,
                types.finish(),
            ));
        }
        if query
            .parts
            .iter()
            .any(|part| part.items.iter().any(|item| item.nested.is_some()))
        {
            if self.query_depth != 1
                || self.temp_out
                || !ir::nested_union::supported(self.schema, query)
            {
                return Err(BuildProblem::Later {
                    what: "вложенная таблица в объединении",
                    stage: "Q3",
                });
            }
            ir::nested_union::validate_order(query)
                .map_err(|what| BuildProblem::Later { what, stage: "Q3" })?;
        }
        let mut types = types.finish();
        let mut parts = ctx.vector(query.parts.len())?;
        let inside = self.query_depth != 1 || self.temp_out;
        let ordered = match condition {
            true => ir::PartOrder::None,
            false => ir::orders_parts(query, self.schema, inside, self.temp_out)
                .map_err(|what| BuildProblem::Later { what, stage: "Q3" })?,
        };
        let cut = (ordered != ir::PartOrder::None).then_some((ordered, query.order.as_slice()));
        let mut auto_sort = match union_auto {
            Some(_) => Some(ctx.vector(0)?),
            None => None,
        };
        for (index, part) in query.parts.iter().enumerate() {
            let mut rel = self.select(part, None, false, cut)?;
            if let (Some(order), Some(keys)) = (union_auto, auto_sort.as_mut()) {
                rel =
                    self.union_autoorder_part(rel, keys, order.reference_desc, order.scalar_desc)?;
            }
            ctx.parent_depth(std::iter::once(rel.depth()))?;
            ctx.push(&mut parts, rel)?;
            if index > 0 {
                let mut merged = ctx.vector(types.trusted_borrow().len())?;
                for (old, item) in types.trusted_borrow().iter().zip(&part.items) {
                    ctx.push(&mut merged, ctx.merge_type(old, &item.expr.ty)?)?;
                }
                types = merged.finish();
            }
        }
        let root = ctx.union(parts.finish(), ctx.copy(&query.unions)?)?;
        let (mut root, hierarchy) = self.hierarchy_union(query, root, types.trusted_borrow())?;
        if let Some(keys) = auto_sort {
            root = ctx.sort(root, keys.finish(), None)?;
        } else if self.query_depth != 1 && !query.autoorder {
        } else if !hierarchy && (!query.order.is_empty() || query.autoorder) {
            root = self.order_union(query, first, root, types.trusted_borrow())?;
        }
        Ok((root, types))
    }

    fn out(
        &self,
        column: usize,
        ty: NativeOwned<'a, crate::QType>,
    ) -> BuildResult<NativeOwned<'a, ir::Expr>> {
        let index =
            u16::try_from(column).map_err(|_| BuildProblem::Internal("too many columns"))?;
        self.ctx
            .expr(self.ctx.scalar(index).map(ir::ExprKind::Out), ty)
    }
    fn select(
        &mut self,
        select: &'t tir::Select,
        order: Option<&'t [tir::OrderKey]>,
        auto: bool,
        cut: Option<(ir::PartOrder, &'t [tir::OrderKey])>,
    ) -> BuildResult<NativeOwned<'a, ir::Rel>> {
        let ctx = self.ctx;
        self.allowed |= select.allowed;
        if select.items.iter().any(|item| item.nested.is_some()) {
            if self.query_depth != 1
                && !(self.query_depth == 2
                    && self
                        .nested_from
                        .is_some_and(|inner| std::ptr::eq(inner, select)))
            {
                return Err(BuildProblem::Later {
                    what: "вложенная таблица в подзапросе",
                    stage: "Q3",
                });
            }
            if self.temp_out {
                return Err(BuildProblem::Later {
                    what: "вложенная таблица во временной таблице",
                    stage: "Q3",
                });
            }
            if select.distinct || select.group.is_some() || select.having.is_some() {
                return Err(BuildProblem::Later {
                    what: "вложенная таблица в запросе с группировкой",
                    stage: "Q3",
                });
            }
        }
        let outer_values = self.group_values.take();
        let mut ids = ctx.scratch(0)?;
        let mut declared = ctx.scratch(select.sources.len())?;
        for source in &select.sources {
            let source = self.declare(source, &mut ids)?;
            ctx.scratch_push(&mut declared, source)?;
        }
        self.refuse_implicit_sections(select, order, &ids)?;
        ctx.scratch_push(&mut self.levels, ids)?;
        let outer_aggs = std::mem::replace(&mut self.aggs, ctx.scratch(0)?);
        let outer_index = std::mem::take(&mut self.agg_index);
        let outer_select_item = std::mem::replace(&mut self.in_select_item, false);
        let result = self.select_body(select, order, auto, cut, declared);
        self.group_values = outer_values;
        self.in_select_item = outer_select_item;
        self.aggs = outer_aggs;
        self.agg_index = outer_index;
        self.levels.pop();
        result
    }
    fn group_value(&self, path: &crate::ValuePath) -> Option<u16> {
        let first = self.group_values?;
        if *path == crate::ValuePath::Unknown {
            return None;
        }
        let at = self
            .values
            .get(first..)?
            .iter()
            .position(|v| v.trusted_borrow() == path)?;
        u16::try_from(first.checked_add(at)?).ok()
    }
    fn refuse_implicit_sections(
        &mut self,
        select: &'t tir::Select,
        order: Option<&'t [tir::OrderKey]>,
        ids: &ScratchVec<ir::SrcId>,
    ) -> BuildResult<()> {
        use crate::ir::implicit_tabular::{
            ImplicitWork, match_implicit_section, push_select_work, step_work,
        };
        let ctx = self.ctx;
        let mut work: ScratchVec<ImplicitWork<'t>> = ctx.scratch(0)?;
        push_select_work(select, order, &[], 0, &mut |item| {
            ctx.scratch_push(&mut work, item)
        })?;
        while let Some(item) = work.pop() {
            ctx.checkpoint()?;
            step_work(
                item,
                &mut |next| ctx.scratch_push(&mut work, next),
                &mut |source, col, derefs| {
                    let Some(&owner_src) = ids.get(usize::from(source)) else {
                        return Ok(());
                    };
                    let owner_table = match self
                        .sources
                        .get(owner_src.0 as usize)
                        .map(|s| &s.trusted_borrow().kind)
                    {
                        Some(ir::SrcKind::Table(table)) => Some(*table),
                        _ => None,
                    };
                    let col_sel = match col {
                        tir::Col::Field(id) => ir::ColSel::Field(id),
                        tir::Col::Column(index) => ir::ColSel::Column(index),
                    };
                    let access = match_implicit_section(
                        self.schema,
                        owner_src,
                        owner_table,
                        col_sel,
                        derefs,
                    );
                    match access {
                        Some(_) => Err(BuildProblem::Later {
                            what: "поле табличной части через владельца",
                            stage: "Q3",
                        }),
                        None => Ok(()),
                    }
                },
            )?;
        }
        Ok(())
    }
    fn select_body(
        &mut self,
        select: &'t tir::Select,
        order: Option<&'t [tir::OrderKey]>,
        auto: bool,
        cut: Option<(ir::PartOrder, &'t [tir::OrderKey])>,
        mut declared: ScratchVec<Declared<'a, 't>>,
    ) -> BuildResult<NativeOwned<'a, ir::Rel>> {
        let ctx = self.ctx;
        declared.reverse();
        let mut from = None;
        while let Some(source) = declared.pop() {
            let r = self.assemble(source)?;
            from = Some(match from {
                None => r,
                Some(l) => {
                    let on = ctx.expr(
                        ctx.scalar(true)
                            .map(crate::QValue::Bool)
                            .map(ir::ExprKind::Lit),
                        ctx.copy(&crate::QType::boolean())?,
                    )?;
                    ctx.join(JoinKind::Inner, l, r, on)?
                }
            });
        }
        let mut root = match from {
            Some(root) => root,
            None => ctx.empty_rel()?,
        };
        if let Some(input) = &select.where_ {
            let pred = self.expr(input)?;
            root = ctx.filter(root, pred)?;
        }
        let forwarding = self.query_depth == 2
            && self
                .nested_from
                .is_some_and(|inner| std::ptr::eq(inner, select));
        if select.group.is_some() {
            self.group_values = Some(self.values.len());
        }
        let mut exprs = ctx.vector(select.items.len())?;
        let prev_select_item = std::mem::replace(&mut self.in_select_item, true);
        for (col, item) in select.items.iter().enumerate() {
            let expr = if item.nested.is_some() {
                let retain = !forwarding
                    || self.nested_outputs.iter().any(|output| {
                        tir::forwarded_nested_column(output)
                            .is_some_and(|column| usize::from(column) == col)
                    });
                self.nested_item(item, col, retain)?
            } else if let Some(expr) = self.forward_nested(item, col)? {
                expr
            } else if let Some(expr) = self.presentation_item(select, item, col)? {
                expr
            } else {
                self.item_beside =
                    (self.union_of).is_some_and(|q| ir::beside_others(self.schema, q, item, col));
                let expr = self.expr(&item.expr);
                self.item_beside = false;
                expr?
            };
            ctx.parent_depth(std::iter::once(expr.depth()))?;
            ctx.push(&mut exprs, expr)?;
        }
        self.in_select_item = prev_select_item;
        let mut exprs = exprs.finish();
        let mut having = match &select.having {
            Some(h) => Some(self.expr(h)?),
            None => None,
        };
        let aggregated = select.group.is_some() || select.having.is_some() || !self.aggs.is_empty();
        let mut hidden: ScratchVec<NativeOwned<'a, ir::Expr>> = ctx.scratch(0)?;
        let mut sort = ctx.vector(0)?;
        let mut hier: Option<(u16, u16)> = None;
        let mut by_reference: Option<bool> = None;
        let mut reading_desc = false;
        let mut items_index: Option<Index<u64, ScratchVec<usize>>> = None;
        if let Some(order) = order.filter(|order| !order.is_empty()) {
            let is_hier = |key: &tir::OrderKey| {
                matches!(
                    key.dir,
                    query_syntax::ast::OrderDir::Hierarchy
                        | query_syntax::ast::OrderDir::HierarchyDesc
                )
            };
            let hierarchy = order.iter().any(is_hier);
            let scalar =
                |key: &tir::OrderKey| key.expr.ty.refs.is_empty() && key.expr.ty.others.is_empty();
            let through_reference = |key: &tir::OrderKey| matches!(&key.expr.kind, tir::TKind::Field { derefs, .. } if !derefs.is_empty());
            let plain_root =
                self.query_depth == 1 && !self.temp_out && self.single_part && !auto && !aggregated;
            let reachable = plain_root
                && matches!(select.sources.as_slice(), [source] if source.joins.is_empty())
                && !order
                    .iter()
                    .any(|k| matches!(k.dir, query_syntax::ast::OrderDir::HierarchyDesc));
            let turned_between = order.iter().rposition(is_hier).is_some_and(|last| {
                let keys = order.get(..=last).unwrap_or_default();
                !keys.iter().all(is_hier)
                    && keys
                        .iter()
                        .any(|k| matches!(k.dir, query_syntax::ast::OrderDir::Hierarchy))
                    && keys
                        .iter()
                        .any(|k| matches!(k.dir, query_syntax::ast::OrderDir::HierarchyDesc))
            });
            let paired_hierarchy = matches!(order, [leading, suffixes @ ..] if !suffixes.is_empty()
                && is_hier(leading)
                && plain_root
                && !turned_between
                && suffixes.iter().all(scalar)
                && order.iter().all(|key| {
                    matches!(&key.expr.kind, tir::TKind::Field { level: 0, source: 0, .. })
                })
                && (!suffixes.iter().any(is_hier) || scalar(leading))
                && (!order.iter().any(through_reference) || order.iter().all(is_hier))
                && matches!(select.sources.as_slice(), [source]
                    if source.joins.is_empty()
                        && matches!(&source.from, tir::From::Table { id, .. }
                            if order.iter().all(through_reference)
                                || matches!(self.schema.table(*id).kind, crate::schema::TableKind::Object(_))
                                    && self.role_field(*id, crate::schema::StdRole::Ref).is_some()
                                    && self.role_field(*id, crate::schema::StdRole::Parent).is_some())));
            if hierarchy && self.query_depth == 1 && self.temp_out {
                return Err(BuildProblem::Later {
                    what: "ПОМЕСТИТЬ с сортировкой ИЕРАРХИЯ",
                    stage: "Q3",
                });
            }
            let in_subquery = self.query_depth > 1;
            if hierarchy
                && (aggregated
                    || select.distinct
                    || (order.len() != 1 && !paired_hierarchy && !in_subquery))
            {
                return Err(BuildProblem::Later {
                    what: "ИЕРАРХИЯ с несколькими ключами или группировкой",
                    stage: "Q3",
                });
            }
            for key in order {
                let desc = matches!(
                    key.dir,
                    query_syntax::ast::OrderDir::Desc | query_syntax::ast::OrderDir::HierarchyDesc
                );
                let (base, col) = match key.col {
                    Some(col) => {
                        let item = select.items.get(col).ok_or(BuildProblem::Internal(
                            "an order key names a missing column",
                        ))?;
                        if item.nested.is_some() {
                            return Err(BuildProblem::Later {
                                what: "сортировка по вложенной таблице",
                                stage: "Q3",
                            });
                        }
                        if u16::try_from(col).is_ok_and(|col| {
                            self.present.iter().any(|c| *c.trusted_borrow() == col)
                        }) || exprs.trusted_borrow().get(col).is_some_and(|e| {
                            matches!(
                                e.kind,
                                ir::ExprKind::Func {
                                    f: query_syntax::Func::Presentation
                                        | query_syntax::Func::RefPresentation,
                                    ..
                                }
                            )
                        }) {
                            return Err(BuildProblem::Later {
                                what: "сортировка по представлению",
                                stage: "Q3",
                            });
                        }
                        let e = exprs
                            .trusted_borrow()
                            .get(col)
                            .ok_or(BuildProblem::Internal(
                                "an order key names a missing column",
                            ))?;
                        (self.copy_expr(e)?, Some(col))
                    }
                    None => {
                        let e = self.expr(&key.expr)?;
                        if items_index.is_none() {
                            let mut index = Index::new();
                            for (slot, item) in exprs.trusted_borrow().iter().enumerate() {
                                bucket_push(ctx, &mut index, expression_hash(item), slot)?;
                            }
                            items_index = Some(index);
                        }
                        let wanted = expression_hash(e.trusted_borrow());
                        let same = items_index
                            .as_ref()
                            .and_then(|index| index.get(&wanted))
                            .and_then(|bucket| {
                                bucket.iter().copied().find(|&slot| {
                                    exprs.trusted_borrow().get(slot).map(|item| &item.kind)
                                        == Some(&e.trusted_borrow().kind)
                                })
                            });
                        (e, same)
                    }
                };
                if !in_subquery
                    && matches!(
                        key.dir,
                        query_syntax::ast::OrderDir::Hierarchy
                            | query_syntax::ast::OrderDir::HierarchyDesc
                    )
                {
                    let reached = if reachable {
                        self.deref_hierarchy(base.trusted_borrow())?
                    } else {
                        None
                    };
                    if reached.is_none()
                        && autoorder::last_deref_targets(base.trusted_borrow())
                            .iter()
                            .any(|(table, _)| {
                                self.role_field(*table, crate::schema::StdRole::Parent)
                                    .is_some()
                            })
                    {
                        return Err(BuildProblem::Later {
                            what: "ИЕРАРХИЯ по полю через разыменование",
                            stage: "Q3",
                        });
                    }
                    let pair = match (reached, autoorder::first_src(base.trusted_borrow())) {
                        (Some(pair), _) => Some(pair),
                        (None, Some(src)) => self.hierarchy_of(src)?,
                        (None, None) => None,
                    };
                    if pair.is_some() && base.trusted_borrow().ty.refs.is_empty() {
                        by_reference = Some(desc);
                    }
                    match pair {
                        Some((id, parent)) if hier.is_some() => {
                            let same = hier.is_some_and(|(i, p)| {
                                let at = |slot: u16| {
                                    usize::from(slot)
                                        .checked_sub(select.items.len())
                                        .and_then(|k| hidden.get(k))
                                        .map(|e| &e.trusted_borrow().kind)
                                };
                                at(i) == Some(&id.trusted_borrow().kind)
                                    && at(p) == Some(&parent.trusted_borrow().kind)
                            });
                            if !same {
                                return Err(BuildProblem::Later {
                                    what: "несколько ключей ИЕРАРХИЯ по разным иерархиям",
                                    stage: "Q3",
                                });
                            }
                        }
                        Some((id, parent)) => {
                            reading_desc = desc;
                            hier = Some((
                                push_hidden(ctx, &mut hidden, select.items.len(), id)?,
                                push_hidden(ctx, &mut hidden, select.items.len(), parent)?,
                            ));
                        }
                        None if base
                            .trusted_borrow()
                            .ty
                            .refs
                            .iter()
                            .any(|a| self.schema.hierarchical_table(*a).is_some()) =>
                        {
                            return Err(BuildProblem::Later {
                                what: "ИЕРАРХИЯ по ссылке вне таблицы объекта",
                                stage: "Q3",
                            });
                        }
                        None => {}
                    }
                }
                if auto && !base.trusted_borrow().ty.refs.is_empty() {
                    let mut keys = self.auto_keys(base.trusted_borrow())?;
                    keys.reverse();
                    while let Some(key) = keys.pop() {
                        self.hidden_sort(&mut hidden, &mut sort, select.items.len(), key, desc)?;
                    }
                    continue;
                }
                if let Some(order_expr) = self.chart_code_order_expr(base.trusted_borrow())? {
                    let order_expr = if aggregated {
                        let ty = ctx.copy(&order_expr.trusted_borrow().ty)?;
                        let call = self.aggregate_call(
                            query_syntax::Func::Min,
                            false,
                            Some(order_expr),
                            ty.trusted_borrow(),
                        )?;
                        let idx = self.agg(call)?;
                        ctx.expr(ctx.scalar(idx).map(ir::ExprKind::AggRef), ty)?
                    } else {
                        order_expr
                    };
                    self.hidden_sort(&mut hidden, &mut sort, select.items.len(), order_expr, desc)?;
                    continue;
                }
                let ty = ctx.copy(&base.trusted_borrow().ty)?;
                let col = match col {
                    Some(col) => col,
                    None => usize::from(push_hidden(ctx, &mut hidden, select.items.len(), base)?),
                };
                let e = self.out(col, ty)?;
                ctx.parent_depth(std::iter::once(e.depth()))?;
                ctx.push(&mut sort, e.map(|expr| ir::SortKey { expr, desc }))?;
            }
            if let (Some(desc), Some((id, _))) = (by_reference, hier) {
                let column = usize::from(id)
                    .checked_sub(select.items.len())
                    .and_then(|k| hidden.get(k))
                    .ok_or(BuildProblem::Internal("a hierarchy without its column"))?;
                let ty = ctx.copy(&column.trusted_borrow().ty)?;
                let e = self.out(usize::from(id), ty)?;
                ctx.parent_depth(std::iter::once(e.depth()))?;
                ctx.push(&mut sort, e.map(|expr| ir::SortKey { expr, desc }))?;
            }
        } else if auto && !aggregated && !select.distinct {
            let source = self.levels.last().and_then(|ids| ids.first()).copied();
            if let Some(src) = source
                && let Some(mut main) = self.main_order(src, select)?
            {
                if let Some((id, parent)) = main.hier {
                    hier = Some((
                        push_hidden(ctx, &mut hidden, select.items.len(), id)?,
                        push_hidden(ctx, &mut hidden, select.items.len(), parent)?,
                    ));
                }
                main.keys.reverse();
                while let Some(key) = main.keys.pop() {
                    let mut keys = self.auto_keys(key.trusted_borrow())?;
                    keys.reverse();
                    while let Some(key) = keys.pop() {
                        self.hidden_sort(&mut hidden, &mut sort, select.items.len(), key, false)?;
                    }
                }
            }
        } else if auto && aggregated {
            if let Some(sets) = &select.group {
                if sets.len() > 1 {
                    return Err(BuildProblem::Later {
                        what: "АВТОУПОРЯДОЧИВАНИЕ с несколькими наборами группировки",
                        stage: "Q3",
                    });
                }
                for group in sets.iter().flatten() {
                    let key = self.expr(group)?;
                    let refs = !key.trusted_borrow().ty.refs.is_empty();
                    let mut keys = self.auto_keys(key.trusted_borrow())?;
                    keys.reverse();
                    while let Some(key) = keys.pop() {
                        self.hidden_sort(&mut hidden, &mut sort, select.items.len(), key, false)?;
                    }
                    if refs {
                        self.hidden_sort(&mut hidden, &mut sort, select.items.len(), key, false)?;
                    }
                }
            }
        } else if auto {
            return Err(BuildProblem::Later {
                what: "АВТОУПОРЯДОЧИВАНИЕ с РАЗЛИЧНЫЕ",
                stage: "Q3",
            });
        }
        if aggregated && select.items.iter().any(|item| item.nested.is_some()) {
            return Err(BuildProblem::Later {
                what: "вложенная таблица в запросе с группировкой",
                stage: "Q3",
            });
        }
        if aggregated {
            let mut keys = ctx.scratch(0)?;
            let mut index = Index::new();
            let mut ref_index: Index<u64, ScratchVec<(u16, usize)>> = Index::new();
            let mut raw_sets: ScratchVec<ScratchVec<u16>> =
                ctx.scratch(select.group.as_ref().map_or(0, Vec::len))?;
            let mut value_keys: ScratchVec<u16> = ctx.scratch(0)?;
            if let Some(group) = &select.group {
                for set in group {
                    let mut slots = ctx.scratch(set.len())?;
                    for key in set {
                        let constant = matches!(key.kind, tir::TKind::Value(_));
                        let values = self.group_values;
                        if constant {
                            self.group_values = None;
                        }
                        let e = self.expr(key)?;
                        self.group_values = values;
                        let slot = if constant || !has_value(e.trusted_borrow()) {
                            push_key(ctx, &mut keys, &mut index, e)?
                        } else if let Some(slot) = value_key(&keys, &value_keys, e.trusted_borrow())
                        {
                            slot
                        } else {
                            let slot = u16::try_from(keys.len())
                                .map_err(|_| BuildProblem::Internal("too many grouping keys"))?;
                            ctx.parent_depth(std::iter::once(e.depth()))?;
                            ctx.scratch_push(&mut keys, e)?;
                            ctx.scratch_push(&mut value_keys, slot)?;
                            slot
                        };
                        ctx.scratch_push(&mut slots, slot)?;
                    }
                    ctx.scratch_push(&mut raw_sets, slots)?;
                }
            }
            let explicit_keys = keys.len();
            let own = self.levels.last().map_or(&[][..], |ids| &ids[..]);
            let mut ref_grouped: Index<ir::SrcId, u16> = Index::new();
            for (slot, key) in keys.iter().enumerate() {
                let Ok(slot) = u16::try_from(slot) else {
                    continue;
                };
                let key = key.trusted_borrow();
                if let ir::ExprKind::Col {
                    src,
                    col: ir::ColSel::Field(f),
                } = &key.kind
                    && own.contains(src)
                    && let Some(ir::SrcKind::Table(qt)) = self
                        .sources
                        .get(src.0 as usize)
                        .map(|s| &s.trusted_borrow().kind)
                    && matches!(
                        self.schema.table(*qt).kind,
                        crate::schema::TableKind::Object(_)
                    )
                    && self.schema.field(*qt, *f).is_some_and(|field| {
                        field.role == crate::schema::FieldRole::Std(crate::schema::StdRole::Ref)
                    })
                    && ref_grouped.get(src).is_none()
                {
                    ctx.managed(ref_grouped.insert(Some(ctx.arena), *src, slot))?;
                }
                if key.ty.refs.is_empty() || value_keys.contains(&slot) {
                    continue;
                }
                let ir::ExprKind::Deref { steps, .. } = &key.kind else {
                    continue;
                };
                let mut len = steps.len();
                while len > 0
                    && steps
                        .get(len - 1)
                        .is_some_and(|step| crate::sema::select::is_ref_deref(self.schema, step))
                {
                    len -= 1;
                    if let Some(hash) = hash::deref_prefix(key, len) {
                        bucket_push(ctx, &mut ref_index, hash, (slot, len))?;
                    }
                }
            }
            if !ref_grouped.is_empty() {
                let mut pending: ScratchVec<(u16, &ir::Expr)> = ctx.scratch(0)?;
                let mut err: Option<BuildProblem> = None;
                for e in exprs
                    .trusted_borrow()
                    .iter()
                    .chain(having.iter().map(NativeOwned::trusted_borrow))
                    .chain(hidden.iter().map(NativeOwned::trusted_borrow))
                {
                    ir::visit_expr_in_place(e, true, &mut |n| {
                        if err.is_some() {
                            return;
                        }
                        if let ir::ExprKind::Col {
                            src,
                            col: ir::ColSel::Field(_),
                        } = &n.kind
                            && let Some(&ref_slot) = ref_grouped.get(src)
                            && let Err(problem) = ctx.scratch_push(&mut pending, (ref_slot, n))
                        {
                            err = Some(problem);
                        }
                    });
                }
                if let Some(problem) = err {
                    return Err(problem);
                }
                for &(ref_slot, col_expr) in &pending[..] {
                    let copied = self.copy_expr(col_expr)?;
                    let dep_slot = push_key(ctx, &mut keys, &mut index, copied)?;
                    if usize::from(dep_slot) >= explicit_keys {
                        for set in &mut raw_sets[..] {
                            if set.contains(&ref_slot) && !set.contains(&dep_slot) {
                                ctx.scratch_push(set, dep_slot)?;
                            }
                        }
                    }
                }
            }
            let rekey = super::rebuild::Rebuild {
                ctx,
                keys: &keys,
                index: &index,
                ref_index: &ref_index,
                own,
                anchor: own.first().copied(),
                in_sub: false,
                replace: true,
                allow_prefix: select.group.as_ref().is_some_and(|group| group.len() == 1),
                explicit_keys,
            };
            if value_keys.is_empty() {
                exprs = rekey.exprs(exprs.trusted_borrow())?;
            } else {
                let mut output = ctx.vector(exprs.trusted_borrow().len())?;
                for (i, e) in exprs.trusted_borrow().iter().enumerate() {
                    let whole = !select
                        .items
                        .get(i)
                        .is_some_and(|item| is_presentation(&item.expr));
                    let key = if whole {
                        value_key(&keys, &value_keys, e)
                    } else {
                        None
                    };
                    let e = match key {
                        Some(key) => {
                            ctx.expr(ctx.scalar(key).map(ir::ExprKind::KeyRef), ctx.copy(&e.ty)?)?
                        }
                        None => rekey.expr(e)?,
                    };
                    ctx.parent_depth(std::iter::once(e.depth()))?;
                    ctx.push(&mut output, e)?;
                }
                exprs = output.finish();
            }
            if let Some(old) = &having {
                having = Some(rekey.expr(old.trusted_borrow())?);
            }
            for item in &mut hidden[..] {
                let e = item.trusted_borrow();
                let new = match value_key(&keys, &value_keys, e) {
                    Some(key) => {
                        ctx.expr(ctx.scalar(key).map(ir::ExprKind::KeyRef), ctx.copy(&e.ty)?)?
                    }
                    None => rekey.expr(e)?,
                };
                *item = new;
            }
            if exprs
                .trusted_borrow()
                .iter()
                .chain(having.iter().map(NativeOwned::trusted_borrow))
                .chain(hidden.iter().map(NativeOwned::trusted_borrow))
                .any(|e| rekey.correlated(e))
            {
                return Err(BuildProblem::Later {
                    what: "коррелированный подзапрос над группировкой",
                    stage: "Q3",
                });
            }
            if !value_keys.is_empty()
                && exprs
                    .trusted_borrow()
                    .iter()
                    .chain(having.iter().map(NativeOwned::trusted_borrow))
                    .chain(hidden.iter().map(NativeOwned::trusted_borrow))
                    .any(|e| reads(e, own))
            {
                return Err(BuildProblem::Later {
                    what: "ключ группировки с ЗНАЧЕНИЕ внутри другого выражения",
                    stage: "Q3",
                });
            }
            for agg in &mut self.aggs[..] {
                let old = agg.trusted_borrow();
                if old.f != query_syntax::Func::GroupedBy {
                    continue;
                }
                let slot = old
                    .arg
                    .as_ref()
                    .and_then(|arg| rekey.find(arg))
                    .filter(|&slot| usize::from(slot) < explicit_keys)
                    .ok_or(BuildProblem::Later {
                        what: "СГРУППИРОВАНОПО по выражению вне группировки",
                        stage: "Q3",
                    })?;
                let arg = ctx
                    .expr(
                        ctx.scalar(()).map(|()| {
                            ir::ExprKind::Lit(crate::QValue::Number(bsl_prim::Number::from_u64(
                                u64::from(slot),
                            )))
                        }),
                        ctx.copy(&crate::QType::num(crate::types::NumQ {
                            digits: 5,
                            scale: 0,
                            nonneg: true,
                        }))?,
                    )?
                    .map(Some);
                let ty = ctx.copy(&old.ty)?;
                *agg = ctx.allocated(arg.zip(ty))?.map(|(arg, ty)| ir::AggCall {
                    f: query_syntax::Func::GroupedBy,
                    distinct: false,
                    arg,
                    ty,
                });
            }
            let sets = if raw_sets.len() > 1 {
                let mut sets = ctx.vector(raw_sets.len())?;
                for set in &raw_sets[..] {
                    let mut slots = ctx.vector(set.len())?;
                    for &slot in &set[..] {
                        ctx.push(&mut slots, ctx.scalar(slot))?;
                    }
                    ctx.push(&mut sets, slots.finish())?;
                }
                drop(raw_sets);
                sets.finish().map(Some)
            } else {
                drop(raw_sets);
                ctx.scalar(()).map(|()| None)
            };
            let keys = ctx.finish(&mut keys)?;
            let aggs = ctx.finish(&mut self.aggs)?;
            root = ctx.aggregate(root, keys, sets, aggs)?;
            if let Some(having) = having {
                root = ctx.filter(root, having)?;
            }
        }
        let mut top = select.top;
        let reading = match (hier, top) {
            (Some((id, parent)), Some(n)) if self.query_depth == 1 && !self.temp_out => {
                let mut keys = ctx.vector(2)?;
                for slot in [parent, id] {
                    let column = usize::from(slot)
                        .checked_sub(select.items.len())
                        .and_then(|k| hidden.get(k))
                        .ok_or(BuildProblem::Internal("a hierarchy without its column"))?;
                    let ty = ctx.copy(&column.trusted_borrow().ty)?;
                    let e = self.out(usize::from(slot), ty)?;
                    ctx.parent_depth(std::iter::once(e.depth()))?;
                    let desc = reading_desc;
                    ctx.push(&mut keys, e.map(|expr| ir::SortKey { expr, desc }))?;
                }
                top = None;
                Some((keys, n))
            }
            _ => None,
        };
        if !hidden.is_empty() {
            let capacity = exprs
                .trusted_borrow()
                .len()
                .checked_add(hidden.len())
                .ok_or_else(|| ctx.refuse(memory_budget::BudgetError::Overflow))?;
            let mut output = ctx.vector(capacity)?;
            for e in exprs.trusted_borrow() {
                let e = self.copy_expr(e)?;
                ctx.parent_depth(std::iter::once(e.depth()))?;
                ctx.push(&mut output, e)?;
            }
            hidden.reverse();
            while let Some(e) = hidden.pop() {
                ctx.parent_depth(std::iter::once(e.depth()))?;
                ctx.push(&mut output, e)?;
            }
            exprs = output.finish();
        }
        root = ctx.project(root, exprs)?;
        if select.distinct {
            let depth = ctx.parent_depth(std::iter::once(root.depth()))?;
            root = ctx.boxed(root)?.map(ir::Rel::Distinct).set_depth(depth);
        }
        if let Some((keys, n)) = reading {
            root = ctx.sort(root, keys.finish(), None)?;
            let depth = ctx.parent_depth(std::iter::once(root.depth()))?;
            root = ctx
                .boxed(root)?
                .map(|input| ir::Rel::Top { input, n })
                .set_depth(depth);
        }
        if !sort.items().is_empty() {
            root = ctx.sort(root, sort.finish(), hier)?;
        }
        if let (Some((ir::PartOrder::Tree { desc }, _)), Some(_)) = (cut, top) {
            let width = select.items.len();
            let mut keys = ctx.vector(2)?;
            for col in [width.saturating_add(1), width] {
                let expr = self.out(col, ctx.copy(&crate::QType::default())?)?;
                ctx.parent_depth(std::iter::once(expr.depth()))?;
                ctx.push(&mut keys, expr.map(|expr| ir::SortKey { expr, desc }))?;
            }
            root = ctx.sort(root, keys.finish(), None)?;
        } else if let (Some((_, order)), Some(_)) = (cut, top) {
            let mut keys = ctx.vector(order.len())?;
            for key in order {
                let col = key.col.ok_or(BuildProblem::Internal(
                    "an order key of a union outside the select list",
                ))?;
                let ty = match select.items.get(col) {
                    Some(item) => ctx.copy(&item.expr.ty)?,
                    None => ctx.copy(&crate::QType::default())?,
                };
                let expr = self.out(col, ty)?;
                ctx.parent_depth(std::iter::once(expr.depth()))?;
                let desc = matches!(
                    key.dir,
                    query_syntax::ast::OrderDir::Desc | query_syntax::ast::OrderDir::HierarchyDesc
                );
                ctx.push(&mut keys, expr.map(|expr| ir::SortKey { expr, desc }))?;
            }
            root = ctx.sort(root, keys.finish(), None)?;
        }
        if let Some(n) = top {
            let depth = ctx.parent_depth(std::iter::once(root.depth()))?;
            root = ctx
                .boxed(root)?
                .map(|input| ir::Rel::Top { input, n })
                .set_depth(depth);
        }
        Ok(root)
    }
    fn hidden_sort(
        &self,
        hidden: &mut ScratchVec<NativeOwned<'a, ir::Expr>>,
        sort: &mut crate::managed::NativeVec<'a, ir::SortKey>,
        visible: usize,
        key: NativeOwned<'a, ir::Expr>,
        desc: bool,
    ) -> BuildResult<()> {
        let ctx = self.ctx;
        let ty = ctx.copy(&key.trusted_borrow().ty)?;
        let slot = push_hidden(ctx, hidden, visible, key)?;
        let expr = self.out(usize::from(slot), ty)?;
        ctx.parent_depth(std::iter::once(expr.depth()))?;
        ctx.push(sort, expr.map(|expr| ir::SortKey { expr, desc }))
    }
    fn declare(
        &mut self,
        source: &'t tir::Source,
        ids: &mut ScratchVec<ir::SrcId>,
    ) -> BuildResult<Declared<'a, 't>> {
        let ctx = self.ctx;
        let slot = self.sources.len();
        let id =
            ir::SrcId(u32::try_from(slot).map_err(|_| BuildProblem::Internal("too many sources"))?);
        ctx.scratch_push(ids, id)?;
        let placeholder = ctx
            .vector::<crate::QType>(0)?
            .finish()
            .map(|columns| ir::SourceS {
                id,
                all_fields: source.all_fields,
                kind: ir::SrcKind::Subquery { columns },
            });
        ctx.scratch_push(&mut self.sources, placeholder)?;
        let (kind, rel) = match &source.from {
            tir::From::Table { id: table, .. } => {
                match self.schema.table(*table).kind {
                    crate::TableKind::Virtual(
                        crate::VtKind::TaskByPerformer | crate::VtKind::FilterCriterion,
                    ) => {
                        return Err(BuildProblem::Later {
                            what: "Q7d-ManagedExpansion",
                            stage: "Q7d",
                        });
                    }
                    crate::TableKind::Virtual(v) if v != crate::VtKind::BusinessProcessPoints => {
                        return Err(BuildProblem::Later {
                            what: "виртуальные таблицы",
                            stage: "Q5",
                        });
                    }
                    crate::TableKind::Changes => {
                        return Err(BuildProblem::Later {
                            what: ".Изменения",
                            stage: "Q5",
                        });
                    }
                    _ => {}
                }
                self.touch(*table)?;
                let kind = ctx.scalar(*table).map(ir::SrcKind::Table);
                let depth = ctx.parent_depth(std::iter::empty())?;
                let rel = ctx
                    .scalar(*table)
                    .map(|table| ir::Rel::Scan { src: id, table })
                    .set_depth(depth);
                (kind, rel)
            }
            tir::From::Temp(table) => {
                let columns = self.temp_columns(table)?;
                let stored = self.temp_stored(table)?;
                let kind = ctx
                    .allocated(columns.zip(stored))?
                    .map(|(columns, stored)| ir::SrcKind::Temp { columns, stored });
                let depth = ctx.parent_depth(std::iter::empty())?;
                let rel = ctx
                    .copy(&table.name)?
                    .map(|name| ir::Rel::TempScan { src: id, name })
                    .set_depth(depth);
                (kind, rel)
            }
            tir::From::Param { name, schema } => {
                let param = self.param(name)?;
                let columns = self.temp_columns(schema)?;
                let stored = self.temp_stored(schema)?;
                let kind = ctx
                    .allocated(columns.zip(stored))?
                    .map(|(columns, stored)| ir::SrcKind::Temp { columns, stored });
                let depth = ctx.parent_depth(std::iter::empty())?;
                let rel = ctx
                    .scalar(param)
                    .map(|param| ir::Rel::ParamScan { src: id, param })
                    .set_depth(depth);
                (kind, rel)
            }
            tir::From::Subquery(query) => {
                let forwarding = self.query_depth == 1
                    && query.parts.first().is_some_and(|select| {
                        self.nested_from
                            .is_some_and(|inner| std::ptr::eq(inner, select))
                    });
                let (input, columns) = if forwarding {
                    let outer = std::mem::replace(&mut self.nested, ctx.scratch(0)?);
                    let built = self.query(query);
                    let recipes = std::mem::replace(&mut self.nested, outer);
                    self.nested_source = Some((id, recipes));
                    built?
                } else {
                    self.query(query)?
                };
                let kind = columns.map(|columns| ir::SrcKind::Subquery { columns });
                (kind, ctx.subquery(id, input)?)
            }
        };
        let replacement = kind.map(|kind| ir::SourceS {
            id,
            kind,
            all_fields: source.all_fields,
        });
        let entry = self
            .sources
            .get_mut(slot)
            .ok_or(BuildProblem::Internal("too many sources"))?;
        *entry = replacement;
        let mut joins = ctx.scratch(source.joins.len())?;
        for join in &source.joins {
            let right = self.declare(&join.right, ids)?;
            ctx.scratch_push(&mut joins, (join.kind, right, &join.on))?;
        }
        Ok(Declared { rel, joins })
    }
    fn temp_columns(
        &self,
        schema: &crate::TempSchema,
    ) -> BuildResult<NativeOwned<'a, Vec<crate::QType>>> {
        let ctx = self.ctx;
        let mut columns = ctx.vector(schema.columns.len())?;
        for column in &schema.columns {
            let ty = ctx.copy(&column.ty)?.map(Option::unwrap_or_default);
            ctx.push(&mut columns, ty)?;
        }
        Ok(columns.finish())
    }
    fn temp_stored(
        &self,
        schema: &crate::TempSchema,
    ) -> BuildResult<NativeOwned<'a, Vec<Option<crate::NumQ>>>> {
        let ctx = self.ctx;
        let mut stored = ctx.vector(schema.columns.len())?;
        for column in &schema.columns {
            ctx.push(&mut stored, ctx.scalar(column.stored))?;
        }
        Ok(stored.finish())
    }
    fn assemble(&mut self, source: Declared<'a, 't>) -> BuildResult<NativeOwned<'a, ir::Rel>> {
        let Declared { mut rel, mut joins } = source;
        joins.reverse();
        while let Some((kind, right, on)) = joins.pop() {
            let right = self.assemble(right)?;
            let on = self.expr(on)?;
            rel = self.ctx.join(kind, rel, right, on)?;
        }
        Ok(rel)
    }
    fn field(
        &mut self,
        ty: &crate::QType,
        level: u16,
        source: u16,
        col: tir::Col,
        derefs: &[tir::Deref],
    ) -> BuildResult<NativeOwned<'a, ir::Expr>> {
        if let Some(rewritten) = self.rewrite_nested_owner_field(ty, level, source, col, derefs)? {
            return Ok(rewritten);
        }
        let ctx = self.ctx;
        if self.in_select_item
            && let Some(ref_expr) = self.presentation_of_field(level, source, col, derefs)?
        {
            return self.presented_field(ref_expr, ty);
        }
        let ids = self
            .levels
            .len()
            .checked_sub(1 + usize::from(level))
            .and_then(|i| self.levels.get(i))
            .ok_or(BuildProblem::Internal(
                "a field of a level that is not visible",
            ))?;
        let src = ids
            .get(usize::from(source))
            .copied()
            .ok_or(BuildProblem::Internal("a field of a missing source"))?;
        let col = match col {
            tir::Col::Field(id) => ir::ColSel::Field(id),
            tir::Col::Column(index) => ir::ColSel::Column(index),
        };
        let base_ty = if derefs.is_empty() {
            ctx.copy(ty)?
        } else {
            self.column_type(src, col)?
        };
        let base = ctx.expr(
            ctx.scalar((src, col))
                .map(|(src, col)| ir::ExprKind::Col { src, col }),
            base_ty,
        )?;
        if derefs.is_empty() {
            return Ok(base);
        }
        let mut steps = ctx.vector(derefs.len())?;
        for deref in derefs {
            for &(table, _) in &deref.targets {
                self.touch(table)?;
            }
            ctx.push(&mut steps, ctx.copy(deref)?)?;
        }
        ctx.parent_depth(std::iter::once(base.depth()))?;
        let base = ctx.boxed(base)?;
        let kind = ctx
            .allocated(base.zip(steps.finish()))?
            .map(|(base, steps)| ir::ExprKind::Deref { base, steps });
        ctx.expr(kind, ctx.copy(ty)?)
    }
    fn column_type(
        &self,
        src: ir::SrcId,
        col: ir::ColSel,
    ) -> BuildResult<NativeOwned<'a, crate::QType>> {
        let ctx = self.ctx;
        let ty = self
            .sources
            .get(src.0 as usize)
            .map(|v| v.trusted_borrow())
            .and_then(|source| match (&source.kind, col) {
                (ir::SrcKind::Table(table), ir::ColSel::Field(field)) => {
                    self.schema.field(*table, field).map(|field| &field.ty)
                }
                (
                    ir::SrcKind::Subquery { columns } | ir::SrcKind::Temp { columns, .. },
                    ir::ColSel::Column(index),
                ) => columns.get(usize::from(index)),
                _ => None,
            });
        match ty {
            Some(ty) => ctx.copy(ty),
            None => ctx.copy(&crate::QType::default()),
        }
    }
    fn aggregate_call(
        &self,
        f: query_syntax::Func,
        distinct: bool,
        arg: Option<NativeOwned<'a, ir::Expr>>,
        ty: &crate::QType,
    ) -> BuildResult<NativeOwned<'a, ir::AggCall>> {
        let ctx = self.ctx;
        let arg = match arg {
            Some(arg) => arg.map(Some),
            None => ctx.scalar(()).map(|()| None),
        };
        Ok(ctx
            .allocated(arg.zip(ctx.copy(ty)?))?
            .map(|(arg, ty)| ir::AggCall {
                f,
                distinct,
                arg,
                ty,
            }))
    }
    fn agg(&mut self, call: NativeOwned<'a, ir::AggCall>) -> BuildResult<u16> {
        use std::hash::{Hash, Hasher};
        let ctx = self.ctx;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let borrowed = call.trusted_borrow();
        std::mem::discriminant(&borrowed.f).hash(&mut hasher);
        borrowed.distinct.hash(&mut hasher);
        if let Some(arg) = &borrowed.arg {
            hash::shallow(arg, &mut hasher);
        }
        let hash = hasher.finish();
        if let Some(bucket) = self.agg_index.get(&hash) {
            for &index in bucket {
                if self
                    .aggs
                    .get(usize::from(index))
                    .map(NativeOwned::trusted_borrow)
                    == Some(borrowed)
                {
                    return Ok(index);
                }
            }
        }
        let index = u16::try_from(self.aggs.len())
            .map_err(|_| BuildProblem::Internal("too many aggregates"))?;
        ctx.parent_depth(std::iter::once(call.depth()))?;
        ctx.scratch_push(&mut self.aggs, call)?;
        if self.agg_index.get(&hash).is_none() {
            let bucket = ctx.scratch(0)?;
            ctx.managed(self.agg_index.insert(Some(ctx.arena), hash, bucket))?;
        }
        let bucket = self
            .agg_index
            .get_mut(&hash)
            .ok_or(BuildProblem::Internal("too many aggregates"))?;
        ctx.scratch_push(bucket, index)?;
        Ok(index)
    }
    fn exprs(&mut self, inputs: &'t [tir::TExpr]) -> BuildResult<NativeOwned<'a, Vec<ir::Expr>>> {
        let ctx = self.ctx;
        let mut values = ctx.vector(inputs.len())?;
        for input in inputs {
            let value = self.expr(input)?;
            ctx.parent_depth(std::iter::once(value.depth()))?;
            ctx.push(&mut values, value)?;
        }
        Ok(values.finish())
    }
    fn maybe_box(
        &mut self,
        input: Option<&'t tir::TExpr>,
    ) -> BuildResult<NativeOwned<'a, Option<Box<ir::Expr>>>> {
        let ctx = self.ctx;
        match input {
            None => Ok(NativeOwned::none(Some(ctx.arena))),
            Some(input) => {
                let value = self.expr(input)?;
                ctx.parent_depth(std::iter::once(value.depth()))?;
                Ok(ctx.boxed(value)?.into_some())
            }
        }
    }
    fn touch_hierarchy(&mut self, inputs: &[tir::TExpr]) -> BuildResult<()> {
        for input in inputs {
            for atom in &input.ty.refs {
                if let Some(table) = self.schema.hierarchical_table(*atom) {
                    self.touch(table)?;
                }
            }
        }
        Ok(())
    }
    fn wrap_deref(
        &mut self,
        base: NativeOwned<'a, ir::Expr>,
        derefs: &[tir::Deref],
        ty: &crate::QType,
    ) -> BuildResult<NativeOwned<'a, ir::Expr>> {
        let ctx = self.ctx;
        ctx.parent_depth(std::iter::once(base.depth()))?;
        let mut steps = ctx.vector(derefs.len())?;
        for deref in derefs {
            for &(table, _) in &deref.targets {
                self.touch(table)?;
            }
            ctx.push(&mut steps, ctx.copy(deref)?)?;
        }
        let base = ctx.boxed(base)?;
        let kind = ctx
            .allocated(base.zip(steps.finish()))?
            .map(|(base, steps)| ir::ExprKind::Deref { base, steps });
        ctx.expr(kind, ctx.copy(ty)?)
    }
    fn expr(&mut self, input: &'t tir::TExpr) -> BuildResult<NativeOwned<'a, ir::Expr>> {
        let ctx = self.ctx;
        let kind = match &input.kind {
            tir::TKind::Const(value) => ctx.copy(value)?.map(ir::ExprKind::Lit),
            tir::TKind::Param(name) => ctx.scalar(self.param(name)?).map(ir::ExprKind::Param),
            tir::TKind::Value(path) => match self.group_value(path) {
                Some(slot) => ctx.scalar(slot).map(ir::ExprKind::Value),
                None => {
                    let slot = u16::try_from(self.values.len())
                        .map_err(|_| BuildProblem::Internal("too many ЗНАЧЕНИЕ slots"))?;
                    ctx.scratch_push(&mut self.values, ctx.copy(path)?)?;
                    ctx.scalar(slot).map(ir::ExprKind::Value)
                }
            },
            tir::TKind::Field {
                level,
                source,
                col,
                derefs,
            } => return self.field(&input.ty, *level, *source, *col, derefs),
            tir::TKind::Neg(value) | tir::TKind::Not(value) => {
                let value = self.expr(value)?;
                ctx.parent_depth(std::iter::once(value.depth()))?;
                let value = ctx.boxed(value)?;
                if matches!(input.kind, tir::TKind::Neg(_)) {
                    value.map(ir::ExprKind::Neg)
                } else {
                    value.map(ir::ExprKind::Not)
                }
            }
            tir::TKind::Arith { first, steps } => {
                let first = self.expr(first)?;
                ctx.parent_depth(std::iter::once(first.depth()))?;
                let first = ctx.boxed(first)?;
                let mut values = ctx.vector(steps.len())?;
                for step in steps {
                    let rhs = self.expr(&step.rhs)?;
                    ctx.parent_depth(std::iter::once(rhs.depth()))?;
                    let pair = ctx.allocated(ctx.scalar(step.op).zip(rhs))?;
                    let value = ctx
                        .allocated(pair.zip(ctx.copy(&step.ty)?))?
                        .map(|((op, rhs), ty)| (op, rhs, ty));
                    ctx.push(&mut values, value)?;
                }
                ctx.allocated(first.zip(values.finish()))?
                    .map(|(first, steps)| ir::ExprKind::Arith { first, steps })
            }
            tir::TKind::And(values) => self.exprs(values)?.map(ir::ExprKind::And),
            tir::TKind::Or(values) => self.exprs(values)?.map(ir::ExprKind::Or),
            tir::TKind::Compare(op, l, r) => {
                let l = self.expr(l)?;
                let r = self.expr(r)?;
                ctx.parent_depth([l.depth(), r.depth()].into_iter())?;
                let l = ctx.boxed(l)?;
                let r = ctx.boxed(r)?;
                ctx.allocated(l.zip(r))?
                    .map(|(l, r)| ir::ExprKind::Compare(*op, l, r))
            }
            tir::TKind::InList {
                l,
                not,
                hierarchy,
                rhs,
            } => {
                if *hierarchy {
                    self.touch_hierarchy(l)?;
                }
                let l = self.exprs(l)?;
                let rhs = self.exprs(rhs)?;
                ctx.allocated(l.zip(rhs))?
                    .map(|(l, rhs)| ir::ExprKind::InList {
                        l,
                        not: *not,
                        hierarchy: *hierarchy,
                        rhs,
                    })
            }
            tir::TKind::InQuery {
                l,
                not,
                hierarchy,
                q,
            } => {
                if *hierarchy {
                    self.touch_hierarchy(l)?;
                }
                let l = self.exprs(l)?;
                self.condition_query = true;
                let (q, _) = self.query(q)?;
                ctx.parent_depth([l.depth(), q.depth()].into_iter())?;
                let q = ctx.boxed(q)?;
                ctx.allocated(l.zip(q))?
                    .map(|(l, q)| ir::ExprKind::InQuery {
                        l,
                        not: *not,
                        hierarchy: *hierarchy,
                        q,
                    })
            }
            tir::TKind::Between { l, not, lo, hi } => {
                let l = self.expr(l)?;
                let lo = self.expr(lo)?;
                let hi = self.expr(hi)?;
                ctx.parent_depth([l.depth(), lo.depth(), hi.depth()].into_iter())?;
                let l = ctx.boxed(l)?;
                let lo = ctx.boxed(lo)?;
                let hi = ctx.boxed(hi)?;
                let pair = ctx.allocated(l.zip(lo))?;
                ctx.allocated(pair.zip(hi))?
                    .map(|((l, lo), hi)| ir::ExprKind::Between {
                        l,
                        not: *not,
                        lo,
                        hi,
                    })
            }
            tir::TKind::IsNull { l, not } => {
                let l = self.expr(l)?;
                ctx.parent_depth(std::iter::once(l.depth()))?;
                ctx.boxed(l)?.map(|l| ir::ExprKind::IsNull { l, not: *not })
            }
            tir::TKind::Refs { l, table } => {
                let l = self.expr(l)?;
                ctx.parent_depth(std::iter::once(l.depth()))?;
                ctx.boxed(l)?
                    .map(|l| ir::ExprKind::Refs { l, table: *table })
            }
            tir::TKind::Like {
                l,
                not,
                pattern,
                escape,
            } => {
                let l = self.expr(l)?;
                let pat = self.expr(pattern)?;
                ctx.parent_depth([l.depth(), pat.depth()].into_iter())?;
                let l = ctx.boxed(l)?;
                let pat = ctx.boxed(pat)?;
                ctx.allocated(l.zip(pat))?
                    .map(|(l, pat)| ir::ExprKind::Like {
                        l,
                        not: *not,
                        pat,
                        esc: *escape,
                    })
            }
            tir::TKind::Case {
                operand,
                whens,
                else_,
            } => {
                let operand = self.maybe_box(operand.as_deref())?;
                let mut values = ctx.vector(whens.len())?;
                for (condition, result) in whens {
                    let condition = self.expr(condition)?;
                    let result = self.expr(result)?;
                    ctx.parent_depth([condition.depth(), result.depth()].into_iter())?;
                    ctx.push(&mut values, ctx.allocated(condition.zip(result))?)?;
                }
                let else_ = self.maybe_box(else_.as_deref())?;
                let pair = ctx.allocated(operand.zip(values.finish()))?;
                ctx.allocated(pair.zip(else_))?
                    .map(|((operand, whens), else_)| ir::ExprKind::Case {
                        operand,
                        whens,
                        else_,
                    })
            }
            tir::TKind::Cast { e, to, derefs, num } => {
                let x = self.expr(e)?;
                ctx.parent_depth(std::iter::once(x.depth()))?;
                let x = ctx.boxed(x)?;
                let kind = ctx
                    .allocated(x.zip(ctx.copy(to)?))?
                    .map(|(x, to)| ir::ExprKind::Cast { x, to, num: *num });
                let cast_ty = if derefs.is_empty() { &input.ty } else { to };
                let cast = ctx.expr(kind, ctx.copy(cast_ty)?)?;
                if derefs.is_empty() {
                    return Ok(cast);
                }
                return self.wrap_deref(cast, derefs, &input.ty);
            }
            tir::TKind::Func { f, args } => {
                match f {
                    query_syntax::Func::Presentation | query_syntax::Func::RefPresentation => {
                        if !self.in_select_item {
                            return Err(BuildProblem::Later {
                                what: "ПРЕДСТАВЛЕНИЕ",
                                stage: "Q3",
                            });
                        }
                        if args.len() != 1 {
                            return Err(BuildProblem::Internal("ПРЕДСТАВЛЕНИЕ takes one argument"));
                        }
                    }
                    query_syntax::Func::StoredDataSize => {
                        return Err(BuildProblem::Later {
                            what: "РАЗМЕРХРАНИМЫХДАННЫХ",
                            stage: "Q3",
                        });
                    }
                    query_syntax::Func::RecordAutoNumber => {
                        return ctx.expr(
                            ctx.scalar(())
                                .map(|()| ir::ExprKind::Lit(crate::QValue::Null)),
                            ctx.copy(&input.ty)?,
                        );
                    }
                    query_syntax::Func::GroupedBy => {
                        let arg = match args.as_slice() {
                            [arg] => Some(self.expr(arg)?),
                            _ => {
                                return Err(BuildProblem::Internal(
                                    "СГРУППИРОВАНОПО without exactly one argument",
                                ));
                            }
                        };
                        let call = self.aggregate_call(*f, false, arg, &input.ty)?;
                        let index = self.agg(call)?;
                        return ctx.expr(
                            ctx.scalar(index).map(ir::ExprKind::AggRef),
                            ctx.copy(&input.ty)?,
                        );
                    }
                    _ => {}
                }
                self.exprs(args)?
                    .map(|args| ir::ExprKind::Func { f: *f, args })
            }
            tir::TKind::Unit(unit) => ctx.scalar(*unit).map(ir::ExprKind::Unit),
            tir::TKind::Agg { nested: true, .. } => {
                return Err(BuildProblem::Later {
                    what: "агрегат по табличной части в оплачиваемом построении",
                    stage: "Q3a",
                });
            }
            tir::TKind::Agg {
                f,
                distinct,
                arg,
                nested: false,
            } => {
                let prev = std::mem::replace(&mut self.in_select_item, false);
                let arg = match arg {
                    Some(arg) => self.expr(arg).map(Some),
                    None => Ok(None),
                };
                self.in_select_item = prev;
                let call = self.aggregate_call(*f, *distinct, arg?, &input.ty)?;
                ctx.scalar(self.agg(call)?).map(ir::ExprKind::AggRef)
            }
        };
        ctx.expr(kind, ctx.copy(&input.ty)?)
    }
}

fn is_presentation(e: &tir::TExpr) -> bool {
    matches!(
        e.kind,
        tir::TKind::Func {
            f: query_syntax::Func::Presentation | query_syntax::Func::RefPresentation,
            ..
        }
    )
}

fn has_value(e: &ir::Expr) -> bool {
    let mut found = false;
    ir::visit_expr_in_place(e, false, &mut |n| {
        found |= matches!(n.kind, ir::ExprKind::Value(_));
    });
    found
}

fn reads(e: &ir::Expr, own: &[ir::SrcId]) -> bool {
    let mut found = false;
    ir::visit_expr_in_place(e, false, &mut |n| {
        found |= matches!(&n.kind, ir::ExprKind::Col { src, .. } if own.contains(src));
    });
    found
}

fn value_key(
    keys: &ScratchVec<NativeOwned<'_, ir::Expr>>,
    value_keys: &ScratchVec<u16>,
    e: &ir::Expr,
) -> Option<u16> {
    value_keys
        .iter()
        .copied()
        .find(|&i| keys.get(usize::from(i)).map(|k| &k.trusted_borrow().kind) == Some(&e.kind))
}

fn push_key<'a>(
    ctx: &BuildCtx<'a, '_, '_>,
    keys: &mut ScratchVec<NativeOwned<'a, ir::Expr>>,
    index: &mut Index<u64, ScratchVec<u16>>,
    e: NativeOwned<'a, ir::Expr>,
) -> BuildResult<u16> {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    hash::shallow(e.trusted_borrow(), &mut h);
    let hash = h.finish();
    if let Some(bucket) = index.get(&hash) {
        for &i in bucket {
            if keys.get(usize::from(i)).map(|k| &k.trusted_borrow().kind)
                == Some(&e.trusted_borrow().kind)
            {
                return Ok(i);
            }
        }
    }
    let slot =
        u16::try_from(keys.len()).map_err(|_| BuildProblem::Internal("too many grouping keys"))?;
    ctx.parent_depth(std::iter::once(e.depth()))?;
    ctx.scratch_push(keys, e)?;
    if index.get(&hash).is_none() {
        let bucket = ctx.scratch(0)?;
        ctx.managed(index.insert(Some(ctx.arena), hash, bucket))?;
    }
    let bucket = index
        .get_mut(&hash)
        .ok_or(BuildProblem::Internal("too many grouping keys"))?;
    ctx.scratch_push(bucket, slot)?;
    Ok(slot)
}

fn expression_hash(e: &ir::Expr) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    hash::shallow(e, &mut h);
    h.finish()
}
fn push_hidden<'a>(
    ctx: &BuildCtx<'a, '_, '_>,
    hidden: &mut ScratchVec<NativeOwned<'a, ir::Expr>>,
    visible: usize,
    e: NativeOwned<'a, ir::Expr>,
) -> BuildResult<u16> {
    let index = visible
        .checked_add(hidden.len())
        .and_then(|i| u16::try_from(i).ok())
        .ok_or(BuildProblem::Internal("too many columns"))?;
    ctx.parent_depth(std::iter::once(e.depth()))?;
    ctx.scratch_push(hidden, e)?;
    Ok(index)
}

fn bucket_push<T: Copy>(
    ctx: &BuildCtx<'_, '_, '_>,
    index: &mut Index<u64, ScratchVec<T>>,
    hash: u64,
    slot: T,
) -> BuildResult<()> {
    if index.get(&hash).is_none() {
        let bucket = ctx.scratch(0)?;
        ctx.managed(index.insert(Some(ctx.arena), hash, bucket))?;
    }
    let bucket = index
        .get_mut(&hash)
        .ok_or_else(|| ctx.refuse(memory_budget::BudgetError::Overflow))?;
    ctx.scratch_push(bucket, slot)
}
