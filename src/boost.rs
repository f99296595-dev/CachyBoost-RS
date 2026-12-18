//! Only a user-approved, reversible TuneD transition may pass this boundary.
use crate::config::Lang;
use crate::integrations::TunedProfile as Profile;
use crate::telemetry::TelemetryFrame;

pub fn suggestion(f: &TelemetryFrame, lang: Lang) -> (Profile, &'static str) {
    if f.cpu.temp_c.is_some_and(|t| t >= 85.) || f.gpu.temp_c.is_some_and(|t| t >= 85.) {
        (
            Profile::Balanced,
            lang.tr(
                "High temperature · avoid extra boost",
                "Нагрев · ограничьте дополнительную нагрузку",
            ),
        )
    } else if f.power.status.eq_ignore_ascii_case("discharging") {
        (
            Profile::PowerSaver,
            lang.tr("Running on battery", "Работа от аккумулятора"),
        )
    } else if f.gpu.load_pct.is_some_and(|x| x >= 70.) {
        (
            Profile::Gaming,
            lang.tr("High GPU load", "Высокая нагрузка на GPU"),
        )
    } else if f.cpu.total_load >= 70. {
        (
            Profile::Performance,
            lang.tr("High CPU load", "Высокая нагрузка на CPU"),
        )
    } else {
        (
            Profile::Balanced,
            lang.tr("Mixed load", "Смешанная нагрузка"),
        )
    }
}

pub fn reason(p: Profile, l: Lang) -> &'static str {
    match p {
        Profile::PowerSaver => l.tr("Eco · prefer battery life", "Eco · экономия заряда"),
        Profile::Balanced => l.tr("Balance heat and speed", "Баланс нагрева и скорости"),
        Profile::Performance => l.tr(
            "Favor throughput · higher power",
            "Пропускная способность · выше расход",
        ),
        Profile::Gaming => l.tr(
            "Favor low latency · higher power",
            "Низкие задержки · выше расход",
        ),
    }
}

#[cfg(unix)]
pub mod linux {
    use super::Profile;
    use crate::security::{config_base_dir, ensure_private_dir, write_private_file_atomic};
    use std::{
        fs,
        os::fd::AsRawFd,
        os::unix::fs::OpenOptionsExt,
        path::{Path, PathBuf},
    };

    pub fn lock(name: &str) -> Result<fs::File, String> {
        let dir = config_base_dir().join("cachyboost-rs");
        ensure_private_dir(&dir)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.join(name))
            .map_err(|e| e.to_string())?;
        // The fd remains open for the full lifetime of the transaction.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err("CachyBoost: another operation is active".into());
        }
        Ok(file)
    }
    pub fn journal() -> PathBuf {
        config_base_dir().join("cachyboost-rs/restore-tuned.json")
    }
    fn known(name: &str) -> Result<Profile, String> {
        Profile::ALL
            .into_iter()
            .find(|p| p.tuned_name() == name)
            .ok_or_else(|| "TuneD: unsupported profile".into())
    }
    pub fn installed(p: Profile) -> bool {
        [
            "/etc/tuned/profiles",
            "/usr/lib/tuned/profiles",
            "/etc/tuned",
            "/usr/lib/tuned",
        ]
        .iter()
        .any(|dir| {
            Path::new(dir)
                .join(p.tuned_name())
                .join("tuned.conf")
                .is_file()
        })
    }
    fn current() -> Result<Profile, String> {
        if crate::sysfs::read_text_once("/etc/tuned/profile_mode").as_deref() != Some("manual") {
            return Err("TuneD: manual profiles only".into());
        }
        known(&crate::sysfs::read_text_once("/etc/tuned/active_profile").unwrap_or_default())
    }
    fn set(p: Profile) -> Result<(), String> {
        crate::integrations::apply_tuned_profile(p)?;
        if current()? != p {
            return Err("TuneD: verification failed".into());
        }
        Ok(())
    }
    fn plan(
        file: &Path,
        active: Profile,
        target: Option<Profile>,
    ) -> Result<Option<Profile>, String> {
        match target {
            Some(p) if p == active => Ok(None),
            Some(p) => {
                if file.try_exists().map_err(|e| e.to_string())? {
                    return Err("TuneD: restore the previous change first".into());
                }
                let bytes = serde_json::to_vec(&[active.tuned_name(), p.tuned_name()])
                    .map_err(|e| e.to_string())?;
                write_private_file_atomic(file, &bytes)?;
                Ok(Some(p))
            }
            None => {
                let meta = fs::symlink_metadata(file).map_err(|e| e.to_string())?;
                if !meta.is_file() || meta.len() > 256 {
                    return Err("Invalid TuneD journal".into());
                }
                let [old, expected]: [String; 2] =
                    serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let old = known(&old)?;
                if old == active {
                    return Ok(None);
                }
                if known(&expected)? != active {
                    return Err("TuneD changed externally. Restore skipped.".into());
                }
                Ok(Some(old))
            }
        }
    }

    pub struct Change {
        _lock: fs::File,
        changed: bool,
    }
    impl Change {
        pub fn begin(target: Option<Profile>) -> Result<Self, String> {
            let guard = lock("tuned.lock")?;
            if !crate::integrations::is_service_active("tuned") {
                return Err("TuneD unavailable".into());
            }
            let before = current()?;
            if !installed(before) || target.is_some_and(|p| !installed(p)) {
                return Err("TuneD: profile unavailable".into());
            }
            let file = journal();
            let next = plan(&file, before, target)?;
            if let Some(p) = next {
                if !installed(p) || current()? != before {
                    return Err("TuneD: profile changed or missing".into());
                }
                set(p)?;
            }
            if target.is_none() {
                fs::remove_file(file).map_err(|e| e.to_string())?
            }
            Ok(Self {
                _lock: guard,
                changed: next.is_some() && target.is_some(),
            })
        }
        pub fn restore(self) -> Result<(), String> {
            if !self.changed {
                return Ok(());
            }
            let file = journal();
            let active = current()?;
            if let Some(p) = plan(&file, active, None)? {
                if !installed(p) || current()? != active {
                    return Err("TuneD: restore unavailable".into());
                }
                set(p)?;
            }
            fs::remove_file(file).map_err(|e| e.to_string())
        }
    }
    #[test]
    fn journal_refuses_conflicts_and_recovers_after_restart() {
        let path = std::env::temp_dir().join(format!("boost-{}-journal.json", std::process::id()));
        use Profile::*;
        assert_eq!(plan(&path, Balanced, Some(Gaming)).unwrap(), Some(Gaming));
        assert!(plan(&path, Gaming, Some(Performance)).is_err());
        assert!(plan(&path, PowerSaver, None).is_err());
        assert_eq!(plan(&path, Gaming, None).unwrap(), Some(Balanced));
        assert_eq!(plan(&path, Balanced, None).unwrap(), None);
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn battery_and_heat_take_priority_over_load() {
    let mut f = TelemetryFrame::default();
    f.cpu.total_load = 91.;
    assert_eq!(suggestion(&f, Lang::Ru).0, Profile::Performance);
    f.power.status = "Discharging".into();
    assert_eq!(suggestion(&f, Lang::Ru).0, Profile::PowerSaver);
    f.cpu.temp_c = Some(90.);
    assert_eq!(suggestion(&f, Lang::Ru).0, Profile::Balanced);
}
