use bsl_vm::{Exception, Execution, HostError, SharedObject, SharedValue, Value};
use std::sync::Arc;

const MAX_DEPTH: usize = 64;

pub(crate) fn shared_copy(ex: &mut Execution, v: &Value) -> Result<Option<SharedValue>, Exception> {
    if let Some(s) = SharedValue::from_value_in(ex, v)? {
        return Ok(Some(s));
    }
    Ok(node(ex, v, 0, false)?.map(|n| SharedValue::Object(Arc::new(n))))
}

pub(crate) fn kept_copy(ex: &mut Execution, v: &Value) -> Result<Option<SharedValue>, Exception> {
    Ok(node(ex, v, 0, true)?.map(|n| SharedValue::Object(Arc::new(n))))
}

enum Node {
    Value(SharedValue),
    Module(String),
    Stored(SharedValue),
    Array {
        fixed: bool,
        items: Vec<Node>,
    },
    Structure {
        fixed: bool,
        fields: Vec<(String, Node)>,
    },
    Map {
        fixed: bool,
        pairs: Vec<(Node, Node)>,
    },
}

fn node(
    ex: &mut Execution,
    v: &Value,
    depth: usize,
    modules: bool,
) -> Result<Option<Node>, Exception> {
    ex.charge(1)?;
    if depth > MAX_DEPTH {
        return Ok(None);
    }
    if let Some(items) = bsl_stdlib::array_items(v) {
        let fixed = bsl_stdlib::is_fixed_array(v);
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            let Some(n) = node(ex, item, depth + 1, modules)? else {
                return Ok(None);
            };
            out.push(n);
        }
        return Ok(Some(Node::Array { fixed, items: out }));
    }
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        let fixed = bsl_stdlib::is_fixed_structure(v);
        let mut out = Vec::with_capacity(fields.len());
        for (name, value) in fields {
            let Some(n) = node(ex, &value, depth + 1, modules)? else {
                return Ok(None);
            };
            out.push((name, n));
        }
        return Ok(Some(Node::Structure { fixed, fields: out }));
    }
    if let Some(pairs) = bsl_stdlib::map_pairs(v) {
        let fixed = bsl_stdlib::is_fixed_map(v);
        let mut out = Vec::with_capacity(pairs.len());
        for (key, value) in pairs {
            let (Some(k), Some(n)) = (
                node(ex, &key, depth + 1, modules)?,
                node(ex, &value, depth + 1, modules)?,
            ) else {
                return Ok(None);
            };
            out.push((k, n));
        }
        return Ok(Some(Node::Map { fixed, pairs: out }));
    }
    if modules
        && let Some(name) = bsl_vm::common_module_name(v)
        && is_common_module(&name)
    {
        return Ok(Some(Node::Module(name)));
    }
    leaf(ex, v, modules)
}

fn is_common_module(name: &str) -> bool {
    name.strip_prefix("ОбщийМодуль.")
        .and_then(|n| n.strip_suffix(".Модуль"))
        .is_some_and(|n| !n.is_empty() && !n.contains('.'))
}

fn leaf(ex: &mut Execution, v: &Value, kept: bool) -> Result<Option<Node>, Exception> {
    if let Some(s) = SharedValue::from_value_in(ex, v)? {
        return Ok(Some(Node::Value(s)));
    }
    let Value::Object(o) = v else {
        return Ok(None);
    };
    if let Some(s) = o.to_shared() {
        return Ok(Some(Node::Value(s)));
    }
    if kept {
        return Ok(None);
    }
    let stored = match bsl_stdlib::new_value_storage(ex, v, None) {
        Ok(s) => s,
        Err(Exception::Catchable(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(SharedValue::from_value_in(ex, &stored)?.map(Node::Stored))
}

impl Node {
    fn value(&self, ex: &mut Execution) -> Result<Value, Exception> {
        ex.charge(1)?;
        Ok(match self {
            Node::Value(s) => s.to_value(ex)?,
            Node::Module(name) => {
                let module = ex.runtime().app().module_ref(name);
                match module {
                    Some(m) => ex.module_value(m)?,
                    None => {
                        return Err(ex.error(HostError::not_implemented(
                            "Глобальный контекст",
                            &format!("ПолучитьИзВременногоХранилища: модуль {name} не найден"),
                        )));
                    }
                }
            }
            Node::Stored(s) => {
                let storage = s.to_value(ex)?;
                ex.call_method(&storage, "Получить", &mut [], true)?
            }
            Node::Array { fixed, items } => {
                let mut out = Vec::with_capacity(items.len());
                for n in items {
                    out.push(n.value(ex)?);
                }
                if *fixed {
                    bsl_stdlib::new_fixed_array_of(out)
                } else {
                    bsl_stdlib::new_array(out)
                }
            }
            Node::Structure { fixed, fields } => {
                let mut out = Vec::with_capacity(fields.len());
                for (name, n) in fields {
                    out.push((name.as_str(), n.value(ex)?));
                }
                if *fixed {
                    bsl_stdlib::new_fixed_structure_of(out)
                } else {
                    bsl_stdlib::new_structure(out)
                }
            }
            Node::Map { fixed, pairs } => {
                let mut out = Vec::with_capacity(pairs.len());
                for (k, n) in pairs {
                    out.push((k.value(ex)?, n.value(ex)?));
                }
                if *fixed {
                    bsl_stdlib::new_fixed_map(ex, out)
                } else {
                    bsl_stdlib::new_map_of(ex, out)
                }
            }
        })
    }
}

impl SharedObject for Node {
    fn to_value(&self, ex: &mut Execution) -> Result<Value, Exception> {
        self.value(ex)
    }
}
