use onec_client::{FormRun, FormTarget, Session, Structure, Value};

pub(crate) fn nav_target(
    session: &mut Session,
    run: &FormRun,
    title: &str,
) -> Result<(FormTarget, Vec<(String, Value)>), String> {
    let commands = run.nav_commands().to_vec();
    if commands.is_empty() {
        return Err("the form has no command of its navigation panel".into());
    }
    let mut chosen = None;
    for c in &commands {
        let d = session
            .command_description(&c.command)
            .map_err(|e| e.to_string())?;
        if d.text == title {
            if chosen.is_some() {
                return Err(format!(
                    "two commands of the navigation panel named {title:?} (not observed)"
                ));
            }
            chosen = Some(c.clone());
        }
    }
    let c = chosen
        .ok_or_else(|| format!("no command {title:?} in the navigation panel of the form"))?;
    let form = session
        .command_form(&c.command)
        .map_err(|e| e.to_string())?;
    session
        .command_description(&c.command)
        .map_err(|e| e.to_string())?;
    let refuse = |what: &str| {
        Err(format!(
            "the command {title:?} of the navigation panel: {what} is not implemented in the replica"
        ))
    };
    let Some(param) = form.param.as_deref().filter(|_| form.list_filter) else {
        return refuse("a form that does not filter a list by one parameter");
    };
    if !c
        .prop_name
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case("ОБЪЕКТ.REF"))
    {
        return refuse("a parameter that is not the reference of the object of the form");
    }
    let Some(reference) = run.main_reference().filter(|r| !r.is_empty()) else {
        return refuse("a form without the reference of its object");
    };
    let mut filter = Structure::new();
    filter
        .insert(param, Value::Ref(reference))
        .map_err(|e| e.to_string())?;
    Ok((
        FormTarget::Form(form.form_id),
        vec![("Отбор".to_string(), Value::Structure(filter))],
    ))
}
