//! One JSON-RPC request per line. The client owns this session, never another window.
use crate::{commands, help};
use serde_json::{Value as V, json};
use std::io::{BufRead, Write};
pub type Reply = Result<V, String>;
pub fn tool(name: &str, desc: &str, props: V, required: &[&str]) -> V {
    json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}})
}
pub fn tools() -> Vec<V> {
    let mut list = vec![
        tool(
            "list_commands",
            "List the app's commands with menu, shortcut and complete usage notes.",
            json!({"filter":{"type":"string"}}),
            &[],
        ),
        tool(
            "get_state",
            "Read the current session, selection and workspace status.",
            json!({}),
            &[],
        ),
        tool(
            "list_settings",
            "Show current controls, theme choices, scale and panel sizes.",
            json!({}),
            &[],
        ),
        tool(
            "set_setting",
            "Set a theme, UI scale or panel dimension from list_settings. Saves this user preference.",
            json!({"key":{"type":"string"},"value":{"type":"string","description":"Theme name or numeric value as text"}}),
            &["key", "value"],
        ),
    ];
    list.extend(commands::tools());
    list
}
pub fn need<'a>(a: &'a V, key: &str) -> Result<&'a str, String> {
    a[key].as_str().ok_or_else(|| format!("Missing {key}"))
}
pub fn index(a: &V, key: &str) -> Result<usize, String> {
    a[key]
        .as_u64()
        .and_then(|i| i.try_into().ok())
        .ok_or_else(|| format!("Expected non-negative {key}"))
}
pub fn confirm(a: &V) -> Result<(), String> {
    if a["confirm"] == true {
        Ok(())
    } else {
        Err("Review this operation and pass confirm=true to proceed".into())
    }
}
pub fn catalog() -> Vec<&'static str> {
    help::entries()
        .iter()
        .map(|r| r.1)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}
fn validate(schema: &V, args: &V) -> Result<(), String> {
    let fields = args.as_object().ok_or("arguments must be an object")?;
    for key in schema["required"].as_array().unwrap() {
        if !fields.contains_key(key.as_str().unwrap()) {
            return Err(format!("Missing {key}"));
        }
    }
    for (name, v) in fields {
        let field = &schema["properties"][name];
        let ok = match field["type"].as_str() {
            Some("string") => v.as_str().is_some_and(|s| !s.contains('\0')),
            Some("integer") => v.is_u64(),
            Some("boolean") => v.is_boolean(),
            _ => false,
        };
        if !ok
            || field["enum"]
                .as_array()
                .is_some_and(|options| !options.contains(v))
        {
            return Err(format!("Invalid argument {name}"));
        }
    }
    Ok(())
}
fn call(params: &V, dispatch: &mut impl FnMut(&str, &V) -> Reply) -> Reply {
    let name = need(params, "name")?;
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    let t = tools()
        .into_iter()
        .find(|t| t["name"] == name)
        .ok_or("Unknown tool")?;
    validate(&t["inputSchema"], args)?;
    if name == "list_commands" {
        let filter = args["filter"].as_str().unwrap_or("").to_lowercase();
        return Ok(V::Array(help::entries().iter().filter(|r|format!("{r:?}").to_lowercase().contains(&filter)).map(|(menu,command,key,description)|json!({"menu":menu,"command":command,"shortcut":key,"description":description})).collect()));
    }
    dispatch(name, args)
}
pub(crate) fn rpc(request: V, dispatch: &mut impl FnMut(&str, &V) -> Reply) -> Option<V> {
    let id = &request["id"];
    let error = |code: i32, message: &str| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
    };
    if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
        return error(-32600, "Invalid request");
    }
    request.get("id")?;
    let params = &request["params"];
    let result = match request["method"].as_str()? {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| {
                    matches!(
                        *v,
                        "2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":env!("CARGO_PKG_NAME"),"version":env!("CARGO_PKG_VERSION")},"instructions":"Use list_commands and get_state first. HTTP controls the current window. Stdio owns a separate workspace. Use trusted files and repositories. Review mutating actions and save edits before disconnecting."})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" => {
            let (failed, text) = match call(params, dispatch) {
                Ok(v) => (false, v.to_string()),
                Err(e) => (true, e),
            };
            json!({"isError":failed,"content":[{"type":"text","text":text}]})
        }
        _ => return error(-32601, "Method not found"),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
fn listen(mut dispatch: impl FnMut(&str, &V) -> Reply) {
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut line = Vec::new();
        use std::io::Read;
        if !matches!(input.by_ref().take(16*1024*1024).read_until(b'\n',&mut line),Ok(n) if n>0) {
            break;
        }
        if line.len() >= 16 * 1024 * 1024 {
            break;
        }
        let response = match serde_json::from_slice(&line) {
            Ok(v) => rpc(v, &mut dispatch),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(v) = response
            && (writeln!(out, "{v}").is_err() || out.flush().is_err())
        {
            break;
        }
    }
}
pub fn serve() {
    use eframe::egui::*;
    let ctx = Context::default();
    let mut app = commands::session();
    let mut frame = |request: Option<(&str, &V)>| {
        let mut once = request;
        let mut result = Ok(V::Null);
        let _ = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180., 740.))),
                ..Default::default()
            },
            |ui| {
                if let Some((tool, args)) = once.take() {
                    result = commands::dispatch(&mut app, &ctx, tool, args);
                }
                app.draw(ui);
            },
        );
        result
    };
    let _ = frame(None);
    listen(|name, args| {
        let r = frame(Some((name, args)));
        let _ = frame(None);
        r
    });
}
use std::sync::mpsc;
type Request = (String, V, mpsc::Sender<Reply>);
pub struct Bridge(mpsc::Receiver<Request>);
impl Bridge {
    pub fn start(c: &eframe::egui::Context) -> Self {
        let (tx, rx) = mpsc::channel::<Request>();
        let ctx = c.clone();
        std::thread::spawn(move || {
            listen(|tool, args| {
                let (reply, answer) = mpsc::channel();
                tx.send((tool.into(), args.clone(), reply))
                    .map_err(|_| "Window closed")?;
                ctx.request_repaint();
                answer.recv().map_err(|_| "Window closed".to_string())?
            });
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            ctx.request_repaint();
        });
        Self(rx)
    }
    pub fn poll(&self, mut f: impl FnMut(&str, &V) -> Reply) {
        if let Ok((name, args, reply)) = self.0.try_recv() {
            let _ = reply.send(f(&name, &args));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol() {
        let mut noop = |_: &str, _: &V| Err("unexpected call".to_string());
        assert!(
            rpc(
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                &mut noop
            )
            .is_none()
        );
        for t in tools() {
            assert!(t["inputSchema"]["properties"].is_object());
        }
        assert!(
            call(
                &json!({"name":"app_command","arguments":{"command":"unknown"}}),
                &mut noop
            )
            .is_err()
        );
        assert!(
            call(&json!({"name":"list_commands"}), &mut noop)
                .unwrap()
                .as_array()
                .unwrap()
                .len()
                > 30
        );
    }
}
