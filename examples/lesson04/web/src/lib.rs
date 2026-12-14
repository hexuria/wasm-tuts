wit_bindgen::generate!({ world: "web-imports", path: "../wit" });

use std::io::Write;
use wasip2::exports::http::incoming_handler::Guest;
use wasip2::http::types::{
    Fields, IncomingRequest, Method, OutgoingBody, OutgoingResponse, ResponseOutparam,
};

struct Web;

impl Guest for Web {
    fn handle(request: IncomingRequest, out: ResponseOutparam) {
        let path = request.path_with_query().unwrap_or_else(|| "/".into());
        let (route, query) = path.split_once('?').unwrap_or((&path, ""));

        let (status, ctype, body): (u16, &str, String) = match (request.method(), route) {
            (Method::Get, "/") => (
                200,
                "text/plain",
                "Routes: GET /hello/{name}, POST /echo, GET /visits/{page}, GET /visits, GET /headers\n".into(),
            ),
            (Method::Get, r) if r.starts_with("/hello/") => {
                let name = &r["/hello/".len()..];
                let shout = query.split('&').any(|kv| kv == "shout=1");
                let msg = format!("Hello, {name}!\n");
                (200, "text/plain", if shout { msg.to_uppercase() } else { msg })
            }
            (Method::Post, "/echo") => {
                const MAX_ECHO_BYTES: usize = 1024 * 1024;
                let incoming = request.consume().expect("body taken once");
                let mut stream = incoming.stream().expect("stream taken once");
                let mut bytes = Vec::new();
                let mut chunk = [0_u8; 8192];
                let mut too_large = false;
                loop {
                    let n = std::io::Read::read(&mut stream, &mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    if bytes.len() + n > MAX_ECHO_BYTES {
                        too_large = true;
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..n]);
                }
                drop(stream);
                drop(incoming);
                if too_large {
                    (
                        413,
                        "text/plain",
                        format!("echo body is limited to {MAX_ECHO_BYTES} bytes\n"),
                    )
                } else {
                    let text = String::from_utf8_lossy(&bytes);
                    (
                        200,
                        "text/plain",
                        format!("{} bytes, reversed: {}\n", bytes.len(), text.chars().rev().collect::<String>()),
                    )
                }
            }
            (Method::Get, "/visits") => {
                let lines: String = demo::visits::counter::top(5)
                    .iter()
                    .map(|(p, n)| format!("{n:>4}  {p}\n"))
                    .collect();
                (200, "text/plain", if lines.is_empty() { "no visits yet\n".into() } else { lines })
            }
            (Method::Get, r) if r.starts_with("/visits/") => {
                let page = &r["/visits".len()..];
                let n = demo::visits::counter::hit(page);
                (200, "application/json", format!("{{\"page\":\"{page}\",\"visits\":{n}}}\n"))
            }
            (Method::Get, "/headers") => {
                let list: String = request
                    .headers()
                    .entries()
                    .iter()
                    .map(|(k, v)| format!("{k}: {}\n", String::from_utf8_lossy(v)))
                    .collect();
                (200, "text/plain", list)
            }
            (m, r) => (404, "text/plain", format!("no route for {m:?} {r}\n")),
        };

        let headers = Fields::from_list(&[
            ("content-type".into(), ctype.as_bytes().to_vec()),
            ("x-served-by".into(), b"rust-component".to_vec()),
        ])
        .unwrap();
        let response = OutgoingResponse::new(headers);
        response.set_status_code(status).unwrap();
        let out_body = response.body().unwrap();
        ResponseOutparam::set(out, Ok(response));
        {
            let mut stream = out_body.write().unwrap();
            stream.write_all(body.as_bytes()).unwrap();
            stream.flush().unwrap();
        }
        OutgoingBody::finish(out_body, None).unwrap();
    }
}

wasip2::http::proxy::export!(Web);
