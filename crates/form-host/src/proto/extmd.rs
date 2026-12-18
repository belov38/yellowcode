use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use brace::Guid;
use md_model::index::TypeOwner;
use md_model::{Configuration, MdKind, MdObject, ModuleKind, Value as MdValue};
use memory_budget::{Limits, MemoryBudget};

use super::session::{form_module_part, token, uuid_of};
use super::xml::{PROLOG, escape};

const FORM_MODULE_PROP: &str = "32e087ab-1491-49b6-aba7-43571b41ac2b";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtMdKind {
    Report,
    DataProcessor,
}

impl ExtMdKind {
    pub fn route(self) -> &'static str {
        match self {
            ExtMdKind::Report => "report",
            ExtMdKind::DataProcessor => "processing",
        }
    }

    pub fn prefix_ru(self) -> &'static str {
        match self {
            ExtMdKind::Report => "ВнешнийОтчет",
            ExtMdKind::DataProcessor => "ВнешняяОбработка",
        }
    }

    pub fn prefix_en(self) -> &'static str {
        match self {
            ExtMdKind::Report => "ExternalReport",
            ExtMdKind::DataProcessor => "ExternalDataProcessor",
        }
    }

    pub fn overlay_md_kind(self) -> MdKind {
        match self {
            ExtMdKind::Report => MdKind::Report,
            ExtMdKind::DataProcessor => MdKind::DataProcessor,
        }
    }

    pub fn overlay_prefix_en(self) -> &'static str {
        match self {
            ExtMdKind::Report => "Report",
            ExtMdKind::DataProcessor => "DataProcessor",
        }
    }

    pub fn overlay_prefix_ru(self) -> &'static str {
        match self {
            ExtMdKind::Report => "Отчет",
            ExtMdKind::DataProcessor => "Обработка",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LoadedExtForm {
    pub id: Guid,
    pub name: String,
    pub xml: Arc<str>,
    pub source: Vec<u8>,
    pub form_ver: String,
}

#[derive(Clone, Debug)]
pub struct LoadedExtTemplate {
    pub id: Guid,
    pub name: String,
    pub kind: Option<mdconf::templates::TemplateType>,
    pub files: Vec<(String, Vec<u8>)>,
}

#[derive(Clone)]
pub struct LoadedExtMd {
    pub kind: ExtMdKind,
    pub name: String,
    pub synonym: String,
    pub comment: String,
    pub presentation: String,
    pub file_url: String,
    pub object_id: Guid,
    pub wrapper_id: String,
    pub object_ver: String,
    pub signature_b64: String,
    pub object: MdObject,
    pub overlay_cfg: Arc<Configuration>,
    pub default_form_id: Option<Guid>,
    pub default_form_name: Option<String>,
    pub forms: Vec<LoadedExtForm>,
    pub object_module: Vec<u8>,
    pub templates: Vec<LoadedExtTemplate>,
    pub main_dcs_name: Option<String>,
    pub main_dcs_xml: Option<Vec<u8>>,
}

impl LoadedExtMd {
    pub fn full_name_ru(&self) -> String {
        format!("{}.{}", self.kind.prefix_ru(), self.name)
    }

    pub fn full_name_en(&self) -> String {
        format!("{}.{}", self.kind.prefix_en(), self.name)
    }

    pub fn file_path_display(&self) -> String {
        let stripped = self
            .file_url
            .strip_prefix("file:///")
            .or_else(|| self.file_url.strip_prefix("file://"))
            .unwrap_or(&self.file_url);
        if stripped.len() >= 2 && stripped.as_bytes()[1] == b':' {
            stripped.replace('/', "\\")
        } else {
            stripped.to_string()
        }
    }

    pub fn wrapper_urn(&self) -> String {
        format!(
            "urn:form:ext:8:{}@n=\"{}\";v=\"{}\"",
            self.wrapper_id,
            self.full_name_ru(),
            self.object_ver
        )
    }

    pub fn custom_form_urn(&self, form: &LoadedExtForm) -> String {
        format!(
            "urn:form:ext:0:{}@n=\"{}\";v=\"{}\"",
            form.id,
            self.full_name_ru(),
            self.object_ver
        )
    }

    pub fn module_urn(&self, form: &LoadedExtForm, ext_part: &str) -> String {
        format!(
            "urn:module:extmd:{}@property='{FORM_MODULE_PROP}';ext='{ext_part}';version='{}';url='{}'",
            form.id,
            form.form_ver,
            percent_encode_all(&self.file_url)
        )
    }
}

#[derive(Clone, Debug)]
pub struct TempEntry {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
pub struct ExtMdRegistry {
    allowed_opersec: HashSet<(String, i32)>,
    by_full_name: HashMap<String, Arc<LoadedExtMd>>,
    by_form_urn: HashMap<String, (Arc<LoadedExtMd>, String)>,
    by_module_urn: HashMap<String, (Arc<LoadedExtMd>, Guid, String)>,
    temp_files: HashMap<String, TempEntry>,
    uploads: HashMap<String, TempEntry>,
}

impl ExtMdRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_opersec_allowed(&self, sign: &str, oper: i32) -> bool {
        self.allowed_opersec.contains(&(sign.to_string(), oper))
    }

    pub fn allow_opersec(&mut self, sign: String, oper: i32) {
        self.allowed_opersec.insert((sign, oper));
    }

    pub fn register(&mut self, ext: Arc<LoadedExtMd>) {
        let ru = ext.full_name_ru().to_lowercase();
        let en = ext.full_name_en().to_lowercase();
        self.by_full_name.insert(ru, Arc::clone(&ext));
        self.by_full_name.insert(en, Arc::clone(&ext));
        let wrapper_urn = ext.wrapper_urn();
        let internal_wrapper = format!("urn:form:md:8:{}", ext.object_id);
        self.by_form_urn.insert(
            wrapper_urn.to_lowercase(),
            (Arc::clone(&ext), internal_wrapper),
        );
        for f in &ext.forms {
            let f_urn = ext.custom_form_urn(f);
            let internal_f = format!("urn:form:md:0:{}", f.id);
            self.by_form_urn
                .insert(f_urn.to_lowercase(), (Arc::clone(&ext), internal_f));
            for part in ["3", "4"] {
                let m_urn = ext.module_urn(f, part);
                self.by_module_urn
                    .insert(m_urn, (Arc::clone(&ext), f.id, part.to_string()));
            }
        }
    }

    pub fn lookup_by_form_key(&self, key: &str) -> Option<(Arc<LoadedExtMd>, String)> {
        let (prefix, rest) = key.split_once('.')?;
        let is_report = prefix.eq_ignore_ascii_case("ВнешнийОтчет")
            || prefix.eq_ignore_ascii_case("ExternalReport");
        let is_dp = prefix.eq_ignore_ascii_case("ВнешняяОбработка")
            || prefix.eq_ignore_ascii_case("ExternalDataProcessor");
        if !is_report && !is_dp {
            return None;
        }
        let (name, tail) = match rest.split_once('.') {
            Some((n, t)) => (n, Some(t)),
            None => (rest, None),
        };
        let lookup_key = format!(
            "{}.{name}",
            if is_report {
                "внешнийотчет"
            } else {
                "внешняяобработка"
            }
        )
        .to_lowercase();
        let ext = self.by_full_name.get(&lookup_key)?.clone();
        let internal_prefix = ext.kind.overlay_prefix_ru();
        let internal_key = match tail {
            Some(t) => format!("{internal_prefix}.{name}.{t}"),
            None => format!("{internal_prefix}.{name}.Форма"),
        };
        Some((ext, internal_key))
    }

    pub fn lookup_form_urn(&self, urn: &str) -> Option<(Arc<LoadedExtMd>, String)> {
        let decoded = if urn.contains('%') {
            percent_decode_utf8(urn)
        } else {
            urn.to_string()
        };
        let lc = decoded.to_lowercase();
        if let Some(hit) = self.by_form_urn.get(&lc) {
            return Some(hit.clone());
        }
        let bare = lc.split('@').next().unwrap_or(&lc);
        self.by_form_urn
            .iter()
            .find_map(|(k, v)| (k.split('@').next().unwrap_or(k) == bare).then(|| v.clone()))
    }

    pub fn lookup_by_report_uuid(&self, uuid: &str) -> Option<Arc<LoadedExtMd>> {
        let uuid_lc = uuid.to_lowercase();
        self.by_full_name.values().find_map(|ext| {
            if ext.object_id.to_string().eq_ignore_ascii_case(&uuid_lc)
                || ext
                    .object
                    .generated_types
                    .iter()
                    .any(|g| g.type_id.to_string().eq_ignore_ascii_case(&uuid_lc))
            {
                Some(Arc::clone(ext))
            } else {
                None
            }
        })
    }

    pub fn module_src(&self, id: &str) -> Option<Vec<u8>> {
        let decoded = if id.starts_with("urn%3A") || id.starts_with("urn%3a") {
            percent_decode_utf8(id)
        } else {
            id.to_string()
        };
        let id = decoded.as_str();
        let (ext, form_id, ext_part) = if let Some(hit) = self.by_module_urn.get(id) {
            hit.clone()
        } else {
            let rest = id.strip_prefix("urn:module:extmd:")?;
            let (uuid_str, attrs) = rest.split_once('@')?;
            let ext_part = attrs
                .split(';')
                .find_map(|kv| {
                    kv.strip_prefix("ext='")
                        .and_then(|v| v.strip_suffix('\''))
                        .or_else(|| kv.strip_prefix("ext="))
                })?
                .to_string();
            let form_id = Guid::parse(uuid_str)?;
            let ext = self
                .by_full_name
                .values()
                .find(|e| e.forms.iter().any(|f| f.id == form_id))?
                .clone();
            (ext, form_id, ext_part)
        };
        let form = ext.forms.iter().find(|f| f.id == form_id)?;
        let raw = String::from_utf8_lossy(&form.source);
        let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let part = form_module_part(text, &ext_part);
        let mut out = Vec::with_capacity(3 + part.len());
        out.extend_from_slice(b"\xef\xbb\xbf");
        out.extend_from_slice(part.as_bytes());
        Some(out)
    }

    pub fn save_file_chunk(
        &mut self,
        id: &str,
        file_name: &str,
        chunk: &[u8],
        done: bool,
    ) -> usize {
        let key = id.to_lowercase();
        let entry = self
            .uploads
            .entry(key.clone())
            .or_insert_with(|| TempEntry {
                file_name: file_name.to_string(),
                bytes: Vec::new(),
            });
        if entry.file_name.is_empty() && !file_name.is_empty() {
            entry.file_name = file_name.to_string();
        }
        entry.bytes.extend_from_slice(chunk);
        let total = entry.bytes.len();
        if done && let Some(finished) = self.uploads.remove(&key) {
            self.temp_files.insert(key, finished);
        }
        total
    }

    pub fn put_temp(&mut self, id: &str, file_name: String, bytes: Vec<u8>) {
        self.temp_files
            .insert(id.to_lowercase(), TempEntry { file_name, bytes });
    }

    pub fn get_temp(&self, id: &str) -> Option<&TempEntry> {
        self.temp_files.get(&id.to_lowercase())
    }

    pub fn remove_temp(&mut self, id: &str) -> bool {
        self.temp_files.remove(&id.to_lowercase()).is_some()
    }
}

static EXT_FORM_XML: OnceLock<RwLock<HashMap<Guid, Arc<str>>>> = OnceLock::new();

fn form_xml_map() -> &'static RwLock<HashMap<Guid, Arc<str>>> {
    EXT_FORM_XML.get_or_init(|| RwLock::new(HashMap::new()))
}

fn register_form_xml(id: Guid, xml: Arc<str>) {
    if let Ok(mut map) = form_xml_map().write() {
        map.insert(id, xml);
    }
}

pub(crate) fn form_xml(id: Guid) -> Option<Arc<str>> {
    form_xml_map().read().ok()?.get(&id).cloned()
}

thread_local! {
    static ACTIVE_EXT: RefCell<Option<Arc<LoadedExtMd>>> = const { RefCell::new(None) };
}

pub(crate) struct ActiveExtGuard {
    prev: Option<Arc<LoadedExtMd>>,
}

impl ActiveExtGuard {
    pub(crate) fn enter(ext: Option<Arc<LoadedExtMd>>) -> Self {
        let prev = ACTIVE_EXT.with(|slot| slot.replace(ext));
        ActiveExtGuard { prev }
    }
}

impl Drop for ActiveExtGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        ACTIVE_EXT.with(|slot| {
            *slot.borrow_mut() = prev;
        });
    }
}

pub(crate) fn active_ext() -> Option<Arc<LoadedExtMd>> {
    ACTIVE_EXT.with(|slot| slot.borrow().clone())
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempFileGuard(std::path::PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn parse_external(
    base_cfg: &Configuration,
    kind: ExtMdKind,
    file_url: &str,
    bytes: &[u8],
) -> Result<Arc<LoadedExtMd>, String> {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = std::env::temp_dir().join(format!(
        "yc-extmd-{}-{seq}.{}",
        std::process::id(),
        if kind == ExtMdKind::Report {
            "erf"
        } else {
            "epf"
        }
    ));
    std::fs::write(&tmp_path, bytes).map_err(|e| format!("write temp external file: {e}"))?;
    let _guard = TempFileGuard(tmp_path.clone());

    let cf = mdconf::CfFile::open(&tmp_path).map_err(|e| format!("open v8 container: {e}"))?;
    let budget = MemoryBudget::new(Limits::new(128 << 20));
    let loaded = mdconf::external::load(&cf, &mdconf::LoadOptions::default(), &budget)
        .map_err(|e| format!("load external metadata: {e}"))?;
    let doc: &mdconf::external::ExternalDocument = &loaded;
    let orig_obj = doc.object.clone();

    let name = orig_obj.name.clone();
    let synonym = orig_obj
        .synonym
        .0
        .iter()
        .find(|(l, _)| l == "ru")
        .or_else(|| orig_obj.synonym.0.first())
        .map(|(_, s)| s.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.clone());
    let comment = orig_obj.comment.clone();
    let presentation = if comment.is_empty() {
        synonym.clone()
    } else {
        format!("{synonym} ({comment})")
    };

    let object_id = orig_obj.id;
    let signature_b64 = sha1_base64(bytes);
    let object_ver = token(bytes);
    let wrapper_id = uuid_of(format!("extmd-wrapper:{object_id}:{name}").as_bytes());

    let mut overlay_cfg = base_cfg.clone();
    let overlay_prefix = kind.overlay_prefix_en();
    let mut mounted = orig_obj.clone();
    mounted.kind = kind.overlay_md_kind();
    rewrite_object_props(&mut mounted, kind);

    overlay_cfg
        .index
        .objs
        .insert(mounted.id, (mounted.kind, Some(mounted.name.clone())));
    overlay_cfg
        .index
        .names
        .insert(mounted.id, format!("{overlay_prefix}.{}", mounted.name));
    for f in &mounted.forms {
        overlay_cfg.index.names.insert(
            f.id,
            format!("{overlay_prefix}.{}.Form.{}", mounted.name, f.name),
        );
    }
    for t in &mounted.templates {
        overlay_cfg.index.names.insert(
            t.id,
            format!("{overlay_prefix}.{}.Template.{}", mounted.name, t.name),
        );
    }
    for c in &mounted.children {
        overlay_cfg.index.names.insert(
            c.id,
            format!("{overlay_prefix}.{}.Attribute.{}", mounted.name, c.name),
        );
    }
    for gt in &mounted.generated_types {
        let type_name = format!("{overlay_prefix}{}.{}", gt.category, mounted.name);
        overlay_cfg.index.types.insert(gt.type_id, type_name);
        overlay_cfg.index.type_owners.insert(
            gt.type_id,
            TypeOwner {
                object: mounted.id,
                child: None,
                category: gt.category.clone(),
                recalc: None,
                external: None,
            },
        );
    }
    for (tid, tname) in &doc.index.types {
        let rewritten = rewrite_type_prefix(tname);
        overlay_cfg.index.types.entry(*tid).or_insert(rewritten);
    }
    for (tid, owner) in &doc.index.type_owners {
        overlay_cfg
            .index
            .type_owners
            .entry(*tid)
            .or_insert_with(|| owner.clone());
    }

    overlay_cfg
        .objects
        .retain(|o| !(o.kind == mounted.kind && o.name == mounted.name));
    overlay_cfg.objects.push(mounted);

    let mut forms = Vec::new();
    let mounted_ref = overlay_cfg
        .objects
        .last()
        .ok_or_else(|| "overlay object missing".to_string())?;
    for f in &mounted_ref.forms {
        let Some((raw_xml, _, _)) = mdconf::forms::form_xml(&overlay_cfg, f.id) else {
            continue;
        };
        let cleaned = rewrite_form_xml(raw_xml.trim_start_matches('\u{feff}'));
        let xml_arc: Arc<str> = Arc::from(cleaned);
        register_form_xml(f.id, Arc::clone(&xml_arc));

        let source = f
            .module
            .as_ref()
            .map(|m| m.source.clone())
            .unwrap_or_default();
        let mut ver_seed = xml_arc.as_bytes().to_vec();
        ver_seed.extend_from_slice(&source);
        let form_ver = token(&ver_seed);
        forms.push(LoadedExtForm {
            id: f.id,
            name: f.name.clone(),
            xml: xml_arc,
            source,
            form_ver,
        });
    }

    let default_form_ref = mounted_ref
        .props
        .iter()
        .find(|p| p.name == "DefaultForm")
        .and_then(|p| match &p.value {
            MdValue::Ref(r) if !r.name.is_empty() || r.id.is_some() => Some(r.clone()),
            _ => None,
        });
    let default_form_id = default_form_ref.as_ref().and_then(|r| {
        r.id.or_else(|| {
            let fname = r.name.rsplit('.').next()?;
            forms.iter().find(|f| f.name == fname).map(|f| f.id)
        })
    });
    let default_form_name =
        default_form_id.and_then(|id| forms.iter().find(|f| f.id == id).map(|f| f.name.clone()));

    let object_module = orig_obj
        .modules
        .iter()
        .find(|m| m.kind == ModuleKind::ObjectModule)
        .map(|m| m.source.clone())
        .unwrap_or_default();

    let main_dcs_ref = orig_obj
        .props
        .iter()
        .find(|p| p.name == "MainDataCompositionSchema")
        .and_then(|p| match &p.value {
            MdValue::Ref(r) if !r.name.is_empty() || r.id.is_some() => Some(r.clone()),
            _ => None,
        });
    let mut templates = Vec::new();
    let mut main_dcs_name = None;
    let mut main_dcs_xml = None;
    for t in &orig_obj.templates {
        let (tkind, files) = match &t.template {
            Some(tpl) => (tpl.kind, tpl.files.clone()),
            None => (None, Vec::new()),
        };
        let is_main = main_dcs_ref.as_ref().is_some_and(|r| {
            r.id == Some(t.id)
                || r.name
                    .rsplit('.')
                    .next()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&t.name))
        });
        if is_main {
            main_dcs_name = Some(t.name.clone());
            main_dcs_xml = files
                .iter()
                .find(|(n, _)| n == "Template.xml")
                .map(|(_, b)| b.clone());
        }
        templates.push(LoadedExtTemplate {
            id: t.id,
            name: t.name.clone(),
            kind: tkind,
            files,
        });
    }

    Ok(Arc::new(LoadedExtMd {
        kind,
        name,
        synonym,
        comment,
        presentation,
        file_url: file_url.to_string(),
        object_id,
        wrapper_id,
        object_ver,
        signature_b64,
        object: orig_obj,
        overlay_cfg: Arc::new(overlay_cfg),
        default_form_id,
        default_form_name,
        forms,
        object_module,
        templates,
        main_dcs_name,
        main_dcs_xml,
    }))
}

fn rewrite_object_props(obj: &mut MdObject, kind: ExtMdKind) {
    let from = kind.prefix_en();
    let to = kind.overlay_prefix_en();
    for p in &mut obj.props {
        match &mut p.value {
            MdValue::Ref(r) => {
                if let Some(rest) = r.name.strip_prefix(&format!("{from}.")) {
                    r.name = format!("{to}.{rest}");
                }
            }
            MdValue::Text(s) => {
                if let Some(rest) = s.strip_prefix(&format!("{from}.")) {
                    *s = format!("{to}.{rest}");
                }
            }
            _ => {}
        }
    }
}

fn rewrite_type_prefix(tname: &str) -> String {
    if let Some(rest) = tname.strip_prefix("ExternalReport") {
        format!("Report{rest}")
    } else if let Some(rest) = tname.strip_prefix("ExternalDataProcessor") {
        format!("DataProcessor{rest}")
    } else {
        tname.to_string()
    }
}

fn rewrite_form_xml(xml: &str) -> String {
    xml.replace("cfg:ExternalReportObject.", "cfg:ReportObject.")
        .replace(
            "cfg:ExternalDataProcessorObject.",
            "cfg:DataProcessorObject.",
        )
}

pub fn location_header(ext: &LoadedExtMd) -> String {
    let encoded_name = percent_encode_segment(&ext.full_name_ru());
    format!(
        "/e1cib/extmd/{}/{encoded_name}/{}",
        ext.kind.route(),
        ext.object_ver
    )
}

pub fn security_info_b64(ext: &LoadedExtMd) -> String {
    let esc_url = ext.file_url.replace('"', "\"\"");
    let esc_pres = ext.presentation.replace('"', "\"\"");
    let text = format!(
        "\u{feff}{{\"\",0,1,\r\n{{1,{},\"{esc_url}\",\"{esc_pres}\"}}\r\n}}",
        ext.signature_b64
    );
    base64_lines_crlf(text.as_bytes())
}

pub fn interactive_security_exception_xml(ext: &LoadedExtMd, oper: i32) -> String {
    let path_disp = ext.file_path_display();
    let descr = format!(
        "Предупреждение безопасности\n\n\
Открывается \"{}\" из файла \"{path_disp}\".\n\
Открытие файлов из ненадежных источников может нанести вред компьютеру и данным.\n\n\
Разрешить открывать данный файл?",
        ext.presentation
    );
    let mut out = String::from(PROLOG);
    out.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:cesexc=\"http://v8.1c.ru/8.2/managed-application/InteractiveSecurityException\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"cesexc:InteractiveSecurityException\" \
clsid=\"330cdbe8-ffef-47e5-b574-38a1ba2368a6\" \
moduleSignature=\"",
    );
    escape(&ext.signature_b64, &mut out);
    out.push_str(&format!(
        "\" operationType=\"{oper}\" commandCouldNotRestart=\"true\">\
<descr xmlns=\"http://v8.1c.ru/8.1/data/core\">"
    ));
    escape(&descr, &mut out);
    out.push_str("</descr></exception>");
    out
}

#[allow(clippy::too_many_arguments)]
pub fn rewrite_query_answer(
    ext: &LoadedExtMd,
    ext_form_id: &str,
    alt_form_id: Option<&str>,
    main_confver: &str,
    root_cfg_id: &str,
    custom_form: Option<&LoadedExtForm>,
    body: &str,
) -> String {
    let mut out = body.to_string();

    if let Some((s, e)) = tag_span(&out, "id") {
        out.replace_range(s..e, &format!("<id>{}</id>", xml_text_esc(ext_form_id)));
    }
    if let Some(alt) = alt_form_id {
        let alt_tag = format!("<altId>{}</altId>", xml_text_esc(alt));
        if let Some((as_, ae)) = tag_span(&out, "altId") {
            out.replace_range(as_..ae, &alt_tag);
        } else if let Some((_, id_end)) = tag_span(&out, "id") {
            out.insert_str(id_end, &alt_tag);
        }
    } else if let Some((as_, ae)) = tag_span(&out, "altId") {
        out.replace_range(as_..ae, "");
    }

    if let Some((_, fover_end)) = tag_span(&out, "fover") {
        loop {
            let tail = &out[fover_end..];
            let removed = ["mainConfigVersion", "assemblyVersion", "formver"]
                .iter()
                .find_map(|tag| tag_span(tail, tag).filter(|(s, _)| *s == 0));
            if let Some((_, e)) = removed {
                out.replace_range(fover_end..fover_end + e, "");
            } else {
                break;
            }
        }
        let mut ver_tags = format!(
            "<mainConfigVersion>{}</mainConfigVersion><assemblyVersion>{}</assemblyVersion>",
            ext.object_ver, ext.object_ver
        );
        if let Some(f) = custom_form {
            ver_tags.push_str(&format!("<formver>{}</formver>", f.form_ver));
        }
        out.insert_str(fover_end, &ver_tags);
    }

    let int_en = format!("{}.{}", ext.kind.overlay_prefix_en(), ext.name);
    let int_ru = format!("{}.{}", ext.kind.overlay_prefix_ru(), ext.name);
    let ext_en = ext.full_name_en();
    let ext_ru = ext.full_name_ru();
    out = out
        .replace(&format!("<name>{int_en}."), &format!("<name>{ext_en}."))
        .replace(&format!("<name>{int_ru}."), &format!("<name>{ext_ru}."))
        .replace(
            &format!("<objname>{int_en}</objname>"),
            &format!("<objname>{ext_en}</objname>"),
        )
        .replace(
            &format!("<objname>{int_ru}</objname>"),
            &format!("<objname>{ext_ru}</objname>"),
        )
        .replace(
            &format!("<fupo>{int_en}</fupo>"),
            &format!("<fupo>{ext_en}</fupo>"),
        )
        .replace(
            &format!("<fupt>{int_ru}</fupt>"),
            &format!("<fupt>{ext_ru}</fupt>"),
        )
        .replace(&format!("<wokey>{int_ru}."), &format!("<wokey>{ext_ru}."))
        .replace(
            &format!("<moduleName>{int_ru}."),
            &format!("<moduleName>{ext_ru}."),
        );

    let sec_b64 = security_info_b64(ext);
    if let Some(f) = custom_form
        && let Some((ms, me)) = tag_span(&out, "moduleIds")
    {
        let mut block = out[ms..me].to_string();
        if let Some((cs, ce)) = tag_span(&block, "contextModuleId") {
            block.replace_range(
                cs..ce,
                &format!(
                    "<contextModuleId>{}</contextModuleId>",
                    xml_esc(&ext.module_urn(f, "3"))
                ),
            );
        }
        if let Some((ws, we)) = tag_span(&block, "woContextModuleId") {
            let mut repl = format!(
                "<woContextModuleId>{}</woContextModuleId>",
                xml_esc(&ext.module_urn(f, "4"))
            );
            if !block.contains("<securityInfo>") {
                repl.push_str(&format!("<securityInfo>{sec_b64}</securityInfo>"));
            }
            if !block.contains("<assemblyVersion>") {
                repl.push_str(&format!(
                    "<assemblyVersion>{main_confver}</assemblyVersion>"
                ));
            }
            block.replace_range(ws..we, &repl);
        }
        out.replace_range(ms..me, &block);
    }

    if custom_form.is_none() {
        let oid = ext.object_id.to_string();
        for (prop_id, kind_num) in [(8, 14), (9, 13), (10, 16), (11, 15)] {
            let old = format!(
                "<lf:prop><lf:id>{prop_id}</lf:id><lf:val xsi:type=\"xs:string\">urn:form:md:{kind_num}:{oid}</lf:val></lf:prop>"
            );
            let new = format!(
                "<lf:prop><lf:id>{prop_id}</lf:id><lf:val xsi:type=\"xs:string\">urn:form:md:{kind_num}:{root_cfg_id}</lf:val></lf:prop>"
            );
            out = out.replace(&old, &new);
        }
    }

    let sec_tag = format!("<securityInfo>{sec_b64}</securityInfo>");
    let replaced_tail = if let Some(resp_end) = out.rfind("</response>") {
        let prefix = &out[..resp_end];
        if let Some(s) = prefix.rfind("<securityInfo>")
            && prefix[s..].ends_with("</securityInfo>")
        {
            out.replace_range(s..resp_end, &sec_tag);
            true
        } else {
            out.insert_str(resp_end, &sec_tag);
            true
        }
    } else {
        false
    };
    let _ = replaced_tail;

    out
}

pub fn rewrite_elements_answer(ext: &LoadedExtMd, body: &str) -> String {
    let oid = ext.object_id.to_string();
    let mut out = body.to_string();
    for (prop_id, kind_num) in [(9, 13), (10, 16), (11, 15)] {
        let old = format!(
            "<lf:prop><lf:id>{prop_id}</lf:id><lf:val xsi:type=\"xs:string\">urn:form:md:{kind_num}:{oid}</lf:val></lf:prop>"
        );
        let new = format!(
            "<lf:prop><lf:id>{prop_id}</lf:id><lf:val xsi:type=\"xs:string\">urn:form:ext:{kind_num}:{}@v=\"{}\"</lf:val></lf:prop>",
            ext.wrapper_id, ext.object_ver
        );
        out = out.replace(&old, &new);
    }
    let old_8 = format!(
        "<lf:prop><lf:id>8</lf:id><lf:val xsi:type=\"xs:string\">urn:form:md:14:{oid}</lf:val></lf:prop>"
    );
    let new_8 =
        format!("<lf:prop><lf:id>8</lf:id><lf:val xsi:type=\"xs:string\">{oid}</lf:val></lf:prop>");
    out = out.replace(&old_8, &new_8);

    let int_ru = format!("{}.{}", ext.kind.overlay_prefix_ru(), ext.name);
    let ext_ru = ext.full_name_ru();
    out = out.replace(
        &format!(
            "<lf:prop><lf:id>12</lf:id><lf:val xsi:type=\"xs:string\">{int_ru}</lf:val></lf:prop>"
        ),
        &format!(
            "<lf:prop><lf:id>12</lf:id><lf:val xsi:type=\"xs:string\">{ext_ru}</lf:val></lf:prop>"
        ),
    );
    out
}

pub fn rewrite_call_answer(ext: &LoadedExtMd, ext_form_id: &str, body: &str) -> String {
    let mut out = body.to_string();
    if let Some((s, e)) = tag_span(&out, "id") {
        out.replace_range(s..e, &format!("<id>{}</id>", xml_esc(ext_form_id)));
    }
    let int_en = format!("{}.{}", ext.kind.overlay_prefix_en(), ext.name);
    let int_ru = format!("{}.{}", ext.kind.overlay_prefix_ru(), ext.name);
    out = out
        .replace(
            &format!("<fupo>{int_en}</fupo>"),
            &format!("<fupo>{}</fupo>", ext.full_name_en()),
        )
        .replace(
            &format!("<fupt>{int_ru}</fupt>"),
            &format!("<fupt>{}</fupt>", ext.full_name_ru()),
        );
    out
}

pub fn parse_multipart_file(
    content_type: Option<&str>,
    body: &[u8],
) -> Result<(String, Vec<u8>), String> {
    let boundary = content_type
        .and_then(|ct| {
            ct.split(';').find_map(|part| {
                let p = part.trim();
                p.strip_prefix("boundary=")
                    .or_else(|| p.strip_prefix("BOUNDARY="))
                    .map(|b| b.trim_matches('"').to_string())
            })
        })
        .or_else(|| {
            let line_end = body.iter().position(|&b| b == b'\r' || b == b'\n')?;
            let line = std::str::from_utf8(&body[..line_end]).ok()?;
            line.strip_prefix("--").map(str::to_string)
        })
        .ok_or_else(|| "multipart boundary not found".to_string())?;

    let delim = format!("--{boundary}");
    let delim_bytes = delim.as_bytes();
    let start_pos = find_bytes(body, delim_bytes)
        .ok_or_else(|| "multipart start boundary not found".to_string())?;
    let mut pos = start_pos + delim_bytes.len();
    if body.get(pos..pos + 2) == Some(b"\r\n") {
        pos += 2;
    } else if body.get(pos) == Some(&b'\n') {
        pos += 1;
    }

    let (hdr_bytes, payload_start) = if let Some(rel) = find_bytes(&body[pos..], b"\r\n\r\n") {
        (&body[pos..pos + rel], pos + rel + 4)
    } else if let Some(rel) = find_bytes(&body[pos..], b"\n\n") {
        (&body[pos..pos + rel], pos + rel + 2)
    } else {
        return Err("multipart headers not terminated".to_string());
    };

    let hdr_str = String::from_utf8_lossy(hdr_bytes);
    let raw_filename = extract_filename(&hdr_str).unwrap_or_default();
    let file_url = percent_decode_utf8(&raw_filename);

    let close_crlf = format!("\r\n--{boundary}");
    let close_lf = format!("\n--{boundary}");
    let payload_end = find_bytes(&body[payload_start..], close_crlf.as_bytes())
        .or_else(|| find_bytes(&body[payload_start..], close_lf.as_bytes()))
        .map(|rel| payload_start + rel)
        .ok_or_else(|| "multipart closing boundary not found".to_string())?;

    Ok((file_url, body[payload_start..payload_end].to_vec()))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_filename(headers: &str) -> Option<String> {
    for line in headers.lines() {
        let low = line.to_ascii_lowercase();
        if !low.starts_with("content-disposition:") {
            continue;
        }
        if let Some(i) = line.find("filename=\"") {
            let rest = &line[i + "filename=\"".len()..];
            if let Some(end) = rest.find('"') {
                return Some(rest[..end].to_string());
            }
        }
        if let Some(i) = line.find("filename=") {
            let rest = &line[i + "filename=".len()..];
            let end = rest.find(';').unwrap_or(rest.len());
            return Some(rest[..end].trim().trim_matches('"').to_string());
        }
    }
    None
}

pub fn parse_opersec_json(body: &[u8]) -> Result<(String, i32), String> {
    let s = String::from_utf8_lossy(body);
    let parsed: serde_json::Value =
        serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let sign = parsed
        .get("sign")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let oper = parsed.get("oper").and_then(|v| v.as_i64()).unwrap_or(2) as i32;
    Ok((sign, oper))
}

pub fn sha1_base64(data: &[u8]) -> String {
    let digest = sha1(data);
    base64_plain(&digest)
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.as_chunks::<64>().0 {
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let o = i * 4;
            *slot = u32::from_be_bytes([chunk[o], chunk[o + 1], chunk[o + 2], chunk[o + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn base64_plain(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn percent_encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_encode_all(s: &str) -> String {
    percent_encode_segment(s)
}

pub fn percent_decode_utf8(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn tag_span(xml: &str, tag: &str) -> Option<(usize, usize)> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)?;
    let e = xml[s..].find(&close)? + s + close.len();
    Some((s, e))
}

fn xml_text_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

fn base64_lines_crlf(data: &[u8]) -> String {
    let plain = base64_plain(data);
    let mut out = String::with_capacity(plain.len() + (plain.len() / 64) * 2);
    for (i, chunk) in plain.as_bytes().chunks(64).enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        if let Ok(s) = std::str::from_utf8(chunk) {
            out.push_str(s);
        }
    }
    out
}

fn xml_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape(s, &mut out);
    out
}
