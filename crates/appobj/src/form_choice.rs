use crate::Application;
use crate::events::{Event, Owner, Param, run_for};
use crate::model::ObjId;
use bsl_vm::{Arg, CallError, CallResult, Execution, HostError, Lang, Place, Value};
use std::sync::Arc;

const REUSE: (&str, &str) = ("ПовторноеИспользование", "Reuse");

#[derive(Debug)]
pub enum FormChoice {
    Standard,
    Chosen(Option<String>),
}

pub fn choose(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    role: (&str, &str),
    params: &mut dyn FnMut(&mut Execution) -> CallResult<Value>,
) -> CallResult<Option<(FormChoice, Value)>> {
    let def = app.model().obj(obj);
    let event = Event::FormGetProcessing;
    let (ru, en) = event.names();
    let module = app
        .modules()
        .of_object(obj, md_model::ModuleKind::ManagerModule);
    if let Some(why) = not_run(app, obj, module, [ru, en]) {
        let owner = format!("{}Менеджер.{}", def.kind.name(Lang::Ru), def.name);
        return Err(HostError::not_implemented(&owner, &format!("{ru}: {why}")).into());
    }
    let handled = match module {
        Some(m) => {
            let compiled = app
                .modules()
                .compiled_or_fatal(m, ex.lang())
                .map_err(CallError::Exc)?;
            [ru, en].iter().any(|n| compiled.method(n).is_some())
        }
        None => false,
    };
    let subscribed = crate::events::has_subscription(app, def, "Manager", event);
    if !handled && !subscribed {
        return Ok(None);
    }
    let russian = ex.script_variant() == Lang::Ru;
    let word = |w: (&'static str, &'static str)| if russian { w.0 } else { w.1 };
    let params = params(ex)?;
    let selected = Place::temp(Value::Undefined);
    let standard = Place::temp(Value::Bool(true));
    let args = [
        Param::Val(Value::from(if russian { role.0 } else { role.1 })),
        Param::Val(params.clone()),
        Param::Ref(selected.clone()),
        Param::Val(bsl_stdlib::new_structure(vec![(
            word(REUSE),
            Value::Bool(false),
        )])),
        Param::Ref(standard.clone()),
    ];
    if let (true, Some(m)) = (handled, module) {
        let owner = Owner {
            app,
            def,
            module: Some(app.instance_in_call(ex, m).map_err(CallError::Exc)?),
            source: Value::Undefined,
            category: "Manager",
        };
        crate::events::run_module(ex, &owner, event, &args, None)?;
        let left = truth(standard.temp_value(), ru)?;
        standard
            .set(ex, Value::Bool(left))
            .map_err(CallError::Exc)?;
    }
    if subscribed {
        let owner = Owner {
            app,
            def,
            module: None,
            source: crate::managers::of_object(app, ex, obj).map_err(CallError::Exc)?,
            category: "Manager",
        };
        run_for(ex, &owner, event, &args, None)?;
    }
    if truth(standard.temp_value(), ru)? {
        return Ok(Some((FormChoice::Standard, params)));
    }
    let form = match selected.temp_value() {
        Some(Value::String(s)) => {
            let s = s.to_string_lossy();
            Some(if s.contains('.') {
                s
            } else {
                format!("{}.{}.Форма.{s}", def.kind.name(Lang::Ru), def.name)
            })
        }
        Some(v) if crate::meta::is_metadata_object(&v) => {
            match ex.call_method(&v, "ПолноеИмя", &mut [] as &mut [Arg], true) {
                Ok(Value::String(s)) => Some(s.to_string_lossy()),
                Ok(_) => None,
                Err(e) => return Err(CallError::Exc(e)),
            }
        }
        _ => None,
    };
    Ok(Some((FormChoice::Chosen(form), params)))
}

fn not_run(
    app: &Application,
    obj: ObjId,
    module: Option<bsl_vm::ModuleRef>,
    names: [&str; 2],
) -> Option<String> {
    let def = app.model().obj(obj);
    let path = bsl_prim::fold_name(&format!(
        "{}.{}.ManagerModule",
        def.kind.md_kind().as_str(),
        def.name
    ));
    let names = names.map(bsl_prim::fold_name);
    let extensions = &app.options().extensions;
    extensions.iter().enumerate().find_map(|(i, e)| {
        if module.is_some_and(|m| app.modules().layer_runs(i, m)) {
            return None;
        }
        e.intercepts
            .iter()
            .find(|x| {
                bsl_prim::fold_name(&x.module) == path
                    && names.contains(&bsl_prim::fold_name(&x.target))
            })
            .map(|x| {
                format!(
                    "расширение «{}» перехватывает обработчик ({})",
                    e.name, x.annotation
                )
            })
    })
}

fn truth(v: Option<Value>, event: &str) -> CallResult<bool> {
    match v {
        Some(Value::Bool(b)) => Ok(b),
        Some(Value::Number(n)) => Ok(!n.is_zero()),
        None | Some(Value::Undefined) => Ok(false),
        Some(_) => Err(HostError::not_implemented(event, "СтандартнаяОбработка не булево").into()),
    }
}
