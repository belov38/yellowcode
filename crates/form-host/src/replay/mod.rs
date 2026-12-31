use std::sync::Arc;
use yellowcode_core::remote::ClientMachine;
use yellowcode_core::remote::StepClock;
use yellowcode_core::remote::live::{
    CodeWindowMode, FieldChange, FormOwner, ListChosen, RowAction,
};

use appobj::Application;
use serde_json::{Map, Value as J, json};

use crate::proto::wire::InprocWire;
use crate::scenario::{Action, Scenario};

pub mod clock;
mod link;
mod observe;
mod running_jobs;

pub use link::{LinkTarget, link_target};
pub use observe::platform_form_compared;

const HOME_CAPTION: &str = "Начальная страница";
const HOME_CAPTION_85: &str = "Начало";
const ERROR_CAPTION: &str = "1С:Предприятие";

const PLATFORM_CLOSE_QUESTION: &str = "Данные были изменены. Сохранить изменения?";

pub struct Replica {
    pub app: Arc<Application>,
    pub env: Arc<dyn bsl_vm::SessionEnv>,
    pub server_coverage: Option<Arc<bsl_vm::CoverageSink>>,
    pub client_coverage: Option<Arc<bsl_vm::CoverageSink>>,
    pub home_page: bool,
}

struct Window {
    caption: String,
    main: bool,
    home: bool,
    forms: Vec<J>,
    live: Option<usize>,
    error: Option<J>,
    modal: bool,
    lock_owner: bool,
    question: bool,
    blocks_all: bool,
    name: String,
    under: Vec<usize>,
    opener: Option<usize>,
    locks_home: bool,
    v85_secondary: bool,
}

impl Window {
    fn plain(caption: &str, main: bool, home: bool) -> Window {
        Window {
            caption: caption.to_string(),
            main,
            home,
            forms: Vec::new(),
            live: None,
            error: None,
            modal: false,
            lock_owner: false,
            question: false,
            blocks_all: false,
            name: String::new(),
            under: Vec::new(),
            opener: None,
            locks_home: false,
            v85_secondary: false,
        }
    }
}

#[derive(Debug, Clone)]
enum Platform {
    Reread,
    Mark(bool),
    Delete,
    CopyNew,
    ListMark {
        table: String,
        reference: onec_client::Ref,
        new: bool,
    },
    OpenExternal {
        signature: String,
        operation_type: u32,
        kind: onec_client::extmd::ExternalFileKind,
        file_path: String,
        bytes: Vec<u8>,
    },
}

struct Side<'a> {
    r: &'a Replica,
    forms: Option<yellowcode_core::remote::live::LiveForms>,
    jobs: Option<running_jobs::Jobs>,
    opened: Vec<Window>,
    main: Window,
    home: Window,
    pub(crate) home_errors: Vec<String>,
    pending_error: Option<Window>,
    pending_open_events: Vec<(Option<usize>, Vec<onec_client::ClientEvent>)>,
    main_messages: Vec<String>,
    command_messages: Vec<String>,
    focus: Option<(usize, String)>,
    empty_row: Option<(usize, String)>,
    table_row_index: std::collections::HashMap<(usize, String), usize>,
    platform: Option<(usize, Platform)>,
    blind: Option<usize>,
    answers: Vec<String>,
    later_questions: Vec<Window>,
    get_file_shown: bool,
    pick_kept: Option<(usize, String, J)>,
    closing: Option<usize>,
    held: Option<(usize, usize)>,
    held_caption: Option<(usize, String)>,
    row_ids: bool,
    cmi_sections: Option<Vec<onec_client::metadata::MdSection>>,
    active_section: Option<String>,
    func_menu: Vec<onec_client::navcmd::FuncCommand>,
    section_menu_open: bool,
    form_settings_open: bool,
    cmi_form_ids: std::collections::HashMap<usize, String>,
    record_forms: std::collections::HashMap<usize, onec_client::dlist::RecordKey>,
    today: (i64, u32, u32),
    stand_root: Option<std::path::PathBuf>,
    drawn: bool,
}

pub fn replay(r: &Replica, s: &Scenario) -> Vec<J> {
    replay_in_process(r, s, None)
}

#[doc(hidden)]
pub fn replay_by_step_clock(r: &Replica, s: &Scenario) -> Vec<J> {
    replay_in_process(r, s, Some(StepClock::default()))
}

fn replay_in_process(r: &Replica, s: &Scenario, clock: Option<StepClock>) -> Vec<J> {
    let wire = InprocWire::start(
        r.app.clone(),
        r.env.clone(),
        bsl_vm::ExecOptions {
            coverage: r.server_coverage.clone(),
            ..bsl_vm::ExecOptions::default()
        },
    );
    replay_run(r, s, wire, "replica", &ClientMachine::default(), clock)
}

pub fn replay_over(
    r: &Replica,
    s: &Scenario,
    wire: impl onec_client::Wire + 'static,
    side_name: &str,
) -> Vec<J> {
    replay_over_on(r, s, wire, side_name, &ClientMachine::default())
}

pub fn replay_over_on(
    r: &Replica,
    s: &Scenario,
    wire: impl onec_client::Wire + 'static,
    side_name: &str,
    machine: &ClientMachine,
) -> Vec<J> {
    replay_run(r, s, wire, side_name, machine, None)
}

fn replay_run(
    r: &Replica,
    s: &Scenario,
    wire: impl onec_client::Wire + 'static,
    side_name: &str,
    machine: &ClientMachine,
    clock: Option<StepClock>,
) -> Vec<J> {
    let jobs = s.job.clone().map(|sign| {
        std::sync::Arc::new(std::sync::Mutex::new(running_jobs::RunningJobs::new(sign)))
    });
    let wire = running_jobs::Watched {
        inner: wire,
        jobs: jobs.clone(),
    };
    let mut side = Side::start(
        r,
        wire,
        opens_home_page(r.home_page, s),
        !by_client(s),
        machine,
        clock,
    );
    side.jobs = jobs;
    side.row_ids = by_client(s);
    side.drawn = s
        .actions
        .iter()
        .any(|a| crate::scenario::DRAWN_ACTIONS.contains(&a.kind.as_str()));
    if let Some(f) = side.forms.as_mut() {
        f.set_drawn(side.drawn);
    }
    let mut out = vec![json!({
        "format": crate::scenario::OBSERVATION_FORMAT, "id": s.id, "side": side_name,
        "started_utc": "1970-01-01T00:00:00Z",
    })];
    for e in &side.home_errors {
        eprintln!("{}: the home page: {e}", s.id);
    }
    let mut start_fail = None;
    let start_settled = side.settle_step(s.settle, &mut start_fail);
    out.push(side.line(0, "start", start_fail, start_settled));
    let stand = Stand::write(s);
    side.stand_root = stand.root.clone();
    for (k, a) in s.actions.iter().enumerate() {
        let started = std::time::Instant::now();
        side.answers = s.actions.get(k + 1).map(answers_of).unwrap_or_default();
        if let Some(f) = side.forms.as_mut() {
            let chosen = stand.chosen(a, f.path_separator());
            f.set_files(chosen);
        }
        let mut fail = None;
        side.run_notification_tick(&mut fail);
        fail = side.act(a).err().or(fail);
        side.show_notification_errors(&mut fail);
        side.flush_open_events();
        side.drop_closed_windows();
        let settled = side.settle_step(s.settle, &mut fail);
        let mut line = side.line(k as u32 + 1, &a.kind, fail, settled);
        if let Some(o) = line.as_object_mut() {
            o.insert("ms".into(), json!(started.elapsed().as_millis() as u64));
        }
        out.push(line);
    }
    if let Some(f) = side.forms.as_mut() {
        for w in &side.opened {
            if let Some(k) = w.live {
                f.close(k);
            }
        }
    }
    out
}

struct Stand {
    root: Option<std::path::PathBuf>,
}

impl Stand {
    fn write(s: &Scenario) -> Stand {
        if s.stand.is_empty() {
            return Stand { root: None };
        }
        static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir()
            .join(format!("form-stand-{}-{n}", std::process::id()))
            .join("stand");
        match s.write_stand(&root) {
            Ok(()) => Stand { root: Some(root) },
            Err(e) => {
                eprintln!("{}: the stand is not written: {e}", s.id);
                Stand { root: None }
            }
        }
    }

    fn chosen(&self, a: &Action, sep: &str) -> Option<Vec<String>> {
        let (root, files) = (self.root.as_ref()?, a.files.as_ref()?);
        let root = root.to_string_lossy();
        Some(
            files
                .iter()
                .map(|p| format!("{root}{sep}{}", p.replace('/', sep)))
                .collect(),
        )
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        if let Some(dir) = self.root.as_ref().and_then(|r| r.parent()) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn answers_of(a: &Action) -> Vec<String> {
    match a.kind.as_str() {
        "answer" => match (&a.button, a.index) {
            (Some(b), _) => vec![b.clone()],
            (None, Some(i)) => vec![(i + 1).to_string()],
            (None, None) => Vec::new(),
        },
        "close_all" => {
            let n = a.answer.unwrap_or(0) + 1;
            vec![format!("close_all:{n}"); a.max.unwrap_or(8) as usize]
        }
        _ => Vec::new(),
    }
}

fn object_of_title(title: &str) -> &str {
    match title.rsplit_once(" (") {
        Some((head, tail)) if tail.ends_with(')') => head,
        _ => title,
    }
}

const FORM_SETTINGS: &str = "0:198ea630-fda2-4cda-8a23-f999f4c67ee6";
const REPORT_PRINT: &str = "0:a11fe36e-0b45-4c07-80b3-2346b660a51e";
const REPORT_SAVE: &str = "0:a6d73055-3730-42e7-8934-3145ee987141";
const SHEET_FIND: &str = "0cf34151-92d3-42fd-954f-5938433908a4";
const SHEET_FIND_NEXT: &str = "29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb";
const SHEET_FIND_PREVIOUS: &str = "474180f3-c5bd-49bf-bfd4-fddb03918295";

const OBJECT_DELETE: &str = "0:c32d43de-b820-49d0-bf7a-d70829f48f40";

fn list_standard_command(command: &str) -> Option<&'static str> {
    let uuid = command.strip_prefix("0:")?;
    Some(match uuid {
        "6886601d-276c-4d3f-af0a-05c586025608" => "Change",
        "342c531d-dc73-458a-8ac4-6a746916a33b" => "Copy",
        "2e86453d-8958-4c9a-a1b4-b15215eedc2e" => "SetDeletionMark",
        "3dd3bd8a-ac1e-44d6-ac83-e7802642a5e2" => "Delete",
        "1cc781aa-f32b-4dc7-996a-6c38c3deda5c" => "Delete",
        "fd8f031f-c168-4e1b-8b0c-15eb3057e688" => "Refresh",
        "d603a249-6eb3-4e38-bb2d-a8a86a8ab156" => "StandardSettings",
        _ => return None,
    })
}

type LockEntry = (Option<usize>, bool, bool, Option<usize>, bool);

fn window_locks(
    opened: &[LockEntry],
    owner: impl Fn(usize) -> FormOwner,
    v85: bool,
) -> (Vec<usize>, bool) {
    let mut locked = Vec::new();
    let mut home = false;
    for (i, &(live, modal, lock_owner, opener, locks_home)) in opened.iter().enumerate() {
        let Some(k) = live else {
            continue;
        };
        if modal {
            locked.extend(i + 1..opened.len());
            home = true;
        } else if lock_owner {
            match owner(k) {
                FormOwner::Form(o) => {
                    if let Some(pos) = opened.iter().position(|x| x.0 == Some(o)) {
                        locked.push(pos);
                    } else if let Some(op) = opener {
                        locked.extend(opened.iter().position(|x| x.0 == Some(op)));
                    } else if locks_home {
                        home = true;
                    }
                }
                FormOwner::Item { form, .. } => {
                    if let Some(pos) = opened.iter().position(|x| x.0 == Some(form)) {
                        locked.push(pos);
                    } else if let Some(op) = opener {
                        locked.extend(opened.iter().position(|x| x.0 == Some(op)));
                    } else if locks_home {
                        home = true;
                    }
                }
                FormOwner::Scenario if v85 => {
                    if let Some(op) = opener {
                        locked.extend(opened.iter().position(|x| x.0 == Some(op)));
                    } else if locks_home {
                        home = true;
                    }
                }
                FormOwner::Scenario => home = true,
                _ => {
                    if let Some(o) = opener {
                        locked.extend(opened.iter().position(|x| x.0 == Some(o)));
                    } else if locks_home {
                        home = true;
                    }
                }
            }
        }
    }
    locked.sort_unstable();
    locked.dedup();
    (locked, home)
}

const TM_SNAPSHOT_PERIOD: std::time::Duration = std::time::Duration::from_secs(2);

const ITEMS_NOT_READ: &str = "the items of the form were not read";

fn blocked_form(form: &J) -> J {
    json!({"blocked": true, "current": null, "enabled": null, "items": [], "modified": null,
        "name": form["name"].clone(), "readonly": null, "title": form["title"].clone()})
}

fn block_forms(w: &mut J) {
    if let Some(J::Array(fs)) = w.get_mut("forms") {
        for f in fs.iter_mut() {
            *f = blocked_form(f);
        }
    }
}

fn is_message_box(name: &str) -> bool {
    matches!(name, "MessageBox" | "MessageBox85")
}

fn question_window(text: &str, title: &str, buttons: &[String], v85: bool) -> Window {
    if v85 {
        message_box_85_window(text, title, buttons)
    } else {
        dialog_window("MessageBox", Some(text), title, buttons)
    }
}

fn message_box_85_window(text: &str, title: &str, buttons: &[String]) -> Window {
    let title = if title.is_empty() {
        ERROR_CAPTION
    } else {
        title
    };
    let msg = text.replace("\r\n", " ").replace('\n', " ");
    let mut items = vec![
        json!({"d": 0, "t": "group", "name": "IconGroup", "title": "Icon group", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 1, "t": "group", "name": "IconGroupInner", "title": "Icon group inner", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 2, "t": "decoration", "name": "Icon", "title": "Icon", "kind": "Картинка", "visible": true, "enabled": true, "readonly": true}),
        json!({"d": 0, "t": "group", "name": "Content", "title": "Content", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 1, "t": "group", "name": "MessageContentGroup", "title": "Message content group", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 2, "t": "decoration", "name": "Title", "title": "Title", "kind": "Надпись", "visible": false, "enabled": false, "readonly": true}),
        json!({"d": 2, "t": "group", "name": "MessageGroup", "title": "Message group", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 3, "t": "group", "name": "MessagePages", "title": "MessagePages", "kind": "Страницы", "visible": true, "enabled": true, "readonly": false, "page": "MessagePage"}),
        json!({"d": 4, "t": "group", "name": "MessagePage", "title": "MessagePage", "kind": "Страница", "visible": true, "enabled": true, "readonly": false, "page": null}),
        json!({"d": 5, "t": "decoration", "name": "Message", "title": msg, "kind": "Надпись", "visible": true, "enabled": true, "readonly": true}),
        json!({"d": 1, "t": "group", "name": "BottomGroup", "title": "Bottom group", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 2, "t": "group", "name": "HyperlinkGroup", "title": "HyperlinkGroup", "kind": "Обычная группа", "visible": false, "enabled": true, "readonly": true, "page": null}),
        json!({"d": 3, "t": "decoration", "name": "Hyperlink", "title": "Hyperlink", "kind": "Надпись", "visible": false, "enabled": false, "readonly": true}),
        json!({"d": 3, "t": "decoration", "name": "HyperlinkRightSpacer", "title": "HyperlinkRightSpacer", "kind": "Надпись", "visible": false, "enabled": false, "readonly": true}),
        json!({"d": 2, "t": "group", "name": "Buttons", "title": "Buttons", "kind": "Обычная группа", "visible": true, "enabled": true, "readonly": true, "page": null}),
    ];
    for (i, b) in buttons.iter().enumerate() {
        items.push(json!({
            "check": false, "d": 3, "enabled": true, "kind": "Обычная кнопка",
            "name": format!("Button{i}"), "t": "button", "title": b, "visible": true
        }));
    }
    for i in buttons.len()..=9 {
        items.push(json!({
            "check": false, "d": 3, "enabled": false, "kind": "Обычная кнопка",
            "name": format!("Button{i}"), "t": "button", "title": format!("Command{}", i.min(8)),
            "visible": false
        }));
    }
    let f = json!({"name": "MessageBox85", "title": title, "blocked": false, "current": "Button0", "enabled": true,
        "modified": false, "readonly": false, "items": items});
    Window {
        caption: title.to_string(),
        main: false,
        home: false,
        forms: vec![f],
        live: None,
        error: None,
        modal: false,
        lock_owner: false,
        question: true,
        blocks_all: false,
        name: "MessageBox85".into(),
        under: Vec::new(),
        opener: None,
        locks_home: false,
        v85_secondary: false,
    }
}

fn platform_message(text: &str, v85: bool) -> Window {
    platform_message_titled(text, ERROR_CAPTION, v85)
}

fn platform_message_titled(text: &str, title: &str, v85: bool) -> Window {
    if v85 {
        return message_box_85_window(text, title, &["OK".to_string()]);
    }
    let mut w = question_window(text, title, &["OK".to_string()], false);
    if let Some(J::Array(items)) = w.forms.first_mut().and_then(|f| f.get_mut("items")) {
        for i in 1..=9 {
            items.push(json!({"check": false, "d": 3, "enabled": false, "kind": "Обычная кнопка",
                "name": format!("Button{i}"), "t": "button", "title": format!("Command{}", i.min(8)),
                "visible": false}));
        }
    }
    w
}

fn security_warning_window(text: &str) -> Window {
    let mut w = question_window(
        text,
        ERROR_CAPTION,
        &["Да".to_string(), "Нет".to_string()],
        false,
    );
    if let Some(f) = w.forms.first_mut() {
        if let Some(obj) = f.as_object_mut() {
            obj.insert("current".into(), json!("Button1"));
        }
        if let Some(J::Array(items)) = f.get_mut("items") {
            for i in 2..=9 {
                items.push(json!({"check": false, "d": 3, "enabled": false, "kind": "Обычная кнопка",
                    "name": format!("Button{i}"), "t": "button", "title": format!("Command{}", i.min(8)),
                    "visible": false}));
            }
        }
    }
    w
}

fn first_row_target(v85: bool, inside: bool, walked: usize) -> usize {
    usize::from(v85 && inside && walked > 9)
}

fn is_file_open_menu(a: &Action) -> bool {
    let is_open = a.then.as_deref().is_some_and(|t| {
        t.len() == 2 && t[0] == "Файл" && (t[1] == "Открыть..." || t[1] == "Открыть")
    });
    let has_ext = a
        .files
        .as_deref()
        .and_then(|f| f.first())
        .and_then(|p| onec_client::extmd::ExternalFileKind::from_path(p))
        .is_some();
    is_open && has_ext
}

fn choice_window(title: &str, buttons: &[String]) -> Window {
    dialog_window("ValueListChoice", None, title, buttons)
}

fn asked_window(kind: &str, text: &str, title: &str, buttons: &[String], v85: bool) -> Window {
    if is_choice(kind) {
        choice_window(title, buttons)
    } else {
        question_window(text, title, buttons, v85)
    }
}

fn choosing_element(newest: Option<&Window>) -> bool {
    newest.is_some_and(|w| w.question && w.name == "ValueListChoice")
}

fn is_choice(kind: &str) -> bool {
    matches!(
        kind,
        "ВыбратьЭлемент" | "ВыбратьЭлементАсинх" | "ПоказатьВыборЭлемента"
    )
}

const ADDITION_TYPE: &str = "Тестируемое дополнение элемента формы";
const INVISIBLE: &str =
    "Невидимый пользователю элемент управления не может выполнять интерактивные действия.";
const BLIND: &str = "exception: Недоступный пользователю элемент управления не может выполнять интерактивные действия.";

fn dialog_window(name: &str, text: Option<&str>, title: &str, buttons: &[String]) -> Window {
    let title = if title.is_empty() {
        ERROR_CAPTION
    } else {
        title
    };
    let mut items: Vec<J> = text
        .map(|text| {
            json!({"d": 5, "enabled": true, "kind": "Надпись", "name": "Message", "readonly": true,
            "t": "decoration", "title": text.replace("\r\n", " ").replace('\n', " "), "visible": true})
        })
        .into_iter()
        .collect();
    for (i, b) in buttons.iter().enumerate() {
        items.push(
            json!({"check": false, "d": 3, "enabled": true, "kind": "Обычная кнопка",
            "name": format!("Button{i}"), "t": "button", "title": b, "visible": true}),
        );
    }
    let f = json!({"name": name, "title": title, "blocked": false, "current": "Button0", "enabled": true,
        "modified": false, "readonly": false, "items": items});
    Window {
        caption: title.to_string(),
        main: false,
        home: false,
        forms: vec![f],
        live: None,
        error: None,
        modal: false,
        lock_owner: false,
        question: true,
        blocks_all: false,
        name: name.into(),
        under: Vec::new(),
        opener: None,
        locks_home: false,
        v85_secondary: false,
    }
}

impl Window {
    fn modal_dialog(&self) -> bool {
        self.question && (is_message_box(&self.name) || self.name == "Period")
    }
}

fn no_such_button(w: &Window, answer: Option<&String>) -> Result<(), String> {
    let Some(a) = answer else {
        return Ok(());
    };
    if !is_message_box(&w.name) {
        return Ok(());
    }
    let (is_close_all, a) = match a.strip_prefix("close_all:") {
        Some(rest) => (true, rest),
        None => (false, a.as_str()),
    };
    let titles: Vec<&str> = w
        .forms
        .iter()
        .flat_map(|f| f["items"].as_array().into_iter().flatten())
        .filter(|i| i["t"] == "button" && (is_close_all || i["visible"] == true))
        .filter_map(|i| i["title"].as_str())
        .collect();
    if titles.is_empty() {
        return Ok(());
    }
    let hit = match a.trim().parse::<usize>() {
        Ok(n) => n >= 1 && n <= titles.len(),
        Err(_) => titles
            .iter()
            .any(|t| bsl_prim::fold_name(t) == bsl_prim::fold_name(a.trim())),
    };
    if hit {
        Ok(())
    } else {
        Err(format!("the window {} has no button {a}", w.name))
    }
}

fn open_params(a: &Action) -> Result<Vec<(String, onec_client::Value)>, String> {
    let Some(params) = a.params.as_ref() else {
        return Ok(Vec::new());
    };
    params
        .iter()
        .map(|(name, v)| {
            yellowcode_core::remote::Param::parse_json(&v.to_string())
                .map(|p| (name.clone(), p.into_value()))
                .map_err(|e| format!("open: the parameter {name}: {e}"))
        })
        .collect()
}

fn messages_of(view: &onec_client::FormView) -> Vec<String> {
    let mut out: Vec<String> = view
        .opening_messages
        .iter()
        .map(|m| m.text.clone())
        .collect();
    for r in &view.runs {
        match r {
            onec_client::Ran::Call(i) => {
                if let Some(c) = view.calls.get(*i) {
                    out.extend(c.messages.iter().map(|m| m.text.clone()));
                }
            }
            onec_client::Ran::Client(i) => {
                let Some(c) = view.clients.get(*i) else {
                    continue;
                };
                for e in &c.events {
                    match e {
                        onec_client::ClientEvent::Output { kind, text } if kind == "Сообщить" => {
                            out.push(text.clone())
                        }
                        onec_client::ClientEvent::Call(j) => {
                            if let Some(c) = view.calls.get(*j) {
                                out.extend(c.messages.iter().map(|m| m.text.clone()));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

fn by_client(s: &Scenario) -> bool {
    s.driver.as_deref() == Some(crate::scenario::CLIENT_DRIVER)
}

fn opens_home_page(asked: bool, s: &Scenario) -> bool {
    asked && !by_client(s)
}

fn added_form_command(cfg: &md_model::Configuration, form: &str, item: &str) -> Option<String> {
    let mut parts = form.split('.');
    let (word, name, _, form_name) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let kind = appobj::model::ObjKind::from_word(word)?;
    let owner = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind.md_kind() && o.name == name)?;
    let id = owner.forms.iter().find(|f| f.name == form_name)?.id;
    let text = crate::proto::descr::form_xml_text(cfg, id)?;
    crate::proto::elements::added_commands(&text)
        .into_iter()
        .map(|a| a.command)
        .find(|c| {
            c.strip_prefix("Form.Command.")
                .is_some_and(|n| item == format!("Форма{n}"))
        })
}

fn list_new_object(
    cfg: &md_model::Configuration,
    form: &str,
    table: &str,
) -> Option<(String, md_model::MdKind, bool)> {
    let mut parts = form.split('.');
    let (word, name, _, form_name) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let kind = appobj::model::ObjKind::from_word(word)?;
    let owner = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind.md_kind() && o.name == name)?;
    let id = owner.forms.iter().find(|f| f.name == form_name)?.id;
    let desc = crate::proto::descr::form_desc(cfg, id)?;
    let text = crate::proto::descr::form_xml_text(cfg, id)?;
    fn find<'i>(items: &'i [form_model::Item], name: &str) -> Option<&'i form_model::Item> {
        items.iter().find_map(|it| {
            if it.name == name && matches!(it.kind, form_model::ItemKind::Table) {
                Some(it)
            } else {
                find(&it.children, name)
            }
        })
    }
    let item = find(&desc.items, table)?;
    let path = item.props.data_path.as_deref()?;
    let attr = desc.attributes.iter().find(|a| a.name == path)?;
    let doc = xml_tree::parse(&text).ok()?;
    let manual = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(path))
        .and_then(|a| {
            a.descendants()
                .find(|n| n.tag_name().name() == "ManualQuery")
        })
        .and_then(|n| n.text())
        .is_some_and(|t| t.trim() == "true");
    if manual {
        return None;
    }
    let (word, name) = attr.main_table.as_deref()?.split_once('.')?;
    let kind = appobj::model::ObjKind::from_word(word)?.md_kind();
    let main = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)?;
    let handled = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Table" && n.attribute("name") == Some(table))
        .is_some_and(|t| {
            t.children()
                .filter(|c| c.tag_name().name() == "Events")
                .flat_map(|e| e.children())
                .any(|e| e.attribute("name") == Some("BeforeAddRow"))
        });
    Some((main.id.to_string(), main.kind, handled))
}

fn drawn_rows(form: &mut J, rows: &onec_client::DrawnRows) {
    let Some(items) = form.get_mut("items").and_then(J::as_array_mut) else {
        return;
    };
    for (table, cols) in rows {
        let Some(at) = items
            .iter()
            .position(|i| i["t"] == "table" && i["name"] == table.as_str())
        else {
            continue;
        };
        let depth = items[at]["d"].as_u64().unwrap_or(0);
        let mut row = serde_json::Map::new();
        for o in items[at + 1..].iter() {
            if o["d"].as_u64().unwrap_or(0) <= depth {
                break;
            }
            let (Some(name), Some(title)) = (o["name"].as_str(), o["title"].as_str()) else {
                continue;
            };
            if o["t"] != "field"
                || o["visible"] != json!(true)
                || title.is_empty()
                || name.contains("Картинка")
            {
                continue;
            }
            let suffix = name.strip_prefix(table.as_str()).unwrap_or(name);
            let text = cols
                .iter()
                .find(|(c, _)| *c == suffix)
                .map_or("", |(_, t)| t.as_str());
            row.insert(title.to_string(), json!(text));
        }
        let check_boxes: Vec<usize> = (at + 1..items.len())
            .take_while(|&i| items[i]["d"].as_u64().unwrap_or(0) > depth)
            .filter(|&i| items[i]["t"] == "field" && items[i]["kind"] == "Поле флажка")
            .collect();
        for i in check_boxes {
            if let Some(t) = items[i]["title"].as_str().and_then(|t| row.get(t)).cloned() {
                items[i]["text"] = t;
            }
        }
        items[at]["row"] = J::Object(row);
    }
}

fn current_rows(form: &mut J, c: &onec_client::CurrentView) {
    let Some(items) = form.get_mut("items").and_then(J::as_array_mut) else {
        return;
    };
    for it in items {
        if it.get("t").and_then(J::as_str) != Some("table") {
            continue;
        }
        let name = it.get("name").and_then(J::as_str).unwrap_or_default();
        let row = c
            .tables
            .iter()
            .find(|t| t.table == name)
            .and_then(|t| t.row.as_ref())
            .map(|v| match v {
                onec_client::Value::Number(d) => json!({"id": d.to_string()}),
                onec_client::Value::String(t) => json!({"id": t}),
                other => json!({"id": format!("{other:?}")}),
            });
        if let (Some(row), Some(o)) = (row, it.as_object_mut()) {
            o.insert("row".into(), row);
        }
    }
}

impl<'a> Side<'a> {
    fn start(
        r: &'a Replica,
        wire: impl onec_client::Wire + 'static,
        home_page: bool,
        start_client: bool,
        machine: &ClientMachine,
        clock: Option<StepClock>,
    ) -> Side<'a> {
        let cfg = &r.app.model().config;
        let now = clock::session_now(&r.app, r.env.clone()).parts();
        let today = (i64::from(now.year), now.month, now.day);
        let mut side = Side {
            r,
            forms: None,
            jobs: None,
            opened: Vec::new(),
            main: Window::plain(&observe::config_synonym(cfg), true, false),
            home: Window::plain(HOME_CAPTION, false, true),
            home_errors: Vec::new(),
            pending_error: None,
            pending_open_events: Vec::new(),
            main_messages: Vec::new(),
            command_messages: Vec::new(),
            focus: None,
            empty_row: None,
            table_row_index: std::collections::HashMap::new(),
            platform: None,
            blind: None,
            answers: Vec::new(),
            closing: None,
            held: None,
            held_caption: None,
            later_questions: Vec::new(),
            get_file_shown: false,
            pick_kept: None,
            row_ids: false,
            cmi_sections: None,
            active_section: None,
            func_menu: Vec::new(),
            section_menu_open: false,
            form_settings_open: false,
            cmi_form_ids: std::collections::HashMap::new(),
            record_forms: std::collections::HashMap::new(),
            today,
            stand_root: None,
            drawn: false,
        };
        let base = onec_client::Wire::base_location(&wire).map(str::to_string);
        let mut session = onec_client::Session::new(wire);
        let logged = session.login_plain(&onec_client::session::login_query(
            1,
            &onec_client::session::new_cln_id(),
            &onec_client::session::client_nm(),
        ));
        if logged.is_ok() {
            let mut forms =
                yellowcode_core::remote::live::LiveForms::new(session, r.client_coverage.clone());
            forms.set_persist_idle(true);
            if let Some(clock) = clock {
                forms.set_step_clock(clock);
            }
            forms.set_clock(r.env.clone());
            forms.set_client_machine(machine.clone());
            if let Some(b) = &base {
                forms.set_connection(b);
            }
            let app = r.app.clone();
            forms.set_input_filter(std::sync::Arc::new(move |v| {
                observe::hidden_for_input(&app, v)
            }));
            if start_client && let Err(e) = forms.start() {
                side.home_errors
                    .push(format!("the start of the client: {e}"));
            }
            let start_events = forms.take_command_events();
            side.forms = Some(forms);
            if let Err(e) = side.adopt_windows() {
                side.home_errors
                    .push(format!("the start of the client: {e}"));
            }
            side.show_asked_events(None, &start_events);
        }
        if side.is_v85() {
            side.home.caption = HOME_CAPTION_85.into();
        }
        let mut home = if home_page {
            observe::home_forms(cfg)
        } else {
            Vec::new()
        };
        if side.is_v85() && home.len() > 1 {
            home.truncate(1);
        }
        let mut home_known = Vec::new();
        for name in &home {
            match side.open_target(onec_client::FormTarget::Form(name.clone()), &[]) {
                Ok(w) if w.error.is_none() => {
                    let (form, _) = side.form_json(&w);
                    side.home.forms.extend(form);
                    if let (Some(k), Some(f)) = (w.live, side.forms.as_mut()) {
                        home_known.extend(f.home_form_of(k));
                        f.close(k);
                    }
                }
                Ok(w) => {
                    side.home_errors.push(format!("{name}: {:?}", w.error));
                    side.opened.insert(0, w);
                }
                Err(e) => side.home_errors.push(format!("{name}: {e}")),
            }
        }
        if home_page && side.is_v85() && side.home.forms.is_empty() && side.forms.is_some() {
            let enable_choice = side
                .forms
                .as_ref()
                .and_then(|f| f.session())
                .is_some_and(|s| s.desktop_avail_form_count() != 0);
            match side.open_target(
                onec_client::FormTarget::Form("sysForm:G5HomePlaceholder".to_string()),
                &[(
                    "EnableChoice".into(),
                    onec_client::Value::Bool(enable_choice),
                )],
            ) {
                Ok(w) if w.error.is_none() => {
                    let (form, _) = side.form_json(&w);
                    side.home.forms.extend(form);
                    if let (Some(k), Some(f)) = (w.live, side.forms.as_mut()) {
                        home_known.extend(f.home_form_of(k));
                        f.close(k);
                    }
                }
                Ok(w) => side
                    .home_errors
                    .push(format!("G5HomePlaceholder: {:?}", w.error)),
                Err(e) => side.home_errors.push(format!("G5HomePlaceholder: {e}")),
            }
        }
        side.flush_open_events();
        if let Some(f) = side.forms.as_mut() {
            let _ = f.take_interface_refreshed();
            if home_page {
                f.set_home_forms(home_known);
            } else {
                f.set_home_forms(
                    observe::home_form_ids(cfg)
                        .into_iter()
                        .map(|(name, id)| yellowcode_core::remote::HomeForm {
                            name,
                            id,
                            title: None,
                        })
                        .collect(),
                );
            }
        }
        side
    }

    fn form_json(&mut self, w: &Window) -> (Vec<J>, Vec<String>) {
        let Some(k) = w.live else {
            return (w.forms.clone(), Vec::new());
        };
        let Some(forms) = self.forms.as_mut() else {
            return (Vec::new(), Vec::new());
        };
        let Some(mut view) = forms.view(k) else {
            return (Vec::new(), Vec::new());
        };
        if let Some(s) = forms.session_mut() {
            through_ref_cells(&self.r.app.model().config, &mut view, s);
        }
        let refs = observe::refs_of(&view);
        let pres = match forms.session_mut() {
            Some(s) if !refs.is_empty() => s.presentations(&refs).ok(),
            _ => None,
        };
        let mut form = observe::form(&self.r.app, &view, pres.as_ref(), self.row_ids, self.today);
        if let Some((pk, item, text)) = &self.pick_kept
            && *pk == k
            && let Some(it) = form
                .get_mut("items")
                .and_then(J::as_array_mut)
                .and_then(|items| items.iter_mut().find(|i| i["name"] == item.as_str()))
        {
            it["text"] = text.clone();
        }
        if self.blind == Some(k) {
            return (vec![blocked_form(&form)], messages_of(&view));
        }
        if let Some((f, item)) = &self.focus
            && *f == k
            && let Some(o) = form.as_object_mut()
        {
            o.insert("current".into(), json!(item));
        }
        if self.row_ids
            && let Some(c) = &view.current
        {
            current_rows(&mut form, c);
        }
        if let Some(rows) = forms.list_settings_rows(k) {
            drawn_rows(&mut form, &rows);
        }
        let mut messages = messages_of(&view);
        if let Some((hk, said)) = self.held
            && hk == k
        {
            messages.truncate(said);
        }
        (vec![form], messages)
    }

    fn window_json(&mut self, w: &Window, messages: &mut Vec<String>) -> J {
        let (mut forms, m) = self.form_json(w);
        if let Some((k, held)) = &self.held_caption
            && w.live == Some(*k)
            && let Some(o) = forms.first_mut().and_then(J::as_object_mut)
            && o.contains_key("title")
        {
            o.insert("title".into(), J::from(held.as_str()));
        }
        messages.extend(m);
        let caption = match (w.under.first(), w.live) {
            (Some(&bottom), _) => {
                let base = self.live_window(bottom);
                self.form_json(&base)
                    .0
                    .first()
                    .and_then(|f| f.get("title"))
                    .and_then(J::as_str)
                    .unwrap_or_default()
                    .to_string()
            }
            (None, Some(_)) => forms
                .first()
                .and_then(|f| f.get("title"))
                .and_then(J::as_str)
                .unwrap_or_default()
                .to_string(),
            (None, None) => w.caption.clone(),
        };
        let caption = match &self.held_caption {
            Some((k, held)) if w.live == Some(*k) => held.clone(),
            _ => caption,
        };
        json!({"caption": caption, "forms": forms, "home": w.home, "main": w.main})
    }

    fn observe_state(&mut self) -> (J, Vec<String>, J, Vec<J>) {
        let error = self
            .opened
            .iter()
            .find_map(|w| w.error.clone())
            .unwrap_or(J::Null);
        if self
            .forms
            .as_mut()
            .is_some_and(yellowcode_core::remote::live::LiveForms::take_interface_refreshed)
        {
            for w in &mut self.opened {
                if w.lock_owner
                    && let Some(k) = w.live
                    && self
                        .forms
                        .as_ref()
                        .is_some_and(|f| f.owner(k) == FormOwner::Scenario)
                {
                    w.lock_owner = false;
                }
            }
        }
        let mut messages = Vec::new();
        let opened = std::mem::take(&mut self.opened);
        let mut windows: Vec<J> = opened
            .iter()
            .map(|w| self.window_json(w, &mut messages))
            .collect();
        let active = match (opened.first(), opened.get(1)) {
            (Some(e), Some(m)) if e.error.is_some() && m.modal => windows
                .get(1)
                .and_then(|w| w.get("caption").cloned())
                .unwrap_or(J::Null),
            _ => J::Null,
        };
        let v85 = self.is_v85();
        let question = opened.first().is_some_and(Window::modal_dialog);
        let under_error = opened.first().is_some_and(|w| w.error.is_some());
        let choosing = self.blind.is_some() || choosing_element(opened.first());
        let v85_modal_idx = v85
            .then(|| {
                opened
                    .iter()
                    .position(|w| w.modal_dialog() || w.blocks_all || w.error.is_some())
            })
            .flatten();
        if self.section_menu_open || self.form_settings_open {
            for w in &mut windows {
                block_forms(w);
            }
        }
        if v85 {
            if let Some(m) = v85_modal_idx {
                for w in windows.iter_mut().skip(m + 1) {
                    block_forms(w);
                }
            }
        } else if question || opened.first().is_some_and(|w| w.blocks_all) {
            for w in windows.iter_mut().skip(1) {
                block_forms(w);
            }
        }
        if self.blind.is_some() {
            for w in &mut windows {
                let choice = w["forms"]
                    .as_array()
                    .is_some_and(|fs| fs.iter().any(|f| f["name"] == "ValueListChoice"));
                if !choice {
                    block_forms(w);
                }
            }
        }
        let (locked, home_locked) = window_locks(
            &opened
                .iter()
                .map(|w| {
                    (
                        w.under.first().copied().or(w.live),
                        w.modal,
                        w.lock_owner,
                        w.opener,
                        w.locks_home,
                    )
                })
                .collect::<Vec<_>>(),
            |k| self.forms.as_ref().map_or(FormOwner::Other, |f| f.owner(k)),
            v85,
        );
        for j in locked {
            if let Some(x) = windows.get_mut(j) {
                block_forms(x);
            }
        }
        self.opened = opened;
        let caption = self.main_caption();
        let main = Window::plain(&caption, true, false);
        let main_json = self.window_json(&main, &mut messages);
        if !under_error
            && !self.command_messages.is_empty()
            && self
                .forms
                .as_mut()
                .and_then(|f| f.session_mut())
                .is_some_and(|s| s.has_home_page())
        {
            messages.splice(0..0, self.command_messages.iter().cloned());
        }
        if !under_error
            && !self.main_messages.is_empty()
            && self
                .forms
                .as_mut()
                .and_then(|f| f.session_mut())
                .is_some_and(|s| s.has_home_page())
        {
            messages.splice(0..0, self.main_messages.iter().cloned());
        }
        let home_json = if !self.home.forms.is_empty() {
            let mut home = json!({"caption": self.home.caption, "forms": self.home.forms, "home": true, "main": false});
            if question
                || under_error
                || v85_modal_idx.is_some()
                || home_locked
                || choosing
                || self.section_menu_open
                || self.form_settings_open
            {
                block_forms(&mut home);
            }
            Some(home)
        } else {
            None
        };
        let (active, windows) = if v85 {
            let mut top_level = Vec::new();
            let mut regular = Vec::new();
            for (w, j) in self.opened.iter().zip(windows) {
                if is_v85_top_level(w) {
                    top_level.push(j);
                } else {
                    regular.push(j);
                }
            }
            regular.reverse();
            let mut ordered = top_level;
            ordered.push(main_json);
            if let Some(home) = home_json {
                ordered.push(home);
            }
            ordered.extend(regular);
            let active = ordered
                .iter()
                .rev()
                .find(|w| w.get("home") != Some(&J::Bool(true)))
                .and_then(|w| w.get("caption").cloned())
                .unwrap_or_else(|| J::String(caption.clone()));
            (active, ordered)
        } else {
            windows.push(main_json);
            if let Some(home) = home_json {
                windows.push(home);
            }
            let active = if self.drawn && active.is_null() {
                windows
                    .iter()
                    .find(|w| w.get("main") != Some(&J::Bool(true)))
                    .and_then(|w| w.get("caption").cloned())
                    .unwrap_or_else(|| json!(self.home.caption))
            } else {
                active
            };
            (active, windows)
        };
        (error, messages, active, windows)
    }

    fn snapshot_json(&mut self) -> J {
        let (error, messages, active, windows) = self.observe_state();
        json!({"error": error, "messages": messages, "active": active, "windows": windows})
    }

    fn settle_step(&mut self, settle: crate::scenario::Settle, fail: &mut Option<String>) -> bool {
        if settle.quiet_s == 0 || settle.max_s == 0 {
            return true;
        }
        let start = self.step_now();
        let period = TM_SNAPSHOT_PERIOD;
        let quiet = settle.quiet_s;
        let last = u32::try_from(
            std::time::Duration::from_secs(u64::from(settle.max_s)).as_millis()
                / period.as_millis(),
        )
        .unwrap_or(u32::MAX)
        .saturating_add(1);
        let at = |k: u32| start + period * k;
        let mut prev: Option<J> = None;
        let mut changed = 1u32;
        let mut k = 0u32;
        loop {
            let settles = changed.saturating_add(quiet);
            let end = settles.min(last);
            let due = self.forms.as_ref().and_then(|f| f.next_idle_due());
            let expected = match &self.jobs {
                Some(_) => self.job_runs(),
                None => self.forms.as_ref().is_some_and(|f| f.subscribed()),
            } || self
                .forms
                .as_ref()
                .is_some_and(|f| f.notified(std::time::Duration::ZERO));
            if !expected && due.is_none_or(|d| d > at(end)) {
                return k == 0 || settles <= last;
            }
            k += 1;
            let snap_at = at(k);
            loop {
                let due = self
                    .forms
                    .as_ref()
                    .and_then(|f| f.next_idle_due())
                    .filter(|d| *d <= snap_at);
                if self
                    .forms
                    .as_ref()
                    .is_some_and(|f| f.step_wait_or_notified(due.unwrap_or(snap_at)))
                {
                    if !self.run_notification_tick(fail) {
                        return false;
                    }
                } else if due.is_none() {
                    break;
                } else if !self.run_idle_tick(fail) {
                    return false;
                }
            }
            self.step_wait_until(snap_at);
            let cur = self.snapshot_json();
            if prev.as_ref() != Some(&cur) {
                changed = k;
                prev = Some(cur);
            }
            if k >= changed.saturating_add(quiet) && !self.job_runs() {
                return true;
            }
            if k >= last {
                return k >= changed.saturating_add(quiet);
            }
        }
    }

    fn job_runs(&self) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|j| running_jobs::locked(j).any(std::time::Instant::now()))
    }

    fn step_now(&self) -> std::time::Instant {
        self.forms
            .as_ref()
            .map_or_else(std::time::Instant::now, |f| f.step_now())
    }

    fn step_wait_until(&self, t: std::time::Instant) {
        match &self.forms {
            Some(f) => f.step_wait_until(t),
            None => std::thread::sleep(t.saturating_duration_since(std::time::Instant::now())),
        }
    }

    fn run_idle_tick(&mut self, fail: &mut Option<String>) -> bool {
        let tick = {
            let Some(forms) = self.forms.as_mut() else {
                return true;
            };
            let now = forms.step_now();
            forms.run_due_idle(now)
        };
        self.show_tick(tick, fail)
    }

    fn run_notification_tick(&mut self, fail: &mut Option<String>) -> bool {
        let Some(forms) = self.forms.as_mut() else {
            return true;
        };
        match forms.run_notifications() {
            Ok(run) if !run.ran => true,
            tick => self.show_tick(tick, fail),
        }
    }

    fn show_tick(
        &mut self,
        tick: Result<yellowcode_core::remote::live::IdleRun, String>,
        fail: &mut Option<String>,
    ) -> bool {
        let run = match tick {
            Err(e) => {
                if fail.is_none() {
                    *fail = Some(e);
                }
                return false;
            }
            Ok(run) => run,
        };
        self.drop_closed_windows();
        if let Err(e) = self.adopt_windows() {
            if fail.is_none() {
                *fail = Some(e);
            }
            return false;
        }
        for (fk, before) in run.touched_forms {
            self.show_asked(fk, before);
        }
        if !run.events.is_empty() {
            self.show_asked_events(None, &run.events);
        }
        self.show_errors(run.errors, fail) && self.show_notification_errors(fail)
    }

    fn show_notification_errors(&mut self, fail: &mut Option<String>) -> bool {
        let errors = self
            .forms
            .as_mut()
            .map(yellowcode_core::remote::live::LiveForms::take_notification_errors)
            .unwrap_or_default();
        for e in errors {
            self.log_client_error(&e.text, &e.module, e.line);
            let full = raised_text(&e.text, &e.module, e.line);
            let w = if e.raised && !server_placed(&e.text) {
                let own = onec_client::ExceptionInfo {
                    brief: e.text.clone(),
                    friendly: Some(e.text),
                    can_create_report: false,
                    ..Default::default()
                };
                self.error_window_with(&full, None, Some(&own))
            } else if server_placed(&e.text) {
                self.error_window(&full, None)
            } else {
                self.error_window_with(&full, None, None)
            };
            match self.error_displayed(w) {
                Ok(mut w) => {
                    w.blocks_all = true;
                    self.opened.insert(0, w);
                }
                Err(t) => {
                    if fail.is_none() {
                        *fail = Some(t);
                    }
                    return false;
                }
            }
        }
        true
    }

    fn show_errors(
        &mut self,
        errors: Vec<(String, String, u32)>,
        fail: &mut Option<String>,
    ) -> bool {
        for (text, module, line) in errors {
            if !module.is_empty() {
                self.log_client_error(&text, &module, line);
            }
            let full = if module.is_empty() {
                text.clone()
            } else {
                format!("{{{module}({line})}}: {text}")
            };
            let w = self.error_window(&full, None);
            match self.error_displayed(w) {
                Ok(w) => self.opened.insert(0, w),
                Err(e) => {
                    if fail.is_none() {
                        *fail = Some(e);
                    }
                    return false;
                }
            }
        }
        true
    }

    fn line(&mut self, n: u32, kind: &str, fail: Option<String>, settled: bool) -> J {
        let fail = fail.or_else(|| self.items_not_read());
        let (error, messages, active, windows) = self.observe_state();
        self.held = None;
        self.held_caption = None;
        json!({
            "n": n, "do": kind, "fail": fail, "settled": settled, "error": error, "messages": messages,
            "active": active, "windows": windows,
        })
    }

    fn items_not_read(&self) -> Option<String> {
        let forms = self.forms.as_ref()?;
        self.opened.iter().find_map(|w| {
            let view = forms.view(w.live?)?;
            view.warnings
                .iter()
                .find(|x| x.starts_with(ITEMS_NOT_READ))
                .map(|x| format!("{}: {x}", w.name))
        })
    }

    fn v85_window_order(&self) -> Vec<usize> {
        let mut top = Vec::new();
        let mut reg = Vec::new();
        for (i, w) in self.opened.iter().enumerate() {
            if is_v85_top_level(w) {
                top.push(i);
            } else {
                reg.push(i);
            }
        }
        reg.reverse();
        top.extend(reg);
        top
    }

    fn modal_blocker_index(&self) -> Option<usize> {
        self.opened
            .iter()
            .position(|w| w.modal_dialog() || w.blocks_all || (self.is_v85() && w.error.is_some()))
    }

    fn has_v85_modal(&self) -> bool {
        self.is_v85()
            && self
                .opened
                .iter()
                .any(|w| w.modal_dialog() || w.modal || w.blocks_all || w.error.is_some())
    }

    fn push_opened(&mut self, mut w: Window) {
        if self.is_v85()
            && w.error.is_none()
            && !w.modal
            && !w.blocks_all
            && !w.modal_dialog()
            && !choosing_element(Some(&w))
        {
            if w.lock_owner {
                let owner = w.live.and_then(|k| self.forms.as_ref().map(|f| f.owner(k)));
                let owner_is_secondary = match owner {
                    Some(FormOwner::Form(o)) | Some(FormOwner::Item { form: o, .. }) => self
                        .opened
                        .iter()
                        .find(|x| x.under.first().copied().or(x.live) == Some(o))
                        .is_some_and(|x| x.v85_secondary),
                    _ => false,
                };
                if owner_is_secondary {
                    w.v85_secondary = true;
                } else if matches!(owner, Some(FormOwner::Scenario))
                    && w.opener.is_none()
                    && !w.locks_home
                {
                    if let Some(target) = self
                        .opened
                        .iter()
                        .find(|x| !is_v85_top_level(x))
                        .and_then(|x| x.under.first().copied().or(x.live))
                    {
                        w.opener = Some(target);
                    } else if !self.home.forms.is_empty()
                        || self
                            .forms
                            .as_ref()
                            .and_then(|f| f.session())
                            .is_some_and(onec_client::Session::has_home_page)
                    {
                        w.locks_home = true;
                    }
                }
            } else if self.has_v85_modal() {
                w.v85_secondary = true;
            }
        }
        self.opened.insert(0, w);
    }

    fn window_of(&self, a: &Action) -> Result<usize, String> {
        if self.is_v85() {
            let order = self.v85_window_order();
            match a.form.as_deref() {
                Some(f) => order.into_iter().find(|&i| self.opened[i].name == f),
                None => order.into_iter().next(),
            }
        } else {
            match a.form.as_deref() {
                Some(f) => self.opened.iter().position(|w| w.name == f),
                None => (!self.opened.is_empty()).then_some(0),
            }
        }
        .ok_or_else(|| format!("no window of the form {:?}", a.form))
    }

    fn blocked(&self) -> bool {
        self.under_error()
            || self.under_question()
            || self.section_menu_open
            || self.form_settings_open
    }

    fn interface_blocked(&self) -> bool {
        self.blocked() || self.opened.iter().any(|w| w.modal || w.blocks_all)
    }

    fn window_locked(&self, at: usize) -> bool {
        let v85 = self.is_v85();
        if v85 && self.modal_blocker_index().is_some_and(|m| at > m) {
            return true;
        }
        let (locked, _) = window_locks(
            &self
                .opened
                .iter()
                .map(|w| (w.live, w.modal, w.lock_owner, w.opener, w.locks_home))
                .collect::<Vec<_>>(),
            |k| self.forms.as_ref().map_or(FormOwner::Other, |f| f.owner(k)),
            v85,
        );
        locked.contains(&at)
    }

    fn blind_failure_at(&mut self, at: usize) -> String {
        let title = if at < self.opened.len() {
            let w = self.opened.remove(at);
            let mut msgs = Vec::new();
            let j = self.window_json(&w, &mut msgs);
            self.opened.insert(at, w);
            j.get("caption")
                .and_then(J::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };
        if title.is_empty() {
            BLIND.to_string()
        } else {
            format!("{BLIND} ({title})")
        }
    }

    fn locked_err(&mut self, at: usize) -> String {
        if self.is_v85() {
            self.blind_failure_at(at)
        } else {
            "the form is blocked by a modal window".into()
        }
    }

    fn main_caption(&self) -> String {
        let short = self
            .forms
            .as_ref()
            .map(|f| f.short_title().to_string())
            .unwrap_or_default();
        let title = self
            .forms
            .as_ref()
            .map(|f| f.app_title().to_string())
            .unwrap_or_default();
        if !title.is_empty() {
            title
        } else if short.is_empty() {
            self.main.caption.clone()
        } else {
            format!("{short}.{}", self.main.caption)
        }
    }

    fn under_error(&self) -> bool {
        self.opened.first().is_some_and(|w| w.error.is_some())
    }

    fn under_question(&self) -> bool {
        self.opened.first().is_some_and(|w| w.question)
    }

    fn blind_failure(&mut self, k: usize) -> String {
        let title = match self.opened.iter().position(|w| w.live == Some(k)) {
            Some(at) => {
                let w = self.opened.remove(at);
                let (forms, _) = self.form_json(&w);
                self.opened.insert(at, w);
                forms
                    .first()
                    .and_then(|f| f["title"].as_str())
                    .unwrap_or_default()
                    .to_string()
            }
            None => String::new(),
        };
        format!("{BLIND} ({title})")
    }

    fn is_usual_button(&mut self, a: &Action) -> bool {
        let (Ok(at), Some(item)) = (self.window_of(a), a.item.as_deref()) else {
            return false;
        };
        let Some(k) = self.opened[at].live else {
            return false;
        };
        self.forms
            .as_ref()
            .and_then(|f| f.view(k))
            .is_some_and(|v| {
                v.item_states
                    .iter()
                    .any(|i| i.name == item && i.kind.as_deref() == Some("UsualButton"))
            })
    }

    fn in_disabled_group(&mut self, a: &Action) -> Result<(), String> {
        let at = self.window_of(a)?;
        let item = a.item.as_deref().ok_or("an action without item")?;
        let Some(k) = self.opened[at].live else {
            return Ok(());
        };
        let Some(view) = self.forms.as_ref().and_then(|f| f.view(k)) else {
            return Ok(());
        };
        let states = &view.item_states;
        let Some(it) = states.iter().find(|i| i.name == item) else {
            return Ok(());
        };
        let mut parent = it.parent;
        let mut disabled = false;
        for _ in 0..states.len() {
            let Some(g) = parent.and_then(|p| states.iter().find(|i| i.id == p)) else {
                break;
            };
            if !g.enabled {
                disabled = true;
                break;
            }
            parent = g.parent;
        }
        if !disabled {
            return Ok(());
        }
        let w = self.opened.remove(at);
        let (forms, _) = self.form_json(&w);
        self.opened.insert(at, w);
        let title = forms
            .iter()
            .flat_map(|f| f["items"].as_array().into_iter().flatten())
            .find(|i| i["name"] == item)
            .and_then(|i| i["title"].as_str())
            .unwrap_or_default()
            .to_string();
        Err(format!("{BLIND} ({title})"))
    }

    fn column_without_row(&mut self, a: &Action) -> bool {
        let (Ok(at), Some(item)) = (self.window_of(a), a.item.as_deref()) else {
            return false;
        };
        let Some(k) = self.opened[at].live else {
            return false;
        };
        let Some(view) = self.forms.as_ref().and_then(|f| f.view(k)) else {
            return false;
        };
        let states = &view.item_states;
        let Some(it) = states.iter().find(|i| i.name == item && i.tag == "field") else {
            return false;
        };
        let mut parent = it.parent;
        let mut table = None;
        for _ in 0..states.len() {
            let Some(p) = parent.and_then(|p| states.iter().find(|i| i.id == p)) else {
                break;
            };
            if p.tag == "table" {
                table = Some(p.name.clone());
                break;
            }
            parent = p.parent;
        }
        let Some(table) = table else {
            return false;
        };
        let Some(current) = view.current.as_ref() else {
            return false;
        };
        if current
            .tables
            .iter()
            .any(|t| t.table == table && t.row.is_some())
        {
            return false;
        }
        self.focus = Some((k, table));
        true
    }

    fn show_asked(&mut self, k: usize, before: usize) {
        let Some(forms) = self.forms.as_ref() else {
            return;
        };
        let events: Vec<onec_client::ClientEvent> = forms
            .view(k)
            .map(|v| {
                v.clients
                    .iter()
                    .skip(before)
                    .flat_map(|c| c.events.iter().cloned())
                    .collect()
            })
            .unwrap_or_default();
        self.show_asked_events(Some(k), &events);
    }

    fn flush_open_events(&mut self) {
        let pending = std::mem::take(&mut self.pending_open_events);
        for (k, events) in pending {
            self.show_asked_events(k, &events);
        }
    }

    fn show_asked_events(&mut self, form_k: Option<usize>, events: &[onec_client::ClientEvent]) {
        let mut immediate = Vec::new();
        let mut later = Vec::new();
        let mut saw_callback_after_dialog = false;
        for e in events {
            match e {
                onec_client::ClientEvent::Callback { .. } => {
                    if !immediate.is_empty() {
                        saw_callback_after_dialog = true;
                    }
                }
                onec_client::ClientEvent::Dialog {
                    kind,
                    text,
                    title,
                    buttons,
                    ..
                } if !buttons.is_empty() => {
                    if !self.row_ids && is_choice(kind) {
                        if let Some(k) = form_k {
                            self.blind = Some(k);
                        }
                        continue;
                    }
                    if immediate.is_empty() {
                        self.get_file_shown = kind == "ПолучитьФайл";
                    }
                    let v85 = self.is_v85();
                    let win = if matches!(
                        kind.as_str(),
                        "НачатьУстановкуРасширенияРаботыСФайлами"
                            | "НачатьУстановкуРасширенияРаботыСКриптографией"
                    ) {
                        platform_message(text, v85)
                    } else if matches!(kind.as_str(), "ПоказатьПредупреждение" | "Предупреждение")
                    {
                        platform_message_titled(text, title, v85)
                    } else {
                        asked_window(kind, text, title, buttons, v85)
                    };
                    if immediate.is_empty()
                        || (!saw_callback_after_dialog && kind == "ПоказатьПредупреждение")
                    {
                        immediate.push(win);
                    } else {
                        later.push(win);
                    }
                }
                _ => {}
            }
        }
        if immediate.is_empty() && later.is_empty() {
            return;
        }
        for win in immediate {
            self.opened.insert(0, win);
        }
        self.later_questions.extend(later);
    }

    fn user_close(&mut self, at: usize, answers: Vec<String>, all: bool) -> Result<bool, String> {
        self.user_close_with(at, answers, all, false)
    }

    fn user_close_with(
        &mut self,
        at: usize,
        answers: Vec<String>,
        all: bool,
        cancel: bool,
    ) -> Result<bool, String> {
        let live = self.opened.get(at).and_then(|w| w.live);
        let (Some(k), false) = (live, self.row_ids) else {
            self.close_window(at);
            return Ok(true);
        };
        let caption_before = {
            let w = self.live_window(k);
            let mut m = Vec::new();
            self.window_json(&w, &mut m)
                .get("caption")
                .and_then(J::as_str)
                .map(str::to_string)
        };
        let Some(forms) = self.forms.as_mut() else {
            return Err("the session of the client did not start".into());
        };
        let before = forms.view(k).map_or(0, |v| v.clients.len());
        let said = forms.view(k).map_or(0, |v| messages_of(&v).len());
        forms.set_answers(answers);
        let r = if cancel {
            forms.cancel_by_user(k)
        } else {
            forms.close_by_user(k, all)
        };
        forms.set_answers(Vec::new());
        let raised = all
            && r.is_err()
            && forms.view(k).is_some_and(|v| {
                v.clients
                    .last()
                    .is_some_and(|c| matches!(c.outcome, onec_client::ClientOutcome::Failed { .. }))
            })
            && !(self.platform_close_asked(k, before) && !self.code_closed(k, before));
        if raised {
            self.close_window(at);
            return Ok(true);
        }
        let closed = r?;
        let cb_events = self
            .forms
            .as_mut()
            .map(yellowcode_core::remote::live::LiveForms::take_command_events)
            .unwrap_or_default();
        let shown = self.opened.len();
        self.show_asked(k, before);
        let asked = self.opened.len() > shown;
        if asked && let Some(c) = caption_before {
            self.held_caption = Some((k, c));
        }
        if asked && self.platform_close_asked(k, before) {
            self.held = Some((k, said));
        }
        if closed && asked {
            self.closing = Some(k);
        } else if closed {
            self.close_window(at);
        }
        if closed {
            self.adopt_windows()?;
            if !cb_events.is_empty() {
                self.show_asked_events(None, &cb_events);
            }
        }
        Ok(closed)
    }

    fn platform_close_asked(&self, k: usize, before: usize) -> bool {
        self.forms
            .as_ref()
            .and_then(|f| f.view(k))
            .is_some_and(|v| {
                v.clients.iter().skip(before).flat_map(|c| c.events.iter()).any(|e| {
                    matches!(e, onec_client::ClientEvent::Dialog { text, .. } if text == PLATFORM_CLOSE_QUESTION)
                })
            })
    }

    fn code_closed(&self, k: usize, before: usize) -> bool {
        self.forms
            .as_ref()
            .and_then(|f| f.view(k))
            .is_some_and(|v| {
                v.clients.iter().skip(before).flat_map(|c| c.events.iter()).any(|e| {
                    matches!(e, onec_client::ClientEvent::Form { what, form: 0, .. } if what == "closed")
                })
            })
    }

    fn close_window(&mut self, at: usize) {
        let w = self.opened.remove(at);
        if self.focus.as_ref().is_some_and(|(k, _)| Some(*k) == w.live) {
            self.focus = None;
        }
        if self
            .platform
            .as_ref()
            .is_some_and(|(k, _)| Some(*k) == w.live)
        {
            self.platform = None;
        }
        if let (Some(k), Some(f)) = (w.live, self.forms.as_mut()) {
            f.close(k);
            for u in w.under.iter().rev() {
                f.close(*u);
            }
        }
    }

    fn act(&mut self, a: &Action) -> Result<(), String> {
        self.pick_kept = None;
        if let Some(k) = self.blind {
            return Err(self.blind_failure(k));
        }
        if self.form_settings_open {
            return Err(
                "Недоступный пользователю элемент управления не может выполнять интерактивные действия.".into(),
            );
        }
        if a.kind == "ui_click"
            && a.form.is_none()
            && a.item.is_none()
            && let Some(name) = a.name.as_deref()
            && let Ok(at) = self.window_of(a)
            && self.opened[at].name == observe::LIST_SETTINGS_NAME
        {
            if self.under_question() {
                return Err("the form is blocked by a modal window".into());
            }
            let k = self.opened[at]
                .live
                .ok_or("the settings form of a dynamic list is not a form of the client")?;
            let forms = self
                .forms
                .as_mut()
                .ok_or("the session of the client did not start")?;
            return forms.list_settings_pick(k, name);
        }
        if let Ok(at) = self.window_of(a)
            && self.opened[at].name == observe::LIST_SETTINGS_NAME
            && (a.form.is_some() || a.item.is_some())
            && !matches!(a.kind.as_str(), "close" | "close_all")
        {
            if a.kind == "click" && a.item.as_deref() == Some("ФормаОтменитьРедактирование")
            {
                if self.under_question() {
                    return Err("the form is blocked by a modal window".into());
                }
                let answers = std::mem::take(&mut self.answers);
                return self.user_close(at, answers, false).map(|_| ());
            }
            if a.kind == "click"
                && let Some(item) = a
                    .item
                    .as_deref()
                    .filter(|i| i.ends_with("ДоступныеПоляВыбрать"))
            {
                if self.under_question() {
                    return Err("the form is blocked by a modal window".into());
                }
                if let (Some(k), Some(forms)) = (self.opened[at].live, self.forms.as_mut()) {
                    forms.list_settings_choose(k, item)?;
                }
                return Ok(());
            }
            if a.kind == "click" && a.item.as_deref() == Some("ФормаЗакончитьРедактирование")
            {
                if self.under_question() {
                    return Err("the form is blocked by a modal window".into());
                }
                let k = self.opened[at]
                    .live
                    .ok_or("the settings form of a dynamic list is not a form of the client")?;
                let forms = self
                    .forms
                    .as_mut()
                    .ok_or("the session of the client did not start")?;
                forms.list_settings_apply(k, None)?;
                self.close_window(at);
                return Ok(());
            }
            return Err(format!(
                "the action {} in the settings form of a dynamic list is not implemented in the replica",
                a.kind
            ));
        }
        match a.kind.as_str() {
            "open"
                if a.link.as_deref().is_some_and(|l| {
                    l.strip_prefix("e1cib/command/")
                        .is_some_and(|n| n.split('.').count() == 3)
                }) =>
            {
                if self.interface_blocked() {
                    return Err(
                        "Недоступный пользователю элемент управления не может выполнять интерактивные действия.".into(),
                    );
                }
                let link = a.link.clone().unwrap_or_default();
                let forms = self
                    .forms
                    .as_mut()
                    .ok_or("the session of the client did not start")?;
                match forms.standard_command(&link)? {
                    Some(cf) => {
                        let w = self
                            .open_target(onec_client::FormTarget::Form(cf.form_id.clone()), &[])?;
                        if let Some(k) = w.live {
                            self.cmi_form_ids.insert(k, cf.form_id);
                        }
                        self.push_opened(w);
                        if let Some(e) = self.pending_error.take() {
                            self.opened.insert(0, e);
                        }
                        Ok(())
                    }
                    None => Err(format!(
                        "the link {link} of a command that is not a standard one of an object: open is not \
                         implemented in the replica"
                    )),
                }
            }
            "open"
                if a.link
                    .as_deref()
                    .is_some_and(|l| l.starts_with("e1cib/command/")) =>
            {
                if self.interface_blocked() {
                    return Err(
                        "Недоступный пользователю элемент управления не может выполнять интерактивные действия.".into(),
                    );
                }
                let link = a.link.clone().unwrap_or_default();
                self.run_command_link(&link)
            }
            "open" => {
                if self.interface_blocked() {
                    return Err(
                        "Недоступный пользователю элемент управления не может выполнять интерактивные действия.".into(),
                    );
                }
                let target = match (a.link.as_deref(), a.form.as_deref()) {
                    (Some(link), _) => {
                        link_target(&self.r.app.model().config, link)?.into_form_target()
                    }
                    (None, Some(form)) => onec_client::FormTarget::Form(form.to_string()),
                    (None, None) => return Err("open without link or form".into()),
                };
                let params = open_params(a)?;
                let w = if a.link.is_some() {
                    match self.open_target_or_refused(target, &params)? {
                        Some(w) => w,
                        None => return Ok(()),
                    }
                } else {
                    self.open_target(target, &params)?
                };
                self.push_opened(w);
                if let Some(e) = self.pending_error.take() {
                    self.opened.insert(0, e);
                }
                Ok(())
            }
            "nav" => {
                if self.blocked() {
                    return Err("the form is blocked by a modal window".into());
                }
                let at = self.window_of(a)?;
                if self.window_locked(at) {
                    return Err(self.locked_err(at));
                }
                let k = self.opened[at]
                    .live
                    .ok_or("the window has no form of the configuration")?;
                let title = a.command.clone().ok_or("nav without command")?;
                let forms = self
                    .forms
                    .as_mut()
                    .ok_or("the session of the client did not start")?;
                if !self.opened[at].under.is_empty()
                    && (title.eq_ignore_ascii_case("Main") || title.to_lowercase() == "основное")
                {
                    let main_k = self.opened[at].under.remove(0);
                    forms.close(k);
                    for u in self.opened[at].under.drain(..).rev() {
                        forms.close(u);
                    }
                    let shown = self.live_window(main_k);
                    let w = &mut self.opened[at];
                    w.live = Some(main_k);
                    w.name = shown.name;
                    return Ok(());
                }
                let o = forms.nav(k, &title)?;
                let shown = self.live_window(o.index);
                let w = &mut self.opened[at];
                w.under.push(k);
                w.live = Some(o.index);
                w.name = shown.name;
                Ok(())
            }
            "drop_files" => {
                if self.blocked() {
                    return Err("the form is blocked by a modal window".into());
                }
                let at = self.window_of(a)?;
                let k = self.opened[at]
                    .live
                    .ok_or("the window has no form of the configuration")?;
                let table = a.item.clone().ok_or("drop_files without item")?;
                let forms = self
                    .forms
                    .as_mut()
                    .ok_or("the session of the client did not start")?;
                forms.set_answers(std::mem::take(&mut self.answers));
                let r = forms.drop_files(k, &table);
                forms.set_answers(Vec::new());
                self.adopt_windows()?;
                r
            }
            "global_search" => {
                if self.blocked() {
                    return Err("the form is blocked by a modal window".into());
                }
                let text = a.text.clone().ok_or("global_search without text")?;
                let forms = self
                    .forms
                    .as_mut()
                    .ok_or("the session of the client did not start")?;
                forms.set_answers(std::mem::take(&mut self.answers));
                let r = forms.global_search(&text);
                forms.set_answers(Vec::new());
                self.adopt_windows()?;
                r
            }
            "command" => {
                if self.blocked() {
                    return Err("the form is blocked by a modal window".into());
                }
                let link = a.link.as_deref().ok_or("command without link")?;
                self.run_command_link(link)
            }
            "section" => self.section(a),
            "close" => {
                if self.is_v85() {
                    let at = self.window_of(a)?;
                    if self.window_locked(at) {
                        return Err(self.blind_failure_at(at));
                    }
                    let answers = std::mem::take(&mut self.answers);
                    return self.user_close(at, answers, false).map(|_| ());
                }
                if self.under_question() {
                    return Err("the form is blocked by a modal window".into());
                }
                let at = self.window_of(a)?;
                let errors = self.opened[..at]
                    .iter()
                    .take_while(|w| w.error.is_some())
                    .count();
                if errors != at {
                    return Err("the form is blocked by a modal window".into());
                }
                if errors > 0 {
                    self.close_window(at);
                    for _ in 0..errors {
                        self.close_window(0);
                    }
                    return Ok(());
                }
                let answers = std::mem::take(&mut self.answers);
                self.user_close(at, answers, false).map(|_| ())
            }
            "answer" => {
                if !self.opened.first().is_some_and(|w| w.question) {
                    return Ok(());
                }
                no_such_button(&self.opened[0], answers_of(a).first())?;
                if self.get_file_shown {
                    return Err(
                        "ПолучитьФайл: an answer of the window «Получить файл» (the file opened or saved) is not \
                         implemented in the replica"
                            .into(),
                    );
                }
                self.opened.remove(0);
                self.answer_platform(answers_of(a).first())?;
                if !self.later_questions.is_empty() {
                    let next = self.later_questions.remove(0);
                    self.opened.insert(0, next);
                } else if let Some(k) = self.closing.take()
                    && let Some(at) = self.opened.iter().position(|w| w.live == Some(k))
                {
                    self.close_window(at);
                }
                Ok(())
            }
            "close_error" => {
                let at = self
                    .opened
                    .iter()
                    .position(|w| w.error.is_some())
                    .ok_or("no error window")?;
                self.close_window(at);
                self.focus = None;
                Ok(())
            }
            "close_all" => {
                if (self.section_menu_open || self.form_settings_open) && !self.opened.is_empty() {
                    return Err(
                        "Недоступный пользователю элемент управления не может выполнять интерактивные действия."
                            .into(),
                    );
                }
                if self.is_v85() {
                    let max = a.max.unwrap_or(8) as usize;
                    let mut skip = 0usize;
                    for _ in 0..max {
                        let order = self.v85_window_order();
                        let Some(&at) = order.get(skip) else {
                            break;
                        };
                        if self.opened[at].question {
                            no_such_button(&self.opened[at], answers_of(a).first())?;
                            self.answer_platform(answers_of(a).first())?;
                            self.later_questions.clear();
                            self.get_file_shown = false;
                            self.opened.remove(at);
                            if let Some(k) = self.closing.take()
                                && let Some(pos) =
                                    self.opened.iter().position(|w| w.live == Some(k))
                            {
                                self.close_window(pos);
                            }
                            continue;
                        }
                        if self.opened[at].error.is_some() {
                            self.close_window(at);
                            continue;
                        }
                        if self.window_locked(at) {
                            return Err(self.blind_failure_at(at));
                        }
                        let held = match (
                            self.opened.get(at).and_then(|w| w.live),
                            self.forms.as_ref(),
                        ) {
                            (Some(k), Some(f)) => f.text_left(k),
                            _ => false,
                        };
                        if held {
                            skip += 1;
                        } else {
                            self.later_questions.clear();
                            self.get_file_shown = false;
                            self.user_close(at, answers_of(a), true)?;
                            if let Some(k) = self.closing.take() {
                                self.later_questions.clear();
                                self.opened.retain(|w| !w.question);
                                if let Some(pos) =
                                    self.opened.iter().position(|w| w.live == Some(k))
                                {
                                    self.close_window(pos);
                                }
                            }
                        }
                    }
                    return if self.opened.is_empty() {
                        Ok(())
                    } else {
                        Err(format!("windows left after {max}"))
                    };
                }
                if let Some(w) = self.opened.first().filter(|w| w.question) {
                    no_such_button(w, answers_of(a).first())?;
                }
                if self.opened.first().is_some_and(|w| w.question) {
                    self.answer_platform(answers_of(a).first())?;
                }
                self.later_questions.clear();
                self.command_messages.clear();
                self.get_file_shown = false;
                let max = a.max.unwrap_or(8) as usize;
                let mut at = 0;
                for _ in 0..max {
                    if at >= self.opened.len() {
                        break;
                    }
                    let held = match (
                        self.opened.get(at).and_then(|w| w.live),
                        self.forms.as_ref(),
                    ) {
                        (Some(k), Some(f)) => f.text_left(k),
                        _ => false,
                    };
                    if held {
                        at += 1;
                    } else {
                        self.user_close(at, answers_of(a), true)?;
                        if let Some(k) = self.closing.take() {
                            self.later_questions.clear();
                            self.opened.retain(|w| !w.question);
                            if let Some(pos) = self.opened.iter().position(|w| w.live == Some(k)) {
                                self.close_window(pos);
                            }
                        }
                    }
                }
                if self.opened.is_empty() {
                    Ok(())
                } else {
                    Err(format!("windows left after {max}"))
                }
            }
            "click" => {
                let k = self.window_of(a).ok().and_then(|at| self.opened[at].live);
                let r = self.click(a);
                if r.is_ok()
                    && let (Some(k), Some(item), Some(forms)) =
                        (k, a.item.as_deref(), self.forms.as_mut())
                {
                    forms.focus_after_bar_click(k, item);
                }
                r
            }
            "set" => {
                let change = match (&a.value, &a.text) {
                    (Some(v), _) => FieldChange::Value(
                        yellowcode_core::remote::Param::parse_json(&v.to_string())
                            .map_err(|e| format!("set: the value: {e}"))?
                            .into_value(),
                    ),
                    (None, Some(text)) => FieldChange::Text(text.clone()),
                    (None, None) => return Err("set without text".into()),
                };
                self.change(a, &change)
            }
            "pick" => self.pick(a),
            "select" => self.select(a),
            "clear" => match self.addition_of(a)? {
                Some(visible) => self.type_into_addition(a, visible),
                None => self.change(a, &FieldChange::Clear),
            },
            "check" => {
                self.in_disabled_group(a)?;
                if self.column_without_row(a) {
                    return Ok(());
                }
                self.change(a, &FieldChange::Toggle)
            }
            "activate_item" => self.activate_item(a),
            "row" | "table_change" | "table_end_edit" | "table_choose" | "table_expand"
            | "row_last" => self.table_row(a),
            "row_first" => self.row_first(a),
            "table_sort" => self.table_sort(a),
            "table_level_down" | "table_level_up" => Err(format!(
                "the action {} (the test manager moving a level of a list) is not implemented in the replica (not observed)",
                a.kind
            )),
            "table_copy" | "table_add" => self.table_row(a),
            "row_next" | "row_prev" => self.row_step(a),
            "window_next" | "window_prev" => self.switch_window(),
            "type" => self.type_text(a),
            "table_delete" => self.table_delete(a),
            "table_mark" => self.table_mark(a),
            "table_rows" => self.table_rows(a),
            "list_menus" => self.list_menus(a),
            "html_click" => self.html_click(a),
            "calendar_next" => self.calendar_field(a),
            "start_choice" if self.under_error() => self.start_choice_under_error(a),
            "start_choice" => self.start_choice(a),
            "create_value" => self.create_value(a),
            "open_external" => self.open_external_action(a),
            "ui_click" if is_file_open_menu(a) => self.open_external_action(a),
            "ui_dump" => Ok(()),
            "sheet_text" => self.sheet_text_action(a),
            other => Err(format!(
                "the action {other} is not implemented in the replica"
            )),
        }
    }

    fn copy_record(
        &mut self,
        owner: usize,
        record: &onec_client::dlist::RecordKey,
        copy: bool,
    ) -> Result<(), String> {
        let prm = if copy {
            "ЗначениеКопирования"
        } else {
            "Ключ"
        };
        let (reg, key) = self.record_key_prm(prm, record)?;
        let mut params = vec![key];
        if copy {
            params.push(
                "<prm><name>ЗначенияЗаполнения</name><val xsi:type=\"v8:Structure\"/></prm>"
                    .to_string(),
            );
        }
        let target = onec_client::FormTarget::Form(format!("urn:form:md:3:{reg}"));
        self.forms
            .as_mut()
            .ok_or("the session of the client did not start")?
            .set_next_form_params(params);
        let w = self.open_target(target, &[])?;
        if let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(owner));
            if !copy {
                self.record_forms.insert(new, record.clone());
            }
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn record_key_prm(
        &self,
        prm: &str,
        record: &onec_client::dlist::RecordKey,
    ) -> Result<(String, String), String> {
        let cfg = &self.r.app.model().config;
        let refused = || {
            format!(
                "the copy of a row of a list of {} is not implemented in the replica",
                record.type_name.as_deref().unwrap_or("a register")
            )
        };
        let name = record
            .type_name
            .as_deref()
            .and_then(|t| t.strip_prefix("InformationRegisterRecordKey."))
            .ok_or_else(refused)?;
        let reg = cfg
            .objects
            .iter()
            .find(|o| o.kind == md_model::MdKind::InformationRegister && o.name == name)
            .ok_or_else(refused)?;
        let mut parts = Vec::new();
        for p in &record.parts {
            let xdto = p.name.clone().ok_or_else(refused)?;
            let typed = reg
                .children
                .iter()
                .find(|c| c.name == xdto)
                .and_then(|c| c.type_desc())
                .is_some_and(|t| t.types.len() > 1);
            parts.push((xdto, p.value.clone(), typed));
        }
        let key =
            onec_client::record::record_key_prm(prm, name, &parts).map_err(|e| e.to_string())?;
        Ok((reg.id.to_string(), key))
    }

    fn record_history(
        &mut self,
        k: usize,
        record: &onec_client::dlist::RecordKey,
    ) -> Result<(), String> {
        let (reg, key) = self.record_key_prm("Данные", record)?;
        let cfg = &self.r.app.model().config;
        let type_id = cfg
            .objects
            .iter()
            .find(|o| o.id.to_string() == reg)
            .and_then(|o| o.type_id("RecordKey"))
            .map(|t| t.to_string())
            .ok_or_else(|| format!("no type of the record key of the register {reg}"))?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let id = forms.form_of_type(&type_id, 23)?;
        forms.set_next_form_params(vec![key]);
        let w = self.open_target(onec_client::FormTarget::Form(id), &[])?;
        if let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(k));
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn report_new_window(&mut self, k: usize) -> Result<(), String> {
        let forms = self.forms.as_mut().ok_or("no forms")?;
        let (form, raw) = forms.report_form_target(k, 1)?;
        forms.set_next_form_params(raw);
        let w = self.open_target(onec_client::FormTarget::Form(form), &[])?;
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn open_report_storage(
        &mut self,
        k: usize,
        t: yellowcode_core::remote::live::PlatformTarget,
    ) -> Result<(), String> {
        self.open_platform_target(k, t)?;
        if let Some(new) = self.opened.first().and_then(|w| w.live)
            && let Some(forms) = self.forms.as_mut()
        {
            forms.note_report_storage_form(new);
        }
        Ok(())
    }

    fn open_platform_target(
        &mut self,
        k: usize,
        t: yellowcode_core::remote::live::PlatformTarget,
    ) -> Result<(), String> {
        if !t.raw.is_empty()
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_next_form_params(t.raw);
        }
        let find = t.target == "sysForm:UniversalListFindExtForm";
        let output = t.target == "sysForm:UniversalListOutput";
        let source_table = t.source_table;
        let mut w = self.open_target(onec_client::FormTarget::Form(t.target), &t.params)?;
        if t.modal {
            w.modal = true;
        }
        if find
            && let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.fill_find_form(k, new, source_table)?;
        }
        if output
            && let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.fill_output_form(k, new, source_table)?;
        }
        if let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(k));
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn copy_record_form(
        &mut self,
        k: usize,
        record: &onec_client::dlist::RecordKey,
    ) -> Result<(), String> {
        let (reg, key) = self.record_key_prm("ЗначениеКопирования", record)?;
        let cfg = &self.r.app.model().config;
        let type_id = cfg
            .objects
            .iter()
            .find(|o| o.id.to_string() == reg)
            .and_then(|o| o.type_id("RecordKey"))
            .map(|t| t.to_string())
            .ok_or_else(|| format!("no type of the record key of the register {reg}"))?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let id = forms.form_of_type(&type_id, 3)?;
        forms.set_next_form_params(vec![key]);
        let w = self.open_target(onec_client::FormTarget::Form(id), &[])?;
        if let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(k));
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn copy(&mut self, k: usize, name: &str) -> Result<(), String> {
        let cfg = &self.r.app.model().config;
        let object = name
            .split_once('.')
            .and_then(|(word, rest)| {
                let kind = appobj::model::ObjKind::from_word(word)?;
                let n = rest.split('.').next()?;
                cfg.objects
                    .iter()
                    .find(|o| o.kind == kind.md_kind() && o.name == n)
            })
            .ok_or_else(|| {
                format!("the copy of the object of {name} is not implemented in the replica")
            })?;
        let alt = format!("urn:form:md:0:{}", object.id);
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let field = |want: &str| {
            view.attributes
                .iter()
                .find(|a| a.main)
                .and_then(|a| match &a.value {
                    onec_client::AttrValue::Object { fields, .. } => {
                        fields.iter().find_map(|(f, c)| match c {
                            onec_client::Cell::Value(v) if f.name.as_deref() == Some(want) => {
                                Some(v.clone())
                            }
                            _ => None,
                        })
                    }
                    _ => None,
                })
        };
        let reference = match field("Ref") {
            Some(onec_client::Value::Ref(r)) if !r.is_empty() => r,
            _ => {
                let v85 = self.is_v85();
                self.opened.insert(
                    0,
                    question_window(
                        "Для копирования необходимо выполнить запись данных",
                        ERROR_CAPTION,
                        &["Записать и скопировать".to_string(), "Отмена".to_string()],
                        v85,
                    ),
                );
                self.platform = Some((k, Platform::CopyNew));
                return Ok(());
            }
        };
        let mut params = vec![(
            "ЗначениеКопирования".to_string(),
            onec_client::Value::Ref(reference),
        )];
        if let Some(v @ onec_client::Value::Bool(_)) = field("IsFolder") {
            params.push(("ЭтоГруппа".to_string(), v));
        }
        let mut w = self.open_target(onec_client::FormTarget::Form(alt), &params)?;
        if let Some(new) = w.live
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(k));
            if w.lock_owner {
                w.opener = Some(k);
            }
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn create_based_on(&mut self, k: usize, target: &str, item: &str) -> Result<(), String> {
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let Some(object) = view
            .attributes
            .iter()
            .find(|a| a.main && matches!(a.value, onec_client::AttrValue::Object { .. }))
        else {
            let command = view
                .item_states
                .iter()
                .find(|i| i.name == item)
                .and_then(|i| i.command.clone())
                .ok_or_else(|| format!("the item {item} has no command"))?;
            let table = forms
                .main_list_table(k)
                .ok_or("the creation on the basis from a form without a dynamic list")?;
            if forms.list_current_is_group(k, &table) {
                forms.based_on_group(&command)?;
                let v85 = self.is_v85();
                self.opened.insert(
                    0,
                    platform_message(
                        "Команда не может быть выполнена для указанного объекта!",
                        v85,
                    ),
                );
                return Ok(());
            }
            let reference = forms.list_current_ref(k, &table).or_else(|| forms.tree_root_ref(k, &table)).ok_or_else(|| {
                format!("the creation on the basis from the list {table} without a current reference row")
            })?;
            let form_id = forms.based_on_form(&command)?;
            let params = [("Основание".to_string(), onec_client::Value::Ref(reference))];
            let w = self.open_target(onec_client::FormTarget::Form(form_id), &params)?;
            self.opened.insert(0, w);
            if let Some(e) = self.pending_error.take() {
                self.opened.insert(0, e);
            }
            return Ok(());
        };
        let reference = Some(object)
            .and_then(|a| match &a.value {
                onec_client::AttrValue::Object { fields, .. } => {
                    fields
                        .iter()
                        .find_map(|(f, c)| match (f.name.as_deref(), c) {
                            (Some("Ref"), onec_client::Cell::Value(onec_client::Value::Ref(r))) => {
                                Some(r.clone())
                            }
                            _ => None,
                        })
                }
                _ => None,
            })
            .filter(|r| !r.is_empty())
            .ok_or("the creation on the basis of a new object is not implemented in the replica")?;
        let target = onec_client::FormTarget::Form(format!("{target}.ФормаОбъекта"));
        let params = [("Основание".to_string(), onec_client::Value::Ref(reference))];
        let w = self.open_target(target, &params)?;
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn open_link(&mut self, link: &str) -> Result<(), String> {
        let target = link_target(&self.r.app.model().config, link)?;
        let w = self.open_target(target.into_form_target(), &[])?;
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(())
    }

    fn calendar_item(&mut self, a: &Action) -> Result<onec_client::FormItem, String> {
        let at = self.window_of(a)?;
        let item = a
            .item
            .as_deref()
            .ok_or("an action on a calendar without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        if it.kind.as_deref() != Some("CalendarField") {
            return Err(format!("the item {item} is no calendar field"));
        }
        Ok(it.clone())
    }

    fn answer_platform(&mut self, answer: Option<&String>) -> Result<(), String> {
        let Some((k, act)) = self.platform.take() else {
            return Ok(());
        };
        let answer = answer.map(|a| a.strip_prefix("close_all:").unwrap_or(a));
        if !matches!(answer, Some("1" | "Да")) {
            return Ok(());
        }
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        match act {
            Platform::Reread => forms.reread(k),
            Platform::Mark(new) => forms.set_deletion_mark(k, new),
            Platform::Delete => Err(
                "the deletion of an object at once («Удалить», «Да») is not implemented in the replica".into(),
            ),
            Platform::CopyNew => Err(
                "the write and the copy of a new object («Записать и скопировать») is not implemented in the replica"
                    .into(),
            ),
            Platform::ListMark {
                table,
                reference,
                new,
            } => forms.set_list_mark(k, &table, &reference, new),
            Platform::OpenExternal {
                signature,
                operation_type,
                kind,
                file_path,
                bytes,
            } => {
                forms
                    .allow_opersec(&signature, operation_type)
                    .map_err(|e| e.to_string())?;
                match forms
                    .upload_external(kind, &file_path, &bytes)
                    .map_err(|e| e.to_string())?
                {
                    onec_client::extmd::ExternalUpload::Connected { form_key, .. } => {
                        let w = self.open_target(onec_client::FormTarget::Form(form_key), &[])?;
                        self.opened.insert(0, w);
                        if let Some(e) = self.pending_error.take() {
                            self.opened.insert(0, e);
                        }
                        Ok(())
                    }
                    onec_client::extmd::ExternalUpload::SecurityWarning { message, .. } => Err(
                        format!("security warning repeated after opersec/insert: {message}"),
                    ),
                }
            }
        }
    }

    fn sheet_text_action(&mut self, a: &Action) -> Result<(), String> {
        let item_name = a.item.as_deref().unwrap_or("");
        let at = self.window_of(a)?;
        let k = self.opened[at]
            .live
            .ok_or("sheet_text: the window has no form")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("sheet_text: the session of the client did not start")?;
        forms.activate(k, item_name);
        let view = forms.view(k).ok_or("sheet_text: the form is closed")?;
        let attr_name = view
            .item_states
            .iter()
            .find(|it| it.name == item_name)
            .and_then(|it| it.data_path.as_deref())
            .unwrap_or(item_name);
        let attr_pos = view.attributes.iter().position(|at| {
            at.attribute
                .field
                .display_name()
                .eq_ignore_ascii_case(attr_name)
        });
        let docs = forms.sheet_documents(k);
        let doc = attr_pos
            .and_then(|pos| docs.iter().find(|d| d.position == pos))
            .or_else(|| docs.last());
        let Some(doc) = doc else {
            let empty = vec![String::new(); a.rows.unwrap_or(0) as usize];
            return Err(format!(
                "info:{}",
                serde_json::to_string(&empty).unwrap_or_else(|_| "[]".into())
            ));
        };
        let sheet = &doc.sheet;
        let max_row = a.rows.unwrap_or_else(|| {
            sheet
                .cells
                .iter()
                .map(|c| c.row + 1)
                .max()
                .unwrap_or(sheet.height)
                .min(60)
        });
        let max_col = a.cols.unwrap_or_else(|| {
            sheet
                .cells
                .iter()
                .map(|c| c.column + 1)
                .max()
                .unwrap_or(sheet.width)
                .min(12)
        });
        let mut grid = vec![vec![String::new(); max_col as usize]; max_row as usize];
        for cell in &sheet.cells {
            if cell.row < max_row && cell.column < max_col {
                grid[cell.row as usize][cell.column as usize] = cell.text.trim().to_string();
            }
        }
        let mut lines = Vec::with_capacity(max_row as usize);
        for mut row in grid {
            while row.last().is_some_and(|s| s.is_empty()) {
                row.pop();
            }
            lines.push(row.join(" | "));
        }
        Err(format!(
            "info:{}",
            serde_json::to_string(&lines).unwrap_or_else(|_| "[]".into())
        ))
    }

    fn open_external_action(&mut self, a: &Action) -> Result<(), String> {
        let rel = a
            .files
            .as_ref()
            .and_then(|v| v.first())
            .ok_or("open_external: no file given in action.files")?;
        let kind = onec_client::extmd::ExternalFileKind::from_path(rel)
            .ok_or_else(|| format!("open_external: unsupported file extension {rel}"))?;
        let root = self
            .stand_root
            .as_ref()
            .ok_or("open_external: scenario has no stand directory")?;
        let full_path = root.join(rel);
        let bytes = std::fs::read(&full_path)
            .map_err(|e| format!("open_external: cannot read {}: {e}", full_path.display()))?;
        let file_path = full_path.to_string_lossy().into_owned();
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        match forms
            .upload_external(kind, &file_path, &bytes)
            .map_err(|e| e.to_string())?
        {
            onec_client::extmd::ExternalUpload::Connected { form_key, .. } => {
                let w = self.open_target(onec_client::FormTarget::Form(form_key), &[])?;
                self.opened.insert(0, w);
                if let Some(e) = self.pending_error.take() {
                    self.opened.insert(0, e);
                }
                Ok(())
            }
            onec_client::extmd::ExternalUpload::SecurityWarning {
                signature,
                operation_type,
                message,
                ..
            } => {
                self.platform = Some((
                    0,
                    Platform::OpenExternal {
                        signature,
                        operation_type,
                        kind,
                        file_path,
                        bytes,
                    },
                ));
                self.opened.insert(0, security_warning_window(&message));
                Ok(())
            }
        }
    }

    fn available_item(&mut self, a: &Action) -> Result<(usize, String), String> {
        let at = self.window_of(a)?;
        let item = a.item.as_deref().ok_or("an action without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        if !it.visible || !it.enabled {
            return Err(format!("the item {item} is not available"));
        }
        Ok((k, item.to_string()))
    }

    fn start_choice_under_error(&mut self, a: &Action) -> Result<(), String> {
        let (k, item) = self.available_item(a)?;
        self.focus = Some((k, item));
        Ok(())
    }

    fn start_choice(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let item = a.item.as_deref().ok_or("start_choice without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let calendar = view
            .item_states
            .iter()
            .any(|i| i.name == item && i.kind.as_deref() == Some("CalendarField"));
        if calendar {
            return self.calendar_field(a);
        }
        let before = view.clients.len();
        let Some(o) = forms.start_choice(k, item)? else {
            self.show_asked(k, before);
            return Ok(());
        };
        let mut w = self.live_window(o.index);
        w.lock_owner = true;
        self.opened.insert(0, w);
        Ok(())
    }

    fn create_value(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let item = a.item.as_deref().ok_or("create_value without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let w = self.opened.remove(at);
        let (forms_json, _) = self.form_json(&w);
        self.opened.insert(at, w);
        let text = forms_json
            .iter()
            .filter_map(|f| f["items"].as_array())
            .flatten()
            .find(|i| i["name"] == item)
            .and_then(|i| i["text"].as_str())
            .unwrap_or_default()
            .to_string();
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let o = forms.create_value(k, item, &text)?;
        let w = self.live_window(o.index);
        self.push_opened(w);
        Ok(())
    }

    fn drop_closed_windows(&mut self) {
        let closed = self
            .forms
            .as_mut()
            .map(|f| f.take_closed())
            .unwrap_or_default();
        for k in closed {
            if let Some(at) = self.opened.iter().position(|w| w.live == Some(k)) {
                let w = self.opened.remove(at);
                if self.focus.as_ref().is_some_and(|(f, _)| Some(*f) == w.live) {
                    self.focus = None;
                }
            }
        }
    }

    fn calendar_field(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let it = self.calendar_item(a)?;
        if !it.visible || !it.enabled {
            return Err(format!("the item {} is not available", it.name));
        }
        Ok(())
    }

    fn click(&mut self, a: &Action) -> Result<(), String> {
        if self.under_question() {
            return Err("the form is blocked by a modal window".into());
        }
        if !self.is_v85() && self.under_error() {
            return self.available_item(a).map(|_| ());
        }
        if self.is_usual_button(a) {
            self.in_disabled_group(a)?;
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let item = a.item.as_deref().ok_or("click without item")?;
        let (k, name) = {
            let w = &self.opened[at];
            (
                w.live
                    .ok_or("the window has no form of the configuration")?,
                w.name.clone(),
            )
        };
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let item_owned: String;
        let (item, it) = if let Some(it) = view.item_states.iter().find(|i| i.name == item) {
            (item, it)
        } else {
            let obs = observe::form(&self.r.app, &view, None, false, self.today);
            let items: Vec<J> = obs
                .get("items")
                .and_then(J::as_array)
                .cloned()
                .unwrap_or_default();
            let want = item.to_lowercase();
            item_owned = tm_find_order(&items)
                .into_iter()
                .map(|n| &items[n])
                .find(|i| {
                    i.get("title")
                        .and_then(J::as_str)
                        .is_some_and(|t| t.to_lowercase() == want)
                })
                .and_then(|i| i.get("name").and_then(J::as_str).map(String::from))
                .ok_or_else(|| format!("no item {item}"))?;
            let it = view
                .item_states
                .iter()
                .find(|i| i.name == item_owned)
                .ok_or_else(|| format!("no item {item}"))?;
            (item_owned.as_str(), it)
        };
        if !it.visible || !it.enabled {
            return Err(format!("the item {item} is not available"));
        }
        forms.button_clicked(k, item);
        if it.command.as_deref() == Some(OBJECT_DELETE) {
            let title = view.title.clone().unwrap_or_default();
            let title = title.strip_suffix(" *").unwrap_or(&title);
            if title.ends_with("(создание)") {
                return Err(format!("the item {item} is not available"));
            }
            let shown = object_of_title(title);
            let v85 = self.is_v85();
            self.opened.insert(
                0,
                question_window(
                    &format!("Удалить \"{shown}\"?"),
                    ERROR_CAPTION,
                    &["Да".to_string(), "Нет".to_string()],
                    v85,
                ),
            );
            self.platform = Some((k, Platform::Delete));
            return Ok(());
        }
        if let Some(cmd) = it.command.as_deref().and_then(list_standard_command)
            && let Some(table) = forms.main_list_table(k)
        {
            if matches!(cmd, "Change" | "Copy") && forms.list_current_is_group(k, &table) {
                let v85 = self.is_v85();
                self.opened.insert(
                    0,
                    platform_message("Действие недоступно для строки группировки списка!", v85),
                );
                return Ok(());
            }
            if cmd != "Refresh"
                && cmd != "StandardSettings"
                && !forms.list_has_current_row(k, &table)
            {
                return Err(format!("the item {item} is not available"));
            }
            let mut b = a.clone();
            b.item = Some(table.clone());
            b.form = Some(name.clone());
            return match cmd {
                "Change" => {
                    b.kind = "table_change".into();
                    self.table_row(&b)
                }
                "Copy" => match forms.list_copy_target(k, &table)? {
                    Some((id, params)) => {
                        let mut w = self.open_target(onec_client::FormTarget::Form(id), &params)?;
                        if let Some(new) = w.live
                            && let Some(forms) = self.forms.as_mut()
                        {
                            forms.set_owner(new, FormOwner::Form(k));
                            if w.lock_owner {
                                w.opener = Some(k);
                            }
                        }
                        self.opened.insert(0, w);
                        if let Some(e) = self.pending_error.take() {
                            self.opened.insert(0, e);
                        }
                        Ok(())
                    }
                    None => {
                        b.kind = "table_copy".into();
                        self.table_row(&b)
                    }
                },
                "SetDeletionMark" => self.table_mark(&b),
                "Delete" => {
                    let text = if forms.current_record(k, &table).is_some() {
                        "Удалить запись?".to_string()
                    } else {
                        format!("Удалить \"{}\"?", forms.list_current_text(k, &table)?)
                    };
                    let v85 = self.is_v85();
                    self.opened.insert(
                        0,
                        question_window(
                            &text,
                            ERROR_CAPTION,
                            &["Да".to_string(), "Нет".to_string()],
                            v85,
                        ),
                    );
                    self.platform = Some((k, Platform::Delete));
                    Ok(())
                }
                "StandardSettings" => forms.list_standard_settings(k, &table),
                _ => forms.refresh_list(k, &table),
            };
        }
        let spec = crate::FormSpec::of(&self.r.app, &name).ok().or_else(|| {
            crate::proto::descr::generated_form_text(&self.r.app.model().config, &name)
                .and_then(|t| crate::FormSpec::from_text(&self.r.app, &name, &t).ok())
        });
        let command = spec
            .as_ref()
            .and_then(|s| s.desc.find(item))
            .and_then(|i| i.props.command_name.clone())
            .or_else(|| {
                let cid = view
                    .item_states
                    .iter()
                    .find(|i| i.name == item)
                    .and_then(|i| i.command.as_deref())?;
                view.command_ids
                    .iter()
                    .find(|(id, _)| id.eq_ignore_ascii_case(cid))
                    .map(|(_, cname)| format!("Form.Command.{cname}"))
            })
            .or_else(|| observe::auto_command(item))
            .or_else(|| added_form_command(&self.r.app.model().config, &name, item))
            .or_else(|| {
                let cid = view
                    .item_states
                    .iter()
                    .find(|i| i.name == item)
                    .and_then(|i| i.command.as_deref())?;
                view.commands
                    .iter()
                    .find(|c| c.id == cid)
                    .map(|c| format!("Form.Command.{}", c.name))
            });
        if command.is_none()
            && let Some(table_name) = view
                .item_states
                .iter()
                .find(|i| i.name == item)
                .and_then(|i| i.command.as_deref())
                .and_then(|c| c.split_once(':'))
                .filter(|(_, u)| u.eq_ignore_ascii_case("8d772f97-c0ef-47c0-9cb0-efea28c61341"))
                .and_then(|(id, _)| id.parse::<i64>().ok())
                .and_then(|id| {
                    view.item_states
                        .iter()
                        .find(|t| t.id == id && t.tag == "table")
                        .map(|t| t.name.clone())
                })
        {
            let has_row = view.current.as_ref().is_some_and(|c| {
                c.tables
                    .iter()
                    .any(|t| t.table == table_name && t.row.is_some())
            });
            if !has_row {
                return Err(format!("the item {item} is not available"));
            }
            let mut del = a.clone();
            del.kind = "table_delete".into();
            del.item = Some(table_name);
            return self.table_delete(&del);
        }
        if let Some(find) = view
            .item_states
            .iter()
            .find(|i| i.name == item && i.tag == "button")
            .and_then(|i| i.command.as_deref())
            .and_then(|c| c.split_once(':'))
            .and_then(|(id, uuid)| {
                let id: i64 = id.parse().ok()?;
                view.item_states
                    .iter()
                    .any(|f| f.id == id && f.kind.as_deref() == Some("SpreadsheetDocumentField"))
                    .then_some(uuid)
            })
            .and_then(|uuid| match uuid {
                SHEET_FIND => Some(true),
                SHEET_FIND_NEXT | SHEET_FIND_PREVIOUS => Some(false),
                _ => None,
            })
        {
            if find {
                self.form_settings_open = true;
            }
            return Ok(());
        }
        if let Some(cmd) = view
            .item_states
            .iter()
            .find(|i| i.name == item && i.tag == "button")
            .and_then(|i| i.command.as_deref())
            .filter(|c| *c == REPORT_PRINT || *c == REPORT_SAVE)
        {
            let (rows, columns) = forms.report_result_size(k)?;
            if cmd == REPORT_SAVE {
                return Ok(());
            }
            if rows == 0 || columns == 0 {
                let v85 = self.is_v85();
                self.opened.insert(
                    0,
                    platform_message("Нет информации для вывода на печать.", v85),
                );
                return Ok(());
            }
            return Err(format!(
                "«Печать…» of a report with a result of {rows} rows and {columns} columns: the print dialog is not \
                 implemented"
            ));
        }
        if view
            .item_states
            .iter()
            .find(|i| i.name == item && i.tag == "button")
            .and_then(|i| i.command.as_deref())
            == Some(yellowcode_core::remote::live::REPORT_NEW_WINDOW)
        {
            return self.report_new_window(k);
        }
        if command.is_none()
            && view
                .item_states
                .iter()
                .find(|i| i.name == item)
                .and_then(|i| i.command.as_deref())
                == Some(FORM_SETTINGS)
        {
            self.form_settings_open = true;
            return Ok(());
        }
        if command.is_none()
            && let Some(record) = forms.history_record(k, item, self.record_forms.get(&k))
        {
            return self.record_history(k, &record);
        }
        if command.is_none()
            && let Some(t) = forms.platform_form_target(k, item)?
        {
            if forms.is_report_storage_command(k, item) {
                return self.open_report_storage(k, t);
            }
            return self.open_platform_target(k, t);
        }
        if command.is_none()
            && let Some((id, params)) = forms.create_by_type_target(k, item)?
        {
            let w = self.open_target(onec_client::FormTarget::Form(id), &params)?;
            if let Some(new) = w.live
                && let Some(forms) = self.forms.as_mut()
            {
                forms.set_owner(new, FormOwner::Form(k));
            }
            self.opened.insert(0, w);
            if let Some(e) = self.pending_error.take() {
                self.opened.insert(0, e);
            }
            return Ok(());
        }
        if command
            .as_deref()
            .is_none_or(|c| c.contains(".Command.") && !c.starts_with("Form."))
            && let Some(id) = forms.object_command_of(k, item)
        {
            let before = forms.view(k).map_or(0, |v| v.clients.len());
            forms.set_answers(std::mem::take(&mut self.answers));
            let r = forms.object_command(k, item, &id);
            forms.set_answers(Vec::new());
            let raised = match (
                &r,
                forms.view(k).as_ref().and_then(|v| v.clients.get(before..)),
            ) {
                (Err(_), Some(runs)) => runs.iter().rev().find_map(|c| match &c.outcome {
                    onec_client::ClientOutcome::Failed {
                        text,
                        module,
                        line,
                        cause,
                    } => {
                        let placed = text
                            .split_once(": ")
                            .filter(|(code, _)| {
                                !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit())
                            })
                            .map_or(text.as_str(), |(_, rest)| rest);
                        server_placed(placed)
                            .then(|| (placed.to_string(), module.clone(), *line, cause.clone()))
                    }
                    _ => None,
                }),
                _ => None,
            };
            self.adopt_windows()?;
            self.show_asked(k, before);
            let cb_events = self
                .forms
                .as_mut()
                .map(yellowcode_core::remote::live::LiveForms::take_command_events)
                .unwrap_or_default();
            if !cb_events.is_empty() {
                self.show_asked_events(None, &cb_events);
            }
            if let Some((text, module, line, cause)) = raised {
                self.log_client_error(&text, &module, line);
                let w = self.error_window(&raised_text(&text, &module, line), cause.as_deref());
                let mut w = self.error_displayed(w)?;
                w.blocks_all = true;
                self.opened.insert(0, w);
                return Ok(());
            }
            return r;
        }
        if command.is_none()
            && let Some((table, cmd)) = forms.table_command_of(k, item)
        {
            let action = match cmd {
                "MoveUp" => RowAction::MoveUp,
                "MoveDown" => RowAction::MoveDown,
                "SortListAsc" => RowAction::Sort { asc: true },
                "SortListDesc" => RowAction::Sort { asc: false },
                "Add" => RowAction::Add,
                "ClearMarks" => return forms.load_table_marks_appearances(),
                "LevelDown" => return forms.list_view_command(k, &table, cmd),
                _ => {
                    return Err(format!(
                        "the table command {cmd} of {item} is not implemented in the replica"
                    ));
                }
            };
            return forms.row(k, &table, action);
        }
        let command = match command {
            Some(c) => c,
            None => {
                if let Some(target) = crate::proto::autoitems::based_on_target(
                    &self.r.app.model().config,
                    &name,
                    item,
                ) {
                    return self.create_based_on(k, &target, item);
                }
                return Err(format!(
                    "the item {item} has no command known to the replica"
                ));
            }
        };
        if let Some(c) = command.strip_prefix("Form.Command.") {
            let before = forms.view(k).map_or(0, |v| v.clients.len());
            let calls_before = forms.view(k).map_or(0, |v| v.calls.len());
            forms.set_answers(std::mem::take(&mut self.answers));
            let r = forms.click(k, item, c);
            forms.set_answers(Vec::new());
            let view = forms.view(k);
            let runs = view.as_ref().and_then(|v| v.clients.get(before..));
            let raised = match (&r, runs) {
                (Err(_), Some(runs)) => runs.iter().rev().find_map(|c| match &c.outcome {
                    onec_client::ClientOutcome::Failed {
                        text,
                        module,
                        line,
                        cause,
                    } if server_placed(text) => {
                        Some((text.clone(), module.clone(), *line, cause.clone()))
                    }
                    _ => None,
                }),
                _ => None,
            };
            let calls = view.as_ref().and_then(|v| v.calls.get(calls_before..));
            let raised = raised.or_else(|| match (&r, calls) {
                (Err(_), Some(calls)) => calls.iter().rev().find_map(|c| match &c.outcome {
                    onec_client::CallOutcome::Failed { text, causes, .. }
                        if server_placed(text) =>
                    {
                        let (module, line) = place_of(text)?;
                        Some((text.clone(), module, line, causes.first().cloned()))
                    }
                    _ => None,
                }),
                _ => None,
            });
            self.adopt_windows()?;
            self.show_asked(k, before);
            let cb_events = self
                .forms
                .as_mut()
                .map(yellowcode_core::remote::live::LiveForms::take_command_events)
                .unwrap_or_default();
            if !cb_events.is_empty() {
                self.show_asked_events(None, &cb_events);
            }
            if let Some((text, module, line, cause)) = raised {
                self.log_client_error(&text, &module, line);
                let w = self.error_window(&raised_text(&text, &module, line), cause.as_deref());
                let mut w = self.error_displayed(w)?;
                w.blocks_all = true;
                self.opened.insert(0, w);
                return Ok(());
            }
            return r;
        }
        if let Some((kind, object)) = command
            .strip_suffix(".StandardCommand.OpenList")
            .and_then(|o| o.split_once('.'))
            && let Some(k) = appobj::model::ObjKind::from_word(kind)
        {
            let ru = k.name(platform_catalog::messages::Lang::Ru);
            return self.open_link(&format!("e1cib/list/{ru}.{object}"));
        }
        if let Some((field, c)) = command
            .strip_prefix("Form.Item.")
            .and_then(|r| r.split_once(".StandardCommand."))
        {
            return match c {
                "Find" | "OutputList" => {
                    let Some(t) = forms.table_platform_target(k, field, c) else {
                        return Err(format!("the table {field} of {item} is not on the form"));
                    };
                    self.open_platform_target(k, t)
                }
                "MoveUp" => forms.row(k, field, RowAction::MoveUp),
                "MoveDown" => forms.row(k, field, RowAction::MoveDown),
                "SortListAsc" => forms.row(k, field, RowAction::Sort { asc: true }),
                "SortListDesc" => forms.row(k, field, RowAction::Sort { asc: false }),
                "LevelUp" | "LevelDown" | "Tree" | "List" | "HierarchicalList" => {
                    forms.list_view_command(k, field, c)
                }
                _ => forms.planner_command(k, field, c),
            };
        }
        if let Some(c) = command.strip_prefix("Form.StandardCommand.") {
            forms.before_standard_command(k, c)?;
        }
        match command.strip_prefix("Form.StandardCommand.") {
            Some("CompactViewMode") => forms.report_compact_view_mode(k),
            Some("NewWindow") => self.report_new_window(k),
            Some(
                "LoadVariant" | "SaveVariant" | "LoadReportSettings" | "SaveReportSettings"
                | "ReportSettings" | "ChangeVariant",
            ) => {
                let Some(t) = forms.platform_form_target(k, item)? else {
                    return Err(format!(
                        "the command {command} of a button without its command of a report is not implemented in \
                         the replica"
                    ));
                };
                self.open_report_storage(k, t)
            }
            Some("ClearChartAppearance") => forms.report_clear_chart_appearance(k),
            Some("ChangeHistory") => {
                if let Some(record) = self.record_forms.get(&k).cloned() {
                    return self.record_history(k, &record);
                }
                let Some(t) = forms.history_target(k, true)? else {
                    return Err(format!(
                        "the command {command} of a form without a reference is not implemented in the replica"
                    ));
                };
                let w = self.open_target(onec_client::FormTarget::Form(t.target), &t.params)?;
                if let Some(new) = w.live
                    && let Some(forms) = self.forms.as_mut()
                {
                    forms.set_owner(new, FormOwner::Form(k));
                }
                self.opened.insert(0, w);
                if let Some(e) = self.pending_error.take() {
                    self.opened.insert(0, e);
                }
                Ok(())
            }
            Some("Write") => {
                let document = observe::writable(&self.r.app.model().config, &name)?;
                let before = forms.view(k).map_or(0, |v| v.clients.len());
                let r = forms.write(k, document).map(drop);
                self.show_asked(k, before);
                match r {
                    Err(text) if is_platform_write_error(&text) => {
                        let w = self.error_window(&text, None);
                        let mut w = self.error_displayed(w)?;
                        w.error = Some(J::Null);
                        w.blocks_all = true;
                        self.opened.insert(0, w);
                        Ok(())
                    }
                    r => r,
                }
            }
            Some("WriteAndClose") if forms.is_created(k) => {
                forms.write_created(k)?;
                self.drop_closed_windows();
                Ok(())
            }
            Some("WriteAndClose") => {
                let document = observe::writable(&self.r.app.model().config, &name)?;
                let before = forms.view(k).map_or(0, |v| v.clients.len());
                if forms.write(k, document)? {
                    self.close_window(at);
                } else {
                    self.show_asked(k, before);
                }
                Ok(())
            }
            Some("Copy") => match self.record_forms.get(&k).cloned() {
                Some(record) => self.copy_record_form(k, &record),
                None => self.copy(k, &name),
            },
            Some(c @ ("Post" | "PostAndClose" | "UndoPosting")) => {
                let is_list = spec.as_ref().is_some_and(|s| {
                    s.desc
                        .attributes
                        .iter()
                        .any(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
                }) || forms.view(k).is_some_and(|v| {
                    v.attributes.iter().any(|a| {
                        a.main
                            && a.attribute
                                .field
                                .ty
                                .ids
                                .iter()
                                .any(|t| t.ends_with("DynamicList"))
                    })
                });
                if is_list && c != "PostAndClose" {
                    return forms.post_list_document(k, c == "Post");
                }
                if !observe::writable(&self.r.app.model().config, &name)? {
                    return Err(format!(
                        "the command {command} of {name} is not a command of a document"
                    ));
                }
                let mode = if c == "UndoPosting" {
                    "UndoPosting"
                } else {
                    "Posting"
                };
                let before = forms.view(k).map_or(0, |v| v.clients.len());
                let written = match forms.write_document(k, mode) {
                    Err(text) if is_platform_write_error(&text) => {
                        self.show_asked(k, before);
                        let w = self.error_window(&text, None);
                        let mut w = self.error_displayed(w)?;
                        w.error = Some(J::Null);
                        w.blocks_all = true;
                        self.opened.insert(0, w);
                        return Ok(());
                    }
                    r => r?,
                };
                if c == "PostAndClose" && written {
                    self.close_window(at);
                } else {
                    self.show_asked(k, before);
                }
                Ok(())
            }
            Some("Close") => {
                let answers = std::mem::take(&mut self.answers);
                self.user_close(at, answers, false).map(|_| ())
            }
            Some("Cancel") => {
                let answers = std::mem::take(&mut self.answers);
                self.user_close_with(at, answers, false, true).map(|_| ())
            }
            Some("SetDeletionMark") => {
                if forms.view(k).is_some_and(|v| v.modified) {
                    return Err(
                        "the deletion mark of a modified form is not implemented in the replica"
                            .into(),
                    );
                }
                let (marked, shown) = forms.deletion_mark(k)?;
                let text = if marked {
                    format!("Снять с \"{shown}\" пометку на удаление?")
                } else {
                    format!("Пометить \"{shown}\" на удаление?")
                };
                let v85 = self.is_v85();
                self.opened.insert(
                    0,
                    question_window(
                        &text,
                        ERROR_CAPTION,
                        &["Да".to_string(), "Нет".to_string()],
                        v85,
                    ),
                );
                self.platform = Some((k, Platform::Mark(!marked)));
                Ok(())
            }
            Some("Reread") => {
                if forms.view(k).is_some_and(|v| {
                    v.title
                        .as_deref()
                        .is_some_and(|t| t.trim_end_matches(" *").ends_with("(создание)"))
                }) {
                    return Err(format!("the item {item} is not available"));
                }
                if !forms.view(k).is_some_and(|v| v.modified) {
                    return forms.reread(k);
                }
                let v85 = self.is_v85();
                self.opened.insert(
                    0,
                    question_window(
                        "Данные изменены. Перечитать данные?",
                        ERROR_CAPTION,
                        &["Да".to_string(), "Нет".to_string()],
                        v85,
                    ),
                );
                self.platform = Some((k, Platform::Reread));
                Ok(())
            }
            Some("Generate") => {
                let calls_before = forms.view(k).map_or(0, |v| v.calls.len());
                let r = forms.compose_report(k);
                let raised = match (&r, forms.view(k)) {
                    (Err(_), Some(v)) => v.calls.get(calls_before..).and_then(|cs| {
                        cs.iter().rev().find_map(|c| match &c.outcome {
                            onec_client::CallOutcome::Failed { text, causes, .. } => {
                                Some((text.clone(), causes.first().cloned()))
                            }
                            _ => None,
                        })
                    }),
                    _ => None,
                };
                if let Some((text, cause)) = raised {
                    let w = self.error_window(&text, cause.as_deref());
                    let mut w = self.error_displayed(w)?;
                    if place_of(&text).is_none() && text.starts_with("-35:") {
                        w.error = None;
                    }
                    w.blocks_all = true;
                    self.opened.insert(0, w);
                    return Ok(());
                }
                r
            }
            Some(c @ ("Create" | "CreateFolder")) => {
                let table = forms
                    .main_list_table(k)
                    .unwrap_or_else(|| "Список".to_string());
                if self.open_new_list_object(at, &table, c == "CreateFolder")? {
                    Ok(())
                } else {
                    Err(format!(
                        "the command {command} on {name} is not implemented in the replica"
                    ))
                }
            }
            Some("Help") => {
                forms.open_help(k)?;
                self.adopt_windows()
            }
            _ => Err(format!(
                "the command {command} is not implemented in the replica"
            )),
        }
    }

    fn open_new_list_object(
        &mut self,
        at: usize,
        table: &str,
        is_group: bool,
    ) -> Result<bool, String> {
        let Some(list_k) = self.opened[at].live else {
            return Ok(false);
        };
        if !self
            .forms
            .as_ref()
            .is_some_and(|f| f.is_list_table(list_k, table))
        {
            return Ok(false);
        }
        let cfg = &self.r.app.model().config;
        let form_name = self.opened[at].name.clone();
        let target = if let Some((object, kind, handled)) = list_new_object(cfg, &form_name, table)
        {
            if handled && !is_group {
                return Ok(false);
            }
            Some((object, kind))
        } else {
            form_name.split_once('.').and_then(|(word, rest)| {
                let kind = appobj::model::ObjKind::from_word(word)?.md_kind();
                let obj_name = rest.split('.').next()?;
                let obj = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == kind && o.name == obj_name)?;
                Some((obj.id.to_string(), obj.kind))
            })
        };
        let Some((object, kind)) = target else {
            return Ok(false);
        };
        if kind == md_model::MdKind::InformationRegister && !is_group {
            return self.new_list_record(at, table, &object);
        }
        if !matches!(kind, md_model::MdKind::Catalog | md_model::MdKind::Document) {
            return Err(format!(
                "the addition of a row to the dynamic list {table} of a {kind:?} is not implemented in the replica"
            ));
        }
        let empty = || onec_client::Value::Structure(onec_client::Structure::new());
        let mut fill = onec_client::Structure::new();
        if kind == md_model::MdKind::Catalog
            && let Some(list_k) = self.opened[at].live
            && let Some(parent) = self
                .forms
                .as_ref()
                .and_then(|f| f.list_parent(list_k, table))
        {
            let _ = fill.insert("Родитель", onec_client::Value::Ref(parent));
        }
        let mut params = Vec::new();
        if !is_group {
            params.push(("ДополнительныеПараметры".to_string(), empty()));
        }
        params.push((
            "ЗначенияЗаполнения".to_string(),
            onec_client::Value::Structure(fill),
        ));
        params.push(("ПараметрыВыбора".to_string(), empty()));
        if kind == md_model::MdKind::Catalog {
            params.push(("ЭтоГруппа".to_string(), onec_client::Value::Bool(is_group)));
        }
        let md_kind = if is_group { 1 } else { 0 };
        let w = self.open_target(
            onec_client::FormTarget::Form(format!("urn:form:md:{md_kind}:{object}")),
            &params,
        )?;
        if let (Some(list), Some(new)) = (self.opened[at].live, w.live)
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(list));
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(true)
    }

    fn new_list_record(&mut self, at: usize, table: &str, object: &str) -> Result<bool, String> {
        let cfg = &self.r.app.model().config;
        let reg = cfg
            .objects
            .iter()
            .find(|o| {
                o.kind == md_model::MdKind::InformationRegister
                    && o.id.to_string().eq_ignore_ascii_case(object)
            })
            .ok_or_else(|| format!("{table}: no information register {object}"))?;
        if matches!(reg.prop("WriteMode"), Some(md_model::Value::Text(m)) if m != "Independent") {
            return Err(format!(
                "the addition of a row to the dynamic list {table} of the register {} written by a recorder is not \
                 implemented in the replica (not observed)",
                reg.name
            ));
        }
        let name = reg.name.clone();
        let key = onec_client::record::record_key_prm("ЗначениеКопирования", &name, &[])
            .map_err(|e| e.to_string())?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let id = forms.form_of_type(object, 3)?;
        forms.set_next_form_params(vec![
            key,
            "<prm><name>ЗначенияЗаполнения</name><val xsi:type=\"v8:Structure\"/></prm>"
                .to_string(),
        ]);
        let w = self.open_target(onec_client::FormTarget::Form(id), &[])?;
        if let (Some(list), Some(new)) = (self.opened[at].live, w.live)
            && let Some(forms) = self.forms.as_mut()
        {
            forms.set_owner(new, FormOwner::Form(list));
        }
        self.opened.insert(0, w);
        if let Some(e) = self.pending_error.take() {
            self.opened.insert(0, e);
        }
        Ok(true)
    }

    fn section(&mut self, a: &Action) -> Result<(), String> {
        let v85 = self.is_v85();
        if !v85 && (self.under_error() || self.under_question()) {
            return Err("the form is blocked by a modal window".into());
        }
        let title = a.command.as_deref().ok_or("section without command")?;
        if self.cmi_sections.is_none() {
            let forms = self
                .forms
                .as_mut()
                .ok_or("the session of the client did not start")?;
            let sections = forms.load_cmi()?;
            self.cmi_sections = Some(sections);
        }
        let sections = self.cmi_sections.as_deref().unwrap_or(&[]);
        fn find_sec<'s>(
            secs: &'s [onec_client::metadata::MdSection],
            title: &str,
        ) -> Option<&'s onec_client::metadata::MdSection> {
            for s in secs {
                if s.text.as_deref() == Some(title) || s.name.as_deref() == Some(title) {
                    return Some(s);
                }
                if let Some(hit) = find_sec(&s.children, title) {
                    return Some(hit);
                }
            }
            None
        }
        fn find_cmd_in(
            secs: &[onec_client::metadata::MdSection],
            title: &str,
            active: Option<&str>,
            under_active: bool,
        ) -> Option<(String, Option<String>)> {
            for s in secs {
                let here = under_active || active.is_none_or(|a| s.id == a);
                if here
                    && let Some(c) = s.commands.iter().find(|c| c.text.as_deref() == Some(title))
                {
                    return Some((c.id.clone(), c.url.clone()));
                }
                if let Some(hit) = find_cmd_in(&s.children, title, active, here) {
                    return Some(hit);
                }
            }
            None
        }
        let menu_only = a.menu == Some(crate::scenario::MenuArg::FunctionMenu(true));
        if !menu_only && let Some(sec) = find_sec(sections, title) {
            let id = sec.id.clone();
            let forms = self
                .forms
                .as_mut()
                .ok_or("the session of the client did not start")?;
            self.func_menu = forms.section_func_menu(&id)?;
            self.active_section = Some(id);
            self.section_menu_open = !v85;
            return Ok(());
        }
        if v85 && menu_only {
            let home_tab = self
                .home
                .forms
                .first()
                .and_then(|f| f["title"].as_str())
                .map(str::to_string)
                .or_else(|| {
                    self.forms
                        .as_ref()
                        .and_then(|f| f.session())
                        .is_some_and(onec_client::Session::has_home_page)
                        .then(|| observe::home_tab_title_85(&self.r.app.model().config))
                        .flatten()
                });
            if home_tab.as_deref() == Some(title) {
                return Ok(());
            }
        }
        let same = |c: &&onec_client::navcmd::FuncCommand| c.text == title;
        let in_menu = if menu_only {
            self.func_menu.iter().rev().find(same)
        } else {
            self.func_menu.iter().find(same)
        }
        .map(|c| (c.id.clone(), c.url.clone()));
        let (cmd_id, cmd_url) = in_menu
            .or_else(|| find_cmd_in(sections, title, self.active_section.as_deref(), false))
            .or_else(|| find_cmd_in(sections, title, None, true))
            .ok_or_else(|| format!("section not found: {title}"))?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        match forms.command_form(&cmd_id) {
            Ok(cf) => {
                if cf.usage_mode.as_deref() == Some("Single")
                    && self.opened.iter().any(|w| {
                        w.live
                            .and_then(|k| self.cmi_form_ids.get(&k))
                            .is_some_and(|id| id == &cf.form_id)
                    })
                {
                    return Ok(());
                }
                let w = self.open_target(onec_client::FormTarget::Form(cf.form_id.clone()), &[])?;
                self.section_menu_open = false;
                if let Some(k) = w.live {
                    self.cmi_form_ids.insert(k, cf.form_id);
                }
                self.push_opened(w);
                if let Some(e) = self.pending_error.take() {
                    self.opened.insert(0, e);
                }
                Ok(())
            }
            Err(e) => {
                if let Some(url) = cmd_url {
                    self.section_menu_open = false;
                    self.run_command_link(&url)
                } else {
                    Err(e)
                }
            }
        }
    }

    fn run_command_link(&mut self, link: &str) -> Result<(), String> {
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        forms.set_answers(std::mem::take(&mut self.answers));
        let r = forms.command_link(link);
        forms.set_answers(Vec::new());
        let cmd_events = forms.take_command_events();
        let cmd_outcome = forms.take_command_outcome();
        for e in &cmd_events {
            if let onec_client::ClientEvent::Output { kind, text } = e
                && kind == "Сообщить"
            {
                self.command_messages.push(text.clone());
            }
        }
        self.adopt_windows()?;
        self.show_asked_events(None, &cmd_events);
        if r.is_err()
            && let Some(onec_client::ClientOutcome::Failed {
                text,
                module,
                line,
                cause,
            }) = cmd_outcome
        {
            let placed = text
                .split_once(": ")
                .filter(|(code, _)| !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()))
                .map_or(text.as_str(), |(_, rest)| rest);
            self.log_client_error(placed, &module, line);
            let w = self.error_window(&raised_text(placed, &module, line), cause.as_deref());
            let mut w = self.error_displayed(w)?;
            w.blocks_all = true;
            self.opened.insert(0, w);
            return Ok(());
        }
        r
    }

    fn table_mark(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let table = a.item.as_deref().ok_or("table_mark without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let (reference, marked, shown) = forms.list_mark_now(k, table)?;
        let text = if marked {
            format!("Снять с \"{shown}\" пометку на удаление?")
        } else {
            format!("Пометить \"{shown}\" на удаление?")
        };
        let v85 = self.is_v85();
        self.opened.insert(
            0,
            question_window(
                &text,
                ERROR_CAPTION,
                &["Да".to_string(), "Нет".to_string()],
                v85,
            ),
        );
        self.platform = Some((
            k,
            Platform::ListMark {
                table: table.to_string(),
                reference,
                new: !marked,
            },
        ));
        Ok(())
    }

    fn table_rows(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let table = a.item.as_deref().ok_or("table_rows without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let limit = a.max.unwrap_or(20) as usize;
        let mut rows = Vec::new();
        for idx in 0..limit {
            let ok = {
                let forms = self
                    .forms
                    .as_mut()
                    .ok_or("the session of the client did not start")?;
                forms.row(k, table, RowAction::Activate(idx)).is_ok()
            };
            if !ok {
                break;
            }
            let w_snap = self.live_window(k);
            let (form_list, _) = self.form_json(&w_snap);
            let row_val = form_list
                .first()
                .and_then(|f| f.get("items"))
                .and_then(J::as_array)
                .and_then(|items| {
                    items.iter().find(|i| {
                        i.get("t").and_then(J::as_str) == Some("table")
                            && i.get("name").and_then(J::as_str) == Some(table)
                    })
                })
                .and_then(|t| t.get("row"))
                .cloned()
                .unwrap_or(J::Null);
            rows.push(row_val);
        }
        if rows.is_empty() {
            let w_snap = self.live_window(k);
            let (form_list, _) = self.form_json(&w_snap);
            let row_val = form_list
                .first()
                .and_then(|f| f.get("items"))
                .and_then(J::as_array)
                .and_then(|items| {
                    items
                        .iter()
                        .find(|i| i["t"] == "table" && i["name"] == table)
                })
                .and_then(|t| t.get("row"))
                .cloned()
                .unwrap_or(J::Null);
            let json = serde_json::to_string(&[row_val]).map_err(|e| e.to_string())?;
            return Err(format!("info:{json}"));
        }
        if !rows.is_empty() {
            let v85 = self.is_v85();
            if let Some(forms) = self.forms.as_mut() {
                let target =
                    first_row_target(v85, forms.list_parent(k, table).is_some(), rows.len());
                if forms.row(k, table, RowAction::Activate(target)).is_ok() {
                    self.table_row_index.insert((k, table.to_string()), target);
                }
            }
        }
        let json = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
        Err(format!("info:{json}"))
    }

    fn list_menus(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let target = a.item.as_deref().ok_or("list_menus without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let w_snap = self.live_window(k);
        let (form_list, _) = self.form_json(&w_snap);
        let items = form_list
            .first()
            .and_then(|f| f.get("items"))
            .and_then(J::as_array)
            .ok_or_else(|| format!("item not found: {target}"))?;
        let pos = items
            .iter()
            .position(|i| i.get("name").and_then(J::as_str) == Some(target))
            .or_else(|| {
                items
                    .iter()
                    .position(|i| i.get("title").and_then(J::as_str) == Some(target))
            })
            .ok_or_else(|| format!("item not found: {target}"))?;
        let el_d = items[pos].get("d").and_then(J::as_u64).unwrap_or(0);
        let format_panel = |panel_kind: &str| -> String {
            let mut found = None;
            for (idx, it) in items.iter().enumerate().skip(pos + 1) {
                let d = it.get("d").and_then(J::as_u64).unwrap_or(0);
                if d <= el_d {
                    break;
                }
                if d == el_d + 1 && it.get("kind").and_then(J::as_str) == Some(panel_kind) {
                    found = Some((idx, d));
                    break;
                }
            }
            let Some((p_idx, p_d)) = found else {
                return "none".to_string();
            };
            let mut out = String::new();
            for it in items.iter().skip(p_idx + 1) {
                let d = it.get("d").and_then(J::as_u64).unwrap_or(0);
                if d <= p_d {
                    break;
                }
                let ty = match it.get("t").and_then(J::as_str).unwrap_or("") {
                    "button" => "Тестируемая кнопка формы",
                    "group" => "Тестируемая группа формы",
                    "field" => "Тестируемое поле формы",
                    "table" => "Тестируемая таблица формы",
                    "decoration" => "Тестируемая декорация формы",
                    _ => "",
                };
                let name = it.get("name").and_then(J::as_str).unwrap_or("");
                let title = it.get("title").and_then(J::as_str).unwrap_or("");
                let vis = if it.get("visible").and_then(J::as_bool).unwrap_or(false) {
                    "v"
                } else {
                    "-"
                };
                let ena = if it.get("enabled").and_then(J::as_bool).unwrap_or(false) {
                    "e"
                } else {
                    "-"
                };
                out.push_str(&format!("{ty}|{name}|{title}|{vis}{ena};"));
            }
            out
        };
        let target_name = items[pos].get("name").and_then(J::as_str).unwrap_or(target);
        let has_hidden_context = self
            .forms
            .as_ref()
            .and_then(|f| f.view(k))
            .is_some_and(|v| {
                v.item_states
                    .iter()
                    .find(|i| i.name == target_name)
                    .is_some_and(|el| {
                        v.item_states.iter().any(|c| {
                            c.parent == Some(el.id)
                                && matches!(c.tag.as_str(), "contextMenu" | "contextMenuRef")
                        })
                    })
            });
        let ctx = match format_panel("Контекстное меню") {
            s if s == "none" && has_hidden_context => String::new(),
            s => s,
        };
        let bar = format_panel("Командная панель");
        Err(format!("info: context={ctx} bar={bar}"))
    }

    fn change(&mut self, a: &Action, change: &FieldChange) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let item = a.item.as_deref().ok_or("a change without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        forms.change(k, item, change)
    }

    fn select(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let item = a.item.as_deref().ok_or("a select without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        let is_radio = it.kind.as_deref() == Some("RadioButtonField");
        let is_input = it.kind.as_deref() == Some("InputField");
        if !is_radio && !is_input {
            return Err(format!(
                "select on the item {item} (no radio button or input field) is not implemented in the replica"
            ));
        }
        if !it.visible || !it.enabled {
            return Err(format!("the item {item} is not available"));
        }
        let items = it.choice.items();
        if items.is_empty() {
            if is_input
                && view
                    .layout
                    .as_ref()
                    .is_some_and(|l| l.is_quick_choice(item))
            {
                return forms.quick_select(k, item);
            }
            if is_input {
                return Err(format!(
                    "select on the item {item} (no radio button field) is not implemented in the replica"
                ));
            }
            return Err(format!(
                "the radio button field {item} has an empty choice list"
            ));
        }
        let shown = |v: &onec_client::ListItem| -> String {
            if !v.presentation.is_empty() {
                return v.presentation.clone();
            }
            match &v.value {
                onec_client::Value::EnumRef(e) => enum_synonym(self.r, e),
                _ => String::new(),
            }
        };
        let found = match (&a.choice, a.index) {
            (Some(c), _) => items.iter().find(|v| &shown(v) == c),
            (None, Some(i)) => items.get(i as usize),
            (None, None) => return Err("a select without choice".into()),
        };
        let value = found.map(|v| v.value.clone()).ok_or_else(|| {
            let known: Vec<String> = items.iter().map(&shown).collect();
            format!("the item {item} has no such variant (variants: {known:?})")
        })?;
        forms.select(k, item, value)
    }

    fn pick(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        let item = a.item.as_deref().ok_or("a pick without item")?;
        let text = a.text.as_deref().ok_or("a pick without text")?;
        let choice = a.choice.as_deref().ok_or("a pick without choice")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let before = self.header_text(k, item);
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let r = forms.pick(k, item, text, choice);
        if r.is_err()
            && let Some(t) = before
        {
            self.pick_kept = Some((k, item.to_string(), t));
        }
        r
    }

    fn header_text(&mut self, k: usize, item: &str) -> Option<J> {
        let view = self.forms.as_ref()?.view(k)?;
        let by_id = |id: i64| view.item_states.iter().find(|i| i.id == id);
        let it = view.item_states.iter().find(|i| i.name == item)?;
        let mut parent = it.parent;
        while let Some(p) = parent.and_then(by_id) {
            if p.tag == "table" {
                return None;
            }
            parent = p.parent;
        }
        let w = self.live_window(k);
        let (forms, _) = self.form_json(&w);
        forms
            .first()?
            .get("items")?
            .as_array()?
            .iter()
            .find(|i| i["name"] == item)
            .map(|i| i["text"].clone())
    }

    fn html_click(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        let item = a.item.as_deref().ok_or("html_click without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        if !it.visible || !it.enabled {
            return Err(format!("the item {item} is not available"));
        }
        forms.set_answers(std::mem::take(&mut self.answers));
        let r = forms.html_click(k, item, a.link.as_deref(), a.index);
        forms.set_answers(Vec::new());
        self.adopt_windows()?;
        r
    }

    fn addition_of(&mut self, a: &Action) -> Result<Option<bool>, String> {
        let Some(target) = a.item.as_deref() else {
            return Ok(None);
        };
        let Ok(at) = self.window_of(a) else {
            return Ok(None);
        };
        let Some(k) = self.opened[at].live else {
            return Ok(None);
        };
        let w_snap = self.live_window(k);
        let (form_list, _) = self.form_json(&w_snap);
        Ok(form_list
            .first()
            .and_then(|f| f.get("items"))
            .and_then(J::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|i| i.get("name").and_then(J::as_str) == Some(target))
            })
            .filter(|i| i.get("t").and_then(J::as_str) == Some("addition"))
            .map(|i| i.get("visible").and_then(J::as_bool) == Some(true)))
    }

    fn type_text(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let target = a.item.as_deref().ok_or("type without item")?;
        match self.addition_of(a)? {
            Some(visible) => self.type_into_addition(a, visible),
            None => Err(format!(
                "typing into {target} without leaving it is not implemented in the replica"
            )),
        }
    }

    fn type_into_addition(&mut self, a: &Action, visible: bool) -> Result<(), String> {
        let target = a.item.as_deref().unwrap_or_default();
        if self.is_v85() && !visible {
            return Err(format!("{ADDITION_TYPE}: {INVISIBLE} "));
        }
        Err(format!(
            "the {} of the addition {target} is not implemented in the replica",
            if a.kind == "clear" {
                "clearing"
            } else {
                "typing"
            }
        ))
    }

    fn switch_window(&mut self) -> Result<(), String> {
        let windows = self.opened.len() + usize::from(!self.home.forms.is_empty());
        if self.is_v85() || windows < 2 {
            return Err(format!(
                "exception: Метод не может быть вызван для данного объекта ({})",
                self.main_caption()
            ));
        }
        Ok(())
    }

    fn row_first(&mut self, a: &Action) -> Result<(), String> {
        let at = self.window_of(a)?;
        let table = a.item.as_deref().ok_or("an action on a row without item")?;
        let target = match (self.opened[at].live, self.forms.as_ref()) {
            (Some(k), Some(f)) => {
                let cur = f
                    .list_current_index(k, table)
                    .or_else(|| self.table_row_index.get(&(k, table.to_string())).copied())
                    .unwrap_or(0);
                first_row_target(self.is_v85(), f.list_parent(k, table).is_some(), cur + 1)
            }
            _ => 0,
        };
        let step = Action {
            kind: "row".into(),
            index: Some(target as u32),
            row: None,
            last: None,
            up: None,
            ..a.clone()
        };
        self.table_row(&step)
    }

    fn table_sort(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let table = a.item.as_deref().ok_or("table_sort without item")?;
        let column = a.column.as_deref().ok_or("table_sort without column")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        if !forms.is_list_table(k, table) {
            return Err(format!(
                "table_sort of {table} (not a dynamic list) is not implemented in the replica (not observed)"
            ));
        }
        forms.list_order(k, table, column)
    }

    fn row_step(&mut self, a: &Action) -> Result<(), String> {
        let at = self.window_of(a)?;
        let table = a.item.as_deref().ok_or("an action on a row without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let (cur, count) = match self.forms.as_ref() {
            Some(f) => (
                f.list_current_index(k, table)
                    .or_else(|| self.table_row_index.get(&(k, table.to_string())).copied())
                    .unwrap_or(0),
                f.table_rows(k, table),
            ),
            None => return Err("the session of the client did not start".into()),
        };
        let want = a.count.unwrap_or(1) as usize;
        let target = if a.kind == "row_next" {
            let t = cur.saturating_add(want);
            count.map_or(t, |c| t.min(c.saturating_sub(1)).max(cur))
        } else {
            cur.saturating_sub(want)
        };
        let moved = target.abs_diff(cur);
        let step = Action {
            kind: "row".into(),
            index: Some(target as u32),
            row: None,
            last: None,
            up: None,
            ..a.clone()
        };
        self.table_row(&step)?;
        Err(format!("info:{{\"moved\":{moved}}}"))
    }

    fn table_row(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let table = a.item.as_deref().ok_or("an action on a row without item")?;
        let action = match a.kind.as_str() {
            "row" => match (&a.row, a.last, a.up, a.index) {
                (Some(cells), _, _, _) => RowAction::Find(
                    cells
                        .iter()
                        .map(|(title, v)| {
                            let text = match v {
                                J::String(t) => t.clone(),
                                other => other.to_string(),
                            };
                            (title.clone(), text)
                        })
                        .collect(),
                ),
                (None, Some(true), up, index) => {
                    let count = self.opened[at]
                        .live
                        .and_then(|k| self.forms.as_ref().and_then(|f| f.table_rows(k, table)))
                        .unwrap_or(0);
                    let base = count.saturating_sub(1);
                    let after_up = base.saturating_sub(up.unwrap_or(0) as usize);
                    RowAction::Activate(after_up.saturating_add(index.unwrap_or(0) as usize))
                }
                (None, _, Some(up), index) => {
                    let cur = self.opened[at]
                        .live
                        .and_then(|k| self.table_row_index.get(&(k, table.to_string())).copied())
                        .unwrap_or(0);
                    let after_up = cur.saturating_sub(up as usize);
                    RowAction::Activate(after_up.saturating_add(index.unwrap_or(0) as usize))
                }
                (None, _, None, Some(n)) => RowAction::Activate(n as usize),
                (None, _, None, None) => return Err("row without index".into()),
            },
            "row_last" => match self.opened[at].live {
                Some(k)
                    if self
                        .forms
                        .as_ref()
                        .is_some_and(|f| f.is_list_table(k, table)) =>
                {
                    RowAction::Last
                }
                live => {
                    let count = live
                        .and_then(|k| self.forms.as_ref().and_then(|f| f.table_rows(k, table)))
                        .ok_or_else(|| {
                            format!("{table}: the rows of the table are not known here")
                        })?;
                    RowAction::Activate(count.saturating_sub(1))
                }
            },
            "table_change" => RowAction::StartEdit,
            "table_choose" => RowAction::Choose,
            "table_expand" => RowAction::Expand,
            "table_copy" => RowAction::Copy,
            "table_add" => RowAction::Add,
            "table_delete" => RowAction::Delete,
            _ => RowAction::EndEdit {
                cancel: a.cancel.unwrap_or(false),
            },
        };
        if action == RowAction::Add && self.open_new_list_object(at, table, false)? {
            return Ok(());
        }
        if matches!(action, RowAction::Copy | RowAction::StartEdit)
            && let Some(k) = self.opened[at].live
            && let Some(record) = self.forms.as_ref().and_then(|f| f.current_record(k, table))
        {
            if action == RowAction::StartEdit
                && record
                    .type_name
                    .as_deref()
                    .is_some_and(|t| t.starts_with("AccumulationRegisterRecordKey."))
                && let Some(onec_client::Value::Ref(reference)) = record
                    .parts
                    .iter()
                    .find(|p| p.name.as_deref() == Some("Recorder"))
                    .map(|p| p.value.clone())
            {
                let w = self.open_target(
                    onec_client::FormTarget::Object {
                        reference,
                        key: None,
                    },
                    &[],
                )?;
                if let Some(new) = w.live
                    && let Some(forms) = self.forms.as_mut()
                {
                    forms.set_owner(new, FormOwner::Form(k));
                }
                self.opened.insert(0, w);
                if let Some(e) = self.pending_error.take() {
                    self.opened.insert(0, e);
                }
                return Ok(());
            }
            return self.copy_record(k, &record, action == RowAction::Copy);
        }
        if action == RowAction::StartEdit
            && let Some(k) = self.opened[at].live
            && let Some((reference, folder)) = self
                .forms
                .as_ref()
                .and_then(|f| f.current_list_ref(k, table))
        {
            let w = if folder
                && let Some(obj_name) = reference.type_name().local().strip_prefix("CatalogRef.")
                && let Some(obj) = self
                    .r
                    .app
                    .model()
                    .config
                    .objects
                    .iter()
                    .find(|o| o.kind == md_model::MdKind::Catalog && o.name == obj_name)
            {
                let alt = format!("urn:form:md:1:{}", obj.id);
                let params = vec![("Ключ".to_string(), onec_client::Value::Ref(reference))];
                self.open_target(onec_client::FormTarget::Form(alt), &params)?
            } else {
                self.open_target(
                    onec_client::FormTarget::Object {
                        reference,
                        key: None,
                    },
                    &[],
                )?
            };
            if let Some(new) = w.live
                && let Some(forms) = self.forms.as_mut()
            {
                forms.set_owner(new, FormOwner::Form(k));
            }
            self.push_opened(w);
            if let Some(e) = self.pending_error.take() {
                self.opened.insert(0, e);
            }
            return Ok(());
        }
        if action == RowAction::Copy
            && let Some(k) = self.opened[at].live
            && let Some((reference, _)) = self
                .forms
                .as_ref()
                .and_then(|f| f.current_list_ref(k, table))
            && let Some(obj_name) = reference.type_name().local().strip_prefix("DocumentRef.")
            && let Some(obj) = self
                .r
                .app
                .model()
                .config
                .objects
                .iter()
                .find(|o| o.kind == md_model::MdKind::Document && o.name == obj_name)
        {
            let alt = format!("urn:form:md:0:{}", obj.id);
            let params = vec![(
                "ЗначениеКопирования".to_string(),
                onec_client::Value::Ref(reference),
            )];
            let w = self.open_target(onec_client::FormTarget::Form(alt), &params)?;
            self.opened.insert(0, w);
            if let Some(e) = self.pending_error.take() {
                self.opened.insert(0, e);
            }
            return Ok(());
        }
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        if let Some(r) = self.empty_table_row(k, table, &action) {
            return r;
        }
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let form_name = self.opened[at].name.clone();
        let why = |e: String| match crate::proto::query::list_without_rows(&form_name, table) {
            Some(w) => format!("the list {table} opened without its rows: {w}"),
            None => e,
        };
        if action == RowAction::Choose {
            match forms.choose_row(k, table).map_err(why)? {
                ListChosen::Done => return Ok(()),
                ListChosen::Open(r) => {
                    let w = self.open_target(
                        onec_client::FormTarget::Object {
                            reference: r,
                            key: None,
                        },
                        &[],
                    )?;
                    self.opened.insert(0, w);
                    if let Some(e) = self.pending_error.take() {
                        self.opened.insert(0, e);
                    }
                    return Ok(());
                }
                ListChosen::NotList => {}
            }
        }
        let choose = action == RowAction::Choose;
        let activated = match action {
            RowAction::Activate(n) => Some(n),
            _ => None,
        };
        let last = action == RowAction::Last;
        let r = forms.row(k, table, action).map_err(why);
        if last {
            match forms.list_current_index(k, table) {
                Some(n) => self.table_row_index.insert((k, table.to_string()), n),
                None => self.table_row_index.remove(&(k, table.to_string())),
            };
        }
        if let Some(n) = activated {
            if r.is_ok() {
                self.table_row_index.insert((k, table.to_string()), n);
            } else if let Some(count) = self.forms.as_ref().and_then(|f| f.table_rows(k, table))
                && count > 0
            {
                self.table_row_index
                    .insert((k, table.to_string()), n.min(count - 1));
            }
        } else if choose {
            self.table_row_index.remove(&(k, table.to_string()));
        }
        if choose {
            self.adopt_windows_opened_by(Some(k))?;
        }
        r
    }

    fn empty_table_row(
        &mut self,
        k: usize,
        table: &str,
        action: &RowAction,
    ) -> Option<Result<(), String>> {
        let empty_row = self.empty_row.take();
        let forms = self.forms.as_ref()?;
        if forms.table_rows(k, table) != Some(0) {
            return None;
        }
        match action {
            RowAction::Activate(0) => {
                self.empty_row = Some((k, table.to_string()));
                self.focus = Some((k, table.to_string()));
                Some(Ok(()))
            }
            RowAction::Activate(1) => {
                self.focus = Some((k, table.to_string()));
                Some(Err(format!("{table}: no row 2, the table shows no rows")))
            }
            RowAction::Choose
                if empty_row
                    .as_ref()
                    .is_some_and(|(f, t)| *f == k && t == table) =>
            {
                self.empty_row = empty_row;
                Some(Ok(()))
            }
            _ => None,
        }
    }

    fn table_delete(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let table = a.item.as_deref().ok_or("table_delete without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_ref()
            .ok_or("the session of the client did not start")?;
        if forms.table_rows(k, table) == Some(0) {
            self.focus = Some((k, table.to_string()));
            return Err(format!(
                "{table}: no row to delete, the table shows no rows"
            ));
        }
        self.table_row(a)
    }

    fn activate_item(&mut self, a: &Action) -> Result<(), String> {
        if self.blocked() {
            return Err("the form is blocked by a modal window".into());
        }
        let at = self.window_of(a)?;
        if self.window_locked(at) {
            return Err(self.locked_err(at));
        }
        let item = a.item.as_deref().ok_or("activate_item without item")?;
        let k = self.opened[at]
            .live
            .ok_or("the window has no form of the configuration")?;
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        let view = forms.view(k).ok_or("the form is closed")?;
        let it = view
            .item_states
            .iter()
            .find(|i| i.name == item)
            .ok_or_else(|| format!("no item {item}"))?;
        if !it.visible || !it.enabled {
            return Err(format!("the item {item} is not available"));
        }
        if view
            .current
            .as_ref()
            .and_then(|c| c.item.as_deref())
            .is_some_and(|c| c == item)
        {
            return Ok(());
        }
        forms.page(k, item)
    }

    fn open_target(
        &mut self,
        target: onec_client::FormTarget,
        params: &[(String, onec_client::Value)],
    ) -> Result<Window, String> {
        self.open_target_or_refused(target, params)?
            .ok_or_else(|| "the form is not shown (Отказ)".into())
    }

    fn open_target_or_refused(
        &mut self,
        target: onec_client::FormTarget,
        params: &[(String, onec_client::Value)],
    ) -> Result<Option<Window>, String> {
        let opened = {
            let forms = self
                .forms
                .as_mut()
                .ok_or("the session of the client did not start")?;
            forms.set_answers(std::mem::take(&mut self.answers));
            let opened = forms.open_with(&target, params);
            forms.set_answers(Vec::new());
            opened
        };
        match opened {
            Ok(o) => {
                let events: Vec<onec_client::ClientEvent> = self
                    .forms
                    .as_ref()
                    .and_then(|forms| forms.view(o.index))
                    .map(|v| {
                        v.clients
                            .iter()
                            .flat_map(|c| c.events.iter().cloned())
                            .collect()
                    })
                    .unwrap_or_default();
                if !o.shown {
                    let w = self.live_window(o.index);
                    let destroys_async_dialogs = if self.is_v85() {
                        w.modal
                    } else {
                        w.lock_owner || w.modal
                    };
                    if let Some(forms) = self.forms.as_mut() {
                        forms.close(o.index);
                    }
                    if destroys_async_dialogs {
                        let kept: Vec<_> = events
                            .into_iter()
                            .filter(|e| {
                                !matches!(
                                    e,
                                    onec_client::ClientEvent::Dialog { kind, .. }
                                        if matches!(
                                            kind.as_str(),
                                            "ПоказатьПредупреждение" | "ПредупреждениеАсинх"
                                        )
                                )
                            })
                            .collect();
                        self.show_asked_events(None, &kept);
                    } else {
                        self.show_asked_events(None, &events);
                    }
                    return Ok(None);
                }
                if !events.is_empty() {
                    self.pending_open_events.push((Some(o.index), events));
                }
                let error = match o.failed {
                    None => None,
                    Some(onec_client::ClientOutcome::Failed {
                        text,
                        module,
                        line,
                        cause,
                    }) => {
                        self.log_client_error(&text, &module, line);
                        let w =
                            self.error_window(&raised_text(&text, &module, line), cause.as_deref());
                        Some(self.error_displayed(w)?)
                    }
                    Some(other) => {
                        if let Some(forms) = self.forms.as_mut() {
                            forms.close(o.index);
                        }
                        return Err(format!(
                            "not implemented in the replica (client): {other:?}"
                        ));
                    }
                };
                self.pending_error = error;
                Ok(Some(self.live_window(o.index)))
            }
            Err(onec_client::SessionError::Step {
                status: 400,
                message,
                ..
            }) if is_platform_open_error(&message) => {
                if let Some(f) = self.forms.as_mut() {
                    self.main_messages
                        .extend(f.take_stray_messages().into_iter().map(|m| m.text));
                }
                let info = self.forms.as_ref().and_then(|f| f.last_exception());
                let mut w = self.error_window_with(&message, None, info.as_ref());
                w.error = Some(J::Null);
                Ok(Some(w))
            }
            Err(e) => {
                let text = e.to_string();
                if text.contains("not implemented in the replica") {
                    return Err(text);
                }
                let (err_text, cause) = match &e {
                    onec_client::SessionError::Step {
                        status: 400,
                        message,
                        causes,
                        ..
                    } if message.trim() == "-52:" && !causes.is_empty() => {
                        (String::new(), causes.first().cloned())
                    }
                    onec_client::SessionError::Step { causes, .. } => {
                        (text.clone(), causes.first().cloned())
                    }
                    _ => (text.clone(), None),
                };
                let info = self.forms.as_ref().and_then(|f| f.last_exception());
                let w = self.error_window_with(&err_text, cause.as_deref(), info.as_ref());
                self.error_displayed(w).map(Some)
            }
        }
    }

    fn adopt_windows(&mut self) -> Result<(), String> {
        self.adopt_windows_opened_by(None)
    }

    fn adopt_windows_opened_by(&mut self, opener: Option<usize>) -> Result<(), String> {
        let adopted = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?
            .take_adopted();
        for o in adopted {
            let mut w = self.live_window(o.index);
            let owner = self.forms.as_ref().map(|f| f.owner(o.index));
            let is_live_win = |k: usize| {
                self.opened
                    .iter()
                    .any(|x| x.under.first().copied().or(x.live) == Some(k))
            };
            let live_owner = match owner {
                Some(FormOwner::Form(k)) | Some(FormOwner::Item { form: k, .. }) => is_live_win(k),
                _ => false,
            };
            if w.lock_owner && !live_owner {
                let fallback = opener
                    .filter(|&k| is_live_win(k))
                    .or_else(|| {
                        self.forms
                            .as_ref()
                            .and_then(|f| f.opened_by(o.index))
                            .filter(|&k| is_live_win(k))
                    })
                    .or_else(|| {
                        self.opened
                            .first()
                            .and_then(|x| x.under.first().copied().or(x.live))
                    });
                if let Some(target) = fallback {
                    w.opener = Some(target);
                } else if !self.home.forms.is_empty() {
                    w.locks_home = true;
                }
            }
            self.push_opened(w);
            self.show_asked(o.index, 0);
        }
        Ok(())
    }

    fn live_window(&self, index: usize) -> Window {
        let view = self
            .forms
            .as_ref()
            .and_then(|f| f.view(index))
            .unwrap_or_default();
        let name = observe::russian_name(&view);
        let code_mode = self
            .forms
            .as_ref()
            .map_or(CodeWindowMode::Default, |f| f.opened_mode(index));
        let (modal, lock_owner) = match code_mode {
            CodeWindowMode::Independent => (false, false),
            CodeWindowMode::LockOwner => (false, true),
            CodeWindowMode::LockWholeInterface => (true, false),
            CodeWindowMode::Default => {
                let mode = self
                    .forms
                    .as_ref()
                    .and_then(|f| f.lock_mode(index))
                    .or_else(|| observe::opening_mode(&self.r.app.model().config, &name))
                    .or_else(|| {
                        (name == observe::LIST_SETTINGS_NAME)
                            .then(|| "LockWholeInterface".to_string())
                    });
                (
                    mode.as_deref() == Some("LockWholeInterface"),
                    mode.as_deref() == Some("LockOwner"),
                )
            }
        };
        Window {
            caption: String::new(),
            main: false,
            home: false,
            forms: Vec::new(),
            live: Some(index),
            error: None,
            modal,
            lock_owner,
            question: false,
            blocks_all: false,
            name,
            under: Vec::new(),
            opener: None,
            locks_home: false,
            v85_secondary: false,
        }
    }

    fn error_displayed(&mut self, w: Window) -> Result<Window, String> {
        let e = w.error.clone().unwrap_or(J::Null);
        let description = e.get("description").and_then(J::as_str).unwrap_or("");
        let module = e.get("module").and_then(J::as_str).unwrap_or("");
        let line = e
            .get("line")
            .and_then(J::as_u64)
            .and_then(|l| u32::try_from(l).ok())
            .unwrap_or(0);
        let forms = self
            .forms
            .as_mut()
            .ok_or("the session of the client did not start")?;
        forms
            .error_display(description, module, line)
            .map_err(|t| format!("not implemented in the replica (client): {t}"))?;
        Ok(w)
    }

    fn log_client_error(&self, text: &str, module: &str, line: u32) {
        let source = observe::error_of(&self.r.app, &format!("{{{module}({line})}}: {text}"), None)
            .get("source")
            .and_then(J::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let time = clock::session_now(&self.r.app, self.r.env.clone());
        let host = ["COMPUTERNAME", "HOSTNAME"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| "localhost".to_owned());
        self.r.app.log_client_error(
            time,
            &host,
            5,
            &format!("{text}\n{{{module}({line})}}:{source}"),
        );
    }

    fn error_window(&self, text: &str, cause: Option<&str>) -> Window {
        let info = self.forms.as_ref().and_then(|f| f.last_exception());
        self.error_window_with(text, cause, info.as_ref())
    }

    fn error_window_with(
        &self,
        text: &str,
        cause: Option<&str>,
        info: Option<&onec_client::ExceptionInfo>,
    ) -> Window {
        let error = observe::error_of(&self.r.app, text, cause);
        let compat = compat_num(&self.r.app.model().config);
        let (title, can_create_report) = error_window_display(compat, text, info);
        let mut f = Map::new();
        f.insert("name".into(), json!("ErrorWindow"));
        f.insert("title".into(), json!(ERROR_CAPTION));
        f.insert("blocked".into(), json!(false));
        f.insert("current".into(), json!("OK"));
        f.insert("enabled".into(), json!(true));
        f.insert("modified".into(), json!(false));
        f.insert("readonly".into(), json!(false));
        f.insert(
            "items".into(),
            observe::error_window_items_with(&title, can_create_report, self.is_v85()),
        );
        Window {
            caption: ERROR_CAPTION.into(),
            main: false,
            home: false,
            forms: vec![J::Object(f)],
            live: None,
            error: Some(error),
            modal: false,
            lock_owner: false,
            question: false,
            blocks_all: false,
            name: "ErrorWindow".into(),
            under: Vec::new(),
            opener: None,
            locks_home: false,
            v85_secondary: false,
        }
    }
    fn is_v85(&self) -> bool {
        self.forms
            .as_ref()
            .and_then(|f| f.session())
            .is_some_and(onec_client::Session::is_interface_85)
            || interface_85(self.r.app.model().config.as_ref())
    }
}

fn tm_find_order(items: &[J]) -> Vec<usize> {
    let depth = |n: usize| items[n].get("d").and_then(J::as_u64).unwrap_or(0);
    let mut children: std::collections::HashMap<Option<usize>, Vec<usize>> =
        std::collections::HashMap::new();
    let mut stack: Vec<usize> = Vec::new();
    for n in 0..items.len() {
        while stack.last().is_some_and(|&p| depth(p) >= depth(n)) {
            stack.pop();
        }
        children.entry(stack.last().copied()).or_default().push(n);
        stack.push(n);
    }
    fn walk(
        node: Option<usize>,
        children: &std::collections::HashMap<Option<usize>, Vec<usize>>,
        out: &mut Vec<usize>,
    ) {
        let Some(kids) = children.get(&node) else {
            return;
        };
        out.extend(kids.iter().copied());
        for &c in kids {
            walk(Some(c), children, out);
        }
    }
    let mut out = Vec::with_capacity(items.len());
    walk(None, &children, &mut out);
    out
}

fn is_v85_top_level(w: &Window) -> bool {
    w.error.is_some()
        || w.modal
        || w.blocks_all
        || w.modal_dialog()
        || choosing_element(Some(w))
        || w.v85_secondary
}
fn compat_num(cfg: &md_model::Configuration) -> u32 {
    let m = cfg
        .props
        .iter()
        .find_map(|p| {
            if p.name == "CompatibilityMode"
                && let md_model::Value::Text(s) = &p.value
            {
                Some(s.as_str())
            } else {
                None
            }
        })
        .unwrap_or("Version8_5_1");
    let digits: Vec<u32> = m
        .trim_start_matches("Version")
        .split('_')
        .filter_map(|p| p.parse().ok())
        .collect();
    match digits.as_slice() {
        [a, b, c] => a * 10000 + b * 100 + c,
        _ => 80501,
    }
}

fn normalize_error_title(s: &str) -> String {
    s.replace("\r\n", " ").replace('\n', " ")
}

fn fallback_brief_error(text: &str) -> String {
    if let Some((_, rest)) = text.strip_prefix('{').and_then(|r| r.split_once("}: ")) {
        return rest.trim().to_string();
    }
    if let Some((code, rest)) = text.split_once(": ")
        && code
            .trim_start_matches('-')
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        return rest.trim().to_string();
    }
    text.trim().to_string()
}

fn error_window_display(
    compat: u32,
    text: &str,
    info: Option<&onec_client::ExceptionInfo>,
) -> (String, bool) {
    let can_create_report = info.is_none_or(|i| i.can_create_report);
    let raw_title = if compat < 80317 {
        match info.map(|i| i.brief.as_str()).filter(|b| !b.is_empty()) {
            Some(brief) => brief.to_string(),
            None => fallback_brief_error(text),
        }
    } else {
        match info.and_then(|i| i.friendly.as_deref()) {
            Some(friendly) => friendly.to_string(),
            None => return (observe::DEFAULT_ERROR_TEXT.to_string(), can_create_report),
        }
    };
    (normalize_error_title(&raw_title), can_create_report)
}

fn is_platform_open_error(message: &str) -> bool {
    message.starts_with("-16:")
        || (place_of(message).is_none()
            && (message.starts_with("-36:") || message.starts_with("-58:")))
}

fn is_platform_write_error(message: &str) -> bool {
    message
        .strip_prefix("-52:")
        .is_some_and(|rest| place_of(rest.trim_start()).is_none())
}

fn place_of(text: &str) -> Option<(String, u32)> {
    let (place, _) = text.strip_prefix('{')?.split_once("}: ")?;
    let (module, line) = place.rsplit_once('(')?;
    Some((module.to_string(), line.strip_suffix(')')?.parse().ok()?))
}

fn server_placed(text: &str) -> bool {
    text.strip_prefix('{')
        .and_then(|r| r.split_once("}: "))
        .is_some_and(|(place, _)| place.ends_with(')') && place.contains('('))
}

fn raised_text(text: &str, module: &str, line: u32) -> String {
    if server_placed(text) {
        text.to_string()
    } else {
        format!("{{{module}({line})}}: {text}")
    }
}

fn enum_synonym(r: &Replica, e: &onec_client::EnumRef) -> String {
    let cfg = &r.app.model().config;
    let ty = e.type_name().local();
    let enum_name = ty.strip_prefix("EnumRef.").unwrap_or(ty);
    cfg.objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::Enum && o.name == enum_name)
        .and_then(|o| {
            o.children
                .iter()
                .find(|c| c.tag == md_model::ChildTag::EnumValue && c.name == e.name())
        })
        .and_then(|v| {
            v.synonym
                .0
                .iter()
                .find(|(l, _)| l == "ru")
                .or_else(|| v.synonym.0.first())
                .map(|(_, t)| t.clone())
        })
        .unwrap_or_else(|| e.name().to_string())
}

pub fn normalize(line: &J, masks: &[J]) -> J {
    let mut o = line.clone();
    let Some(m) = o.as_object_mut() else {
        return o;
    };
    if m.contains_key("format") {
        m.remove("started_utc");
        m.remove("side");
        return o;
    }
    m.remove("ms");
    let failed = match m.get("fail") {
        Some(J::Bool(b)) => *b,
        Some(J::Null) | None => false,
        Some(_) => true,
    };
    m.insert("fail".into(), J::Bool(failed));
    if let Some(J::Array(ws)) = m.get_mut("windows") {
        for w in ws {
            if let Some(J::Array(fs)) = w.get_mut("forms") {
                for f in fs {
                    apply_masks(f, masks);
                    mask_event_log_row(f);
                    if let Some(short) = platform_form_compared(f) {
                        *f = short;
                    }
                }
            }
        }
    }
    mask_stand_in(&mut o);
    o
}

pub fn compared_line(line: &J) -> J {
    let mut o = line.clone();
    if let Some(J::Array(ws)) = o.get_mut("windows") {
        for w in ws {
            if let Some(J::Array(fs)) = w.get_mut("forms") {
                for f in fs {
                    mask_event_log_row(f);
                    if f.get("items").is_some()
                        && let Some(short) = platform_form_compared(f)
                    {
                        *f = short;
                    }
                }
            }
        }
    }
    o
}

const EVENT_LOG_CARD_FIELDS: &[&str] = &["Событие", "Компьютер", "РабочийСервер"];
const EVENT_LOG_HOST_FIELDS: &[&str] = &["Компьютер", "РабочийСервер"];

fn mask_event_log_row(form: &mut J) {
    let Some(J::Array(items)) = form.get_mut("items") else {
        return;
    };
    let is_event_card = EVENT_LOG_CARD_FIELDS.iter().all(|req| {
        items.iter().any(|it| {
            it.get("t").and_then(J::as_str) == Some("field")
                && it.get("name").and_then(J::as_str) == Some(*req)
        })
    });
    for it in items {
        if it.get("t").and_then(J::as_str) == Some("table")
            && it.get("name").and_then(J::as_str) == Some("Журнал")
        {
            if let Some(J::Object(row)) = it.get_mut("row")
                && row.contains_key("Событие")
                && row.contains_key("Компьютер")
            {
                for k in ["Компьютер", "Дата, время"] {
                    if let Some(v) = row.get_mut(k) {
                        *v = J::from("*");
                    }
                }
            }
        } else if is_event_card
            && it.get("t").and_then(J::as_str) == Some("field")
            && it
                .get("name")
                .and_then(J::as_str)
                .is_some_and(|n| EVENT_LOG_HOST_FIELDS.contains(&n))
            && let Some(J::String(text)) = it.get_mut("text")
            && !text.is_empty()
        {
            *text = "*".into();
        }
    }
}

fn mask_stand_in(v: &mut J) {
    match v {
        J::String(s) => {
            if s.contains("stand") {
                *s = crate::scenario::mask_stand(s);
            }
        }
        J::Array(a) => a.iter_mut().for_each(mask_stand_in),
        J::Object(m) => m.values_mut().for_each(mask_stand_in),
        _ => {}
    }
}

pub fn moment(line: &mut J, today: &str) {
    match line {
        J::String(s) => {
            if today.is_empty() || !s.contains(today) {
                return;
            }
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find(today) {
                out.push_str(&rest[..i]);
                let after = &rest[i + today.len()..];
                let time_len = after
                    .strip_prefix(' ')
                    .map(|t| {
                        let n = t
                            .char_indices()
                            .take_while(|(_, c)| c.is_ascii_digit() || *c == ':')
                            .count();
                        (n, t[..n].matches(':').count() == 2)
                    })
                    .filter(|(_, ok)| *ok)
                    .map(|(n, _)| n + 1);
                match time_len {
                    Some(n) => {
                        let t = &after[1..n];
                        out.push_str(if t == "0:00:00" { "<today>" } else { "<now>" });
                        rest = &after[n..];
                    }
                    None => {
                        out.push_str("<today>");
                        rest = after;
                    }
                }
            }
            out.push_str(rest);
            *s = out;
        }
        J::Array(a) => a.iter_mut().for_each(|x| moment(x, today)),
        J::Object(o) => o.values_mut().for_each(|x| moment(x, today)),
        _ => {}
    }
}

fn apply_masks(f: &mut J, masks: &[J]) {
    let name = f
        .get("name")
        .and_then(J::as_str)
        .unwrap_or_default()
        .to_string();
    for m in masks {
        if m.get("form").and_then(J::as_str) != Some(name.as_str()) {
            continue;
        }
        let Some(field) = m.get("field").and_then(J::as_str) else {
            continue;
        };
        match m.get("item").and_then(J::as_str) {
            None => {
                if let Some(o) = f.as_object_mut()
                    && o.contains_key(field)
                {
                    o.insert(field.into(), json!("*"));
                }
            }
            Some(item) => {
                if let Some(J::Array(items)) = f.get_mut("items") {
                    for it in items {
                        if it.get("name").and_then(J::as_str) == Some(item)
                            && let Some(o) = it.as_object_mut()
                            && o.contains_key(field)
                        {
                            o.insert(field.into(), json!("*"));
                        }
                    }
                }
            }
        }
    }
}

pub fn first_difference(theirs: &[J], ours: &[J]) -> Option<(usize, String, J, J)> {
    for (i, (a, b)) in theirs.iter().zip(ours).enumerate() {
        if let Some((p, x, y)) = diff(a, b, String::new()) {
            return Some((i, p, x, y));
        }
    }
    if theirs.len() != ours.len() {
        return Some((
            theirs.len().min(ours.len()),
            "lines".into(),
            json!(theirs.len()),
            json!(ours.len()),
        ));
    }
    None
}

fn diff(a: &J, b: &J, path: String) -> Option<(String, J, J)> {
    match (a, b) {
        (J::Object(x), J::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let p = format!("{path}.{k}");
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(v)) => {
                        if let Some(d) = diff(u, v, p) {
                            return Some(d);
                        }
                    }
                    (u, v) => {
                        return Some((
                            p,
                            u.cloned().unwrap_or(json!("<absent>")),
                            v.cloned().unwrap_or(json!("<absent>")),
                        ));
                    }
                }
            }
            None
        }
        (J::Array(x), J::Array(y)) => {
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                let name = u
                    .get("name")
                    .and_then(J::as_str)
                    .map(|n| format!("[{i}:{n}]"))
                    .unwrap_or_else(|| format!("[{i}]"));
                if let Some(d) = diff(u, v, format!("{path}{name}")) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| {
                let at = x.len().min(y.len());
                (
                    format!("{path}[{at}] (length {} vs {})", x.len(), y.len()),
                    x.get(at).cloned().unwrap_or(J::Null),
                    y.get(at).cloned().unwrap_or(J::Null),
                )
            })
        }
        _ => (a != b).then(|| (path, a.clone(), b.clone())),
    }
}

fn through_ref_cells(
    cfg: &md_model::Configuration,
    view: &mut onec_client::FormView,
    session: &mut onec_client::session::Session,
) {
    let Some(current) = view.current.as_mut() else {
        return;
    };
    for tv in &mut current.tables {
        if tv.row.is_none() {
            continue;
        }
        let Some(tp) = view
            .item_states
            .iter()
            .find(|i| i.tag == "table" && i.name == tv.table)
            .and_then(|t| t.data_path.clone())
        else {
            continue;
        };
        for f in view.item_states.iter().filter(|i| i.tag == "field") {
            let Some((column, attr)) = f
                .data_path
                .as_deref()
                .and_then(|p| p.strip_prefix(tp.as_str()))
                .and_then(|p| p.strip_prefix('.'))
                .and_then(|p| p.split_once('.'))
                .filter(|(c, a)| !c.contains('.') && a.starts_with("0:"))
            else {
                continue;
            };
            let Some(onec_client::Value::Ref(r)) = tv
                .cells
                .iter()
                .find(|c| c.ru.to_uppercase() == column || c.en.to_uppercase() == column)
                .and_then(|c| c.value.clone())
            else {
                continue;
            };
            let id = attr[2..].to_lowercase();
            let Some(name) = cfg
                .objects
                .iter()
                .flat_map(|o| o.attributes())
                .find(|a| a.id.to_string() == id)
                .map(|a| a.name.clone())
            else {
                continue;
            };
            if tv.cells.iter().any(|c| c.ru == name) {
                continue;
            }
            let val = if r.is_empty() {
                Some(onec_client::Value::String(String::new()))
            } else {
                session.trdata(&format!("0:{id}"), &r).ok().flatten()
            };
            if let Some(v) = val {
                tv.cells.push(onec_client::formcall::RowCell {
                    ru: name,
                    en: String::new(),
                    value: Some(v),
                    absent: false,
                    text: None,
                    fraction: None,
                    date_only: false,
                    type_info: None,
                });
            }
        }
    }
}

fn interface_85(cfg: &md_model::Configuration) -> bool {
    cfg.props.iter().any(|p| {
        p.name == "InterfaceCompatibilityMode"
            && matches!(&p.value, md_model::Value::Text(t) if t.starts_with("Version8_5"))
    })
}
