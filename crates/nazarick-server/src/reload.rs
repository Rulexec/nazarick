//! The reload of the config: the daemon reads its config file again while it runs
//! (`nazarick-ctl reload`).
//!
//! The route is `POST /v1/admin/reload`, with the admin token ([`crate::admin`]). The daemon
//! does not watch its file: the command is the only trigger of a reload.
//!
//! A reload in this order:
//!
//! 1. [`Config::load`] on the path of the start. A bad file changes nothing: the error of the
//!    load goes up.
//! 2. The keys of the start ([`nazarick_core::config::START_KEYS`]) keep their value of the
//!    start: the daemon opened these values when it started.
//! 3. [`UseCases::apply_config`]: the build of the schema, the check of the values in use, and
//!    the replacement of the config in effect, in one transaction of the store. A file that
//!    removes a value in use changes nothing: the error is `conflict` with the list.
//! 4. The level of the log changes with the handle of the subscriber.
//! 5. The report: the keys that the reload applied, and the keys of the start that changed in
//!    the file and need a restart of the daemon.

use std::path::PathBuf;
use std::sync::Arc;

use nazarick_app::dto::ReloadReport;
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{self, Config, ConfigChange};
use nazarick_core::error::{Error, Result};

use crate::daemon::LogLevelHandle;

/// Reads the config file of the daemon again and applies the new values.
pub struct ConfigReload {
    /// The use cases: they get the new config in effect.
    app: Arc<UseCases>,
    /// The path of the config file that the daemon read at its start.
    path: PathBuf,
    /// The config of the start. The keys of the start keep its values.
    start: Config,
    /// The handle of the level of the log. `None` when the daemon has no handle: then
    /// `log.level` does not change, and the report puts the key in the list `restart`.
    log_level: Option<LogLevelHandle>,
}

impl ConfigReload {
    /// Makes the reload for the daemon that started from the file `path` with the config
    /// `start`.
    pub fn new(
        app: Arc<UseCases>,
        path: PathBuf,
        start: Config,
        log_level: Option<LogLevelHandle>,
    ) -> ConfigReload {
        ConfigReload {
            app,
            path,
            start,
            log_level,
        }
    }

    /// Reads the config file again. The function blocks: it reads a file and takes the lock
    /// of the store.
    pub fn reload(&self) -> Result<ReloadReport> {
        let path = self.path.display().to_string();
        let file = match Config::load(&self.path) {
            Ok(file) => file,
            Err(error) => {
                refused(&path, &error);
                return Err(error);
            }
        };

        let level_in_effect = self.app.current().config.log.level.clone();
        let mut config = file.clone().with_start_keys_of(&self.start);
        if self.log_level.is_none() {
            // The daemon cannot change its level: the key stays at the value in effect.
            config.log.level = level_in_effect.clone();
        }
        let applied_now = config.clone();
        let previous = match self.app.apply_config(config) {
            Ok(previous) => previous,
            Err(error) => {
                refused(&path, &error);
                return Err(error);
            }
        };

        // The two configs have the same keys of the start: only the keys that the reload
        // applied are in the list `changed`.
        let changed = previous.config.changes(&applied_now);
        let mut restart: Vec<ConfigChange> = self
            .start
            .changes(&file)
            .into_iter()
            .filter(|change| config::is_start_key(&change.key))
            .collect();
        if file.log.level != level_in_effect {
            match &self.log_level {
                Some(handle) => {
                    // The line of the reload is written before the level changes: `log_reload`
                    // says why.
                    log_reload(&path, &changed, &restart);
                    handle.set(&file.log.level).map_err(Error::internal)?;
                    return Ok(ReloadReport {
                        path,
                        changed,
                        restart,
                    });
                }
                None => restart.push(ConfigChange {
                    key: "log.level".to_string(),
                    old: Some(format!("{level_in_effect:?}")),
                    new: Some(format!("{:?}", file.log.level)),
                }),
            }
        }
        log_reload(&path, &changed, &restart);
        Ok(ReloadReport {
            path,
            changed,
            restart,
        })
    }
}

/// The keys of a list of changes.
fn keys(list: &[ConfigChange]) -> Vec<&str> {
    list.iter().map(|change| change.key.as_str()).collect()
}

/// Writes the line of the log of a reload that applies.
///
/// When the reload changes the level of the log, the line comes before the call of
/// [`LogLevelHandle::set`]: the filter in effect at that moment is stable. The filter that
/// `set` installs is in effect a moment after the call, on the thread of the next event, thus
/// a line after the call passes or is lost at random. At a level that stops `info`, the line
/// is a `warn`: a reload that raises the level writes its line too.
fn log_reload(path: &str, changed: &[ConfigChange], restart: &[ConfigChange]) {
    if tracing::enabled!(tracing::Level::INFO) {
        tracing::info!(
            path = %path,
            changed = ?keys(changed),
            restart = ?keys(restart),
            "nazarick-ctl reload"
        );
    } else {
        tracing::warn!(
            path = %path,
            changed = ?keys(changed),
            restart = ?keys(restart),
            "nazarick-ctl reload"
        );
    }
}

/// Writes the line of the log of a file that the daemon refuses. The route writes the line
/// of the call too.
fn refused(path: &str, error: &Error) {
    tracing::warn!(
        path,
        code = ?error.code,
        "nazarick-ctl reload is refused: {}",
        error.message
    );
}
