use super::picture::{LibraryBytes, LibraryRef, library_picture};
use crate::enums::type_by_id;
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

const PLATFORM: u32 = 1 << 31;

type Entry = (String, [u8; 16], Arc<str>);

type PlatformEntry = (String, LibraryRef);

pub type PictureData = Arc<dyn Fn(&[u8; 16]) -> Option<(Arc<[u8]>, bool)> + Send + Sync>;

pub(crate) struct LibrarySource {
    data: PictureData,
    done: Mutex<HashMap<[u8; 16], LibraryBytes>>,
}

impl LibrarySource {
    pub(crate) fn bytes(&self, ex: &mut Execution, g: &[u8; 16]) -> CallResult<LibraryBytes> {
        if let Some(b) = self.done.lock().unwrap_or_else(|e| e.into_inner()).get(g) {
            return Ok(b.clone());
        }
        ex.charge(64)?;
        let b = match (self.data)(g) {
            None => LibraryBytes::Refused("общая картинка без файла"),
            Some((_, true)) => LibraryBytes::Refused("прозрачный фон общей картинки"),
            Some((raw, false)) => {
                ex.charge(raw.len() as u64 / 64)?;
                delivered(ex, &raw)?
            }
        };
        if let LibraryBytes::Bytes(d) = &b {
            ex.reserve(d.len() as u64)?;
        }
        self.done
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(*g, b.clone());
        Ok(b)
    }
}

pub struct PictureNames(
    Arc<[Entry]>,
    Arc<[PlatformEntry]>,
    Option<Arc<LibrarySource>>,
);

impl PictureNames {
    pub fn new(pictures: impl IntoIterator<Item = (String, [u8; 16])>) -> PictureNames {
        PictureNames(
            pictures
                .into_iter()
                .map(|(name, g)| (fold_name(&name), g, Arc::from(name.as_str())))
                .collect(),
            Arc::from([]),
            None,
        )
    }

    pub fn with_data(self, data: PictureData) -> PictureNames {
        PictureNames(
            self.0,
            self.1,
            Some(Arc::new(LibrarySource {
                data,
                done: Mutex::new(HashMap::new()),
            })),
        )
    }

    pub fn with_platform(
        self,
        pictures: impl IntoIterator<Item = (String, [u8; 16])>,
    ) -> PictureNames {
        let given: Vec<PlatformEntry> = pictures
            .into_iter()
            .map(|(name, g)| (fold_name(&name), LibraryRef::Guid(g)))
            .collect();
        let mut platform: Vec<PlatformEntry> = self
            .1
            .iter()
            .filter(|(n, _)| !given.iter().any(|(g, _)| g == n))
            .cloned()
            .collect();
        platform.extend(given);
        PictureNames(self.0, platform.into(), self.2)
    }

    pub fn with_platform_ids(
        self,
        pictures: impl IntoIterator<Item = (String, i32)>,
    ) -> PictureNames {
        let mut platform: Vec<PlatformEntry> = self.1.to_vec();
        for (name, id) in pictures {
            let folded = fold_name(&name);
            if !platform.iter().any(|(n, _)| *n == folded) {
                platform.push((folded, LibraryRef::Id(id)));
            }
        }
        PictureNames(self.0, platform.into(), self.2)
    }
}

fn manager_type() -> Option<TypeIdx> {
    type_by_id("PictureLib")
}

pub fn picture_library(names: &PictureNames) -> Option<Value> {
    let t = manager_type()?;
    Some(Value::Object(Rc::new(Library {
        t,
        names: names.0.clone(),
        platform: names.1.clone(),
        data: names.2.clone(),
    })))
}

struct Library {
    t: TypeIdx,
    names: Arc<[Entry]>,
    platform: Arc<[PlatformEntry]>,
    data: Option<Arc<LibrarySource>>,
}

const MAX_VARIANT: u64 = 64 << 20;
const MAX_MANIFEST: u64 = 1 << 20;

pub(crate) fn delivered(ex: &mut Execution, raw: &[u8]) -> CallResult<LibraryBytes> {
    if raw.starts_with(b"PK\x03\x04") {
        return package_variant(ex, raw);
    }
    let png = raw.starts_with(b"\x89PNG\r\n\x1a\n");
    let gif = raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a");
    let ico = raw.starts_with(&[0, 0, 1, 0]);
    let svg = raw.windows(4).take(512).any(|w| w == b"<svg");
    Ok(if png || gif || ico || svg {
        LibraryBytes::Bytes(Arc::from(raw))
    } else {
        LibraryBytes::Refused("формат файла общей картинки")
    })
}

fn attributes(text: &str) -> Option<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let eq = rest.find('=')?;
        let key = rest.get(..eq)?.trim();
        let value_start = rest.get(eq + 1..)?.trim_start();
        let quoted = value_start.strip_prefix('"')?;
        let end = quoted.find('"')?;
        out.push((key, quoted.get(..end)?));
        rest = quoted.get(end + 1..)?.trim_start();
    }
    Some(out)
}

fn manifest_variants(manifest: &str) -> Option<Vec<Vec<(&str, &str)>>> {
    if manifest.contains("<!--") {
        return None;
    }
    let mut out = Vec::new();
    for tag in manifest.split("<PictureVariant").skip(1) {
        let body = tag.get(..tag.find("/>")?)?;
        out.push(attributes(body)?);
    }
    Some(out)
}

fn package_variant(ex: &mut Execution, raw: &[u8]) -> CallResult<LibraryBytes> {
    use std::io::Read;
    let refused = |why| Ok(LibraryBytes::Refused(why));
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(raw)) else {
        return refused("набор вариантов общей картинки");
    };
    let manifest = {
        let Ok(f) = z.by_name("manifest.xml") else {
            return refused("набор вариантов без manifest.xml");
        };
        if f.size() > MAX_MANIFEST {
            return refused("manifest.xml набора больше 1 МиБ");
        }
        ex.reserve(f.size().saturating_mul(2))?;
        let mut s = String::new();
        if f.take(MAX_MANIFEST + 1).read_to_string(&mut s).is_err() {
            return refused("manifest.xml набора");
        }
        s
    };
    let Some(variants) = manifest_variants(&manifest) else {
        return refused("manifest.xml набора другого вида");
    };
    let plain = |v: &[(&str, &str)]| {
        v.iter()
            .all(|(k, _)| matches!(*k, "name" | "screenDensity"))
    };
    let template = |v: &[(&str, &str)]| {
        v.iter()
            .any(|(k, val)| *k == "interfaceVariant" && *val == "version8_5")
            && v.iter().all(|(k, _)| {
                matches!(
                    *k,
                    "name" | "screenDensity" | "interfaceVariant" | "theme" | "isTemplate"
                )
            })
    };
    if variants.iter().any(|v| !plain(v) && !template(v)) {
        return refused("набор вариантов другого вида");
    }
    let candidates: Vec<&str> = variants
        .iter()
        .filter(|v| {
            plain(v)
                && v.iter()
                    .any(|(k, val)| *k == "screenDensity" && *val == "ldpi")
        })
        .filter_map(|v| v.iter().find(|(k, _)| *k == "name").map(|(_, n)| *n))
        .collect();
    let [name] = candidates[..] else {
        return refused("набор вариантов без одного варианта ldpi");
    };
    if !name.to_ascii_lowercase().ends_with(".png") {
        return refused("вариант ldpi набора не PNG");
    }
    let Ok(f) = z.by_name(name) else {
        return refused("набор вариантов без файла варианта");
    };
    let size = f.size();
    if size > MAX_VARIANT {
        return refused("вариант набора больше 64 МиБ");
    }
    ex.charge(size / 64)?;
    ex.reserve(size)?;
    let mut b = Vec::new();
    if f.take(MAX_VARIANT + 1).read_to_end(&mut b).is_err()
        || b.len() as u64 != size
        || !b.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return refused("вариант ldpi набора не PNG");
    }
    Ok(LibraryBytes::Bytes(Arc::from(b)))
}

impl Library {
    fn platform_name(&self, k: u32) -> String {
        catalog()
            .type_info(self.t)
            .values
            .get(k as usize)
            .map_or_else(|| k.to_string(), |v| v.name_ru.clone())
    }

    fn platform_guid(&self, k: u32) -> Option<LibraryRef> {
        let v = catalog().type_info(self.t).values.get(k as usize)?;
        let named = |n: &str| {
            let f = fold_name(n);
            self.names.iter().any(|(c, _, _)| *c == f)
        };
        if named(&v.name_ru) || named(&v.name_en) {
            return None;
        }
        let en = fold_name(&v.name_en);
        self.platform
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, g)| *g)
    }
}

impl HostObject for Library {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.allocation(
            Arc::as_ptr(&self.names).cast::<()>() as usize,
            crate::session::shared_bytes(&*self.names),
        )?;
        visit.allocation(
            Arc::as_ptr(&self.platform).cast::<()>() as usize,
            crate::session::shared_bytes(&*self.platform),
        )?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if let Some(k) = catalog().find_enum_value(self.t, name) {
            return u32::try_from(k).ok().map(|k| MemberId(PLATFORM | k));
        }
        let folded = fold_name(name);
        let i = self.names.iter().position(|(f, _, _)| *f == folded)?;
        u32::try_from(i)
            .ok()
            .filter(|i| i & PLATFORM == 0)
            .map(MemberId)
    }

    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m.0 & PLATFORM != 0 {
            if let Some(g) = self.platform_guid(m.0 & !PLATFORM) {
                let en = catalog()
                    .type_info(self.t)
                    .values
                    .get((m.0 & !PLATFORM) as usize)
                    .map(|v| v.name_en.clone())
                    .filter(|n| !n.is_empty())
                    .map(|n| Arc::from(n.as_str()));
                return Ok(library_picture(g, en, None));
            }
            let name = self.platform_name(m.0 & !PLATFORM);
            return Err(
                HostError::not_implemented(&catalog().type_info(self.t).name_ru, &name).into(),
            );
        }
        match self.names.get(m.0 as usize) {
            Some((_, g, name)) => Ok(library_picture(
                LibraryRef::Guid(*g),
                Some(name.clone()),
                self.data.clone(),
            )),
            None => Err(HostError::not_implemented(
                &catalog().type_info(self.t).name_ru,
                &m.0.to_string(),
            )
            .into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(
            HostError::not_implemented(&catalog().type_info(self.t).name_ru, &m.0.to_string())
                .into(),
        )
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let Value::String(name) = key else {
            return Err(HostError::key("bsl:IDS_RTE_NOTINDEXED").raw().into());
        };
        ex.charge(name.len() as u64 / 32 + 1)?;
        let name = name.to_string_lossy();
        if name.is_empty() {
            return Err(
                HostError::not_implemented(&catalog().type_info(self.t).name_ru, "[\"\"]").into(),
            );
        }
        match self.find_member(&name) {
            Some(m) => self.get(ex, m),
            None => Err(HostError::key(crate::bind::msg::PROP_NOT_FOUND)
                .with_arg(name)
                .raw()
                .into()),
        }
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(
            HostError::not_implemented(&catalog().type_info(self.t).name_ru, &m.0.to_string())
                .into(),
        )
    }
}
