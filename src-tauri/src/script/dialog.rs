use std::{
    io::Write,
    process::ChildStdin,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{
    http::{Request, Response}, webview::NewWindowResponse, AppHandle, Manager, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

pub(crate) const WIDTH: f64 = 460.0;
pub(crate) const HEIGHT: f64 = 500.0;
pub(crate) const SCHEME: &str = "nookits-dialog";
const FRAME_PREFIX: &str = "\x1eNOOKITS_REQUEST ";
const MAX_FRAME_BYTES: usize = 1024 * 1024 + 1024;
const MAX_RESULT_BYTES: usize = 64 * 1024;
const MAX_FIELDS: usize = 32;
static NEXT_DIALOG: AtomicU64 = AtomicU64::new(1);

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    title: String,
    text: Option<String>,
    image: Option<Image>,
    #[serde(default)]
    fields: Vec<Field>,
    html: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Image {
    src: String,
    alt: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Field {
    name: String,
    label: String,
    #[serde(rename = "type")]
    kind: FieldType,
    #[serde(default)]
    required: bool,
    value: Option<String>,
    #[serde(default)]
    choices: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum FieldType {
    Text,
    Textarea,
    Number,
    Password,
    Checkbox,
    Select,
}

impl Options {
    fn parse(payload: Value) -> Result<Self, &'static str> {
        let options: Self = serde_json::from_value(payload).map_err(|_| "Invalid dialog options.")?;
        if options.title.trim().is_empty() || options.title.chars().count() > 120
            || options.html.as_ref().is_some_and(|html| html.trim().is_empty())
            || (options.html.is_some() && !options.fields.is_empty())
            || options.fields.len() > MAX_FIELDS
        {
            return Err("Invalid dialog title, HTML, or fields.");
        }
        if let Some(image) = &options.image {
            if !["png", "jpeg", "gif", "webp"].iter().any(|kind| {
                image.src.starts_with(&format!("data:image/{kind};base64,"))
            }) {
                return Err("Use a PNG, JPEG, GIF, or WebP data URL for dialog images.");
            }
        }
        let mut names = std::collections::HashSet::new();
        for field in &options.fields {
            if field.name.trim().is_empty() || field.name.len() > 100 || !names.insert(&field.name)
                || field.label.trim().is_empty()
                || (matches!(field.kind, FieldType::Select) && field.choices.is_empty())
            {
                return Err("Invalid or duplicate dialog field.");
            }
        }
        Ok(options)
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Reply {
    Success { value: Value },
    Failure { error: String },
}

impl Reply {
    fn error(error: impl Into<String>) -> Self {
        Self::Failure { error: error.into() }
    }
}

#[derive(Deserialize)]
struct RequestFrame {
    id: String,
    method: String,
    params: Value,
}

#[derive(Serialize)]
struct ReplyFrame {
    id: String,
    #[serde(flatten)]
    reply: Reply,
}

#[derive(Clone)]
struct Responder {
    id: String,
    channel: Sender<ReplyFrame>,
}

impl Responder {
    fn send(&self, reply: Reply) {
        let _ = self.channel.send(ReplyFrame { id: self.id.clone(), reply });
    }
}

struct Session {
    label: String,
    owner: Arc<AtomicBool>,
    reply: Responder,
}

#[derive(Default)]
pub(crate) struct Dialogs(Mutex<Option<Session>>);

fn take_session(app: &AppHandle, matches: impl FnOnce(&Session) -> bool) -> Option<Session> {
    let dialogs = app.state::<Dialogs>();
    let mut active = dialogs.0.lock().unwrap();
    if active.as_ref().is_some_and(matches) { active.take() } else { None }
}

pub(crate) struct Client {
    app: AppHandle,
    owner: Arc<AtomicBool>,
    reply: Sender<ReplyFrame>,
}

impl Client {
    pub(crate) fn new(app: AppHandle, mut stdin: ChildStdin) -> Self {
        let (reply, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for message in receiver {
                if serde_json::to_writer(&mut stdin, &message).is_err()
                    || stdin.write_all(b"\n").is_err()
                {
                    break;
                }
            }
        });
        Self { app, owner: Arc::new(AtomicBool::new(true)), reply }
    }

    pub(crate) fn output_handler(
        &self,
        execute: impl Fn(&str, Value) -> crate::Result<Value> + Send + 'static,
    ) -> impl Fn(&str) -> bool + Send + 'static {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let channel = self.reply.clone();
        move |line| {
            let Some(payload) = line.strip_prefix(FRAME_PREFIX) else { return false; };
            if payload.len() > MAX_FRAME_BYTES || !owner.load(Ordering::Acquire) {
                return true;
            }
            let Ok(RequestFrame { id, method, params }) = serde_json::from_str(payload) else { return true; };
            let reply = Responder { id, channel: channel.clone() };
            if method != "dialog" {
                reply.send(match execute(&method, params) {
                    Ok(value) => Reply::Success { value },
                    Err(error) => Reply::error(error.to_string()),
                });
                return true;
            }
            match Options::parse(params) {
                Ok(options) => {
                    let handle = app.clone();
                    let owner = owner.clone();
                    let response = reply.clone();
                    if app.run_on_main_thread(move || {
                        if owner.load(Ordering::Acquire) {
                            let failure = response.clone();
                            if let Err(error) = show(&handle, options, owner, response) {
                                failure.send(Reply::error(error));
                            }
                        }
                    }).is_err() {
                        reply.send(Reply::error("Unable to open the dialog."));
                    }
                }
                Err(error) => reply.send(Reply::error(error)),
            }
            true
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.owner.store(false, Ordering::Release);
        let app = self.app.clone();
        let owner = self.owner.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(session) = take_session(&app, |session| Arc::ptr_eq(&session.owner, &owner)) {
                if let Some(window) = app.get_webview_window(&session.label) {
                    let _ = window.destroy();
                }
            }
        });
    }
}

fn show(app: &AppHandle, options: Options, owner: Arc<AtomicBool>, reply: Responder) -> Result<(), String> {
    if app.state::<Dialogs>().0.lock().unwrap().is_some() {
        return Err("Another script dialog is already open.".into());
    }
    let language = app.state::<crate::State>().preferences.lock().unwrap().language.clone();
    let text = crate::strings(&language);
    let config = serde_json::json!({
        "dialog": &options,
        "language": language,
        "confirm": text["confirm"],
        "cancel": text["cancel"],
        "close": text["close"],
        "error": text["error"],
        "resultTooLarge": text["dialogResultTooLarge"],
    });
    let payload = serde_json::to_string(&config.to_string()).map_err(|error| error.to_string())?;
    let label = format!("script-dialog-{}", NEXT_DIALOG.fetch_add(1, Ordering::Relaxed));
    let url = format!("{SCHEME}://localhost/index.html").parse().map_err(|_| "Invalid dialog URL.")?;
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::CustomProtocol(url))
        .title(&options.title)
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .devtools(false)
        .initialization_script(format!("window.nookitsDialog = JSON.parse({payload});"))
        .on_navigation(|url| {
            url.path() == "/index.html" && ((url.scheme() == SCHEME && url.host_str() == Some("localhost"))
                || (url.scheme() == "http" && url.host_str() == Some("nookits-dialog.localhost")))
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .build().map_err(|error| error.to_string())?;

    let for_close = label.clone();
    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            if let Some(session) = take_session(&handle, |session| session.label == for_close) {
                session.reply.send(Reply::Success { value: Value::Null });
            }
        }
    });
    *app.state::<Dialogs>().0.lock().unwrap() = Some(Session { label: label.clone(), owner, reply });

    #[cfg(windows)]
    let placement = crate::tray::menu::position_dialog(&window);
    #[cfg(not(windows))]
    let placement = window.center();
    if let Err(error) = placement.and_then(|_| window.show()).and_then(|_| window.set_focus()) {
        take_session(app, |session| session.label == label);
        let _ = window.destroy();
        return Err(error.to_string());
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn finish_script_dialog(window: WebviewWindow, value: Value) -> Result<(), String> {
    if serde_json::to_vec(&value).map_err(|error| error.to_string())?.len() > MAX_RESULT_BYTES {
        return Err("resultTooLarge".into());
    }
    match &value {
        Value::Null => {},
        Value::Object(fields) if fields.values().all(|field| {
            field.is_string() || field.as_array().is_some_and(|items| items.iter().all(Value::is_string))
        }) => {},
        _ => return Err("Invalid form result.".into()),
    }
    let session = take_session(window.app_handle(), |session| session.label == window.label())
        .ok_or("This dialog is no longer open.")?;
    if let Err(error) = window.destroy() {
        *window.app_handle().state::<Dialogs>().0.lock().unwrap() = Some(session);
        return Err(error.to_string());
    }
    session.reply.send(Reply::Success { value });
    Ok(())
}

pub(crate) fn assets(request: Request<Vec<u8>>) -> Response<&'static [u8]> {
    let (content_type, bytes): (&str, &[u8]) = match request.uri().path() {
        "/index.html" => ("text/html; charset=utf-8", include_bytes!("../../../assets/dialog/index.html")),
        "/dialog.css" => ("text/css; charset=utf-8", include_bytes!("../../../assets/dialog/dialog.css")),
        "/dialog.js" => ("text/javascript; charset=utf-8", include_bytes!("../../../assets/dialog/dialog.js")),
        _ => return Response::builder().status(404).body(&[][..]).unwrap(),
    };
    Response::builder()
        .header("Content-Type", content_type)
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", concat!(
            "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data:; ",
            "connect-src ipc: http://ipc.localhost; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ))
        .body(bytes).unwrap()
}
