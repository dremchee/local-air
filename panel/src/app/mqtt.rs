//! Profile validation and commits shared by the LCD and web editors.
pub mod report;
pub mod status;

use crate::{
    locale::Key,
    mqtt_settings::View,
    nav::{Navigation, Page},
    screen::Mode,
    system::Power,
};
use mqtt_profile::{Committed, Profile};
use std::{io, path::Path};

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

impl Navigation {
    /// Both editors work from a saved profile. Publish a new revision only
    /// after checking that the original still matches the file.
    pub(crate) fn save_mqtt_profile(
        &mut self,
        dir: &Path,
        original: &Profile,
        mut draft: Profile,
        save: impl FnOnce(&Profile, &Path, &Profile) -> io::Result<Committed>,
    ) -> Result<(Profile, bool), SaveError> {
        if self.mqtt_cli || Profile::load(dir).map_err(|_| SaveError::Storage)? != *original {
            return Err(SaveError::Conflict);
        }
        validate(&draft)?;
        if draft == *original {
            let synced = self.mqtt_unsynced_revision != Some(draft.revision)
                || self.confirm_mqtt_profile(dir, &draft);
            return Ok((draft, synced));
        }
        draft.revision = original
            .revision
            .checked_add(1)
            .ok_or(SaveError::Conflict)?;
        let committed = save(&draft, dir, original).map_err(|_| SaveError::Storage)?;
        let synced = committed.directory_sync.is_ok();
        self.mqtt_unsynced_revision = (!synced).then_some(draft.revision);
        self.mqtt_pending_revision = Some(draft.revision);
        self.mqtt = Default::default();
        self.mqtt_report = Default::default();
        self.mqtt_refresh = true;
        Ok((draft, synced))
    }

    /// A rename already published this revision. Flush the directory alone
    /// so the publisher keeps its pinned file and any current report token.
    pub(crate) fn confirm_mqtt_profile(&mut self, dir: &Path, profile: &Profile) -> bool {
        if self.mqtt_unsynced_revision != Some(profile.revision)
            || profile.confirm_saved(dir).is_err()
        {
            return false;
        }
        self.mqtt_unsynced_revision = None;
        true
    }
}

impl Navigation {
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
        let e = &mut self.broker;
        if !matches!(self.page, Page::Broker(_)) {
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
        let e = &mut self.broker;
        if touching || e.failed {
            e.message = Some(Key::MqttApplyError);
            return true;
        }
        let original = e.original.clone();
        let draft = e.draft.clone();
        match self.save_mqtt_profile(dir, &original, draft, save) {
            Ok((profile, synced)) => {
                self.broker.original = profile.clone();
                self.broker.draft = profile;
                self.broker.message = synced.then_some(Key::SettingsSaved);
            }
            Err(_) => self.broker.message = Some(Key::MqttApplyError),
        }
        true
    }
}
