//! Coalesce profile edits on the desktop timer. At most one write runs at a time.
use sharecraft::{
    diagnostics::{self, Event, Operation},
    state::Settings,
};
use std::{
    io,
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct ProfileSave {
    due: Option<Instant>,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl ProfileSave {
    pub fn changed(&mut self, now: Instant) {
        self.due = Some(now + Duration::from_millis(350));
    }

    fn finish(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| io::Error::other("profile writer stopped"))??;
        }
        Ok(())
    }

    pub fn poll(&mut self, now: Instant, settings: &Settings, path: &Path) -> io::Result<()> {
        if self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
            return Ok(());
        }
        self.finish()?;
        if self.due.is_some_and(|deadline| now >= deadline) {
            let snapshot = settings.clone();
            let path = path.to_owned();
            self.due = None;
            self.worker = Some(
                thread::Builder::new()
                    .name("profile-save".into())
                    .spawn(move || {
                        snapshot.save(&path)?;
                        diagnostics::record(Event::SettingsSaved);
                        Ok(())
                    })?,
            );
        }
        Ok(())
    }

    // A full settings transaction must never be overwritten by an older profile snapshot.
    pub fn flush(&mut self, settings: &Settings, path: &Path) -> io::Result<()> {
        let previous = self.finish();
        if self.due.take().is_some() {
            settings.save(path)?;
            diagnostics::record(Event::SettingsSaved);
            return Ok(());
        }
        previous
    }
}

impl super::Runtime {
    pub fn poll_profile(&mut self) -> io::Result<()> {
        self.profile_save
            .poll(Instant::now(), &self.settings, &self.settings_path)
    }
    pub fn edit_name(&mut self, name: &str) -> io::Result<()> {
        self.manager.set_device_name(name)?;
        if let Some(r) = &self._responder {
            r.update_advertisement(name, self.listen.port())?;
        }
        self.settings.device_name = name.to_owned();
        self.profile_save.changed(Instant::now());
        Ok(())
    }

    pub fn flush_profile(&mut self) -> io::Result<()> {
        self.profile_save
            .flush(&self.settings, &self.settings_path)
            .inspect_err(|e| diagnostics::failure(Operation::SaveSettings, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_and_orders_writes_on_exit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::default();
        let mut save = ProfileSave::default();
        let now = Instant::now();
        save.changed(now);
        save.changed(now + Duration::from_millis(200));
        save.poll(now + Duration::from_millis(400), &settings, &path)
            .unwrap();
        assert!(!path.exists() && save.worker.is_none());
        save.poll(now + Duration::from_secs(1), &settings, &path).unwrap();
        assert!(save.worker.is_some());
        settings.device_name = "Newest".into();
        save.changed(now);
        save.flush(&settings, &path).unwrap();
        assert_eq!(Settings::load(&path).unwrap().device_name, "Newest");
        save.changed(now);
        save.poll(now + Duration::from_secs(1), &settings, dir.path())
            .unwrap();
        assert!(save.flush(&settings, dir.path()).is_err());
    }
}
