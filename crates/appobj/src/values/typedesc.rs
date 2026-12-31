use crate::Application;
use crate::model::{ObjKind, TypeAtom, TypeSet};
use crate::types::Category;
use bsl_stdlib::typedesc::{
    AllowedLength, AllowedSign, BinaryQualifiers, DateParts, DateQualifiers, NumberQualifiers,
    Quals, StringQualifiers, TypeDescription, new_type_description,
};
use bsl_vm::{CallError, CallResult, Execution, HostError, TypeId, Value};

fn unsupported() -> HostError {
    crate::meta::not_implemented("Тип")
}

pub(crate) fn from_metadata(
    app: &Application,
    ex: &mut Execution,
    td: &md_model::TypeDescription,
) -> CallResult<Value> {
    Ok(new_type_description(metadata_description(app, ex, td)?))
}

pub(crate) fn metadata_description(
    app: &Application,
    ex: &mut Execution,
    td: &md_model::TypeDescription,
) -> CallResult<TypeDescription> {
    let model = app.model();
    let lookup = |id| {
        model.objects.iter().find_map(|o| {
            o.generated
                .iter()
                .any(|g| g.category == "Ref" && g.type_id == id)
                .then_some(o.id)
        })
    };
    let mut diag = Vec::new();
    let set = TypeSet::of_diag(&model.config, td, &lookup, &mut diag);
    if !diag.is_empty() || (!td.types.is_empty() && set.atoms.is_empty()) {
        return Err(unsupported().into());
    }
    let generated = generated_types(app, td);
    let all = description_with(app, ex, &set, &generated)?;
    let sets: Vec<String> = td.types.iter().filter(|t| t.set).map(clark).collect();
    if sets.is_empty() {
        return Ok(all);
    }
    let beside = md_model::TypeDescription {
        types: td.types.iter().filter(|t| !t.set).cloned().collect(),
        ..td.clone()
    };
    let (beside, own) = if beside.types.is_empty() {
        (Vec::new(), Quals::default())
    } else {
        let set = TypeSet::of_diag(&model.config, &beside, &lookup, &mut diag);
        let generated = generated_types(app, &beside);
        let beside = description_with(app, ex, &set, &generated)?;
        (beside.types().to_vec(), beside.qualifiers())
    };
    Ok(all.with_sets(sets, &beside, own))
}

fn clark(t: &md_model::TypeRef) -> String {
    let local = match t.name.local.as_str() {
        "AnyIBRef" => "AnyRef",
        local => local,
    };
    format!("{{{}}}{local}", t.name.namespace_uri())
}

pub(crate) fn set_guid(app: &Application, local: &str) -> Option<[u8; 16]> {
    use md_model::MdKind;
    let of = |prefix: &str, kind: MdKind, category: &str| {
        let object = app.model().config.find(kind, local.strip_prefix(prefix)?)?;
        let generated = object
            .generated_types
            .iter()
            .find(|g| g.category == category)?;
        Some(*generated.type_id.as_bytes())
    };
    of("DefinedType.", MdKind::DefinedType, "DefinedType")
        .or_else(|| {
            of(
                "Characteristic.",
                MdKind::ChartOfCharacteristicTypes,
                "Characteristic",
            )
        })
        .or_else(|| {
            let cfg = md_model::FixedNamespace::Cfg.uri();
            let local = if local == "AnyRef" { "AnyIBRef" } else { local };
            let name = mdschema::ExpandedTypeName::new(cfg, local)?;
            let guid = mdschema::static_template_tables().type_guid_expanded(name, true)?;
            Some(*brace::Guid::parse(guid)?.as_bytes())
        })
}

pub(crate) fn set_by_guid(app: &Application, guid: &[u8; 16]) -> Option<String> {
    let guid = brace::Guid::from_bytes(*guid);
    if let Some(g) = app.model().config.generated_type(guid) {
        return matches!(g.category, "DefinedType" | "Characteristic")
            .then(|| format!("{}.{}", g.category, g.object.name));
    }
    let set = mdschema::static_schema().platform_type(&guid.to_string())?;
    let configuration = set.name.namespace_uri == md_model::FixedNamespace::Cfg.uri();
    let local = match set.name.local {
        "AnyIBRef" => "AnyRef",
        local => local,
    };
    (set.set && configuration).then(|| local.to_string())
}

fn generated_types(app: &Application, td: &md_model::TypeDescription) -> Vec<(String, TypeId)> {
    let model = app.model();
    let Some(refs) = app.types() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in &model.config.expand_type(td).types {
        let Some(id) = t.type_id.filter(|_| !t.set) else {
            continue;
        };
        let found = model.objects.iter().find_map(|o| {
            o.generated
                .iter()
                .find(|g| g.type_id == id && g.category != "Ref")
                .and_then(|g| Category::of_mdconf(&g.category))
                .and_then(|cat| refs.type_of(o.id, cat))
        });
        if let Some(ty) = found {
            out.push((t.name.to_string(), ty));
        }
    }
    out
}

pub(crate) fn from_standard(
    app: &Application,
    ex: &mut Execution,
    set: &TypeSet,
) -> CallResult<Value> {
    let route_point =
        |a: &TypeAtom| matches!(a, TypeAtom::Platform(n) if n == "BusinessProcessRoutePointRef");
    if let [only] = set.atoms.as_slice()
        && route_point(only)
    {
        return all_route_points(app, ex);
    }
    let observed = |a: &TypeAtom| match a {
        TypeAtom::AnyRef(kind) => {
            matches!(kind, Some(ObjKind::Task | ObjKind::BusinessProcess))
        }
        a => !route_point(a),
    };
    if set.atoms.is_empty() || !set.atoms.iter().all(observed) {
        return Err(unsupported().into());
    }
    from_set(app, ex, set)
}

pub(crate) fn all_refs(app: &Application, ex: &mut Execution, kind: ObjKind) -> CallResult<Value> {
    let set = TypeSet {
        atoms: app
            .model()
            .of_kind(kind)
            .map(|o| TypeAtom::Ref(o.id))
            .collect(),
        ..TypeSet::default()
    };
    from_set(app, ex, &set)
}

pub(crate) fn ref_to(
    app: &Application,
    ex: &mut Execution,
    obj: crate::model::ObjId,
) -> CallResult<Value> {
    let set = TypeSet {
        atoms: [TypeAtom::Ref(obj)].into_iter().collect(),
        ..TypeSet::default()
    };
    from_set(app, ex, &set)
}

pub(crate) fn all_route_points(app: &Application, ex: &mut Execution) -> CallResult<Value> {
    let refs = app.types().ok_or_else(unsupported)?;
    let ids = app
        .model()
        .of_kind(ObjKind::BusinessProcess)
        .map(|o| {
            refs.type_of(o.id, Category::RoutePointRef)
                .ok_or_else(unsupported)
        })
        .collect::<Result<Vec<_>, _>>()?;
    from_ids(ex, &ids, &TypeSet::default())
}

fn platform_type(ex: &Execution, name: &str) -> Option<TypeId> {
    let name = name.strip_prefix("v8:").unwrap_or(name);
    ex.runtime().types().by_name(name).or_else(|| {
        platform_catalog::catalog()
            .types()
            .iter()
            .position(|t| t.id == name)
            .and_then(|i| u16::try_from(i).ok())
            .map(|i| TypeId::of_catalog(platform_catalog::TypeIdx(i)))
    })
}

fn from_set(app: &Application, ex: &mut Execution, set: &TypeSet) -> CallResult<Value> {
    Ok(new_type_description(description_of(app, ex, set)?))
}

pub(crate) fn cast_to_field(
    app: &Application,
    ex: &mut Execution,
    f: &crate::model::FieldDef,
    value: Value,
) -> CallResult<Value> {
    let refuse =
        |what: &str| HostError::not_implemented("Реквизит", &format!("{}: {what}", f.name)).into();
    if matches!(f.types.single(), Some(TypeAtom::ValueStorage)) && matches!(value, Value::Undefined)
    {
        return Ok(crate::values::field::empty_storage());
    }
    if f.types
        .atoms
        .iter()
        .any(|a| matches!(a, TypeAtom::ValueStorage | TypeAtom::Binary))
    {
        return Err(refuse("значение типа ХранилищеЗначения или ДвоичныеДанные"));
    }
    let td = description_of(app, ex, &f.types).map_err(|e| match e {
        CallError::Host(_) => refuse("приведение к типам реквизита"),
        other => other,
    })?;
    bsl_stdlib::cast_value(ex, &td, value).map_err(CallError::Exc)
}

pub(crate) fn description_of(
    app: &Application,
    ex: &mut Execution,
    set: &TypeSet,
) -> CallResult<TypeDescription> {
    description_with(app, ex, set, &[])
}

fn description_with(
    app: &Application,
    ex: &mut Execution,
    set: &TypeSet,
    generated: &[(String, TypeId)],
) -> CallResult<TypeDescription> {
    let refs = app.types().ok_or_else(unsupported)?;
    let mut ids = Vec::new();
    for atom in &set.atoms {
        let id = match atom {
            TypeAtom::Bool => TypeId::BOOL,
            TypeAtom::Number => TypeId::NUMBER,
            TypeAtom::String => TypeId::STRING,
            TypeAtom::Date => TypeId::DATE,
            TypeAtom::Null => TypeId::NULL,
            TypeAtom::Undefined => TypeId::UNDEFINED,
            TypeAtom::Uuid => platform_type(ex, "UUID").ok_or_else(unsupported)?,
            TypeAtom::ValueStorage => platform_type(ex, "ValueStorage").ok_or_else(unsupported)?,
            TypeAtom::Binary => platform_type(ex, "BinaryData").ok_or_else(unsupported)?,
            TypeAtom::Platform(n) => match generated.iter().find(|(q, _)| q == n) {
                Some((_, ty)) => *ty,
                None => platform_type(ex, n).ok_or_else(unsupported)?,
            },
            TypeAtom::Ref(obj) => refs.type_of(*obj, Category::Ref).ok_or_else(unsupported)?,
            TypeAtom::AnyRef(kind) => {
                if kind.is_some_and(|k| !k.is_reference()) {
                    return Err(unsupported().into());
                }
                for obj in &app.model().objects {
                    if obj.kind.is_reference() && kind.is_none_or(|k| k == obj.kind) {
                        ids.push(
                            refs.type_of(obj.id, Category::Ref)
                                .ok_or_else(unsupported)?,
                        );
                    }
                    if kind.is_none()
                        && obj.kind == ObjKind::BusinessProcess
                        && let Some(t) = refs.type_of(obj.id, Category::RoutePointRef)
                    {
                        ids.push(t);
                    }
                }
                continue;
            }
        };
        ids.push(id);
    }
    if ids.is_empty() && !set.atoms.is_empty() {
        return Err(unsupported().into());
    }
    build_ids(ex, &ids, set)
}

fn from_ids(ex: &mut Execution, ids: &[TypeId], set: &TypeSet) -> CallResult<Value> {
    Ok(new_type_description(build_ids(ex, ids, set)?))
}

fn build_ids(ex: &mut Execution, ids: &[TypeId], set: &TypeSet) -> CallResult<TypeDescription> {
    ex.reserve((ids.len() as u64).saturating_mul(32).saturating_add(256))?;
    let number = set.number.map(|q| NumberQualifiers {
        digits: q.digits,
        fraction: q.fraction,
        sign: if q.nonnegative {
            AllowedSign::Nonnegative
        } else {
            AllowedSign::Any
        },
    });
    let length = |fixed| {
        if fixed {
            AllowedLength::Fixed
        } else {
            AllowedLength::Variable
        }
    };
    let string = set.string.map(|q| StringQualifiers {
        length: q.length,
        allowed: length(q.fixed),
    });
    let date = set.date.map(|q| DateQualifiers {
        parts: match q {
            md_model::DateFractions::Date => DateParts::Date,
            md_model::DateFractions::Time => DateParts::Time,
            md_model::DateFractions::DateTime => DateParts::DateTime,
        },
    });
    let binary = set.binary.map(|q| BinaryQualifiers {
        length: q.length,
        allowed: length(q.fixed),
    });
    let td = TypeDescription::new(ids, number, string, date, binary, ex.runtime());
    let td = if td.types().len() > 1 || ids.contains(&TypeId::UNDEFINED) {
        TypeDescription::from_type_array(ids, number, string, date, binary, ex.runtime())
    } else {
        td
    };
    Ok(td)
}
