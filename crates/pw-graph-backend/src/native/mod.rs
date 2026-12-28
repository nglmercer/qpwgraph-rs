//! Explicit native streams for graph workers. Opening a stream is opt-in.
//! The application owns pacing, cancellation and device selection. Keep all
//! device waits outside RouterCore and the UI thread.

pub mod audio;
pub mod video;

mod driver;
mod worker;
pub use driver::MediaDriver;
