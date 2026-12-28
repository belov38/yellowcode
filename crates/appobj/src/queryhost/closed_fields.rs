use crate::rights::{Right, RightTarget};
use crate::{Application, SessionUser};
use bsl_vm::Execution;
use md_model::MdObject;
use md_model::parts::Right as MdRight;
use query::SourceField;
use query_ir::schema::{FieldRole, PeriodField, QuerySchema, StdRole, TableKind};
use query_ir::{QFieldId, QTableId};

pub type AskedBy = std::result::Result<brace::Guid, String>;

pub(super) struct Closed<'a> {
    app: &'a Application,
    user: &'a SessionUser,
    view: Right,
}

impl<'a> Closed<'a> {
    pub(super) fn new(app: &'a Application, user: &'a SessionUser) -> Option<Closed<'a>> {
        let view = Right(MdRight::from_name("View")?);
        Some(Closed { app, user, view })
    }

    fn sees(&self, target: RightTarget<'_>) -> bool {
        self.app.has_right(self.user, target, self.view)
    }

    fn field(&self, schema: &QuerySchema, t: QTableId, f: QFieldId) -> bool {
        self.judge(schema, t, f).unwrap_or_else(|| {
            eprintln!(
                "yellowcode: the right on the field {}.{} is not known, it is taken as closed",
                schema.table(t).name_en,
                schema.field(t, f).map_or("?", |f| &f.name_en)
            );
            true
        })
    }

    fn any(&self, schema: &QuerySchema) -> bool {
        (0u32..).zip(schema.tables()).any(|(t, table)| {
            (0u16..)
                .zip(&table.fields)
                .any(|(f, _)| self.judge(schema, QTableId(t), QFieldId(f)) == Some(true))
        })
    }

    fn judge(&self, schema: &QuerySchema, t: QTableId, f: QFieldId) -> Option<bool> {
        let table = schema.table(t);
        let mut root = t;
        for _ in 0..8 {
            let Some(owner) = schema.table(root).owner else {
                break;
            };
            root = owner;
        }
        let config = &self.app.model().config;
        let object = schema.table(root).object.and_then(|id| config.object(id));
        if let Some(o) = object {
            if !self.view.0.is_applicable(o.kind) {
                return Some(false);
            }
            if !self.sees(RightTarget::Object(o.id)) {
                return Some(true);
            }
        }
        let Some(field) = schema.field(t, f) else {
            return Some(true);
        };
        let section = matches!(table.kind, TableKind::Tabular);
        let of_section = (section && table.object.is_none())
            .then(|| table.name_en.rsplit('.').next())
            .flatten();
        let has = |target: RightTarget<'_>| self.sees(target);
        let standard = |name: &str| {
            object.is_some_and(|o| crate::closed::standard_closed(o, of_section, name, &has))
        };
        if let (Some(name), Some(o)) = (of_section, object)
            && !matches!(
                field.role,
                FieldRole::Std(StdRole::LineNumber | StdRole::Ref)
            )
            && !self.sees(RightTarget::StandardAttribute { owner: o.id, name })
        {
            return Some(true);
        }
        Some(match field.role {
            FieldRole::Virtual if field.md.is_some() => field
                .md
                .is_some_and(|id| !self.sees(RightTarget::Object(id))),
            FieldRole::Virtual if field.period().is_some() => match field.period() {
                Some(PeriodField::Recorder) => standard("Recorder"),
                Some(PeriodField::LineNumber) => standard("LineNumber"),
                _ => standard("Period"),
            },
            FieldRole::Virtual | FieldRole::Std(StdRole::PointInTime)
                if field.name_en == "PointInTime" =>
            {
                ["Date", "Period", "Recorder"].into_iter().any(&standard)
            }
            FieldRole::Std(StdRole::DataVersion | StdRole::Presentation) => false,
            FieldRole::Virtual if field.name_en == "Presentation" => false,
            FieldRole::Virtual if field.name_en.starts_with("Balanced") => standard(&field.name_en),
            FieldRole::Virtual | FieldRole::Graph => !self.sees(RightTarget::Object(field.md?)),
            FieldRole::Std(StdRole::LineNumber | StdRole::Ref) if section => false,
            FieldRole::Std(_) => match field.md {
                Some(id) => !self.sees(RightTarget::Object(id)),
                None => standard(&field.name_en),
            },
            _ => match field.md {
                Some(id) => !self.sees(RightTarget::Object(id)),
                None => false,
            },
        })
    }

    pub(super) fn source(&self, schema: &QuerySchema, s: &SourceField) -> bool {
        self.field(schema, s.table, s.field)
            || (s.derefs.iter().flatten()).any(|(t, f)| self.field(schema, *t, *f))
    }
}

impl Application {
    pub fn closes_something(&self, ex: &mut Execution) -> bool {
        self.session_has_role_restrictions(ex)
            && self.closed_to_session(ex, |ex| {
                let Some(ctx) = crate::session::call_ctx(ex) else {
                    return false;
                };
                Closed::new(self, ctx.sess.user())
                    .zip(self.query_ctx().ok())
                    .is_none_or(|(closed, ctx)| closed.any(&ctx.schema))
            })
    }

    fn standard_fields<'a>(
        &'a self,
        o: &'a MdObject,
    ) -> impl Iterator<Item = (&'a str, &'a str, Option<&'a str>)> {
        let schema: Option<&QuerySchema> = self.query_ctx().ok().map(|ctx| &*ctx.schema);
        let main = schema.and_then(|schema| schema.object_table(o.id));
        let tables = schema.into_iter().flat_map(|schema| schema.tables());
        ((0u32..).map(QTableId).zip(tables))
            .filter(move |(t, table)| {
                main.is_some_and(|main| {
                    *t == main
                        || (matches!(table.kind, TableKind::Virtual(_))
                            && table.owner == Some(main))
                })
            })
            .flat_map(|(_, table)| &table.fields)
            .filter(|f| f.md.is_none())
            .filter(|f| {
                matches!(f.role, FieldRole::Std(role) if !matches!(
                    role,
                    StdRole::DataVersion | StdRole::Presentation | StdRole::PointInTime
                ))
            })
            .map(|f| {
                (
                    f.name_ru.as_str(),
                    f.name_en.as_str(),
                    crate::closed::role_name(o.kind, &f.name_en),
                )
            })
    }

    pub fn field_of_section(&self, o: &MdObject, section: &str, name: &str) -> Option<AskedBy> {
        let schema: &QuerySchema = &self.query_ctx().ok()?.schema;
        let main = schema.object_table(o.id)?;
        let same = |a: &str, b: &str| bsl_prim::fold_name(a) == bsl_prim::fold_name(b);
        let table = (schema.tables().iter()).find(|t| {
            matches!(t.kind, TableKind::Tabular)
                && t.object.is_none()
                && t.owner == Some(main)
                && [&t.name_ru, &t.name_en]
                    .iter()
                    .any(|n| n.rsplit('.').next().is_some_and(|n| same(n, section)))
        })?;
        let name = if same(name, "Предопределенное") {
            "Predefined"
        } else {
            name
        };
        let field =
            (table.fields.iter()).find(|f| same(&f.name_ru, name) || same(&f.name_en, name))?;
        let section = table.name_en.rsplit('.').next()?;
        Some(match field.md {
            Some(id) => Ok(id),
            None => Err(format!("{section}.{}", field.name_en)),
        })
    }

    pub fn fields_of_sections(&self, o: &MdObject) -> Option<Vec<(String, String, AskedBy)>> {
        let schema: &QuerySchema = &self.query_ctx().ok()?.schema;
        let Some(main) = schema.object_table(o.id) else {
            return Some(Vec::new());
        };
        let mut out = Vec::new();
        for table in schema.tables() {
            if !matches!(table.kind, TableKind::Tabular)
                || table.object.is_some()
                || table.owner != Some(main)
            {
                continue;
            }
            let section = table.name_en.rsplit('.').next().unwrap_or_default();
            for f in &table.fields {
                if matches!(f.role, FieldRole::Std(StdRole::Ref | StdRole::LineNumber)) {
                    continue;
                }
                let asked = match f.md {
                    Some(id) => Ok(id),
                    None => Err(format!("{section}.{}", f.name_en)),
                };
                out.push((section.to_string(), f.name_en.clone(), asked));
            }
        }
        Some(out)
    }

    pub fn fields_of_no_known_right(&self, user: &SessionUser) -> Vec<String> {
        let (Some(closed), Ok(ctx)) = (Closed::new(self, user), self.query_ctx()) else {
            return vec!["?".to_string()];
        };
        let schema: &QuerySchema = &ctx.schema;
        let mut out = Vec::new();
        for (t, table) in (0u32..).map(QTableId).zip(schema.tables()) {
            for (f, field) in (0u16..).map(QFieldId).zip(&table.fields) {
                if closed.judge(schema, t, f).is_none() {
                    out.push(format!("{}.{}", table.name_en, field.name_en));
                }
            }
        }
        out
    }

    pub fn standard_names(&self, o: &MdObject) -> Vec<String> {
        let names: std::collections::BTreeSet<&str> = self
            .standard_fields(o)
            .filter_map(|(_, _, asked)| asked)
            .collect();
        names.into_iter().map(str::to_string).collect()
    }

    pub(crate) fn standard_names_ru<'a>(
        &'a self,
        o: &'a MdObject,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.standard_fields(o)
            .filter_map(|(ru, _, asked)| Some((ru, asked?)))
    }

    pub fn standard_name(&self, o: &MdObject, name: &str) -> Option<Option<String>> {
        let name = bsl_prim::fold_name(name);
        (self.standard_fields(o))
            .find(|(ru, en, _)| bsl_prim::fold_name(ru) == name || bsl_prim::fold_name(en) == name)
            .map(|(_, _, asked)| asked.map(str::to_string))
    }
}
