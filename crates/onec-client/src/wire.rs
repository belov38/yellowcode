use crate::session::SessionError;
use crate::transport::{HttpTransport, Response};

pub trait Wire: Send {
    fn exchange(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError>;

    fn exchange_once(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        self.exchange(method, path, headers, body)
    }

    fn exchange_call(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        self.exchange_once(method, path, headers, body)
    }

    fn set_answer_timeout(&mut self, _timeout: Option<std::time::Duration>) {}

    fn set_version(&mut self, _build: &str) {}

    fn connect_build(&mut self) -> Result<Option<String>, SessionError> {
        Ok(None)
    }

    fn keyless(&self) -> bool {
        false
    }

    fn base_location(&self) -> Option<&str> {
        None
    }

    fn second(&self) -> Option<Box<dyn Wire>> {
        None
    }
}

impl Wire for HttpTransport {
    fn exchange(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        Ok(HttpTransport::exchange(self, method, path, headers, body)?)
    }

    fn exchange_once(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        Ok(HttpTransport::exchange_once(
            self, method, path, headers, body,
        )?)
    }

    fn set_answer_timeout(&mut self, timeout: Option<std::time::Duration>) {
        HttpTransport::set_answer_timeout(self, timeout)
    }

    fn base_location(&self) -> Option<&str> {
        Some(HttpTransport::base_location(self))
    }

    fn second(&self) -> Option<Box<dyn Wire>> {
        Some(Box::new(self.another()))
    }
}

impl<W: Wire + ?Sized> Wire for Box<W> {
    fn exchange(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        (**self).exchange(method, path, headers, body)
    }

    fn exchange_once(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        (**self).exchange_once(method, path, headers, body)
    }

    fn exchange_call(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        (**self).exchange_call(method, path, headers, body)
    }

    fn second(&self) -> Option<Box<dyn Wire>> {
        (**self).second()
    }

    fn set_version(&mut self, build: &str) {
        (**self).set_version(build)
    }

    fn set_answer_timeout(&mut self, timeout: Option<std::time::Duration>) {
        (**self).set_answer_timeout(timeout)
    }

    fn connect_build(&mut self) -> Result<Option<String>, SessionError> {
        (**self).connect_build()
    }

    fn keyless(&self) -> bool {
        (**self).keyless()
    }

    fn base_location(&self) -> Option<&str> {
        (**self).base_location()
    }
}
