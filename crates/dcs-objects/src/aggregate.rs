use crate::compose::{fold, no};
use bsl_prim::Number;
use bsl_vm::{CallResult, Execution, Value};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Agg {
    Sum,
    Count,
    CountDistinct,
    Avg,
    Min,
    Max,
}

pub(crate) fn parse(expr: &str) -> Option<(Agg, String)> {
    let (name, rest) = expr.trim().split_once('(')?;
    let inner = rest.trim_end().strip_suffix(')')?.trim();
    let agg = match fold(name.trim()).as_str() {
        n if n == fold("Сумма") || n == fold("Sum") => Agg::Sum,
        n if n == fold("Количество") || n == fold("Count") => Agg::Count,
        n if n == fold("Среднее") || n == fold("Avg") => Agg::Avg,
        n if n == fold("Минимум") || n == fold("Min") => Agg::Min,
        n if n == fold("Максимум") || n == fold("Max") => Agg::Max,
        _ => return None,
    };
    let (agg, arg) = match inner.split_once(char::is_whitespace) {
        Some((w, a))
            if agg == Agg::Count
                && (fold(w) == fold("Различные") || fold(w) == fold("Distinct")) =>
        {
            (Agg::CountDistinct, a.trim())
        }
        _ => (agg, inner),
    };
    let field = !arg.is_empty()
        && arg.split('.').all(|w| {
            !w.is_empty()
                && w.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !w.chars().next().is_some_and(|c| c.is_ascii_digit())
        });
    field.then(|| (agg, arg.to_string()))
}

#[derive(Clone, Debug)]
pub(crate) struct Acc {
    agg: Agg,
    val: Option<Value>,
    count: u64,
    sum: Number,
    set: Vec<Value>,
}

impl Acc {
    pub(crate) fn new(agg: Agg) -> Self {
        Acc {
            agg,
            val: None,
            count: 0,
            sum: Number::from(0),
            set: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, ex: &mut Execution, v: &Value) -> CallResult<()> {
        if matches!(v, Value::Null) {
            return Ok(());
        }
        match self.agg {
            Agg::Sum => {
                if let Value::Number(n) = v {
                    self.val = Some(Value::Number(match &self.val {
                        Some(Value::Number(s)) => s.add(n),
                        _ => n.clone(),
                    }));
                }
            }
            Agg::Count => self.count += 1,
            Agg::CountDistinct => {
                let mut seen = false;
                for s in &self.set {
                    if same(ex, s, v)? {
                        seen = true;
                        break;
                    }
                }
                if !seen {
                    self.set.push(v.clone());
                }
            }
            Agg::Avg => {
                let Value::Number(n) = v else {
                    return Err(no("ресурс Среднее не по числу"));
                };
                self.sum = self.sum.add(n);
                self.count += 1;
            }
            Agg::Min | Agg::Max => {
                let replace = match &self.val {
                    None => true,
                    Some(cur) => {
                        let ord = order(ex, v, cur)?;
                        if self.agg == Agg::Max {
                            ord == Ordering::Greater
                        } else {
                            ord == Ordering::Less
                        }
                    }
                };
                if replace {
                    self.val = Some(v.clone());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn value(&self) -> CallResult<Value> {
        Ok(match self.agg {
            Agg::Sum | Agg::Min | Agg::Max => self.val.clone().unwrap_or(Value::Null),
            Agg::Count => Value::Number(Number::from(self.count)),
            Agg::CountDistinct => Value::Number(Number::from(self.set.len() as u64)),
            Agg::Avg => {
                if self.count == 0 {
                    Value::Null
                } else {
                    let n = self
                        .sum
                        .div(&Number::from(self.count))
                        .map_err(|_| no("ресурс Среднее"))?;
                    Value::Number(n)
                }
            }
        })
    }
}

fn rank(v: &Value) -> u8 {
    match v {
        Value::Null => 0,
        Value::Undefined => 1,
        Value::Bool(_) => 2,
        Value::Number(_) => 3,
        Value::Date(_) => 4,
        Value::String(_) => 5,
        Value::Type(_) | Value::Object(_) => 6,
    }
}

pub(crate) fn string_key(ex: &mut Execution, s: &bsl_prim::Str) -> Vec<u8> {
    ex.env().collation().sort_key_for_sorting(s.units())
}

fn same(ex: &mut Execution, a: &Value, b: &Value) -> CallResult<bool> {
    Ok(match (a, b) {
        (Value::String(x), Value::String(y)) => string_key(ex, x) == string_key(ex, y),
        (Value::Bool(_), Value::Number(_)) | (Value::Number(_), Value::Bool(_)) => false,
        _ => bsl_vm::ops::equal(a, b),
    })
}

fn order(ex: &mut Execution, a: &Value, b: &Value) -> CallResult<Ordering> {
    let (ra, rb) = (rank(a), rank(b));
    if ra != rb {
        return Ok(ra.cmp(&rb));
    }
    Ok(match (a, b) {
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Number(x), Value::Number(y)) => x.cmp(y),
        (Value::Date(x), Value::Date(y)) => x.cmp(y),
        (Value::String(x), Value::String(y)) => string_key(ex, x).cmp(&string_key(ex, y)),
        (Value::Undefined, Value::Undefined) => Ordering::Equal,
        _ if bsl_vm::ops::equal(a, b) => Ordering::Equal,
        _ => return Err(no("ресурс Минимум или Максимум по разным ссылкам")),
    })
}
