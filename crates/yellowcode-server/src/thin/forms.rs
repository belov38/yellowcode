use crate::process::{NativeContext, ProcessError, RuntimeProcess, SessionHandle};
use form_host::proto::host::{FormSession, Ready, Tokens};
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
}

pub(super) struct FormAnswer {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl FormsWorker {
    pub(super) fn start(tokens: Tokens, first: u64) -> Result<FormsWorker, ProcessError> {
        let (jobs, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("thin-forms".to_owned())
            .stack_size(STACK)
            .spawn(move || {
                let mut forms = FormSession::numbered_from(tokens, first);
                while let Ok(job) = rx.recv() {
                    job(&mut forms);
                }
            })
            .map_err(|_| ProcessError::Internal)?;
        Ok(FormsWorker { jobs })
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
                let r = forms.answer(app, &mut Ready(ex), &req.method, &req.path, &req.body);
                Ok(FormAnswer {
                    status: r.status,
                    content_type: r
                        .headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                        .map(|(_, v)| v.clone()),
                    body: r.body,
                })
            })
        }));
        let _ = reply.send(r.unwrap_or(Err(ProcessError::Internal)));
    });
    jobs.send(job).map_err(|_| ProcessError::Internal)?;
    answer.recv().map_err(|_| ProcessError::Internal)?
}
