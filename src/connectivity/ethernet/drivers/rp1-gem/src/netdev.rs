// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The `fuchsia.hardware.network.driver` servers, and the tasks that handle the controller's
//! interrupt and poll the PHY.
//!
//! Everything shares the [`Device`] behind an async mutex, which is never held while talking to
//! netdevice.

use std::pin::pin;
use std::sync::Arc;

use fdf_fidl::{DriverChannel, create_channel};
use fidl_next::{
    Client, ClientDispatcher, ClientEnd, IgnoreEvents, IntoNatural, Request, Responder, ServerEnd,
};
use fidl_next_fuchsia_hardware_network::{
    FRAME_FEATURES_RAW, FrameType, FrameTypeSupport, MacFilterMode, PortBaseInfo, PortClass,
    PortStatus, StatusFlags, TxFlags,
};
use fidl_next_fuchsia_hardware_network_driver::mac_addr::{GetAddress, GetFeatures, SetMode};
use fidl_next_fuchsia_hardware_network_driver::network_device_impl::{
    GetInfo as DeviceGetInfo, Init, PrepareVmo, QueueRxSpace, QueueTx, ReleaseVmo, Start, Stop,
};
use fidl_next_fuchsia_hardware_network_driver::network_port::{
    GetInfo as PortGetInfo, GetMac, GetPowerDependencyToken, GetStatus, SetActive,
};
use fidl_next_fuchsia_hardware_network_driver::{
    BufferMetadata, DeviceImplInfo, Features, MAX_MAC_FILTER, MAX_RX_BUFFERS, MAX_TX_RESULTS,
    MacAddr, MacAddrServerHandler, NetworkDeviceIfc, NetworkDeviceImpl,
    NetworkDeviceImplServerHandler, NetworkPort, NetworkPortServerHandler, RxBufferPart,
    ServiceHandler, SupportedMacFilterMode, TxResult,
};
use fidl_next_fuchsia_net::MacAddress;
use fuchsia_async::{self as fasync, ScopeHandle};
use futures::StreamExt;
use futures::lock::Mutex;
use log::{error, warn};
use mmio::region::MmioRegion;
use mmio::vmo::VmoMemory;
use zx::Status;

use crate::filter::RxFilter;
use crate::gem::{Completions, Gem, MAX_FRAME_LENGTH, RX_BUFFER_SIZE, Region};
use crate::phy::{self, Link};
use crate::rings::{RX_RING_SIZE, TX_DEPTH};

const PORT_ID: u8 = 0;
/// The standard Ethernet MTU. The GEM in RP1 can do jumbo frames of up to 10240 bytes.
const MTU: u32 = 1500;
/// The length and alignment of netdevice's buffers. Aligned to their length, buffers of up to
/// [`MAX_FRAME_LENGTH`] and [`RX_BUFFER_SIZE`] bytes don't cross a page, so the controller reads and
/// writes each as one.
const BUFFER_LENGTH: u32 = 2048;
const _: () = assert!(MAX_FRAME_LENGTH <= BUFFER_LENGTH && RX_BUFFER_SIZE <= BUFFER_LENGTH);

type RxBuffer = fidl_next_fuchsia_hardware_network_driver::generic::RxBuffer<
    BufferMetadata,
    [RxBufferPart; 1],
    u16,
>;

/// The state everything shares.
pub struct Device {
    pub gem: Gem<MmioRegion<VmoMemory>>,
    pub mac: [u8; 6],
    ifc: Option<Client<NetworkDeviceIfc, DriverChannel>>,
}

pub type SharedDevice = Arc<Mutex<Device>>;

impl Device {
    pub fn new(gem: Gem<MmioRegion<VmoMemory>>, mac: [u8; 6]) -> SharedDevice {
        Arc::new(Mutex::new(Self { gem, mac, ifc: None }))
    }

    fn port_status(&self) -> PortStatus {
        port_status(self.gem.link())
    }
}

fn port_status(link: Option<Link>) -> PortStatus {
    let flags = if link.is_some() { StatusFlags::ONLINE } else { StatusFlags::empty() };
    PortStatus { flags: Some(flags), mtu: Some(MTU) }
}

/// Hands `done` back to netdevice.
async fn complete(ifc: &Option<Client<NetworkDeviceIfc, DriverChannel>>, done: Completions) {
    let Some(ifc) = ifc else { return };
    if !done.tx.is_empty() {
        let results: Vec<_> =
            done.tx.iter().map(|t| TxResult { id: t.id, status: t.status }).collect();
        for chunk in results.chunks(MAX_TX_RESULTS as usize) {
            let _ = ifc.complete_tx(chunk).await;
        }
    }
    if !done.rx.is_empty() {
        let buffers: Vec<_> = done
            .rx
            .iter()
            .map(|r| RxBuffer {
                meta: BufferMetadata { port: PORT_ID, frame_type: FrameType::Ethernet, flags: 0 },
                data: [RxBufferPart { id: r.id, offset: 0, length: r.length }],
                full_csums_verified: 0,
            })
            .collect();
        for chunk in buffers.chunks(MAX_RX_BUFFERS as usize) {
            let _ = ifc.complete_rx(chunk).await;
        }
    }
}

/// Handles the controller's interrupt until it fails.
pub async fn serve_interrupt(device: SharedDevice, interrupt: zx::Interrupt) {
    let mut interrupt = pin!(fasync::OnInterrupt::new(interrupt));
    while let Some(result) = interrupt.next().await {
        if let Err(e) = result {
            error!("Failed to wait for the interrupt: {e}");
            return;
        }
        // RP1 sends an MSI when the controller's interrupt rises, so acknowledge before reading
        // the status: whatever happens after gets another one.
        let interrupt_ref: &zx::Interrupt = interrupt.as_ref().get_ref().as_ref();
        if let Err(e) = interrupt_ref.ack() {
            error!("Failed to acknowledge the interrupt: {e}");
            return;
        }
        let (ifc, done) = {
            let mut device = device.lock().await;
            let mut done = Completions::default();
            device.gem.handle_interrupt(&mut done).await;
            (device.ifc.clone(), done)
        };
        complete(&ifc, done).await;
    }
}

/// Polls the PHY for the link, and tells netdevice when it changes.
pub async fn poll_phy(device: SharedDevice) {
    let mut failed = false;
    loop {
        let change = {
            let mut device = device.lock().await;
            let mut done = Completions::default();
            match device.gem.poll_phy(&mut done).await {
                Ok(changed) => {
                    failed = false;
                    changed.then(|| (device.ifc.clone(), device.port_status(), done))
                }
                Err(e) => {
                    if !failed {
                        warn!("Failed to poll the PHY: {e}");
                    }
                    failed = true;
                    None
                }
            }
        };
        if let Some((ifc, status, done)) = change {
            complete(&ifc, done).await;
            if let Some(ifc) = &ifc {
                let _ = ifc.port_status_changed(PORT_ID, &status).await;
            }
        }
        fasync::Timer::new(fasync::MonotonicInstant::after(phy::POLL_INTERVAL)).await;
    }
}

/// Serves `fuchsia.hardware.network.driver.Service`.
pub struct NetdevService {
    pub device: SharedDevice,
    pub scope: ScopeHandle,
}

impl ServiceHandler for NetdevService {
    fn network_device_impl(&self, server_end: ServerEnd<NetworkDeviceImpl, DriverChannel>) {
        server_end.spawn_on(
            DeviceServer { device: self.device.clone(), scope: self.scope.clone() },
            &self.scope,
        );
    }
}

struct DeviceServer {
    device: SharedDevice,
    scope: ScopeHandle,
}

impl NetworkDeviceImplServerHandler<DriverChannel> for DeviceServer {
    async fn init(
        &mut self,
        request: Request<Init, DriverChannel>,
        responder: Responder<Init, DriverChannel>,
    ) {
        if self.device.lock().await.ifc.is_some() {
            let _ = responder.respond(Err(Status::ALREADY_BOUND)).await;
            return;
        }

        let iface = request.wire_payload().take_with(|p| p.iface.into_natural());
        let ifc_dispatcher = ClientDispatcher::new(iface);
        let ifc = ifc_dispatcher.client();
        self.scope.spawn(async move {
            let _ = ifc_dispatcher.run(IgnoreEvents).await;
        });

        let (port_client, port_server): (
            ClientEnd<NetworkPort, DriverChannel>,
            ServerEnd<NetworkPort, DriverChannel>,
        ) = create_channel();
        port_server.spawn_on(
            PortServer { device: self.device.clone(), scope: self.scope.clone() },
            &self.scope,
        );

        let status = match ifc.add_port(PORT_ID, port_client).wire().await {
            Ok(resp) => resp.status.to_result(),
            Err(_) => Err(Status::INTERNAL),
        };
        if status.is_ok() {
            self.device.lock().await.ifc = Some(ifc);
        }
        let _ = responder.respond(status).await;
    }

    async fn start(&mut self, responder: Responder<Start, DriverChannel>) {
        let status = self.device.lock().await.gem.start();
        let _ = responder.respond(status).await;
    }

    async fn stop(&mut self, responder: Responder<Stop, DriverChannel>) {
        let (ifc, done) = {
            let mut device = self.device.lock().await;
            let mut done = Completions::default();
            device.gem.stop(&mut done);
            (device.ifc.clone(), done)
        };
        complete(&ifc, done).await;
        let _ = responder.respond(()).await;
    }

    async fn get_info(&mut self, responder: Responder<DeviceGetInfo, DriverChannel>) {
        let info = DeviceImplInfo {
            device_features: Some(0),
            tx_depth: Some(TX_DEPTH as u16),
            rx_depth: Some(RX_RING_SIZE as u16),
            rx_threshold: Some(RX_RING_SIZE as u16 / 2),
            max_buffer_parts: Some(1),
            max_buffer_length: Some(BUFFER_LENGTH),
            buffer_alignment: Some(BUFFER_LENGTH),
            min_rx_buffer_length: Some(RX_BUFFER_SIZE),
            min_tx_buffer_length: Some(0),
            tx_head_length: Some(0),
            tx_tail_length: Some(0),
            ..Default::default()
        };
        let _ = responder.respond(info).await;
    }

    async fn queue_tx(&mut self, request: Request<QueueTx, DriverChannel>) {
        let payload = request.wire_payload();
        let (ifc, done) = {
            let mut device = self.device.lock().await;
            let mut done = Completions::default();
            for buffer in payload.buffers.as_slice() {
                let id = *buffer.id;
                let [region] = buffer.data.as_slice() else {
                    done.tx.push(crate::gem::TxDone { id, status: Err(Status::INVALID_ARGS) });
                    continue;
                };
                let region =
                    Region { vmo: region.vmo, offset: *region.offset, length: *region.length };
                device.gem.queue_tx(id, region, &mut done);
            }
            device.gem.kick_tx();
            (device.ifc.clone(), done)
        };
        complete(&ifc, done).await;
    }

    async fn queue_rx_space(&mut self, request: Request<QueueRxSpace, DriverChannel>) {
        let payload = request.wire_payload();
        let (ifc, done) = {
            let mut device = self.device.lock().await;
            let mut done = Completions::default();
            for buffer in payload.buffers.as_slice() {
                let region = Region {
                    vmo: buffer.region.vmo,
                    offset: *buffer.region.offset,
                    length: *buffer.region.length,
                };
                device.gem.queue_rx_space(*buffer.id, region, &mut done);
            }
            (device.ifc.clone(), done)
        };
        complete(&ifc, done).await;
    }

    async fn prepare_vmo(
        &mut self,
        request: Request<PrepareVmo, DriverChannel>,
        responder: Responder<PrepareVmo, DriverChannel>,
    ) {
        let (id, vmo) = request.wire_payload().take_with(|p| (p.id, p.vmo.into_natural()));
        let status = self.device.lock().await.gem.prepare_vmo(id, vmo);
        let _ = responder.respond(status).await;
    }

    async fn release_vmo(
        &mut self,
        request: Request<ReleaseVmo, DriverChannel>,
        responder: Responder<ReleaseVmo, DriverChannel>,
    ) {
        let id = request.wire_payload().id;
        self.device.lock().await.gem.release_vmo(id);
        let _ = responder.respond(()).await;
    }
}

struct PortServer {
    device: SharedDevice,
    scope: ScopeHandle,
}

impl NetworkPortServerHandler<DriverChannel> for PortServer {
    async fn get_info(&mut self, responder: Responder<PortGetInfo, DriverChannel>) {
        let info = PortBaseInfo {
            port_class: Some(PortClass::Ethernet),
            rx_types: Some(vec![FrameType::Ethernet]),
            tx_types: Some(vec![FrameTypeSupport {
                type_: FrameType::Ethernet,
                features: FRAME_FEATURES_RAW,
                supported_flags: TxFlags::empty(),
            }]),
        };
        let _ = responder.respond(&info).await;
    }

    async fn get_status(&mut self, responder: Responder<GetStatus, DriverChannel>) {
        let status = self.device.lock().await.port_status();
        let _ = responder.respond(&status).await;
    }

    async fn set_active(&mut self, _request: Request<SetActive, DriverChannel>) {}

    async fn get_mac(&mut self, responder: Responder<GetMac, DriverChannel>) {
        let (mac_client, mac_server): (
            ClientEnd<MacAddr, DriverChannel>,
            ServerEnd<MacAddr, DriverChannel>,
        ) = create_channel();
        let mac = self.device.lock().await.mac;
        mac_server.spawn_on(MacServer { device: self.device.clone(), mac }, &self.scope);
        let _ = responder.respond(Some(mac_client)).await;
    }

    async fn removed(&mut self) {}

    async fn get_power_dependency_token(
        &mut self,
        responder: Responder<GetPowerDependencyToken, DriverChannel>,
    ) {
        let _ = responder.respond(None::<zx::Event>).await;
    }
}

struct MacServer {
    device: SharedDevice,
    mac: [u8; 6],
}

impl MacAddrServerHandler<DriverChannel> for MacServer {
    async fn get_address(&mut self, responder: Responder<GetAddress, DriverChannel>) {
        let _ = responder.respond(&MacAddress { octets: self.mac }).await;
    }

    async fn get_features(&mut self, responder: Responder<GetFeatures, DriverChannel>) {
        let features = Features {
            // Hardware's hash filter takes any number of addresses. Limited by FIDL constraints.
            multicast_filter_count: Some(MAX_MAC_FILTER as u32),
            supported_modes: Some(
                SupportedMacFilterMode::MULTICAST_FILTER
                    | SupportedMacFilterMode::MULTICAST_PROMISCUOUS
                    | SupportedMacFilterMode::PROMISCUOUS,
            ),
        };
        let _ = responder.respond(&features).await;
    }

    async fn set_mode(
        &mut self,
        request: Request<SetMode, DriverChannel>,
        responder: Responder<SetMode, DriverChannel>,
    ) {
        let payload = request.wire_payload();
        let filter = match payload.mode.into_natural() {
            MacFilterMode::MulticastFilter => RxFilter::Multicast(
                payload.multicast_macs.as_slice().iter().map(|mac| mac.octets).collect(),
            ),
            MacFilterMode::MulticastPromiscuous => RxFilter::AllMulticast,
            MacFilterMode::Promiscuous => RxFilter::All,
            MacFilterMode::UnknownOrdinal_(mode) => {
                // Not one of the modes in get_features.
                warn!("Ignoring the unknown MAC filter mode {mode}");
                let _ = responder.respond(()).await;
                return;
            }
        };
        self.device.lock().await.gem.set_rx_filter(&filter);
        let _ = responder.respond(()).await;
    }
}
