use crate::Application;
use crate::session::{AppKind, SessionState};
use evlog::{Meta, TxStatus};

pub fn app_name(kind: AppKind) -> &'static str {
    match kind {
        AppKind::HttpService => "HTTPServiceConnection",
        AppKind::BackgroundJob => "BackgroundJob",
        AppKind::ThinClient => "1CV8C",
        AppKind::Cli => "",
    }
}

pub fn session_event(
    app: &Application,
    sess: &SessionState,
    time: bsl_prim::BslDate,
    event: &str,
) -> evlog::Event {
    let user = sess.user();
    evlog::Event {
        time,
        level: evlog::Level::Information,
        status: TxStatus::None,
        txn: None,
        user: Some(if user.no_users {
            evlog::UserRef::nobody()
        } else {
            evlog::UserRef {
                uuid: user.uuid,
                name: user.name.clone(),
            }
        }),
        computer: sess.computer().to_owned(),
        app: app_name(sess.app()).to_owned(),
        connection: sess.number(),
        session: sess.number(),
        event: event.to_owned(),
        comment: String::new(),
        metadata: Meta::None,
        data: evlog::data::undefined(),
        data_presentation: String::new(),
        server: app.options().server_name.clone(),
        main_port: 0,
        aux_port: 0,
        separators: Vec::new(),
    }
}
