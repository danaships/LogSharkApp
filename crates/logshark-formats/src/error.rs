use logshark_core::TimeBaseError;
use thiserror::Error;

/// Errors that stop a log from loading. Shown verbatim in the UI.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum ParseError {
    #[error("Couldn't read {path}: {message}")]
    Io { path: String, message: String },
    #[error("The file is empty")]
    Empty,
    #[error("Couldn't find a consistent column delimiter (tried , ; tab |)")]
    NoDelimiter,
    #[error("Couldn't find a header row followed by numeric data")]
    NoHeader,
    #[error("No numeric columns were found")]
    NoNumericColumns,
    #[error("The log has a header but no data rows")]
    NoRows,
    #[error("Loading was cancelled")]
    Cancelled,
    #[error("Invalid time base: {0}")]
    TimeBase(String),
}

impl From<TimeBaseError> for ParseError {
    fn from(e: TimeBaseError) -> Self {
        ParseError::TimeBase(e.to_string())
    }
}
