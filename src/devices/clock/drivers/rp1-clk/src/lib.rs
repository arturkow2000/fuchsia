// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the clock controller of the Raspberry Pi RP1, ported from Linux's
//! `drivers/clk/clk-rp1.c`.

mod clocks;
mod rate;
#[allow(dead_code)]
mod registers;
mod tree;

use std::sync::Arc;

use fdf_component::{
    Driver, DriverContext, DriverError, Node, NodeBuilder, ServiceOffer, driver_register,
};
use fdf_metadata::MetadataServer;
use fidl_next::{Request, Responder, ServerEnd};
use fidl_next_fuchsia_hardware_clockimpl::clock_impl::{
    Disable, Enable, GetClockProperties, GetInput, GetNumInputs, GetRate, IsEnabled,
    QuerySupportedRate, SetInput, SetRate,
};
use fidl_next_fuchsia_hardware_clockimpl::{self as fclockimpl, ClockProperties};
use fuchsia_async as fasync;
use fuchsia_component::server::ServiceFs;
use futures::StreamExt;
use futures::lock::Mutex;
use log::error;
use mmio::region::MmioRegion;
use mmio::vmo::VmoMemory;
use pdev::{PdevExt, PlatformDevice};
use zx::Status;

use crate::clocks::ClockId;
use crate::tree::ClockTree;

/// The clock controller. One lock serializes every call.
type Controller = Arc<Mutex<ClockTree<MmioRegion<VmoMemory>>>>;

struct Rp1Clk {
    _node: Node,
    _scope: fasync::Scope,
}
driver_register!(Rp1Clk);

fn clock(id: u32) -> Result<ClockId, Status> {
    ClockId::from_raw(id).ok_or(Status::NOT_FOUND)
}

struct Rp1ClkServer {
    controller: Controller,
}

impl Rp1ClkServer {
    async fn enable(&self, id: u32) -> Result<(), Status> {
        self.controller.lock().await.enable(clock(id)?).await
    }

    async fn disable(&self, id: u32) -> Result<(), Status> {
        self.controller.lock().await.disable(clock(id)?)
    }

    async fn is_enabled(&self, id: u32) -> Result<bool, Status> {
        Ok(self.controller.lock().await.is_enabled(clock(id)?))
    }

    async fn set_rate(&self, id: u32, hz: u64) -> Result<(), Status> {
        self.controller.lock().await.set_rate(clock(id)?, hz).await
    }

    async fn query_supported_rate(&self, id: u32, hz: u64) -> Result<u64, Status> {
        self.controller.lock().await.query_supported_rate(clock(id)?, hz)
    }

    async fn get_rate(&self, id: u32) -> Result<u64, Status> {
        self.controller.lock().await.rate(clock(id)?)
    }

    async fn set_input(&self, id: u32, idx: u32) -> Result<(), Status> {
        self.controller.lock().await.set_input_index(clock(id)?, idx).await
    }

    async fn get_num_inputs(&self, id: u32) -> Result<u32, Status> {
        self.controller.lock().await.num_inputs(clock(id)?)
    }

    async fn get_input(&self, id: u32) -> Result<u32, Status> {
        self.controller.lock().await.input_index(clock(id)?)
    }
}

/// Sends the result of a call.
macro_rules! respond {
    ($responder:expr, $result:expr) => {{
        let _ = match $result {
            Ok(value) => $responder.respond(value).await,
            Err(status) => $responder.respond_err(status).await,
        };
    }};
}

impl fclockimpl::ClockImplServerHandler for Rp1ClkServer {
    async fn enable(&mut self, request: Request<Enable>, responder: Responder<Enable>) {
        respond!(responder, Rp1ClkServer::enable(self, request.payload().id).await)
    }

    async fn disable(&mut self, request: Request<Disable>, responder: Responder<Disable>) {
        respond!(responder, Rp1ClkServer::disable(self, request.payload().id).await)
    }

    async fn is_enabled(&mut self, request: Request<IsEnabled>, responder: Responder<IsEnabled>) {
        respond!(responder, Rp1ClkServer::is_enabled(self, request.payload().id).await)
    }

    async fn set_rate(&mut self, request: Request<SetRate>, responder: Responder<SetRate>) {
        let payload = request.payload();
        respond!(responder, Rp1ClkServer::set_rate(self, payload.id, payload.hz).await)
    }

    async fn query_supported_rate(
        &mut self,
        request: Request<QuerySupportedRate>,
        responder: Responder<QuerySupportedRate>,
    ) {
        let payload = request.payload();
        respond!(responder, Rp1ClkServer::query_supported_rate(self, payload.id, payload.hz).await)
    }

    async fn get_rate(&mut self, request: Request<GetRate>, responder: Responder<GetRate>) {
        respond!(responder, Rp1ClkServer::get_rate(self, request.payload().id).await)
    }

    async fn set_input(&mut self, request: Request<SetInput>, responder: Responder<SetInput>) {
        let payload = request.payload();
        respond!(responder, Rp1ClkServer::set_input(self, payload.id, payload.idx).await)
    }

    async fn get_num_inputs(
        &mut self,
        request: Request<GetNumInputs>,
        responder: Responder<GetNumInputs>,
    ) {
        respond!(responder, Rp1ClkServer::get_num_inputs(self, request.payload().id).await)
    }

    async fn get_input(&mut self, request: Request<GetInput>, responder: Responder<GetInput>) {
        respond!(responder, Rp1ClkServer::get_input(self, request.payload().id).await)
    }

    async fn get_clock_properties(&mut self, responder: Responder<GetClockProperties>) {
        let properties: Vec<_> = ClockId::ALL
            .iter()
            .map(|&id| ClockProperties {
                clock_id: Some(id as u32),
                clock_name: Some(id.name().to_string()),
            })
            .collect();
        let _ = responder.respond(properties).await;
    }
}

struct Service {
    controller: Controller,
    scope: fasync::ScopeHandle,
}

impl fclockimpl::ServiceHandler for Service {
    fn device(&self, server_end: ServerEnd<fclockimpl::ClockImpl>) {
        let server = Rp1ClkServer { controller: self.controller.clone() };
        self.scope.spawn_local(async move {
            let _ = fidl_next::ServerDispatcher::new(server_end).run(server).await;
        });
    }
}

impl Driver for Rp1Clk {
    const NAME: &str = "rp1-clk";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        let pdev = context.connect_to_pdev()?;
        let node = context.take_node()?;
        let mmio = pdev
            .map_mmio_by_id(0)
            .await
            .inspect_err(|e| error!("Failed to map RP1 clock controller registers: {e}"))?;
        let mut tree = ClockTree::new(mmio)?;
        tree.enable_critical().await;
        let controller = Arc::new(Mutex::new(tree));

        let clock_ids = MetadataServer::new("fuchsia.hardware.clockimpl.ClockIdsMetadata")
            .forward_from_pdev_next(&pdev)
            .await?;
        let init = match MetadataServer::new("fuchsia.hardware.clockimpl.InitMetadata")
            .forward_from_pdev_next(&pdev)
            .await
        {
            Ok(server) => Some(server),
            Err(zx::Status::NOT_FOUND) => None,
            Err(e) => return Err(DriverError::Status(e)),
        };

        let scope = fasync::Scope::new_with_name(Self::NAME);
        let mut outgoing = ServiceFs::new();
        let offer_clock_ids = clock_ids.serve(&mut outgoing, scope.to_handle(), "default");
        let offer_clock_init =
            init.and_then(|init| init.serve(&mut outgoing, scope.to_handle(), "default"));
        let offer_clockimpl = ServiceOffer::<fclockimpl::Service>::new_next()
            .add_default_named_next(
                &mut outgoing,
                "default",
                Service { controller, scope: scope.to_handle() },
            )
            .build_driver_offer();
        let mut child = NodeBuilder::new(Self::NAME).add_offer(offer_clockimpl);
        if let Some(offer_clock_ids) = offer_clock_ids {
            child = child.add_offer(offer_clock_ids);
        }
        if let Some(init) = offer_clock_init {
            child = child.add_offer(init);
        }

        node.add_child(child.build()).await?;

        context.serve_outgoing(&mut outgoing)?;
        scope.spawn(outgoing.collect());

        Ok(Self { _node: node, _scope: scope })
    }
}
