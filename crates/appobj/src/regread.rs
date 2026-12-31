use crate::Application;
use crate::meta::{arg_value, member_name, no_field, type_mismatch};
use crate::model::{
    AccumRegType, FieldDef, FieldRole, InfoRegWriteMode, ObjDef, ObjId, ObjKind, Periodicity,
    StdAttr,
};
use crate::recordset::{accepts_key_value, applies, field_type, is_structure};
use crate::select::value_mismatch;
use crate::session::internal;
use crate::types::Category;
use crate::values::field::default_of;
use crate::values::refs::{RefValue, as_ref};
use bsl_prim::{BslDate, Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, Value,
};
use md_model::MdKind;
use platform_catalog::messages::Lang;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

const FIELD_BASE: u32 = 1 << 20;
const POINT_IN_TIME: MemberId = MemberId(FIELD_BASE - 1);

fn is_point_in_time(name: &str) -> bool {
    let name = fold_name(name);
    name == fold_name("МоментВремени") || name == fold_name("PointInTime")
}

const POINT_IN_TIME_KIND: MemberKind = MemberKind::Method {
    is_function: true,
    min_args: 0,
    max_args: Some(0),
};

const TOTALS_USE: &str = "ПолучитьИспользованиеИтогов";

pub(crate) fn serves(kind: ObjKind, ru: &str) -> bool {
    match kind {
        ObjKind::InformationRegister => matches!(
            ru,
            "Выбрать"
                | "СрезПоследних"
                | "СрезПервых"
                | "ПолучитьПоследнее"
                | "ПолучитьПервое"
                | "СоздатьМенеджерЗаписи"
        ),
        ObjKind::AccumulationRegister => {
            matches!(
                ru,
                "Остатки"
                    | "Обороты"
                    | "Выбрать"
                    | "ВыбратьПоРегистратору"
                    | "СоздатьНаборЗаписей"
                    | TOTALS_USE
            ) || crate::aggregates::serves(ru)
        }
        ObjKind::DocumentJournal => ru == "Выбрать",
        ObjKind::AccountingRegister => matches!(ru, "СоздатьНаборЗаписей" | TOTALS_USE),
        _ => false,
    }
}

fn reads(kind: ObjKind, ru: &str) -> bool {
    (serves(kind, ru) && !matches!(ru, "СоздатьМенеджерЗаписи" | "СоздатьНаборЗаписей"))
        || (kind == ObjKind::InformationRegister && ru == "Прочитать")
}

fn read_right(
    ex: &mut Execution,
    app: &Arc<Application>,
    reg: &Reg<'_>,
    ru: &str,
) -> Result<(), HostError> {
    if !reads(reg.def.kind, ru) || ex.effective_flags().privileged {
        return Ok(());
    }
    let Some(user) = crate::session::call_ctx(ex).map(|c| c.sess.user().clone()) else {
        return Ok(());
    };
    if user.no_users {
        return Ok(());
    }
    let read = md_model::parts::Right::from_name("Read")
        .ok_or_else(|| internal("the right Read is not in the list of rights"))?;
    if app.has_right(
        &user,
        crate::RightTarget::Object(reg.def.md),
        crate::Right(read),
    ) {
        return Ok(());
    }
    if ru != "Выбрать"
        || !matches!(
            reg.def.kind,
            ObjKind::DocumentJournal | ObjKind::AccumulationRegister
        )
    {
        return Err(reg.refuse("чтение без права Чтение в сеансе с пользователями"));
    }
    let mut e = HostError::text(
        &crate::errors::render(crate::errors::keys::DB_ACCESS, &[], Lang::Ru),
        &crate::errors::render(crate::errors::keys::DB_ACCESS, &[], Lang::En),
    );
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::ScriptRuntimeError,
        bsl_vm::Category::OtherError,
    ]));
    Err(e)
}

fn totals_use_right(
    ex: &mut Execution,
    app: &Arc<Application>,
    reg: &Reg<'_>,
) -> Result<(), HostError> {
    let names: &[&str] = match reg.def.kind {
        ObjKind::AccountingRegister => &["Read", "TotalsControl"],
        _ => &["Read"],
    };
    for name in names {
        let right = md_model::parts::Right::from_name(name)
            .ok_or_else(|| internal("a right is not in the list of rights"))?;
        let target = crate::RightTarget::Object(reg.def.md);
        if app.session_md_right(ex, target, crate::Right(right)) {
            return Ok(());
        }
    }
    let table = crate::totals::options_table(app, reg.def)
        .map(|t| {
            format!(
                "\nТаблица: '{}', SDBL-команда: 'SELECT'.",
                app.store().storage().table(t).phys.trim_start_matches('_')
            )
        })
        .unwrap_or_default();
    let en = "User does not have sufficient rights to perform the operation on the database.";
    Err(HostError::text(
        &format!(
            "{}\nобъект: '{}.{}'; право: 'Чтение'{table}",
            crate::select::RECORD_DENIED,
            reg.def.kind.name(Lang::Ru),
            reg.def.name
        ),
        en,
    ))
}

pub(crate) fn manager_call(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    ru: &str,
    args: &[Arg],
) -> CallResult<Value> {
    if app.model().obj(obj).kind == ObjKind::AccumulationRegister && crate::aggregates::serves(ru) {
        return crate::aggregates::manager_call(ex, app, obj, ru, args);
    }
    if ru == TOTALS_USE {
        let reg = Reg::new(app, obj, ru);
        reg.only_args(args, 0)?;
        totals_use_right(ex, app, &reg)?;
        let call_txn = crate::txn::CallTxn::of_call(ex);
        let mut view = crate::read::read_view(ex, call_txn.as_deref(), app)?;
        let used =
            crate::totals::totals_used(app, &*view.txn(), reg.def, &|what| reg.refuse(what))?;
        return Ok(Value::Bool(used));
    }
    if app.model().obj(obj).kind == ObjKind::AccountingRegister {
        Reg::new(app, obj, ru).only_args(args, 0)?;
        return acc::AccSet::create(ex, app, obj, None, Rc::default());
    }
    let reg = Reg::new(app, obj, ru);
    if ru == "СоздатьМенеджерЗаписи"
        && reg.def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate)
    {
        reg.known()?;
        return Err(HostError::text(
            "Менеджер записи не может быть использован для регистра с режимом записи \"Подчинение регистратору\"",
            "Record manager cannot be used for the register with \"Subordinate to recorder\" write mode",
        )
        .into());
    }
    if (reg.gets_one() || reg.slices()) && !reg.periodic() {
        if reg.slices() {
            read_right(ex, app, &reg, ru)?;
        }
        reg.known()?;
        return Ok(Value::Undefined);
    }
    if !reg.gets_one() {
        read_right(ex, app, &reg, ru)?;
    }
    if reg.def.kind == ObjKind::InformationRegister
        && matches!(
            ru,
            "СрезПоследних"
                | "СрезПервых"
                | "ПолучитьПоследнее"
                | "ПолучитьПервое"
                | "Выбрать"
        )
    {
        reg.known()?;
    }
    reg.check_shape_with(
        (reg.def.kind == ObjKind::InformationRegister
            && (matches!(ru, "СоздатьМенеджерЗаписи" | "Выбрать") || reg.slices()))
            || (reg.def.kind == ObjKind::AccumulationRegister && ru == "СоздатьНаборЗаписей"),
        reg.def.kind == ObjKind::InformationRegister
            && (matches!(ru, "СоздатьМенеджерЗаписи" | "Выбрать") || reg.slices()),
    )?;
    let a = |ex: &mut Execution, i| arg_value(ex, args, i);
    match (reg.def.kind, ru) {
        (ObjKind::InformationRegister, "СрезПоследних" | "СрезПервых") => {
            reg.only_args(args, 2)?;
            let (p, f) = (a(ex, 0)?, a(ex, 1)?);
            info_slice(ex, &reg, &p, &f)
        }
        (ObjKind::InformationRegister, "ПолучитьПоследнее" | "ПолучитьПервое") =>
        {
            let (p, f) = (a(ex, 0)?, a(ex, 1)?);
            reg.only_args(args, 2)?;
            info_get(ex, &reg, &p, &f)
        }
        (ObjKind::InformationRegister, "Выбрать") => {
            if reg.periodic() {
                let (b, e, f, o) = (a(ex, 0)?, a(ex, 1)?, a(ex, 2)?, a(ex, 3)?);
                reg.only_args(args, 4)?;
                info_select(ex, &reg, &b, &e, (&f, 3), &o)
            } else {
                let (f, o) = (a(ex, 0)?, a(ex, 1)?);
                reg.only_args(args, 2)?;
                info_select(ex, &reg, &Value::Undefined, &Value::Undefined, (&f, 1), &o)
            }
        }
        (ObjKind::InformationRegister, "СоздатьМенеджерЗаписи") => {
            reg.only_args(args, 0)?;
            RecordManager::create(ex, &reg)
        }
        (ObjKind::AccumulationRegister, "Остатки") => {
            let (p, f, d, r) = (a(ex, 0)?, a(ex, 1)?, a(ex, 2)?, a(ex, 3)?);
            reg.only_args(args, 4)?;
            accum_balance(ex, &reg, &p, &f, &d, &r)
        }
        (ObjKind::AccumulationRegister, "Обороты") => {
            let (b, e, f) = (a(ex, 0)?, a(ex, 1)?, a(ex, 2)?);
            let (d, r) = (a(ex, 3)?, a(ex, 4)?);
            reg.only_args(args, 5)?;
            accum_turnovers(ex, &reg, &b, &e, &f, &d, &r)
        }
        (ObjKind::AccumulationRegister, "Выбрать") => {
            let (b, e, f, o) = (a(ex, 0)?, a(ex, 1)?, a(ex, 2)?, a(ex, 3)?);
            reg.only_args(args, 4)?;
            accum_select(ex, &reg, &b, &e, &f, &o)
        }
        (ObjKind::AccumulationRegister, "ВыбратьПоРегистратору") => {
            let r = a(ex, 0)?;
            reg.only_args(args, 1)?;
            accum_by_recorder(ex, &reg, &r)
        }
        (ObjKind::AccumulationRegister, "СоздатьНаборЗаписей") => {
            reg.only_args(args, 0)?;
            AccumSet::create(ex, app, obj, Recorder::Unset, Rc::default())
        }
        (ObjKind::DocumentJournal, "Выбрать") => {
            let (b, e, f, o) = (a(ex, 0)?, a(ex, 1)?, a(ex, 2)?, a(ex, 3)?);
            reg.only_args(args, 4)?;
            reg.absent(&f, "Отбор")?;
            reg.absent(&o, "Порядок")?;
            journal_select(ex, &reg, &b, &e)
        }
        _ => Err(reg.refuse("метод").into()),
    }
}

const STD_COLUMNS: [StdAttr; 4] = [
    StdAttr::Period,
    StdAttr::Recorder,
    StdAttr::LineNumber,
    StdAttr::Active,
];

struct Reg<'a> {
    app: &'a Arc<Application>,
    obj: ObjId,
    def: &'a ObjDef,
    method: &'a str,
}

impl<'a> Reg<'a> {
    fn new(app: &'a Arc<Application>, obj: ObjId, method: &'a str) -> Reg<'a> {
        Reg {
            app,
            obj,
            def: app.model().obj(obj),
            method,
        }
    }

    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(
            &format!("{}Менеджер", self.def.kind.name(Lang::Ru)),
            &format!("{}: {what}", self.method),
        )
    }

    fn known(&self) -> Result<(), HostError> {
        match &self.def.behavior.unknown {
            Some(what) => Err(self.refuse(what)),
            None => Ok(()),
        }
    }

    fn gets_one(&self) -> bool {
        matches!(self.method, "ПолучитьПоследнее" | "ПолучитьПервое")
    }

    fn slices(&self) -> bool {
        self.def.kind == ObjKind::InformationRegister
            && matches!(self.method, "СрезПоследних" | "СрезПервых")
    }

    fn periodic(&self) -> bool {
        !matches!(
            self.def.behavior.periodicity,
            None | Some(Periodicity::Nonperiodical)
        )
    }

    fn check_shape_with(&self, attributes: bool, separated: bool) -> CallResult<()> {
        if self.app.model().script != md_model::ScriptVariant::Russian {
            return Err(self.refuse("английский вариант встроенного языка").into());
        }
        let md = match self.def.kind {
            ObjKind::InformationRegister => MdKind::InformationRegister,
            ObjKind::AccumulationRegister => MdKind::AccumulationRegister,
            ObjKind::DocumentJournal => return Ok(()),
            _ => return Err(self.refuse("вид объекта").into()),
        };
        let full = format!("{}.{}", md.as_str(), self.def.name);
        let transparent = |ca: &md_model::MdObject| {
            let separate = crate::recordset::text(ca, "DataSeparation") == Some("Separate");
            let simultaneous = crate::recordset::text(ca, "SeparatedDataUse")
                == Some("IndependentlyAndSimultaneously");
            match self.def.kind {
                ObjKind::InformationRegister => separate && (separated || !simultaneous),
                ObjKind::AccumulationRegister => separate && !simultaneous,
                _ => false,
            }
        };
        let common = self
            .app
            .model()
            .config
            .objects
            .iter()
            .filter(|o| o.kind == MdKind::CommonAttribute)
            .any(|ca| applies(ca, &full) && !transparent(ca));
        if common {
            return Err(self.refuse("общий реквизит").into());
        }
        if !attributes && !self.gets_one() && self.fields(FieldRole::Attribute).next().is_some() {
            return Err(self.refuse("реквизиты регистра").into());
        }
        Ok(())
    }

    fn fields(&self, role: FieldRole) -> impl Iterator<Item = (usize, &'a FieldDef)> + 'a {
        self.def
            .fields
            .iter()
            .enumerate()
            .filter(move |(_, f)| f.std.is_none() && f.role == role)
    }

    fn std(&self, a: StdAttr) -> Option<(usize, &'a FieldDef)> {
        self.def
            .fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.std == Some(a))
    }

    fn std_columns(&self) -> Vec<String> {
        STD_COLUMNS
            .into_iter()
            .filter_map(|a| self.std(a))
            .map(|(_, f)| f.name.clone())
            .collect()
    }

    fn separator_columns(&self) -> Vec<String> {
        let full = format!("{}.{}", MdKind::InformationRegister.as_str(), self.def.name);
        self.app
            .model()
            .config
            .objects
            .iter()
            .filter(|o| o.kind == MdKind::CommonAttribute && applies(o, &full))
            .filter(|o| {
                crate::recordset::text(o, "SeparatedDataUse")
                    == Some("IndependentlyAndSimultaneously")
            })
            .map(|o| o.name.clone())
            .collect()
    }

    fn table(&self) -> String {
        format!("{}.{}", self.def.kind.name(Lang::Ru), self.def.name)
    }

    fn only_args(&self, args: &[Arg], n: usize) -> CallResult<()> {
        if args.len() > n {
            return Err(self.refuse("лишний параметр").into());
        }
        Ok(())
    }

    fn absent(&self, v: &Value, name: &str) -> CallResult<()> {
        match v {
            Value::Undefined => Ok(()),
            _ => Err(self.refuse(&format!("параметр {name}")).into()),
        }
    }

    fn period(&self, v: &Value, name: &str) -> CallResult<Option<Value>> {
        let catalog = platform_catalog::catalog();
        let is = |t: &str| {
            catalog
                .find_type(t)
                .is_some_and(|t| v.type_id() == TypeId::of_catalog(t))
        };
        match v {
            Value::Undefined => Ok(None),
            Value::Date(_) => Ok(Some(v.clone())),
            _ if is("МоментВремени") || is("Граница") => Ok(Some(v.clone())),
            _ => Err(self.refuse(&format!("{name}: тип периода")).into()),
        }
    }

    fn date(&self, v: &Value, name: &str) -> CallResult<Option<BslDate>> {
        match v {
            Value::Undefined => Ok(None),
            Value::Date(d) => Ok(Some(*d)),
            _ => Err(self
                .refuse(&format!(
                    "{name} не Дата (МоментВремени и Граница не записаны)"
                ))
                .into()),
        }
    }

    fn filter(
        &self,
        v: &Value,
        allowed: impl Fn(&FieldDef) -> bool,
        errors: Option<usize>,
    ) -> CallResult<Vec<(usize, Value)>> {
        if matches!(v, Value::Undefined) {
            return Ok(Vec::new());
        }
        if !is_structure(v) {
            let fixed = platform_catalog::catalog()
                .find_type("ФиксированнаяСтруктура")
                .is_some_and(|t| v.type_id() == TypeId::of_catalog(t));
            return Err(match errors {
                Some(n) if fixed => type_mismatch(n),
                _ => self.refuse("Отбор не Структура"),
            }
            .into());
        }
        let pairs = bsl_stdlib::structure_fields(v).ok_or_else(|| internal("a structure"))?;
        let mut out: Vec<(usize, Value)> = Vec::with_capacity(pairs.len());
        for (key, value) in pairs {
            let found = self
                .fields(FieldRole::Dimension)
                .find(|(_, f)| fold_name(&f.name) == fold_name(&key));
            let Some((i, f)) = found.filter(|(_, f)| allowed(f)) else {
                return Err(match errors {
                    Some(n) => value_mismatch(n),
                    None => self.refuse(&format!("Отбор по полю {key}")),
                }
                .into());
            };
            if matches!(value, Value::Undefined | Value::Null) {
                return Err(self.refuse(&format!("Отбор: значение поля {key}")).into());
            }
            if !accepts_key_value(self.app, &f.types, &value) {
                return Err(match errors {
                    Some(n) => value_mismatch(n),
                    None => self.refuse(&format!("Отбор: значение поля {key}")),
                }
                .into());
            }
            if out.iter().any(|(j, _)| *j == i) {
                return Err(self.refuse(&format!("Отбор: поле {key} дважды")).into());
            }
            out.push((i, value));
        }
        Ok(out)
    }

    fn order(&self, v: &Value) -> CallResult<bool> {
        match v {
            Value::Undefined => Ok(false),
            Value::String(s) => match fold_name(s.to_string_lossy().trim()).as_str() {
                x if x == fold_name("Возр") => Ok(false),
                x if x == fold_name("Убыв") => Ok(true),
                _ => Err(self.refuse("Порядок по полю").into()),
            },
            _ => Err(self.refuse("Порядок не Строка").into()),
        }
    }

    fn subset(
        &self,
        v: &Value,
        role: FieldRole,
        name: &str,
    ) -> CallResult<Vec<(usize, &'a FieldDef)>> {
        let all: Vec<(usize, &FieldDef)> = self.fields(role).collect();
        let text = match v {
            Value::Undefined => return Ok(all),
            Value::String(s) => s.to_string_lossy(),
            _ => return Err(self.refuse(&format!("{name} не Строка")).into()),
        };
        let wanted: Vec<String> = text
            .split(',')
            .map(|p| fold_name(p.trim()))
            .filter(|p| !p.is_empty())
            .collect();
        if wanted.is_empty() {
            return Ok(all);
        }
        for w in &wanted {
            if !all.iter().any(|(_, f)| fold_name(&f.name) == *w) {
                return Err(self.refuse(&format!("{name}: неизвестное имя")).into());
            }
        }
        Ok(all
            .into_iter()
            .filter(|(_, f)| wanted.contains(&fold_name(&f.name)))
            .collect())
    }

    fn name(&self, i: usize) -> CallResult<&'a str> {
        Ok(self
            .def
            .fields
            .get(i)
            .ok_or_else(|| internal("no field of the register"))?
            .name
            .as_str())
    }
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryingMethod {
    InfoGet,
    InfoSliceLast,
    InfoSliceFirst,
    InfoGetLast,
    InfoGetFirst,
    InfoSelect,
    InfoRecordRead,
    AccumBalance,
    AccumTurnovers,
    AccumSelect,
    AccumByRecorder,
    AccumSetRead,
    AccSetRead,
    JournalSelect,
    CriterionFind,
    CatalogChoiceData,
    FindMarkedForDeletion,
    DeleteObjects,
}

impl QueryingMethod {
    pub const ALL: [QueryingMethod; 18] = [
        QueryingMethod::InfoGet,
        QueryingMethod::InfoSliceLast,
        QueryingMethod::InfoSliceFirst,
        QueryingMethod::InfoGetLast,
        QueryingMethod::InfoGetFirst,
        QueryingMethod::InfoSelect,
        QueryingMethod::InfoRecordRead,
        QueryingMethod::AccumBalance,
        QueryingMethod::AccumTurnovers,
        QueryingMethod::AccumSelect,
        QueryingMethod::AccumByRecorder,
        QueryingMethod::AccumSetRead,
        QueryingMethod::AccSetRead,
        QueryingMethod::JournalSelect,
        QueryingMethod::CriterionFind,
        QueryingMethod::CatalogChoiceData,
        QueryingMethod::FindMarkedForDeletion,
        QueryingMethod::DeleteObjects,
    ];

    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            QueryingMethod::InfoGet => ("РегистрСведенийМенеджер", "Получить"),
            QueryingMethod::InfoSliceLast => ("РегистрСведенийМенеджер", "СрезПоследних"),
            QueryingMethod::InfoSliceFirst => ("РегистрСведенийМенеджер", "СрезПервых"),
            QueryingMethod::InfoGetLast => ("РегистрСведенийМенеджер", "ПолучитьПоследнее"),
            QueryingMethod::InfoGetFirst => ("РегистрСведенийМенеджер", "ПолучитьПервое"),
            QueryingMethod::InfoSelect => ("РегистрСведенийМенеджер", "Выбрать"),
            QueryingMethod::InfoRecordRead => ("РегистрСведенийМенеджерЗаписи", "Прочитать"),
            QueryingMethod::AccumBalance => ("РегистрНакопленияМенеджер", "Остатки"),
            QueryingMethod::AccumTurnovers => ("РегистрНакопленияМенеджер", "Обороты"),
            QueryingMethod::AccumSelect => ("РегистрНакопленияМенеджер", "Выбрать"),
            QueryingMethod::AccumByRecorder => {
                ("РегистрНакопленияМенеджер", "ВыбратьПоРегистратору")
            }
            QueryingMethod::AccumSetRead => ("РегистрНакопленияНаборЗаписей", "Прочитать"),
            QueryingMethod::AccSetRead => ("РегистрБухгалтерииНаборЗаписей", "Прочитать"),
            QueryingMethod::JournalSelect => ("ЖурналДокументовМенеджер", "Выбрать"),
            QueryingMethod::CriterionFind => ("КритерийОтбораМенеджер", "Найти"),
            QueryingMethod::CatalogChoiceData => ("СправочникМенеджер", "ПолучитьДанныеВыбора"),
            QueryingMethod::FindMarkedForDeletion => {
                ("Глобальный контекст", "НайтиПомеченныеНаУдаление")
            }
            QueryingMethod::DeleteObjects => ("Глобальный контекст", "УдалитьОбъекты"),
        }
    }

    fn admit(self, ex: &mut Execution) -> Result<(), HostError> {
        if crate::txn::CallTxn::of_call(ex).is_some_and(|t| t.poisoned()) {
            let (ty, member) = self.names();
            return Err(HostError::not_implemented(
                ty,
                &format!("{member}: в отравленной транзакции"),
            ));
        }
        Ok(())
    }
}

struct Stmt {
    method: QueryingMethod,
    params: Vec<(String, Value)>,
}

impl Stmt {
    fn new(method: QueryingMethod) -> Stmt {
        Stmt {
            method,
            params: Vec::new(),
        }
    }

    fn param(&mut self, v: Value) -> String {
        let name = format!("П{}", self.params.len());
        self.params.push((name.clone(), v));
        format!("&{name}")
    }

    fn equalities(
        &mut self,
        reg: &Reg,
        prefix: &str,
        pairs: &[(usize, Value)],
    ) -> CallResult<Vec<String>> {
        let mut out = Vec::with_capacity(pairs.len());
        for (i, v) in pairs {
            let p = self.param(v.clone());
            out.push(format!("{prefix}{} = {p}", reg.name(*i)?));
        }
        Ok(out)
    }

    fn condition(&mut self, reg: &Reg, pairs: &[(usize, Value)]) -> CallResult<Option<String>> {
        let cond = self.equalities(reg, "", pairs)?;
        Ok((!cond.is_empty()).then(|| cond.join(" И ")))
    }

    fn run(self, ex: &mut Execution, text: &str) -> CallResult<Value> {
        self.method.admit(ex)?;
        let mut a = [Arg::Val(Value::from(text))];
        let q = ex.construct_by_name("Запрос", &mut a)?;
        for (name, v) in self.params {
            let mut a = [Arg::Val(Value::from(name.as_str())), Arg::Val(v)];
            ex.call_method(&q, "УстановитьПараметр", &mut a, false)?;
        }
        Ok(ex.call_method(&q, "Выполнить", &mut [], true)?)
    }
}

fn acc_set_records(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    recorder: &Value,
) -> CallResult<(Value, Vec<i64>)> {
    let reg = Reg::new(app, obj, "Прочитать");
    let (Some((rec, _)), Some((line, _))) =
        (reg.std(StdAttr::Recorder), reg.std(StdAttr::LineNumber))
    else {
        return Err(internal("a standard field of a register").into());
    };
    let mut st = Stmt::new(QueryingMethod::AccSetRead);
    let p = st.param(recorder.clone());
    let name = reg.name(line)?;
    let text = format!(
        "ВЫБРАТЬ * ИЗ {} КАК Т ГДЕ Т.{} = {p} УПОРЯДОЧИТЬ ПО Т.{name}",
        reg.table(),
        reg.name(rec)?,
    );
    let result = st.run(ex, &text)?;
    let table = unload(ex, &result)?;
    let mut lines = Vec::new();
    let mut column = [Arg::Val(Value::from(name))];
    let numbers = ex.call_method(&table, "ВыгрузитьКолонку", &mut column, true)?;
    for v in bsl_stdlib::array_items(&numbers).unwrap_or_default() {
        match v {
            Value::Number(n) => lines.push(n.trunc_to_i64_saturating()),
            _ => return Err(internal("a line that is not a number").into()),
        }
    }
    Ok((table, lines))
}

pub(crate) fn catalog_choice_data(
    ex: &mut Execution,
    text: &str,
    params: Vec<(String, Value)>,
) -> CallResult<Value> {
    let mut st = Stmt::new(QueryingMethod::CatalogChoiceData);
    st.params = params;
    st.run(ex, text)
}

pub(crate) fn admit_delete_objects(ex: &mut Execution) -> Result<(), HostError> {
    QueryingMethod::DeleteObjects.admit(ex)
}

pub(crate) fn delete_objects_query(
    ex: &mut Execution,
    text: &str,
    params: Vec<(String, Value)>,
) -> CallResult<Value> {
    let mut st = Stmt::new(QueryingMethod::DeleteObjects);
    st.params = params;
    st.run(ex, text)
}

pub(crate) fn find_marked_query(ex: &mut Execution, text: &str) -> CallResult<Value> {
    Stmt::new(QueryingMethod::FindMarkedForDeletion).run(ex, text)
}

fn unload(ex: &mut Execution, result: &Value) -> CallResult<Value> {
    Ok(ex.call_method(result, "Выгрузить", &mut [], true)?)
}

fn select_list(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("Т.{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn order_list(names: &[String], desc: bool) -> String {
    let dir = if desc { " УБЫВ" } else { "" };
    names
        .iter()
        .map(|n| format!("Т.{n}{dir}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn names_of<'a>(it: impl Iterator<Item = (usize, &'a FieldDef)>) -> Vec<String> {
    it.map(|(_, f)| f.name.clone()).collect()
}

fn vt_params(parts: &[Option<String>]) -> String {
    let last = parts.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
    let shown: Vec<&str> = parts
        .iter()
        .take(last)
        .map(|p| p.as_deref().unwrap_or(""))
        .collect();
    shown.join(", ")
}

fn where_of(cond: &[String]) -> String {
    if cond.is_empty() {
        String::new()
    } else {
        format!(" ГДЕ {}", cond.join(" И "))
    }
}

fn info_slice(ex: &mut Execution, reg: &Reg, period: &Value, filter: &Value) -> CallResult<Value> {
    at_of(ex, period)?;
    let pairs = get_filter(ex, reg, filter)?;
    let mut st = Stmt::new(if reg.method == "СрезПоследних" {
        QueryingMethod::InfoSliceLast
    } else {
        QueryingMethod::InfoSliceFirst
    });
    let p = (!matches!(period, Value::Undefined)).then(|| st.param(period.clone()));
    let cond = st.condition(reg, &pairs)?;
    let [last, first] = reg.def.behavior.slice_totals;
    let totals = if reg.method == "СрезПоследних" {
        last
    } else {
        first
    };
    let mut fields: Vec<(usize, &FieldDef)> = STD_COLUMNS
        .into_iter()
        .filter(|a| !totals || !matches!(a, StdAttr::LineNumber | StdAttr::Active))
        .filter_map(|a| reg.std(a))
        .collect();
    for role in [
        FieldRole::Dimension,
        FieldRole::Resource,
        FieldRole::Attribute,
    ] {
        fields.extend(reg.fields(role));
    }
    let separators = reg.separator_columns();
    let mut cols = names_of(fields.iter().copied());
    cols.extend(separators.iter().cloned());
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {}.{}({}) КАК Т",
        select_list(&cols),
        reg.table(),
        reg.method,
        vt_params(&[p, cond])
    );
    poisoned_fails(ex)?;
    let result = st.run(ex, &text)?;
    let rows = unload(ex, &result)?;
    let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
    let columns = ex.get_member(&table, "Колонки")?;
    let add = |ex: &mut Execution, name: &str, ty: Value, title: &str| -> CallResult<()> {
        let mut a = [
            Arg::Val(Value::from(name)),
            Arg::Val(ty),
            Arg::Val(Value::from(title)),
            Arg::Val(Value::from(10i64)),
        ];
        ex.call_method(&columns, "Добавить", &mut a, true)?;
        Ok(())
    };
    for (i, f) in &fields {
        let whole_days = f.std == Some(StdAttr::Period)
            && !matches!(
                reg.def.behavior.periodicity,
                Some(Periodicity::Second | Periodicity::RecorderPosition)
            );
        let ty = if whole_days {
            let date = crate::model::TypeSet::date(md_model::DateFractions::Date);
            crate::values::typedesc::from_standard(reg.app, ex, &date)?
        } else {
            field_type(reg.app, ex, reg.obj, *i)?
        };
        add(ex, &f.name, ty, &crate::readtab::set_column_title(f))?;
    }
    for name in &separators {
        let ty = crate::recordset::separator_column(reg.app, ex, name)?;
        add(ex, name, ty, name)?;
    }
    for _ in 0..count(ex, &rows)? {
        ex.call_method(&table, "Добавить", &mut [], true)?;
    }
    for name in &cols {
        let mut a = [Arg::Val(Value::from(name.as_str()))];
        let values = ex.call_method(&rows, "ВыгрузитьКолонку", &mut a, true)?;
        let mut a = [Arg::Val(values), Arg::Val(Value::from(name.as_str()))];
        ex.call_method(&table, "ЗагрузитьКолонку", &mut a, false)?;
    }
    Ok(table)
}

struct GetAt {
    date: BslDate,
    without: bool,
    recorder: Option<Value>,
}

fn at_of(ex: &mut Execution, period: &Value) -> CallResult<Option<GetAt>> {
    use bsl_stdlib::api::{BoundaryKind, boundary_parts, point_in_time_parts};
    if matches!(period, Value::Undefined) {
        return Ok(None);
    }
    let (point, without) = match boundary_parts(ex, period)? {
        Some((v, kind)) => (v, !matches!(kind, BoundaryKind::Including)),
        None => (period.clone(), false),
    };
    let (date, recorder) = match &point {
        Value::Date(d) => (*d, None),
        other => match point_in_time_parts(ex, other)? {
            Some((d, r)) => (d, as_ref(&r).is_some_and(|r| !r.is_empty()).then_some(r)),
            None => return Err(period_mismatch().into()),
        },
    };
    Ok((date != BslDate::EMPTY).then_some(GetAt {
        date,
        without,
        recorder,
    }))
}

fn period_mismatch() -> HostError {
    let mut e = HostError::text(
        "Несоответствие типов (Параметр номер \"\"1\"\")",
        "Type mismatch (Parameter number \"\"1\"\")",
    );
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::ScriptRuntimeError,
        bsl_vm::Category::ScriptUseError,
    ]));
    e
}

fn get_filter(ex: &mut Execution, reg: &Reg, v: &Value) -> CallResult<Vec<(usize, Value)>> {
    filter_of(ex, reg, v, 2)
}

fn filter_of(
    ex: &mut Execution,
    reg: &Reg,
    v: &Value,
    n: usize,
) -> CallResult<Vec<(usize, Value)>> {
    if matches!(v, Value::Undefined) || reg.fields(FieldRole::Dimension).next().is_none() {
        return Ok(Vec::new());
    }
    if !is_structure(v) {
        return Err(type_mismatch(n).into());
    }
    let pairs = bsl_stdlib::structure_fields(v).ok_or_else(|| internal("a structure"))?;
    let mut out: Vec<(usize, Value)> = Vec::with_capacity(pairs.len());
    for (key, value) in pairs {
        let key_name = fold_name(&key);
        let found = reg
            .fields(FieldRole::Dimension)
            .chain(reg.fields(FieldRole::Attribute))
            .find(|(_, f)| fold_name(&f.name) == key_name);
        let Some((i, f)) = found else {
            let common = reg
                .separator_columns()
                .iter()
                .any(|n| fold_name(n) == key_name);
            return Err(if common {
                reg.refuse(&format!("Отбор по общему реквизиту {key}"))
            } else {
                value_mismatch(n)
            }
            .into());
        };
        let cast = crate::values::typedesc::cast_to_field(reg.app, ex, f, value)?;
        out.push((i, cast));
    }
    Ok(out)
}

fn info_get(ex: &mut Execution, reg: &Reg, period: &Value, filter: &Value) -> CallResult<Value> {
    let last = reg.method == "ПолучитьПоследнее";
    let at = at_of(ex, period)?;
    let pairs = get_filter(ex, reg, filter)?;
    read_right(ex, reg.app, reg, reg.method)?;
    let out = ex.construct_by_name("Структура", &mut [])?;
    let res: Vec<(usize, &FieldDef)> = reg.fields(FieldRole::Resource).collect();
    if res.is_empty() {
        return Ok(out);
    }
    let names: Vec<String> = res.iter().map(|(_, f)| f.name.clone()).collect();
    let by_recorder = reg.def.behavior.periodicity == Some(Periodicity::RecorderPosition);
    let mut st = Stmt::new(if last {
        QueryingMethod::InfoGetLast
    } else {
        QueryingMethod::InfoGetFirst
    });
    let mut order = names_of(reg.std(StdAttr::Period).into_iter());
    if by_recorder {
        order.extend(names_of(reg.std(StdAttr::Recorder).into_iter()));
    }
    let dims = names_of(reg.fields(FieldRole::Dimension));
    let first = reg.fields(FieldRole::Dimension).next().map(|(i, _)| i);
    let by_dims = pairs.iter().any(|(i, _)| Some(*i) == first);
    let mut order = order_list(&order, last);
    if !dims.is_empty() {
        order = format!("{order}, {}", order_list(&dims, last && !by_dims));
    }
    let source = if by_recorder && at.as_ref().is_some_and(|a| a.recorder.is_some()) {
        let p = Some(st.param(period.clone()));
        let cond = st.condition(reg, &pairs)?;
        let vt = if last {
            "СрезПоследних"
        } else {
            "СрезПервых"
        };
        format!("{}.{vt}({}) КАК Т", reg.table(), vt_params(&[p, cond]))
    } else {
        let mut cond = st.equalities(reg, "Т.", &pairs)?;
        if let (Some(a), Some((_, f))) = (&at, reg.std(StdAttr::Period)) {
            let sign = match (last, a.without) {
                (true, false) => "<=",
                (true, true) => "<",
                (false, false) => ">=",
                (false, true) => ">",
            };
            cond.push(format!(
                "Т.{} {sign} {}",
                f.name,
                st.param(Value::Date(a.date))
            ));
        }
        if reg.def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate)
            && let Some((_, f)) = reg.std(StdAttr::Active)
        {
            cond.push(format!("Т.{} = ИСТИНА", f.name));
        }
        format!("{} КАК Т{}", reg.table(), where_of(&cond))
    };
    let text = format!(
        "ВЫБРАТЬ ПЕРВЫЕ 1 {} ИЗ {source} УПОРЯДОЧИТЬ ПО {order}",
        select_list(&names)
    );
    poisoned_fails(ex)?;
    let result = st.run(ex, &text)?;
    resources_of(ex, reg, &result, &res, out)
}

fn info_select(
    ex: &mut Execution,
    reg: &Reg,
    begin: &Value,
    end: &Value,
    filter: (&Value, usize),
    order: &Value,
) -> CallResult<Value> {
    let desc = select_order(reg, order)?;
    let (b, e) = (at_of(ex, begin)?, at_of(ex, end)?);
    let pairs = select_filter(ex, reg, filter.0, filter.1)?;
    let mut st = Stmt::new(QueryingMethod::InfoSelect);
    let mut cond = Vec::new();
    let period = reg.std(StdAttr::Period).map(|(_, f)| f.name.clone());
    if let Some(name) = &period {
        for (at, sign) in [(b, ">"), (e, "<")] {
            if let Some(a) = at {
                cond.push(bound(&mut st, reg, name, &a, sign));
            }
        }
    }
    cond.extend(st.equalities(reg, "Т.", &pairs)?);
    let mut cols = reg.std_columns();
    let dims = names_of(reg.fields(FieldRole::Dimension));
    cols.extend(dims.iter().cloned());
    cols.extend(names_of(reg.fields(FieldRole::Resource)));
    cols.extend(names_of(reg.fields(FieldRole::Attribute)));
    cols.extend(reg.separator_columns());
    let mut ord: Vec<String> = period.iter().cloned().collect();
    if by_position(reg) {
        ord.extend(names_of(reg.std(StdAttr::Recorder).into_iter()));
    }
    ord.extend(dims);
    let mut text = format!(
        "ВЫБРАТЬ {} ИЗ {} КАК Т{}",
        select_list(&cols),
        reg.table(),
        where_of(&cond)
    );
    if !ord.is_empty() {
        text = format!("{text} УПОРЯДОЧИТЬ ПО {}", order_list(&ord, desc));
    }
    if let Some(txn) = poisoned_txn(ex) {
        return Selection::poisoned(ex, reg, cols, txn);
    }
    let result = st.run(ex, &text)?;
    Selection::create(ex, reg, &result, cols)
}

fn by_position(reg: &Reg) -> bool {
    reg.def.behavior.periodicity == Some(Periodicity::RecorderPosition)
}

fn bound(st: &mut Stmt, reg: &Reg, period: &str, at: &GetAt, sign: &str) -> String {
    let eq = if at.without { "" } else { "=" };
    let recorder = reg.std(StdAttr::Recorder).filter(|_| by_position(reg));
    match (&at.recorder, recorder) {
        (Some(r), Some((_, f))) => {
            let (d, d2, r) = (
                st.param(Value::Date(at.date)),
                st.param(Value::Date(at.date)),
                st.param(r.clone()),
            );
            format!(
                "(Т.{period} {sign} {d} ИЛИ Т.{period} = {d2} И Т.{} {sign}{eq} {r})",
                f.name
            )
        }
        _ => format!("Т.{period} {sign}{eq} {}", st.param(Value::Date(at.date))),
    }
}

fn select_order(reg: &Reg, v: &Value) -> CallResult<bool> {
    let text = match v {
        Value::Undefined => return Ok(false),
        Value::String(s) => s.to_string_lossy().trim().to_string(),
        _ => return Err(crate::select::wrong_attribute().into()),
    };
    let word = fold_name(&text);
    if word.is_empty() || word == fold_name("Возр") {
        return Ok(false);
    }
    if word == fold_name("Убыв") {
        return Ok(true);
    }
    let name = fold_name(text.split_whitespace().next().unwrap_or(""));
    let field = reg
        .fields(FieldRole::Dimension)
        .chain(reg.fields(FieldRole::Attribute))
        .find(|(_, f)| fold_name(&f.name) == name);
    Err(match field {
        Some((_, f)) if f.indexed || reg_child_flag(reg, f, "Master") => {
            reg.refuse("Порядок по полю")
        }
        Some(_) => HostError::text(
            "Выборка может быть упорядочена только по реквизитам, имеющими базовый тип и для которых установлен признак индексирования",
            "Selection can be ordered only by indexed attributes of base types",
        ),
        None => crate::select::wrong_attribute(),
    }
    .into())
}

pub(crate) fn info_get_exact(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    args: &[Arg],
) -> CallResult<Value> {
    let reg = Reg::new(app, obj, "Получить");
    reg.known()?;
    reg.check_shape_with(true, true)?;
    let n = usize::from(reg.periodic());
    let at = if reg.periodic() {
        let period = arg_value(ex, args, 0)?;
        if matches!(period, Value::Undefined) {
            return Err(value_mismatch(1).into());
        }
        at_of(ex, &period)?
    } else {
        None
    };
    let filter = arg_value(ex, args, n)?;
    let dims: Vec<usize> = reg.fields(FieldRole::Dimension).map(|(i, _)| i).collect();
    if matches!(filter, Value::Undefined) && !dims.is_empty() {
        return Err(value_mismatch(n + 1).into());
    }
    let pairs = filter_of(ex, &reg, &filter, n + 1)?;
    if dims.iter().any(|d| !pairs.iter().any(|(i, _)| i == d)) {
        return Err(value_mismatch(n + 1).into());
    }
    read_right(ex, app, &reg, "ПолучитьПоследнее")?;
    let mut st = Stmt::new(QueryingMethod::InfoGet);
    let mut cond = st.equalities(&reg, "Т.", &pairs)?;
    let mut order = Vec::new();
    if let Some((_, f)) = reg.std(StdAttr::Period) {
        order.push(f.name.clone());
        if let Some(a) = &at {
            cond.push(format!("Т.{} = {}", f.name, st.param(Value::Date(a.date))));
        }
    }
    if let Some((_, f)) = reg.std(StdAttr::Recorder).filter(|_| by_position(&reg)) {
        order.push(f.name.clone());
        if let Some(r) = at.as_ref().and_then(|a| a.recorder.clone()) {
            cond.push(format!("Т.{} = {}", f.name, st.param(r)));
        }
    }
    if let Some((_, f)) = reg.std(StdAttr::Active) {
        cond.push(format!("Т.{} = ИСТИНА", f.name));
    }
    let res: Vec<(usize, &FieldDef)> = reg.fields(FieldRole::Resource).collect();
    let out = ex.construct_by_name("Структура", &mut [])?;
    if res.is_empty() {
        return Ok(out);
    }
    let names: Vec<String> = res.iter().map(|(_, f)| f.name.clone()).collect();
    let mut text = format!(
        "ВЫБРАТЬ ПЕРВЫЕ 1 {} ИЗ {} КАК Т{}",
        select_list(&names),
        reg.table(),
        where_of(&cond)
    );
    if !order.is_empty() {
        text = format!("{text} УПОРЯДОЧИТЬ ПО {}", order_list(&order, false));
    }
    let result = st.run(ex, &text)?;
    resources_of(ex, &reg, &result, &res, out)
}

pub(crate) fn has_separator_column(app: &Arc<Application>, obj: ObjId) -> bool {
    !Reg::new(app, obj, "Получить")
        .separator_columns()
        .is_empty()
}

fn resources_of(
    ex: &mut Execution,
    reg: &Reg,
    result: &Value,
    res: &[(usize, &FieldDef)],
    out: Value,
) -> CallResult<Value> {
    let table = unload(ex, result)?;
    let row = match count(ex, &table)? {
        0 => None,
        _ => Some(row_at(ex, &table, 0)?),
    };
    for (_, f) in res {
        let v = match &row {
            Some(row) => ex.get_member(row, &f.name)?,
            None => default_of(reg.app, f)?,
        };
        let mut a = [Arg::Val(Value::from(f.name.as_str())), Arg::Val(v)];
        ex.call_method(&out, "Вставить", &mut a, false)?;
    }
    Ok(out)
}

fn select_filter(
    ex: &mut Execution,
    reg: &Reg,
    v: &Value,
    n: usize,
) -> CallResult<Vec<(usize, Value)>> {
    if matches!(v, Value::Undefined) || reg.fields(FieldRole::Dimension).next().is_none() {
        return Ok(Vec::new());
    }
    if !is_structure(v) {
        return Err(type_mismatch(n).into());
    }
    let pairs = bsl_stdlib::structure_fields(v).ok_or_else(|| internal("a structure"))?;
    if pairs.len() > 1 {
        return Err(value_mismatch(n).into());
    }
    let mut out = Vec::with_capacity(pairs.len());
    for (key, value) in pairs {
        if reg
            .separator_columns()
            .iter()
            .any(|n| fold_name(n) == fold_name(&key))
        {
            return Err(reg
                .refuse(&format!("Отбор по общему реквизиту {key}"))
                .into());
        }
        let (i, f) = reg
            .fields(FieldRole::Dimension)
            .chain(reg.fields(FieldRole::Attribute))
            .find(|(_, f)| fold_name(&f.name) == fold_name(&key))
            .filter(|(_, f)| f.indexed || reg_child_flag(reg, f, "Master"))
            .ok_or_else(|| value_mismatch(n))?;
        out.push((
            i,
            crate::values::typedesc::cast_to_field(reg.app, ex, f, value)?,
        ));
    }
    Ok(out)
}

fn reg_child_flag(reg: &Reg, f: &FieldDef, name: &str) -> bool {
    let Some(id) = f.md else { return false };
    reg.app
        .model()
        .config
        .object(reg.def.md)
        .and_then(|o| o.children.iter().find(|c| c.id == id))
        .and_then(|c| c.props.iter().find(|p| p.name == name))
        .is_some_and(|p| matches!(p.value, md_model::Value::Bool(true)))
}

fn accum_balance(
    ex: &mut Execution,
    reg: &Reg,
    at: &Value,
    filter: &Value,
    dims: &Value,
    resources: &Value,
) -> CallResult<Value> {
    if reg.def.behavior.register_type != Some(AccumRegType::Balance) {
        let t = "Для оборотного регистра данная операция недоступна!";
        return Err(HostError::text(t, t).into());
    }
    let at = reg.period(at, "МоментВремени")?;
    let pairs = reg.filter(filter, |_| true, Some(2))?;
    let dims = reg.subset(dims, FieldRole::Dimension, "Измерения")?;
    let resources = reg.subset(resources, FieldRole::Resource, "Ресурсы")?;
    let mut st = Stmt::new(QueryingMethod::AccumBalance);
    let p = at.map(|v| st.param(v));
    let cond = st.condition(reg, &pairs)?;
    let mut cols: Vec<String> = dims.iter().map(|(_, f)| format!("Т.{}", f.name)).collect();
    for (_, f) in &resources {
        cols.push(format!("Т.{0}Остаток КАК {0}", f.name));
    }
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {}.Остатки({}) КАК Т",
        cols.join(", "),
        reg.table(),
        vt_params(&[p, cond])
    );
    let result = st.run(ex, &text)?;
    unload(ex, &result)
}

fn accum_turnovers(
    ex: &mut Execution,
    reg: &Reg,
    begin: &Value,
    end: &Value,
    filter: &Value,
    dims: &Value,
    resources: &Value,
) -> CallResult<Value> {
    let b = reg.period(begin, "Начало")?;
    let e = reg.period(end, "Конец")?;
    let pairs = reg.filter(filter, |_| true, None)?;
    let dims = reg.subset(dims, FieldRole::Dimension, "Измерения")?;
    let resources = reg.subset(resources, FieldRole::Resource, "Ресурсы")?;
    let mut st = Stmt::new(QueryingMethod::AccumTurnovers);
    let b = b.map(|v| st.param(v));
    let e = e.map(|v| st.param(v));
    let cond = st.condition(reg, &pairs)?;
    let mut cols: Vec<String> = dims.iter().map(|(_, f)| format!("Т.{}", f.name)).collect();
    let balance = reg.def.behavior.register_type == Some(AccumRegType::Balance);
    for (_, f) in &resources {
        if balance {
            cols.push(format!("Т.{0}Приход КАК {0}Приход", f.name));
            cols.push(format!("Т.{0}Расход КАК {0}Расход", f.name));
        } else {
            cols.push(format!("Т.{0}Оборот КАК {0}", f.name));
        }
    }
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {}.Обороты({}) КАК Т",
        cols.join(", "),
        reg.table(),
        vt_params(&[b, e, None, cond])
    );
    let result = st.run(ex, &text)?;
    unload(ex, &result)
}

fn accum_columns(reg: &Reg) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for a in [
        StdAttr::Period,
        StdAttr::Recorder,
        StdAttr::LineNumber,
        StdAttr::Active,
        StdAttr::RecordType,
    ] {
        if let Some((i, f)) = reg.std(a) {
            out.push((i, f.name.clone()));
        }
    }
    for role in [
        FieldRole::Dimension,
        FieldRole::Resource,
        FieldRole::Attribute,
    ] {
        out.extend(reg.fields(role).map(|(i, f)| (i, f.name.clone())));
    }
    out
}

fn accum_select(
    ex: &mut Execution,
    reg: &Reg,
    begin: &Value,
    end: &Value,
    filter: &Value,
    order: &Value,
) -> CallResult<Value> {
    let desc = reg.order(order)?;
    let (b, e) = (reg.date(begin, "Начало")?, reg.date(end, "Конец")?);
    let pairs = reg.filter(filter, |f| f.indexed, None)?;
    if pairs.len() > 1 {
        return Err(reg.refuse("Отбор из нескольких полей").into());
    }
    let cols: Vec<String> = accum_columns(reg).into_iter().map(|(_, n)| n).collect();
    let period = reg.name(reg.std(StdAttr::Period).map_or(usize::MAX, |(i, _)| i))?;
    let mut st = Stmt::new(QueryingMethod::AccumSelect);
    let mut cond = Vec::new();
    if let Some(d) = b {
        cond.push(format!("Т.{period} >= {}", st.param(Value::Date(d))));
    }
    if let Some(d) = e {
        cond.push(format!("Т.{period} <= {}", st.param(Value::Date(d))));
    }
    cond.extend(st.equalities(reg, "Т.", &pairs)?);
    let order = order_list(&record_order(reg)?, desc);
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {} КАК Т{} УПОРЯДОЧИТЬ ПО {order}",
        select_list(&cols),
        reg.table(),
        where_of(&cond)
    );
    if let Some(txn) = poisoned_txn(ex) {
        return Selection::poisoned(ex, reg, cols, txn);
    }
    let result = st.run(ex, &text)?;
    Selection::create(ex, reg, &result, cols)
}

fn record_order(reg: &Reg) -> CallResult<Vec<String>> {
    let mut names = Vec::new();
    for a in [StdAttr::Period, StdAttr::Recorder, StdAttr::LineNumber] {
        let (i, _) = reg
            .std(a)
            .ok_or_else(|| internal("a standard field of a register"))?;
        names.push(reg.name(i)?.to_string());
    }
    Ok(names)
}

fn recorder_of(app: &Application, register: ObjId, v: &Value) -> Option<RefValue> {
    let r = as_ref(v)?;
    let doc = app.model().obj(r.obj);
    let md = app.model().obj(register).md;
    (doc.kind == ObjKind::Document && doc.behavior.register_records.contains(&md)).then_some(r)
}

fn document_of(app: &Application, v: &Value) -> Option<RefValue> {
    let r = as_ref(v)?;
    (app.model().obj(r.obj).kind == ObjKind::Document && !r.is_empty()).then_some(r)
}

fn accum_by_recorder(ex: &mut Execution, reg: &Reg, recorder: &Value) -> CallResult<Value> {
    if document_of(reg.app, recorder).is_none() {
        return Err(reg.refuse("Регистратор не ссылка на документ").into());
    }
    let all = accum_columns(reg);
    let cols: Vec<String> = all
        .iter()
        .filter(|(i, _)| reg.def.fields.get(*i).and_then(|f| f.std) != Some(StdAttr::Recorder))
        .map(|(_, n)| n.clone())
        .collect();
    let (Some((rec, _)), Some((line, _))) =
        (reg.std(StdAttr::Recorder), reg.std(StdAttr::LineNumber))
    else {
        return Err(internal("a standard field of a register").into());
    };
    let mut st = Stmt::new(QueryingMethod::AccumByRecorder);
    let p = st.param(recorder.clone());
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {} КАК Т ГДЕ Т.{} = {p} УПОРЯДОЧИТЬ ПО Т.{}",
        select_list(&cols),
        reg.table(),
        reg.name(rec)?,
        reg.name(line)?
    );
    if let Some(txn) = poisoned_txn(ex) {
        return Selection::poisoned(ex, reg, cols, txn);
    }
    let result = st.run(ex, &text)?;
    Selection::create(ex, reg, &result, cols)
}

fn poisoned(ex: &mut Execution) -> bool {
    crate::txn::CallTxn::of_call(ex).is_some_and(|t| t.poisoned())
}

fn poisoned_fails(ex: &mut Execution) -> CallResult<()> {
    if poisoned(ex) {
        return Err(crate::txn::TxnError::Poisoned.call_error(ex));
    }
    Ok(())
}

fn poisoned_txn(ex: &mut Execution) -> Option<u64> {
    crate::txn::CallTxn::of_call(ex)
        .filter(|t| t.poisoned())
        .and_then(|t| t.id())
}

fn journal_select(ex: &mut Execution, reg: &Reg, begin: &Value, end: &Value) -> CallResult<Value> {
    let (b, e) = (reg.date(begin, "Начало")?, reg.date(end, "Конец")?);
    let mut cols: Vec<String> = ["Ссылка", "Дата", "Номер", "Проведен", "ПометкаУдаления"]
        .iter()
        .map(ToString::to_string)
        .collect();
    cols.extend(
        reg.def
            .fields
            .iter()
            .filter(|f| f.std.is_none())
            .map(|f| f.name.clone()),
    );
    let mut st = Stmt::new(QueryingMethod::JournalSelect);
    let mut cond = Vec::new();
    if let Some(d) = b {
        cond.push(format!("Т.Дата >= {}", st.param(Value::Date(d))));
    }
    if let Some(d) = e {
        cond.push(format!("Т.Дата <= {}", st.param(Value::Date(d))));
    }
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {} КАК Т{} УПОРЯДОЧИТЬ ПО Т.Дата, Т.Ссылка",
        select_list(&cols),
        reg.table(),
        where_of(&cond)
    );
    if let Some(txn) = poisoned_txn(ex) {
        return Selection::poisoned(ex, reg, cols, txn);
    }
    let result = st.run(ex, &text)?;
    Selection::create(ex, reg, &result, cols)
}

fn count(ex: &mut Execution, table: &Value) -> CallResult<usize> {
    match ex.call_method(table, "Количество", &mut [], true)? {
        Value::Number(n) => {
            Ok(usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| internal("a count"))?)
        }
        _ => Err(internal("a count").into()),
    }
}

fn row_at(ex: &mut Execution, table: &Value, i: usize) -> CallResult<Value> {
    let n = i64::try_from(i).map_err(|_| internal("a row index"))?;
    let mut a = [Arg::Val(Value::from(n))];
    Ok(ex.call_method(table, "Получить", &mut a, true)?)
}

fn type_of(app: &Application, obj: ObjId, cat: Category) -> Result<TypeId, HostError> {
    app.types()
        .and_then(|t| t.type_of(obj, cat))
        .ok_or_else(|| internal("no applied type of the register"))
}

fn template_member(ex: &Execution, ty: TypeId, m: MemberId) -> Option<(bool, &'static str)> {
    let t = ex.runtime().types().app_type(ty)?.template?;
    member_name(platform_catalog::catalog(), t, m).map(|(method, ru, _)| (method, ru))
}

fn position(names: &[String], name: &str) -> Option<usize> {
    let wanted = fold_name(name);
    names.iter().position(|n| fold_name(n) == wanted)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Before,
    Row,
    After,
}

struct Selection {
    ty: TypeId,
    type_name: String,
    inner: Option<Value>,
    poisoned_in: Option<u64>,
    cols: Vec<String>,
    at: Cell<At>,
}

impl Selection {
    fn has_period(&self) -> bool {
        position(&self.cols, "Период").is_some()
    }

    fn create(
        ex: &mut Execution,
        reg: &Reg,
        result: &Value,
        cols: Vec<String>,
    ) -> CallResult<Value> {
        let inner = ex.call_method(result, "Выбрать", &mut [], true)?;
        Selection::make(ex, reg, Some(inner), cols, None)
    }

    fn poisoned(ex: &mut Execution, reg: &Reg, cols: Vec<String>, txn: u64) -> CallResult<Value> {
        Selection::make(ex, reg, None, cols, Some(txn))
    }

    fn make(
        ex: &mut Execution,
        reg: &Reg,
        inner: Option<Value>,
        cols: Vec<String>,
        poisoned_in: Option<u64>,
    ) -> CallResult<Value> {
        crate::read_budget::reserve(
            ex,
            cols.iter()
                .fold(256u64, |n, c| n.saturating_add(c.len() as u64)),
        )?;
        Ok(Value::Object(Rc::new(Selection {
            ty: type_of(reg.app, reg.obj, Category::Selection)?,
            type_name: format!("{}Выборка", reg.def.kind.name(Lang::Ru)),
            inner,
            poisoned_in,
            cols,
            at: Cell::new(At::Before),
        })))
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(&self.type_name, member)
    }

    fn refuse_poisoned(&self, member: &str) -> HostError {
        self.refuse(&format!("{member}: выборка отравленной транзакции"))
    }

    fn field(&self, ex: &mut Execution, name: &str) -> CallResult<Value> {
        let Some(i) = position(&self.cols, name) else {
            return Err(self.refuse(name).into());
        };
        let Some(inner) = &self.inner else {
            return Err(self.refuse_poisoned(name).into());
        };
        if self.at.get() != At::Row {
            return Ok(Value::Undefined);
        }
        let col = self
            .cols
            .get(i)
            .ok_or_else(|| internal("a column"))?
            .clone();
        Ok(ex.get_member(inner, &col)?)
    }
}

impl HostObject for Selection {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::new()))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m.0 >= FIELD_BASE {
            let i = (m.0 - FIELD_BASE) as usize;
            let name = self
                .cols
                .get(i)
                .ok_or_else(|| internal("a column"))?
                .clone();
            return self.field(ex, &name);
        }
        match template_member(ex, self.ty, m) {
            Some((false, ru)) => {
                let info =
                    self.at.get() == At::Row && self.type_name.starts_with("РегистрСведений");
                match crate::recordset::unstored_std(ru) {
                    Some(v) if info && position(&self.cols, ru).is_none() => Ok(v),
                    _ => self.field(ex, ru),
                }
            }
            Some((true, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = template_member(ex, self.ty, m).map_or_else(
            || {
                let i = m.0.wrapping_sub(FIELD_BASE) as usize;
                self.cols.get(i).cloned().unwrap_or_default()
            },
            |n| n.1.to_string(),
        );
        Err(self.refuse(&format!("{name} (запись)")).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m == POINT_IN_TIME {
            return crate::recordset::record_moment(ex, self)?
                .ok_or_else(|| self.refuse("МоментВремени").into());
        }
        match template_member(ex, self.ty, m) {
            Some((true, "Следующий")) if args.is_empty() => {
                let now = poisoned_txn(ex);
                let Some(inner) = &self.inner else {
                    if self.at.get() == At::Before && now.is_some() && now == self.poisoned_in {
                        self.at.set(At::After);
                        return Err(crate::txn::TxnError::Poisoned.call_error(ex));
                    }
                    return Err(self.refuse_poisoned("Следующий").into());
                };
                if now.is_some() {
                    return Err(self
                        .refuse("Следующий: выборка, сделанная до отравления транзакции")
                        .into());
                }
                if self.at.get() == At::After {
                    return Ok(Value::Bool(false));
                }
                let next = ex.call_method(inner, "Следующий", &mut [], true)?;
                let Value::Bool(b) = next else {
                    return Err(internal("Следующий").into());
                };
                self.at.set(if b { At::Row } else { At::After });
                Ok(Value::Bool(b))
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if is_point_in_time(name) && self.has_period() {
            return Some(POINT_IN_TIME);
        }
        let i = position(&self.cols, name)?;
        FIELD_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == POINT_IN_TIME {
            return Some(POINT_IN_TIME_KIND);
        }
        let i = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        (i < self.cols.len()).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
}

fn is_storage_field(f: &crate::model::FieldDef) -> bool {
    matches!(f.types.single(), Some(crate::model::TypeAtom::ValueStorage))
}

fn unfilled(def: &ObjDef, f: &crate::model::FieldDef, why: &str) {
    eprintln!(
        "yellowcode: {}.{}: the fill value of a new record is not taken: {why}",
        def.name, f.name
    );
}

struct RecordManager {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    fields: Vec<usize>,
    values: RefCell<Vec<Value>>,
    pending: RefCell<Vec<(usize, ObjId, String)>>,
    selected: Cell<bool>,
    read_key: RefCell<Option<Vec<Value>>>,
    touched: RefCell<Vec<bool>>,
    failed_in_poison: Cell<bool>,
    read_once: Cell<bool>,
    seps: Vec<(String, Value)>,
    std: RefCell<[Value; 3]>,
}

const MANAGER_STD: [(&str, &str); 3] = [
    ("Активность", "Active"),
    ("НомерСтроки", "LineNumber"),
    ("Регистратор", "Recorder"),
];

fn manager_std() -> RefCell<[Value; 3]> {
    RefCell::new([
        Value::Bool(true),
        Value::Number(bsl_prim::Number::zero()),
        Value::Undefined,
    ])
}

pub fn record_manager_key_names(v: &Value) -> Option<Vec<String>> {
    let m = v.as_object()?.as_any().downcast_ref::<RecordManager>()?;
    let def = m.def();
    let name = |s: usize| Some(def.fields.get(*m.fields.get(s)?)?.name.clone());
    m.key_slots().into_iter().map(name).collect()
}

impl RecordManager {
    fn has_period(&self) -> bool {
        self.slot("Период").is_some()
    }

    fn create(ex: &mut Execution, reg: &Reg) -> CallResult<Value> {
        let mut fields: Vec<usize> = reg
            .std(StdAttr::Period)
            .map(|(i, _)| i)
            .into_iter()
            .collect();
        fields.extend(reg.fields(FieldRole::Dimension).map(|(i, _)| i));
        fields.extend(reg.fields(FieldRole::Resource).map(|(i, _)| i));
        fields.extend(reg.fields(FieldRole::Attribute).map(|(i, _)| i));
        let model = reg.app.model();
        let md = model.config.object(reg.def.md);
        let mut values = Vec::with_capacity(fields.len());
        let mut pending = Vec::new();
        for (slot, &i) in fields.iter().enumerate() {
            let f = reg.def.fields.get(i).ok_or_else(|| internal("a field"))?;
            let empty = default_of(reg.app, f)?;
            use crate::objects::fill::OfNew;
            let of = crate::objects::fill::of_new_record(reg.app, ex, md, f, empty.clone())?;
            values.push(match of {
                OfNew::Value(v) => crate::recordset::record_period(reg.def, f, v),
                OfNew::Predefined(obj, item) => {
                    pending.push((slot, obj, item));
                    empty
                }
                OfNew::Unread(text) => {
                    unfilled(reg.def, f, &format!("{text} is not read"));
                    empty
                }
            });
        }
        crate::read_budget::reserve(ex, 256u64.saturating_add(64 * fields.len() as u64))?;
        let n = fields.len();
        let seps = Self::separators(ex, reg)?;
        Ok(Value::Object(Rc::new(RecordManager {
            app: reg.app.clone(),
            obj: reg.obj,
            ty: type_of(reg.app, reg.obj, Category::RecordManager)?,
            fields,
            values: RefCell::new(values),
            pending: RefCell::new(pending),
            selected: Cell::new(false),
            read_key: RefCell::new(None),
            touched: RefCell::new(vec![false; n]),
            failed_in_poison: Cell::new(false),
            read_once: Cell::new(false),
            seps,
            std: manager_std(),
        })))
    }

    fn fill(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        if args.is_empty() {
            return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into());
        }
        let data = arg_value(ex, args, 0)?;
        if let Some(m) = self.app.modules().record_set_module(self.obj) {
            let module = self.app.modules().compiled_or_fatal(m, ex.lang())?;
            if ["ОбработкаЗаполнения", "Filling"]
                .iter()
                .any(|n| module.method(n).is_some())
            {
                return Err(self
                    .refuse("Заполнить: у набора есть ОбработкаЗаполнения")
                    .into());
            }
        }
        self.settle(ex, None)?;
        crate::objects::fill::fill_into(ex, &self.app, self.obj, &data, self)?;
        Ok(Value::Undefined)
    }

    fn separators(ex: &mut Execution, reg: &Reg) -> CallResult<Vec<(String, Value)>> {
        let full = format!("{}.{}", MdKind::InformationRegister.as_str(), reg.def.name);
        let names: Vec<String> = reg
            .app
            .model()
            .config
            .objects
            .iter()
            .filter(|o| {
                o.kind == MdKind::CommonAttribute
                    && applies(o, &full)
                    && crate::recordset::text(o, "DataSeparation") == Some("Separate")
                    && crate::recordset::text(o, "SeparatedDataUse")
                        == Some("IndependentlyAndSimultaneously")
            })
            .map(|o| o.name.clone())
            .collect();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(scope) = reg.app.options().area() {
            let st = reg
                .app
                .model()
                .storage_of(reg.obj)
                .ok_or_else(|| internal("the register has no storage"))?;
            let ti = reg
                .app
                .store()
                .storage()
                .try_table(st.main)
                .ok_or_else(|| internal("no main table of the register"))?;
            let values = scope
                .area(ti)
                .map_err(|_| internal("the area of the register"))?;
            let zero = ibschema::fields::FieldValue::Number(ibschema::Numeric::from_i64(0));
            if values.iter().any(|v| !matches!((v, &zero), (ibschema::fields::FieldValue::Number(a), ibschema::fields::FieldValue::Number(b)) if a.eq_value(b))) {
                return Err(reg.refuse("общий реквизит").into());
            }
        }
        let set = crate::recordset::create_set(ex, reg.app, reg.obj)?;
        let filter = ex.get_member(&set, "Отбор")?;
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let item = ex.get_member(&filter, &name)?;
            let v = ex.get_member(&item, "Значение")?;
            out.push((name, v));
        }
        Ok(out)
    }

    fn sep_of(&self, ex: &Execution, m: MemberId) -> Option<usize> {
        if m.0 >= FIELD_BASE {
            let s = (m.0 - FIELD_BASE) as usize;
            return s
                .checked_sub(self.fields.len())
                .filter(|k| *k < self.seps.len());
        }
        match template_member(ex, self.ty, m) {
            Some((false, ru)) => self.sep(ru),
            _ => None,
        }
    }

    fn std_of(&self, ex: &Execution, m: MemberId) -> Option<usize> {
        let own = self.fields.len() + self.seps.len();
        if m.0 >= FIELD_BASE {
            let k = ((m.0 - FIELD_BASE) as usize).checked_sub(own)?;
            return (k < MANAGER_STD.len()).then_some(k);
        }
        match template_member(ex, self.ty, m) {
            Some((false, ru)) if self.slot(ru).is_none() => Self::std_named(ru),
            _ => None,
        }
    }

    fn std_named(name: &str) -> Option<usize> {
        let wanted = fold_name(name);
        let named = |(ru, en): &(&str, &str)| fold_name(ru) == wanted || fold_name(en) == wanted;
        MANAGER_STD.iter().position(named)
    }

    fn sep(&self, name: &str) -> Option<usize> {
        let wanted = fold_name(name);
        self.seps.iter().position(|(n, _)| fold_name(n) == wanted)
    }

    fn def(&self) -> &ObjDef {
        self.app.model().obj(self.obj)
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("РегистрСведенийМенеджерЗаписи", member)
    }

    fn settle(&self, ex: &mut Execution, only: Option<usize>) -> CallResult<()> {
        let due = |slot: usize| only.is_none_or(|s| s == slot);
        let wanted: Vec<(usize, ObjId, String)> = {
            let pending = self.pending.borrow();
            if pending.is_empty() {
                return Ok(());
            }
            pending.iter().filter(|p| due(p.0)).cloned().collect()
        };
        if wanted.is_empty() {
            return Ok(());
        }
        for (slot, obj, item) in wanted {
            let i = *self.fields.get(slot).ok_or_else(|| internal("a field"))?;
            let def = self.def();
            let f = def.fields.get(i).ok_or_else(|| internal("a field"))?;
            let own = crate::txn::CallTxn::of_call(ex).filter(|t| !t.poisoned());
            let area = crate::predefined::AreaKey::default();
            let l5 = crate::predefined::l5;
            let items = self.app.predefined();
            match items.in_data(&self.app, obj, &area, &item, own.as_deref(), l5)? {
                Some(r) => {
                    let v = crate::values::refs::ref_value(&self.app, r)?;
                    let empty = default_of(&self.app, f)?;
                    let v = crate::objects::fill::of_the_type(&self.app, ex, f, v, empty)?;
                    if let Some(s) = self.values.borrow_mut().get_mut(slot) {
                        *s = v;
                    }
                }
                None => unfilled(def, f, &format!("{item} is not in the data")),
            }
            self.pending.borrow_mut().retain(|p| p.0 != slot);
        }
        Ok(())
    }

    fn slot(&self, name: &str) -> Option<usize> {
        let def = self.def();
        let wanted = fold_name(name);
        self.fields.iter().position(|&i| {
            def.fields
                .get(i)
                .is_some_and(|f| fold_name(&f.name) == wanted)
        })
    }

    fn after_failed_read(&self, ex: &Execution, m: MemberId) -> CallResult<()> {
        if self.failed_in_poison.get() {
            let name = self
                .slot_of(ex, m)
                .and_then(|s| self.fields.get(s))
                .and_then(|&i| self.def().fields.get(i))
                .map_or_else(|| self.member_ru(ex, m), |f| f.name.clone());
            return Err(self
                .refuse(&format!(
                    "{name}: после ошибки Прочитать в отравленной транзакции"
                ))
                .into());
        }
        Ok(())
    }

    fn slot_of(&self, ex: &Execution, m: MemberId) -> Option<usize> {
        if m.0 >= FIELD_BASE {
            let s = (m.0 - FIELD_BASE) as usize;
            return (s < self.fields.len()).then_some(s);
        }
        match template_member(ex, self.ty, m) {
            Some((false, ru)) => self.slot(ru),
            _ => None,
        }
    }

    fn member_ru(&self, ex: &Execution, m: MemberId) -> String {
        template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string())
    }

    fn read(&self, ex: &mut Execution) -> CallResult<()> {
        let app = self.app.clone();
        let reg = Reg::new(&app, self.obj, "Прочитать");
        for s in self.key_slots() {
            self.settle(ex, Some(s))?;
        }
        let values = self.values.borrow().clone();
        let mut pairs = Vec::new();
        let mut names = Vec::with_capacity(self.fields.len());
        let mut undefined = false;
        let mut no_key = false;
        for (slot, &i) in self.fields.iter().enumerate() {
            let f = reg.def.fields.get(i).ok_or_else(|| internal("a field"))?;
            names.push(f.name.clone());
            if matches!(f.role, FieldRole::Resource | FieldRole::Attribute) && f.std.is_none() {
                continue;
            }
            let v = values.get(slot).cloned().unwrap_or(Value::Undefined);
            let v = crate::recordset::record_period(reg.def, f, v);
            if matches!(v, Value::Undefined) {
                undefined = true;
                no_key |= !matches!(default_of(&app, f)?, Value::Undefined);
            }
            pairs.push((i, v));
        }
        if poisoned(ex) {
            if undefined || self.read_once.get() {
                return Err(self.refuse("Прочитать: в отравленной транзакции").into());
            }
            self.failed_in_poison.set(true);
            return Err(crate::txn::TxnError::Poisoned.call_error(ex));
        }
        let row = if no_key {
            read_right(ex, &app, &reg, "Прочитать")?;
            None
        } else {
            let mut st = Stmt::new(QueryingMethod::InfoRecordRead);
            let mut cond = st.equalities(&reg, "Т.", &pairs)?;
            for (name, v) in &self.seps {
                let p = st.param(v.clone());
                cond.push(format!("Т.{name} = {p}"));
            }
            let text = format!(
                "ВЫБРАТЬ {} ИЗ {} КАК Т{}",
                select_list(&names),
                reg.table(),
                where_of(&cond)
            );
            let result = st.run(ex, &text)?;
            let table = unload(ex, &result)?;
            match count(ex, &table)? {
                0 => None,
                1 => Some(row_at(ex, &table, 0)?),
                _ => return Err(internal("a key gave several records").into()),
            }
        };
        let mut read = Vec::with_capacity(self.fields.len());
        for (slot, &i) in self.fields.iter().enumerate() {
            let f = reg.def.fields.get(i).ok_or_else(|| internal("a field"))?;
            let v = match &row {
                Some(row) => ex.get_member(row, &f.name)?,
                None => default_of(&app, f)?,
            };
            read.push((slot, v));
        }
        {
            let mut values = self.values.borrow_mut();
            for (slot, v) in read {
                if let Some(s) = values.get_mut(slot) {
                    *s = v;
                }
            }
        }
        self.pending.borrow_mut().clear();
        self.std.swap(&manager_std());
        self.selected.set(row.is_some());
        if row.is_some() {
            self.touched.borrow_mut().iter_mut().for_each(|t| *t = true);
        }
        *self.read_key.borrow_mut() = if row.is_some() {
            Some(self.key_values())
        } else {
            None
        };
        self.read_once.set(true);
        Ok(())
    }

    fn key_slots(&self) -> Vec<usize> {
        let def = self.def();
        self.fields
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                def.fields.get(**i).is_some_and(|f| {
                    f.std == Some(StdAttr::Period)
                        || (f.std.is_none() && f.role == FieldRole::Dimension)
                })
            })
            .map(|(s, _)| s)
            .collect()
    }

    fn key_values(&self) -> Vec<Value> {
        let values = self.values.borrow();
        self.key_slots()
            .into_iter()
            .map(|s| values.get(s).cloned().unwrap_or(Value::Undefined))
            .collect()
    }

    fn store(&self, ex: &mut Execution, write: bool, args: &[Arg]) -> CallResult<()> {
        if !write {
            for s in self.key_slots() {
                self.settle(ex, Some(s))?;
            }
            self.write_key(ex, "Удалить", &self.key_values(), false, true)?;
            let def = self.def();
            let mut empty = Vec::with_capacity(self.fields.len());
            for &i in &self.fields {
                let f = def.fields.get(i).ok_or_else(|| internal("a field"))?;
                empty.push(default_of(&self.app, f)?);
            }
            *self.values.borrow_mut() = empty;
            self.touched
                .borrow_mut()
                .iter_mut()
                .for_each(|t| *t = false);
            self.selected.set(false);
            self.pending.borrow_mut().clear();
            self.std.swap(&manager_std());
            *self.read_key.borrow_mut() = None;
            return Ok(());
        }
        self.settle(ex, None)?;
        let mut replace = match arg_value(ex, args, 0)? {
            Value::Undefined => true,
            Value::Bool(b) => b,
            _ => return Err(self.refuse("Записать: замещение не Булево").into()),
        };
        let key = self.key_values();
        let held = self.read_key.borrow().clone();
        let same = self.app.modules().compat() >= bsl_prim::CompatMode::Version(8, 3, 27)
            && held.as_ref().is_some_and(|read| {
                read.len() == key.len()
                    && read.iter().zip(&key).all(|(a, b)| bsl_vm::ops::equal(a, b))
            });
        replace |= same;
        match held.filter(|_| !same) {
            None => self.write_key(ex, "Записать", &key, true, replace)?,
            Some(old) => {
                let txn = crate::txn::CallTxn::of_call(ex)
                    .ok_or_else(|| internal("the write of a record manager outside a call"))?;
                txn.check().map_err(|e| e.host())?;
                txn.begin();
                let done = self
                    .write_key(ex, "Записать", &old, false, true)
                    .and_then(|()| self.write_key(ex, "Записать", &key, true, replace));
                match done {
                    Ok(()) => {
                        crate::fo_version::commit(ex, &self.app, &txn)?;
                    }
                    Err(e) => {
                        txn.note_failure(ex, &e);
                        let _ = txn.rollback(&*self.app);
                        return Err(e);
                    }
                }
            }
        }
        self.selected.set(true);
        *self.read_key.borrow_mut() = Some(key);
        Ok(())
    }

    fn write_key(
        &self,
        ex: &mut Execution,
        member: &str,
        key: &[Value],
        record: bool,
        replace: bool,
    ) -> CallResult<()> {
        let refuse =
            |what: &str| -> bsl_vm::CallError { self.refuse(&format!("{member}: {what}")).into() };
        let app = self.app.clone();
        let def = self.def();
        if let Some(why) = crate::extensions::write_refusal(&app, def, "RecordSet") {
            return Err(refuse(&why));
        }
        let set = crate::recordset::create_set(ex, &app, self.obj)?;
        if let Value::Object(o) = &set
            && let Some(rs) = o.as_any().downcast_ref::<crate::recordset::RecordSet>()
        {
            rs.core.by_manager.set(true);
        }
        let filter = ex.get_member(&set, "Отбор")?;
        let values = self.values.borrow().clone();
        for (s, v) in self.key_slots().into_iter().zip(key) {
            let i = *self.fields.get(s).ok_or_else(|| internal("a field"))?;
            let name = &def.fields.get(i).ok_or_else(|| internal("a field"))?.name;
            let item = ex.get_member(&filter, name)?;
            let mut a = [Arg::Val(v.clone())];
            ex.call_method(&item, "Установить", &mut a, false)?;
        }
        for (name, v) in &self.seps {
            let item = ex.get_member(&filter, name)?;
            let mut a = [Arg::Val(v.clone())];
            ex.call_method(&item, "Установить", &mut a, false)?;
        }
        if record {
            let rec = ex.call_method(&set, "Добавить", &mut [], true)?;
            for (name, v) in &self.seps {
                ex.set_member(&rec, name, v.clone())?;
            }
            let touched = self.touched.borrow().clone();
            for (s, &i) in self.fields.iter().enumerate() {
                let f = def.fields.get(i).ok_or_else(|| internal("a field"))?;
                if f.types.atoms.iter().any(|a| {
                    matches!(
                        a,
                        crate::model::TypeAtom::ValueStorage | crate::model::TypeAtom::Binary
                    )
                }) {
                    let touched = touched.get(s).copied().unwrap_or(false);
                    if touched && is_storage_field(f) {
                        ex.set_member(
                            &rec,
                            &f.name,
                            values.get(s).cloned().unwrap_or(Value::Undefined),
                        )?;
                        continue;
                    }
                    if touched {
                        return Err(refuse(&format!(
                            "{}: ХранилищеЗначения или ДвоичныеДанные",
                            f.name
                        )));
                    }
                    continue;
                }
                ex.set_member(
                    &rec,
                    &f.name,
                    values.get(s).cloned().unwrap_or(Value::Undefined),
                )?;
            }
        }
        crate::recordset::write_set(ex, &set, replace, true)
    }
}

impl crate::objects::fill::Filled for RecordManager {
    fn now(&self, _: &mut Execution, i: usize) -> CallResult<Option<Value>> {
        let slot = self.fields.iter().position(|f| *f == i);
        Ok(slot.and_then(|s| self.values.borrow().get(s).cloned()))
    }
    fn put(&self, _: &mut Execution, i: usize, v: Value) -> CallResult<()> {
        if let Some(s) = self.fields.iter().position(|f| *f == i)
            && let Some(slot) = self.values.borrow_mut().get_mut(s)
        {
            *slot = v;
        }
        Ok(())
    }
    fn unseen(&self, what: &str) -> HostError {
        self.refuse(what)
    }
}

impl HostObject for RecordManager {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let m = crate::recordset::indexed_member(self, ex, key)?;
        self.get(ex, m)
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let m = crate::recordset::indexed_member(self, ex, key)?;
        self.set(ex, m, v)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        let def = self.def();
        let own = self.fields.iter().filter_map(|&i| def.fields.get(i));
        let mut names: Vec<&str> = own.map(|f| f.name.as_str()).collect();
        names.extend(MANAGER_STD.iter().map(|(ru, _)| *ru));
        let bytes = names
            .iter()
            .fold(crate::read_budget::slots::<Str>(names.len()), |n, name| {
                n.saturating_add((name.len() as u64).saturating_mul(2).saturating_add(64))
            });
        crate::read_budget::reserve(ex, retained.saturating_add(bytes))?;
        Ok(Some(names.into_iter().map(Str::from).collect()))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.after_failed_read(ex, m)?;
        if let Some(k) = self.sep_of(ex, m) {
            return self
                .seps
                .get(k)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| internal("a separator").into());
        }
        if let Some(k) = self.std_of(ex, m) {
            return (self.std.borrow().get(k).cloned())
                .ok_or_else(|| internal("a standard field").into());
        }
        match self.slot_of(ex, m) {
            Some(s) => {
                self.settle(ex, Some(s))?;
                (self.values.borrow().get(s).cloned()).ok_or_else(|| internal("a field").into())
            }
            None => Err(self.refuse(&self.member_ru(ex, m)).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.after_failed_read(ex, m)?;
        if let Some((name, _)) = self.sep_of(ex, m).and_then(|k| self.seps.get(k)) {
            return Err(self.refuse(&format!("{name} (запись): разделитель")).into());
        }
        if let Some(k) = self.std_of(ex, m).filter(|k| *k != 1) {
            let v = if k == 0 {
                crate::recordset::as_boolean(&self.app, ex, v)?
            } else {
                v
            };
            if let Some(slot) = self.std.borrow_mut().get_mut(k) {
                *slot = v;
            }
            return Ok(());
        }
        let Some(s) = self.slot_of(ex, m) else {
            return Err(self
                .refuse(&format!("{} (запись)", self.member_ru(ex, m)))
                .into());
        };
        let i = *self.fields.get(s).ok_or_else(|| internal("a field"))?;
        let f = self
            .def()
            .fields
            .get(i)
            .ok_or_else(|| internal("a field"))?;
        let cast = if is_storage_field(f) && bsl_stdlib::value_storage_bytes(&v).is_some() {
            v
        } else {
            let cast = crate::values::typedesc::cast_to_field(&self.app, ex, f, v)?;
            crate::recordset::record_period(self.def(), f, cast)
        };
        crate::read_budget::reserve(ex, crate::read_budget::value_heap(&cast))?;
        self.pending.borrow_mut().retain(|p| p.0 != s);
        if let Some(slot) = self.values.borrow_mut().get_mut(s) {
            *slot = cast;
        }
        if let Some(t) = self.touched.borrow_mut().get_mut(s) {
            *t = true;
        }
        Ok(())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m == POINT_IN_TIME {
            return crate::recordset::record_moment(ex, self)?
                .ok_or_else(|| self.refuse("МоментВремени").into());
        }
        self.after_failed_read(ex, m)?;
        match template_member(ex, self.ty, m) {
            Some((true, "Прочитать")) if args.is_empty() => {
                self.read(ex)?;
                Ok(Value::Undefined)
            }
            Some((true, "Заполнить")) => self.fill(ex, args),
            Some((true, "Выбран")) if args.is_empty() => Ok(Value::Bool(self.selected.get())),
            Some((true, "Записать")) => {
                self.store(ex, true, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "Удалить")) => {
                self.store(ex, false, args)?;
                Ok(Value::Undefined)
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if is_point_in_time(name) && self.has_period() {
            return Some(POINT_IN_TIME);
        }
        let s = self
            .slot(name)
            .or_else(|| self.sep(name).map(|k| self.fields.len() + k))
            .or_else(|| Self::std_named(name).map(|k| self.fields.len() + self.seps.len() + k))?;
        FIELD_BASE.checked_add(u32::try_from(s).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == POINT_IN_TIME {
            return Some(POINT_IN_TIME_KIND);
        }
        let s = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        let own = self.fields.len() + self.seps.len();
        (s < own + MANAGER_STD.len()).then_some(MemberKind::Property {
            readable: true,
            writable: s != own + 1,
        })
    }
}

fn set_range() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::RANGE)
}

pub(crate) enum Recorder {
    Unset,
    Of(RefValue),
    Empty(ObjId),
}

pub(crate) struct AccumSet {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    filter: Rc<AccumFilter>,
    cols: Rc<Vec<(usize, String)>>,
    records: RefCell<Vec<Rc<accum::AccumRecord>>>,
    read: Cell<bool>,
    read_for: Cell<Option<RefValue>>,
    doc: Option<ObjId>,
    recorder: Cell<Option<RefValue>>,
    state: Rc<accum::SetState>,
    posting: Rc<Cell<bool>>,
    lock_for_change: Cell<bool>,
    module: RefCell<Option<bsl_vm::ModuleInstanceRef>>,
    writing: Cell<bool>,
    extra: RefCell<Option<Value>>,
    exchange: RefCell<Option<Rc<crate::exchange_params::ExchangeParams>>>,
    me: std::rc::Weak<AccumSet>,
}

impl AccumSet {
    pub(crate) fn create(
        ex: &mut Execution,
        app: &Arc<Application>,
        obj: ObjId,
        recorder: Recorder,
        posting: Rc<Cell<bool>>,
    ) -> CallResult<Value> {
        let reg = Reg::new(app, obj, "СоздатьНаборЗаписей");
        reg.check_shape_with(true, false)?;
        crate::read_budget::reserve(ex, 1024)?;
        let catalog = platform_catalog::catalog();
        let (Some(fty), Some(ity)) = (
            catalog.find_type("Отбор"),
            catalog.find_type("ЭлементОтбора"),
        ) else {
            return Err(internal("no type of the filter in the catalog").into());
        };
        let (value, doc, of) = match recorder {
            Recorder::Unset => (Value::Undefined, None, None),
            Recorder::Of(r) => (
                crate::values::refs::ref_value(app, r)?,
                Some(r.obj),
                Some(r),
            ),
            Recorder::Empty(doc) => (crate::values::refs::empty_ref(app, doc)?, Some(doc), None),
        };
        let item = Rc::new(AccumFilterItem {
            app: app.clone(),
            obj,
            ty: ity,
            name: reg
                .std(StdAttr::Recorder)
                .map(|(_, f)| f.name.clone())
                .ok_or_else(|| internal("a register without a recorder"))?,
            used: Cell::new(true),
            value: RefCell::new(value),
            title: RefCell::new(None),
        });
        let ty = type_of(app, obj, Category::RecordSet)?;
        let set = Rc::new_cyclic(|me| AccumSet {
            app: app.clone(),
            obj,
            ty,
            filter: Rc::new(AccumFilter { ty: fty, item }),
            cols: Rc::new(accum_columns(&reg)),
            records: RefCell::new(Vec::new()),
            read: Cell::new(false),
            read_for: Cell::new(None),
            doc,
            recorder: Cell::new(of),
            state: Rc::new(accum::SetState::default()),
            posting,
            lock_for_change: Cell::new(false),
            module: RefCell::new(None),
            writing: Cell::new(false),
            extra: RefCell::new(None),
            exchange: RefCell::new(None),
            me: me.clone(),
        });
        *set.module.borrow_mut() = set_events::instance(ex, app, obj, &set, ty)?;
        Ok(Value::Object(set))
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("РегистрНакопленияНаборЗаписей", member)
    }

    fn check_filling(&self, ex: &mut Execution) -> CallResult<bool> {
        let def = self.app.model().obj(self.obj);
        if self.app.modules().record_set_module(self.obj).is_some() {
            return Err(self
                .refuse("ПроверитьЗаполнение: модуль набора записей")
                .into());
        }
        if crate::events::has_subscription(
            &self.app,
            def,
            "RecordSet",
            crate::events::Event::FillCheck,
        ) {
            return Err(self
                .refuse("ПроверитьЗаполнение: подписка на проверку заполнения набора")
                .into());
        }
        let records = self.records.borrow().clone();
        let mut ok = true;
        for (n, record) in records.iter().enumerate() {
            for ((i, name), value) in self.cols.iter().zip(record.values()) {
                let field = def
                    .fields
                    .get(*i)
                    .ok_or_else(|| internal("a column without a field"))?;
                if !field.fill_check || crate::events::filled(ex, &value) {
                    continue;
                }
                ok = false;
                let shown =
                    crate::types::synonym(&field.synonym, &field.name, &self.app.model().lang_code);
                let line = (n + 1).to_string();
                let text = crate::errors::render(
                    crate::errors::keys::RECORD_VALUE_NOT_FILLED,
                    &[shown.as_str(), line.as_str()],
                    ex.lang(),
                );
                let key = crate::recordset::empty_accum_key(ex, &self.app, self.obj)?;
                crate::user_message::send(
                    ex,
                    text,
                    format!("[{n}].{name}"),
                    String::new(),
                    Some(key),
                );
            }
        }
        Ok(ok)
    }

    fn read(&self, ex: &mut Execution) -> CallResult<()> {
        let item = &self.filter.item;
        if !item.used.get() {
            return Err(self.refuse("Прочитать: отбор не используется").into());
        }
        if self.state.modified.get() || self.records.borrow().iter().any(|r| r.is_new()) {
            return Err(self.refuse("Прочитать: изменённый набор").into());
        }
        let recorder = item.value.borrow().clone();
        let poison = poisoned(ex);
        let refuse_poisoned = || self.refuse("Прочитать: в отравленной транзакции");
        if matches!(recorder, Value::Undefined) || as_ref(&recorder).is_some_and(|r| r.is_empty()) {
            if poison {
                return Err(refuse_poisoned().into());
            }
            *self.records.borrow_mut() = Vec::new();
            self.read.set(true);
            self.read_for.set(None);
            return Ok(());
        }
        if poison {
            if self.doc.is_some() || self.read.get() {
                return Err(refuse_poisoned().into());
            }
            return Err(crate::txn::TxnError::Poisoned.call_error(ex));
        }
        let read_for = as_ref(&recorder);
        let app = self.app.clone();
        let reg = Reg::new(&app, self.obj, "Прочитать");
        let cols = accum_columns(&reg);
        let names: Vec<String> = cols.iter().map(|(_, n)| n.clone()).collect();
        let (Some((rec, _)), Some((line, _))) =
            (reg.std(StdAttr::Recorder), reg.std(StdAttr::LineNumber))
        else {
            return Err(internal("a standard field of a register").into());
        };
        if crate::rights::data_read_conditions(ex, &app, reg.def.md)?.0
            == crate::rights::DataRead::Denied
        {
            return Err(crate::rights::access_violation().into());
        }
        let mut st = Stmt::new(QueryingMethod::AccumSetRead);
        let p = st.param(recorder);
        let text = format!(
            "ВЫБРАТЬ {} ИЗ {} КАК Т ГДЕ Т.{} = {p} УПОРЯДОЧИТЬ ПО Т.{}",
            select_list(&names),
            reg.table(),
            reg.name(rec)?,
            reg.name(line)?
        );
        let result = st.run(ex, &text)?;
        let table = unload(ex, &result)?;
        let n = count(ex, &table)?;
        let mut records = Vec::with_capacity(n);
        for i in 0..n {
            let row = row_at(ex, &table, i)?;
            let mut values = Vec::with_capacity(names.len());
            for name in &names {
                values.push(ex.get_member(&row, name)?);
            }
            records.push(accum::AccumRecord::new(ex, self, values, false)?);
        }
        *self.records.borrow_mut() = records;
        self.read.set(true);
        self.read_for.set(read_for);
        self.state.read();
        Ok(())
    }

    fn count(&self) -> CallResult<usize> {
        Ok(self.records.borrow().len())
    }

    fn after_rollback(&self, member: &str, args: usize) -> Option<CallResult<Value>> {
        let after = self.state.after_rollback.get();
        if after == accum::AfterRollback::No {
            return None;
        }
        if after == accum::AfterRollback::NewWritten && !self.state.modified.get() && args == 0 {
            match member {
                "Количество" => return Some(Ok(Value::from(0i64))),
                "Записывать" | "Модифицированность" => {
                    return Some(Ok(Value::Bool(false)));
                }
                _ => {}
            }
        }
        Some(Err(self
            .refuse(&format!(
                "{member}: набор после отката транзакции не наблюден"
            ))
            .into()))
    }

    fn extra(&self) -> CallResult<Value> {
        if let Some(v) = self.extra.borrow().clone() {
            return Ok(v);
        }
        let v = bsl_stdlib::new_structure(Vec::new());
        *self.extra.borrow_mut() = Some(v.clone());
        Ok(v)
    }

    fn exchange(&self) -> Result<Rc<crate::exchange_params::ExchangeParams>, HostError> {
        if let Some(e) = self.exchange.borrow().clone() {
            return Ok(e);
        }
        let e = crate::exchange_params::ExchangeParams::new()?;
        *self.exchange.borrow_mut() = Some(e.clone());
        Ok(e)
    }

    fn has_events(&self) -> bool {
        self.module.borrow().is_some()
            || crate::events::has_write_subscriptions(
                &self.app,
                self.app.model().obj(self.obj),
                "RecordSet",
            )
    }

    fn events(
        &self,
        ex: &mut Execution,
        event: crate::events::Event,
        replacing: &bsl_vm::Place,
    ) -> CallResult<()> {
        let source = self
            .me
            .upgrade()
            .ok_or_else(|| internal("the record set is gone"))?;
        let owner = crate::events::Owner {
            app: &self.app,
            def: self.app.model().obj(self.obj),
            module: self.module.borrow().clone(),
            source: Value::Object(source),
            category: "RecordSet",
        };
        set_events::run(ex, &owner, event, replacing, &self.writing)
    }

    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let table = arg_value(ex, args, 0)?;
        let is_table = platform_catalog::catalog()
            .find_type("ТаблицаЗначений")
            .is_some_and(|t| table.type_id() == TypeId::of_catalog(t));
        if !is_table {
            return Err(type_mismatch(1).into());
        }
        let def = self.app.model().obj(self.obj);
        let list = ex.get_member(&table, "Колонки")?;
        let mut matched: Vec<(String, bool)> = Vec::new();
        for i in 0..count(ex, &list)? {
            let column = row_at(ex, &list, i)?;
            let Value::String(name) = ex.get_member(&column, "Имя")? else {
                continue;
            };
            let name = name.to_string_lossy();
            let wanted = fold_name(&name);
            let taken = (self.cols.iter())
                .find(|(_, n)| fold_name(n) == wanted)
                .map(|(f, _)| def.fields.get(*f).and_then(|f| f.std))
                .filter(|std| !matches!(std, Some(StdAttr::LineNumber | StdAttr::Recorder)));
            if let Some(std) = taken {
                matched.push((name, std == Some(StdAttr::Active)));
            }
        }
        let n = count(ex, &table)?;
        self.records.borrow_mut().clear();
        self.state.changed();
        for i in 0..n {
            let row = row_at(ex, &table, i)?;
            let record = self.add(ex)?;
            for (name, active) in &matched {
                let v = ex.get_member(&row, name)?;
                let v = if *active { loaded_activity(&v) } else { v };
                ex.set_member(&record, name, v)?;
            }
        }
        Ok(())
    }

    fn unload_column(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let Value::String(name) = arg_value(ex, args, 0)? else {
            return Err(self.refuse("ВыгрузитьКолонку: колонка не строкой").into());
        };
        let wanted = fold_name(&name.to_string_lossy());
        let col = self
            .cols
            .iter()
            .position(|(_, n)| fold_name(n) == wanted)
            .ok_or_else(|| crate::select::value_mismatch(1))?;
        let number = self
            .cols
            .get(col)
            .and_then(|(f, _)| self.app.model().obj(self.obj).fields.get(*f))
            .is_some_and(|f| f.std == Some(StdAttr::LineNumber));
        let records = self.records.borrow().clone();
        let mut values = Vec::with_capacity(records.len());
        for (place, r) in records.iter().enumerate() {
            ex.charge(1)?;
            let v = r.values().get(col).cloned().unwrap_or(Value::Undefined);
            values.push(if number {
                crate::recordset::number_or_place(v, place)
            } else {
                v
            });
        }
        Ok(bsl_stdlib::new_array(values))
    }

    fn place(&self, ex: &mut Execution, args: &[Arg], end: bool) -> CallResult<usize> {
        let Value::Number(n) = arg_value(ex, args, 0)? else {
            return Err(type_mismatch(1).into());
        };
        let len = self.records.borrow().len() + usize::from(end);
        Ok(usize::try_from(n.trunc_to_i64_saturating())
            .ok()
            .filter(|i| *i < len)
            .ok_or_else(set_range)?)
    }

    fn insert(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let i = self.place(ex, args, true)?;
        let values = accum::AccumRecord::blank(ex, self)?;
        let record = accum::AccumRecord::new(ex, self, values, true)?;
        self.records.borrow_mut().insert(i, record.clone());
        self.state.changed();
        let r: Rc<dyn HostObject> = record;
        Ok(Value::Object(r))
    }

    fn load_column(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let source = arg_value(ex, args, 0)?;
        let items = bsl_stdlib::array_items(&source).ok_or_else(|| type_mismatch(1))?;
        let name = arg_value(ex, args, 1)?;
        let Value::String(wanted) = &name else {
            return Err(self.refuse("ЗагрузитьКолонку: колонка не строкой").into());
        };
        let wanted = fold_name(&wanted.to_string_lossy());
        if !self.cols.iter().any(|(_, n)| fold_name(n) == wanted) {
            return Err(self.refuse("ЗагрузитьКолонку: колонка, которой нет").into());
        }
        let records = self.records.borrow().clone();
        for (record, v) in records.into_iter().zip(items) {
            ex.charge(1)?;
            let record: Rc<dyn HostObject> = record;
            ex.index_set(&Value::Object(record), &name, v)?;
        }
        Ok(())
    }

    fn shift(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let key = arg_value(ex, args, 0)?;
        let from = match key
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<accum::AccumRecord>())
        {
            Some(record) => self
                .records
                .borrow()
                .iter()
                .position(|x| std::ptr::eq(&**x, record))
                .ok_or_else(|| self.refuse("Сдвинуть: запись не этого набора"))?,
            None => self.place(ex, args, false)?,
        };
        let offset = bsl_stdlib::bind::arg_i64(ex, args.get(1), 2)?;
        let len = self.records.borrow().len();
        let to = i64::try_from(from)
            .ok()
            .and_then(|at| at.checked_add(offset))
            .and_then(|at| usize::try_from(at).ok())
            .filter(|at| *at < len)
            .ok_or_else(|| HostError::key(bsl_stdlib::bind::msg::BAD_OFFSET))?;
        if from != to {
            let mut records = self.records.borrow_mut();
            let record = records.remove(from);
            records.insert(to, record);
            drop(records);
            self.state.changed();
        }
        Ok(())
    }

    fn total(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let values = self.unload_column(ex, args)?;
        let items = bsl_stdlib::array_items(&values).ok_or_else(|| internal("a column"))?;
        let mut sum = bsl_prim::Number::from_i64(0);
        for v in &items {
            let Value::Number(n) = v else {
                return Err(self.refuse("Итог: колонка не типа Число").into());
            };
            sum = sum.add(n);
        }
        Ok(Value::Number(sum))
    }

    fn set_active(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let on = arg_value(ex, args, 0)?;
        if !matches!(on, Value::Bool(_)) {
            return Err(self
                .refuse("УстановитьАктивность: значение не Булево")
                .into());
        }
        let key = Value::from("Активность");
        let records = self.records.borrow().clone();
        for record in records {
            ex.charge(1)?;
            let record: Rc<dyn HostObject> = record;
            ex.index_set(&Value::Object(record), &key, on.clone())?;
        }
        self.state.changed();
        Ok(())
    }

    fn add(&self, ex: &mut Execution) -> CallResult<Value> {
        let values = accum::AccumRecord::blank(ex, self)?;
        let record = accum::AccumRecord::new(ex, self, values, true)?;
        self.records.borrow_mut().push(record.clone());
        self.state.changed();
        let r: Rc<dyn HostObject> = record;
        Ok(Value::Object(r))
    }

    fn add_of_kind(&self, ex: &mut Execution, method: &str) -> CallResult<Value> {
        let def = self.app.model().obj(self.obj);
        let Some(col) = self.cols.iter().position(|(i, _)| {
            def.fields
                .get(*i)
                .is_some_and(|f| f.std == Some(StdAttr::RecordType))
        }) else {
            return Err(HostError::key(bsl_stdlib::bind::msg::METHOD_NOT_FOUND)
                .with_arg(method)
                .into());
        };
        let name = if method == "ДобавитьПриход" {
            "Приход"
        } else {
            "Расход"
        };
        let kind = bsl_stdlib::api::system_enum_value("ВидДвиженияНакопления", name)
            .ok_or_else(|| internal("ВидДвиженияНакопления"))?;
        let mut values = accum::AccumRecord::blank(ex, self)?;
        if let Some(slot) = values.get_mut(col) {
            *slot = kind;
        }
        let record = accum::AccumRecord::new(ex, self, values, true)?;
        self.records.borrow_mut().push(record.clone());
        self.state.changed();
        let r: Rc<dyn HostObject> = record;
        Ok(Value::Object(r))
    }

    fn remove(&self, key: &Value) -> CallResult<()> {
        let i = match key {
            Value::Number(n) => n
                .to_i64()
                .and_then(|i| usize::try_from(i).ok())
                .filter(|i| *i < self.records.borrow().len()),
            other => other
                .as_object()
                .and_then(|o| o.as_any().downcast_ref::<accum::AccumRecord>())
                .and_then(|r| {
                    let records = self.records.borrow();
                    records.iter().position(|x| std::ptr::eq(&**x, r))
                }),
        }
        .ok_or_else(|| crate::select::value_mismatch(1))?;
        self.records.borrow_mut().remove(i);
        self.state.changed();
        Ok(())
    }

    fn written_flag(&self, member: &str) -> Value {
        Value::Bool(if member == "Записывать" {
            self.state.selected.get()
        } else {
            self.state.modified.get()
        })
    }

    fn unload(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let own = self.records.borrow().clone();
        let records = match arg_value(ex, args, 0)? {
            Value::Undefined => own.into_iter().enumerate().collect(),
            v => {
                let items = bsl_stdlib::array_items(&v).ok_or_else(|| type_mismatch(1))?;
                let mut picked = Vec::with_capacity(items.len());
                for item in &items {
                    let place = item
                        .as_object()
                        .and_then(|o| o.as_any().downcast_ref::<accum::AccumRecord>())
                        .and_then(|x| own.iter().position(|r| std::ptr::eq(&**r, x)))
                        .ok_or_else(|| self.refuse("Выгрузить: строка не запись набора"))?;
                    if let Some(record) = own.get(place) {
                        picked.push((place, record.clone()));
                    }
                }
                picked
            }
        };
        let list = crate::recordset::listed_names(ex, args, 1)?;
        self.table(ex, records, list.as_deref(), true)
    }

    fn unload_columns(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let list = crate::recordset::listed_names(ex, args, 0)?;
        self.table(ex, Vec::new(), list.as_deref(), true)
    }

    pub(crate) fn lines_table(&self, ex: &mut Execution) -> CallResult<Value> {
        let records = self.records.borrow().iter().cloned().enumerate().collect();
        self.table(ex, records, None, false)
    }

    fn table(
        &self,
        ex: &mut Execution,
        records: Vec<(usize, Rc<accum::AccumRecord>)>,
        list: Option<&[String]>,
        point: bool,
    ) -> CallResult<Value> {
        let app = self.app.clone();
        let reg = Reg::new(&app, self.obj, "Выгрузить");
        let named = |name: &str| list.is_none_or(|l| l.iter().any(|x| x == name));
        let point = point && named("МоментВремени");
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let columns = ex.get_member(&table, "Колонки")?;
        let cols: Vec<(usize, usize, String)> = accum_columns(&reg)
            .into_iter()
            .enumerate()
            .filter(|(_, (_, name))| named(name))
            .map(|(at, (field, name))| (at, field, name))
            .collect();
        for (_, field, name) in &cols {
            let ty = field_type(&app, ex, self.obj, *field)?;
            let title = app
                .model()
                .obj(self.obj)
                .fields
                .get(*field)
                .map_or_else(|| name.clone(), crate::readtab::set_column_title);
            let mut a = [
                Arg::Val(Value::from(name.as_str())),
                Arg::Val(ty),
                Arg::Val(Value::from(title.as_str())),
                Arg::Val(Value::from(10i64)),
            ];
            ex.call_method(&columns, "Добавить", &mut a, true)?;
        }
        if point {
            let mut a = [Arg::Val(Value::from("МоментВремени"))];
            let moment = ex.construct_by_name("ОписаниеТипов", &mut a)?;
            let mut a = [
                Arg::Val(Value::from("МоментВремени")),
                Arg::Val(moment),
                Arg::Val(Value::from("Момент времени")),
                Arg::Val(Value::from(10i64)),
            ];
            ex.call_method(&columns, "Добавить", &mut a, true)?;
        }
        let number = reg.std(StdAttr::LineNumber).map(|(i, _)| i);
        for (place, record) in records {
            let values = record.values();
            let row = ex.call_method(&table, "Добавить", &mut [], true)?;
            for (at, field, name) in &cols {
                let mut value = values.get(*at).cloned().unwrap_or(Value::Undefined);
                if number == Some(*field) {
                    value = crate::recordset::number_or_place(value, place);
                }
                ex.set_member(&row, name, value)?;
            }
            if point {
                let empty =
                    bsl_stdlib::api::new_point_in_time(ex, BslDate::EMPTY, &Value::Undefined)?;
                ex.set_member(&row, "МоментВремени", empty)?;
            }
        }
        Ok(table)
    }
}

impl HostObject for AccumSet {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let member = template_member(ex, self.ty, m);
        if let Some(answer) = self.after_rollback(member.map_or("", |n| n.1), 0) {
            return answer;
        }
        match member {
            Some((false, "Отбор")) => {
                let f: Rc<dyn HostObject> = self.filter.clone();
                Ok(Value::Object(f))
            }
            Some((false, "Записывать")) => Ok(self.written_flag("Записывать")),
            Some((false, "ДополнительныеСвойства")) => self.extra(),
            Some((false, "ОбменДанными")) => {
                let e: Rc<dyn HostObject> = self.exchange()?;
                Ok(Value::Object(e))
            }
            Some((false, "ЭтотОбъект")) => {
                let me: Rc<dyn HostObject> = self
                    .me
                    .upgrade()
                    .ok_or_else(|| internal("the record set is gone"))?;
                Ok(Value::Object(me))
            }
            Some((false, "БлокироватьДляИзменения")) => {
                Ok(Value::Bool(self.lock_for_change.get()))
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        if let Some(Err(e)) = self.after_rollback(&format!("{name} (запись)"), 1) {
            return Err(e);
        }
        let flag = match name.as_str() {
            "Записывать" => Some(&self.state.selected),
            "БлокироватьДляИзменения" => Some(&self.lock_for_change),
            _ => None,
        };
        if let Some(flag) = flag {
            assign_flag(flag, &v);
            return Ok(());
        }
        Err(self.refuse(&format!("{name} (запись)")).into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        crate::set_exports::find(self.module.borrow().clone(), name)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        crate::set_exports::kind(self.module.borrow().clone(), m)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if let Some(answer) = crate::set_exports::call(ex, || self.module.borrow().clone(), m, args)
        {
            return answer;
        }
        let member = template_member(ex, self.ty, m);
        if let Some(answer) = self.after_rollback(member.map_or("", |n| n.1), args.len()) {
            return answer;
        }
        match member {
            Some((true, "Прочитать")) if args.is_empty() => {
                self.read(ex)?;
                Ok(Value::Undefined)
            }
            Some((true, "Выгрузить")) => self.unload(ex, args),
            Some((true, "ВыгрузитьКолонки")) => self.unload_columns(ex, args),
            Some((true, "Количество")) if args.is_empty() => Ok(Value::from(
                i64::try_from(self.count()?).unwrap_or(i64::MAX),
            )),
            Some((true, "Добавить")) if args.is_empty() => self.add(ex),
            Some((true, kind @ ("ДобавитьПриход" | "ДобавитьРасход"))) if args.is_empty() => {
                self.add_of_kind(ex, kind)
            }
            Some((true, "Очистить")) if args.is_empty() => {
                self.records.borrow_mut().clear();
                self.state.changed();
                Ok(Value::Undefined)
            }
            Some((true, "Удалить")) if args.len() == 1 => {
                let key = arg_value(ex, args, 0)?;
                self.remove(&key)?;
                Ok(Value::Undefined)
            }
            Some((true, "Записать")) => {
                accum::write_set(ex, self, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "Модифицированность")) if args.is_empty() => {
                Ok(self.written_flag("Модифицированность"))
            }
            Some((true, "Метаданные")) if args.is_empty() => {
                let cx = self
                    .app
                    .md_ctx()
                    .ok_or_else(|| internal("no Метаданные context"))?;
                Ok(crate::meta::value_of(
                    &cx,
                    ex,
                    crate::meta::MdKey::Path(crate::meta::MdPath::Object(self.obj)),
                ))
            }
            Some((true, "Загрузить")) if args.len() == 1 => {
                self.load(ex, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "ВыгрузитьКолонку")) if args.len() == 1 => {
                self.unload_column(ex, args)
            }
            Some((true, "ЗагрузитьКолонку")) if args.len() == 2 => {
                self.load_column(ex, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "Вставить")) if args.len() == 1 => self.insert(ex, args),
            Some((true, "Получить")) if args.len() == 1 => {
                let i = self.place(ex, args, false)?;
                let record = self
                    .records
                    .borrow()
                    .get(i)
                    .cloned()
                    .ok_or_else(set_range)?;
                let record: Rc<dyn HostObject> = record;
                Ok(Value::Object(record))
            }
            Some((true, "Индекс")) if args.len() == 1 => {
                let v = arg_value(ex, args, 0)?;
                let record = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<accum::AccumRecord>())
                    .ok_or_else(|| type_mismatch(1))?;
                let records = self.records.borrow();
                let at = records.iter().position(|x| std::ptr::eq(&**x, record));
                Ok(Value::from(
                    at.map_or(-1, |i| i64::try_from(i).unwrap_or(-1)),
                ))
            }
            Some((true, "Сдвинуть")) if args.len() == 2 => {
                self.shift(ex, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "Итог")) if args.len() == 1 => self.total(ex, args),
            Some((true, "УстановитьАктивность")) if args.len() == 1 => {
                self.set_active(ex, args)?;
                Ok(Value::Undefined)
            }
            Some((true, "ПроверитьЗаполнение")) if args.is_empty() => {
                self.check_filling(ex).map(Value::Bool)
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.records.borrow().len())
    }

    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        let record = self
            .records
            .borrow()
            .get(i)
            .cloned()
            .ok_or_else(|| internal("a record of the set out of its range"))?;
        let record: Rc<dyn HostObject> = record;
        Ok(Value::Object(record))
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        if let Some(Err(e)) = self.after_rollback("[]", 0) {
            return Err(e);
        }
        let Value::Number(n) = key else {
            return Err(self.refuse("[]: индекс не Число").into());
        };
        let i = n
            .to_i64()
            .ok_or_else(|| self.refuse("[]: дробный индекс"))?;
        let record = usize::try_from(i)
            .ok()
            .and_then(|i| self.records.borrow().get(i).cloned())
            .ok_or_else(crate::recordset::index_off_bound)?;
        let record: Rc<dyn HostObject> = record;
        Ok(Value::Object(record))
    }

    fn iter_keys(&self, _: &mut Execution) -> CallResult<Option<Vec<Value>>> {
        if let Some(Err(e)) = self.after_rollback("Для Каждого", 0) {
            return Err(e);
        }
        Ok(None)
    }

    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        visit.work(1)?;
        visit.mutable();
        for r in self.records.borrow().iter() {
            let r: Rc<dyn HostObject> = r.clone();
            visit.value(&Value::Object(r))?;
        }
        if let Some(extra) = &*self.extra.borrow() {
            visit.value(extra)?;
        }
        Ok(true)
    }
}

pub(crate) fn assign_flag(flag: &Cell<bool>, v: &Value) {
    let on = match v {
        Value::Bool(b) => *b,
        Value::Number(n) => !n.is_zero(),
        Value::String(s) => match bsl_prim::fold_name(s.to_string_lossy().trim()).as_str() {
            "истина" | "true" | "да" => true,
            "ложь" | "false" | "нет" => false,
            _ => return,
        },
        _ => return,
    };
    flag.set(on);
}

pub(crate) fn loaded_activity(v: &Value) -> Value {
    let active = Cell::new(true);
    assign_flag(&active, v);
    Value::Bool(active.get())
}

struct AccumFilter {
    ty: platform_catalog::TypeIdx,
    item: Rc<AccumFilterItem>,
}

impl AccumFilter {
    fn at(&self, n: &bsl_prim::Number) -> CallResult<Value> {
        if n.trunc_to_i64_saturating() != 0 {
            return Err(HostError::key(bsl_stdlib::bind::msg::RANGE).into());
        }
        let item: Rc<dyn HostObject> = self.item.clone();
        Ok(Value::Object(item))
    }

    fn named(&self, name: &str) -> Option<Value> {
        let item: Rc<dyn HostObject> = self.item.clone();
        (fold_name(name) == fold_name(&self.item.name)).then_some(Value::Object(item))
    }
}

impl HostObject for AccumFilter {
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        if self.item.used.get() {
            self.item.presentation(ex)
        } else {
            Ok(Some(Str::new()))
        }
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m.0 == FIELD_BASE {
            let item: Rc<dyn HostObject> = self.item.clone();
            return Ok(Value::Object(item));
        }
        let name = member_name(platform_catalog::catalog(), self.ty, m)
            .map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(no_field(&name).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented("Отбор", &format!("{} (запись)", m.0)).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_name(platform_catalog::catalog(), self.ty, m) {
            Some((true, "Количество", _)) => Ok(Value::from(1i64)),
            Some((true, "Получить", _)) => match arg_value(ex, args, 0)? {
                Value::Number(n) => self.at(&n),
                _ => Err(crate::meta::type_mismatch(1).into()),
            },
            Some((true, "Найти", _)) => Ok(match arg_value(ex, args, 0)? {
                Value::String(s) => self.named(&s.to_string_lossy()),
                _ => None,
            }
            .unwrap_or(Value::Undefined)),
            Some((true, "Сбросить", _)) => {
                self.item.used.set(false);
                Ok(Value::Undefined)
            }
            other => {
                let name = other.map_or_else(|| m.0.to_string(), |n| n.1.to_string());
                Err(HostError::not_implemented("Отбор", &name).into())
            }
        }
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(1)
    }

    fn iter_get(&self, _: &mut Execution, _: usize) -> CallResult<Value> {
        let item: Rc<dyn HostObject> = self.item.clone();
        Ok(Value::Object(item))
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        match key {
            Value::Number(n) => self.at(n),
            Value::String(s) => {
                let name = s.to_string_lossy();
                self.named(&name).ok_or_else(|| no_field(&name).into())
            }
            _ => Err(HostError::not_implemented("Отбор", "[ключ не число и не строка]").into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        (fold_name(name) == fold_name(&self.item.name)).then_some(MemberId(FIELD_BASE))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m.0 == FIELD_BASE).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
}

struct AccumFilterItem {
    app: Arc<Application>,
    obj: ObjId,
    ty: platform_catalog::TypeIdx,
    name: String,
    used: Cell<bool>,
    value: RefCell<Value>,
    title: RefCell<Option<Str>>,
}

impl AccumFilterItem {
    fn shown_name(&self) -> Str {
        if let Some(title) = &*self.title.borrow() {
            return title.clone();
        }
        let model = self.app.model();
        let fields = &model.obj(self.obj).fields;
        let recorder = fields.iter().find(|f| f.std == Some(StdAttr::Recorder));
        recorder.map_or_else(
            || Str::from(self.name.as_str()),
            |f| Str::from(crate::types::synonym(&f.synonym, &self.name, &model.lang_code).as_str()),
        )
    }

    fn title(&self) -> Str {
        (self.title.borrow().clone()).unwrap_or_else(|| Str::from(self.name.as_str()))
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("ЭлементОтбора", member)
    }

    fn of_accumulation(&self) -> bool {
        self.app.model().obj(self.obj).kind == ObjKind::AccumulationRegister
    }

    fn taken(&self, v: Value) -> CallResult<Value> {
        if recorder_of(&self.app, self.obj, &v).is_some() {
            return Ok(v);
        }
        let def = self.app.model().obj(self.obj);
        let recorder = def
            .fields
            .iter()
            .find(|f| f.std == Some(StdAttr::Recorder))
            .ok_or_else(|| internal("a register without a recorder"))?;
        Ok(default_of(&self.app, recorder)?)
    }

    fn set_value(&self, v: Value) -> CallResult<()> {
        if recorder_of(&self.app, self.obj, &v).is_none() {
            return Err(HostError::text("Неверный тип значения", "Invalid value type").into());
        }
        *self.value.borrow_mut() = v;
        Ok(())
    }
}

impl HostObject for AccumFilterItem {
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let value = self.value.borrow().clone();
        let shown = ex.present(&value)?;
        crate::recordset::filter_item_text(ex, &self.title(), &shown)
            .map(|t| Some(Str::from(t.as_str())))
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(platform_catalog::catalog(), self.ty, m) {
            Some((false, "Имя" | "ПутьКДанным", _)) => {
                Ok(Value::from(self.name.as_str()))
            }
            Some((false, "Представление", _)) => Ok(Value::String(self.shown_name())),
            Some((false, "Использование", _)) => Ok(Value::Bool(self.used.get())),
            Some((false, "Значение", _)) => Ok(self.value.borrow().clone()),
            Some((false, "ТипЗначения", _)) => {
                let app = self.app.clone();
                let i = app
                    .model()
                    .obj(self.obj)
                    .fields
                    .iter()
                    .position(|f| f.std == Some(StdAttr::Recorder))
                    .ok_or_else(|| internal("a register without a recorder"))?;
                field_type(&app, ex, self.obj, i)
            }
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match member_name(platform_catalog::catalog(), self.ty, m) {
            Some((false, "Использование", _)) => match v {
                Value::Bool(false)
                    if self.used.get()
                        && self.of_accumulation()
                        && as_ref(&self.value.borrow()).is_some() =>
                {
                    let text = "Значение данного реквизита изменять нельзя!";
                    Err(HostError::text(text, text).into())
                }
                Value::Bool(b) => {
                    self.used.set(b);
                    Ok(())
                }
                _ => Err(self.refuse("Использование: значение не Булево").into()),
            },
            Some((false, "Значение", _)) => self.set_value(v),
            Some((false, "Представление", _)) => match v {
                Value::String(s) => {
                    *self.title.borrow_mut() = (!s.is_empty()).then_some(s);
                    Ok(())
                }
                _ => Err(self.refuse("Представление: значение не Строка").into()),
            },
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_name(platform_catalog::catalog(), self.ty, m) {
            Some((true, "Установить", _)) => {
                let v = arg_value(ex, args, 0)?;
                let used = match arg_value(ex, args, 1)? {
                    Value::Undefined => true,
                    Value::Bool(b) => b,
                    _ => return Err(self.refuse("Установить: использование не Булево").into()),
                };
                *self.value.borrow_mut() = self.taken(v)?;
                self.used.set(used);
                Ok(Value::Undefined)
            }
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }
}

pub(crate) mod acc;
mod accum;
mod set_events;

pub(crate) use accum::{
    movements_after_rollback, movements_copy, movements_failed, movements_failed_new,
    movements_made, movements_modified, movements_unposted, movements_written, posting_begin,
    posting_end, posting_finish, remove_own_records, set_has_handlers, undoing_begin,
    undoing_finish, undoing_unselect, write_movements,
};

pub(crate) struct Movements {
    app: Arc<Application>,
    doc: ObjId,
    r: Cell<Option<RefValue>>,
    ty: platform_catalog::TypeIdx,
    registers: Vec<ObjId>,
    sets: RefCell<Vec<Option<Value>>>,
    posting: Rc<Cell<bool>>,
    written: RefCell<Vec<Value>>,
    after_rollback: Rc<Cell<bool>>,
}

impl Movements {
    pub(crate) fn create(
        ex: &mut Execution,
        app: &Arc<Application>,
        doc: ObjId,
        r: Option<RefValue>,
    ) -> CallResult<Value> {
        let ty = platform_catalog::catalog()
            .find_type("КоллекцияДвижений")
            .ok_or_else(|| internal("no type КоллекцияДвижений in the catalog"))?;
        let model = app.model();
        let registers: Vec<ObjId> = model
            .obj(doc)
            .behavior
            .register_records
            .iter()
            .filter_map(|md| model.objects.iter().find(|o| o.md == *md).map(|o| o.id))
            .collect();
        crate::read_budget::reserve(ex, 256u64.saturating_add(32 * registers.len() as u64))?;
        Ok(Value::Object(Rc::new(Movements {
            app: app.clone(),
            doc,
            r: Cell::new(r),
            ty,
            sets: RefCell::new(vec![None; registers.len()]),
            registers,
            posting: Rc::default(),
            written: RefCell::new(Vec::new()),
            after_rollback: Rc::default(),
        })))
    }

    fn set_of(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        if let Some(Some(v)) = self.sets.borrow().get(i) {
            return Ok(v.clone());
        }
        let obj = *self
            .registers
            .get(i)
            .ok_or_else(|| internal("a register"))?;
        let def = self.app.model().obj(obj);
        if def.kind == ObjKind::InformationRegister
            && def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate)
        {
            let recorder = match self.r.get() {
                Some(r) => crate::values::refs::ref_value(&self.app, r)?,
                None => crate::values::refs::empty_ref(&self.app, self.doc)?,
            };
            let posting = Some(self.posting.clone());
            let set = crate::recordset::movements_set(ex, &self.app, obj, recorder, posting)?;
            if let Some(slot) = self.sets.borrow_mut().get_mut(i) {
                *slot = Some(set.clone());
            }
            return Ok(set);
        }
        if def.kind == ObjKind::AccountingRegister {
            let recorder = match self.r.get() {
                Some(r) => crate::values::refs::ref_value(&self.app, r)?,
                None => crate::values::refs::empty_ref(&self.app, self.doc)?,
            };
            let set =
                acc::AccSet::create(ex, &self.app, obj, Some(recorder), self.posting.clone())?;
            if let Some(slot) = self.sets.borrow_mut().get_mut(i) {
                *slot = Some(set.clone());
            }
            return Ok(set);
        }
        if def.kind != ObjKind::AccumulationRegister {
            return Err(HostError::not_implemented("КоллекцияДвижений", &def.name).into());
        }
        let recorder = match self.r.get() {
            Some(r) => Recorder::Of(r),
            None => Recorder::Empty(self.doc),
        };
        let set = AccumSet::create(ex, &self.app, obj, recorder, self.posting.clone())?;
        if let Some(s) = set
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<AccumSet>())
            && self.after_rollback.get()
        {
            s.state.after_rollback.set(accum::AfterRollback::Refused);
        }
        if let Some(slot) = self.sets.borrow_mut().get_mut(i) {
            *slot = Some(set.clone());
        }
        Ok(set)
    }
}

impl HostObject for Movements {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.registers.len())
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.set_of(ex, i)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = match key {
            Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating())
                .ok()
                .filter(|i| *i < self.registers.len())
                .ok_or_else(|| HostError::key(bsl_stdlib::bind::msg::INDEX_OFFBOUND))?,
            Value::String(name) => {
                let name = name.to_string_lossy();
                let wanted = fold_name(&name);
                self.registers
                    .iter()
                    .position(|&o| fold_name(&self.app.model().obj(o).name) == wanted)
                    .ok_or_else(|| {
                        HostError::key(bsl_stdlib::bind::msg::PROP_NOT_FOUND).with_arg(&name)
                    })?
            }
            _ => return Err(type_mismatch(1).into()),
        };
        self.set_of(ex, i)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match m.0.checked_sub(FIELD_BASE) {
            Some(i) => self.set_of(ex, i as usize),
            None => {
                let name = member_name(platform_catalog::catalog(), self.ty, m)
                    .map_or_else(|| m.0.to_string(), |n| n.1.to_string());
                Err(HostError::not_implemented("КоллекцияДвижений", &name).into())
            }
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented("КоллекцияДвижений", &format!("{} (запись)", m.0)).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let name = member_name(platform_catalog::catalog(), self.ty, m)
            .map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        if name == "Записать" {
            if !args.is_empty() {
                return Err(
                    HostError::not_implemented("КоллекцияДвижений", "Записать: параметр").into(),
                );
            }
            accum::write_collection(ex, self)?;
            return Ok(Value::Undefined);
        }
        if name == "Найти" && args.len() == 1 {
            let Value::String(wanted) = arg_value(ex, args, 0)? else {
                return Err(type_mismatch(1).into());
            };
            let wanted = fold_name(&wanted.to_string_lossy());
            let i = self
                .registers
                .iter()
                .position(|&o| fold_name(&self.app.model().obj(o).name) == wanted);
            return match i {
                Some(i) => self.set_of(ex, i),
                None => Ok(Value::Undefined),
            };
        }
        if name == "Количество" && args.is_empty() {
            return Ok(Value::from(
                i64::try_from(self.registers.len()).unwrap_or(i64::MAX),
            ));
        }
        Err(HostError::not_implemented("КоллекцияДвижений", &name).into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let wanted = fold_name(name);
        let i = self
            .registers
            .iter()
            .position(|&o| fold_name(&self.app.model().obj(o).name) == wanted)?;
        FIELD_BASE.checked_add(u32::try_from(i).ok()?).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let i = usize::try_from(m.0.checked_sub(FIELD_BASE)?).ok()?;
        (i < self.registers.len()).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
}

pub(crate) fn criterion_manager(app: &Arc<Application>, name: &str) -> CallResult<Option<Value>> {
    let Some(ty) = app.types().and_then(|t| t.criterion_manager(name)) else {
        return Ok(None);
    };
    Ok(Some(Value::Object(Rc::new(CriterionManager {
        app: app.clone(),
        name: name.to_string(),
        ty,
    }))))
}

struct CriterionManager {
    app: Arc<Application>,
    name: String,
    ty: TypeId,
}

impl CriterionManager {
    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("КритерийОтбораМенеджер", member)
    }

    fn has_content(&self) -> bool {
        self.app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.kind == MdKind::FilterCriterion && o.name == self.name)
            .is_some_and(
                |o| matches!(o.prop("Content"), Some(md_model::Value::RefList(r)) if !r.is_empty()),
            )
    }

    fn admits(&self, v: &Value) -> bool {
        let Some(r) = as_ref(v) else { return false };
        let model = self.app.model();
        let Some(md_model::Value::Type(td)) = model
            .config
            .objects
            .iter()
            .find(|o| o.kind == MdKind::FilterCriterion && o.name == self.name)
            .and_then(|o| o.prop("Type"))
        else {
            return false;
        };
        let by_type_id = |id| {
            model.objects.iter().find_map(|o| {
                o.generated
                    .iter()
                    .any(|g| g.category == "Ref" && g.type_id == id)
                    .then_some(o.id)
            })
        };
        let types = crate::model::TypeSet::of(&model.config, td, &by_type_id);
        types
            .atoms
            .iter()
            .any(|a| matches!(a, crate::model::TypeAtom::Ref(o) if *o == r.obj))
    }

    fn find(&self, ex: &mut Execution, v: Value) -> CallResult<Value> {
        if self.app.model().script != md_model::ScriptVariant::Russian {
            return Err(self
                .refuse("Найти: английский вариант встроенного языка")
                .into());
        }
        let poison = poisoned(ex);
        let refuse_poisoned = || self.refuse("Найти: в отравленной транзакции");
        let out = ex.construct_by_name("Массив", &mut [])?;
        if matches!(v, Value::Number(_)) {
            if poison {
                return Err(refuse_poisoned().into());
            }
            return Ok(out);
        }
        if !self.admits(&v) {
            return Err(self
                .refuse("Найти: значение не ссылка типа критерия")
                .into());
        }
        if poison {
            if !self.has_content() {
                return Err(refuse_poisoned().into());
            }
            return Err(crate::txn::TxnError::Poisoned.call_error(ex));
        }
        let mut st = Stmt::new(QueryingMethod::CriterionFind);
        let p = st.param(v);
        let text = format!(
            "ВЫБРАТЬ Т.Ссылка КАК Ссылка ИЗ КритерийОтбора.{}({p}) КАК Т",
            self.name
        );
        let result = st.run(ex, &text)?;
        let table = unload(ex, &result)?;
        let n = count(ex, &table)?;
        for i in 0..n {
            let row = row_at(ex, &table, i)?;
            let r = ex.get_member(&row, "Ссылка")?;
            let mut a = [Arg::Val(r)];
            ex.call_method(&out, "Добавить", &mut a, false)?;
        }
        Ok(out)
    }
}

impl HostObject for CriterionManager {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from(
            format!("КритерийОтбораМенеджер.{}", self.name).as_str(),
        )))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&name).into())
    }

    fn set(&self, ex: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name =
            template_member(ex, self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(self.refuse(&format!("{name} (запись)")).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match template_member(ex, self.ty, m) {
            Some((true, "Найти")) if args.len() == 1 => {
                let v = arg_value(ex, args, 0)?;
                self.find(ex, v)
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<CriterionManager>()
                .is_some_and(|o| Arc::ptr_eq(&o.app, &self.app) && o.name == self.name),
        )
    }

    fn boost_hash(&self) -> Option<i32> {
        self.app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.kind == MdKind::FilterCriterion && o.name == self.name)?
            .generated_types
            .iter()
            .find(|g| g.category == "Manager")
            .map(|g| bsl_prim::boost_hash::uuid(g.type_id.as_bytes()))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum FormSetEdit {
    Remove(usize),
    Move(usize, i64),
    Swap(usize, usize),
}

pub fn form_set_edit(set: &Value, edit: FormSetEdit) -> Option<Result<(), String>> {
    let s = set.as_object()?.as_any().downcast_ref::<AccumSet>()?;
    Some(s.form_edit(edit))
}

impl AccumSet {
    fn form_edit(&self, edit: FormSetEdit) -> Result<(), String> {
        let mut records = self.records.borrow_mut();
        let n = records.len();
        let outside = || {
            format!(
                "the edit {edit:?} of a set of {} records of the form data",
                n
            )
        };
        match edit {
            FormSetEdit::Remove(i) => {
                if i >= n {
                    return Err(outside());
                }
                records.remove(i);
            }
            FormSetEdit::Move(i, delta) => {
                let to = i64::try_from(i).ok().and_then(|i| i.checked_add(delta));
                let Some(to) = to.and_then(|t| usize::try_from(t).ok()).filter(|t| *t < n) else {
                    return Err(outside());
                };
                if i >= n {
                    return Err(outside());
                }
                let r = records.remove(i);
                records.insert(to, r);
            }
            FormSetEdit::Swap(i, j) => {
                if i >= n || j >= n {
                    return Err(outside());
                }
                records.swap(i, j);
            }
        }
        drop(records);
        self.state.changed();
        Ok(())
    }
}
