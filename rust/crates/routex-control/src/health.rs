/// Last observed health of one line's connection.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineHealth {
    pub up: Option<bool>,
    pub reason: Option<String>,
    pub delay_ms: Option<f64>,
}

impl LineHealth {
    pub fn connected(&self) -> bool {
        self.up == Some(true)
    }

    pub fn mark_up(&mut self, delay_ms: Option<f64>) {
        self.up = Some(true);
        self.reason = None;
        self.delay_ms = delay_ms;
    }

    pub fn mark_down(&mut self, reason: impl Into<String>) {
        self.up = Some(false);
        self.reason = Some(reason.into());
        self.delay_ms = None;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
