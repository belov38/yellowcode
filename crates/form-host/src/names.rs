use bsl_prim::fold_name;
use bsl_vm::{HostError, MemberId, MemberKind, TypeId};
use platform_catalog::{TypeIdx, catalog};

pub(crate) fn type_idx(name: &str) -> TypeIdx {
    let c = catalog();
    c.find_type(&fold_name(name))
        .or_else(|| c.find_type(&fold_name("Структура")))
        .unwrap_or(TypeIdx(0))
}

pub(crate) fn type_id(name: &str) -> TypeId {
    TypeId::of_catalog(type_idx(name))
}

pub(crate) fn member_ru(t: TypeIdx, m: MemberId) -> Option<&'static str> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| p.name_ru.as_str()),
        Some(j) => info.methods.get(j).map(|x| x.name_ru.as_str()),
    }
}

pub(crate) fn refuse(t: TypeIdx, m: MemberId) -> HostError {
    let type_name = catalog()
        .types()
        .get(usize::from(t.0))
        .map_or("", |i| i.name_ru.as_str());
    HostError::not_implemented(type_name, member_ru(t, m).unwrap_or(&m.0.to_string()))
}

pub(crate) fn type_en(name: &str) -> Option<TypeIdx> {
    let c = catalog();
    c.find_types(&fold_name(name))
        .iter()
        .copied()
        .find(|t| c.type_info(*t).name_en == name)
}

pub(crate) fn type_en_having(name: &str, member: &str) -> Option<TypeIdx> {
    let c = catalog();
    c.find_types(&fold_name(name))
        .iter()
        .copied()
        .find(|t| c.type_info(*t).name_en == name && c.find_property(*t, member).is_some())
}

pub(crate) fn ext_member(ext: TypeIdx, name: &str) -> Option<(MemberId, Option<MemberKind>)> {
    let c = catalog();
    let info = c.types().get(usize::from(ext.0))?;
    if let Some(p) = c.find_property(ext, name) {
        let i = info.properties.iter().position(|q| std::ptr::eq(q, p))?;
        let kind = MemberKind::Property {
            readable: p.readable,
            writable: p.writable,
        };
        return Some((MemberId(EXT_BASE + u32::try_from(i).ok()?), Some(kind)));
    }
    let m = c.find_method(ext, name)?;
    let j = info.methods.iter().position(|q| std::ptr::eq(q, m))?;
    Some((
        MemberId(EXT_BASE + u32::try_from(info.properties.len() + j).ok()?),
        None,
    ))
}

pub(crate) fn ext_index(m: MemberId) -> Option<MemberId> {
    (m.0 >= EXT_BASE && m.0 < OWN_BASE).then(|| MemberId(m.0 - EXT_BASE))
}

pub(crate) const EXT_BASE: u32 = 1 << 20;

pub(crate) const OWN_BASE: u32 = 1 << 24;

pub(crate) fn own(i: usize) -> Option<MemberId> {
    u32::try_from(i)
        .ok()
        .and_then(|i| OWN_BASE.checked_add(i))
        .map(MemberId)
}

pub(crate) fn own_index(m: MemberId) -> Option<usize> {
    m.0.checked_sub(OWN_BASE).map(|i| i as usize)
}

#[inline]
fn fold_char_fast(c: char) -> Option<char> {
    let u = c as u32;
    if u < 128 {
        Some((u as u8).to_ascii_lowercase() as char)
    } else if (0x0410..=0x042F).contains(&u) {
        char::from_u32(u + 0x20)
    } else if (0x0430..=0x044F).contains(&u) || u == 0x0451 {
        Some(c)
    } else if u == 0x0401 {
        Some('ё')
    } else {
        None
    }
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let mut ia = a.chars();
    let mut ib = b.chars();
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return true,
            (Some(ca), Some(cb)) => {
                if ca == cb {
                    continue;
                }
                match (fold_char_fast(ca), fold_char_fast(cb)) {
                    (Some(fa), Some(fb)) if fa == fb => continue,
                    (Some(_), Some(_)) => return false,
                    _ => return fold_name(a) == fold_name(b),
                }
            }
            _ => return false,
        }
    }
}
