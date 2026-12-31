use ibschema::names::StdField;
use ibschema::storage::StorageMap;

use crate::bind::{Bound, PBound};
use crate::exec_error::ExecError;
use crate::ir::{Expr, ExprKind};
use crate::schema::{FieldRole, Only, QField, StdRole};
use crate::totals::{
    DependentS, DependentSpec, HierDepS, HierDepSpec, HierDepStep, HierFieldRead,
    HierFieldTransform, HierKey, HierTableSpec, PeriodsSpec, PointSpec, StoredKind, TotalsExpr,
    TotalsS, TotalsSpec,
};
use crate::value::QValue;
use crate::{QuerySchema, StorageBinding};

fn later(what: &'static str) -> ExecError {
    ExecError::Later { what, stage: "Q4" }
}

fn param(b: &Bound<'_>, slot: u16) -> Result<QValue, ExecError> {
    match b.params.get(usize::from(slot)) {
        Some(PBound::Value(v)) => Ok(v.clone()),
        Some(_) => Err(later("ИТОГИ: параметр-коллекция")),
        None => Err(ExecError::Fatal("totals: a missing parameter slot".into())),
    }
}

fn constant(b: &Bound<'_>, e: &Expr) -> Result<QValue, ExecError> {
    match &e.kind {
        ExprKind::Lit(v) => Ok(v.clone()),
        ExprKind::Param(slot) => param(b, *slot),
        ExprKind::Value(slot) => b
            .values
            .get(usize::from(*slot))
            .cloned()
            .ok_or_else(|| ExecError::Fatal("totals: a missing value slot".into())),
        _ => Err(later("ИТОГИ: граница ПЕРИОДАМИ — выражение")),
    }
}

fn date(b: &Bound<'_>, e: &Option<Expr>) -> Result<Option<bsl_prim::BslDate>, ExecError> {
    match e {
        None => Ok(None),
        Some(e) => Ok(match constant(b, e)? {
            QValue::Date(d) => Some(d),
            _ => None,
        }),
    }
}

fn expr(b: &Bound<'_>, e: &TotalsExpr) -> Result<TotalsExpr, ExecError> {
    let mut result = e.clone();
    let mut pending = vec![&mut result];
    while let Some(e) = pending.pop() {
        match e {
            TotalsExpr::Param(slot) => *e = TotalsExpr::Const(param(b, *slot)?),
            TotalsExpr::Neg(x) | TotalsExpr::Not(x) => pending.push(x.as_mut()),
            TotalsExpr::Bin(_, l, r) | TotalsExpr::Cmp(_, l, r) | TotalsExpr::IsNull(l, r) => {
                pending.push(r.as_mut());
                pending.push(l.as_mut());
            }
            TotalsExpr::And(xs) | TotalsExpr::Or(xs) => pending.extend(xs.iter_mut().rev()),
            TotalsExpr::Case { whens, otherwise } => {
                if let Some(x) = otherwise {
                    pending.push(x.as_mut());
                }
                for (condition, value) in whens.iter_mut().rev() {
                    pending.push(value);
                    pending.push(condition);
                }
            }
            TotalsExpr::Agg(_) | TotalsExpr::Column(_) | TotalsExpr::Const(_) => {}
        }
    }
    drop(pending);
    Ok(result)
}

fn field_transform(
    schema: &QuerySchema,
    f: &QField,
    std: Option<StdField>,
) -> Option<HierFieldTransform> {
    Some(match (f.role, std) {
        (FieldRole::Std(StdRole::IsFolder), Some(StdField::Folder)) => {
            HierFieldTransform::InvertBool
        }
        (FieldRole::Std(StdRole::Predefined | StdRole::ThisNode), Some(StdField::PredefinedId)) => {
            HierFieldTransform::NonZeroUuid
        }
        (FieldRole::Std(StdRole::Ref), _) => HierFieldTransform::RefSelf,
        (FieldRole::Std(StdRole::PredefinedDataName), _) => return None,
        _ => match schema.stored_enum(f) {
            Some(stored) => HierFieldTransform::SysEnum(stored),
            None => HierFieldTransform::Identity,
        },
    })
}

fn lower_dependent(
    deps: &[DependentS],
    schema: &QuerySchema,
    storage: &StorageBinding,
    map: &StorageMap,
) -> Vec<DependentSpec> {
    let mut out = Vec::with_capacity(deps.len());
    for dep in deps {
        let hier = match &dep.hier {
            None => None,
            Some(HierDepS::SelfRef) => Some(HierDepSpec::SelfRef),
            Some(HierDepS::Chain(steps)) => {
                let mut lowered_steps = Vec::with_capacity(steps.len());
                for step in steps {
                    let mut branches = Vec::with_capacity(step.len());
                    for &(qt, qf) in step {
                        let Some(atom) = schema.table(qt).reference else {
                            continue;
                        };
                        let (Some(number), Some(table)) =
                            (storage.ref_number(atom), storage.table(qt))
                        else {
                            continue;
                        };
                        if schema.is_unstored(qt) {
                            continue;
                        }
                        let Some(info) = map.try_table(table) else {
                            continue;
                        };
                        let Some(fld) = schema.field(qt, qf) else {
                            continue;
                        };
                        let Some(field) = storage.field(qt, qf) else {
                            continue;
                        };
                        let std = info.field(field).and_then(|x| x.std);
                        let Some(transform) = field_transform(schema, fld, std) else {
                            continue;
                        };
                        let only = match fld.only {
                            Only::Any => None,
                            Only::Folders => match info.field_by_std(StdField::Folder) {
                                Some(folder) => Some((folder, true)),
                                None => continue,
                            },
                            Only::Items => info.field_by_std(StdField::Folder).map(|f| (f, false)),
                        };
                        branches.push(HierFieldRead {
                            number,
                            table,
                            field,
                            only,
                            transform,
                        });
                    }
                    lowered_steps.push(HierDepStep { branches });
                }
                Some(HierDepSpec::Chain(lowered_steps))
            }
        };
        out.push(DependentSpec {
            column: dep.column,
            hier,
            by_value: dep.by_value,
        });
    }
    out
}

pub(super) fn lower_totals(
    t: &TotalsS,
    b: &Bound<'_>,
    schema: &QuerySchema,
    storage: &StorageBinding,
    map: &StorageMap,
    week_start: Option<u32>,
) -> Result<TotalsSpec, ExecError> {
    let mut points = Vec::with_capacity(t.points.len());
    for p in &t.points {
        let mut hier = Vec::with_capacity(p.hier.len());
        for h in &p.hier {
            let (Some(number), Some(table)) = (storage.ref_number(h.atom), storage.table(h.table))
            else {
                continue;
            };
            if schema.is_unstored(h.table) {
                continue;
            }
            let Some(info) = map.try_table(table) else {
                continue;
            };
            let (Some(id), Some(parent)) = (
                info.field_by_std(StdField::Id),
                info.field_by_std(StdField::ParentId),
            ) else {
                continue;
            };
            let keys = h
                .keys
                .iter()
                .map(|k| {
                    k.and_then(|(qf, not)| {
                        let field = storage.field(h.table, qf)?;
                        let transform = field_transform(
                            schema,
                            schema.field(h.table, qf)?,
                            info.field(field).and_then(|x| x.std),
                        )?;
                        Some(HierKey {
                            field,
                            transform,
                            not,
                        })
                    })
                })
                .collect();
            hier.push(HierTableSpec {
                number,
                table,
                id,
                parent,
                folder: info.field_by_std(StdField::Folder),
                keys,
            });
        }
        let periods = match &p.periods {
            Some(per) => Some(PeriodsSpec {
                unit: per.unit,
                begin: date(b, &per.begin)?,
                end: date(b, &per.end)?,
                week_start: match (per.unit, week_start) {
                    (_, Some(ws)) => ws,
                    (query_syntax::Kw::Week, None) => {
                        return Err(ExecError::Fatal(
                            "totals: ПЕРИОДАМИ(НЕДЕЛЯ) without the first day of a week of the base"
                                .into(),
                        ));
                    }
                    (_, None) => 1,
                },
            }),
            None => None,
        };
        let dependent = lower_dependent(&p.dependent, schema, storage, map);
        points.push(PointSpec {
            name: p.name.clone(),
            column: p.column,
            hierarchy: p.hierarchy,
            periods,
            hier,
            dependent,
            skip_null: p.skip_null,
        });
    }
    let items = t
        .items
        .iter()
        .map(|(e, c)| Ok((expr(b, e)?, *c)))
        .collect::<Result<_, ExecError>>()?;
    Ok(TotalsSpec {
        width: t.width,
        points,
        aggs: t.aggs.clone(),
        items,
        order: t.order.clone(),
        types: t
            .type_keys
            .then(|| std::sync::Arc::new(storage.type_numbers())),
        balances: t.balances.as_ref().map(|b| {
            let mut bound = b.as_ref().clone();
            bound.stored_kind = match b.stored_kind {
                Some(StoredKind::Field(table, field)) => (storage.table(table))
                    .zip(storage.field(table, field))
                    .map(|(table, field)| StoredKind::Bound(table, field)),
                other => other,
            };
            std::sync::Arc::new(bound)
        }),
    })
}
