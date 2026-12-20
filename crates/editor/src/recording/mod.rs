//! Screen recording: the frames as they are recorded, how they are
//! composed with the drawings and the cursor, and the GIF they can become.
//! The capture itself and the MP4 encoder are the platform's.

pub mod compose;
pub mod gif;
pub mod store;
