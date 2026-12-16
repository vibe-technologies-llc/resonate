use gpui::Task;

pub(crate) struct Gathering {
    reading: Task<()>,
}

impl Default for Gathering {
    fn default() -> Self {
        Self {
            reading: Task::ready(()),
        }
    }
}

impl Gathering {
    pub(super) fn reads(&mut self, reading: Task<()>) {
        self.reading = reading;
    }
}
