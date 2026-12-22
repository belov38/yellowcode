use bsl_vm::Value;

const T_KEY_AND_VALUE: &str = "850AFA6F-5244-482F-9729-D78EC65FF607";
const T_STRING: &str = "9B6ABF8B-0173-48E5-B0A0-83B21FCF63C5";
const T_NUMBER: &str = "B0BE78F2-0EE6-4D31-A3BB-77DD32BA5BEC";
const T_BOOL: &str = "5D4125AD-F6E7-4313-BE32-F71D0AB60915";
const T_DATE: &str = "AAE38C48-A877-411C-A6D3-FBAA1F83C4BD";
const T_NULL: &str = "AF40A278-63BC-478E-91A8-19E0D16B10B5";
const T_UUID: &str = "FC01B5DF-97FE-449B-83D4-218A090E681E";
const T_STRUCTURE: &str = "4238019D-7E49-4FC9-91DB-B6B951D5CF8E";
const T_MAP: &str = "3D48FEAE-A9C6-4C5A-A099-9EB6477630C6";
const T_ARRAY: &str = "51E7A0D2-530B-11D4-B98A-008048DA3034";

const MAX_DEPTH: usize = 64;

type Res<T> = Result<T, String>;

fn unobserved(what: &str) -> String {
    format!("ОтправитьУведомление: {what} (не наблюдалось)")
}

pub type TypeName<'a> = &'a dyn Fn(&Value) -> String;

pub fn notification_json(key: &str, data: &Value, ty: TypeName) -> Res<String> {
    let mut out = String::new();
    out.push_str("{\"Value\":{\"#Value\":\"");
    out.push_str(T_KEY_AND_VALUE);
    out.push_str("\",\"Value\":{\"#Key\":\"");
    out.push_str(T_STRING);
    out.push_str("\",\"Key\":");
    string(&mut out, key)?;
    out.push(',');
    member(&mut out, "Value", data, 0, ty)?;
    out.push_str("}}}");
    Ok(out)
}

fn member(out: &mut String, name: &str, v: &Value, depth: usize, ty: TypeName) -> Res<()> {
    if depth > MAX_DEPTH {
        return Err(unobserved("данные такой вложенности"));
    }
    if matches!(v, Value::Undefined) {
        out.push_str(&format!("\"{name}\":undefined"));
        return Ok(());
    }
    let mut body = String::new();
    let t = value(&mut body, v, depth, ty)?;
    out.push_str(&format!("\"#{name}\":\"{t}\",\"{name}\":"));
    out.push_str(&body);
    Ok(())
}

fn value(out: &mut String, v: &Value, depth: usize, ty: TypeName) -> Res<&'static str> {
    match v {
        Value::String(s) => {
            string(out, &text(s)?)?;
            return Ok(T_STRING);
        }
        Value::Number(n) => {
            number(out, n)?;
            return Ok(T_NUMBER);
        }
        Value::Bool(b) => {
            out.push_str(if *b { "true" } else { "false" });
            return Ok(T_BOOL);
        }
        Value::Date(d) => {
            out.push('"');
            out.push_str(&d.to_xml_string());
            out.push('"');
            return Ok(T_DATE);
        }
        Value::Null => {
            out.push_str("\"\"");
            return Ok(T_NULL);
        }
        _ => {}
    }
    if let Some(b) = bsl_stdlib::values::uuid_bytes(v) {
        out.push('"');
        out.push_str(&bsl_stdlib::values::uuid_string(&b));
        out.push('"');
        return Ok(T_UUID);
    }
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        if bsl_stdlib::is_fixed_structure(v) {
            return Err(unobserved("ФиксированнаяСтруктура в данных"));
        }
        if fields.is_empty() {
            out.push_str("{}");
            return Ok(T_STRUCTURE);
        }
        out.push_str("{\"Property\":[");
        for (i, (k, x)) in fields.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            string(out, k)?;
            out.push(',');
            member(out, "Value", x, depth + 1, ty)?;
            out.push('}');
        }
        out.push_str("]}");
        return Ok(T_STRUCTURE);
    }
    if let Some(pairs) = bsl_stdlib::map_pairs(v) {
        if bsl_stdlib::is_fixed_map(v) {
            return Err(unobserved("ФиксированноеСоответствие в данных"));
        }
        if pairs.is_empty() {
            out.push_str("{}");
            return Ok(T_MAP);
        }
        out.push_str("{\"pair\":[");
        for (i, (k, x)) in pairs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            if matches!(k, Value::Undefined) {
                return Err(unobserved("ключ соответствия Неопределено"));
            }
            out.push('{');
            member(out, "Key", k, depth + 1, ty)?;
            out.push(',');
            member(out, "Value", x, depth + 1, ty)?;
            out.push('}');
        }
        out.push_str("]}");
        return Ok(T_MAP);
    }
    if let Some(items) = bsl_stdlib::array_items(v) {
        if bsl_stdlib::is_fixed_array(v) {
            return Err(unobserved("ФиксированныйМассив в данных"));
        }
        if items.is_empty() {
            out.push_str("{}");
            return Ok(T_ARRAY);
        }
        let mut values = String::new();
        for (i, x) in items.iter().enumerate() {
            let Value::String(s) = x else {
                return Err(unobserved("элемент массива не строкой"));
            };
            if i > 0 {
                values.push(',');
            }
            string(&mut values, &text(s)?)?;
        }
        let types = vec![format!("\"{T_STRING}\""); items.len()].join(",");
        out.push_str(&format!("{{\"#Value\":[{types}],\"Value\":[{values}]}}"));
        return Ok(T_ARRAY);
    }
    Err(unobserved(&format!("значение типа {} в данных", ty(v))))
}

fn number(out: &mut String, n: &bsl_prim::Number) -> Res<()> {
    let text = n.to_xml_string();
    if !n.is_integer() {
        out.push('"');
        out.push_str(&text);
        out.push('"');
        return Ok(());
    }
    match n.to_i64() {
        Some(i) if i.unsigned_abs() < 1_000_000_000 => out.push_str(&text),
        _ => {
            out.push('"');
            out.push_str(&text);
            out.push('"');
        }
    }
    Ok(())
}

pub(super) fn text(s: &bsl_prim::Str) -> Res<String> {
    String::from_utf16(s.units()).map_err(|_| unobserved("непарный суррогат в строке"))
}

fn string(out: &mut String, s: &str) -> Res<()> {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                return Err(unobserved(&format!(
                    "управляющий символ U+{:04X} в строке",
                    c as u32
                )));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(())
}
