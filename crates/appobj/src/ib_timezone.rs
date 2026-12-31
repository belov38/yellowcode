use crate::Application;
use crate::meta::{MdKey, MdPath, arg_value};
use crate::model::TypeAtom;
use crate::recordset::text;
use crate::separation_mode::{condition_is_off, session_param_of};
use crate::session::{call_ctx, read_session_param};
use crate::session_info::outside_call;
use crate::txn::CallTxn;
use brace::Node;
use bsl_prim::{Number, fold_name};
use bsl_vm::{Arg, CallResult, Category, CategorySet, Execution, HostError, Registry, Value};
use md_model::MdKind;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

const GLOBAL: &str = "Глобальный контекст";
const GET_RU: &str = "ПолучитьЧасовойПоясИнформационнойБазы";
const GET_EN: &str = "GetInfoBaseTimeZone";
const SET_RU: &str = "УстановитьЧасовойПоясИнформационнойБазы";
const SET_EN: &str = "SetInfoBaseTimeZone";

pub trait ParamsSource: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
}

pub(crate) struct IbTimeZoneState {
    ibparams_tz: Option<String>,
    params_source: Option<Arc<dyn ParamsSource>>,
    shadow: Mutex<HashMap<String, String>>,
    told: Mutex<HashSet<String>>,
}

impl IbTimeZoneState {
    pub(crate) fn new(
        ibparams: Option<&[u8]>,
        params_source: Option<Arc<dyn ParamsSource>>,
    ) -> IbTimeZoneState {
        IbTimeZoneState {
            ibparams_tz: ibparams.and_then(parse_ibparams_tz),
            params_source,
            shadow: Mutex::new(HashMap::new()),
            told: Mutex::new(HashSet::new()),
        }
    }

    fn read_shadow(&self, key: &str) -> Option<String> {
        self.shadow
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned()
    }

    fn write_shadow(&self, key: String, value: Option<String>) {
        let mut map = self.shadow.lock().unwrap_or_else(|e| e.into_inner());
        match value {
            Some(v) => {
                map.insert(key, v);
            }
            None => {
                map.remove(&key);
            }
        }
    }

    fn read_unseparated(&self) -> CallResult<String> {
        if let Some(s) = self.read_shadow("ibparams.inf") {
            return Ok(s);
        }
        if let Some(bytes) = self.read_file("ibparams.inf")? {
            return Ok(self.parsed("ibparams.inf", parse_ibparams_tz(&bytes)));
        }
        Ok(self.ibparams_tz.clone().unwrap_or_default())
    }

    fn read_area(&self, filename: &str) -> CallResult<String> {
        if let Some(s) = self.read_shadow(filename) {
            return Ok(s);
        }
        match self.read_file(filename)? {
            Some(bytes) => Ok(self.parsed(filename, parse_area_tz(&bytes))),
            None => Ok(String::new()),
        }
    }

    fn parsed(&self, name: &str, zone: Option<String>) -> String {
        zone.unwrap_or_else(|| {
            if self
                .told
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(name.to_owned())
            {
                eprintln!(
                    "yellowcode: PARAMS/{name}: no time zone in it, the zone of the server is taken"
                );
            }
            String::new()
        })
    }

    fn read_file(&self, name: &str) -> CallResult<Option<Vec<u8>>> {
        match &self.params_source {
            Some(src) => src.read(name).map_err(|e| not_read(name, &e)),
            None => Ok(None),
        }
    }
}

fn not_read(name: &str, why: &str) -> bsl_vm::CallError {
    HostError::text(
        &format!("Часовой пояс информационной базы не прочитан (PARAMS, {name}: {why})"),
        &format!("The time zone of the infobase is not read (PARAMS, {name}: {why})"),
    )
    .into()
}

pub(crate) fn parse_ibparams_tz(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    let tree = brace::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let fields = tree.as_list()?;
    fields.get(4).and_then(Node::as_str).map(str::to_owned)
}

pub(crate) fn parse_area_tz(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    let tree = brace::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let outer = tree.as_list()?;
    let inner = outer.first()?.as_list()?;
    inner.first().and_then(Node::as_str).map(str::to_owned)
}

enum SepMode {
    None,
    AllUsed(String),
    Partial(String),
}

fn default_value_for_separator(app: &Application, ca: &md_model::MdObject) -> Value {
    if let Some(param_name) = session_param_of(ca, "DataSeparationValue")
        && let Some((_, p)) = app.model().session_param(&param_name)
    {
        return match p.types.single() {
            Some(TypeAtom::Number) => Value::Number(Number::from_i64(0)),
            Some(TypeAtom::String) => Value::from(""),
            Some(TypeAtom::Bool) => Value::Bool(false),
            Some(TypeAtom::Date) => Value::Date(bsl_prim::BslDate::EMPTY),
            _ => Value::Number(Number::from_i64(0)),
        };
    }
    Value::Number(Number::from_i64(0))
}

fn separation_mode(
    app: &Application,
    ex: &mut Execution,
    mut param: impl FnMut(&mut Execution, &str) -> CallResult<Option<Value>>,
) -> CallResult<SepMode> {
    let mut entries: Vec<Option<Value>> = Vec::new();
    let mut all_used = true;

    let indep_seps: Vec<md_model::MdObject> = app
        .model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
        .filter(|o| text(o, "SeparatedDataUse") == Some("Independently"))
        .cloned()
        .collect();

    if indep_seps.is_empty() {
        return Ok(SepMode::None);
    }

    for ca in &indep_seps {
        if condition_is_off(app, ex, ca)? {
            entries.push(Some(default_value_for_separator(app, ca)));
            continue;
        }
        let used = match session_param_of(ca, "DataSeparationUse") {
            Some(use_param) => matches!(param(ex, &use_param)?, Some(Value::Bool(true))),
            None => false,
        };
        if !used {
            all_used = false;
            entries.push(None);
            continue;
        }
        let val = match session_param_of(ca, "DataSeparationValue") {
            Some(val_param) => {
                param(ex, &val_param)?.unwrap_or_else(|| default_value_for_separator(app, ca))
            }
            None => default_value_for_separator(app, ca),
        };
        entries.push(Some(val));
    }

    let filename = calc_area_filename(&entries);
    if all_used {
        Ok(SepMode::AllUsed(filename))
    } else {
        Ok(SepMode::Partial(filename))
    }
}

pub(crate) fn generic_values(values: &[Value]) -> Vec<u8> {
    let mut w = brace::binary::Writer::new(Vec::new());
    for v in values {
        let _ = write_binary_generic_value(&mut w, v);
    }
    w.finish().unwrap_or_default()
}

pub(crate) fn upper_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02X}");
    }
    out
}

pub(crate) fn calc_area_filename(entries: &[Option<Value>]) -> String {
    let mut w = brace::binary::Writer::new(Vec::new());
    for entry in entries {
        match entry {
            None => {
                let _ = w.int(0);
            }
            Some(v) => {
                let _ = w.int(1);
                let _ = write_binary_generic_value(&mut w, v);
            }
        }
    }
    let bytes = w.finish().unwrap_or_default();
    let digest = md5(&bytes);
    let mut out = String::with_capacity("ibparams.inf4D".len() + 32);
    out.push_str("ibparams.inf4D");
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

pub(crate) fn write_binary_generic_value(
    w: &mut brace::binary::Writer<Vec<u8>>,
    v: &Value,
) -> std::io::Result<()> {
    match v {
        Value::Undefined => {
            w.open()?;
            w.str("U")?;
            w.close()
        }
        Value::Null => {
            w.open()?;
            w.str("L")?;
            w.close()
        }
        Value::Bool(b) => {
            w.open()?;
            w.str("B")?;
            w.int(i128::from(*b))?;
            w.close()
        }
        Value::Number(n) => {
            w.open()?;
            w.str("N")?;
            if n.is_integer()
                && let Some(i) = n.to_i64()
            {
                w.int(i128::from(i))?;
            } else {
                w.numeric_text(&n.to_xml_string())?;
            }
            w.close()
        }
        Value::String(s) => {
            w.open()?;
            w.str("S")?;
            w.utf16(s.units())?;
            w.close()
        }
        Value::Date(d) => {
            let p = d.parts();
            let text = format!(
                "{:04}{:02}{:02}{:02}{:02}{:02}",
                p.year, p.month, p.day, p.hour, p.minute, p.second
            );
            w.open()?;
            w.str("D")?;
            w.str(&text)?;
            w.close()
        }
        Value::Object(_) | Value::Type(_) => {
            w.open()?;
            w.str("U")?;
            w.close()
        }
    }
}

pub(crate) fn md5(input: &[u8]) -> [u8; 16] {
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(input.len() + 72);
    msg.extend_from_slice(input);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (slot, word) in m.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *slot = u32::from_le_bytes(*word);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for (i, (&ki, &si)) in K.iter().zip(S.iter()).enumerate() {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let mg = m.get(g).copied().unwrap_or(0);
            let tmp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(ki)
                    .wrapping_add(mg)
                    .rotate_left(si),
            );
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    for (dst, val) in out.as_chunks_mut::<4>().0.iter_mut().zip([a0, b0, c0, d0]) {
        *dst = val.to_le_bytes();
    }
    out
}

pub(crate) fn of_new_session(
    app: &Application,
    ex: &mut Execution,
    area: Option<String>,
) -> CallResult<Option<String>> {
    let zone = match area {
        Some(zone) => zone,
        None => match separation_mode(app, ex, |_, _| Ok(None))? {
            SepMode::None => app.ib_timezone().read_unseparated()?,
            SepMode::AllUsed(filename) => app.ib_timezone().read_area(&filename)?,
            SepMode::Partial(_) => return Ok(None),
        },
    };
    if zone.chars().all(char::is_whitespace) {
        return Ok(None);
    }
    Ok(Some(bsl_stdlib::api::canonical_time_zone(&zone)?))
}

pub(crate) fn of_area(app: &Arc<Application>, ex: &mut Execution) -> CallResult<Option<String>> {
    Ok(
        match separation_mode(app, ex, |ex, name| read_session_param(app, ex, name))? {
            SepMode::AllUsed(filename) => Some(app.ib_timezone().read_area(&filename)?),
            SepMode::None | SepMode::Partial(_) => None,
        },
    )
}

fn allowed_in_separation_error() -> HostError {
    HostError::text(
        "Используются не все независимые разделители. Действие недоступно.",
        "Not all the independent separators are used. Action not available.",
    )
}

pub(crate) fn not_admin_error() -> HostError {
    let mut e = HostError::text(
        "Для выполнения операции необходимо наличие административных прав.",
        "You need administrative rights to perform operation.",
    );
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::ScriptRuntimeError,
        Category::OtherError,
    ]));
    e
}

fn not_exclusive_error() -> HostError {
    HostError::text(
        "Для изменения часового пояса информационной базы необходимо установить монопольный режим",
        "To change the infobase time zone, you must set exclusive mode",
    )
}

fn get_infobase_time_zone(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").raw().into());
    }
    let state = app.ib_timezone();
    let tz = match separation_mode(app, ex, |ex, name| read_session_param(app, ex, name))? {
        SepMode::Partial(_) => return Err(allowed_in_separation_error().into()),
        SepMode::None => state.read_unseparated()?,
        SepMode::AllUsed(filename) => state.read_area(&filename)?,
    };
    if tz.chars().all(char::is_whitespace) {
        Ok(Value::Undefined)
    } else {
        Ok(Value::from(tz.as_str()))
    }
}

fn set_infobase_time_zone(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    if args.len() > 1 {
        return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").raw().into());
    }
    let ctx = call_ctx(ex).ok_or_else(outside_call)?;
    let user = ctx.sess.user().clone();

    if !ex.effective_flags().privileged && !user.no_users {
        let allowed = crate::access_right::session_has_right(
            app,
            &user,
            MdKey::Path(MdPath::Configuration),
            "DataAdministration",
        );
        if allowed != Some(true) {
            return Err(not_admin_error().into());
        }
    }

    let new_tz = match arg_value(ex, args, 0)? {
        Value::Undefined => String::new(),
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(bsl_stdlib::bind::type_mismatch(1).into()),
    };

    let state = app.ib_timezone().clone();
    let mode = separation_mode(app, ex, |ex, name| read_session_param(app, ex, name))?;
    let (key, cur_tz) = match &mode {
        SepMode::None => ("ibparams.inf".to_string(), state.read_unseparated()?),
        SepMode::AllUsed(f) | SepMode::Partial(f) => (f.clone(), state.read_area(f)?),
    };

    if fold_name(&cur_tz) == fold_name(&new_tz) {
        return Ok(Value::Undefined);
    }

    match &mode {
        SepMode::Partial(_) => return Err(allowed_in_separation_error().into()),
        SepMode::None | SepMode::AllUsed(_) => {
            if !crate::exclusive::held(ex) {
                return Err(not_exclusive_error().into());
            }
        }
    }

    if !new_tz.is_empty() {
        let units: Vec<u16> = new_tz.encode_utf16().collect();
        bsl_stdlib::api::validate_time_zone(&units)?;
    }

    let Some(txn) = CallTxn::of_call(ex) else {
        return Err(outside_call().into());
    };
    let prev = state.read_shadow(&key);
    let back = state.clone();
    let key_back = key.clone();
    if !txn.on_rollback(move || back.write_shadow(key_back, prev)) {
        return Err(HostError::not_implemented(
            GLOBAL,
            &format!("{SET_RU}: запись вне транзакции"),
        )
        .into());
    }
    txn.refuse_commit("часовой пояс информационной базы".to_string());
    state.write_shadow(key, Some(new_tz));
    Ok(Value::Undefined)
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let a = app.clone();
    reg.global_fn(
        GET_RU,
        GET_EN,
        Arc::new(move |ex, args| get_infobase_time_zone(&a, ex, args)),
    );
    let a = app.clone();
    reg.global_fn(
        SET_RU,
        SET_EN,
        Arc::new(move |ex, args| set_infobase_time_zone(&a, ex, args)),
    );
}
