use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Condvar, Mutex},
    time::Duration,
};

use chrono::{DateTime, Days, FixedOffset, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "cronThreads.json";
const MAX_INTERVAL: u64 = 365 * 24 * 60 * 60 * 1_000;
const RETRY_DELAY: Duration = Duration::from_secs(5);
const CLOCK_CHECK: Duration = Duration::from_secs(60);

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
enum Rule {
    Once { at: DateTime<Utc> },
    Daily { time: NaiveTime, #[serde(default)] utc_offset_minutes: i32 },
    RandomInterval { min_ms: u64, max_ms: u64 },
}

impl Rule {
    fn validate(&self) -> crate::Result<()> {
        match self {
            Self::Daily { utc_offset_minutes, .. } if !(-1439..=1439).contains(utc_offset_minutes) => {
                Err("Invalid daily UTC offset.".into())
            }
            Self::RandomInterval { min_ms, max_ms } if *min_ms < 1_000 || min_ms > max_ms || *max_ms > MAX_INTERVAL => {
                Err("Random intervals must be between 1 second and 365 days.".into())
            }
            _ => Ok(()),
        }
    }

    fn next(&self, now: DateTime<Utc>) -> crate::Result<DateTime<Utc>> {
        match self {
            Self::Once { at } => Ok(*at),
            Self::Daily { time, utc_offset_minutes } => {
                let offset = utc_offset_minutes.checked_mul(60).and_then(FixedOffset::east_opt)
                    .ok_or("Invalid daily UTC offset.")?;
                let date = now.with_timezone(&offset).date_naive();
                let today = offset.from_local_datetime(&date.and_time(*time)).single()
                    .ok_or("Invalid daily schedule time.")?;
                if today > now {
                    return Ok(today.with_timezone(&Utc));
                }
                let tomorrow = date.checked_add_days(Days::new(1)).ok_or("Daily schedule overflow.")?;
                Ok(offset.from_local_datetime(&tomorrow.and_time(*time)).single()
                    .ok_or("Invalid daily schedule time.")?.with_timezone(&Utc))
            }
            Self::RandomInterval { min_ms, max_ms } => {
                let delay = fastrand::u64(*min_ms..=*max_ms);
                now.checked_add_signed(chrono::TimeDelta::milliseconds(delay as i64))
                    .ok_or_else(|| "Random schedule overflow.".into())
            }
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Registration {
    pub(crate) id: String,
    handler: String,
    #[serde(default)]
    payload: Value,
    rule: Rule,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    script: String,
    registration: Registration,
    next_run_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Trigger {
    pub(crate) id: String,
    handler: String,
    payload: Value,
    scheduled_at: DateTime<Utc>,
}

#[derive(Default)]
struct Registry {
    entries: Vec<Entry>,
    inflight: HashSet<(String, String)>,
    error: Option<String>,
    stopping: bool,
}

pub(crate) struct Scheduler {
    path: PathBuf,
    registry: Mutex<Registry>,
    changed: Condvar,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
    })
}

impl Scheduler {
    pub(crate) fn open(data: &Path) -> Self {
        let path = data.join(FILE_NAME);
        let mut registry = Registry::default();
        match Self::load(&path) {
            Ok(entries) => registry.entries = entries,
            Err(error) => {
                let error = format!("Unable to load {FILE_NAME}: {error}");
                crate::runtime_log(data, &error);
                registry.error = Some(error);
            }
        }
        Self { path, registry: Mutex::new(registry), changed: Condvar::new() }
    }

    fn load(path: &Path) -> crate::Result<Vec<Entry>> {
        let mut entries: Vec<Entry> = super::read_json(path)?;
        let now = Utc::now();
        let mut keys = HashSet::new();
        let mut changed = false;
        for entry in &mut entries {
            Self::validate(&entry.script, &entry.registration)?;
            if !keys.insert((entry.script.clone(), entry.registration.id.clone())) {
                return Err("Duplicate schedule registration.".into());
            }
            match &entry.registration.rule {
                Rule::Daily { .. } if entry.next_run_at.is_none_or(|at| at <= now) => {
                    entry.next_run_at = Some(entry.registration.rule.next(now)?);
                    changed = true;
                }
                Rule::RandomInterval { .. } if entry.next_run_at.is_none() => {
                    entry.next_run_at = Some(entry.registration.rule.next(now)?);
                    changed = true;
                }
                Rule::Once { .. } if entry.next_run_at.is_none() => return Err("Missing one-time due date.".into()),
                _ => {}
            }
        }
        if changed {
            super::write_json(path, &entries)?;
        }
        Ok(entries)
    }

    fn validate(script: &str, registration: &Registration) -> crate::Result<()> {
        if !super::valid_script_id(script) || !valid_id(&registration.id) || !valid_id(&registration.handler) {
            return Err("Invalid script path, schedule ID, or handler name.".into());
        }
        registration.rule.validate()
    }

    fn check(registry: &Registry) -> crate::Result<()> {
        if let Some(error) = &registry.error {
            return Err(error.clone().into());
        }
        if registry.stopping {
            return Err("Nookits is shutting down.".into());
        }
        Ok(())
    }

    pub(crate) fn register(&self, script: &str, registration: Registration) -> crate::Result<String> {
        Self::validate(script, &registration)?;
        let mut registry = self.registry.lock().unwrap();
        Self::check(&registry)?;
        let id = registration.id.clone();
        let next_run_at = Some(registration.rule.next(Utc::now())?);
        let mut entries = registry.entries.clone();
        entries.retain(|entry| entry.script != script || entry.registration.id != id);
        entries.push(Entry { script: script.into(), registration, next_run_at });
        super::write_json(&self.path, &entries)?;
        registry.entries = entries;
        self.changed.notify_one();
        Ok(id)
    }

    pub(crate) fn list(&self, script: &str) -> crate::Result<Value> {
        let registry = self.registry.lock().unwrap();
        Self::check(&registry)?;
        let entries = registry.entries.iter().filter(|entry| entry.script == script).map(|entry| {
            let mut value = serde_json::to_value(&entry.registration)?;
            value["nextRunAt"] = serde_json::to_value(entry.next_run_at)?;
            Ok(value)
        }).collect::<serde_json::Result<Vec<_>>>()?;
        Ok(Value::Array(entries))
    }

    pub(crate) fn menu_entries(&self) -> Vec<(String, String)> {
        let registry = self.registry.lock().unwrap();
        let mut entries: Vec<_> = registry.entries.iter().map(|entry| {
            (entry.script.clone(), entry.registration.id.clone())
        }).collect();
        entries.sort();
        entries
    }

    pub(crate) fn remove(&self, script: &str, id: &str) -> crate::Result<bool> {
        let mut registry = self.registry.lock().unwrap();
        Self::check(&registry)?;
        let Some(index) = registry.entries.iter().position(|entry| {
            entry.script == script && entry.registration.id == id
        }) else { return Ok(false); };
        let mut entries = registry.entries.clone();
        entries.remove(index);
        super::write_json(&self.path, &entries)?;
        registry.entries = entries;
        self.changed.notify_one();
        Ok(true)
    }

    pub(crate) fn execution_finished(&self, running: &Mutex<HashSet<String>>, script: String, trigger: Option<Trigger>) {
        let mut registry = self.registry.lock().unwrap();
        running.lock().unwrap().remove(&script);
        if let Some(trigger) = trigger {
            registry.inflight.remove(&(script, trigger.id));
        }
        self.changed.notify_one();
    }

    pub(crate) fn stop(&self) {
        self.registry.lock().unwrap().stopping = true;
        self.changed.notify_one();
    }

    pub(crate) fn run_manual(&self, app: &AppHandle, path: PathBuf) -> crate::Result<bool> {
        let registry = self.registry.lock().unwrap();
        if registry.stopping {
            return Err("Nookits is shutting down.".into());
        }
        crate::run_script(app, path, None)
    }

    pub(crate) fn run(app: AppHandle) {
        let state = app.state::<crate::State>();
        let scheduler = &state.scheduler;
        let mut registry = scheduler.registry.lock().unwrap();
        while !registry.stopping && registry.error.is_none() {
            let now = Utc::now();
            match scheduler.tick(&app, &state, &mut registry, now) {
                Ok(Some(Duration::ZERO)) => {}
                Ok(Some(delay)) => registry = scheduler.changed.wait_timeout(registry, delay).unwrap().0,
                Ok(None) => registry = scheduler.changed.wait(registry).unwrap(),
                Err(error) => {
                    crate::runtime_log(&state.data, &format!("Scheduler: {error}"));
                    registry = scheduler.changed.wait_timeout(registry, RETRY_DELAY).unwrap().0;
                }
            }
        }
    }

    fn tick(&self, app: &AppHandle, state: &crate::State, registry: &mut Registry, now: DateTime<Utc>) -> crate::Result<Option<Duration>> {
        let running = state.running.lock().unwrap();
        let mut next_delay = None;
        let ready = registry.entries.iter().position(|entry| {
            match entry.next_run_at {
                None => !registry.inflight.contains(&(entry.script.clone(), entry.registration.id.clone())),
                Some(at) if at <= now => !running.contains(&entry.script),
                Some(at) => {
                    let delay = (at - now).to_std().unwrap_or_default().min(CLOCK_CHECK);
                    next_delay = Some(next_delay.map_or(delay, |previous: Duration| previous.min(delay)));
                    false
                }
            }
        });
        drop(running);
        let Some(index) = ready else { return Ok(next_delay); };
        let entry = registry.entries[index].clone();
        let mut entries = registry.entries.clone();
        let consumed = matches!(entry.registration.rule, Rule::Once { .. });
        match (&entry.registration.rule, entry.next_run_at) {
            (Rule::Once { .. }, _) => { entries.remove(index); }
            (Rule::RandomInterval { .. }, Some(_)) => entries[index].next_run_at = None,
            _ => entries[index].next_run_at = Some(entry.registration.rule.next(now)?),
        }
        super::write_json(&self.path, &entries)?;
        registry.entries = entries;
        if let Some(scheduled_at) = entry.next_run_at {
            let trigger = Trigger {
                id: entry.registration.id.clone(), handler: entry.registration.handler,
                payload: entry.registration.payload, scheduled_at,
            };
            let path = state.data.join(crate::SCRIPTS_DIRECTORY).join(&entry.script);
            match crate::run_script(app, path, Some((entry.script.clone(), trigger))) {
                Ok(true) => { registry.inflight.insert((entry.script, entry.registration.id)); }
                Ok(false) => return Err("Scheduled script was busy at launch.".into()),
                Err(error) => crate::runtime_log(&state.data, &format!("Unable to start schedule {}/{}: {error}", entry.script, entry.registration.id)),
            }
        }
        if consumed {
            crate::refresh_later(app);
        }
        Ok(Some(Duration::ZERO))
    }
}
