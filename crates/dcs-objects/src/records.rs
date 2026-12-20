use crate::compose::{
    OrderItem, elements, enum_name, fold, get, is, items, items_of, no, order_items_of, text, used,
};
use crate::field::{Kind, path_of};
use bsl_vm::{Arg, CallResult, CmpOp, Execution, HostError, Value};

const NUMBER_FIELD: &str = "СистемныеПоля.НомерПоПорядку";

#[derive(Debug)]
pub(crate) struct SetField {
    path: String,
    column: String,
    title: String,
    format: Option<String>,
}

#[derive(Debug)]
pub(crate) struct DataSet {
    object: String,
    fields: Vec<SetField>,
}

#[derive(Debug)]
enum Source {
    Field(usize),
    Number,
    Calc,
}

#[derive(Debug)]
struct Column {
    source: Source,
    title: String,
    format: Option<String>,
}

#[derive(Debug)]
struct Equal {
    field: usize,
    value: Value,
}

#[derive(Debug)]
struct Group {
    title: Option<String>,
    header: bool,
    set: Option<usize>,
    columns: Vec<Column>,
    order: Vec<(usize, bool)>,
    filter: Option<(Equal, String)>,
    colors: Vec<(Equal, Value)>,
    template: Option<FieldTemplate>,
}

#[derive(Debug, Clone)]
struct FieldTemplate {
    parts: Vec<Part>,
    border: Option<Value>,
}

#[derive(Debug, Clone)]
enum Part {
    Text(String),
    SessionDate(String),
}

#[derive(Debug)]
pub(crate) struct RecordsPlan {
    sets: Vec<DataSet>,
    title: Option<String>,
    groups: Vec<Group>,
}

pub(crate) struct Computed {
    groups: Vec<Vec<(Vec<Value>, Option<Value>)>>,
}

fn param_name(ex: &mut Execution, item: &Value) -> CallResult<String> {
    Ok(path_of(&get(ex, item, "Параметр")?, Kind::Parameter).unwrap_or_default())
}

fn field_format(ex: &mut Execution, f: &Value) -> CallResult<Option<String>> {
    let mut format = None;
    for p in elements(ex, f, "Оформление")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = param_name(ex, &p)?;
        if name == "МинимальнаяШирина" {
            continue;
        }
        if name != "Формат" {
            return Err(no(&format!("оформление поля набора {name}")));
        }
        let v = get(ex, &p, "Значение")?;
        format = Some(ex.present(&v)?.to_string_lossy());
    }
    Ok(format)
}

fn path_title(path: &str) -> CallResult<String> {
    let mut words = Vec::new();
    for (i, w) in path.split('_').enumerate() {
        if w.chars().skip(1).any(char::is_uppercase) {
            return Err(no(&format!("заголовок поля по пути {path}")));
        }
        if i == 0 {
            words.push(w.to_string());
        } else {
            let mut c = w.chars();
            words.push(match c.next() {
                Some(f) => f.to_lowercase().chain(c).collect(),
                None => String::new(),
            });
        }
    }
    Ok(words.join(" "))
}

fn output_params(ex: &mut Execution, owner: &Value) -> CallResult<Vec<(String, Value)>> {
    let mut out = Vec::new();
    for p in elements(ex, owner, "ПараметрыВывода")? {
        if used(ex, &p)? {
            let name = param_name(ex, &p)?;
            out.push((name, get(ex, &p, "Значение")?));
        }
    }
    Ok(out)
}

fn output_type(v: &Value) -> CallResult<&'static str> {
    enum_name(v).ok_or_else(|| no("тип вывода текста"))
}

fn equal_of(
    ex: &mut Execution,
    owner: &Value,
    sets: &[DataSet],
    set: Option<usize>,
    what: &str,
) -> CallResult<Option<(Equal, String)>> {
    let mut found = None;
    for item in elements(ex, owner, "Отбор")? {
        if !used(ex, &item)? {
            continue;
        }
        if found.is_some() || !is(&item, "DataCompositionFilterItem") {
            return Err(no(&format!("{what}: не одно сравнение")));
        }
        if enum_name(&get(ex, &item, "ВидСравнения")?) != Some("Equal") {
            return Err(no(&format!("{what}: вид сравнения")));
        }
        let left = path_of(&get(ex, &item, "ЛевоеЗначение")?, Kind::Field).unwrap_or_default();
        let right = get(ex, &item, "ПравоеЗначение")?;
        if right.as_object().is_some() {
            return Err(no(&format!("{what}: значение не примитив")));
        }
        let Some(s) = set.and_then(|s| sets.get(s)) else {
            return Err(no(&format!("{what}: поле вне набора")));
        };
        let Some(i) = s.fields.iter().position(|f| fold(&f.path) == fold(&left)) else {
            return Err(no(&format!("{what}: поле {left} вне набора группы")));
        };
        let title = s.fields.get(i).map(|f| f.title.clone()).unwrap_or_default();
        let shown = ex.present(&right)?.to_string_lossy();
        found = Some((
            Equal {
                field: i,
                value: right,
            },
            format!("{title} Равно \"{shown}\""),
        ));
    }
    Ok(found)
}

pub(crate) fn plan(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
    data_sets: &[Value],
) -> CallResult<RecordsPlan> {
    let mut sets = Vec::new();
    for s in data_sets {
        let object = text(ex, s, "ИмяОбъекта")?;
        let mut fields = Vec::new();
        for f in items_of(ex, s, "Поля")? {
            if !is(&f, "DataCompositionSchemaDataSetField") {
                return Err(no("поле набора не поле"));
            }
            let path = text(ex, &f, "ПутьКДанным")?;
            let column = text(ex, &f, "Поле")?;
            let title = match text(ex, &f, "Заголовок")? {
                t if t.is_empty() => path_title(&path)?,
                t => t,
            };
            let format = field_format(ex, &f)?;
            fields.push(SetField {
                path,
                column,
                title,
                format,
            });
        }
        sets.push(DataSet { object, fields });
    }
    if schema
        .as_object()
        .and_then(crate::node::rc_of_obj)
        .is_some_and(|n| n.prop_value(crate::xml::LINKS).is_some())
    {
        return Err(no("связи наборов данных"));
    }
    let mut refs = crate::compose::SettingsRefs::default();
    for t in items_of(ex, schema, "ПоляИтога")? {
        let path = text(ex, &t, "ПутьКДанным")?;
        if refs.mention(ex, settings, &path)? {
            return Err(no("ресурсы"));
        }
    }
    let mut calcs: Vec<(String, String)> = Vec::new();
    for c in items_of(ex, schema, "ВычисляемыеПоля")? {
        let path = text(ex, &c, "ПутьКДанным")?;
        let title = match text(ex, &c, "Заголовок")? {
            t if t.is_empty() => path_title(&path)?,
            t => t,
        };
        calcs.push((path, title));
    }
    let templates = Templates::of(schema)?;
    crate::compose::skipped(settings)?;
    for (name, what) in [
        ("Выбор", "выбор настроек"),
        ("Отбор", "отбор настроек"),
        ("Порядок", "порядок настроек"),
        ("УсловноеОформление", "условное оформление настроек"),
    ] {
        for item in elements(ex, settings, name)? {
            if used(ex, &item)? {
                return Err(no(what));
            }
        }
    }
    let mut title = None;
    let mut title_output = "Auto";
    let mut params_output = "Auto";
    let mut filter_output = false;
    for (name, v) in output_params(ex, settings)? {
        match name.as_str() {
            "Заголовок" => title = Some(ex.present(&v)?.to_string_lossy()),
            "ВыводитьЗаголовок" => title_output = output_type(&v)?,
            "ВыводитьПараметрыДанных" => params_output = output_type(&v)?,
            "ВыводитьОтбор" => filter_output = true,
            other => return Err(no(&format!("параметр вывода {other}"))),
        }
    }
    let title = match (title_output, title.filter(|t| !t.trim().is_empty())) {
        ("DontOutput", _) | (_, None) => None,
        ("Output" | "Auto" | "OutputFilled", t) => t,
        (other, _) => return Err(no(&format!("заголовок отчета {other}"))),
    };
    if params_output != "DontOutput" {
        for p in elements(ex, settings, "ПараметрыДанных")? {
            if used(ex, &p)? && crate::compose::filled(&get(ex, &p, "Значение")?) {
                return Err(no("вывод параметров данных"));
            }
        }
    }
    let mut groups = Vec::new();
    for item in items_of(ex, settings, "Структура")? {
        if !used(ex, &item)? {
            continue;
        }
        if !is(&item, "DataCompositionGroup") {
            return Err(no("элемент структуры не группировка"));
        }
        crate::compose::skipped(&item)?;
        if !elements(ex, &item, "ПоляГруппировки")?.is_empty() {
            return Err(no("группировка с полями"));
        }
        if !items_of(ex, &item, "Структура")?.is_empty() {
            return Err(no("структура группировки"));
        }
        let name = text(ex, &item, "Имя")?;
        let g = group(ex, &item, &name, &sets, &calcs, &templates)?;
        if g.filter.is_some() && filter_output {
            return Err(no("отбор группировки с параметром вывода ВыводитьОтбор"));
        }
        groups.push(g);
    }
    Ok(RecordsPlan {
        sets,
        title,
        groups,
    })
}

fn group(
    ex: &mut Execution,
    item: &Value,
    name: &str,
    sets: &[DataSet],
    calcs: &[(String, String)],
    templates: &Templates,
) -> CallResult<Group> {
    let mut set: Option<usize> = None;
    let mut columns = Vec::new();
    let mut calc_paths = Vec::new();
    for s in elements(ex, item, "Выбор")? {
        if !used(ex, &s)? {
            continue;
        }
        if !is(&s, "DataCompositionSelectedField") {
            return Err(no("выбор группировки не поле"));
        }
        let path = path_of(&get(ex, &s, "Поле")?, Kind::Field).unwrap_or_default();
        let own = text(ex, &s, "Заголовок")?;
        let column = if fold(&path) == fold(NUMBER_FIELD) {
            Column {
                source: Source::Number,
                title: String::new(),
                format: None,
            }
        } else if let Some((path, title)) = calcs.iter().find(|(p, _)| fold(p) == fold(&path)) {
            calc_paths.push(path.clone());
            Column {
                source: Source::Calc,
                title: title.clone(),
                format: None,
            }
        } else {
            let found = sets.iter().enumerate().find_map(|(i, s)| {
                s.fields
                    .iter()
                    .position(|f| fold(&f.path) == fold(&path))
                    .map(|j| (i, j))
            });
            let Some((i, j)) = found else {
                return Err(no(&format!("поле {path} вне наборов")));
            };
            if set.is_some_and(|s| s != i) {
                return Err(no("поля нескольких наборов в группировке"));
            }
            set = Some(i);
            let f = sets.get(i).and_then(|s| s.fields.get(j));
            Column {
                source: Source::Field(j),
                title: f.map(|f| f.title.clone()).unwrap_or_default(),
                format: f.and_then(|f| f.format.clone()),
            }
        };
        let title = if !own.is_empty() {
            own
        } else if matches!(column.source, Source::Number) {
            "№ п/п".to_string()
        } else {
            column.title.clone()
        };
        columns.push(Column { title, ..column });
    }
    let calc_only = set.is_none();
    if calc_only && columns.iter().any(|c| !matches!(c.source, Source::Calc)) {
        return Err(no("номер по порядку без полей набора"));
    }
    if !calc_only && !calc_paths.is_empty() {
        return Err(no("вычисляемое поле с полями набора"));
    }
    if columns.is_empty() {
        return Err(no("группировка без полей"));
    }
    let mut order = Vec::new();
    for o in order_items_of(ex, item, "Порядок")? {
        match o {
            OrderItem::Auto => {}
            OrderItem::Field(p, desc) => {
                let i = set
                    .and_then(|s| sets.get(s))
                    .and_then(|s| s.fields.iter().position(|f| fold(&f.path) == fold(&p)))
                    .ok_or_else(|| no(&format!("порядок по полю {p}")))?;
                order.push((i, desc));
            }
        }
    }
    let mut title = None;
    let mut title_output = "Auto";
    let mut filter_output = None;
    for (name, v) in output_params(ex, item)? {
        match name.as_str() {
            "Заголовок" => title = Some(ex.present(&v)?.to_string_lossy()),
            "ВыводитьЗаголовок" => title_output = output_type(&v)?,
            "ВыводитьОтбор" => filter_output = Some(output_type(&v)?),
            "МакетОформления" if ex.present(&v)?.to_string_lossy() == "Основной" =>
                {}
            "РасположениеРесурсов" => {}
            other => return Err(no(&format!("параметр вывода группировки {other}"))),
        }
    }
    let title = title.filter(|t| !t.is_empty() && title_output != "DontOutput");
    let filter = equal_of(ex, item, sets, set, "отбор группировки")?;
    if filter.is_some() && (title.is_some() || filter_output.is_some()) {
        return Err(no("отбор группировки с заголовком или параметром вывода"));
    }
    let mut colors = Vec::new();
    for a in elements(ex, item, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        if !elements(ex, &a, "Поля")?.is_empty() {
            return Err(no("условное оформление полей"));
        }
        let Some((eq, _)) = equal_of(ex, &a, sets, set, "условное оформление")?
        else {
            return Err(no("условное оформление без отбора"));
        };
        let mut color = None;
        for p in elements(ex, &a, "Оформление")? {
            if !used(ex, &p)? {
                continue;
            }
            let name = param_name(ex, &p)?;
            if name != "ЦветТекста" || color.is_some() {
                return Err(no(&format!("условное оформление {name}")));
            }
            color = Some(get(ex, &p, "Значение")?);
        }
        let Some(color) = color else { continue };
        colors.push((eq, color));
    }
    let header = match templates.header(name)? {
        Some(()) => false,
        None => true,
    };
    let mut template = None;
    for c in &columns {
        let path = match c.source {
            Source::Calc => calc_paths.first().cloned().unwrap_or_default(),
            Source::Field(j) => set
                .and_then(|s| sets.get(s))
                .and_then(|s| s.fields.get(j))
                .map(|f| f.path.clone())
                .unwrap_or_default(),
            Source::Number => continue,
        };
        if let Some(t) = templates.field(&path)? {
            if !calc_only || columns.len() != 1 {
                return Err(no("макет поля в группировке записей"));
            }
            template = Some(t);
        }
    }
    Ok(Group {
        title,
        header,
        set,
        columns,
        order,
        filter,
        colors,
        template,
    })
}

struct Templates {
    xml: Option<String>,
}

impl Templates {
    fn of(schema: &Value) -> CallResult<Templates> {
        let node = schema.as_object().and_then(crate::node::rc_of_obj);
        let Some(node) = node else {
            return Ok(Templates { xml: None });
        };
        if node.prop_value(crate::xml::TEMPLATES_UNREAD).is_some() {
            return Err(no("макеты схемы не прочитаны"));
        }
        let xml = match node.prop_value(crate::xml::TEMPLATES) {
            Some(Value::String(s)) => Some(format!("<t>{}</t>", s.to_string_lossy())),
            _ => None,
        };
        let t = Templates { xml };
        t.with(|doc| {
            for e in doc.root_element().children().filter(|e| e.is_element()) {
                let name = e.tag_name().name();
                if name == "groupTemplate" || name == "totalFieldsTemplate" {
                    return Err(no(&format!("макет {name}")));
                }
            }
            Ok(())
        })?;
        Ok(t)
    }

    fn with<R: Default>(
        &self,
        f: impl FnOnce(&roxmltree::Document) -> CallResult<R>,
    ) -> CallResult<R> {
        let Some(xml) = &self.xml else {
            return Ok(R::default());
        };
        let doc = roxmltree::Document::parse(xml).map_err(|_| no("XML макетов"))?;
        f(&doc)
    }

    fn header(&self, name: &str) -> CallResult<Option<()>> {
        if name.is_empty() {
            return Ok(None);
        }
        self.with(|doc| {
            for e in doc
                .root_element()
                .children()
                .filter(|e| e.has_tag_name("groupHeaderTemplate"))
            {
                if fold(&child_text(e, "groupName")) != fold(name) {
                    continue;
                }
                if child_text(e, "templateType") != "Header" {
                    return Err(no("макет заголовка группировки не Header"));
                }
                let t = child_text(e, "template");
                return match template_body(doc, &t) {
                    Some(body) if body.attribute((XSI, "nil")) == Some("true") => Ok(Some(())),
                    _ => Err(no("непустой макет заголовка группировки")),
                };
            }
            Ok(None)
        })
    }

    fn field(&self, path: &str) -> CallResult<Option<FieldTemplate>> {
        self.with(|doc| {
            for e in doc
                .root_element()
                .children()
                .filter(|e| e.has_tag_name("fieldTemplate"))
            {
                if fold(&child_text(e, "field")) != fold(path) {
                    continue;
                }
                let name = child_text(e, "template");
                let Some(tpl) = template_of_name(doc, &name) else {
                    return Err(no("макет поля не найден"));
                };
                return field_template(tpl).map(Some);
            }
            Ok(None)
        })
    }
}

pub(crate) fn presentation_template(schema: &Value, path: &str) -> CallResult<bool> {
    let templates = Templates::of(schema)?;
    templates.with(|doc| {
        for e in doc
            .root_element()
            .children()
            .filter(|e| e.has_tag_name("fieldTemplate"))
        {
            if fold(&child_text(e, "field")) != fold(path) {
                continue;
            }
            let name = child_text(e, "template");
            let refuse = || no(&format!("макет поля {path}"));
            let tpl = template_of_name(doc, &name).ok_or_else(refuse)?;
            let body = child(tpl, "template").ok_or_else(refuse)?;
            if xsi_local(body) != "AreaTemplate" {
                return Err(refuse());
            }
            let rows: Vec<_> = elems(body, "item").collect();
            let [row] = rows.as_slice() else {
                return Err(refuse());
            };
            let cells: Vec<_> = elems(*row, "tableCell").collect();
            let [cell] = cells.as_slice() else {
                return Err(refuse());
            };
            let items: Vec<_> = elems(*cell, "item").collect();
            let [field] = items.as_slice() else {
                return Err(refuse());
            };
            let value = child(*field, "value").ok_or_else(refuse)?;
            if xsi_local(*row) != "TableRow"
                || xsi_local(*field) != "Field"
                || xsi_local(value) != "Parameter"
            {
                return Err(refuse());
            }
            let value_param = value.text().unwrap_or("").trim().to_string();
            let mut details_param = None;
            for item in child(*cell, "appearance")
                .map(|a| elems(a, "item").collect::<Vec<_>>())
                .unwrap_or_default()
            {
                let v = child(item, "value").ok_or_else(refuse)?;
                match child_text(item, "parameter").as_str() {
                    "Размещение" if v.text().unwrap_or("").trim() == "Wrap" => {}
                    "Расшифровка" if xsi_local(v) == "Parameter" => {
                        details_param = Some(v.text().unwrap_or("").trim().to_string());
                    }
                    _ => return Err(refuse()),
                }
            }
            let details_param = details_param.ok_or_else(refuse)?;
            let params: Vec<_> = elems(tpl, "parameter").collect();
            if params.len() != 2 {
                return Err(refuse());
            }
            for p in params {
                let name = child_text(p, "name");
                if name == value_param {
                    let expr: String = child_text(p, "expression")
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    if xsi_local(p) != "ExpressionAreaTemplateParameter"
                        || fold(&expr) != fold(&format!("Представление({path})"))
                    {
                        return Err(refuse());
                    }
                } else if name == details_param {
                    let fe = child(p, "fieldExpression").ok_or_else(refuse)?;
                    if xsi_local(p) != "DetailsAreaTemplateParameter"
                        || child_text(p, "mainAction") != "OpenValue"
                        || fold(&child_text(fe, "field")) != fold(&child_text(fe, "expression"))
                    {
                        return Err(refuse());
                    }
                } else {
                    return Err(refuse());
                }
            }
            return Ok(true);
        }
        Ok(false)
    })
}

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

fn child_text(e: roxmltree::Node, name: &str) -> String {
    e.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .and_then(|c| c.text())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn child<'a, 'i>(e: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    e.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn elems<'a, 'i>(
    e: roxmltree::Node<'a, 'i>,
    name: &'a str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    e.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn template_of_name<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'i>> {
    elems(doc.root_element(), "template").find(|t| fold(&child_text(*t, "name")) == fold(name))
}

fn template_body<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'i>> {
    template_of_name(doc, name).and_then(|t| child(t, "template"))
}

fn xsi_local<'a>(e: roxmltree::Node<'a, '_>) -> &'a str {
    let t = e.attribute((XSI, "type")).unwrap_or("");
    t.split_once(':').map_or(t, |(_, l)| l)
}

fn field_template(tpl: roxmltree::Node) -> CallResult<FieldTemplate> {
    let refuse = || no("макет поля не одна ячейка параметра");
    let body = child(tpl, "template").ok_or_else(refuse)?;
    if xsi_local(body) != "AreaTemplate" {
        return Err(refuse());
    }
    let rows: Vec<_> = elems(body, "item").collect();
    let [row] = rows.as_slice() else {
        return Err(refuse());
    };
    if xsi_local(*row) != "TableRow" {
        return Err(refuse());
    }
    let cells: Vec<_> = elems(*row, "tableCell").collect();
    let [cell] = cells.as_slice() else {
        return Err(refuse());
    };
    let items: Vec<_> = elems(*cell, "item").collect();
    let [field] = items.as_slice() else {
        return Err(refuse());
    };
    if xsi_local(*field) != "Field" {
        return Err(refuse());
    }
    let value = child(*field, "value").ok_or_else(refuse)?;
    if xsi_local(value) != "Parameter" {
        return Err(refuse());
    }
    let param = value.text().unwrap_or("").trim().to_string();
    let mut border = None;
    if let Some(app) = child(*cell, "appearance") {
        for item in elems(app, "item") {
            match child_text(item, "parameter").as_str() {
                "ЦветГраницы" => {
                    let v = child(item, "value").ok_or_else(refuse)?;
                    border = Some(style_color_of(v)?);
                }
                "СтильГраницы" => {}
                other => return Err(no(&format!("оформление ячейки макета {other}"))),
            }
        }
    }
    let p = elems(tpl, "parameter")
        .find(|p| child_text(*p, "name") == param)
        .ok_or_else(refuse)?;
    if xsi_local(p) != "ExpressionAreaTemplateParameter" {
        return Err(no("параметр макета не выражение"));
    }
    let expr = child_text(p, "expression");
    Ok(FieldTemplate {
        parts: expression(&expr)?,
        border,
    })
}

fn style_color_of(v: roxmltree::Node) -> CallResult<Value> {
    let text = v.text().unwrap_or("").trim();
    let (prefix, name) = text.split_once(':').ok_or_else(|| no("цвет оформления"))?;
    if v.lookup_namespace_uri(Some(prefix)) != Some("http://v8.1c.ru/8.1/data/ui/style") {
        return Err(no("цвет оформления не стиля"));
    }
    Ok(Value::from(name))
}

fn expression(expr: &str) -> CallResult<Vec<Part>> {
    let refuse = || no(&format!("выражение параметра макета {expr}"));
    let mut parts = Vec::new();
    let mut rest = expr.trim();
    loop {
        if let Some(r) = rest.strip_prefix('"') {
            let (s, r) = string_literal(r).ok_or_else(refuse)?;
            parts.push(Part::Text(s));
            rest = r.trim_start();
        } else {
            let lower = rest.to_lowercase();
            let call = "формат(текущаядатасеанса(),";
            let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
            if !compact.starts_with(call) {
                return Err(refuse());
            }
            let open = rest.find('"').ok_or_else(refuse)?;
            let (s, r) = string_literal(rest.get(open + 1..).unwrap_or("")).ok_or_else(refuse)?;
            let r = r.trim_start().strip_prefix(')').ok_or_else(refuse)?;
            parts.push(Part::SessionDate(s));
            rest = r.trim_start();
        }
        if rest.is_empty() {
            return Ok(parts);
        }
        rest = rest.strip_prefix('+').ok_or_else(refuse)?.trim_start();
    }
}

fn string_literal(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '"' {
            if chars.peek().is_some_and(|(_, n)| *n == '"') {
                chars.next();
                out.push('"');
                continue;
            }
            return Some((out, s.get(i + 1..).unwrap_or("")));
        }
        out.push(c);
    }
    None
}

fn external(ex: &mut Execution, ext: &Value, name: &str) -> CallResult<Value> {
    if !is(ext, "Structure") {
        return Err(no("внешние наборы данных не структура"));
    }
    for kv in items(ex, ext)? {
        let key = text(ex, &kv, "Ключ")?;
        if fold(&key) == fold(name) {
            let v = get(ex, &kv, "Значение")?;
            if !is(&v, "ValueTable") {
                return Err(no("внешний набор данных не таблица значений"));
            }
            return Ok(v);
        }
    }
    let ru = format!("Не найден внешний набор данных \"{name}\"");
    Err(HostError::text(&ru, &ru).into())
}

pub(crate) fn compute(ex: &mut Execution, plan: &RecordsPlan, ext: &Value) -> CallResult<Computed> {
    let mut tables: Vec<Option<Vec<Vec<Value>>>> = plan.sets.iter().map(|_| None).collect();
    let mut groups = Vec::new();
    for g in &plan.groups {
        let Some(s) = g.set else {
            groups.push(vec![(vec![Value::Null; g.columns.len()], None)]);
            continue;
        };
        let rows = match tables.get(s).cloned().flatten() {
            Some(rows) => rows,
            None => {
                let set = plan.sets.get(s).ok_or_else(|| no("набор"))?;
                let rows = read_table(ex, ext, set)?;
                if let Some(t) = tables.get_mut(s) {
                    *t = Some(rows.clone());
                }
                rows
            }
        };
        let mut kept = Vec::new();
        for r in rows {
            let keep = match &g.filter {
                Some((eq, _)) => is_equal(&r, eq),
                None => true,
            };
            if keep {
                kept.push(r);
            }
        }
        sort(ex, &mut kept, &g.order)?;
        let mut out = Vec::new();
        for (n, r) in kept.into_iter().enumerate() {
            let values = g
                .columns
                .iter()
                .map(|c| match c.source {
                    Source::Field(j) => r.get(j).cloned().unwrap_or(Value::Null),
                    Source::Number => Value::from((n + 1) as i64),
                    Source::Calc => Value::Null,
                })
                .collect();
            let color = g
                .colors
                .iter()
                .find(|(eq, _)| is_equal(&r, eq))
                .map(|(_, c)| c.clone());
            out.push((values, color));
        }
        groups.push(out);
    }
    Ok(Computed { groups })
}

fn is_equal(row: &[Value], eq: &Equal) -> bool {
    row.get(eq.field)
        .is_some_and(|v| bsl_vm::ops::equal(v, &eq.value))
}

fn read_table(ex: &mut Execution, ext: &Value, set: &DataSet) -> CallResult<Vec<Vec<Value>>> {
    let table = external(ex, ext, &set.object)?;
    let columns = get(ex, &table, "Колонки")?;
    for f in &set.fields {
        let found = ex.call_method(
            &columns,
            "Найти",
            &mut [Arg::Val(Value::from(f.column.as_str()))],
            true,
        )?;
        if matches!(found, Value::Undefined) {
            return Err(no(&format!("колонки {} нет во внешнем наборе", f.column)));
        }
    }
    let mut rows = Vec::new();
    for row in items(ex, &table)? {
        let mut values = Vec::new();
        for f in &set.fields {
            values.push(get(ex, &row, &f.column)?);
        }
        rows.push(values);
    }
    Ok(rows)
}

fn sort(ex: &mut Execution, rows: &mut [Vec<Value>], order: &[(usize, bool)]) -> CallResult<()> {
    if order.is_empty() {
        return Ok(());
    }
    crate::table::merge_sort_by(rows, |a, b| less(ex, a, b, order))
}

fn less(ex: &mut Execution, a: &[Value], b: &[Value], order: &[(usize, bool)]) -> CallResult<bool> {
    for (k, desc) in order {
        let (x, y) = (
            a.get(*k).cloned().unwrap_or(Value::Null),
            b.get(*k).cloned().unwrap_or(Value::Null),
        );
        if bsl_vm::ops::equal(&x, &y) {
            continue;
        }
        let (x, y) = if *desc { (y, x) } else { (x, y) };
        return Ok(match (&x, &y) {
            (Value::Null, _) => true,
            (_, Value::Null) => false,
            _ => bsl_vm::ops::compare(ex, CmpOp::Lt, &x, &y)?,
        });
    }
    Ok(false)
}

struct CellStyle {
    size: i64,
    bold: bool,
    header: bool,
    lined: bool,
    wrap: bool,
    right: bool,
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &RecordsPlan,
    computed: &Computed,
) -> CallResult<()> {
    let styles_type = crate::compose::catalog_type("ЦветаСтиля").ok_or_else(|| no("ЦветаСтиля"))?;
    let styles = ex.system_enum(styles_type)?;
    let mut row: i64 = 1;
    if let Some(title) = &plan.title {
        row += 1;
        let style = CellStyle {
            size: 18,
            bold: true,
            header: false,
            lined: false,
            wrap: false,
            right: false,
        };
        cell(ex, doc, &styles, row, 1, title, &style, None, None)?;
        row += 2;
    }
    for (i, (g, records)) in plan.groups.iter().zip(&computed.groups).enumerate() {
        if i > 0 {
            row += 1;
        }
        if let Some(title) = &g.title {
            let style = CellStyle {
                size: 16,
                bold: true,
                header: false,
                lined: false,
                wrap: false,
                right: false,
            };
            cell(ex, doc, &styles, row, 1, title, &style, None, None)?;
            row += 2;
        }
        if let Some((_, text)) = &g.filter {
            let style = CellStyle {
                size: 10,
                bold: false,
                header: false,
                lined: false,
                wrap: false,
                right: false,
            };
            cell(
                ex,
                doc,
                &styles,
                row,
                1,
                &format!("Отбор: {text}"),
                &style,
                None,
                None,
            )?;
            row += 2;
        }
        if g.header {
            for (c, col) in g.columns.iter().enumerate() {
                let style = CellStyle {
                    size: 10,
                    bold: false,
                    header: true,
                    lined: true,
                    wrap: true,
                    right: false,
                };
                cell(
                    ex,
                    doc,
                    &styles,
                    row,
                    c as i64 + 1,
                    &col.title,
                    &style,
                    None,
                    None,
                )?;
            }
            row += 1;
        }
        for (values, color) in records {
            if let Some(t) = &g.template {
                let text = template_text(ex, t)?;
                let style = CellStyle {
                    size: 8,
                    bold: false,
                    header: false,
                    lined: false,
                    wrap: false,
                    right: false,
                };
                let border = match &t.border {
                    Some(Value::String(name)) => {
                        Some(ex.get_member(&styles, &name.to_string_lossy())?)
                    }
                    _ => None,
                };
                cell(ex, doc, &styles, row, 1, &text, &style, border, None)?;
                row += 1;
                continue;
            }
            for (c, (col, v)) in g.columns.iter().zip(values).enumerate() {
                let calc = matches!(col.source, Source::Calc);
                let text = value_text(ex, v, col.format.as_deref())?;
                let style = CellStyle {
                    size: 8,
                    bold: false,
                    header: false,
                    lined: true,
                    wrap: !calc,
                    right: matches!(v, Value::Number(_)),
                };
                let a = cell(
                    ex,
                    doc,
                    &styles,
                    row,
                    c as i64 + 1,
                    &text,
                    &style,
                    None,
                    color.clone(),
                )?;
                if let Some(f) = &col.format {
                    ex.set_member(&a, "Формат", Value::from(f.as_str()))?;
                }
            }
            row += 1;
        }
    }
    Ok(())
}

fn value_text(ex: &mut Execution, v: &Value, format: Option<&str>) -> CallResult<String> {
    let empty = match v {
        Value::Null | Value::Undefined => true,
        Value::Date(d) => *d == bsl_prim::BslDate::EMPTY,
        Value::Number(_) => bsl_vm::ops::equal(v, &Value::from(0i64)),
        _ => false,
    };
    if empty {
        return Ok(String::new());
    }
    match format {
        Some(f) => {
            let s = ex.call_global(
                "Формат",
                &mut [Arg::Val(v.clone()), Arg::Val(Value::from(f))],
            )?;
            Ok(ex.present(&s)?.to_string_lossy())
        }
        None => Ok(ex.present(v)?.to_string_lossy()),
    }
}

fn template_text(ex: &mut Execution, t: &FieldTemplate) -> CallResult<String> {
    let mut out = String::new();
    for p in &t.parts {
        match p {
            Part::Text(s) => out.push_str(s),
            Part::SessionDate(f) => {
                let d = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
                let s = ex.call_global(
                    "Формат",
                    &mut [Arg::Val(d), Arg::Val(Value::from(f.as_str()))],
                )?;
                out.push_str(&ex.present(&s)?.to_string_lossy());
            }
        }
    }
    Ok(out)
}

fn enum_value(ty: &str, name: &str) -> CallResult<Value> {
    bsl_stdlib::api::system_enum_value(ty, name).ok_or_else(|| no(&format!("{ty}.{name}")))
}

#[allow(clippy::too_many_arguments)]
fn cell(
    ex: &mut Execution,
    doc: &Value,
    styles: &Value,
    row: i64,
    col: i64,
    text: &str,
    style: &CellStyle,
    border: Option<Value>,
    color: Option<Value>,
) -> CallResult<Value> {
    let a = ex.call_method(
        doc,
        "Область",
        &mut [
            Arg::Val(Value::from(row)),
            Arg::Val(Value::from(col)),
            Arg::Val(Value::from(row)),
            Arg::Val(Value::from(col)),
        ],
        true,
    )?;
    ex.set_member(&a, "Текст", Value::from(text))?;
    let font = ex.construct_by_name(
        "Шрифт",
        &mut [
            Arg::Val(Value::from("Arial")),
            Arg::Val(Value::from(style.size)),
            Arg::Val(Value::Bool(style.bold)),
        ],
    )?;
    ex.set_member(&a, "Шрифт", font)?;
    if style.header {
        let back = ex.get_member(styles, "ReportHeaderBackColor")?;
        ex.set_member(&a, "ЦветФона", back)?;
    }
    if let Some(c) = color {
        ex.set_member(&a, "ЦветТекста", c)?;
    }
    let border = match border {
        Some(b) => Some(b),
        None if style.lined => Some(ex.get_member(styles, "ReportLineColor")?),
        None => None,
    };
    if let Some(b) = border {
        ex.set_member(&a, "ЦветРамки", b)?;
    }
    let placement = if style.wrap {
        "Переносить"
    } else {
        "Авто"
    };
    ex.set_member(
        &a,
        "РазмещениеТекста",
        enum_value("ТипРазмещенияТекстаТабличногоДокумента", placement)?,
    )?;
    ex.set_member(
        &a,
        "ВертикальноеПоложение",
        enum_value("ВертикальноеПоложение", "Верх")?,
    )?;
    let align = if style.right {
        "Право"
    } else {
        "Авто"
    };
    ex.set_member(
        &a,
        "ГоризонтальноеПоложение",
        enum_value("ГоризонтальноеПоложение", align)?,
    )?;
    Ok(a)
}
