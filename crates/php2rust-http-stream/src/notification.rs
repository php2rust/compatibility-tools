//! The context parameter `notification`.

#[expect(
    clippy::disallowed_types,
    reason = "the context and each stream opened with it call the same callback"
)]
use std::sync::Arc;

use php2rust_value::{PhpString, Thrown};

/// `$notification_code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyCode {
    /// `STREAM_NOTIFY_CONNECT`.
    Connect = 2,
    /// `STREAM_NOTIFY_AUTH_REQUIRED`: the request has the URL's credentials.
    AuthRequired = 3,
    /// `STREAM_NOTIFY_MIME_TYPE_IS`.
    MimeTypeIs = 4,
    /// `STREAM_NOTIFY_FILE_SIZE_IS`.
    FileSizeIs = 5,
    /// `STREAM_NOTIFY_REDIRECTED`.
    Redirected = 6,
    /// `STREAM_NOTIFY_PROGRESS`.
    Progress = 7,
    /// `STREAM_NOTIFY_COMPLETED`.
    Completed = 8,
    /// `STREAM_NOTIFY_FAILURE`.
    Failure = 9,
    /// `STREAM_NOTIFY_AUTH_RESULT`.
    AuthResult = 10,
}

/// `$severity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Severity {
    /// `STREAM_NOTIFY_SEVERITY_INFO`.
    #[default]
    Info = 0,
    /// `STREAM_NOTIFY_SEVERITY_WARN`.
    Warn = 1,
    /// `STREAM_NOTIFY_SEVERITY_ERR`.
    Err = 2,
}

/// The arguments of the callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// `$notification_code`.
    pub code: NotifyCode,
    /// `$severity`.
    pub severity: Severity,
    /// `$message`.
    pub message: Option<PhpString>,
    /// `$message_code`.
    pub message_code: i64,
    /// `$bytes_transferred`.
    pub bytes_transferred: i64,
    /// `$bytes_max`.
    pub bytes_max: i64,
}

impl Notification {
    pub(crate) const fn new(code: NotifyCode) -> Self {
        Self {
            code,
            severity: Severity::Info,
            message: None,
            message_code: 0,
            bytes_transferred: 0,
            bytes_max: 0,
        }
    }

    pub(crate) fn with_message(code: NotifyCode, message: &[u8]) -> Self {
        Self {
            message: Some(message.into()),
            ..Self::new(code)
        }
    }
}

type Callback = dyn Fn(&Notification) -> Result<(), Thrown> + Send + Sync;

/// The callback. Clones are the same callback. What it throws comes out of
/// the function that was called: `fopen()`, `fread()` and so on.
#[derive(Clone)]
#[expect(
    clippy::disallowed_types,
    reason = "the context and each stream opened with it call the same callback"
)]
pub struct Notifier(Arc<Callback>);

impl Notifier {
    /// A callback that runs `callback`.
    #[expect(
        clippy::disallowed_types,
        reason = "the context and each stream opened with it call the same callback"
    )]
    pub fn new(
        callback: impl Fn(&Notification) -> Result<(), Thrown> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(callback))
    }

    pub(crate) fn call(&self, notification: &Notification) -> Result<(), Thrown> {
        (self.0)(notification)
    }
}
