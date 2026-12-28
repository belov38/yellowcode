use bsl_vm::{Arg, Exception, Execution, Value};

pub(crate) fn used(items: &[form_model::Item], attr: &str) -> Vec<String> {
    fn walk(items: &[form_model::Item], attr: &str, out: &mut Vec<String>) {
        for it in items {
            if let Some(rest) = it
                .props
                .data_path
                .as_deref()
                .and_then(|p| p.strip_prefix(attr))
                .and_then(|r| r.strip_prefix('.'))
            {
                let name = rest.split('.').next().unwrap_or(rest).to_string();
                if !out
                    .iter()
                    .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
                {
                    out.push(name);
                }
            }
            walk(&it.children, attr, out);
        }
    }
    let mut out = Vec::new();
    walk(items, attr, &mut out);
    out
}

pub(crate) fn used_in(items: &[form_model::Item], attr: &str, text: &str) -> Vec<String> {
    let mut out = used(items, attr);
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    let Some(a) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(attr))
    else {
        return out;
    };
    let fields = a
        .children()
        .filter(|c| c.tag_name().name() == "UseAlways")
        .flat_map(|u| u.children().filter(|c| c.tag_name().name() == "Field"))
        .filter_map(|c| c.text());
    for f in fields {
        let f = f.trim();
        let rest = f
            .strip_prefix(attr)
            .and_then(|r| r.strip_prefix('.'))
            .unwrap_or(f);
        let name = rest.split('.').next().unwrap_or(rest).to_string();
        if !out
            .iter()
            .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
        {
            out.push(name);
        }
    }
    out
}

pub(crate) struct Closed {
    closed: Vec<String>,
    open: Vec<String>,
}

impl Closed {
    pub(crate) fn of(ex: &mut Execution, object: &Value) -> Result<Option<Closed>, Exception> {
        let Value::Object(set) = object else {
            return Ok(None);
        };
        if object.type_id() != crate::names::type_id("КонстантыНабор") {
            return Ok(None);
        }
        let metadata = ex.global_property("Метаданные")?;
        let described = ex.get_member(&metadata, "Константы")?;
        let (mut open, mut closed) = (Vec::new(), Vec::new());
        for name in crate::data::property_names(ex, set)? {
            let constant = ex.get_member(&described, &name)?;
            if crate::interactive_rights::given(ex, &constant, "Редактирование")? {
                open.push(name);
            } else {
                closed.push(name);
            }
        }
        Ok((!closed.is_empty()).then_some(Closed { closed, open }))
    }

    pub(crate) fn any_written(&self) -> bool {
        !self.open.is_empty()
    }

    pub(crate) fn write(&self, ex: &mut Execution, object: &Value) -> Result<Value, Exception> {
        if self.open.is_empty() {
            return Ok(Value::Undefined);
        }
        let manager = ex.global_property("Константы")?;
        let set_of = |ex: &mut Execution, names: &[String]| {
            let list = Value::from(names.join(",").as_str());
            ex.call_method(&manager, "СоздатьНабор", &mut [Arg::Val(list)], true)
        };
        let written = set_of(ex, &self.open)?;
        for name in &self.open {
            let value = ex.get_member(object, name)?;
            ex.set_member(&written, name, value)?;
        }
        ex.call_method(&written, "Записать", &mut [], false)?;
        let stored = set_of(ex, &self.closed)?;
        ex.call_method(&stored, "Прочитать", &mut [], false)?;
        for name in &self.closed {
            let value = ex.get_member(&stored, name)?;
            ex.set_member(object, name, value)?;
        }
        Ok(Value::Undefined)
    }

    pub(crate) fn show(
        &self,
        ex: &mut Execution,
        object: &Value,
        data: &Value,
    ) -> Result<(), Exception> {
        for name in &self.closed {
            let value = ex.get_member(object, name)?;
            ex.set_member(data, name, value)?;
        }
        Ok(())
    }
}
