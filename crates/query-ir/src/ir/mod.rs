pub mod balances;
mod from_tir;
pub(crate) mod implicit_tabular;
pub(crate) mod nested_union;
mod running;
pub(crate) mod sections;
pub use running::RunningBalanceS;
pub(crate) mod print;
pub mod stats;

pub(crate) use from_tir::build_restriction;
pub use from_tir::build_stmt;
pub(crate) use from_tir::visit_expr as visit_expr_in_place;
pub(crate) use from_tir::visit_rel;
pub(crate) use from_tir::{
    PartOrder, TREE, hierarchy_union_shape, orders_parts, uniform_union_autoorder,
    union_autoorder_col_orderable,
};
pub(crate) use from_tir::{
    UnionPresent, beside_others, distinct_movement_presentation, distinct_paired_presentation,
    is_pure_ref_type, keeps_other_values, union_presentation,
};
pub use print::print;

use crate::schema::{QFieldId, QTableId, QuerySchema, ValuePath};
use crate::tir;
use crate::types::{NumQ, QType};
use crate::value::QValue;
use crate::{ColumnInfo, CompileError};
use query_syntax::ast::{BinOp, CmpOp, JoinKind};
use query_syntax::{Func, INLINE_DEPTH, Kw, with_deep_stack};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SrcId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColSel {
    Field(QFieldId),
    Column(u16),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StmtS {
    pub qr8: Vec<Qr8Param>,
    pub static_analysis: bool,
    pub to_temp: bool,
    pub root: Rel,
    pub columns: Vec<ColumnInfo>,
    pub sources: Vec<SourceS>,
    pub params: Vec<String>,
    pub values: Vec<ValuePath>,
    pub tables: Vec<QTableId>,
    pub criterion_members: Vec<SrcId>,
    pub allowed: bool,
    pub auto_number: Option<u16>,
    pub nested: Vec<NestedS>,
    pub present: Vec<u16>,
    pub present_inline: Vec<u16>,
    pub totals: Option<crate::totals::TotalsS>,
    pub max_depth: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NestedS {
    pub col: u16,
    pub rows: Option<NestedRows>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NestedRows {
    pub scan: Rel,
    pub owner: Expr,
    pub number: Expr,
    pub exprs: Vec<Expr>,
    pub through: bool,
    pub order: Vec<bool>,
    pub outer: Option<NestedOuter>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NestedOuter {
    pub src: SrcId,
    pub columns: Vec<u16>,
}

impl Drop for StmtS {
    fn drop(&mut self) {
        if self.max_depth > INLINE_DEPTH {
            let root = std::mem::replace(&mut self.root, Rel::Empty);
            with_deep_stack(self.max_depth, move || drop(root));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Qr8Param {
    Session { slot: u16, name: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceS {
    pub all_fields: bool,
    pub id: SrcId,
    pub kind: SrcKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SrcKind {
    Table(QTableId),
    Subquery {
        columns: Vec<QType>,
    },
    Virtual {
        table: QTableId,
        cols: Vec<Option<QFieldId>>,
    },
    Temp {
        columns: Vec<QType>,
        stored: Vec<Option<NumQ>>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rel {
    Empty,
    Scan {
        src: SrcId,
        table: QTableId,
    },
    Subquery {
        src: SrcId,
        input: Box<Rel>,
    },
    TempScan {
        src: SrcId,
        name: String,
    },
    ParamScan {
        src: SrcId,
        param: u16,
    },
    Join {
        kind: JoinKind,
        l: Box<Rel>,
        r: Box<Rel>,
        on: Expr,
    },
    Filter {
        input: Box<Rel>,
        pred: Expr,
    },
    Aggregate {
        input: Box<Rel>,
        keys: Vec<Expr>,
        sets: Option<Vec<Vec<u16>>>,
        aggs: Vec<AggCall>,
    },
    Project {
        input: Box<Rel>,
        exprs: Vec<Expr>,
    },
    Distinct(Box<Rel>),
    Sort {
        input: Box<Rel>,
        keys: Vec<SortKey>,
    },
    Top {
        input: Box<Rel>,
        n: u64,
    },
    Hierarchy {
        input: Box<Rel>,
        id: u16,
        parent: u16,
        keys: Vec<SortKey>,
    },
    Union {
        parts: Vec<Rel>,
        all: Vec<bool>,
    },
    RegisterVt(Box<RegisterVtS>),
    Slice(Box<SliceS>),
    RunningBalance(Box<RunningBalanceS>),
}

pub type SliceS = RegisterVtS;

#[derive(Clone, Debug, PartialEq)]
pub struct AreaFilter {
    pub pred: Expr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseSpecS {
    pub main_dims_param: String,
    pub base_dims_param: String,
    pub breakdown_param: Option<String>,
    pub breakdown: Vec<QFieldId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegisterVtS {
    pub src: SrcId,
    pub inner: SrcId,
    pub table: QTableId,
    pub register: QTableId,
    pub kind: crate::schema::VtKind,
    pub bounds: [Option<Expr>; 2],
    pub cond: Option<Expr>,
    pub ext_dims_arg: Option<Expr>,
    pub order: Option<SortKey>,
    pub top: Option<u64>,
    pub periodicity: crate::schema::Periodicity,
    pub complement: Option<crate::schema::Complement>,
    pub base: Option<BaseSpecS>,
    pub area: Option<AreaFilter>,
    pub access: Option<Expr>,
    pub span: Option<query_syntax::Span>,
}

pub mod raw_layout {
    pub const PERIOD: usize = 0;
    pub const RECORDER: usize = 1;
    pub const LINE: usize = 2;
    pub const DIMS: usize = 3;
    pub const PER_RESOURCE: usize = 5;
    pub const BALANCE: usize = 0;
    pub const RECEIPT: usize = 1;
    pub const EXPENSE: usize = 2;
    pub const TURNOVER: usize = 3;
    pub const CLOSING: usize = 4;
    pub fn component(dims: usize, r: usize, c: usize) -> usize {
        DIMS + dims + PER_RESOURCE * r + c
    }
    pub fn width(dims: usize, resources: usize) -> usize {
        DIMS + dims + PER_RESOURCE * resources
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: QType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Col {
        src: SrcId,
        col: ColSel,
    },
    Deref {
        base: Box<Expr>,
        steps: Vec<tir::Deref>,
    },
    Lit(QValue),
    Param(u16),
    Value(u16),
    KeyRef(u16),
    LocalKey {
        key: u16,
        orig: Box<Expr>,
    },
    AggRef(u16),
    OuterKey {
        src: SrcId,
        key: u16,
        orig: Box<Expr>,
    },
    Out(u16),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Arith {
        first: Box<Expr>,
        steps: Vec<(BinOp, Expr, QType)>,
    },
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Compare(CmpOp, Box<Expr>, Box<Expr>),
    InList {
        l: Vec<Expr>,
        not: bool,
        hierarchy: bool,
        rhs: Vec<Expr>,
    },
    InQuery {
        l: Vec<Expr>,
        not: bool,
        hierarchy: bool,
        q: Box<Rel>,
    },
    SectionAgg {
        f: query_syntax::Func,
        owner: Box<Expr>,
        rel: Box<Rel>,
    },
    Between {
        l: Box<Expr>,
        not: bool,
        lo: Box<Expr>,
        hi: Box<Expr>,
    },
    IsNull {
        l: Box<Expr>,
        not: bool,
    },
    Refs {
        l: Box<Expr>,
        table: QTableId,
    },
    Like {
        l: Box<Expr>,
        not: bool,
        pat: Box<Expr>,
        esc: Option<char>,
    },
    Case {
        operand: Option<Box<Expr>>,
        whens: Vec<(Expr, Expr)>,
        else_: Option<Box<Expr>>,
    },
    Cast {
        x: Box<Expr>,
        to: QType,
        num: Option<NumQ>,
    },
    Func {
        f: Func,
        args: Vec<Expr>,
    },
    Unit(Kw),
}

impl Expr {
    pub(crate) fn columns_mut(&mut self, f: &mut dyn FnMut(SrcId, &mut ColSel)) {
        match &mut self.kind {
            ExprKind::Col { src, col } => f(*src, col),
            ExprKind::Lit(_)
            | ExprKind::Param(_)
            | ExprKind::Value(_)
            | ExprKind::KeyRef(_)
            | ExprKind::AggRef(_)
            | ExprKind::Out(_)
            | ExprKind::Unit(_) => {}
            ExprKind::Deref { base: x, .. }
            | ExprKind::LocalKey { orig: x, .. }
            | ExprKind::OuterKey { orig: x, .. }
            | ExprKind::Neg(x)
            | ExprKind::Not(x)
            | ExprKind::SectionAgg { owner: x, .. }
            | ExprKind::IsNull { l: x, .. }
            | ExprKind::Refs { l: x, .. }
            | ExprKind::Cast { x, .. } => x.columns_mut(f),
            ExprKind::Arith { first, steps } => {
                first.columns_mut(f);
                for (_, x, _) in steps {
                    x.columns_mut(f);
                }
            }
            ExprKind::And(l) | ExprKind::Or(l) | ExprKind::Func { args: l, .. } => {
                l.iter_mut().for_each(|x| x.columns_mut(f));
            }
            ExprKind::Compare(_, a, b) => {
                a.columns_mut(f);
                b.columns_mut(f);
            }
            ExprKind::InList { l, rhs, .. } => {
                l.iter_mut().chain(rhs).for_each(|x| x.columns_mut(f));
            }
            ExprKind::InQuery { l, .. } => l.iter_mut().for_each(|x| x.columns_mut(f)),
            ExprKind::Between { l, lo, hi, .. } => {
                for x in [l, lo, hi] {
                    x.columns_mut(f);
                }
            }
            ExprKind::Like { l, pat, .. } => {
                l.columns_mut(f);
                pat.columns_mut(f);
            }
            ExprKind::Case {
                operand,
                whens,
                else_,
            } => {
                for x in operand.iter_mut().chain(else_) {
                    x.columns_mut(f);
                }
                for (c, r) in whens {
                    c.columns_mut(f);
                    r.columns_mut(f);
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AggCall {
    pub f: Func,
    pub distinct: bool,
    pub arg: Option<Expr>,
    pub ty: QType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SortKey {
    pub expr: Expr,
    pub desc: bool,
}

#[derive(Debug)]
pub enum BuildError {
    Later {
        what: &'static str,
        stage: &'static str,
    },
    Internal(String),
    Compile(CompileError),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildError::Later { what, stage } => write!(f, "not supported yet: {what}: {stage}"),
            BuildError::Internal(s) => write!(f, "internal error: {s}"),
            BuildError::Compile(e) => write!(f, "{e:?}"),
        }
    }
}

impl std::error::Error for BuildError {}

pub fn uses_week(s: &StmtS, schema: &QuerySchema) -> bool {
    fn register_week(r: &Rel) -> bool {
        match r {
            Rel::RegisterVt(v) | Rel::RunningBalance(v) => {
                v.periodicity == crate::schema::Periodicity::Unit(query_syntax::Kw::Week)
            }
            Rel::Subquery { input, .. }
            | Rel::Distinct(input)
            | Rel::Top { input, .. }
            | Rel::Filter { input, .. }
            | Rel::Aggregate { input, .. }
            | Rel::Project { input, .. }
            | Rel::Sort { input, .. }
            | Rel::Hierarchy { input, .. } => register_week(input),
            Rel::Join { l, r, .. } => register_week(l) || register_week(r),
            Rel::Union { parts, .. } => parts.iter().any(register_week),
            Rel::Empty
            | Rel::Scan { .. }
            | Rel::TempScan { .. }
            | Rel::ParamScan { .. }
            | Rel::Slice(_) => false,
        }
    }
    let mut found = register_week(&s.root);
    let mut look = |e: &Expr| {
        if let ExprKind::Func { f, args, .. } = &e.kind {
            let week_unit = args
                .iter()
                .any(|a| matches!(a.kind, ExprKind::Unit(query_syntax::Kw::Week)));
            found |= *f == query_syntax::Func::Week
                || (matches!(
                    f,
                    query_syntax::Func::BeginOfPeriod | query_syntax::Func::EndOfPeriod
                ) && week_unit);
        }
        if let ExprKind::Col {
            src,
            col: ColSel::Field(field),
        } = &e.kind
            && let Some(SourceS {
                kind: SrcKind::Virtual { table, .. },
                ..
            }) = s.sources.get(src.0 as usize)
        {
            found |= schema.field(*table, *field).is_some_and(|field| {
                field.period == Some(crate::schema::PeriodField::Unit(query_syntax::Kw::Week))
            });
        }
        match &e.kind {
            ExprKind::InQuery { q, .. } => found |= register_week(q),
            ExprKind::SectionAgg { rel, .. } => found |= register_week(rel),
            _ => {}
        }
    };
    from_tir::visit_rel(&s.root, &mut look);
    for rows in s.nested.iter().filter_map(|n| n.rows.as_ref()) {
        from_tir::visit_rel(&rows.scan, &mut look);
        for e in &rows.exprs {
            from_tir::visit_expr(e, true, &mut look);
        }
    }
    if let Some(t) = &s.totals {
        found |= t.points.iter().any(|p| {
            p.periods
                .as_ref()
                .is_some_and(|x| x.unit == query_syntax::Kw::Week)
        });
    }
    found
}
