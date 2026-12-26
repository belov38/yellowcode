use std::io::{self, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::Result;
use crate::container::deflate_writer;

const CHUNK: usize = 1 << 20;
const IN_FLIGHT: usize = 4;

enum Job {
    Data(Vec<u8>),
    Finish,
}

type Reply = io::Result<(Vec<u8>, Vec<u8>)>;

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    fn take(&self) -> Vec<u8> {
        match self.0.lock() {
            Ok(mut bytes) => std::mem::take(&mut *bytes),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        }
    }
}

impl Write for Shared {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self.0.lock() {
            Ok(mut bytes) => bytes.extend_from_slice(data),
            Err(poisoned) => poisoned.into_inner().extend_from_slice(data),
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn stopped() -> io::Error {
    io::Error::other("the deflate worker stopped")
}

pub(crate) struct ThreadedDeflate<W: Write> {
    w: Option<W>,
    buf: Vec<u8>,
    spare: Vec<Vec<u8>>,
    jobs: Option<Sender<Job>>,
    replies: Receiver<Reply>,
    in_flight: usize,
    worker: Option<JoinHandle<()>>,
    failed: Option<(io::ErrorKind, String)>,
}

impl<W: Write> ThreadedDeflate<W> {
    pub(crate) fn new(w: W) -> Result<ThreadedDeflate<W>> {
        let out = Shared::default();
        let mut deflate = deflate_writer(out.clone())?;
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, replies) = mpsc::channel::<Reply>();
        let worker = std::thread::Builder::new()
            .name("dt-deflate".into())
            .spawn(move || {
                for job in inbox {
                    let reply = match job {
                        Job::Data(mut input) => deflate
                            .write_all(&input)
                            .and_then(|()| deflate.flush())
                            .map(|()| {
                                input.clear();
                                (input, out.take())
                            }),
                        Job::Finish => {
                            let finished = deflate.finish().map(|_| (Vec::new(), out.take()));
                            let _ = outbox.send(finished);
                            return;
                        }
                    };
                    let failed = reply.is_err();
                    if outbox.send(reply).is_err() || failed {
                        return;
                    }
                }
            })?;
        Ok(ThreadedDeflate {
            w: Some(w),
            buf: Vec::with_capacity(CHUNK),
            spare: Vec::new(),
            jobs: Some(jobs),
            replies,
            in_flight: 0,
            worker: Some(worker),
            failed: None,
        })
    }

    fn check(&self) -> io::Result<()> {
        match &self.failed {
            Some((kind, text)) => Err(io::Error::new(*kind, text.clone())),
            None => Ok(()),
        }
    }

    fn fail(&mut self, error: io::Error) -> io::Error {
        if self.failed.is_none() {
            self.failed = Some((error.kind(), error.to_string()));
        }
        error
    }

    fn receive(&mut self) -> io::Result<()> {
        let reply = self.replies.recv().map_err(|_| stopped());
        self.in_flight = self.in_flight.saturating_sub(1);
        match reply.and_then(|reply| reply) {
            Ok((input, output)) => {
                if input.capacity() != 0 {
                    self.spare.push(input);
                }
                let written = match self.w.as_mut() {
                    Some(w) => w.write_all(&output),
                    None => Err(stopped()),
                };
                written.map_err(|e| self.fail(e))
            }
            Err(e) => Err(self.fail(e)),
        }
    }

    fn send(&mut self, job: Job) -> io::Result<()> {
        let sent = match &self.jobs {
            Some(jobs) => jobs.send(job).is_ok(),
            None => false,
        };
        if !sent {
            return Err(self.fail(stopped()));
        }
        self.in_flight += 1;
        Ok(())
    }

    fn submit(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        while self.in_flight >= IN_FLIGHT {
            self.receive()?;
        }
        let next = self
            .spare
            .pop()
            .unwrap_or_else(|| Vec::with_capacity(CHUNK));
        let input = std::mem::replace(&mut self.buf, next);
        self.send(Job::Data(input))
    }

    pub(crate) fn finish(mut self) -> io::Result<W> {
        self.check()?;
        self.submit()?;
        self.send(Job::Finish)?;
        while self.in_flight > 0 {
            self.receive()?;
        }
        self.jobs = None;
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| stopped())?;
        }
        self.w.take().ok_or_else(stopped)
    }
}

impl<W: Write> Write for ThreadedDeflate<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.check()?;
        let mut rest = data;
        while !rest.is_empty() {
            let room = CHUNK.saturating_sub(self.buf.len()).max(1);
            let (now, later) = rest.split_at(room.min(rest.len()));
            self.buf.extend_from_slice(now);
            rest = later;
            if self.buf.len() >= CHUNK {
                self.submit()?;
            }
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.check()?;
        self.submit()?;
        while self.in_flight > 0 {
            self.receive()?;
        }
        let flushed = match self.w.as_mut() {
            Some(w) => w.flush(),
            None => Err(stopped()),
        };
        flushed.map_err(|e| self.fail(e))
    }
}

impl<W: Write> Drop for ThreadedDeflate<W> {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
