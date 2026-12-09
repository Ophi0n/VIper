//! Level-C traces (`docs/viper/lab/capture-niveau-c.md`): what the layer
//! receives from the title before it translates anything, so the same
//! frames can run again on other versions of the layer.
//!
//! [`event`] is the model, [`format`] the file, [`deps`] what each event
//! waits for when threads replay apart, [`validate`] whether a trace can be
//! replayed, [`trim`] a window of frames with the state it starts from,
//! [`replay`] the three modes, [`mock`] a layer that checks a replay, and
//! [`synth`] a synthetic title. Portable: nothing here touches D3D12.

pub mod deps;
pub mod event;
pub mod format;
pub mod mock;
pub mod replay;
pub mod rng;
pub mod synth;
pub mod trim;
pub mod validate;

pub use deps::Deps;
pub use event::{Command, Event, ObjectId, Op, PageId, PageStore, QueueKind, ThreadId, Trace};
pub use format::{FormatError, decode, encode};
pub use replay::{Backend, Mode, replay};
pub use trim::trim;
pub use validate::{Problem, validate};
