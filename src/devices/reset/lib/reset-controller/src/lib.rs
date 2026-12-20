// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Common code of reset controller drivers.
//!
//! A reset controller driver implements [`ResetController`] for its hardware, and [`publish`]
//! serves `fuchsia.hardware.reset` for each of its reset lines.
//!
//! The board driver lists the lines that the board uses in `fuchsia.hardware.reset.Metadata`. For
//! each of them, [`publish`] adds a child node with the `fuchsia.reset.CONTROLLER_ID` and
//! `fuchsia.reset.RESET_ID` properties, which the composite node specs of the consumers match (as
//! the devicetree reset visitor sets them up).

use fdf_component::{DriverError, Node, NodeBuilder, ServiceOffer};
use fidl_fuchsia_driver_framework::NodeControllerMarker;
use fidl_fuchsia_hardware_reset::Metadata;
use fidl_next::{Request, Responder, ServerEnd};
use fidl_next_fuchsia_hardware_reset::{self as freset, ResetServerHandler};
use fuchsia_async as fasync;
use fuchsia_component::server::{ServiceFs, ServiceObjTrait};
use log::{error, info};
use pdev::PlatformDevice;
use std::collections::BTreeSet;
use std::sync::Arc;
use zx::Status;

/// How `Toggle` resets a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    /// The line is asserted, kept asserted for a while and deasserted. `ToggleWithTimeout` sets
    /// how long it stays asserted, `Toggle` keeps it asserted for `default_duration`.
    AssertDeassert { default_duration: zx::MonotonicDuration },
    /// The line can only be pulsed, and the hardware times the pulse (see
    /// [`ResetController::pulse`]). `ToggleWithTimeout` is not supported.
    Pulse,
}

/// The reset lines of a reset controller.
///
/// The lines are numbered as in the devicetree (the reset specifier of the consumers). The methods
/// are only called for lines that [`ResetController::has_line`] accepts.
pub trait ResetController: Send + Sync + 'static {
    /// Returns whether the controller has `line`.
    fn has_line(&self, line: u32) -> bool;

    /// Returns how `Toggle` resets `line`.
    fn toggle_kind(&self, line: u32) -> ToggleKind;

    /// Asserts `line`.
    fn assert(&self, line: u32) -> Result<(), Status>;

    /// Deasserts `line`.
    fn deassert(&self, line: u32) -> Result<(), Status>;

    /// Returns whether `line` is asserted.
    fn is_asserted(&self, line: u32) -> Result<bool, Status>;

    /// Pulses `line`, for lines of [`ToggleKind::Pulse`]. It may block for a short while, until
    /// the hardware completes the pulse.
    fn pulse(&self, line: u32) -> Result<(), Status> {
        let _ = line;
        Err(Status::NOT_SUPPORTED)
    }
}

/// The reset lines that the board uses.
#[derive(Debug, PartialEq, Eq)]
pub struct Lines {
    /// The ID of the controller, which tells it apart from the other reset controllers in the
    /// bind properties of its lines.
    pub controller_id: u32,
    /// The lines, as numbered in the devicetree.
    pub lines: BTreeSet<u32>,
}

impl Lines {
    /// Returns the lines in the `fuchsia.hardware.reset.Metadata` of `pdev`.
    pub async fn from_pdev(pdev: &impl PlatformDevice) -> Result<Self, DriverError> {
        let metadata = pdev
            .get_typed_metadata::<Metadata>()
            .await
            .inspect_err(|e| error!("Failed to get reset metadata: {e}"))?;
        Self::from_metadata(metadata)
    }

    fn from_metadata(metadata: Metadata) -> Result<Self, DriverError> {
        let Some(controller_id) = metadata.controller_id else {
            error!("Reset metadata has no controller ID");
            return Err(Status::INVALID_ARGS.into());
        };
        // A line is listed once for each of its consumers (such as the resistor calibration, which
        // the PCIe root complexes share), but published once.
        let mut lines = BTreeSet::new();
        for reset in metadata.resets.into_iter().flatten() {
            let Some(line) = reset.reset_id else {
                error!("Reset metadata has a line without an ID");
                return Err(Status::INVALID_ARGS.into());
            };
            lines.insert(line);
        }
        Ok(Self { controller_id, lines })
    }
}

/// The child nodes of the published reset lines. They stay published while it is alive.
pub struct PublishedLines {
    _node_controllers: Vec<fidl::endpoints::ClientEnd<NodeControllerMarker>>,
}

/// Adds a child node to `node` for each of `lines`, and serves `fuchsia.hardware.reset.Service`
/// for it in `outgoing` (named `reset-{line}`), on `scope`.
///
/// Fails if `controller` doesn't have one of the lines.
pub async fn publish<C: ResetController, O: ServiceObjTrait>(
    node: &Node,
    outgoing: &mut ServiceFs<O>,
    scope: fasync::ScopeHandle,
    controller: Arc<C>,
    lines: &Lines,
) -> Result<PublishedLines, DriverError> {
    if let Some(line) = lines.lines.iter().find(|line| !controller.has_line(**line)) {
        error!("The controller doesn't have reset line {line}");
        return Err(Status::OUT_OF_RANGE.into());
    }

    let mut node_controllers = Vec::with_capacity(lines.lines.len());
    for &line in &lines.lines {
        let name = format!("reset-{line}");
        let offer = ServiceOffer::<freset::Service>::new_next()
            .add_default_named_next(
                outgoing,
                name.clone(),
                ResetService {
                    controller: controller.clone() as Arc<dyn ResetController>,
                    line,
                    scope: scope.clone(),
                },
            )
            .build_zircon_offer_next();
        // The driver framework adds the `fuchsia.Service` property for the offered service.
        let args = NodeBuilder::new(name)
            .add_property(bind_fuchsia_reset::CONTROLLER_ID, lines.controller_id)
            .add_property(bind_fuchsia_reset::RESET_ID, line)
            .add_offer(offer)
            .build();
        let node_controller = node
            .add_child(args)
            .await
            .inspect_err(|e| error!("Failed to add the node of reset line {line}: {e}"))?;
        node_controllers.push(node_controller);
    }
    info!("Published reset lines {:?} of controller {}", lines.lines, lines.controller_id);
    Ok(PublishedLines { _node_controllers: node_controllers })
}

struct ResetService {
    controller: Arc<dyn ResetController>,
    line: u32,
    scope: fasync::ScopeHandle,
}

impl freset::ServiceHandler for ResetService {
    fn reset(&self, server_end: ServerEnd<freset::Reset>) {
        let server = ResetServer { controller: self.controller.clone(), line: self.line };
        server_end.spawn_on(server, &self.scope);
    }
}

struct ResetServer {
    controller: Arc<dyn ResetController>,
    line: u32,
}

impl ResetServer {
    async fn toggle(&self, duration: Option<zx::MonotonicDuration>) -> Result<(), Status> {
        match (self.controller.toggle_kind(self.line), duration) {
            (ToggleKind::Pulse, None) => self.controller.pulse(self.line),
            (ToggleKind::Pulse, Some(_)) => Err(Status::NOT_SUPPORTED),
            (ToggleKind::AssertDeassert { default_duration }, duration) => {
                let duration = duration.unwrap_or(default_duration);
                if duration < zx::MonotonicDuration::ZERO {
                    return Err(Status::INVALID_ARGS);
                }
                self.controller.assert(self.line)?;
                fasync::Timer::new(fasync::MonotonicInstant::after(duration)).await;
                self.controller.deassert(self.line)
            }
        }
    }
}

impl ResetServerHandler for ResetServer {
    async fn assert(&mut self, responder: Responder<freset::reset::Assert>) {
        let _ = responder.respond_with(self.controller.assert(self.line)).await;
    }

    async fn deassert(&mut self, responder: Responder<freset::reset::Deassert>) {
        let _ = responder.respond_with(self.controller.deassert(self.line)).await;
    }

    async fn toggle(&mut self, responder: Responder<freset::reset::Toggle>) {
        let _ = responder.respond_with(ResetServer::toggle(self, None).await).await;
    }

    async fn toggle_with_timeout(
        &mut self,
        request: Request<freset::reset::ToggleWithTimeout>,
        responder: Responder<freset::reset::ToggleWithTimeout>,
    ) {
        let duration = zx::MonotonicDuration::from_nanos(request.payload().timeout);
        let _ = responder.respond_with(ResetServer::toggle(self, Some(duration)).await).await;
    }

    async fn status(&mut self, responder: Responder<freset::reset::Status>) {
        let _ = match self.controller.is_asserted(self.line) {
            Ok(asserted) => responder.respond(asserted).await,
            Err(status) => responder.respond_err(status).await,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fidl_fuchsia_hardware_reset::ResetDescriptor;

    fn metadata(controller_id: Option<u32>, lines: &[u32]) -> Metadata {
        Metadata {
            controller_id,
            resets: Some(
                lines
                    .iter()
                    .map(|&line| ResetDescriptor {
                        reset_id: Some(line),
                        id: Some(line),
                        ..Default::default()
                    })
                    .collect(),
            ),
            ..Default::default()
        }
    }

    #[fuchsia::test]
    fn lines_from_metadata() {
        assert_eq!(
            Lines::from_metadata(metadata(Some(3), &[44, 2])).unwrap(),
            Lines { controller_id: 3, lines: BTreeSet::from([2, 44]) }
        );
        assert_eq!(
            Lines::from_metadata(metadata(Some(0), &[1, 1])).unwrap(),
            Lines { controller_id: 0, lines: BTreeSet::from([1]) }
        );
        assert_eq!(
            Lines::from_metadata(Metadata { controller_id: Some(1), ..Default::default() })
                .unwrap(),
            Lines { controller_id: 1, lines: BTreeSet::new() }
        );
    }

    #[fuchsia::test]
    fn lines_from_invalid_metadata() {
        assert!(Lines::from_metadata(metadata(None, &[1])).is_err());
        let no_line_id = Metadata {
            controller_id: Some(0),
            resets: Some(vec![ResetDescriptor::default()]),
            ..Default::default()
        };
        assert!(Lines::from_metadata(no_line_id).is_err());
    }
}
