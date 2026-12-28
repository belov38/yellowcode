use crate::compose::{enum_name, get, is, items_of, no, text, used};
use crate::field::{Kind, path_of};
use bsl_vm::{CallResult, Execution, Value};
use std::rc::Rc;

pub(crate) type Under = Vec<Rc<str>>;

#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub list: Rc<()>,
    pub top: bool,
    pub cell: Option<Rc<()>>,
    pub apart: bool,
}

pub(crate) struct Item {
    pub item: Value,
    pub used: bool,
    pub under: Under,
    pub place: Place,
}

#[derive(Clone, Debug)]
pub(crate) struct Chosen {
    pub path: String,
    pub title: String,
    pub under: Under,
    pub place: Place,
}

pub(crate) fn flat(ex: &mut Execution, owner: &Value) -> CallResult<Vec<Item>> {
    let mut out = Vec::new();
    let selection = Rc::new(());
    let mut rest: Vec<Item> = crate::compose::elements(ex, owner, "Выбор")?
        .into_iter()
        .rev()
        .map(|item| Item {
            item,
            used: true,
            under: Vec::new(),
            place: Place {
                list: Rc::clone(&selection),
                top: true,
                cell: None,
                apart: false,
            },
        })
        .collect();
    while let Some(mut i) = rest.pop() {
        i.used &= used(ex, &i.item)?;
        if !is(&i.item, "DataCompositionSelectedFieldGroup") {
            if !i.under.is_empty() && is(&i.item, "DataCompositionAutoSelectedField") {
                return Err(no("Авто в группе выбранных полей"));
            }
            out.push(i);
            continue;
        }
        let inner = items_of(ex, &i.item, "Элементы")?;
        let mut cell = None;
        let mut apart = false;
        if i.used {
            let placement = get(ex, &i.item, "Расположение")?;
            match enum_name(&placement) {
                Some("Auto") => {}
                Some("Horizontally") => apart = true,
                Some("Together") => {
                    if !inner
                        .iter()
                        .any(|e| is(e, "DataCompositionSelectedFieldGroup"))
                    {
                        cell = Some(Rc::new(()));
                    }
                }
                other => {
                    return Err(no(&format!(
                        "группа выбранных полей {}",
                        other.unwrap_or_default()
                    )));
                }
            }
        }
        let title = text(ex, &i.item, "Заголовок")?;
        let mut under = i.under;
        if !title.is_empty() {
            under.push(Rc::from(title.as_str()));
        }
        let list = Rc::new(());
        for item in inner.into_iter().rev() {
            rest.push(Item {
                item,
                used: i.used,
                under: under.clone(),
                place: Place {
                    list: Rc::clone(&list),
                    apart,
                    top: false,
                    cell: cell.clone(),
                },
            });
        }
    }
    Ok(out)
}

pub(crate) fn chosen(ex: &mut Execution, owner: &Value) -> CallResult<Vec<Chosen>> {
    let mut out = Vec::new();
    for i in flat(ex, owner)? {
        if i.used && is(&i.item, "DataCompositionSelectedField") {
            out.push(Chosen {
                path: path_of(&get(ex, &i.item, "Поле")?, Kind::Field).unwrap_or_default(),
                title: text(ex, &i.item, "Заголовок")?,
                under: i.under,
                place: i.place,
            });
        }
    }
    Ok(out)
}

#[derive(Debug, PartialEq)]
pub(crate) struct HeadCell {
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub down: usize,
    pub right: usize,
}

pub(crate) fn height<'a>(under: impl Iterator<Item = &'a Under>) -> usize {
    under.map(|u| u.len() + 1).max().unwrap_or(0)
}

pub(crate) fn header(fields: &[(&str, &Under)], rows: usize) -> Vec<HeadCell> {
    let mut out = Vec::new();
    for row in 0..rows {
        let mut col = 0;
        while let Some((title, under)) = fields.get(col) {
            let Some(group) = under.get(row) else {
                if under.len() == row {
                    out.push(HeadCell {
                        row,
                        col,
                        text: (*title).to_string(),
                        down: rows - row - 1,
                        right: 0,
                    });
                }
                col += 1;
                continue;
            };
            let more = fields
                .iter()
                .skip(col + 1)
                .take_while(|(_, u)| u.get(row).is_some_and(|g| Rc::ptr_eq(g, group)))
                .count();
            out.push(HeadCell {
                row,
                col,
                text: group.to_string(),
                down: 0,
                right: more,
            });
            col += more + 1;
        }
    }
    out
}
