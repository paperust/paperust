//! The HTTP server of the remote API, on the loop's thread: polled from the loop, it accepts
//! the waiting clients, checks the address and the access code as soon as the headers are in
//! (before any body is read), reads the rest within a short budget and a cap on its size, and
//! answers at once or parks a request that waits for something (the next frame, an idle moment)
//! until it is ready or its time is up. Answers go out within a budget too, so neither a client
//! that sends slowly nor one that reads slowly holds the loop for long.

use std::io;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use paperust_net::http::{Handler, Method, Request, Response, UploadSink, read_request, write_response};
use paperust_net::http_core::{Conn, Socket};
use paperust_web::access::{Credential, Gate};

/// The port of the remote API: the web file manager of the reader keeps port 80.
pub const REMOTE_PORT: u16 = 8080;
/// The cookie the page keeps the code in, apart from the file manager's.
pub const COOKIE: &str = "paperust_remote_code";
/// The longest wait a request may ask for.
pub const MAX_WAIT: Duration = Duration::from_secs(30);
/// A client gets this long to send its request (plus a second for each [`BYTES_PER_SECOND`]
/// sent); the loop waits meanwhile.
const READ_BUDGET: Duration = Duration::from_secs(2);
/// And this long to take its answer, on the same terms.
const WRITE_BUDGET: Duration = Duration::from_secs(2);
const BYTES_PER_SECOND: u64 = 64 * 1024;
/// The bytes of a request, headers and body, unless the routes take more ([`Server::set_read_cap`]):
/// the form of `/api/input` is at most 16 KiB.
pub const READ_CAP: u64 = 64 * 1024;
/// Clients accepted in one poll, so that a crowd cannot hold the loop.
const ACCEPTS_PER_POLL: usize = 4;
const LOCKED: &str = "Too many wrong access codes: press Power on the device or restart it";

/// The routes of a mode.
pub trait Api: UploadSink {
    /// Whether an upload of `request` (checked for its address and code) is taken.
    fn takes_upload(&self, request: &Request) -> bool {
        let _ = request;
        false
    }

    /// A request that passed the checks begins: what an earlier one left half done (an upload
    /// that broke off) is dropped.
    fn begin(&mut self, request: &Request) {
        let _ = request;
    }

    /// For a request that waits for something not there yet: how long it may wait. `None`
    /// answers it now (also once what it waited for came).
    fn wait(&mut self, request: &Request) -> Option<Duration>;

    /// The answer to a request that passed the checks.
    fn handle(&mut self, request: &Request) -> Response;

    /// The page, for `GET /`.
    fn page(&self, request: &Request) -> Response {
        let _ = request;
        Response::text(404, "Not found")
    }
}

/// A request waiting for its answer.
struct Parked {
    stream: TcpStream,
    request: Request,
    deadline: Instant,
}

/// The server of the remote API.
pub struct Server {
    listener: TcpListener,
    gate: Gate,
    hosts: Vec<String>,
    parked: Vec<Parked>,
    max_parked: usize,
    read_cap: u64,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").field("hosts", &self.hosts).field("parked", &self.parked.len()).finish()
    }
}

impl Server {
    /// A server on `listener` for requests with the access `code`, addressed to one of `hosts`
    /// (`Host` headers such as `10.0.0.7:8080`; pages from other origins are refused too), with
    /// at most `max_parked` requests waiting.
    pub fn new(listener: TcpListener, code: &str, hosts: Vec<String>, max_parked: usize) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            gate: Gate::new(code, COOKIE, LOCKED),
            hosts,
            parked: Vec::new(),
            max_parked,
            read_cap: READ_CAP,
        })
    }

    /// The bytes a request may have, headers and body ([`READ_CAP`] at first): display mode
    /// takes the three planes of a frame.
    pub fn set_read_cap(&mut self, bytes: u64) {
        self.read_cap = bytes;
    }

    /// The names requests may address the device by (`Host`, and `Origin` with `http://`).
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }

    /// New names, such as a new address from DHCP.
    pub fn set_hosts(&mut self, hosts: Vec<String>) {
        self.hosts = hosts;
    }

    pub fn port(&self) -> io::Result<u16> {
        Ok(self.listener.local_addr()?.port())
    }

    /// A new access code: the old one is refused from now on.
    pub fn set_code(&mut self, code: &str) {
        self.gate = Gate::new(code, COOKIE, LOCKED);
    }

    pub fn code(&self) -> &str {
        self.gate.code()
    }

    /// Someone at the device opened the gate again after wrong codes.
    pub fn reset_gate(&mut self) {
        self.gate.reset();
    }

    /// Requests waiting now.
    pub fn parked(&self) -> usize {
        self.parked.len()
    }

    /// Drops every waiting request: the link went down, or the device restarts.
    pub fn drop_parked(&mut self) {
        self.parked.clear();
    }

    /// Answers the waiting requests that are ready or out of time, then serves the clients
    /// waiting to connect.
    pub fn poll(&mut self, api: &mut dyn Api) {
        let now = Instant::now();
        let mut index = 0;
        while index < self.parked.len() {
            let parked = &self.parked[index];
            let answer = match api.wait(&parked.request) {
                None => Some(api.handle(&parked.request)),
                Some(_) if now >= parked.deadline => Some(Response::text(204, "")),
                Some(_) => None,
            };
            match answer {
                Some(response) => {
                    let parked = self.parked.swap_remove(index);
                    respond(parked.stream, response);
                }
                None => index += 1,
            }
        }
        for _ in 0..ACCEPTS_PER_POLL {
            let Ok((stream, _)) = self.listener.accept() else { break };
            self.serve(stream, api);
        }
    }

    fn serve(&mut self, stream: TcpStream, api: &mut dyn Api) {
        if stream.set_nonblocking(false).and_then(|()| stream.set_nodelay(true)).is_err() {
            return;
        }
        // Over a `Socket` (without a stop flag) rather than the bare stream, so that the image
        // holds one copy of the HTTP code, the one the web server and the services use.
        let mut client =
            Conn::new(Socket::new(stream)).with_budget(READ_BUDGET, BYTES_PER_SECOND).with_read_cap(self.read_cap);
        let mut guard = Guard { gate: &mut self.gate, hosts: &self.hosts, api };
        let Some(request) = read_request(&mut client, &mut guard) else { return };
        let stream = client.into_inner().into_inner();
        let response = match self.check(&request, api) {
            Err(refused) => refused,
            Ok(()) => match api.wait(&request) {
                None => api.handle(&request),
                Some(_) if self.parked.len() >= self.max_parked => Response::text(503, "Too many waiting requests"),
                Some(wait) => {
                    let deadline = Instant::now() + wait.min(MAX_WAIT);
                    self.parked.push(Parked { stream, request, deadline });
                    return;
                }
            },
        };
        respond(stream, response);
    }

    /// The address, the page and the code: `Ok` for a request the routes answer. A request
    /// refused for its address or code was answered before its body ([`Guard`]); this is the
    /// page, the sign-in, and the same checks again for safety.
    fn check(&mut self, request: &Request, api: &mut dyn Api) -> Result<(), Response> {
        if !host_allowed(&self.hosts, request) {
            return Err(Response::text(403, "Forbidden"));
        }
        // The page asks for the code itself, and signs in with a form posted to `/`: a POST,
        // so that a page of another origin (which a browser names in `Origin`) cannot make the
        // device count wrong codes until it locks, and so that the code stays out of the
        // browser's history. Everything else needs the code.
        if request.path == "/" {
            return Err(match (request.method, request.arg("code")) {
                (Method::Get, _) => api.page(request),
                (Method::Post, Some(code)) => self.gate.sign_in(code),
                (Method::Post, None) => Response::text(400, "Send the form field code"),
                _ => Response::text(405, "Method not allowed"),
            });
        }
        match self.gate.credential(request) {
            Credential::Right => Ok(()),
            refused => Err(self.gate.refuse(refused)),
        }
    }
}

/// Sends `response` within [`WRITE_BUDGET`] and closes.
fn respond(stream: TcpStream, response: Response) {
    let mut client = Conn::new(Socket::new(stream)).with_budget(WRITE_BUDGET, BYTES_PER_SECOND);
    let _ = write_response(&mut client, no_store(response));
    let _ = client.into_inner().into_inner().shutdown(std::net::Shutdown::Both);
}

fn no_store(mut response: Response) -> Response {
    response.headers.push(("Cache-Control", "no-store".into()));
    response
}

/// Whether the `Host` and the `Origin` of `request`, when present, name the device.
fn host_allowed(hosts: &[String], request: &Request) -> bool {
    let host_ok = request
        .host
        .as_deref()
        .is_none_or(|host| hosts.iter().any(|allowed| allowed.as_bytes().eq_ignore_ascii_case(host)));
    let origin_ok = request.origin.as_deref().is_none_or(|origin| {
        hosts.iter().any(|allowed| origin.eq_ignore_ascii_case(format!("http://{allowed}").as_bytes()))
    });
    host_ok && origin_ok
}

/// The routes behind the checks, while a request is read: uploads go to them only from a
/// client with the right address and code.
struct Guard<'a> {
    gate: &'a mut Gate,
    hosts: &'a [String],
    api: &'a mut dyn Api,
}

impl UploadSink for Guard<'_> {
    fn start(&mut self, request: &Request, file_name: &[u8]) {
        self.api.start(request, file_name);
    }

    fn write(&mut self, data: &[u8]) {
        self.api.write(data);
    }

    fn end(&mut self) {
        self.api.end();
    }

    fn abort(&mut self) {
        self.api.abort();
    }
}

impl Handler for Guard<'_> {
    /// The address and the code, once the headers are in: a refused client sends no body.
    fn accepts(&mut self, request: &Request) -> Option<Response> {
        if !host_allowed(self.hosts, request) {
            return Some(no_store(Response::text(403, "Forbidden")));
        }
        // The page and the sign-in (a form of one short field, within the read cap).
        if request.path == "/" {
            return None;
        }
        match self.gate.credential(request) {
            Credential::Right => {
                self.api.begin(request);
                None
            }
            refused => Some(no_store(self.gate.refuse(refused))),
        }
    }

    fn takes_upload(&self, request: &Request) -> bool {
        host_allowed(self.hosts, request)
            && self.gate.credential(request) == Credential::Right
            && self.api.takes_upload(request)
    }

    /// Never called: the server answers after the checks.
    fn handle(&mut self, _: &Request) -> Response {
        Response::text(500, "Internal Server Error")
    }
}
