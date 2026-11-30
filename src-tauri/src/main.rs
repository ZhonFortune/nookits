#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{collections::{HashMap, HashSet}, fs::{self, OpenOptions}, io::{BufRead, BufReader, Read, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{Arc, Mutex}, time::Duration};
use notify::Watcher;
use serde::{Deserialize, Serialize};
use tauri::{menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu}, tray::TrayIconBuilder, AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_opener::OpenerExt;

mod script;
#[cfg(windows)]
mod tray;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const INSTALLER_EXIT_ARGUMENT: &str = "--installer-exit";
const INSTALLER_REMOVE_USER_DATA_ARGUMENT: &str = "--installer-remove-user-data";
const DATA_DIRECTORY: &str = ".nookits";
const SCRIPTS_DIRECTORY: &str = "scripts";
const MAX_SCRIPT_DIRECTORY_DEPTH: usize = 2;
const RUNTIME_LOG: &str = "runtime.log";
const TRAY_ID: &str = "main";

fn write_log(output: &mut impl Write, content: &str) -> std::io::Result<()> {
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f %:z");
    output.write_all(format!("[{timestamp}] {content}\n").as_bytes())
}

fn runtime_log(data: &Path, content: &str) {
    if let Ok(mut log) = OpenOptions::new().create(true).append(true).open(data.join(RUNTIME_LOG)) {
        let _ = write_log(&mut log, content);
    }
}

fn capture_output(
    input: impl Read + Send + 'static,
    log: Arc<Mutex<fs::File>>,
    handle_line: impl Fn(&str) -> bool + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(input).split(b'\n') {
            match line {
                Ok(line) => {
                    let text = String::from_utf8_lossy(&line);
                    let text = text.trim_end_matches('\r');
                    if !text.is_empty() && !handle_line(text) {
                        let _ = write_log(&mut *log.lock().unwrap(), text);
                    }
                }
                Err(error) => {
                    let _ = write_log(&mut *log.lock().unwrap(), &format!("Unable to read script output: {error}"));
                    break;
                }
            }
        }
    })
}

fn remove_installer_user_data(profile: &Path) -> Result<()> {
    if !profile.is_absolute() || !profile.is_dir() {
        return Err("Invalid user profile directory".into());
    }
    let profile = fs::canonicalize(profile)?;
    let data = profile.join(DATA_DIRECTORY);
    let metadata = match fs::symlink_metadata(&data) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("Refusing to remove a redirected user data directory".into());
        }
    }
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("Invalid user data directory".into());
    }
    fs::remove_dir_all(data)?;
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preferences { language: String }

struct State {
    data: PathBuf,
    preferences: Mutex<Preferences>,
    running: Mutex<HashSet<String>>,
    children: Mutex<Vec<Arc<Mutex<Child>>>>,
    scripts: Mutex<HashMap<String, PathBuf>>,
    scheduler: script::scheduler::Scheduler,
    storage: script::storage::Storage,
    #[cfg(windows)]
    tray_menu: Mutex<Option<Menu<tauri::Wry>>>,
    #[cfg(windows)]
    tray_click: Mutex<Option<windows_sys::Win32::Foundation::POINT>>,
}

fn strings(language: &str) -> HashMap<String, String> {
    serde_json::from_str(if language == "zh-CN" {
        include_str!("../../locales/zh-CN.json")
    } else { include_str!("../../locales/en-US.json") }).expect("valid bundled translations")
}

fn message(app: &AppHandle, key: &str) {
    let state = app.state::<State>();
    let language = state.preferences.lock().unwrap().language.clone();
    let text = strings(&language);
    let dialog = app.dialog().message(&text[key]).title("Nookits");
    if !["error", "scriptError"].contains(&key) {
        dialog.show(|_| {});
        return;
    }
    let log_path = state.data.join(RUNTIME_LOG);
    let handle = app.clone();
    dialog.buttons(MessageDialogButtons::OkCancelCustom(text["openLog"].clone(), text["close"].clone()))
        .show(move |open| {
            if !open { return; }
            let result = (|| -> Result<()> {
                OpenOptions::new().create(true).append(true).open(&log_path)?;
                handle.opener().open_path(log_path.to_string_lossy(), None::<&str>)?;
                Ok(())
            })();
            if let Err(error) = result {
                if let Ok(mut log) = OpenOptions::new().create(true).append(true).open(&log_path) {
                    let _ = write_log(&mut log, &error.to_string());
                }
                handle.dialog().message(&strings(&handle.state::<State>().preferences.lock().unwrap().language)["openLogError"])
                    .title("Nookits").show(|_| {});
            }
        });
}

fn show_about(app: &AppHandle) {
    let language = app.state::<State>().preferences.lock().unwrap().language.clone();
    let text = strings(&language);
    let repository = env!("NOOKIT_GITHUB_URL");
    let version = option_env!("NOOKITS_DEV_VERSION")
        .map(str::to_owned)
        .unwrap_or_else(|| app.package_info().version.to_string());
    let content = format!("Nookits {version}\n\n{}", text["aboutDescription"]);
    let handle = app.clone();
    app.dialog().message(content).title(&text["about"])
        .buttons(MessageDialogButtons::OkCancelCustom(
            text["repository"].clone(), text["confirm"].clone(),
        ))
        .show(move |open| {
            if !open {
                return;
            }
            if repository.is_empty() {
                message(&handle, "repositoryUnavailable");
                return;
            }
            if let Err(error) = handle.opener().open_url(repository, None::<&str>) {
                eprintln!("{error}");
                message(&handle, "error");
            }
        });
}

fn save_preferences(state: &State, preferences: &Preferences) -> Result<()> {
    let target = state.data.join("settings.json");
    fs::write(&target, serde_json::to_vec_pretty(preferences)?)?;
    Ok(())
}

fn initialize_scripts(scripts: &Path, preferences_path: &Path) -> std::io::Result<()> {
    const DEFAULT_SCRIPTS: &[(&str, &[u8])] = &[
        (
            "Gen 16Bit Random Password.js",
            include_bytes!("../../assets/example/Gen 16Bit Random Password.js"),
        ),
        (
            "Gen 64Bit Token.js",
            include_bytes!("../../assets/example/Gen 64Bit Token.js"),
        ),
    ];

    let first_start = !scripts.try_exists()? && !preferences_path.try_exists()?;
    fs::create_dir_all(scripts)?;
    if !first_start {
        return Ok(());
    }

    for &(name, content) in DEFAULT_SCRIPTS {
        match OpenOptions::new().write(true).create_new(true).open(scripts.join(name)) {
            Ok(mut file) => file.write_all(content)?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn append_script_items(
    app: &AppHandle,
    entries: fs::ReadDir,
    remaining_depth: usize,
    scripts: &mut HashMap<String, PathBuf>,
    append: &dyn Fn(&dyn IsMenuItem<tauri::Wry>) -> tauri::Result<()>,
) -> tauri::Result<()> {
    let mut entries: Vec<_> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let file_type = entry.file_type().ok()?;
            if file_type.is_symlink() {
                return None;
            }
            let path = entry.path();
            let is_script = file_type.is_file()
                && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("js"));
            (is_script || (remaining_depth > 0 && file_type.is_dir()))
                .then(|| (entry.file_name(), path, file_type.is_dir()))
        })
        .collect();
    entries.sort_by_cached_key(|(name, _, _)| (name.to_string_lossy().to_lowercase(), name.clone()));

    for (name, path, is_directory) in entries {
        if is_directory {
            let Ok(children) = fs::read_dir(&path) else {
                continue;
            };
            let submenu = Submenu::new(app, name.to_string_lossy(), true)?;
            let previous_count = scripts.len();
            append_script_items(app, children, remaining_depth - 1, scripts, &|item| submenu.append(item))?;
            if scripts.len() > previous_count {
                append(&submenu)?;
            }
            continue;
        }
        let id = format!("script:{}", path.as_os_str().as_encoded_bytes().escape_ascii());
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        append(&MenuItem::with_id(app, &id, name, true, None::<&str>)?)?;
        scripts.insert(id, path);
    }
    Ok(())
}

fn refresh(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    let language = state.preferences.lock().unwrap().language.clone();
    let text = strings(&language);
    let menu = Menu::new(app)?;
    let mut scripts = HashMap::new();
    append_script_items(
        app,
        fs::read_dir(state.data.join(SCRIPTS_DIRECTORY))?,
        MAX_SCRIPT_DIRECTORY_DEPTH,
        &mut scripts,
        &|item| menu.append(item),
    )?;
    if scripts.is_empty() { menu.append(&MenuItem::new(app, &text["empty"], false, None::<&str>)?)?; }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "open", &text["openScripts"], true, None::<&str>)?)?;
    let background = Submenu::new(app, &text["backgroundTasks"], true)?;
    let registrations = state.scheduler.menu_entries();
    if registrations.is_empty() {
        background.append(&MenuItem::new(app, &text["noBackgroundTasks"], false, None::<&str>)?)?;
    }
    for (owner, id) in registrations {
        let label = format!("{owner} · {id}").replace('&', "&&");
        let task = Submenu::new(app, label, true)?;
        task.append(&MenuItem::with_id(app, format!("schedule-remove:{owner}/{id}"), &text["removeBackgroundTask"], true, None::<&str>)?)?;
        background.append(&task)?;
    }
    menu.append(&background)?;
    let settings = Submenu::new(app, &text["settings"], true)?;
    let languages = Submenu::new(app, &text["language"], true)?;
    for (code, label) in [("en", "English"), ("zh-CN", "简体中文")] {
        languages.append(&CheckMenuItem::with_id(app, format!("language:{code}"), label, true, language == code, None::<&str>)?)?;
    }
    settings.append(&languages)?;
    settings.append(&CheckMenuItem::with_id(app, "autostart", &text["autostart"], true, app.autolaunch().is_enabled()?, None::<&str>)?)?;
    menu.append(&settings)?;
    menu.append(&MenuItem::with_id(app, "about", &text["about"], true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", &text["quit"], true, None::<&str>)?)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        #[cfg(windows)]
        {
            tray.set_menu(Some(menu.clone()))?;
            *state.tray_menu.lock().unwrap() = Some(menu);
        }
        #[cfg(not(windows))]
        tray.set_menu(Some(menu))?;
    }
    *state.scripts.lock().unwrap() = scripts;
    Ok(())
}

fn refresh_later(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(error) = refresh(&handle) {
            runtime_log(&handle.state::<State>().data, &format!("Unable to refresh tray menu: {error}"));
        }
    });
}

fn remove_schedule(app: &AppHandle, owner: &str, id: &str) -> Result<bool> {
    let state = app.state::<State>();
    let removed = state.scheduler.remove(owner, id)?;
    if removed {
        runtime_log(&state.data, &format!("Removed schedule {owner}/{id}"));
        refresh_later(app);
    }
    Ok(removed)
}

fn script_request(app: &AppHandle, owner: &str, trigger: Option<&script::scheduler::Trigger>, method: &str, params: serde_json::Value) -> Result<serde_json::Value> {
    let state = app.state::<State>();
    match method {
        "context" => Ok(serde_json::to_value(trigger.ok_or("No scheduled trigger for this execution.")?)?),
        "storage" => state.storage.execute(&state.data, owner, serde_json::from_value(params)?),
        "scheduleRegister" => {
            let id = state.scheduler.register(owner, serde_json::from_value(params)?)?;
            refresh_later(app);
            Ok(id.into())
        }
        "scheduleList" => state.scheduler.list(owner),
        "scheduleRemove" => Ok(remove_schedule(app, owner, &serde_json::from_value::<String>(params)?)?.into()),
        _ => Err("Unknown script API request.".into()),
    }
}

fn run_script(app: &AppHandle, script: PathBuf, scheduled: Option<(String, script::scheduler::Trigger)>) -> Result<bool> {
    let state = app.state::<State>();
    let resolve = |path: &Path, name: &str| {
        dunce::canonicalize(path)
            .map_err(|error| format!("Unable to locate {name} at {}: {error}", path.display()))
    };
    let script_path = resolve(&script, "the selected script")?;
    let data = dunce::canonicalize(&state.data)?;
    let scripts_root = dunce::canonicalize(data.join(SCRIPTS_DIRECTORY))?;
    let relative = script_path.strip_prefix(&scripts_root).map_err(|_| "Invalid script path")?;
    if !script_path.is_file() {
        return Err("Invalid script path".into());
    }
    let owner = relative.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/");
    let trigger = match scheduled {
        Some((expected_owner, trigger)) if expected_owner == owner => Some(trigger),
        Some(_) => return Err("Scheduled script path no longer matches its registration.".into()),
        None => None,
    };
    if !state.running.lock().unwrap().insert(owner.clone()) { return Ok(false); }
    let result = (|| -> Result<_> {
        let executable = std::env::current_exe()?.parent().ok_or("Missing executable directory")?
            .join(format!("nookits-node{}", std::env::consts::EXE_SUFFIX));
        let executable = resolve(&executable, "the bundled Node.js runtime")?;
        let runner = resolve(&app.path().resource_dir()?.join("runtime/runtime.mjs"), "the script runner")?;
        let working_dir = script_path.parent().ok_or("Missing script directory")?;
        let log_path = state.data.join(RUNTIME_LOG);
        if fs::metadata(&log_path).is_ok_and(|meta| meta.len() > 1_048_576) { fs::write(&log_path, b"")?; }
        let mut log = OpenOptions::new().create(true).append(true).open(log_path)?;
        let execution = trigger.as_ref().map_or_else(|| script_path.display().to_string(), |trigger| {
            format!("{} (schedule {})", script_path.display(), trigger.id)
        });
        write_log(&mut log, &format!("Running {execution}"))?;
        let mut command = Command::new(executable);
        command.arg(runner).arg(&script_path).arg(&data).current_dir(working_dir)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if trigger.is_some() { command.arg("scheduled"); }
        #[cfg(windows)] {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        Ok((command.spawn()?, Arc::new(Mutex::new(log)), execution))
    })();
    let (mut child, log, execution) = match result {
        Ok(child) => child,
        Err(error) => { state.running.lock().unwrap().remove(&owner); return Err(error); }
    };
    let dialogs = script::dialog::Client::new(app.clone(), child.stdin.take().expect("piped script input"));
    if let Some(pipe) = child.stdout.take() {
        let (handle, owner, trigger) = (app.clone(), owner.clone(), trigger.clone());
        capture_output(pipe, log.clone(), dialogs.output_handler(move |method, params| {
            script_request(&handle, &owner, trigger.as_ref(), method, params)
        }));
    }
    if let Some(pipe) = child.stderr.take() { capture_output(pipe, log.clone(), |_| false); }
    let child = Arc::new(Mutex::new(child));
    state.children.lock().unwrap().push(child.clone());
    let app = app.clone();
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        let success = loop {
            let mut child = child.lock().unwrap();
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if std::time::Instant::now() < deadline => {
                    drop(child);
                    std::thread::sleep(Duration::from_millis(200));
                }
                _ => { let _ = child.kill(); let _ = child.wait(); break false; }
            }
        };
        drop(dialogs);
        let _ = write_log(&mut *log.lock().unwrap(), &format!("Finished {execution}: {}", if success { "success" } else { "failed or timed out" }));
        let state = app.state::<State>();
        state.children.lock().unwrap().retain(|item| !Arc::ptr_eq(item, &child));
        let manual = trigger.is_none();
        state.scheduler.execution_finished(&state.running, owner, trigger);
        if !success && manual { message(&app, "scriptError"); }
    });
    Ok(true)
}

fn quit(app: &AppHandle) {
    if let Some(state) = app.try_state::<State>() {
        state.scheduler.stop();
        for child in state.children.lock().unwrap().iter() {
            let mut child = child.lock().unwrap();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    app.exit(0);
}

fn handle_menu(app: &AppHandle, id: &str) -> Result<()> {
    let state = app.state::<State>();
    match id {
        "about" => show_about(app),
        "quit" => quit(app),
        "open" => app.opener().open_path(state.data.join(SCRIPTS_DIRECTORY).to_string_lossy(), None::<&str>)?,
        "autostart" => {
            let launcher = app.autolaunch();
            if launcher.is_enabled()? { launcher.disable()?; } else { launcher.enable()?; }
            refresh(app)?;
        }
        _ => {
            if let Some(language) = id.strip_prefix("language:") {
                if !["en", "zh-CN"].contains(&language) { return Err("Unsupported language".into()); }
                let preferences = Preferences { language: language.into() };
                save_preferences(&state, &preferences)?;
                *state.preferences.lock().unwrap() = preferences;
                refresh(app)?;
            } else if let Some((owner, id)) = id.strip_prefix("schedule-remove:").and_then(|key| key.rsplit_once('/')) {
                remove_schedule(app, owner, id)?;
            } else {
                let script = state.scripts.lock().unwrap().get(id).cloned();
                if let Some(script) = script {
                    if !state.scheduler.run_manual(app, script)? { message(app, "busy"); }
                }
            }
        }
    }
    Ok(())
}

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|argument| argument == INSTALLER_REMOVE_USER_DATA_ARGUMENT) {
        let result = match (arguments.next(), arguments.next()) {
            (Some(profile), None) => remove_installer_user_data(Path::new(&profile)),
            _ => Err("Expected exactly one user profile directory".into()),
        };
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    tauri::Builder::default()
        .manage(script::dialog::Dialogs::default())
        .register_uri_scheme_protocol(script::dialog::SCHEME, |_, request| script::dialog::assets(request))
        .invoke_handler(tauri::generate_handler![script::dialog::finish_script_dialog])
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if arguments.iter().skip(1).any(|argument| argument == INSTALLER_EXIT_ARGUMENT) {
                quit(app);
            }
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if std::env::args_os().skip(1).any(|argument| argument == INSTALLER_EXIT_ARGUMENT) {
                app.handle().exit(0);
                return Ok(());
            }
            let data = dirs::home_dir().ok_or("Unable to locate home directory")?.join(DATA_DIRECTORY);
            let scripts = data.join(SCRIPTS_DIRECTORY);
            let preferences_path = data.join("settings.json");
            initialize_scripts(&scripts, &preferences_path)?;
            let preferences = if preferences_path.exists() {
                let preferences: Preferences = serde_json::from_slice(&fs::read(&preferences_path)?)?;
                if !["en", "zh-CN"].contains(&preferences.language.as_str()) { return Err("Unsupported saved language".into()); }
                preferences
            } else { Preferences { language: "zh-CN".into() } };
            app.manage(State {
                scheduler: script::scheduler::Scheduler::open(&data),
                storage: script::storage::Storage::default(),
                data,
                preferences: Mutex::new(preferences.clone()),
                running: Mutex::new(HashSet::new()),
                children: Mutex::new(Vec::new()),
                scripts: Mutex::new(HashMap::new()),
                #[cfg(windows)]
                tray_menu: Mutex::new(None),
                #[cfg(windows)]
                tray_click: Mutex::new(None),
            });
            if !preferences_path.exists() {
                save_preferences(&app.state::<State>(), &preferences)
                    .map_err(|error| -> Box<dyn std::error::Error> { error })?;
            }
            let tray_builder = TrayIconBuilder::with_id(TRAY_ID)
                .icon(tauri::image::Image::from_bytes(include_bytes!("../generated/icons/icon.ico"))?)
                .tooltip("Nookits").show_menu_on_left_click(!cfg!(windows));
            #[cfg(windows)]
            let tray_builder = tray_builder.on_tray_icon_event(|tray, event| {
                if let Err(error) = tray::menu::show_on_click(tray, event) {
                    eprintln!("{error}");
                }
            });
            let _tray = tray_builder
                .on_menu_event(|app, event| {
                    if let Err(error) = handle_menu(app, event.id.as_ref()) {
                        if let Ok(mut log) = OpenOptions::new().create(true).append(true).open(app.state::<State>().data.join(RUNTIME_LOG)) {
                            let _ = write_log(&mut log, &error.to_string());
                        }
                        eprintln!("{error}"); message(app, "error"); let _ = refresh(app);
                    }
                }).build(app)?;
            #[cfg(windows)]
            _tray.with_inner_tray_icon(|tray| tray.set_show_menu_on_right_click(false))?;
            refresh(app.handle())
                .map_err(|error| -> Box<dyn std::error::Error> { error })?;
            let handle = app.handle().clone();
            let (sender, receiver) = std::sync::mpsc::channel();
            let watched_scripts = scripts.clone();
            let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return; };
                if event.need_rescan()
                    || (!event.kind.is_access()
                        && (event.paths.is_empty()
                            || event.paths.iter().any(|path| {
                                path.strip_prefix(&watched_scripts).is_ok_and(|relative| {
                                    relative.components().count() <= MAX_SCRIPT_DIRECTORY_DEPTH + 1
                                })
                            })))
                {
                    let _ = sender.send(());
                }
            })?;
            watcher.watch(&scripts, notify::RecursiveMode::Recursive)?;
            let scheduler_handle = app.handle().clone();
            std::thread::spawn(move || script::scheduler::Scheduler::run(scheduler_handle));
            std::thread::spawn(move || {
                let _watcher = watcher;
                while receiver.recv().is_ok() {
                    std::thread::sleep(Duration::from_millis(250));
                    while receiver.try_recv().is_ok() {}
                    let app = handle.clone();
                    let _ = handle.run_on_main_thread(move || { if let Err(error) = refresh(&app) { eprintln!("{error}"); } });
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Unable to start Nookits")
        .run(|_, event| {
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                api.prevent_exit();
            }
        });
}
