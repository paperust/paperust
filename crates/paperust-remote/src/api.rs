//! The routes of the remote API (docs/REMOTE.md, section 7), over the [`State`] of either mode.

use std::time::Duration;

use paperust_gfx::Orientation;
use paperust_hal::RefreshMode;
use paperust_net::http::{Body, Method, Request, Response, UploadSink};

use crate::encode::{self, Format};
use crate::remote::{InputError, Pending, State};
use crate::server::{Api, MAX_WAIT};
use crate::{LinkKind, Mode, page};

/// A wait given without `wait=`.
const DEFAULT_WAIT: Duration = Duration::from_secs(10);

/// The routes both modes answer; `None` for a path they do not know.
pub(crate) fn common(state: &mut State, request: &Request) -> Option<Response> {
    Some(match (request.method, request.path.as_str()) {
        (Method::Get, "/api/status") => json(200, &status(state)),
        (Method::Get, "/api/frame") => frame(state, request),
        (Method::Post, "/api/mode") => mode(state, request),
        (Method::Post, "/api/restart") => {
            state.pending = Some(Pending::Restart);
            json(202, "{\"restarting\":true}")
        }
        (_, "/api/status" | "/api/frame" | "/api/mode" | "/api/restart") => method_not_allowed(),
        _ => return None,
    })
}

/// How long `request` may wait, from its `wait=` in milliseconds.
pub(crate) fn wait_of(request: &Request, default: Duration) -> Duration {
    number(request, "wait").map_or(default, Duration::from_millis).min(MAX_WAIT)
}

/// For `GET /api/frame?after=N`: how long it waits for a frame after `N`, `None` once there is
/// one.
pub(crate) fn frame_wait(state: &State, request: &Request) -> Option<Duration> {
    let after = number(request, "after")?;
    (state.mirror.seq() <= after).then(|| wait_of(request, DEFAULT_WAIT))
}

fn number(request: &Request, name: &str) -> Option<u64> {
    std::str::from_utf8(request.arg(name)?).ok()?.trim().parse().ok()
}

pub(crate) fn json(status: u16, body: &str) -> Response {
    Response::new(status, "application/json", body.as_bytes().to_vec())
}

pub(crate) fn method_not_allowed() -> Response {
    Response::text(405, "Method not allowed")
}

/// `text` as a JSON string.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn refresh_name(refresh: RefreshMode) -> &'static str {
    match refresh {
        RefreshMode::Full => "full",
        RefreshMode::Half => "half",
        RefreshMode::Fast => "fast",
    }
}

pub(crate) fn parse_refresh(name: &[u8]) -> Option<RefreshMode> {
    match name {
        b"full" => Some(RefreshMode::Full),
        b"half" => Some(RefreshMode::Half),
        b"fast" => Some(RefreshMode::Fast),
        _ => None,
    }
}

fn orientation_name(orientation: Orientation) -> &'static str {
    match orientation {
        Orientation::Portrait => "portrait",
        Orientation::PortraitInverted => "portrait-inverted",
        Orientation::LandscapeClockwise => "landscape-clockwise",
        Orientation::LandscapeCounterClockwise => "landscape-counterclockwise",
    }
}

/// `GET /api/status`.
pub(crate) fn status(state: &State) -> String {
    let facts = &state.facts;
    let heap = (facts.heap)();
    let battery = match state.power.battery {
        Some(Some(percent)) => percent.to_string(),
        _ => "null".into(),
    };
    let link = match &state.link {
        Some(link) => format!(
            "{{\"kind\":\"{}\",\"ssid\":{},\"ip\":{}}}",
            if link.kind == LinkKind::Station { "station" } else { "hotspot" },
            quoted(&link.ssid),
            quoted(&link.ip)
        ),
        None => "null".into(),
    };
    let frame = match state.mirror.info() {
        Some(info) => {
            let (width, height) = crate::script::screen_size(info.orientation, info.panel);
            format!(
                "{{\"seq\":{},\"width\":{width},\"height\":{height},\"panel\":[{},{}],\"gray\":{},\"gray_dropped\":{},\"refresh\":\"{}\",\"orientation\":\"{}\",\"kept\":{}}}",
                info.seq,
                info.panel.0,
                info.panel.1,
                info.gray,
                info.gray_dropped,
                refresh_name(info.refresh),
                orientation_name(info.orientation),
                state.mirror.frame().is_some_and(|frame| frame.info.seq == info.seq)
            )
        }
        None => "null".into(),
    };
    format!(
        concat!(
            "{{\"api\":\"{}\",\"board\":\"{}\",\"image\":{},\"version\":{},\"mode\":\"{}\",\"modes\":{},\"uptime_s\":{},",
            "\"heap\":{{\"free\":{},\"largest\":{},\"psram_free\":{},\"stack_unused\":{}}},",
            "\"battery\":{{\"percent\":{},\"external\":{}}},\"link\":{},\"frame\":{},",
            "\"idle\":{},\"asleep\":{},\"light\":{{\"brightness\":{},\"warmth\":{}}},",
            "\"touch\":{},\"buttons\":{},\"queued\":{}}}"
        ),
        crate::API,
        facts.board.name(),
        quoted(&facts.image),
        quoted(&facts.version),
        state.mode.name(),
        if facts.remote_mode { "[\"remote\",\"display\"]" } else { "[\"display\"]" },
        state.now_ms() / 1000,
        heap.free,
        heap.largest,
        heap.psram_free,
        heap.stack_unused,
        battery,
        state.power.external,
        link,
        frame,
        state.idle(),
        state.asleep(),
        state.light.brightness,
        state.light.warmth,
        facts.board.has_touch(),
        if facts.board.has_touch() {
            "[\"up\",\"down\",\"power\"]"
        } else {
            "[\"up\",\"down\",\"power\",\"back\",\"confirm\",\"left\",\"right\"]"
        },
        state.queued()
    )
}

/// `GET /api/frame`: the last frame in `format` (PNG by default).
fn frame(state: &mut State, request: &Request) -> Response {
    let format = match request.arg("format") {
        None => Format::Png,
        Some(name) => match Format::parse(name) {
            Some(format) => format,
            None => return Response::text(400, "format is raw, rle, png or pgm"),
        },
    };
    let now = state.now_ms();
    state.mirror.watch(now);
    let Some(info) = state.mirror.info() else {
        return Response::text(404, "No frame yet");
    };
    let etag = format!("\"{}\"", info.seq);
    let Some(frame) = state.mirror.frame().filter(|frame| frame.info.seq == info.seq) else {
        return Response::text(410, "The frame was not kept: nobody watched; ask again after the next frame");
    };
    if !encode::sendable(&frame, format) {
        return Response::text(415, "This device sends its frames as raw or rle");
    }
    let mut headers = vec![
        ("ETag", etag.clone()),
        ("X-Paperust-Seq", info.seq.to_string()),
        ("X-Paperust-Width", info.panel.0.to_string()),
        ("X-Paperust-Height", info.panel.1.to_string()),
        ("X-Paperust-Gray", u8::from(info.gray).to_string()),
        ("X-Paperust-Refresh", refresh_name(info.refresh).into()),
        ("X-Paperust-Orientation", orientation_name(info.orientation).into()),
    ];
    if request.if_none_match.as_deref().is_some_and(|value| paperust_web::matches_etag(value, etag.as_bytes())) {
        return Response { status: 304, content_type: format.content_type(), headers, body: Body::Length(0) };
    }
    headers.push(("Access-Control-Expose-Headers", "X-Paperust-Seq".into()));
    Response {
        status: 200,
        content_type: format.content_type(),
        headers,
        body: match encode::body(frame, format) {
            Some(body) => Body::Stream(body),
            // Checked above.
            None => Body::Bytes(Vec::new()),
        },
    }
}

/// `POST /api/mode`: the mode from the next start on, then a restart.
fn mode(state: &mut State, request: &Request) -> Response {
    let Some(mode) = request.arg("mode").and_then(Mode::parse) else {
        return Response::text(400, "mode is remote or display");
    };
    if mode == state.mode {
        return json(200, &format!("{{\"mode\":\"{}\"}}", mode.name()));
    }
    if mode == Mode::Remote && !state.facts.remote_mode {
        return Response::text(409, "This image has display mode only");
    }
    let Some(config) = &mut state.config else {
        return Response::text(503, "No configuration on the card");
    };
    if let Err(error) = config.set_mode(mode) {
        return Response::text(500, format!("Cannot write the configuration: {error}"));
    }
    state.pending = Some(Pending::Restart);
    json(202, &format!("{{\"mode\":\"{}\",\"restarting\":true}}", mode.name()))
}

/// The routes of remote mode.
pub(crate) struct RemoteApi<'a> {
    pub state: &'a mut State,
}

impl UploadSink for RemoteApi<'_> {
    fn start(&mut self, _: &Request, _: &[u8]) {}
    fn write(&mut self, _: &[u8]) {}
    fn end(&mut self) {}
    fn abort(&mut self) {}
}

impl Api for RemoteApi<'_> {
    fn wait(&mut self, request: &Request) -> Option<Duration> {
        match (request.method, request.path.as_str()) {
            (Method::Get, "/api/frame") => frame_wait(self.state, request),
            (Method::Get, "/api/idle") => (!self.state.idle()).then(|| wait_of(request, Duration::ZERO)),
            _ => None,
        }
    }

    fn handle(&mut self, request: &Request) -> Response {
        if let Some(response) = common(self.state, request) {
            return response;
        }
        let state = &mut *self.state;
        match (request.method, request.path.as_str()) {
            (Method::Post, "/api/input") => {
                let script = String::from_utf8_lossy(request.arg("events").unwrap_or_default()).into_owned();
                match state.inject(&script) {
                    Ok(queued) => json(202, &format!("{{\"queued\":{queued},\"seq\":{}}}", state.mirror.seq())),
                    Err(InputError::Bad(why)) => Response::text(400, why),
                    Err(InputError::NoTouch) => Response::text(409, "This board has no touch screen"),
                    Err(InputError::Asleep) => Response::text(409, "Asleep: POST /api/wake first"),
                    Err(InputError::Full) => Response::text(429, "Too much input waits"),
                }
            }
            (Method::Get, "/api/idle") => {
                if state.idle() {
                    json(200, &format!("{{\"idle\":true,\"seq\":{}}}", state.mirror.seq()))
                } else {
                    Response::text(204, "")
                }
            }
            (Method::Post, "/api/wake") => {
                if state.asleep() {
                    state.pending = Some(Pending::Restart);
                    json(202, "{\"restarting\":true}")
                } else {
                    Response::text(409, "Not asleep")
                }
            }
            (Method::Post, "/api/display") | (Method::Get, "/api/events") => {
                Response::text(409, "Display mode only: POST /api/mode with mode=display")
            }
            (_, "/api/input" | "/api/idle" | "/api/wake" | "/api/display" | "/api/events") => method_not_allowed(),
            _ => Response::text(404, "Not found"),
        }
    }

    fn page(&self, request: &Request) -> Response {
        page::response(request)
    }
}
