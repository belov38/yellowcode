use crate::process::{NativeContext, ProcessError, RuntimeProcess, SessionHandle};
use form_host::proto::host::{FormSession, Ready, Tokens};
use form_host::proto::misc;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

const STACK: usize = 256 << 20;

type Job = Box<dyn FnOnce(&mut FormSession) + Send>;

pub(super) struct FormsWorker {
    jobs: Sender<Job>,
}

pub(super) struct FormRequest {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
    pub functions_menu: Option<String>,
}

pub(super) struct FormAnswer {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    pub messages: bool,
    pub written: Vec<String>,
}

impl FormsWorker {
    pub(super) fn start(
        tokens: Tokens,
        first: u64,
        pictures: std::sync::Arc<std::collections::BTreeMap<String, String>>,
        user: String,
        ext_md: Arc<std::sync::RwLock<form_host::proto::extmd::ExtMdRegistry>>,
    ) -> Result<FormsWorker, ProcessError> {
        let (jobs, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("thin-forms".to_owned())
            .stack_size(STACK)
            .spawn(move || {
                let mut forms = FormSession::numbered_from(tokens, first);
                forms.set_common_pictures(pictures);
                forms.set_settings_user(&user);
                forms.set_ext_md(ext_md);
                while let Ok(job) = rx.recv() {
                    job(&mut forms);
                }
            })
            .map_err(|_| ProcessError::Internal)?;
        Ok(FormsWorker { jobs })
    }

    pub(super) fn set_fover(&self, fover: String) {
        let _ = self.jobs.send(Box::new(move |forms: &mut FormSession| {
            forms.set_fover(fover)
        }));
    }

    pub(super) fn sender(&self) -> Sender<Job> {
        self.jobs.clone()
    }
}

pub(super) fn run(
    jobs: &Sender<Job>,
    process: Arc<RuntimeProcess>,
    context: NativeContext,
    handle: SessionHandle,
    req: FormRequest,
) -> Result<FormAnswer, ProcessError> {
    let (reply, answer) = channel();
    let job: Job = Box::new(move |forms: &mut FormSession| {
        let r = catch_unwind(AssertUnwindSafe(|| {
            process.client_call(&context, handle, |app, ex| {
                let r = if let Some(found) = &req.functions_menu {
                    forms.search(app, &mut Ready(ex), &req.body, found)
                } else if req.path.starts_with("/e1cib/misc?") && req.path.contains("cmd=gsFetch") {
                    forms.fetch(&req.body)
                } else if misc::serves(&req.method, &req.path) {
                    let mut r =
                        misc::answer(app, &mut Ready(ex), &req.method, &req.path, &req.body);
                    forms.attach_messages(app, &mut Ready(ex), &mut r);
                    r
                } else {
                    forms.answer(app, &mut Ready(ex), &req.method, &req.path, &req.body)
                };
                let mut written = appobj::take_work_history(ex);
                if !written.is_empty() && !super::configuration_right(ex, "SaveUserData")? {
                    written.clear();
                }
                Ok(FormAnswer {
                    written,
                    status: r.status,
                    content_type: r
                        .headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                        .map(|(_, v)| v.clone()),
                    messages: r
                        .headers
                        .iter()
                        .any(|(k, v)| k.eq_ignore_ascii_case("vrs-messages") && v == "1"),
                    body: r.body,
                })
            })
        }));
        let _ = reply.send(r.unwrap_or(Err(ProcessError::Internal)));
    });
    jobs.send(job).map_err(|_| ProcessError::Internal)?;
    answer.recv().map_err(|_| ProcessError::Internal)?
}
