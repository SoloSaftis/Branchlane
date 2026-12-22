//! Opt-in, stateless Streamable HTTP for the current window.
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{StatusCode as Status, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};
use eframe::egui::{self, Ui};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, TcpListener},
    sync::mpsc,
    time::Duration,
};
use subtle::ConstantTimeEq;
use tokio::sync::oneshot;
const NAME: &str = env!("CARGO_PKG_NAME");

pub struct Job {
    request: Value,
    answer: oneshot::Sender<Option<Value>>,
}
#[derive(Clone)]
struct Endpoint {
    host: String,
    auth: String,
    ctx: egui::Context,
    queue: mpsc::SyncSender<Job>,
}
async fn guard(State(s): State<Endpoint>, req: Request, next: Next) -> Response {
    let h = req.headers();
    if h.contains_key(header::ORIGIN)
        || h.get(header::HOST).map(|v| v.as_bytes()) != Some(s.host.as_bytes())
    {
        return Status::FORBIDDEN.into_response();
    }
    if !h
        .get(header::AUTHORIZATION)
        .is_some_and(|v| bool::from(v.as_bytes().ct_eq(s.auth.as_bytes())))
    {
        return (Status::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "Bearer")]).into_response();
    }
    if let Some(v) = h.get("mcp-protocol-version")
        && !matches!(v.as_bytes(), b"2025-11-25" | b"2025-06-18" | b"2025-03-26")
    {
        return Status::BAD_REQUEST.into_response();
    }
    next.run(req).await
}
async fn handle(State(s): State<Endpoint>, Json(request): Json<Value>) -> Response {
    if !request.is_object() {
        return Status::BAD_REQUEST.into_response();
    }
    let (answer, rx) = oneshot::channel();
    if s.queue.try_send(Job { request, answer }).is_err() {
        return Status::SERVICE_UNAVAILABLE.into_response();
    }
    s.ctx.request_repaint();
    match rx.await {
        Ok(Some(reply)) => Json(reply).into_response(),
        Ok(None) => Status::ACCEPTED.into_response(),
        Err(_) => Status::SERVICE_UNAVAILABLE.into_response(),
    }
}
struct Server {
    port: u16,
    auth: String,
    jobs: mpsc::Receiver<Job>,
    stop: Option<oneshot::Sender<()>>,
    thread: std::thread::JoinHandle<()>,
    activity: std::collections::VecDeque<String>,
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}
impl Server {
    fn start(ctx: &egui::Context, port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let host = addr.to_string();
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret)
            .map_err(|_| std::io::Error::other("Cannot generate access token"))?;
        let mut auth = String::from("Bearer ");
        for byte in secret {
            use std::fmt::Write;
            write!(auth, "{byte:02x}").unwrap();
        }
        let (queue, jobs) = mpsc::sync_channel(16);
        let s = Endpoint {
            host,
            auth: auth.clone(),
            ctx: ctx.clone(),
            queue,
        };
        let app = Router::new()
            .route("/mcp", post(handle))
            .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
            .layer(middleware::from_fn_with_state(s.clone(), guard))
            .with_state(s);
        let (stop, shutdown) = oneshot::channel();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let socket = {
            let _guard = rt.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        let thread = std::thread::Builder::new()
            .name("local-mcp".into())
            .spawn(move || {
                rt.block_on(async move {
                    tokio::select! { _=shutdown=>{}, _=axum::serve(socket,app)=>{} }
                });
            })?;
        Ok(Self {
            port: addr.port(),
            auth,
            jobs,
            stop: Some(stop),
            thread,
            activity: Default::default(),
        })
    }
}
pub struct Panel {
    port: u16,
    server: Option<Server>,
    mode: usize,
    error: String,
    copied: Option<(&'static str, std::time::Instant)>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            port: if NAME == "slate-editor" { 8741 } else { 8742 },
            server: None,
            mode: 0,
            error: String::new(),
            copied: None,
        }
    }
}
impl Panel {
    pub fn running(&self) -> bool {
        self.server.is_some()
    }
    fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/mcp",
            self.server.as_ref().map_or(self.port, |s| s.port)
        )
    }
    fn config(&self) -> Option<String> {
        let entry = if self.mode == 0 {
            json!({"type":"http","url":self.url(),"headers":{"Authorization":self.server.as_ref()?.auth}})
        } else {
            json!({"command":std::env::current_exe().unwrap_or_else(|_|NAME.into()),"args":[if self.mode==1{"--mcp"}else{"--mcp-window"}]})
        };
        Some(serde_json::to_string_pretty(&json!({"mcpServers":{(NAME):entry}})).unwrap())
    }
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Job> {
        let server = self.server.as_mut()?;
        if server.thread.is_finished() {
            self.error = "Local server stopped unexpectedly".into();
            self.server = None;
            return None;
        }
        let job = server.jobs.try_recv().ok()?;
        ctx.request_repaint();
        if job.answer.is_closed() {
            return None;
        }
        let r = &job.request;
        let label = match r["method"].as_str() {
            Some("initialize") => format!(
                "Connected · {}",
                r["params"]["clientInfo"]["name"]
                    .as_str()
                    .unwrap_or("MCP client")
            ),
            Some("tools/call") => format!("Tool · {}", r["params"]["name"].as_str().unwrap_or("?")),
            _ => String::new(),
        };
        if !label.is_empty() {
            server
                .activity
                .push_front(label.chars().filter(|c| !c.is_control()).take(72).collect());
            server.activity.truncate(6);
        }
        Some(job)
    }
    fn copy(&mut self, ui: &Ui, text: String, note: &'static str) {
        ui.ctx().copy_text(text);
        self.copied = Some((note, std::time::Instant::now()));
        ui.ctx().request_repaint_after(Duration::from_secs(3));
    }
    pub fn show(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                "This window · HTTP",
                "Background · stdio",
                "New window · stdio",
            ]
            .iter()
            .enumerate()
            {
                if ui.selectable_value(&mut self.mode, i, *label).clicked() {
                    self.copied = None;
                }
            }
        });
        ui.add_space(5.);
        if self.mode == 0 {
            let running = self.running();
            ui.horizontal_wrapped(|ui| {
                ui.strong(if running { "Running" } else { "Stopped" });
                ui.monospace(self.url());
                if running {
                    if ui.button("Stop server").clicked() {
                        self.server = None;
                        self.copied = None;
                    }
                } else {
                    ui.label("Port");
                    ui.add(egui::DragValue::new(&mut self.port).range(1024..=65535));
                    if ui.button("Start server").clicked() {
                        self.error.clear();
                        self.copied = None;
                        match Server::start(ui.ctx(), self.port) {
                            Ok(s) => self.server = Some(s),
                            Err(e) => {
                                self.error = format!(
                                    "Cannot start on port {}. {e}. Try another port.",
                                    self.port
                                )
                            }
                        }
                    }
                }
            });
            if !self.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &self.error);
            }
            ui.label("Local access only. A client with the token can control this window and change files. Review actions in your client.");
            if !self.running() {
                ui.label("Start the server to create a private configuration for this session.");
            } else {
                ui.label("The configuration includes a secret bearer token. Stopping the server invalidates it. Copy again after restarting.");
            }
        } else {
            ui.label("Your client launches a separate session over standard input and output. No URL is needed.");
            if self.running() {
                ui.strong(format!("HTTP still running at {}", self.url()));
            }
        }
        let config = self.config();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    config.is_some(),
                    egui::Button::new("Copy MCP configuration"),
                )
                .clicked()
            {
                self.copy(ui, config.clone().unwrap(), "Configuration copied");
            }
            if self.mode == 0 && ui.button("Copy URL").clicked() {
                self.copy(ui, self.url(), "URL copied");
            }
            if let Some((note, t)) = self.copied
                && t.elapsed() < Duration::from_secs(3)
            {
                ui.strong(note);
            }
        });
        if self.mode != 0 {
            ui.monospace(config.unwrap());
        } else if let Some(server) = &self.server {
            ui.strong("Recent activity");
            if server.activity.is_empty() {
                ui.label("Waiting for a client");
            }
            for line in &server.activity {
                ui.label(line);
            }
        }
        ui.add_space(6.);
        ui.heading("Available tools");
    }
}

impl Job {
    pub fn run(self, mut dispatch: impl FnMut(&str, &Value) -> crate::mcp::Reply) {
        let _ = self
            .answer
            .send(crate::mcp::rpc(self.request, &mut dispatch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn stdio_config_tracks_selected_mode() {
        let mut panel = Panel::default();
        assert!(panel.config().is_none());
        for (mode, flag) in [(1, "--mcp"), (2, "--mcp-window")] {
            panel.mode = mode;
            let config: Value = serde_json::from_str(&panel.config().unwrap()).unwrap();
            assert_eq!(config["mcpServers"][NAME]["args"][0], flag);
        }
    }

    #[test]
    fn live_config_connects_to_window() {
        let ctx = egui::Context::default();
        let server = Server::start(&ctx, 0).unwrap();
        let port = server.port;
        let mut panel = Panel {
            port,
            server: Some(server),
            ..Panel::default()
        };
        assert!(Server::start(&ctx, port).is_err());
        let config: Value = serde_json::from_str(&panel.config().unwrap()).unwrap();
        let entry = &config["mcpServers"][NAME];
        assert_eq!(entry["url"], format!("http://127.0.0.1:{port}/mcp"));
        let auth = entry["headers"]["Authorization"]
            .as_str()
            .unwrap()
            .to_owned();
        let send = move |extra: &str| {
            let mut socket = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let body =
                r#"{"jsonrpc":"2.0","method":"tools/call","id":5,"params":{"name":"get_state"}}"#;
            write!(socket,"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            let mut result = String::new();
            socket.read_to_string(&mut result).unwrap();
            result
        };
        assert!(send("").starts_with("HTTP/1.1 401"));
        assert!(
            send(&format!(
                "Authorization: {auth}\r\nOrigin: https://example.org\r\n"
            ))
            .starts_with("HTTP/1.1 403")
        );
        let client = std::thread::spawn(move || send(&format!("Authorization: {auth}\r\n")));
        let job = panel
            .server
            .as_ref()
            .unwrap()
            .jobs
            .recv_timeout(Duration::from_secs(4))
            .unwrap();
        job.run(|name, _| {
            assert_eq!(name, "get_state");
            Ok(json!("current document"))
        });
        assert!(client.join().unwrap().contains("current document"));
        panel.server = None;
        assert!(panel.config().is_none());
    }
}
