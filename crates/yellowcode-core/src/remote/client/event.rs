use bsl_prim::Number;
use bsl_prim::Str;
use bsl_vm::{Arg, Place, Value as VmValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Param {
    Item,
    Page,
    Text,
    Undefined,
    True,
    False,
    Zero,
    Values,
    Row,
    Drag,
}

pub(super) fn params_of(en: Option<&str>) -> Option<&'static [Param]> {
    use Param::*;
    Some(match en? {
        "OnChange"
        | "OnActivateRow"
        | "OnActivateCell"
        | "OnActivateField"
        | "AfterDeleteRow"
        | "OnActivate"
        | "OnSelectedRowsSetChange" => &[Item],
        "OnCurrentPageChange" => &[Item, Page],
        "TextEditEnd" => &[Item, Text, Undefined, Undefined, True],
        "AutoComplete" => &[Item, Text, Undefined, Undefined, Zero, True],
        "Opening" | "Clearing" | "StartListChoice" | "OnClick" => &[Item, True],
        "StartChoice" => &[Item, Undefined, True],
        "Tuning" => &[Item, Zero, True],
        "OnStartEdit" | "OnEditEnd" => &[Item, False, False],
        "BeforeEditEnd" => &[Item, False, False, False],
        "BeforeDeleteRow" => &[Item, False],
        "BeforeAddRow" => &[Item, False, False, Undefined, False],
        "MultipleValuesAdd" => &[Item, Values, True],
        "ValueChoice" => &[Item, Row, True],
        "Selection" => &[Item, Row, Undefined, True],
        "DragCheck" | "Drag" => &[Item, Drag, True, Undefined, Undefined],
        _ => return None,
    })
}

pub(super) fn args_of(
    en: Option<&str>,
    count: usize,
    item: &dyn Fn(Option<i64>) -> VmValue,
    page: Option<i64>,
    text: Option<&str>,
    row: &VmValue,
) -> Result<Vec<Arg>, String> {
    let params = match params_of(en) {
        Some(p) => p,
        None if count <= 1 => &[Param::Item][..],
        None => {
            return Err(format!(
                "the parameters of the event {} are not known to this client (not implemented)",
                en.unwrap_or("of an id the client does not know")
            ));
        }
    };
    if count > params.len() {
        return Err(format!(
            "the handler takes {count} parameters, the event gives {}",
            params.len()
        ));
    }
    Ok(params
        .iter()
        .take(count)
        .map(|p| {
            Arg::Place(Place::temp(match p {
                Param::Item => item(None),
                Param::Page => item(page),
                Param::Text => VmValue::String(Str::from(text.unwrap_or_default())),
                Param::Undefined | Param::Drag => VmValue::Undefined,
                Param::True => VmValue::Bool(true),
                Param::False => VmValue::Bool(false),
                Param::Zero => VmValue::Number(Number::from_i64(0)),
                Param::Values => bsl_stdlib::new_array(vec![VmValue::String(Str::from(
                    text.unwrap_or_default(),
                ))]),
                Param::Row => row.clone(),
            }))
        })
        .collect())
}

pub(super) fn set_state(run: &mut onec_client::FormRun, p: &onec_client::EventPlan) {
    let Some((item, _)) = &p.item else {
        return;
    };
    if let Some((_, page)) = &p.page {
        let cur = run.current_mut();
        match cur.pages.iter_mut().find(|(g, _)| g == item) {
            Some(e) => e.1 = page.clone(),
            None => cur.pages.push((*item, page.clone())),
        }
        return;
    }
    if let Some(column) = &p.column {
        let t = run.current_mut().table_mut(*item);
        if t.row.is_some() {
            t.column = Some(column.clone());
        }
        return;
    }
    let mut up = run.item(*item).and_then(|i| i.parent);
    while let Some(id) = up {
        let Some(a) = run.item(id) else { return };
        if a.tag == "table" {
            let name = run.item(*item).map(|i| i.name.clone());
            let t = run.current_mut().table_mut(id);
            if t.row.is_some() {
                t.column = name;
            }
            return;
        }
        up = a.parent;
    }
}
