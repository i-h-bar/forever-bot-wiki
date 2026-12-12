//! Errors crossing the ingest ports.

/// A data source failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// The request could not be completed.
    #[error("request to {url} failed: {message}")]
    Http {
        /// URL requested.
        url: String,
        /// What went wrong.
        message: String,
    },
    /// The server answered with a non-success status.
    #[error("{url} returned HTTP {status}")]
    Status {
        /// URL requested.
        url: String,
        /// HTTP status.
        status: u16,
    },
    /// A download did not match its published checksum.
    #[error("checksum mismatch for {file}")]
    Checksum {
        /// File name.
        file: String,
    },
    /// Data could not be parsed.
    #[error("cannot parse {what}{}: {message}", line.map_or_else(String::new, |l| format!(" line {l}")))]
    Parse {
        /// File or document.
        what: String,
        /// Line number, from 1, when known.
        line: Option<usize>,
        /// What went wrong.
        message: String,
    },
    /// forever-db's schema version is not one this build understands.
    #[error("unsupported forever-db schema version {0}")]
    UnsupportedSchema(u32),
    /// No client builds are listed for a product.
    #[error("no client builds listed for {product}")]
    NoBuilds {
        /// Product key.
        product: &'static str,
    },
}

/// Writing to the catalog failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("database: {0}")]
pub struct WriteError(pub String);

/// Sending an alert failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("alert: {0}")]
pub struct AlertError(pub String);
