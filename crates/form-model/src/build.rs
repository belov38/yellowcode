use mdconf::{Configuration, DateFractions};

use crate::{DateParts, FormDesc, ModelError, Resolved, TypeDesc, TypeResolver, parse_form_xml};

pub type BuiltForm = (FormDesc, Vec<(String, Vec<u8>)>);

pub fn from_configuration(
    cfg: &Configuration,
    id: brace::Guid,
) -> Result<Option<BuiltForm>, ModelError> {
    let Some((text, pictures, _deferred)) = mdconf::forms::form_xml(cfg, id) else {
        return Ok(None);
    };
    Ok(Some((
        parse_form_xml(text.trim_start_matches('\u{feff}'))?,
        pictures,
    )))
}

pub fn type_desc(t: &mdconf::TypeDescription) -> TypeDesc {
    TypeDesc {
        types: t.types.iter().map(|r| r.name.to_string()).collect(),
        string_len: t.string.map(|s| s.length),
        number: t.number.map(|n| (n.digits, n.fraction)),
        date: t.date.map(|d| match d {
            DateFractions::Date => DateParts::Date,
            DateFractions::Time => DateParts::Time,
            DateFractions::DateTime => DateParts::DateTime,
        }),
    }
}

pub struct MdResolver<'a> {
    pub cfg: &'a Configuration,
}

impl TypeResolver for MdResolver<'_> {
    fn resolve(&self, owner: &str, path: &[&str]) -> Option<Resolved> {
        let request = crate::ResolverOwner::parse(owner, path)?;
        let object = self.cfg.find(request.kind, request.name)?;
        if let ["RegisterRecords", register, field] = path {
            let mdconf::Value::RefList(refs) = object.prop("RegisterRecords")? else {
                return None;
            };
            let full = refs
                .iter()
                .find(|r| r.name.split_once('.').is_some_and(|(_, n)| n == *register))?;
            let kind = match full.name.split_once('.')?.0 {
                "AccumulationRegister" => mdconf::MdKind::AccumulationRegister,
                "InformationRegister" => mdconf::MdKind::InformationRegister,
                _ => return None,
            };
            let r = self.cfg.find(kind, register)?;
            return crate::resolver::record_set_field(r, field)
                .map(crate::ResolvedView::into_owned);
        }
        request
            .resolve_selected(object, path)
            .map(crate::ResolvedView::into_owned)
    }
}
