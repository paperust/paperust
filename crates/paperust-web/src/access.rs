//! The access code gate of a server of the reader: the code shown on the reader's screen, carried
//! by a request in a cookie the page sets or in the `X-Paperust-Code` header, and a bound on the
//! wrong codes. The web file manager ([`crate::Server::require_code`]) and the remote API of the
//! remote image use it, each with a cookie of its own: cookies do not tell ports apart, and both
//! servers may answer on the same address.

use paperust_net::http::{Body, Request, Response};

/// Wrong access codes a gate takes before it refuses every request: with a random code of a
/// few symbols, a guess within them is hopeless.
pub const MAX_WRONG_CODES: u8 = 10;

/// Whether a request carries the access code, a wrong one, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credential {
    Right,
    Wrong,
    Missing,
}

/// An access code and the wrong codes heard so far. Its `Debug` leaves the code out, so that a
/// log does not show it.
#[derive(Clone)]
pub struct Gate {
    code: String,
    wrong: u8,
    cookie: &'static str,
    locked: &'static str,
}

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gate")
            .field("code", &"<redacted>")
            .field("wrong", &self.wrong)
            .field("cookie", &self.cookie)
            .finish()
    }
}

impl Gate {
    /// A gate for `code` (upper case, as the reader shows it), kept by the page in the cookie
    /// `cookie`; `locked` is the answer once [`MAX_WRONG_CODES`] wrong codes were heard, which
    /// tells how to open the gate again.
    pub fn new(code: &str, cookie: &'static str, locked: &'static str) -> Self {
        Self { code: code.to_string(), wrong: 0, cookie, locked }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// Forgets the wrong codes heard: someone at the device opened the gate again.
    pub fn reset(&mut self) {
        self.wrong = 0;
    }

    /// Whether every request is refused for the wrong codes heard.
    pub fn locked(&self) -> bool {
        self.wrong >= MAX_WRONG_CODES
    }

    /// What `request` carries: the `X-Paperust-Code` header first, then the cookie. Once the
    /// gate is locked, every code is wrong.
    pub fn credential(&self, request: &Request) -> Credential {
        if self.locked() {
            return Credential::Wrong;
        }
        let from_page = request.cookie.as_deref().and_then(|cookie| cookie_value(cookie, self.cookie));
        let presented = request.access_code.as_deref().or(from_page).map(<[u8]>::trim_ascii);
        match presented {
            None => Credential::Missing,
            // Codes are shown in upper case; typed ones may not be.
            Some(code) if same_secret(&code.to_ascii_uppercase(), self.code.as_bytes()) => Credential::Right,
            Some(_) => Credential::Wrong,
        }
    }

    /// Counts a wrong code; the answer for a request without the right one. It also drops the
    /// page's cookie, so that a code of an earlier visit left in the browser counts once, not
    /// on every request.
    pub fn refuse(&mut self, credential: Credential) -> Response {
        if credential == Credential::Wrong && self.wrong < MAX_WRONG_CODES {
            self.wrong += 1;
        }
        let mut response = if self.locked() {
            Response::text(403, self.locked)
        } else if credential == Credential::Wrong {
            Response::text(401, "Wrong access code")
        } else {
            Response::text(401, "Access code required")
        };
        response.headers.push(("Set-Cookie", format!("{}=; Path=/; Max-Age=0", self.cookie)));
        response
    }

    /// `POST /` with the form field `code`: checks the code typed on the page, keeps it in a
    /// cookie and goes back to the page; a wrong one goes back to the page without it, which
    /// then asks again or, once the gate refuses everything, says so.
    pub fn sign_in(&mut self, code: &[u8]) -> Response {
        let mut request = Request::new(paperust_net::http::Method::Get, "/");
        request.access_code = Some(code.to_vec());
        let credential = self.credential(&request);
        let mut headers = vec![("Location", "/".to_string())];
        if credential == Credential::Right {
            headers.push(("Set-Cookie", format!("{}={}; Path=/; HttpOnly; SameSite=Strict", self.cookie, self.code)));
        } else {
            let refused = self.refuse(credential);
            if refused.status != 403 {
                headers[0].1 = "/?wrong".to_string();
            }
            headers.extend(refused.headers);
        }
        Response { status: 303, content_type: "text/plain", headers, body: Body::Bytes(Vec::new()) }
    }
}

/// Compares in a time that does not depend on where the first difference is.
pub fn same_secret(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// The value of the cookie `name` in a `Cookie` header.
pub fn cookie_value<'a>(header: &'a [u8], name: &str) -> Option<&'a [u8]> {
    header.split(|byte| *byte == b';').find_map(|pair| {
        let pair = pair.trim_ascii();
        let (key, value) = pair.split_at(pair.iter().position(|byte| *byte == b'=')?);
        (key == name.as_bytes()).then(|| &value[1..])
    })
}

#[cfg(test)]
mod tests {
    use paperust_net::http::Method;

    use super::*;

    fn with_cookie(cookie: &str) -> Request {
        let mut request = Request::new(Method::Get, "/api/status");
        request.cookie = Some(cookie.as_bytes().to_vec());
        request
    }

    #[test]
    fn each_gate_reads_its_own_cookie() {
        let gate = Gate::new("ABCD", "remote_code", "locked");
        assert_eq!(gate.credential(&with_cookie("paperust_code=ABCD")), Credential::Missing);
        assert_eq!(gate.credential(&with_cookie("paperust_code=X; remote_code=abcd")), Credential::Right);
    }

    #[test]
    fn wrong_codes_lock_the_gate_until_it_is_reset() {
        let mut gate = Gate::new("ABCD", "remote_code", "Locked: press Power");
        for guess in 1..=MAX_WRONG_CODES {
            let wrong = gate.credential(&with_cookie("remote_code=NOPE"));
            let expected = if guess == MAX_WRONG_CODES { 403 } else { 401 };
            assert_eq!(gate.refuse(wrong).status, expected);
        }
        assert!(gate.locked());
        assert_eq!(gate.credential(&with_cookie("remote_code=ABCD")), Credential::Wrong);
        assert_eq!(gate.refuse(Credential::Wrong).body_bytes(), b"Locked: press Power");
        gate.reset();
        assert_eq!(gate.credential(&with_cookie("remote_code=ABCD")), Credential::Right);
    }

    #[test]
    fn the_code_stays_out_of_debug() {
        let gate = Gate::new("SECRET42", "remote_code", "locked");
        assert!(!format!("{gate:?}").contains("SECRET42"));
    }
}
