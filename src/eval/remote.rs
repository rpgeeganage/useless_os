//! Narrow bearer-only dispatch. Evaluators cannot reach the body dispatcher or
//! its durable response cache. Both HTTP and A2C query the same scoped feed.
use super::{
    access::{self, Reader},
    feed::{self, Error, Query, Response},
    store,
};
use crate::{a2c, state::Home};
use rusqlite::Connection;
use serde_json::{json, Value};

pub(crate) enum Reply {
    Json(Value),
    Lines {
        data: String,
        cursor: String,
        more: bool,
    },
}

pub(crate) fn handles(path: &str, bearer: &str) -> bool {
    path.starts_with("/eval/v1/") || bearer.starts_with(access::PREFIX)
}

pub(crate) fn handle(
    home: &Home,
    method: &str,
    url: &str,
    bearer: &str,
    body: &str,
) -> Result<Reply, (u16, &'static str)> {
    request(home, method, url, bearer, body).map_err(|Error(code, message)| (code, message))
}

fn request(home: &Home, method: &str, url: &str, bearer: &str, body: &str) -> Response<Reply> {
    let auth = || Error(401, "valid evaluator bearer token required");
    if !bearer.starts_with(access::PREFIX) || home.guest.is_some() {
        return Err(auth());
    }
    let mut db = store::reader(home)?.ok_or_else(auth)?;
    let tx = db
        .transaction()
        .map_err(|_| Error(503, "evaluation store unavailable"))?;
    let reader = access::authenticate(home, &tx, bearer)?.ok_or_else(auth)?;
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    if method == "GET" && path == "/a2c/tools" {
        return Ok(Reply::Json(catalog(&reader)));
    }
    if method == "POST" && path == "/a2c" {
        return Ok(Reply::Json(protocol(&tx, &reader, body)?));
    }
    let resource = path
        .strip_prefix("/eval/v1/")
        .ok_or(Error(403, "evaluation token is read-only"))?;
    if method != "GET" {
        return Err(Error(405, "use GET"));
    }
    if query.len() > 512 {
        return Err(Error(400, "query too long"));
    }
    let params = query.split('&').filter(|s| !s.is_empty()).map(|s| {
        let (key, value) = s.split_once('=').unwrap_or((s, ""));
        (key.to_owned(), value.to_owned())
    });
    let mut value = feed::fetch(&tx, &reader, resource, Query::parse(params)?)?;
    if resource == "export" {
        let Value::String(data) = value["jsonl"].take() else {
            return Err(Error(503, "export unavailable"));
        };
        return Ok(Reply::Lines {
            data,
            cursor: value["next_cursor"].as_str().unwrap_or_default().into(),
            more: value["has_more"] == true,
        });
    }
    Ok(Reply::Json(value))
}

fn catalog(reader: &Reader) -> Value {
    let tools=feed::RESOURCES.into_iter().filter(|(name,_)|feed::allowed(reader,name)).map(|(name,description)|{
        let mut props=json!({});
        if !matches!(name,"status"|"cases"){props["since"]=json!({"type":"string","pattern":"^[0-9]+[smhd]$"});}
        if !matches!(name,"status"|"report"){
            props["cursor"]=json!({"type":"string","maxLength":256});
            props["limit"]=json!({"type":"integer","minimum":1,"maximum":feed::MAX_PAGE});
        }
        json!({"name":format!("eval.{name}"),"description":description,"effect":"read","retry":"repeat with the last saved cursor",
            "args_schema":{"type":"object","additionalProperties":false,"properties":props},"output":"string"})
    }).collect::<Vec<_>>();
    json!({"protocol_version":a2c::PROTOCOL,"role":"body","tools":tools,
        "client_info":{"name":"useless-os","version":env!("CARGO_PKG_VERSION")}})
}

fn args(input: &Value) -> Response<Query> {
    let Some(raw) = input.get("args") else {
        return Ok(Query::default());
    };
    let bad = || Error(400, "invalid evaluation arguments");
    let mut params = Vec::new();
    for (key, value) in raw.as_object().ok_or_else(bad)? {
        let text = if key == "limit" {
            value.as_u64().ok_or_else(bad)?.to_string()
        } else {
            value.as_str().ok_or_else(bad)?.to_owned()
        };
        params.push((key.clone(), text));
    }
    Query::parse(params)
}

fn protocol(db: &Connection, reader: &Reader, body: &str) -> Response<Value> {
    let input: Value = serde_json::from_str(body).map_err(|_| Error(400, "invalid A2C message"))?;
    let seq = input["seq"].as_u64().unwrap_or(1);
    let session = input["session_id"].as_str().unwrap_or("");
    let call = input["tool_call_id"].as_str().unwrap_or("");
    if session.len() > 256 || call.len() > 256 {
        return Err(Error(400, "identifier too long"));
    }
    match input["type"].as_str() {
        Some("HANDSHAKE") => {
            let mut ack = catalog(reader);
            ack["type"] = json!("HANDSHAKE_ACK");
            ack["seq"] = json!(seq.max(1));
            ack["session_id"] = if session.is_empty() {
                json!(crate::caller::new_id("eval"))
            } else {
                json!(session)
            };
            ack["mode"] = json!("daemon");
            ack["yolo_mode"] = json!(false);
            ack["capabilities"] =
                json!({"streaming":false,"cancellation":false,"multi_tool":false});
            Ok(ack)
        }
        Some("GOODBYE" | "CANCEL") => {
            Ok(json!({"type":"GOODBYE","seq":seq.saturating_add(1),"session_id":session}))
        }
        Some("ACTION") => {
            let seq = seq.saturating_add(1);
            let name = input["tool"]
                .as_str()
                .and_then(|name| name.strip_prefix("eval."))
                .unwrap_or("");
            if !feed::allowed(reader, name) {
                return Ok(a2c::tool_error(
                    seq,
                    session,
                    call,
                    "PERMISSION_DENIED",
                    "tool is outside this evaluation grant",
                ));
            }
            match args(&input).and_then(|q| feed::fetch(db, reader, name, q)) {
                Ok(output) => Ok(json!({"type":"TOOL_RESULT","seq":seq,"session_id":session,
                    "tool_call_id":call,"status":"success","output":output.to_string()})),
                Err(Error(code, message)) => Ok(a2c::tool_error(
                    seq,
                    session,
                    call,
                    match code {
                        400 | 413 => "INVALID_ARGUMENT",
                        403 => "PERMISSION_DENIED",
                        _ => "UNAVAILABLE",
                    },
                    message,
                )),
            }
        }
        _ => Err(Error(400, "invalid A2C message")),
    }
}
