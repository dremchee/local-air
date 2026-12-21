//! Archive graphs of the open history page.
use crate::{app::App, history::Series};

impl App {
    pub fn clear_history(&mut self) {
        self.history.series = [None, None];
        self.history.series_session = self.history.session();
    }

    pub fn clear_history_window(&mut self) {
        self.history.series[self.history.window as usize] = None;
    }

    pub(crate) fn visible_series(&self) -> Option<&Series> {
        if self.history.series_session != self.history.session() {
            return None;
        }
        self.history.series[self.history.window as usize]
            .as_ref()
            .filter(|s| {
                s.metric == self.history_metric()
                    && s.window == self.history.window
                    && s.legacy_offsets
                        .is_none_or(|o| o == self.screen.prefs.offsets)
            })
    }
}
