use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::codec::{
    MESSAGE_LIMIT, OUTSTANDING, ProtocolError, Reply, Request, decode_reply, encode_request,
};

pub type EventHandler = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// Newline-framed RPC client over the engine's private stream.
///
/// At most one outstanding request per caller slot is enforced like the Go
/// side; replies are matched by id and id-less event records go to the event
/// handler.
pub struct RpcClient {
    writer: Mutex<Box<dyn Write + Send>>,
    pending: Arc<Mutex<HashMap<String, SyncSender<Reply>>>>,
    next: AtomicU64,
    closed: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
    timeout: Duration,
    reader: Mutex<Option<JoinHandle<()>>>,
}

impl RpcClient {
    pub fn new(
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
        on_event: Option<EventHandler>,
    ) -> Arc<Self> {
        let pending: Arc<Mutex<HashMap<String, SyncSender<Reply>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let last_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let reader_pending = pending.clone();
        let reader_closed = closed.clone();
        let reader_error = last_error.clone();
        let handle = std::thread::Builder::new()
            .name("routex-engine-rpc-reader".to_string())
            .spawn(move || {
                let mut input = BufReader::new(reader);
                loop {
                    match read_frame(&mut input) {
                        Ok(Some(frame)) => {
                            if frame.iter().all(|byte| byte.is_ascii_whitespace()) {
                                continue;
                            }
                            match decode_reply(&frame) {
                                Ok(reply) => {
                                    if reply.id.is_empty() {
                                        if let Some(handler) = &on_event {
                                            handler(&frame);
                                        }
                                        continue;
                                    }
                                    let sender = reader_pending
                                        .lock()
                                        .ok()
                                        .and_then(|mut map| map.remove(&reply.id));
                                    if let Some(sender) = sender {
                                        let _ = sender.send(reply);
                                    }
                                }
                                Err(err) => {
                                    if let Ok(mut slot) = reader_error.lock() {
                                        *slot = Some(format!("IPC: {err}"));
                                    }
                                    break;
                                }
                            }
                        }
                        Ok(None) => {
                            if let Ok(mut slot) = reader_error.lock()
                                && slot.is_none()
                            {
                                *slot = Some("IPC: engine connection closed".to_string());
                            }
                            break;
                        }
                        Err(err) => {
                            if let Ok(mut slot) = reader_error.lock() {
                                *slot = Some(format!("IPC: {err}"));
                            }
                            break;
                        }
                    }
                }
                reader_closed.store(true, Ordering::SeqCst);
                if let Ok(mut map) = reader_pending.lock() {
                    map.clear();
                }
            })
            .expect("start engine RPC reader");
        Arc::new(Self {
            writer: Mutex::new(writer),
            pending,
            next: AtomicU64::new(0),
            closed,
            last_error,
            timeout: Duration::from_secs(25),
            reader: Mutex::new(Some(handle)),
        })
    }

    pub fn from_tcp(
        stream: TcpStream,
        on_event: Option<EventHandler>,
    ) -> Result<Arc<Self>, ProtocolError> {
        let reader = stream.try_clone()?;
        Ok(Self::new(Box::new(reader), Box::new(stream), on_event))
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    pub fn call(&self, request: &mut Request) -> Result<Reply, ProtocolError> {
        self.call_with_timeout(request, self.timeout)
    }

    pub fn call_with_timeout(
        &self,
        request: &mut Request,
        timeout: Duration,
    ) -> Result<Reply, ProtocolError> {
        let id = (self.next.fetch_add(1, Ordering::SeqCst) + 1).to_string();
        request.id = id.clone();
        let frame = encode_request(request)?;
        if self.closed.load(Ordering::SeqCst) {
            return Err(ProtocolError::new(self.closed_message()));
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        {
            let mut map = self
                .pending
                .lock()
                .map_err(|_| ProtocolError::new("IPC: pending lock"))?;
            if map.len() >= OUTSTANDING {
                return Err(ProtocolError::new("IPC: too many outstanding requests"));
            }
            map.insert(id.clone(), sender);
        }
        let write_result = {
            let mut writer = self
                .writer
                .lock()
                .map_err(|_| ProtocolError::new("IPC: writer lock"))?;
            writer.write_all(&frame).and_then(|_| writer.flush())
        };
        if let Err(err) = write_result {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            self.closed.store(true, Ordering::SeqCst);
            if let Ok(mut slot) = self.last_error.lock() {
                *slot = Some(format!("IPC: {err}"));
            }
            return Err(ProtocolError::new(format!("IPC: {err}")));
        }
        match receiver.recv_timeout(timeout) {
            Ok(reply) => {
                if !reply.error.is_empty() {
                    Err(ProtocolError::new(format!("IPC: {}", reply.error)))
                } else {
                    Ok(reply)
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                Err(ProtocolError::new("IPC: request timed out"))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                Err(ProtocolError::new(self.closed_message()))
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn closed_message(&self) -> String {
        self.last_error
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .unwrap_or_else(|| "IPC: engine connection closed".to_string())
    }
}

impl Drop for RpcClient {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(mut handle) = self.reader.lock()
            && let Some(handle) = handle.take()
        {
            drop(handle);
        }
    }
}

fn read_frame(reader: &mut impl BufRead) -> Result<Option<Vec<u8>>, ProtocolError> {
    let mut out = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if out.is_empty() {
                return Ok(None);
            }
            return Ok(Some(out));
        }
        let newline = available.iter().position(|&byte| byte == b'\n');
        let take = newline.map(|index| index + 1).unwrap_or(available.len());
        if out.len() + take > MESSAGE_LIMIT {
            return Err(ProtocolError::new("message exceeds 1 MiB"));
        }
        out.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return Ok(Some(out));
        }
    }
}
