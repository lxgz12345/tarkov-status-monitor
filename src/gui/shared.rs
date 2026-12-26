use chrono::Local;
use gpui_kit::Rgba;

use super::theme::PALETTE;
use crate::notify::ChannelOutcome;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
}

impl Notice {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            text: text.into(),
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Success,
            text: text.into(),
        }
    }

    pub fn warning(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Warning,
            text: text.into(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            text: text.into(),
        }
    }
}

impl NoticeKind {
    pub fn colors(self) -> (Rgba, Rgba, Rgba) {
        match self {
            Self::Info => (PALETTE.info, PALETTE.info_soft, PALETTE.info_border),
            Self::Success => (
                PALETTE.success,
                PALETTE.success_soft,
                PALETTE.success_border,
            ),
            Self::Warning => (PALETTE.accent, PALETTE.accent_soft, PALETTE.accent_border),
            Self::Error => (PALETTE.danger, PALETTE.danger_soft, PALETTE.danger_border),
        }
    }
}

#[derive(Clone)]
pub struct ReminderReport {
    pub title: String,
    pub at: String,
    pub elapsed_ms: u128,
    pub outcomes: Vec<ChannelOutcome>,
}

impl ReminderReport {
    pub fn from_outcomes(title: &str, elapsed_ms: u128, outcomes: Vec<ChannelOutcome>) -> Self {
        Self {
            title: title.to_string(),
            at: Local::now().format("%H:%M:%S").to_string(),
            elapsed_ms,
            outcomes,
        }
    }

    pub fn successes(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.result.is_ok())
            .count()
    }

    pub fn failures(&self) -> usize {
        self.outcomes.len() - self.successes()
    }
}

pub fn excerpt(text: &str, max_chars: usize) -> String {
    let mut result = String::new();
    for (index, character) in text.chars().enumerate() {
        if index >= max_chars {
            result.push('…');
            break;
        }
        result.push(if character.is_control() {
            ' '
        } else {
            character
        });
    }
    result
}
