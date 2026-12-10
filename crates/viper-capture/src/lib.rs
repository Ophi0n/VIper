//! Dispatch and draw packages for VIper's level-A replay
//! (`docs/viper/lab/capture-niveau-a.md`): one compute dispatch or one draw with
//! everything it reads, as a directory holding a JSON manifest (`viper.dispatch/1` or
//! `viper.draw/1`, [`manifest`], [`draw`]) and content-addressed blobs. The layer writes
//! them on the owner's PC (`larp-gpu`'s pass recorder), `viper-probe replay` replays them
//! under other translations. Portable but for [`d3d12`], the conversions both sides share.

pub mod bindings;
pub mod capture;
pub mod check;
#[cfg(windows)]
pub mod d3d12;
pub mod draw;
pub mod manifest;
pub mod package;
#[cfg(feature = "shader")]
pub mod shader;
pub mod synthetic;
pub mod verdict;

pub use draw::{
    Blend, Call, DRAW_SCHEMA, DepthStencil, DepthTarget, Draw, GraphicsState, IndexBuffer,
    InputElement, Partner, READ_ONLY_DEPTH, READ_ONLY_STENCIL, Rasterizer, StencilFace, Target,
    TargetBlend, VertexBuffer, Viewport,
};
pub use manifest::*;
pub use package::{Package, Writer, hash, parse};
pub use verdict::{OutputRuns, REPLAY_SCHEMA, Replayed, Verdict, judge, output_hash, regions};

/// The digest of a translation's host interface: what it declares of user data, root
/// views and samplers, each part as its `Debug` text. Capture and replay compute it from
/// the same `larp_shader::emit::HostShader` fields.
pub fn interface_digest(parts: &[&dyn std::fmt::Debug]) -> String {
    let text: Vec<String> = parts.iter().map(|p| format!("{p:?}")).collect();
    hash(text.join("\n").as_bytes())
}

#[cfg(test)]
mod tests;
