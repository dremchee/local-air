//! Profile validation and commits shared by the LCD and web editors.
pub(crate) mod cloud;
pub mod report;
pub mod settings;
pub mod status;

use crate::{app::App, locale::Key, mqtt_settings::View, nav::Page, screen::Mode, system::Power};
use mqtt_profile::{Committed, Profile};
use std::{io, path::Path};

/// The current broker editor, publication status and pending profile revision.
#[derive(Default)]
pub struct Mqtt {
    pub status: status::Status,
    pub refresh: bool,
    pub report: report::Report,
    pub cli: bool,
    pub broker: crate::mqtt_settings::Editor,
    pub revision: Option<u64>,
    pub(crate) pending_revision: Option<u64>,
    pub(crate) unsynced_revision: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveError {
    InvalidAuth,
    Invalid,
    Conflict,
    Storage,
}

pub(crate) fn validate(profile: &Profile) -> Result<(), SaveError> {
    if !profile.valid_auth() {
        return Err(SaveError::InvalidAuth);
    }
    if !profile.valid()
        || (profile.enabled && profile.host.is_loopback() && matches!(profile.port, 8787 | 18787))
    {
        return Err(SaveError::Invalid);
    }
    Ok(())
}

impl Mqtt {
    /// Both editors work from a saved profile. Publish a new revision only
    /// after checking that the original still matches the file.
    pub(crate) fn save_profile(
        &mut self,
        dir: &Path,
        original: &Profile,
        mut draft: Profile,
        save: impl FnOnce(&Profile, &Path, &Profile) -> io::Result<Committed>,
    ) -> Result<(Profile, bool), SaveError> {
        if self.cli || Profile::load(dir).map_err(|_| SaveError::Storage)? != *original {
            return Err(SaveError::Conflict);
        }
        validate(&draft)?;
        if draft == *original {
            let synced =
                self.unsynced_revision != Some(draft.revision) || self.confirm_profile(dir, &draft);
            return Ok((draft, synced));
        }
        draft.revision = original
            .revision
            .checked_add(1)
            .ok_or(SaveError::Conflict)?;
        let committed = save(&draft, dir, original).map_err(|_| SaveError::Storage)?;
        let synced = committed.directory_sync.is_ok();
        self.unsynced_revision = (!synced).then_some(draft.revision);
        self.pending_revision = Some(draft.revision);
        self.status = Default::default();
        self.report = Default::default();
        self.refresh = true;
        Ok((draft, synced))
    }

    /// A rename already published this revision. Flush the directory alone
    /// so the publisher keeps its pinned file and any current report token.
    pub(crate) fn confirm_profile(&mut self, dir: &Path, profile: &Profile) -> bool {
        if self.unsynced_revision != Some(profile.revision) || profile.confirm_saved(dir).is_err() {
            return false;
        }
        self.unsynced_revision = None;
        true
    }
}

impl App {
    // Only the supervised display invokes this function with the device path.
    pub fn broker_io(&mut self, dir: &Path) -> bool {
        self.broker_io_with(dir, Profile::save_if_unchanged)
    }

    pub(crate) fn broker_io_with(
        &mut self,
        dir: &Path,
        save: impl FnOnce(&Profile, &Path, &Profile) -> std::io::Result<mqtt_profile::Committed>,
    ) -> bool {
        let touching = self.touching();
        let e = &mut self.connectivity.mqtt.broker;
        if !matches!(self.navigation.page, Page::Broker(_)) {
            return false;
        }
        if self.screen.mode != Mode::Active || self.power != Power::Closed {
            e.keyboard.reveal = false;
            e.commit = false;
            return false;
        }
        if std::mem::take(&mut e.load) {
            match Profile::load(dir) {
                Ok(p) => self.load_broker_profile(p),
                Err(_) => e.failed = true,
            }
            return true;
        }
        if !std::mem::take(&mut e.commit) {
            return false;
        }
        self.reply_page(Page::Broker(View::Main), true);
        let e = &mut self.connectivity.mqtt.broker;
        if touching || e.failed {
            e.message = Some(Key::MqttApplyError);
            return true;
        }
        let original = e.original.clone();
        let draft = e.draft.clone();
        match self
            .connectivity
            .mqtt
            .save_profile(dir, &original, draft, save)
        {
            Ok((profile, synced)) => {
                self.connectivity.mqtt.broker.original = profile.clone();
                self.connectivity.mqtt.broker.draft = profile;
                self.connectivity.mqtt.broker.message = synced.then_some(Key::SettingsSaved);
            }
            Err(_) => self.connectivity.mqtt.broker.message = Some(Key::MqttApplyError),
        }
        true
    }
}
