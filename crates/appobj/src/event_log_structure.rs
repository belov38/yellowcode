use crate::event_log_read::{Reader, escaped};
use bsl_vm::Value;
use platform_catalog::catalog;

fn names(event: &str, code: Option<i64>) -> &'static [&'static str] {
    match event {
        "_$Session$_.Authentication" | "_$Session$_.AuthenticationError" => {
            &["Name", "AuthenticationMethod"]
        }
        "_$Access$_.AccessDenied" => &["Right"],
        "_$InfoBase$_.EventLogSettingsUpdate" => &["EventName", "EventIsLogged"],
        "_$InfoBase$_.ParametersUpdate" if code == Some(2) => &["UserPasswordMinLength"],
        "_$User$_.Delete" => &["Name"],
        "_$User$_.New" | "_$User$_.Update" => &[
            "OSAuthentication",
            "StandardAuthentication",
            "CannotChangePassword",
            "Name",
            "Language",
            "PasswordChanged",
            "PasswordIsSet",
            "ShowInList",
            "FullName",
            "OSUser",
            "RunMode",
            "Roles",
            "OpenIDAuthentication",
            "UnsafeOperationProtection",
            "SecondAuthenticationFactorSettings",
            "SecondAuthenticationFactorSettingsProcessing",
            "CannotRecoveryPassword",
            "Email",
            "OpenIDConnectAuthentication",
            "AccessTokenAuthentication",
            "UserMatchingKeys",
            "PasswordPolicyName",
            "PasswordSettingDate",
            "PasswordHashAlgorithmType",
            "QRCodeAuthentication",
            "PasswordDoesNotSatisfyRequirements",
            "EmailAuthentication",
        ],
        _ => &[],
    }
}

pub(crate) struct Structure {
    pub(crate) value: Value,
    pub(crate) file: String,
}

pub(crate) fn read(reader: &Reader<'_>, event: &str, n: &brace::Node) -> Option<Structure> {
    if n.at(0).and_then(brace::Node::text) != Some("P") {
        return None;
    }
    let kept = n.at(1)?.as_list()?;
    let (code, kept) = match kept.split_first() {
        Some((code, values)) if code.as_list().is_none() => (code.as_i64(), values),
        _ => (None, kept),
    };
    let names = names(event, code);
    if names.is_empty() || kept.len() != names.len() {
        return None;
    }
    let (mut fields, mut file) = (Vec::new(), String::from("\t\t<v8e:Data>\r\n"));
    for (name, n) in names.iter().zip(kept) {
        let (value, text) = field(reader, name, n)?;
        let ty = match &value {
            _ if !event.starts_with("_$InfoBase$_") => "",
            Value::Bool(_) => " xsi:type=\"xs:boolean\"",
            Value::Number(_) => " xsi:type=\"xs:decimal\"",
            _ => " xsi:type=\"xs:string\"",
        };
        if text.is_empty() {
            file.push_str(&format!("\t\t\t<v8e:{name}{ty}/>\r\n"));
        } else {
            file.push_str(&format!("\t\t\t<v8e:{name}{ty}>{text}</v8e:{name}>\r\n"));
        }
        fields.push((*name, value));
    }
    file.push_str("\t\t</v8e:Data>\r\n");
    Some(Structure {
        value: bsl_stdlib::new_structure(fields),
        file,
    })
}

fn field(reader: &Reader<'_>, name: &str, n: &brace::Node) -> Option<(Value, String)> {
    let body = n.at(1)?;
    Some(match n.at(0).and_then(brace::Node::text)? {
        "B" => {
            let b = body.as_i64()? != 0;
            (Value::Bool(b), b.to_string())
        }
        "S" => {
            let s = body.text()?;
            (Value::from(s), escaped(&english(name, s)?))
        }
        "N" => {
            let t = body.text()?;
            (Value::Number(bsl_prim::Number::parse(t)?), t.to_string())
        }
        "D" => {
            let d = crate::event_log_read::date_kept(body.text()?)?;
            let p = d.parts();
            let text = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                p.year, p.month, p.day, p.hour, p.minute, p.second
            );
            (Value::Date(d), text)
        }
        "O" => {
            let (ru, en) = object(reader, body)?;
            (Value::from(ru.as_str()), escaped(&en))
        }
        "A" => {
            let items = body.as_list()?.get(1..)?;
            if name != "Roles" && !items.is_empty() {
                return None;
            }
            let (mut values, mut text) = (Vec::new(), String::new());
            for i in items {
                let (ru, en) = object(reader, i.at(1)?)?;
                values.push(Value::from(ru.as_str()));
                text.push_str(&format!(
                    "\r\n\t\t\t\t<v8e:Item>{}</v8e:Item>",
                    escaped(&en)
                ));
            }
            if !text.is_empty() {
                text.push_str("\r\n\t\t\t");
            }
            (bsl_stdlib::new_array(values), text)
        }
        _ => return None,
    })
}

fn object(reader: &Reader<'_>, n: &brace::Node) -> Option<(String, String)> {
    let id = brace::Guid::parse(n.at(2).and_then(brace::Node::text)?)?;
    if id.as_bytes() == &[0; 16] {
        return Some((String::new(), String::new()));
    }
    reader.object_names(id)
}

fn english(name: &str, value: &str) -> Option<String> {
    let en = match name {
        "Right" if value == "УправлениеИтогами" => value,
        "Right" => crate::access_right::known_right(value).unwrap_or(value),
        "RunMode" => {
            let v = bsl_stdlib::enums::enum_value(catalog().find_type("ClientRunMode")?, value)?;
            bsl_stdlib::enums::as_enum_value(&v)?.name_en()
        }
        "SecondAuthenticationFactorSettingsProcessing" => match value {
            "НеИспользовать" => "DontUse",
            _ => return None,
        },
        _ => value,
    };
    Some(en.to_string())
}
