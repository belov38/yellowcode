use crate::node::{AVAILABLE_UNREAD, AVAILABLE_VALUES, Node};
use crate::xml::{EDIT_READ, TYPES_UNREAD};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Use {
    Selection,
    Filter,
    Order,
    Group,
}

const FIELDS: &str = "ДоступныеПоляКомпоновкиДанных";
const PARAMS: &str = "ДоступныеПараметрыКомпоновкиДанных";

fn refuse_in(owner: &str, what: &str) -> CallError {
    HostError::not_implemented(owner, what).into()
}

fn refuse(what: &str) -> CallError {
    refuse_in(FIELDS, what)
}

fn fold(s: &str) -> String {
    bsl_prim::fold_name(s)
}

fn text(n: &Node, en: &str) -> String {
    match n.prop_value(en) {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn flag(n: &Node, en: &str) -> bool {
    matches!(n.prop_value(en), Some(Value::Bool(true)))
}

fn catalog_member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = platform_catalog::catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_en.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_en.as_str())
    }
}

const QUERY_SET: &str = "DataCompositionSchemaDataSetQuery";
const OBJECT_SET: &str = "DataCompositionSchemaDataSetObject";
const UNION_SET: &str = "DataCompositionSchemaDataSetUnion";

fn query_sets(schema: &Node) -> CallResult<Vec<Rc<Node>>> {
    let mut out = Vec::new();
    for set in schema
        .child("DataSets")
        .map(|s| s.items_rc())
        .unwrap_or_default()
    {
        if set.key() != QUERY_SET && set.key() != OBJECT_SET {
            return Err(refuse(&format!(
                "доступные поля набора данных {}",
                set.key()
            )));
        }
        out.push(set);
    }
    Ok(out)
}

fn is_query(set: &Node) -> bool {
    set.key() == QUERY_SET
}

fn shape(ex: &mut Execution, set: &Node) -> CallResult<query::DcsQueryShape> {
    if !is_query(set) {
        return Ok(query::DcsQueryShape {
            columns: Vec::new(),
            params: Vec::new(),
            off: Vec::new(),
        });
    }
    shape_of(ex, &text(set, "Name"), &text(set, "Query"))
}

pub struct ListColumn {
    pub name: String,
    pub off: bool,
    pub types: Vec<String>,
}

pub fn query_columns(ex: &mut Execution, text: &str) -> Option<Vec<ListColumn>> {
    let s = shape_of(ex, "", text).ok()?;
    let types = ex.runtime().types();
    let named = |v: &Value| match bsl_stdlib::type_description_of(v) {
        Some(td) => (td.types().iter())
            .map(|t| {
                types
                    .name(*t, platform_catalog::messages::Lang::En)
                    .to_string()
            })
            .collect(),
        None => Vec::new(),
    };
    let columns = s
        .columns
        .iter()
        .zip(&s.off)
        .map(|((name, ty), off)| ListColumn {
            name: name.clone(),
            off: *off,
            types: named(ty),
        });
    Some(columns.collect())
}

fn shape_of(ex: &mut Execution, name: &str, query: &str) -> CallResult<query::DcsQueryShape> {
    let q = ex.construct_by_name("Запрос", &mut []).map_err(|_| {
        refuse(&format!(
            "запрос набора данных {name} без запросов приложения"
        ))
    })?;
    match query::dcs_query_shape(ex, &q, query) {
        Some(r) => r.map_err(|_| refuse(&format!("запрос набора данных {name} не разобран"))),
        None => Err(refuse(&format!(
            "запрос набора данных {name} без запросов приложения"
        ))),
    }
}

fn types_by_name(ex: &mut Execution, name: &str) -> CallResult<Value> {
    Ok(ex.construct_by_name("ОписаниеТипов", &mut [Arg::Val(Value::from(name))])?)
}

fn empty_types(ex: &mut Execution) -> Value {
    let td = bsl_stdlib::TypeDescription::new(&[], None, None, None, None, ex.runtime());
    bsl_stdlib::new_type_description(td)
}

fn declared_type(n: &Node, owner: &str) -> CallResult<Option<Value>> {
    if n.prop_value(TYPES_UNREAD).is_some() {
        return Err(refuse_in(owner, "ТипЗначения: тип из макета не прочитан"));
    }
    Ok(n.prop_value("ValueType")
        .filter(|v| bsl_stdlib::type_description_of(v).is_some_and(|td| !td.types().is_empty())))
}

fn available_values(n: Option<&Node>, owner: &str) -> CallResult<Value> {
    let Some(n) = n else {
        return Ok(Value::Undefined);
    };
    if n.prop_value(AVAILABLE_UNREAD).is_some() {
        return Err(refuse_in(
            owner,
            "ДоступныеЗначения: из макета не прочитаны",
        ));
    }
    Ok(n.prop_value(AVAILABLE_VALUES)
        .and_then(|l| bsl_stdlib::value_list_items(&l))
        .map_or(Value::Undefined, bsl_stdlib::new_value_list))
}

fn quick_choice(ex: &mut Execution, types: &Value, owner: &str) -> CallResult<Value> {
    let ids: Vec<TypeId> = bsl_stdlib::type_description_of(types)
        .map(|td| td.types().to_vec())
        .unwrap_or_default();
    let md = ex.global_property("Метаданные")?;
    let mut flags = Vec::new();
    for t in ids {
        let o = ex.call_method(&md, "НайтиПоТипу", &mut [Arg::Val(Value::Type(t))], true)?;
        if matches!(o, Value::Undefined) {
            flags.push(false);
            continue;
        }
        flags.push(matches!(
            ex.get_member(&o, "БыстрыйВыбор"),
            Ok(Value::Bool(true))
        ));
    }
    match flags.first() {
        None => Ok(Value::Bool(false)),
        Some(first) if flags.iter().all(|f| f == first) => Ok(Value::Bool(*first)),
        Some(_) => Err(refuse_in(
            owner,
            "БыстрыйВыбор типов с разным быстрым выбором",
        )),
    }
}

fn new_part(key: &str) -> Value {
    Node::new_rc(key).map_or(Value::Undefined, Node::into_value)
}

#[derive(Clone)]
enum Origin {
    Set {
        fields: Vec<Rc<Node>>,
        columns: Vec<(usize, String)>,
        object: bool,
    },
    Calculated(Rc<Node>),
    Total,
    Typed(Value),
    Parameter(Rc<Node>),
    Folder,
    DateFolder,
}

pub(crate) struct AvailField {
    ty: TypeIdx,
    filter: bool,
    path: String,
    title: String,
    folder: bool,
    resource: bool,
    named_date_part: bool,
    parent: Value,
    origin: Origin,
    schema: Rc<Node>,
    types: RefCell<Option<Value>>,
}

impl AvailField {
    fn new(
        use_: Use,
        path: String,
        title: String,
        origin: Origin,
        schema: &Rc<Node>,
    ) -> Option<Self> {
        let filter = use_ == Use::Filter;
        let ty = platform_catalog::catalog().find_type(if filter {
            "DataCompositionFilterAvailableField"
        } else {
            "DataCompositionAvailableField"
        })?;
        Some(AvailField {
            ty,
            filter,
            path,
            title,
            folder: matches!(origin, Origin::Folder | Origin::DateFolder),
            resource: false,
            named_date_part: false,
            parent: Value::Undefined,
            origin,
            schema: schema.clone(),
            types: RefCell::new(None),
        })
    }

    fn value(self) -> Value {
        Value::Object(Rc::new(self))
    }

    fn declared(&self) -> Vec<Rc<Node>> {
        match &self.origin {
            Origin::Set { fields, .. } => fields.clone(),
            Origin::Calculated(n) | Origin::Parameter(n) => vec![n.clone()],
            _ => Vec::new(),
        }
    }

    fn value_type(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.types.borrow().clone() {
            return Ok(v);
        }
        let v = match &self.origin {
            Origin::Folder => return Err(refuse("ТипЗначения папки")),
            Origin::DateFolder => empty_types(ex),
            Origin::Total => return Err(refuse("ТипЗначения ресурса без поля схемы")),
            Origin::Typed(v) => v.clone(),
            Origin::Parameter(p) => parameter_type(ex, &self.schema, p, FIELDS)?,
            Origin::Calculated(n) => match declared_type(n, FIELDS)? {
                Some(t) => t,
                None => calculated_type(ex, &self.schema, n)?,
            },
            Origin::Set {
                fields,
                columns,
                object,
            } => {
                let mut declared = None;
                for f in fields {
                    if let Some(t) = declared_type(f, FIELDS)? {
                        declared = Some(t);
                        break;
                    }
                }
                match declared {
                    Some(t) => t,
                    None if *object && columns.is_empty() => empty_types(ex),
                    None => {
                        let sets = query_sets(&self.schema)?;
                        let mut found: Option<Value> = None;
                        for (i, column) in columns {
                            let Some(set) = sets.get(*i) else {
                                continue;
                            };
                            let shape = shape(ex, set)?;
                            let Some((_, t)) =
                                shape.columns.iter().find(|(n, _)| fold(n) == fold(column))
                            else {
                                continue;
                            };
                            match &found {
                                None => found = Some(t.clone()),
                                Some(prev) if bsl_vm::ops::equal(prev, t) => {}
                                Some(_) => {
                                    return Err(refuse(&format!(
                                        "ТипЗначения поля {} разных типов в наборах данных",
                                        self.path
                                    )));
                                }
                            }
                        }
                        match found {
                            Some(t) => t,
                            None => {
                                not_selected_type(ex, &self.schema, &sets, columns, &self.path)?
                            }
                        }
                    }
                }
            }
        };
        *self.types.borrow_mut() = Some(v.clone());
        Ok(v)
    }

    fn edit_param(&self, param_ru: &str) -> CallResult<Option<Value>> {
        let declared = self.declared();
        edit_param_of(
            &declared,
            param_ru,
            FIELDS,
            "параметры редактирования поля схемы",
        )
    }
}

fn edit_param_of(
    nodes: &[Rc<Node>],
    param_ru: &str,
    owner: &str,
    why: &str,
) -> CallResult<Option<Value>> {
    for n in nodes {
        let Some(edit) = n.child("EditParameters") else {
            if n.prop_value(EDIT_READ).is_some() {
                return Err(refuse_in(owner, why));
            }
            continue;
        };
        if let Some(item) = edit.param(param_ru)
            && matches!(item.prop_value("Use"), Some(Value::Bool(true)))
        {
            if item.prop_value(crate::node::VALUE_UNKNOWN).is_some() {
                return Err(refuse_in(owner, why));
            }
            return Ok(Some(item.prop_value("Value").unwrap_or(Value::Undefined)));
        }
    }
    Ok(None)
}

impl HostObject for AvailField {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        crate::field::find_type_alias(name)
    }
    fn member_kind(&self, m: MemberId) -> Option<bsl_vm::MemberKind> {
        crate::field::type_alias_kind(m)
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m == crate::field::TYPE_ALIAS {
            return self.value_type(ex);
        }
        let en = catalog_member(self.ty, m, false);
        match en {
            "Title" => Ok(Value::from(self.title.as_str())),
            "Folder" => Ok(Value::Bool(self.folder)),
            "Field" => Ok(crate::field::new_field(&self.path)),
            "Resource" => Ok(Value::Bool(self.resource)),
            "Parent" => Ok(self.parent.clone()),
            "Table" => Ok(Value::Bool(false)),
            "ValueType" => self.value_type(ex),
            "QuickChoice" if self.filter => {
                if let Some(Value::Bool(b)) = self.edit_param("БыстрыйВыбор")? {
                    return Ok(Value::Bool(b));
                }
                let t = self.value_type(ex)?;
                quick_choice(ex, &t, FIELDS)
            }
            "Mask" if self.filter => {
                Ok(self.edit_param("Маска")?.unwrap_or_else(|| Value::from("")))
            }
            "ChoiceForm" if self.filter => Ok(self
                .edit_param("ФормаВыбора")?
                .unwrap_or_else(|| Value::from(""))),
            "EditFormat" if self.filter => Ok(self
                .edit_param("ФорматРедактирования")?
                .unwrap_or_else(|| Value::from(""))),
            "TypeLink" if self.filter => {
                if self.edit_param("СвязьПоТипу")?.is_some() {
                    return Err(refuse("параметры редактирования поля схемы"));
                }
                Ok(new_part("DataCompositionTypeLink"))
            }
            "AvailableValues" if self.filter && self.named_date_part => {
                Err(refuse(&format!("ДоступныеЗначения поля {}", self.path)))
            }
            "AvailableValues" if self.filter => {
                let declared = self.declared();
                available_values(declared.first().map(|n| &**n), FIELDS)
            }
            "ChoiceFoldersAndItems" if self.filter => Ok(self
                .edit_param("ВыборГруппИЭлементов")?
                .filter(|v| !matches!(v, Value::Undefined))
                .unwrap_or_else(default_folders_and_items_use)),
            other => Err(refuse(other)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(catalog_member(self.ty, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match catalog_member(self.ty, m, true) {
            "GetChoiceParameters" if self.filter => {
                if self.edit_param("ПараметрыВыбора")?.is_some() {
                    return Err(refuse("параметры редактирования поля схемы"));
                }
                Ok(new_part("DataCompositionChoiceParameters"))
            }
            "GetChoiceParameterLinks" if self.filter => {
                if self.edit_param("СвязиПараметровВыбора")?.is_some() {
                    return Err(refuse("параметры редактирования поля схемы"));
                }
                Ok(new_part("DataCompositionChoiceParameterLinks"))
            }
            other => Err(refuse(other)),
        }
    }
}

fn not_selected_type(
    ex: &mut Execution,
    schema: &Rc<Node>,
    sets: &[Rc<Node>],
    columns: &[(usize, String)],
    path: &str,
) -> CallResult<Value> {
    if let Some(p) = schema_param(schema, path) {
        return parameter_type(ex, schema, &p, FIELDS);
    }
    let [(i, column)] = columns else {
        return Err(refuse(&format!(
            "ТипЗначения поля {path} не колонки запроса"
        )));
    };
    let set = sets
        .get(*i)
        .ok_or_else(|| refuse(&format!("ТипЗначения поля {path} не колонки запроса")))?;
    let query = source_field_query(&text(set, "Query"), column)
        .ok_or_else(|| refuse(&format!("ТипЗначения поля {path} не колонки запроса")))?;
    let shape = shape_of(ex, &text(set, "Name"), &query)?;
    shape
        .columns
        .into_iter()
        .next()
        .map(|(_, t)| t)
        .ok_or_else(|| refuse(&format!("ТипЗначения поля {path} не колонки запроса")))
}

fn source_field_query(query: &str, field: &str) -> Option<String> {
    use query_syntax::{ParseMode, ScriptVariant};
    let mut schema = query_builder::parse(query, ParseMode::Dcs).ok()?;
    let query_builder::Stmt::Select(q) = schema.batch.last_mut()? else {
        return None;
    };
    if q.into.is_some() {
        return None;
    }
    let [op] = q.operators.as_mut_slice() else {
        return None;
    };
    let [source] = op.sources.as_slice() else {
        return None;
    };
    if !source.joins.is_empty() {
        return None;
    }
    let query_builder::Table::Named { path, .. } = &source.table else {
        return None;
    };
    let alias = match &source.alias {
        Some(a) => a.name.text.to_string(),
        None => path.parts.last()?.text.to_string(),
    };
    let item = {
        let mut s =
            query_builder::parse(&format!("ВЫБРАТЬ {alias}.{field} КАК Поле"), ParseMode::Dcs)
                .ok()?;
        let query_builder::Stmt::Select(q) = s.batch.pop()? else {
            return None;
        };
        q.operators.into_iter().next()?.fields.into_iter().next()?
    };
    op.fields = vec![item];
    op.group = None;
    op.having.clear();
    op.dcs.clear();
    op.distinct = false;
    q.names = vec![Some("Поле".to_string())];
    q.order.clear();
    q.autoorder = false;
    q.totals = None;
    q.dcs.clear();
    let batch = query_builder::to_ast(&schema, query_builder::Conventions::OneC);
    Some(query_builder::pretty(&batch, ScriptVariant::Russian))
}

fn parameter_type(
    ex: &mut Execution,
    schema: &Rc<Node>,
    p: &Node,
    owner: &str,
) -> CallResult<Value> {
    if let Some(t) = declared_type(p, owner)? {
        return Ok(t);
    }
    let name = text(p, "Name");
    match query_parameter(ex, schema, &name)? {
        Some(t) => Ok(t),
        None => Ok(empty_types(ex)),
    }
}

pub(crate) fn off_by_options(
    ex: &mut Execution,
    schema: &Rc<Node>,
    path: &str,
) -> CallResult<bool> {
    let Some(first) = path.split('.').next().filter(|s| !s.trim().is_empty()) else {
        return Ok(false);
    };
    let key = fold(first);
    let calculated = schema
        .child("CalculatedFields")
        .map(|c| c.items_rc())
        .unwrap_or_default()
        .into_iter()
        .find(|c| fold(&text(c, "DataPath")) == key);
    if let Some(c) = calculated {
        let mut any = false;
        for name in expression_names(&text(&c, "Expression")) {
            match set_field_off(ex, schema, &name)? {
                Some(false) => return Ok(false),
                Some(true) => any = true,
                None => {}
            }
        }
        return Ok(any);
    }
    if set_field_off(ex, schema, first)?.unwrap_or(false) {
        return Ok(true);
    }
    match path.split_once('.') {
        Some((_, rest)) => attribute_off(ex, schema, first, rest),
        None => Ok(false),
    }
}

fn attribute_off(
    ex: &mut Execution,
    schema: &Rc<Node>,
    first: &str,
    rest: &str,
) -> CallResult<bool> {
    let name = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !rest.split('.').all(name) {
        return Ok(false);
    }
    let field = find_field(ex, schema, Use::Filter, first)?;
    if matches!(field, Value::Undefined) {
        return Ok(false);
    }
    let ty = ex.get_member(&field, "ТипЗначения")?;
    let tables: Vec<String> = bsl_stdlib::type_description_of(&ty)
        .map(|td| td.types().to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|t| {
            let info = ex.runtime().types().app_type(t)?;
            let (kind, name) = info.name_ru.split_once('.')?;
            Some(format!("{}.{name}", kind.strip_suffix("Ссылка")?))
        })
        .collect();
    let mut any = false;
    for table in tables {
        let query = format!("ВЫБРАТЬ Т.{rest} КАК А, Т.Ссылка КАК Б ИЗ {table} КАК Т");
        let Ok(shape) = shape_of(ex, first, &query) else {
            continue;
        };
        match shape.off.as_slice() {
            [true, false] => any = true,
            _ => return Ok(false),
        }
    }
    Ok(any)
}

fn expression_names(expr: &str) -> Vec<String> {
    let chars: Vec<char> = expr.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while let Some(&c) = chars.get(i) {
        if c == '"' {
            i += 1;
            while let Some(&d) = chars.get(i) {
                i += 1;
                if d == '"' {
                    if chars.get(i) == Some(&'"') {
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '&' {
            i += 1;
            while chars.get(i).is_some_and(|d| word(*d) || *d == '.') {
                i += 1;
            }
            continue;
        }
        let start = i;
        let name: String = if c == '[' {
            let end = chars
                .iter()
                .skip(start)
                .position(|d| *d == ']')
                .map_or(chars.len(), |k| start + k);
            i = (end + 1).min(chars.len());
            chars.iter().take(end).skip(start + 1).collect()
        } else if word(c) && !c.is_ascii_digit() {
            while chars.get(i).is_some_and(|d| word(*d)) {
                i += 1;
            }
            chars.iter().take(i).skip(start).collect()
        } else {
            i += 1;
            continue;
        };
        while chars.get(i) == Some(&'.') {
            i += 1;
            while chars.get(i).is_some_and(|d| word(*d)) {
                i += 1;
            }
        }
        let mut k = i;
        while chars.get(k).is_some_and(|d| d.is_whitespace()) {
            k += 1;
        }
        if chars.get(k) == Some(&'(') {
            continue;
        }
        let name = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        if !name.is_empty() {
            out.push(name);
        }
    }
    out
}

fn set_field_off(ex: &mut Execution, schema: &Rc<Node>, first: &str) -> CallResult<Option<bool>> {
    let key = fold(first);
    for special in [
        "ПараметрыДанных",
        "DataParameters",
        "СистемныеПоля",
        "SystemFields",
        "ПользовательскиеПоля",
        "UserFields",
    ] {
        if key == fold(special) {
            return Ok(None);
        }
    }
    let calculated = schema
        .child("CalculatedFields")
        .map(|c| c.items_rc())
        .unwrap_or_default()
        .into_iter()
        .any(|c| fold(&text(&c, "DataPath")) == key);
    if calculated {
        return Ok(None);
    }
    let sets = query_sets(schema)?;
    let mut columns = Vec::new();
    let mut declared = false;
    for (i, set) in sets.iter().enumerate() {
        for f in set
            .child("Fields")
            .map(|c| c.items_rc())
            .unwrap_or_default()
        {
            if fold(&text(&f, "DataPath")) != key {
                continue;
            }
            declared = true;
            if !is_query(set) {
                return Ok(Some(false));
            }
            let column = text(&f, "Field");
            if column.is_empty() {
                return Ok(Some(false));
            }
            columns.push((i, column));
        }
    }
    if !declared {
        for (i, set) in sets.iter().enumerate() {
            if !is_query(set) || !flag(set, "AutoFillAvailableFields") {
                continue;
            }
            let shape = shape(ex, set)?;
            if let Some((n, _)) = shape.columns.iter().find(|(n, _)| fold(n) == key) {
                columns.push((i, n.clone()));
                break;
            }
        }
    }
    if columns.is_empty() {
        return Ok(None);
    }
    Ok(Some(columns_off(ex, &sets, &columns)?))
}

fn columns_off(
    ex: &mut Execution,
    sets: &[Rc<Node>],
    columns: &[(usize, String)],
) -> CallResult<bool> {
    for (i, column) in columns {
        let Some(set) = sets.get(*i) else {
            return Ok(false);
        };
        let shape = shape(ex, set)?;
        let off = shape
            .columns
            .iter()
            .position(|(n, _)| fold(n) == fold(column))
            .and_then(|k| shape.off.get(k).copied())
            .unwrap_or(false);
        if !off {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) struct Empty<'a> {
    schema: &'a Node,
    asked: Option<Option<Vec<(String, Value)>>>,
}

impl<'a> Empty<'a> {
    pub(crate) fn new(schema: &'a Node, too_deep: bool) -> Self {
        Self {
            schema,
            asked: too_deep.then_some(None),
        }
    }

    pub(crate) fn of(&mut self, ex: &mut Execution, p: &Node) -> Option<Value> {
        let own = declared_type(p, FIELDS).ok()?;
        let name = text(p, "Name");
        if self.asked.is_none() {
            let mut found = Vec::new();
            let sets = self.schema.child("DataSets").map(|s| s.items_rc());
            let known = sets_parameters(ex, &sets.unwrap_or_default(), &mut found);
            self.asked = Some(known.map(|()| found));
        }
        let mut of_queries = self
            .asked
            .as_ref()?
            .as_ref()?
            .iter()
            .filter(|(n, _)| fold(n) == fold(&name))
            .map(|(_, t)| t);
        let ty = match of_queries.next() {
            Some(t) => {
                if !of_queries.all(|o| same_types(o, t)) {
                    return None;
                }
                Some(t.clone())
            }
            None => own.clone(),
        };
        let mut value = Value::Undefined;
        if let Some(t) = ty.filter(|t| types_count(t) == 1) {
            value = ex.call_method(&t, "ПривестиЗначение", &mut [], true).ok()?;
        }
        if !flag(p, "ValueListAllowed") {
            return Some(value);
        }
        if let Some(own) = own {
            value = ex
                .call_method(&own, "ПривестиЗначение", &mut [Arg::Val(value)], true)
                .ok()?;
        }
        Some(bsl_stdlib::new_value_list(vec![(
            value,
            String::new(),
            false,
        )]))
    }
}

fn types_count(t: &Value) -> usize {
    bsl_stdlib::type_description_of(t).map_or(0, |td| td.types().len())
}

fn same_types(a: &Value, b: &Value) -> bool {
    match (
        bsl_stdlib::type_description_of(a),
        bsl_stdlib::type_description_of(b),
    ) {
        (Some(a), Some(b)) => {
            a.types().len() == b.types().len() && a.types().iter().all(|t| b.types().contains(t))
        }
        _ => false,
    }
}

fn sets_parameters(
    ex: &mut Execution,
    sets: &[Rc<Node>],
    found: &mut Vec<(String, Value)>,
) -> Option<()> {
    for set in sets {
        if set.key() == UNION_SET {
            let items = set.child("Items").map(|s| s.items_rc()).unwrap_or_default();
            sets_parameters(ex, &items, found)?;
        } else if set.key() == QUERY_SET || set.key() == OBJECT_SET {
            found.extend(shape(ex, set).ok()?.params);
        } else {
            return None;
        }
    }
    Some(())
}

fn query_parameter(ex: &mut Execution, schema: &Node, name: &str) -> CallResult<Option<Value>> {
    for set in query_sets(schema)? {
        let shape = shape(ex, &set)?;
        if let Some((_, t)) = shape.params.iter().find(|(n, _)| fold(n) == fold(name)) {
            return Ok(Some(t.clone()));
        }
    }
    Ok(None)
}

fn schema_param(schema: &Node, name: &str) -> Option<Rc<Node>> {
    schema
        .child("Parameters")?
        .items_rc()
        .into_iter()
        .find(|p| fold(&text(p, "Name")) == fold(name))
}

pub(crate) fn hidden_param(schema: &Node, name: &str) -> bool {
    schema_param(schema, name).is_some_and(|p| flag(&p, "UseRestriction"))
}

fn restricted(n: &Node, restriction: &str, use_: Use) -> bool {
    let flag_name = match use_ {
        Use::Selection => "Field",
        Use::Filter => "Condition",
        Use::Order => "Order",
        Use::Group => "Group",
    };
    n.child(restriction).is_some_and(|r| flag(&r, flag_name))
}

pub(crate) fn find_field(
    ex: &mut Execution,
    schema: &Rc<Node>,
    use_: Use,
    path: &str,
) -> CallResult<Value> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.iter().any(|p| p.trim().is_empty() || p.contains('[')) {
        return Err(refuse(&format!("НайтиПоле: путь {path}")));
    }
    let Some(first) = parts.first() else {
        return Ok(Value::Undefined);
    };
    let rest = parts.get(1..).unwrap_or_default();
    match fold(first).as_str() {
        f if f == fold("ПараметрыДанных") || f == fold("DataParameters") => {
            return data_parameter_field(ex, schema, use_, rest);
        }
        f if f == fold("СистемныеПоля") || f == fold("SystemFields") => {
            return system_field(ex, schema, use_, rest);
        }
        f if f == fold("ПользовательскиеПоля") || f == fold("UserFields") => {
            return Err(refuse("НайтиПоле: пользовательские поля"));
        }
        _ => {}
    }
    let Some(mut field) = top_field(ex, schema, use_, first)? else {
        return Ok(Value::Undefined);
    };
    for name in rest {
        match child_field(ex, field, use_, name)? {
            Some(f) => field = f,
            None => return Ok(Value::Undefined),
        }
    }
    Ok(field.value())
}

fn top_field(
    ex: &mut Execution,
    schema: &Rc<Node>,
    use_: Use,
    name: &str,
) -> CallResult<Option<AvailField>> {
    let key = fold(name);
    let sets = query_sets(schema)?;
    let mut fields = Vec::new();
    let mut columns = Vec::new();
    let mut object = false;
    for (i, set) in sets.iter().enumerate() {
        for f in set
            .child("Fields")
            .map(|c| c.items_rc())
            .unwrap_or_default()
        {
            let path = text(&f, "DataPath");
            if path.contains('.') && fold(&path).starts_with(&format!("{key}.")) {
                return Err(refuse(&format!("поле набора данных с путем {path}")));
            }
            if fold(&path) != key {
                continue;
            }
            match f.key() {
                "DataCompositionSchemaDataSetField" => {
                    let column = text(&f, "Field");
                    if !is_query(set) {
                        object = true;
                    } else if !column.is_empty() {
                        columns.push((i, column));
                    }
                    fields.push(f);
                }
                other => return Err(refuse(&format!("поле набора данных {other}"))),
            }
        }
    }
    let calculated = schema
        .child("CalculatedFields")
        .map(|c| c.items_rc())
        .unwrap_or_default()
        .into_iter()
        .find(|c| fold(&text(c, "DataPath")) == key);
    let total = schema
        .child("TotalFields")
        .map(|c| c.items_rc())
        .unwrap_or_default()
        .into_iter()
        .any(|t| fold(&text(&t, "DataPath")) == key);
    if total && use_ == Use::Group {
        return Err(refuse(&format!(
            "ресурс {name} в доступных полях группировок"
        )));
    }
    let (path, title, origin) = if !fields.is_empty() {
        let path = text(fields.first().map_or(&**schema, |f| &**f), "DataPath");
        let own = fields
            .iter()
            .map(|f| text(f, "Title"))
            .find(|t| !t.is_empty());
        let title = match own {
            Some(t) => t,
            None => match schema_param(schema, &path).map(|p| text(&p, "Title")) {
                Some(t) if !t.is_empty() => t,
                _ => column_title(ex, &sets, &columns, &path)?,
            },
        };
        (
            path,
            title,
            Origin::Set {
                fields,
                columns,
                object,
            },
        )
    } else if let Some(c) = calculated {
        let path = text(&c, "DataPath");
        let title = match text(&c, "Title") {
            t if t.is_empty() => crate::quick::title_of_name(&path),
            t => t,
        };
        (path, title, Origin::Calculated(c))
    } else if total {
        (
            name.to_string(),
            crate::quick::title_of_name(name),
            Origin::Total,
        )
    } else {
        let mut found = None;
        for (i, set) in sets.iter().enumerate() {
            if !is_query(set) || !flag(set, "AutoFillAvailableFields") {
                continue;
            }
            let shape = shape(ex, set)?;
            if let Some((n, _)) = shape.columns.iter().find(|(n, _)| fold(n) == key) {
                found = Some((i, n.clone()));
                break;
            }
        }
        let Some((i, column)) = found else {
            return Ok(None);
        };
        let columns = vec![(i, column.clone())];
        let title = column_title(ex, &sets, &columns, &column)?;
        (
            column,
            title,
            Origin::Set {
                fields: Vec::new(),
                columns,
                object: false,
            },
        )
    };
    if let Origin::Set {
        columns,
        object: false,
        ..
    } = &origin
        && !columns.is_empty()
        && columns_off(ex, &sets, columns).unwrap_or(false)
    {
        return Ok(None);
    }
    if matches!(origin, Origin::Calculated(_)) && off_by_options(ex, schema, &path).unwrap_or(false)
    {
        return Ok(None);
    }
    let Some(mut f) = AvailField::new(use_, path, title, origin, schema) else {
        return Ok(None);
    };
    f.resource = total;
    let restricted_here = f
        .declared()
        .iter()
        .any(|n| restricted(n, "UseRestriction", use_));
    if restricted_here {
        if has_attributes(ex, &f)? {
            return Err(refuse(&format!(
                "поле {name} с ограничением использования и реквизитами"
            )));
        }
        return Ok(None);
    }
    Ok(Some(f))
}

fn column_title(
    ex: &mut Execution,
    sets: &[Rc<Node>],
    columns: &[(usize, String)],
    path: &str,
) -> CallResult<String> {
    if let Some((i, column)) = columns.first()
        && fold(column) == fold(path)
        && let Some(set) = sets.get(*i)
        && let Some(t) = crate::detail::synonym(ex, &text(set, "Query"), column)?
    {
        return Ok(t);
    }
    Ok(crate::quick::title_of_name(path))
}

fn has_attributes(ex: &mut Execution, f: &AvailField) -> CallResult<bool> {
    let t = f.value_type(ex)?;
    let md = ex.global_property("Метаданные")?;
    for t in bsl_stdlib::type_description_of(&t)
        .map(|td| td.types().to_vec())
        .unwrap_or_default()
    {
        let o = ex.call_method(&md, "НайтиПоТипу", &mut [Arg::Val(Value::Type(t))], true)?;
        if !matches!(o, Value::Undefined) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn child_field(
    ex: &mut Execution,
    parent: AvailField,
    use_: Use,
    name: &str,
) -> CallResult<Option<AvailField>> {
    if matches!(parent.origin, Origin::DateFolder) {
        return date_leaf(ex, parent, use_, name);
    }
    if parent.folder {
        return Err(refuse(&format!("поле {name} папки {}", parent.path)));
    }
    if parent
        .declared()
        .iter()
        .any(|n| restricted(n, "AttributeUseRestriction", use_))
    {
        return Ok(None);
    }
    let types = parent.value_type(ex)?;
    let ids: Vec<TypeId> = bsl_stdlib::type_description_of(&types)
        .map(|td| td.types().to_vec())
        .unwrap_or_default();
    let [t] = ids.as_slice() else {
        return composite_child(ex, parent, use_, name, &ids);
    };
    if *t == TypeId::DATE {
        return date_folder(parent, use_, name);
    }
    if *t == TypeId::NUMBER && parent.resource {
        return Err(refuse(&format!("проценты ресурса {}", parent.path)));
    }
    let md = ex.global_property("Метаданные")?;
    let o = ex.call_method(&md, "НайтиПоТипу", &mut [Arg::Val(Value::Type(*t))], true)?;
    if matches!(o, Value::Undefined) {
        return Ok(None);
    }
    let Ok(attrs) = ex.get_member(&o, "Реквизиты") else {
        return Ok(None);
    };
    let mut a = ex.call_method(&attrs, "Найти", &mut [Arg::Val(Value::from(name))], true)?;
    if matches!(a, Value::Undefined) {
        a = ex
            .get_member(&o, "СтандартныеРеквизиты")
            .and_then(|std| ex.get_member(&std, name))
            .map_err(|_| refuse(&format!("поле {}.{name}: не реквизит ссылки", parent.path)))?;
    }
    let own_name = ex.get_member(&a, "Имя")?;
    let own_name = ex.present(&own_name)?.to_string_lossy();
    let synonym = ex.get_member(&a, "Синоним")?;
    let synonym = ex.present(&synonym)?.to_string_lossy();
    let synonym = if synonym.is_empty() {
        own_name.clone()
    } else {
        synonym
    };
    let ty = ex.get_member(&a, "Тип")?;
    let path = format!("{}.{own_name}", parent.path);
    let title = format!("{}.{synonym}", parent.title);
    let schema = parent.schema.clone();
    let Some(mut f) = AvailField::new(use_, path, title, Origin::Typed(ty), &schema) else {
        return Ok(None);
    };
    f.parent = parent.value();
    Ok(Some(f))
}

fn calculated_type(ex: &mut Execution, schema: &Rc<Node>, n: &Node) -> CallResult<Value> {
    let expr = text(n, "Expression");
    let expr = expr.trim();
    let is_path = !expr.is_empty()
        && expr.split('.').all(|p| {
            let mut c = p.chars();
            c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
                && c.all(|ch| ch.is_alphanumeric() || ch == '_')
        });
    if !is_path {
        return Err(refuse(&format!(
            "ТипЗначения вычисляемого поля без типа в схеме по выражению {expr}"
        )));
    }
    let first = expr.split('.').next().unwrap_or(expr);
    let in_sets = query_sets(schema)?.iter().any(|set| {
        set.child("Fields")
            .map(|c| c.items_rc())
            .unwrap_or_default()
            .iter()
            .any(|f| fold(&text(f, "DataPath")) == fold(first))
    });
    let calculated = schema
        .child("CalculatedFields")
        .map(|c| c.items_rc())
        .unwrap_or_default()
        .iter()
        .any(|c| fold(&text(c, "DataPath")) == fold(first));
    if calculated && !in_sets {
        return Ok(empty_types(ex));
    }
    match find_field(ex, schema, Use::Selection, expr)? {
        Value::Object(o) => match o.as_any().downcast_ref::<AvailField>() {
            Some(f) if !matches!(f.origin, Origin::Calculated(_)) => f.value_type(ex),
            _ => Ok(empty_types(ex)),
        },
        _ => Err(refuse(&format!(
            "ТипЗначения вычисляемого поля без типа в схеме по недоступному полю {expr}"
        ))),
    }
}

fn attribute_of(
    ex: &mut Execution,
    t: TypeId,
    name: &str,
) -> CallResult<Option<(String, String, Value)>> {
    let md = ex.global_property("Метаданные")?;
    let o = ex.call_method(&md, "НайтиПоТипу", &mut [Arg::Val(Value::Type(t))], true)?;
    if matches!(o, Value::Undefined) {
        return Ok(None);
    }
    let Ok(attrs) = ex.get_member(&o, "Реквизиты") else {
        return Ok(None);
    };
    let mut a = ex.call_method(&attrs, "Найти", &mut [Arg::Val(Value::from(name))], true)?;
    if matches!(a, Value::Undefined) {
        match ex
            .get_member(&o, "СтандартныеРеквизиты")
            .and_then(|std| ex.get_member(&std, name))
        {
            Ok(v) => a = v,
            Err(_) => return Ok(None),
        }
    }
    let own_name = ex.get_member(&a, "Имя")?;
    let own_name = ex.present(&own_name)?.to_string_lossy();
    let synonym = ex.get_member(&a, "Синоним")?;
    let synonym = ex.present(&synonym)?.to_string_lossy();
    let synonym = if synonym.is_empty() {
        own_name.clone()
    } else {
        synonym
    };
    Ok(Some((own_name, synonym, ex.get_member(&a, "Тип")?)))
}

fn composite_child(
    ex: &mut Execution,
    parent: AvailField,
    use_: Use,
    name: &str,
    ids: &[TypeId],
) -> CallResult<Option<AvailField>> {
    if ids.contains(&TypeId::DATE)
        && DATE_FOLDERS
            .iter()
            .any(|(en, ru, _)| fold(name) == fold(en) || fold(name) == fold(ru))
    {
        return date_folder(parent, use_, name);
    }
    let mut found: Vec<(String, String, Value)> = Vec::new();
    for t in ids {
        if let Some(a) = attribute_of(ex, *t, name)? {
            found.push(a);
        }
    }
    let Some((own_name, _, _)) = found.first().cloned() else {
        return Ok(None);
    };
    let mut synonym: Option<(Vec<u8>, String)> = None;
    for (_, syn, _) in &found {
        let text = bsl_prim::Str::from(syn.as_str());
        let key = ex
            .env()
            .collation()
            .try_sort_key(bsl_prim::Strength::Tertiary, text.units())
            .map_err(|e| ex.collation_error(e))?;
        if synonym.as_ref().is_none_or(|(k, _)| key < *k) {
            synonym = Some((key, syn.clone()));
        }
    }
    let synonym = synonym.map(|(_, s)| s).unwrap_or_default();
    let mut types: Vec<TypeId> = Vec::new();
    let mut number = None;
    let mut string = None;
    let mut date = None;
    let mut binary = None;
    for (_, _, ty) in &found {
        let Some(td) = bsl_stdlib::type_description_of(ty) else {
            continue;
        };
        types.extend(td.types().iter().copied().filter(|t| *t != TypeId::NULL));
        let merge = |has: bool, slot: &mut Option<String>, q: String| -> CallResult<()> {
            if !has {
                return Ok(());
            }
            match slot {
                Some(old) if *old != q => Err(refuse(&format!(
                    "квалификаторы поля {}.{name} разных типов",
                    parent.path
                ))),
                _ => {
                    *slot = Some(q);
                    Ok(())
                }
            }
        };
        let has = |id: TypeId| td.types().contains(&id);
        merge(
            has(TypeId::NUMBER),
            &mut number,
            format!("{:?}", td.number()),
        )?;
        merge(
            has(TypeId::STRING),
            &mut string,
            format!("{:?}", td.string()),
        )?;
        merge(has(TypeId::DATE), &mut date, format!("{:?}", td.date()))?;
        merge(true, &mut binary, format!("{:?}", td.binary()))?;
    }
    let first = |id: TypeId| {
        found.iter().find_map(|(_, _, ty)| {
            bsl_stdlib::type_description_of(ty).filter(|td| td.types().contains(&id))
        })
    };
    let td = bsl_stdlib::TypeDescription::new(
        &types,
        first(TypeId::NUMBER).map(|td| td.number()),
        first(TypeId::STRING).map(|td| td.string()),
        first(TypeId::DATE).map(|td| td.date()),
        found
            .iter()
            .find_map(|(_, _, ty)| bsl_stdlib::type_description_of(ty))
            .map(|td| td.binary()),
        ex.runtime(),
    );
    let path = format!("{}.{own_name}", parent.path);
    let title = format!("{}.{synonym}", parent.title);
    let schema = parent.schema.clone();
    let origin = Origin::Typed(bsl_stdlib::new_type_description(td));
    let Some(mut f) = AvailField::new(use_, path, title, origin, &schema) else {
        return Ok(None);
    };
    f.parent = parent.value();
    Ok(Some(f))
}

const DATE_FOLDERS: [(&str, &str, &str); 3] = [
    ("BeginDates", "ДатыНачала", "Даты начала"),
    ("EndDates", "ДатыКонца", "Даты конца"),
    ("DateParts", "ЧастиДат", "Части дат"),
];

#[derive(Clone, Copy)]
enum DateLeaf {
    Date,
    DateTime,
    Number,
}

const DATE_LEAVES: [(&str, &str, &str, DateLeaf); 29] = [
    ("BegOfDay", "НачалоДня", "Начало дня", DateLeaf::Date),
    ("BegOfWeek", "НачалоНедели", "Начало недели", DateLeaf::Date),
    (
        "BegOfTenDays",
        "НачалоДекады",
        "Начало декады",
        DateLeaf::Date,
    ),
    (
        "BegOfMonth",
        "НачалоМесяца",
        "Начало месяца",
        DateLeaf::Date,
    ),
    (
        "BegOfQuarter",
        "НачалоКвартала",
        "Начало квартала",
        DateLeaf::Date,
    ),
    (
        "BegOfHalfYear",
        "НачалоПолугодия",
        "Начало полугодия",
        DateLeaf::Date,
    ),
    ("BegOfYear", "НачалоГода", "Начало года", DateLeaf::Date),
    (
        "BegOfMinute",
        "НачалоМинуты",
        "Начало минуты",
        DateLeaf::DateTime,
    ),
    ("BegOfHour", "НачалоЧаса", "Начало часа", DateLeaf::DateTime),
    ("EndOfDay", "КонецДня", "Конец дня", DateLeaf::Date),
    ("EndOfWeek", "КонецНедели", "Конец недели", DateLeaf::Date),
    (
        "EndOfTenDays",
        "КонецДекады",
        "Конец декады",
        DateLeaf::Date,
    ),
    ("EndOfMonth", "КонецМесяца", "Конец месяца", DateLeaf::Date),
    (
        "EndOfQuarter",
        "КонецКвартала",
        "Конец квартала",
        DateLeaf::Date,
    ),
    (
        "EndOfHalfYear",
        "КонецПолугодия",
        "Конец полугодия",
        DateLeaf::Date,
    ),
    ("EndOfYear", "КонецГода", "Конец года", DateLeaf::Date),
    (
        "EndOfMinute",
        "КонецМинуты",
        "Конец минуты",
        DateLeaf::DateTime,
    ),
    ("EndOfHour", "КонецЧаса", "Конец часа", DateLeaf::DateTime),
    ("Day", "День", "День", DateLeaf::Number),
    ("WeekDay", "ДеньНедели", "День недели", DateLeaf::Number),
    (
        "WeekDayName",
        "НазваниеДняНедели",
        "Название дня недели",
        DateLeaf::Number,
    ),
    ("DayOfYear", "ДеньГода", "День года", DateLeaf::Number),
    ("WeekOfYear", "НеделяГода", "Неделя года", DateLeaf::Number),
    ("Month", "Месяц", "Месяц", DateLeaf::Number),
    (
        "MonthName",
        "НазваниеМесяца",
        "Название месяца",
        DateLeaf::Number,
    ),
    ("Quarter", "Квартал", "Квартал", DateLeaf::Number),
    ("Year", "Год", "Год", DateLeaf::Number),
    ("Minute", "Минута", "Минута", DateLeaf::Number),
    ("Hour", "Час", "Час", DateLeaf::Number),
];

fn date_folder(parent: AvailField, use_: Use, name: &str) -> CallResult<Option<AvailField>> {
    let Some((_, ru, title)) = DATE_FOLDERS
        .iter()
        .find(|(en, ru, _)| fold(name) == fold(en) || fold(name) == fold(ru))
    else {
        return Ok(None);
    };
    let path = format!("{}.{ru}", parent.path);
    let title = format!("{}.{title}", parent.title);
    let schema = parent.schema.clone();
    let resource = parent.resource;
    let Some(mut f) = AvailField::new(use_, path, title, Origin::DateFolder, &schema) else {
        return Ok(None);
    };
    f.resource = resource;
    f.parent = parent.value();
    Ok(Some(f))
}

fn date_leaf(
    ex: &mut Execution,
    folder: AvailField,
    use_: Use,
    name: &str,
) -> CallResult<Option<AvailField>> {
    let Some((en, ru, title, kind)) = DATE_LEAVES
        .iter()
        .find(|(en, ru, _, _)| fold(name) == fold(en) || fold(name) == fold(ru))
    else {
        return Ok(None);
    };
    let ty = match kind {
        DateLeaf::Date | DateLeaf::DateTime => bsl_stdlib::TypeDescription::new(
            &[TypeId::DATE],
            None,
            None,
            Some(bsl_stdlib::DateQualifiers {
                parts: if matches!(kind, DateLeaf::Date) {
                    bsl_stdlib::DateParts::Date
                } else {
                    bsl_stdlib::DateParts::DateTime
                },
            }),
            None,
            ex.runtime(),
        ),
        DateLeaf::Number => bsl_stdlib::TypeDescription::new(
            &[TypeId::NUMBER],
            Some(bsl_stdlib::NumberQualifiers {
                digits: 4,
                fraction: 0,
                sign: bsl_stdlib::AllowedSign::Nonnegative,
            }),
            None,
            None,
            None,
            ex.runtime(),
        ),
    };
    let path = format!("{}.{ru}", folder.path);
    let title = format!("{}.{title}", folder.title);
    let schema = folder.schema.clone();
    let resource = folder.resource;
    let origin = Origin::Typed(bsl_stdlib::new_type_description(ty));
    let Some(mut f) = AvailField::new(use_, path, title, origin, &schema) else {
        return Ok(None);
    };
    f.resource = resource;
    f.named_date_part = matches!(*en, "WeekDayName" | "MonthName");
    f.parent = folder.value();
    Ok(Some(f))
}

const PARAMS_TITLE: &str = "Параметры";

fn data_parameter_field(
    ex: &mut Execution,
    schema: &Rc<Node>,
    use_: Use,
    rest: &[&str],
) -> CallResult<Value> {
    if matches!(use_, Use::Group | Use::Order) {
        return Err(refuse(
            "НайтиПоле: параметры данных в группировках и порядке",
        ));
    }
    let included: Vec<Rc<Node>> = schema
        .child("Parameters")
        .map(|c| c.items_rc())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| flag(p, "IncludeInAvailableFields"))
        .collect();
    let folder = || {
        AvailField::new(
            use_,
            "ПараметрыДанных".to_string(),
            PARAMS_TITLE.to_string(),
            Origin::Folder,
            schema,
        )
    };
    match rest {
        [] => {
            if included.is_empty() {
                return Err(refuse(
                    "НайтиПоле: папка параметров данных без параметров схемы",
                ));
            }
            Ok(folder().map_or(Value::Undefined, AvailField::value))
        }
        [name] => {
            let found = schema_param(schema, name);
            let (p_name, title, origin) = match found {
                Some(p) if flag(&p, "IncludeInAvailableFields") => {
                    let p_name = text(&p, "Name");
                    let title = match text(&p, "Title") {
                        t if t.is_empty() => crate::quick::title_of_name(&p_name),
                        t => t,
                    };
                    (p_name, title, Origin::Parameter(p))
                }
                Some(_) => return Ok(Value::Undefined),
                None => match query_parameter(ex, schema, name)? {
                    Some(t) => (
                        name.to_string(),
                        crate::quick::title_of_name(name),
                        Origin::Typed(t),
                    ),
                    None => return Ok(Value::Undefined),
                },
            };
            let Some(mut f) = AvailField::new(
                use_,
                format!("ПараметрыДанных.{p_name}"),
                format!("{PARAMS_TITLE}.{title}"),
                origin,
                schema,
            ) else {
                return Ok(Value::Undefined);
            };
            f.parent = folder().map_or(Value::Undefined, AvailField::value);
            Ok(f.value())
        }
        _ => Err(refuse("НайтиПоле: поле параметра данных")),
    }
}

fn system_field(
    ex: &mut Execution,
    schema: &Rc<Node>,
    use_: Use,
    rest: &[&str],
) -> CallResult<Value> {
    if use_ != Use::Selection {
        return Ok(Value::Undefined);
    }
    let folder = || {
        AvailField::new(
            use_,
            "СистемныеПоля".to_string(),
            "Системные поля".to_string(),
            Origin::Folder,
            schema,
        )
    };
    const FIELDS_OF: [(&str, &str, &str); 4] = [
        ("НомерПоПорядку", "SerialNumber", "№ п/п"),
        (
            "НомерПоПорядкуВГруппировке",
            "GroupSerialNumber",
            "№ в группе",
        ),
        ("Уровень", "Level", "Уровень"),
        ("УровеньВГруппировке", "LevelInGroup", "Уровень в группе"),
    ];
    match rest {
        [] => Ok(folder().map_or(Value::Undefined, AvailField::value)),
        [name] => {
            let Some((ru, _, title)) = FIELDS_OF
                .iter()
                .find(|(ru, en, _)| fold(ru) == fold(name) || fold(en) == fold(name))
            else {
                return Ok(Value::Undefined);
            };
            let number = types_by_name(ex, "Число")?;
            let Some(mut f) = AvailField::new(
                use_,
                format!("СистемныеПоля.{ru}"),
                (*title).to_string(),
                Origin::Typed(number),
                schema,
            ) else {
                return Ok(Value::Undefined);
            };
            f.parent = folder().map_or(Value::Undefined, AvailField::value);
            Ok(f.value())
        }
        _ => Ok(Value::Undefined),
    }
}

enum AvailParamsKind {
    Schema(Rc<Node>),
    Output(&'static [&'static str]),
    List(Rc<Vec<String>>),
}

pub(crate) struct AvailParams {
    ty: TypeIdx,
    kind: AvailParamsKind,
}

pub(crate) fn available_parameters(schema: &Rc<Node>) -> Value {
    match platform_catalog::catalog().find_type("DataCompositionAvailableParameters") {
        Some(ty) => Value::Object(Rc::new(AvailParams {
            ty,
            kind: AvailParamsKind::Schema(schema.clone()),
        })),
        None => Value::Undefined,
    }
}

pub(crate) fn list_available_parameters(names: Rc<Vec<String>>) -> Value {
    match platform_catalog::catalog().find_type("DataCompositionAvailableParameters") {
        Some(ty) => Value::Object(Rc::new(AvailParams {
            ty,
            kind: AvailParamsKind::List(names),
        })),
        None => Value::Undefined,
    }
}

fn list_parameter(names: &[String], name: &str) -> Value {
    let Some(ty) = platform_catalog::catalog().find_type("DataCompositionAvailableParameter")
    else {
        return Value::Undefined;
    };
    match names.iter().find(|n| fold(n) == fold(name)) {
        Some(n) => Value::Object(Rc::new(ListAvailParam {
            ty,
            name: n.clone(),
        })),
        None => Value::Undefined,
    }
}

struct ListAvailParam {
    ty: TypeIdx,
    name: String,
}

impl HostObject for ListAvailParam {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match catalog_member(self.ty, m, false) {
            "Parameter" => Ok(crate::field::new_parameter(&self.name)),
            other => Err(refuse_in(
                PARAMS,
                &format!("{other} (параметр динамического списка)"),
            )),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, true)))
    }
}

struct ListAvailItems {
    ty: TypeIdx,
    names: Rc<Vec<String>>,
}

impl HostObject for ListAvailItems {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match catalog_member(self.ty, m, true) {
            "Find" => match bsl_stdlib::bind::arg_value(ex, args.first())? {
                Value::String(s) => Ok(list_parameter(&self.names, &s.to_string_lossy())),
                _ => Err(refuse_in(PARAMS, "Элементы.Найти: не строка")),
            },
            "Count" => Ok(Value::from(
                i64::try_from(self.names.len()).unwrap_or(i64::MAX),
            )),
            other => Err(refuse_in(PARAMS, &format!("Элементы.{other}"))),
        }
    }
}

pub(crate) fn output_available_parameters(predefined: &'static [&'static str]) -> Value {
    match platform_catalog::catalog().find_type("DataCompositionAvailableParameters") {
        Some(ty) => Value::Object(Rc::new(AvailParams {
            ty,
            kind: AvailParamsKind::Output(predefined),
        })),
        None => Value::Undefined,
    }
}

fn default_folders_and_items_use() -> Value {
    platform_catalog::catalog()
        .find_type("FoldersAndItemsUse")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, "FoldersAndItems"))
        .unwrap_or(Value::Undefined)
}

impl HostObject for AvailParams {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        let name = platform_catalog::catalog()
            .type_info(self.ty)
            .name_ru
            .as_str();
        Ok(Some(bsl_prim::Str::from(name)))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = catalog_member(self.ty, m, false);
        if let (AvailParamsKind::List(names), "Items") = (&self.kind, en)
            && let Some(ty) =
                platform_catalog::catalog().find_type("DataCompositionAvailableParameterCollection")
        {
            return Ok(Value::Object(Rc::new(ListAvailItems {
                ty,
                names: names.clone(),
            })));
        }
        Err(refuse_in(PARAMS, en))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match catalog_member(self.ty, m, true) {
            "FindParameter" => {
                let v = bsl_stdlib::bind::arg_value(ex, args.first())?;
                let Some(name) = crate::field::path_of(&v, crate::field::Kind::Parameter) else {
                    return match &self.kind {
                        AvailParamsKind::Output(_) => {
                            Err(bsl_stdlib::bind::type_mismatch(1).into())
                        }
                        AvailParamsKind::Schema(_) | AvailParamsKind::List(_) => Err(refuse_in(
                            PARAMS,
                            "НайтиПараметр: не параметр компоновки данных",
                        )),
                    };
                };
                match &self.kind {
                    AvailParamsKind::Schema(schema) => {
                        if name.contains('.') {
                            return Err(refuse_in(PARAMS, "НайтиПараметр: вложенный параметр"));
                        }
                        find_parameter(ex, schema, &name)
                    }
                    AvailParamsKind::Output(predefined) => find_output_parameter(predefined, &name),
                    AvailParamsKind::List(names) => {
                        if name.contains('.') {
                            return Ok(Value::Undefined);
                        }
                        Ok(list_parameter(names, &name))
                    }
                }
            }
            other => Err(refuse_in(PARAMS, other)),
        }
    }
}

fn find_output_parameter(predefined: &'static [&'static str], name: &str) -> CallResult<Value> {
    if name.is_empty() {
        return Ok(Value::Undefined);
    }
    let Some(ty) = platform_catalog::catalog().find_type("DataCompositionAvailableParameter")
    else {
        return Ok(Value::Undefined);
    };
    let top = name.split('.').next().unwrap_or(name);
    let in_owner = predefined
        .iter()
        .any(|p| fold(p) == fold(top) || crate::spec::output_param_matches(p, top));
    if !in_owner {
        return Ok(Value::Undefined);
    }
    let canonical = if name.contains('.') {
        match crate::spec::output_param_ru(name) {
            Some(ru) => ru.to_string(),
            None => return Ok(Value::Undefined),
        }
    } else {
        crate::spec::output_param_ru(name)
            .unwrap_or(name)
            .to_string()
    };
    let title = crate::quick::title_of_name(canonical.rsplit('.').next().unwrap_or(&canonical));
    Ok(Value::Object(Rc::new(OutputAvailParam {
        ty,
        name: canonical,
        title,
    })))
}

struct OutputAvailParam {
    ty: TypeIdx,
    name: String,
    title: String,
}

impl HostObject for OutputAvailParam {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match catalog_member(self.ty, m, false) {
            "Parameter" => Ok(crate::field::new_parameter(&self.name)),
            "Title" => Ok(Value::from(self.title.as_str())),
            "ValueType" => {
                let en = crate::spec::output_param_en(&self.name).unwrap_or("");
                if matches!(
                    en,
                    "Title" | "AppearanceTemplate" | "ChartType.SaveColorsKey"
                ) {
                    let s = bsl_stdlib::TypeDescription::new(
                        &[TypeId::STRING],
                        None,
                        None,
                        None,
                        None,
                        ex.runtime(),
                    );
                    Ok(bsl_stdlib::new_type_description(s))
                } else {
                    Ok(empty_types(ex))
                }
            }
            "Use" => Ok(platform_catalog::catalog()
                .find_type("DataCompositionParameterUse")
                .and_then(|t| bsl_stdlib::enums::enum_value(t, "Auto"))
                .unwrap_or(Value::Undefined)),
            "Visible" => Ok(Value::Bool(true)),
            "DenyIncompleteValues" | "ValueListAllowed" | "QuickChoice" => Ok(Value::Bool(false)),
            "AvailableValues" => Ok(Value::Undefined),
            "Mask" | "ChoiceForm" | "EditFormat" => Ok(Value::from("")),
            "ChoiceFoldersAndItems" => Ok(default_folders_and_items_use()),
            "TypeLink" => Ok(new_part("DataCompositionTypeLink")),
            other => Err(refuse_in(PARAMS, other)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match catalog_member(self.ty, m, true) {
            "GetChoiceParameters" => Ok(new_part("DataCompositionChoiceParameters")),
            "GetChoiceParameterLinks" => Ok(new_part("DataCompositionChoiceParameterLinks")),
            other => Err(refuse_in(PARAMS, other)),
        }
    }
}

fn find_parameter(ex: &mut Execution, schema: &Rc<Node>, name: &str) -> CallResult<Value> {
    let Some(ty) = platform_catalog::catalog().find_type("DataCompositionAvailableParameter")
    else {
        return Ok(Value::Undefined);
    };
    if let Some(p) = schema_param(schema, name) {
        let p_name = text(&p, "Name");
        let title = match text(&p, "Title") {
            t if t.is_empty() => crate::quick::title_of_name(&p_name),
            t => t,
        };
        return Ok(Value::Object(Rc::new(AvailParam {
            ty,
            name: p_name,
            title,
            param: Some(p),
            schema: schema.clone(),
            types: RefCell::new(None),
        })));
    }
    match query_parameter(ex, schema, name)? {
        Some(t) => Ok(Value::Object(Rc::new(AvailParam {
            ty,
            name: name.to_string(),
            title: crate::quick::title_of_name(name),
            param: None,
            schema: schema.clone(),
            types: RefCell::new(Some(t)),
        }))),
        None => Ok(Value::Undefined),
    }
}

pub(crate) struct AvailParam {
    ty: TypeIdx,
    name: String,
    title: String,
    param: Option<Rc<Node>>,
    schema: Rc<Node>,
    types: RefCell<Option<Value>>,
}

impl AvailParam {
    fn value_type(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.types.borrow().clone() {
            return Ok(v);
        }
        let v = match &self.param {
            Some(p) => parameter_type(ex, &self.schema, p, PARAMS)?,
            None => empty_types(ex),
        };
        *self.types.borrow_mut() = Some(v.clone());
        Ok(v)
    }

    fn edit_param(&self, param_ru: &str) -> CallResult<Option<Value>> {
        let Some(p) = &self.param else {
            return Ok(None);
        };
        edit_param_of(
            std::slice::from_ref(p),
            param_ru,
            PARAMS,
            "параметры редактирования параметра схемы",
        )
    }
}

impl HostObject for AvailParam {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let p = self.param.as_deref();
        match catalog_member(self.ty, m, false) {
            "Parameter" => Ok(crate::field::new_parameter(&self.name)),
            "Title" => Ok(Value::from(self.title.as_str())),
            "ValueType" => self.value_type(ex),
            "Use" => Ok(match p.and_then(|p| p.prop_value("Use")) {
                Some(v) => v,
                None => platform_catalog::catalog()
                    .find_type("DataCompositionParameterUse")
                    .and_then(|t| bsl_stdlib::enums::enum_value(t, "Auto"))
                    .unwrap_or(Value::Undefined),
            }),
            "Visible" => Ok(Value::Bool(!p.is_some_and(|p| flag(p, "UseRestriction")))),
            "DenyIncompleteValues" => Ok(Value::Bool(
                p.is_some_and(|p| flag(p, "DenyIncompleteValues")),
            )),
            "ValueListAllowed" => Ok(Value::Bool(p.is_some_and(|p| flag(p, "ValueListAllowed")))),
            "AvailableValues" => available_values(p, PARAMS),
            "QuickChoice" => Ok(Value::Bool(matches!(
                self.edit_param("БыстрыйВыбор")?,
                Some(Value::Bool(true))
            ))),
            "Mask" => Ok(self.edit_param("Маска")?.unwrap_or_else(|| Value::from(""))),
            "ChoiceForm" => Ok(self
                .edit_param("ФормаВыбора")?
                .unwrap_or_else(|| Value::from(""))),
            "EditFormat" => Ok(self
                .edit_param("ФорматРедактирования")?
                .unwrap_or_else(|| Value::from(""))),
            "ChoiceFoldersAndItems" => Ok(self
                .edit_param("ВыборГруппИЭлементов")?
                .filter(|v| !matches!(v, Value::Undefined))
                .unwrap_or_else(default_folders_and_items_use)),
            "TypeLink" => {
                if self.edit_param("СвязьПоТипу")?.is_some() {
                    return Err(refuse_in(
                        PARAMS,
                        "параметры редактирования параметра схемы",
                    ));
                }
                Ok(new_part("DataCompositionTypeLink"))
            }
            other => Err(refuse_in(PARAMS, other)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(PARAMS, catalog_member(self.ty, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match catalog_member(self.ty, m, true) {
            "GetChoiceParameters" => {
                if self.edit_param("ПараметрыВыбора")?.is_some() {
                    return Err(refuse_in(
                        PARAMS,
                        "параметры редактирования параметра схемы",
                    ));
                }
                Ok(new_part("DataCompositionChoiceParameters"))
            }
            "GetChoiceParameterLinks" => {
                if self.edit_param("СвязиПараметровВыбора")?.is_some() {
                    return Err(refuse_in(
                        PARAMS,
                        "параметры редактирования параметра схемы",
                    ));
                }
                Ok(new_part("DataCompositionChoiceParameterLinks"))
            }
            other => Err(refuse_in(PARAMS, other)),
        }
    }
}
